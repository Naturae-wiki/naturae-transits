//! End to end: this program, as a child process, against the real site
//! server (another repository, built and started by `tools/e2e/run.sh`), a
//! throwaway Postgres database and a fake bucket on `127.0.0.1`.
//!
//! Run through `tools/e2e/run.sh <site-checkout>`, which builds both sides,
//! makes and drops the database and sets the `E2E_*` variables; every test
//! here is ignored otherwise. Nothing leaves this machine: the site runs in
//! its dev mode (no git, no GitHub, no arXiv), sign-in is never used, and the
//! OS keychain is never touched (every connection uses `--token-file`).
//!
//! The shortcuts, all on the site's side of the database: accounts and most
//! linked computers are inserted by SQL (signing in needs an OAuth provider),
//! a link is approved by SQL the way the site's own tests do (approving on
//! `/link` needs a signed-in browser), and what the site stored is read by
//! SQL. Everything else is HTTP between the real program and the real site.

#![cfg(all(feature = "e2e", unix))]

#[path = "support/e2e_harness.rs"]
mod harness;

use std::cell::RefCell;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use harness::{
    Call, Computer, Running, Star, World, candidates, copies, demo_wiki, env, get_as, http,
    new_secret, new_uuid, note, pi_men, quiet_star, real_star, run, sql, sql_count, sql_one,
    task_row, write_token_file,
};
use naturae_client::api::{Coordinator, HttpCoordinator};
use naturae_client::events::Event;
use naturae_client::record::Record;
use naturae_client::{fetch, work};
use time::OffsetDateTime;
use transit_core::{ALGORITHM, Params};
use transit_protocol::{
    ClaimRequest, ClaimResponse, ClientInfo, FileDigest, ResultSubmission, Task, sha256_hex,
};

// ---------------------------------------------------------------------------
// A tiny client of its own: the protocol crate and plain HTTP, nothing of
// the real program. It plays the volunteers that do not follow the rules,
// and asks the questions the real program never asks.

fn test_client() -> ClientInfo {
    ClientInfo {
        client: "e2e-test-client 0.0.1".into(),
        engine: ALGORITHM.into(),
        platform: "e2e".into(),
    }
}

fn raw_claim(w: &World, token: &str) -> ClaimResponse {
    let body = serde_json::to_string(&ClaimRequest {
        client: test_client(),
        claim_key: None,
    })
    .unwrap();
    let answer = http(
        "POST",
        &w.url("api/v1/compute/tasks/claim"),
        Call::compute(token).with_body(&body),
    )
    .expect(200);
    serde_json::from_str(&answer.body).expect("a claim answer")
}

fn raw_task(w: &World, token: &str) -> Task {
    raw_claim(w, token).task.expect("a task")
}

/// The report the engine writes for `star`, computed here with the same
/// engine the program links.
fn honest_report(star: &Star) -> String {
    transit_core::analyze::analyze(&[star.bytes.as_slice()], &Params::default())
        .expect("the engine reads the star")
        .canonical_json()
}

/// A submission of `report` for `star`, digest and file list in order.
fn submission(star: &Star, report: &str) -> ResultSubmission {
    ResultSubmission {
        client: test_client(),
        report: report.to_string(),
        report_sha256: sha256_hex(report.as_bytes()),
        missing_sectors: Vec::new(),
        files: vec![FileDigest {
            sector: star.sector,
            key: star.key.clone(),
            sha256: star.sha256(),
            bytes: star.bytes.len() as u64,
        }],
        wall_seconds: 1.5,
    }
}

fn raw_submit(w: &World, token: &str, id: &str, sub: &ResultSubmission) -> harness::Answer {
    http(
        "POST",
        &w.url(&format!("api/v1/compute/tasks/{id}/result")),
        Call::compute(token).with_body(&serde_json::to_string(sub).unwrap()),
    )
}

fn raw_me(w: &World, token: &str) -> serde_json::Value {
    http("GET", &w.url("api/v1/compute/me"), Call::compute(token))
        .expect(200)
        .json()
}

/// An honest-looking report with a signal that is not there: one dip added
/// to the engine's own report of a quiet star. Its digest is right, its
/// envelope passes every check; only another copy can tell.
fn forged_report(honest: &str, sector: u16) -> String {
    assert!(honest.contains(r#""dips":[]"#), "the star is not quiet");
    honest.replacen(
        r#""dips":[]"#,
        &format!(r#""dips":[{{"sector":{sector}}}]"#),
        1,
    )
}

/// Quiet stars: TICs that exist nowhere else in the tests.
fn quiet(n: u64) -> Star {
    quiet_star(990_000_000 + n, (n % 20) as u16 + 3, 1000 + n)
}

/// Starts `work` and returns once the state holds one assignment at `stage`
/// (`claimed`, `downloaded`, `analysed`).
fn work_until(w: &World, c: &Computer, extra: &[&str], stage: &str) -> Running {
    let mut running = Running::spawn(w.work(c, extra));
    running.wait_until(&format!("stage {stage}"), || {
        c.stage().as_deref() == Some(stage)
    });
    running
}

// ---------------------------------------------------------------------------
// 1. The whole path

/// A verifier uploads a campaign of two copies; two volunteers on different
/// accounts work it at the same time; stars with nothing to find are done,
/// stars with signals wait for the verifier; candidates appear only after
/// the verifier's equal report; the counts of `me`, `status` and the
/// database match, and the public counts show nothing of the campaign
/// (an experimental one, the only kind the program uploads).
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_campaign_two_volunteers_and_verifier() {
    let w = World::start("campaign");
    let mut stars = vec![pi_men(), quiet(1), quiet(2)];
    // Real light curves of known planets, when the caller has them.
    for (tic, sector) in [(183985250, 2), (184240683, 2), (186812530, 7)] {
        stars.extend(real_star(tic, sector));
    }
    note(&format!("{} stars", stars.len()));
    for star in &stars {
        w.bucket.put(star);
    }
    let n = stars.len();
    let verifier = w.verifier();
    let (a, b) = (w.volunteer(), w.volunteer());
    w.upload_campaign(
        &verifier,
        "e2e-main",
        &stars.iter().collect::<Vec<_>>(),
        2,
        0,
    );
    // A volunteer cannot upload.
    let file = w.dir.join("e2e-main.json");
    w.upload_file(&a, &file)
        .expect_code(1)
        .expect_stderr("holds the token of the volunteer connection");
    // The same campaign again is refused.
    w.upload_file(&verifier, &file).expect_code(1);

    let tasks = n.to_string();
    let first = Running::spawn(w.work(&a, &["--max-tasks", &tasks]));
    let second = Running::spawn(w.work(&b, &["--max-tasks", &tasks]));
    let summary = format!("done: {n} sent, 0 given back, 0 dropped");
    first.finish().expect_code(0).expect_stderr(&summary);
    second.finish().expect_code(0).expect_stderr(&summary);

    // Two copies of every star, one per account, with equal digests.
    let mut with_signals = Vec::new();
    let mut signals_total = 0u64;
    for star in &stars {
        let rows = copies("e2e-main", star.tic);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!(rows.iter().all(|c| c.submitted && c.role == "copy"));
        assert_ne!(rows[0].account, rows[1].account);
        assert_eq!(rows[0].digest, rows[1].digest);
        let task = task_row("e2e-main", star.tic);
        assert_eq!(task.agreed, rows[0].digest, "TIC {}", star.tic);
        assert!(!task.verified);
        let signals = task.signals.expect("an agreed task counts its signals");
        if signals == 0 {
            assert_eq!(task.state, "done", "TIC {}", star.tic);
        } else {
            assert_eq!(task.state, "verifying", "TIC {}", star.tic);
            with_signals.push(star.tic);
            signals_total += u64::from(signals);
        }
        assert!(rows.iter().all(|c| c.outcome.as_deref() == Some("agreed")));
    }
    // The digest the site agreed on is the engine's own digest of its report.
    for star in [&stars[0], &stars[1]] {
        assert_eq!(
            task_row("e2e-main", star.tic).agreed,
            Some(sha256_hex(honest_report(star).as_bytes())),
            "TIC {}",
            star.tic
        );
    }
    assert!(with_signals.contains(&261136679), "pi Men has a transit");
    assert_eq!(task_row("e2e-main", stars[1].tic).state, "done");
    assert_eq!(task_row("e2e-main", stars[2].tic).state, "done");
    // Nothing is a candidate before a trusted computer has said the same.
    assert_eq!(candidates(), 0);

    // The verifier is handed exactly the tasks that wait for it.
    let k = with_signals.len();
    note(&format!(
        "{k} of {n} stars have signals ({signals_total} in all) and wait for the verifier"
    ));
    run(w.work(&verifier, &["--max-tasks", &k.to_string()]))
        .expect_code(0)
        .expect_stderr(&format!("done: {k} sent, 0 given back, 0 dropped"));
    for star in &stars {
        let task = task_row("e2e-main", star.tic);
        assert_eq!(task.state, "done", "TIC {}", star.tic);
        let rows = copies("e2e-main", star.tic);
        if with_signals.contains(&star.tic) {
            assert!(task.verified);
            assert_eq!(rows.len(), 3);
            let check = rows.iter().find(|c| c.role == "verify").expect("a check");
            assert_eq!(check.account, Some(w.verifier_account.to_string()));
            assert_eq!(check.outcome.as_deref(), Some("trusted"));
            assert_eq!(check.digest, task.agreed);
            assert!(
                rows.iter()
                    .filter(|c| c.role == "copy")
                    .all(|c| c.outcome.as_deref() == Some("verified"))
            );
        } else {
            assert!(!task.verified);
            assert_eq!(rows.len(), 2);
        }
    }
    assert_eq!(candidates(), signals_total);
    assert_eq!(
        sql_count("select count(*) from compute_candidates where status <> 'experimental'"),
        0
    );
    let found_by = sql("select distinct found_by from compute_candidates");
    for row in &found_by {
        assert!(
            row[0] == a.account.to_string() || row[0] == b.account.to_string(),
            "{found_by:?}"
        );
    }

    // What each computer is told about itself.
    let (me_a, me_b) = (raw_me(&w, &a.token), raw_me(&w, &b.token));
    for me in [&me_a, &me_b] {
        assert_eq!(me["stars_analysed"], n, "{me}");
        assert_eq!(me["results_agreed"], n, "{me}");
        assert_eq!(me["results_pending"], 0, "{me}");
        assert_eq!(me["results_outvoted"], 0, "{me}");
        assert_eq!(me["experimental"], true);
        assert_eq!(me["campaigns"][0]["name"], "e2e-main");
        assert_eq!(me["campaigns"][0]["tasks"], n);
        assert_eq!(me["campaigns"][0]["done"], n);
    }
    assert_eq!(
        me_a["signals"].as_u64().unwrap() + me_b["signals"].as_u64().unwrap(),
        signals_total
    );
    let me_v = raw_me(&w, &verifier.token);
    assert_eq!(me_v["stars_analysed"], k, "{me_v}");
    assert_eq!(me_v["results_agreed"], k, "{me_v}");
    assert_eq!(me_v["device"]["scope"], "verifier");
    run(w.connection("status", &a))
        .expect_code(0)
        .expect_stdout("Computer: e2e computer (volunteer)")
        .expect_stdout(&format!("Stars analysed: {n}"))
        .expect_stdout(&format!("Results agreed: {n}"))
        .expect_stdout("Results outvoted: 0")
        .expect_stdout("experimental engine: these are not candidates")
        .expect_stdout(&format!("{n} of {n} stars done (experimental)"));

    // What the site stored, read by SQL: every copy and check sent, by
    // three computers, and every star done.
    assert_eq!(
        sql_count("select count(*) from compute_assignments where submitted_at is not null"),
        (2 * n + k) as u64
    );
    assert_eq!(
        sql_count(
            "select count(distinct device_id) from compute_assignments \
             where submitted_at is not null"
        ),
        3
    );
    assert_eq!(
        sql_count("select count(*) from compute_tasks where state = 'done'"),
        n as u64
    );

    // The public counts: no header, no token, and nothing personal in them.
    // Nothing of an experimental campaign is public, and every campaign the
    // program can upload is experimental, so the counts stay at zero.
    let stats = http("GET", &w.url("api/v1/compute/stats"), Call::default()).expect(200);
    let json = stats.json();
    assert_eq!(
        json,
        serde_json::json!({
            "campaigns": [],
            "computers_24h": 0,
            "results_24h": 0,
            "stars_analysed": 0,
        }),
        "{json}"
    );
    assert!(!stats.body.contains("e2e-main"));
    for secret in [&a, &b, &verifier] {
        assert!(!stats.body.contains(&secret.account.to_string()));
        assert!(!stats.body.contains(&secret.id.to_string()));
    }
    assert!(!stats.body.contains("e2e computer"));

    // Nothing is left on the volunteers' disks.
    for c in [&a, &b, &verifier] {
        assert!(c.results().is_empty(), "{:?}", c.results());
        assert_eq!(c.state().unwrap()["entries"].as_array().unwrap().len(), 0);
    }
    // The campaign is over: a closed campaign hands out nothing and takes nothing.
    let mut close = w.program();
    close
        .args(["campaign", "close", "e2e-main", "--token-file"])
        .arg(&verifier.token_file);
    run(close)
        .expect_code(0)
        .expect_stdout("Campaign e2e-main is now closed");
    assert!(raw_claim(&w, &w.volunteer().token).task.is_none());
}

// ---------------------------------------------------------------------------
// 2. One account, two computers

/// Two computers of one account never hold or send two copies of one star,
/// neither while the first copy is in progress nor after it is sent.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_same_account_never_two_copies() {
    let w = World::start("same-account");
    let star = quiet(3);
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-twins", &[&star], 2, 0);
    let account = w.account();
    let (one, two) = (w.computer(account, false), w.computer(account, false));
    let other = w.volunteer();
    let of_account = || {
        copies("e2e-twins", star.tic)
            .iter()
            .filter(|c| c.account == Some(account.to_string()))
            .count()
    };

    // The first computer holds a copy (stopped right after its claim).
    work_until(&w, &one, &["--once", "--max-mbps", "0.2"], "claimed").kill();
    assert_eq!(of_account(), 1);
    // The second computer of the account gets nothing, though the star
    // still needs a copy.
    let answer = raw_claim(&w, &two.token);
    assert!(answer.task.is_none(), "{answer:?}");
    assert!(answer.retry_after.is_some());
    assert_eq!(of_account(), 1);

    // The first computer comes back and sends its copy.
    run(w.work(&one, &["--once"]))
        .expect_code(0)
        .expect_stderr("sent result for TIC");
    let task = task_row("e2e-twins", star.tic);
    assert_eq!((task.state.as_str(), task.needed), ("open", 2));
    // Still nothing for the account's other computer, raw or with the real
    // program, which waits instead of ending.
    assert!(raw_claim(&w, &two.token).task.is_none());
    let mut waiting = Running::spawn(w.work(&two, &["--once"]));
    waiting.wait_line("no star to search right now");
    let waited = waiting.kill();
    assert!(!waited.stderr.contains("claimed TIC"), "{}", waited.text());
    assert_eq!(of_account(), 1);

    // Another account completes the pair.
    run(w.work(&other, &["--once"])).expect_code(0);
    let task = task_row("e2e-twins", star.tic);
    assert_eq!(task.state, "done");
    let rows = copies("e2e-twins", star.tic);
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].account, rows[1].account);
}

// ---------------------------------------------------------------------------
// 3. A volunteer killed mid-task

/// SIGKILL right after the claim, after the download, and after the analysis
/// (with the result written but not yet sent): each time the next start goes
/// on from what was saved, asks for no new star, downloads nothing twice and
/// never analyses a finished result again.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_killed_volunteer_resumes() {
    let w = World::start("killed");
    let stars = [quiet(4), quiet(5), quiet(6)];
    for star in &stars {
        w.bucket.put(star);
    }
    let verifier = w.verifier();
    w.upload_campaign(
        &verifier,
        "e2e-kill",
        &stars.iter().collect::<Vec<_>>(),
        1,
        0,
    );
    let c = w.volunteer();
    let star_of = |id: &str| -> &Star {
        let tic: u64 = sql_one(&format!(
            "select t.tic from compute_assignments a join compute_tasks t on t.id = a.task_id \
             where a.id = '{id}'"
        ))
        .parse()
        .unwrap();
        stars
            .iter()
            .find(|s| s.tic == tic)
            .expect("a star of the campaign")
    };
    let total = || sql_count("select count(*) from compute_assignments");

    // Killed after the claim, while the download crawls.
    note("kill after the claim");
    let running = work_until(&w, &c, &["--once", "--max-mbps", "0.2"], "claimed");
    let id = c.held().unwrap();
    running.kill();
    run(w.work(&c, &["--once"]))
        .expect_code(0)
        .expect_stderr("sent result for TIC")
        .refuse_stderr("claimed TIC");
    assert_eq!(total(), 1);
    assert_eq!(task_row("e2e-kill", star_of(&id).tic).state, "done");

    // Killed after the download, while the engine runs.
    note("kill after the download");
    let running = work_until(&w, &c, &["--once"], "downloaded");
    let id = c.held().unwrap();
    let star = star_of(&id);
    let killed = running.kill();
    assert!(!killed.stderr.contains("sent result"), "{}", killed.text());
    assert_eq!(w.bucket.fetches(&star.key), 1);
    let requests = w.bucket.seen().len();
    run(w.work(&c, &["--once"]))
        .expect_code(0)
        .expect_stderr("analysed TIC")
        .expect_stderr("sent result for TIC")
        .refuse_stderr("claimed TIC")
        .refuse_stderr("downloaded");
    // The saved download was used: the bucket was not asked again.
    assert_eq!(w.bucket.seen().len(), requests);
    assert_eq!(total(), 2);
    assert_eq!(task_row("e2e-kill", star.tic).state, "done");

    // Killed after the analysis: the site is out of reach when the result
    // is ready, so it is on disk and unsent when the program dies.
    note("kill after the analysis");
    let mut running = Running::spawn(w.work(&c, &["--once"]));
    running.wait_line("claimed TIC");
    w.relay.close();
    running.wait_line("analysed TIC");
    running.wait_until("the result file", || c.results().len() == 1);
    let id = c.held().unwrap();
    let star = star_of(&id);
    let killed = running.kill();
    assert!(!killed.stderr.contains("sent result"), "{}", killed.text());
    // The request that was waiting never reaches the site.
    w.relay.drop_waiting();
    w.relay.open();
    assert_eq!(c.results(), vec![format!("{id}.json")]);
    assert_eq!(c.stage().as_deref(), Some("analysed"));
    let saved: ResultSubmission = serde_json::from_slice(
        &std::fs::read(c.state_dir.join("results").join(format!("{id}.json"))).unwrap(),
    )
    .unwrap();
    assert!(!copies("e2e-kill", star.tic)[0].submitted);
    let requests = w.bucket.seen().len();
    run(w.work(&c, &["--once"]))
        .expect_code(0)
        .expect_stderr("sent result for TIC")
        .refuse_stderr("claimed TIC")
        .refuse_stderr("downloaded")
        .refuse_stderr("analysed TIC");
    assert_eq!(w.bucket.seen().len(), requests);
    // What the site holds is the very result that was saved before the kill.
    let rows = copies("e2e-kill", star.tic);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert_eq!(
        rows[0].digest.as_deref(),
        Some(saved.report_sha256.as_str())
    );
    assert_eq!(rows[0].wall_seconds, Some(saved.wall_seconds));
    assert_eq!(
        saved.report_sha256,
        sha256_hex(honest_report(star).as_bytes())
    );
    assert_eq!(total(), 3);
    assert!(c.results().is_empty());
    for star in &stars {
        assert_eq!(task_row("e2e-kill", star.tic).state, "done");
    }
    assert_eq!(raw_me(&w, &c.token)["stars_analysed"], 3);
}

// ---------------------------------------------------------------------------
// 4. A forged result

/// One volunteer sends an invented signal in a report that passes every
/// check (its digest is the digest of the altered text). The copies
/// disagree, a third copy is asked for, and the forger is outvoted; nothing
/// becomes a candidate.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_forged_result_is_outvoted() {
    let w = World::start("forged");
    let star = quiet(7);
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-forged", &[&star], 2, 0);
    let (honest_one, forger, honest_two) = (w.volunteer(), w.volunteer(), w.volunteer());

    run(w.work(&honest_one, &["--once"])).expect_code(0);
    let honest = honest_report(&star);
    let honest_digest = sha256_hex(honest.as_bytes());
    let first = copies("e2e-forged", star.tic);
    assert_eq!(first[0].digest.as_deref(), Some(honest_digest.as_str()));

    let task = raw_task(&w, &forger.token);
    assert_eq!(
        (task.tic, task.sectors.clone()),
        (star.tic, vec![star.sector])
    );
    let id = task.id.to_string();
    let forged = forged_report(&honest, star.sector);
    // The altered text under the honest digest is refused outright.
    let mut mismatch = submission(&star, &forged);
    mismatch.report_sha256 = honest_digest.clone();
    let refused = raw_submit(&w, &forger.token, &id, &mismatch).expect(422);
    assert_eq!(refused.json()["reason"], "digest_mismatch");
    // So is a signal put in a sector that was not analysed.
    let stray = submission(&star, &forged_report(&honest, star.sector + 1));
    let refused = raw_submit(&w, &forger.token, &id, &stray).expect(422);
    assert_eq!(refused.json()["reason"], "stray_signal");
    // Somebody else's assignment, and one that never was, are both gone.
    let lie = submission(&star, &forged);
    raw_submit(&w, &forger.token, &first[0].id, &lie).expect(410);
    raw_submit(&w, &forger.token, &new_uuid().to_string(), &lie).expect(410);
    // With its own digest the forgery passes every check and is stored.
    let accepted = raw_submit(&w, &forger.token, &id, &lie).expect(200);
    assert_eq!(accepted.json()["status"], "accepted");
    // The same again changes nothing; another report for the same copy is refused.
    let again = raw_submit(&w, &forger.token, &id, &lie).expect(200);
    assert_eq!(again.json()["status"], "duplicate");
    let changed = raw_submit(&w, &forger.token, &id, &submission(&star, &honest)).expect(409);
    assert_eq!(changed.error(), "already_submitted");

    // The copies disagree: a third is needed, nothing is decided.
    let task = task_row("e2e-forged", star.tic);
    assert_eq!((task.state.as_str(), task.needed), ("open", 3));
    assert_eq!(task.agreed, None);
    assert_eq!(raw_me(&w, &forger.token)["results_pending"], 1);

    run(w.work(&honest_two, &["--once"])).expect_code(0);
    let task = task_row("e2e-forged", star.tic);
    assert_eq!(task.state, "done");
    assert_eq!(task.agreed.as_deref(), Some(honest_digest.as_str()));
    assert_eq!(task.signals, Some(0));
    let rows = copies("e2e-forged", star.tic);
    assert_eq!(rows.len(), 3);
    for row in &rows {
        let expected = if row.account == Some(forger.account.to_string()) {
            "outvoted"
        } else {
            "agreed"
        };
        assert_eq!(row.outcome.as_deref(), Some(expected), "{row:?}");
    }
    assert_eq!(candidates(), 0);
    let me = raw_me(&w, &forger.token);
    assert_eq!(me["results_outvoted"], 1, "{me}");
    assert_eq!(me["results_agreed"], 0, "{me}");
    assert_eq!(me["signals"], 0, "{me}");
    run(w.connection("status", &forger))
        .expect_code(0)
        .expect_stdout("Results outvoted: 1");
    // The forger's late change of mind is too late: the task is finished.
    raw_submit(&w, &forger.token, &id, &submission(&star, &honest)).expect(409);
}

/// Three copies, no two alike: the task waits for a person, and only a
/// verifier can see the list.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_three_different_results_are_disputed() {
    let w = World::start("disputed");
    let star = quiet(8);
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-disputed", &[&star], 2, 0);
    let honest = honest_report(&star);
    let volunteers = [w.volunteer(), w.volunteer(), w.volunteer()];
    for (i, volunteer) in volunteers.iter().enumerate() {
        let id = raw_task(&w, &volunteer.token).id.to_string();
        // Each invents a different number of dips.
        let mut report = honest.clone();
        for _ in 0..=i {
            report = report.replacen(
                r#""dips":["#,
                &format!(r#""dips":[{{"sector":{}}},"#, star.sector),
                1,
            );
        }
        let report = report.replacen(",]", "]", 1);
        raw_submit(&w, &volunteer.token, &id, &submission(&star, &report)).expect(200);
    }
    let task = task_row("e2e-disputed", star.tic);
    assert_eq!((task.state.as_str(), task.needed), ("disputed", 3));
    assert_eq!(candidates(), 0);
    // Nobody is handed a disputed task.
    assert!(raw_claim(&w, &w.volunteer().token).task.is_none());
    let listed = http(
        "GET",
        &w.url("api/v1/compute/admin/disputed"),
        Call::compute(&verifier.token),
    )
    .expect(200)
    .json();
    assert_eq!(listed["tasks"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["tasks"][0]["tic"], star.tic);
    assert_eq!(listed["tasks"][0]["results"].as_array().unwrap().len(), 3);
    let refused = http(
        "GET",
        &w.url("api/v1/compute/admin/disputed"),
        Call::compute(&volunteers[0].token),
    )
    .expect(403);
    assert_eq!(refused.error(), "forbidden");
}

// ---------------------------------------------------------------------------
// 5. Compute switched off mid-run

/// The site is restarted without `NATURAE_COMPUTE` between a claim and its
/// result. One star and stop (`--once`, which may not ask for another star
/// to find out): the program keeps the finished result, says plainly that
/// computing is off and ends without an error. Without a limit: it says
/// computing is paused, stays alive and waits, touching nothing, and goes
/// on by itself (sending the result) once computing is back.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_compute_switched_off_mid_run() {
    let mut w = World::start("switched-off");
    let star = quiet(9);
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-off", &[&star], 2, 0);
    let (once, endless) = (w.volunteer(), w.volunteer());

    // One after the other: two claims at the same instant for the only
    // star can leave one of them with "no star right now" (the site skips
    // a star another claim is holding locked), and that one would then
    // wait for the site's next time.
    let mut first = Running::spawn(w.work(&once, &["--once"]));
    first.wait_line("claimed TIC");
    let mut second = Running::spawn(w.work(&endless, &[]));
    second.wait_line("claimed TIC");
    w.relay.close();
    w.restart_site(false);
    // With compute off the routes are simply not there.
    let off = http(
        "GET",
        &format!("http://127.0.0.1:{}/api/v1/compute/stats", w.site_port()),
        Call::default(),
    );
    assert_eq!(off.status, 404, "{}", off.body);
    w.relay.open();
    first
        .finish()
        .expect_code(0)
        .expect_stderr("analysed TIC")
        .expect_stderr("keeping it for later")
        .expect_stderr("computing is switched off on naturae.wiki at the moment")
        .expect_stderr("stopped (computing is off): 0 sent, 0 given back, 0 dropped")
        .expect_stderr("This run: 1 star analysed, 0 results sent; 1 result is waiting")
        .refuse_stderr("sent result")
        .refuse_stderr("dropped the result");
    // Without a limit it waits instead, and keeps waiting.
    second.wait_line("analysed TIC");
    second.wait_line("Computing is paused on naturae.wiki; waiting");
    let ids: Vec<String> = [&once, &endless]
        .iter()
        .map(|c| {
            let id = c.held().expect("the assignment is kept");
            assert_eq!(c.results(), vec![format!("{id}.json")]);
            id
        })
        .collect();
    assert!(copies("e2e-off", star.tic).iter().all(|c| !c.submitted));

    // Starting again while it is off changes nothing and loses nothing,
    // however many times.
    for _ in 0..4 {
        run(w.work(&once, &["--once"]))
            .expect_code(0)
            .expect_stderr("computing is switched off")
            .refuse_stderr("analysed TIC")
            .refuse_stderr("dropped the result");
    }
    run(w.work(&once, &["--no-wait"]))
        .expect_code(0)
        .expect_stderr("computing is switched off")
        .refuse_stderr("Computing is paused");
    // The waiting program asked again several times meanwhile (every second
    // or two here, minutes for volunteers), and is still there.
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert_eq!(endless.results(), vec![format!("{}.json", ids[1])]);
    assert_eq!(once.results(), vec![format!("{}.json", ids[0])]);
    let paused = second.stderr();
    assert_eq!(paused.matches("Computing is paused").count(), 1, "{paused}");
    assert!(!paused.contains("dropped the result"), "{paused}");
    // The other commands say what is going on instead of failing oddly,
    // and what waits in a work folder named with --state-dir.
    let state_dir = once.state_dir.to_str().unwrap();
    let mut status = w.connection("status", &once);
    status.args(["--state-dir", state_dir]);
    run(status)
        .expect_code(1)
        .expect_stdout("Waiting on this computer: 1 result not sent yet")
        .expect_stderr("volunteer computing may be switched off");
    let mut unlink = w.connection("unlink", &once);
    unlink.args(["--local", "--state-dir", state_dir]);
    run(unlink)
        .expect_code(0)
        .expect_stdout("1 result not sent remain in");
    // Only the copy on this computer went: put it back.
    write_token_file(&once.token_file, false, &once.token);

    w.restart_site(true);
    // The waiting program goes on by itself.
    second.wait_line("Computing is back on naturae.wiki; going on");
    second.wait_line("sent result for TIC");
    second
        .interrupt()
        .expect_code(0)
        .expect_stderr("stopped: 1 sent, 0 given back, 0 dropped")
        .expect_stderr("This run: 1 star analysed, 1 result sent; nothing is waiting")
        .refuse_stderr("dropped the result");
    assert!(endless.results().is_empty());
    run(w.work(&once, &["--once"]))
        .expect_code(0)
        .expect_stderr("sent result for TIC")
        .refuse_stderr("analysed TIC")
        .refuse_stderr("claimed TIC");
    assert!(once.results().is_empty());
    let rows = copies("e2e-off", star.tic);
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert!(ids.contains(&row.id), "{rows:?}");
        assert!(row.submitted);
        assert_eq!(row.outcome.as_deref(), Some("agreed"));
    }
    assert_eq!(task_row("e2e-off", star.tic).state, "done");
    // Nothing left to do: `--once --no-wait` ends at once instead of
    // waiting for the site's next time.
    run(w.work(&once, &["--once", "--no-wait"]))
        .expect_code(0)
        .expect_stderr("no star to search right now; ending (--no-wait)")
        .expect_stderr("done (no star to search right now): 0 sent");
}

// ---------------------------------------------------------------------------
// 6. The site restarted between claim and result

/// A deploy between a claim and its result loses nothing: the assignment is
/// in the database, not in the server's memory.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_site_restart_between_claim_and_result() {
    let mut w = World::start("restart");
    let star = quiet(10);
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-restart", &[&star], 1, 0);
    let c = w.volunteer();

    let mut running = Running::spawn(w.work(&c, &["--once"]));
    running.wait_line("claimed TIC");
    running.wait_until("the claim in the state", || c.held().is_some());
    let id = c.held().unwrap();
    w.relay.close();
    w.restart_site(true);
    w.relay.open();
    running
        .finish()
        .expect_code(0)
        .expect_stderr("sent result for TIC")
        .expect_stderr("done: 1 sent, 0 given back, 0 dropped");
    let rows = copies("e2e-restart", star.tic);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert_eq!(rows[0].outcome.as_deref(), Some("agreed"));
    assert_eq!(task_row("e2e-restart", star.tic).state, "done");
}

/// A volunteer goes away past the deadline of its star: the star is handed
/// to another account. The late result is still taken while the star needs
/// one, and the copy that was handed out in the meantime is then told it is
/// no longer wanted and drops its work without anything stored twice.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_deadline_passed_star_goes_to_another() {
    let w = World::start("deadline");
    let star = quiet(16);
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-deadline", &[&star], 1, 0);
    let (late, next) = (w.volunteer(), w.volunteer());

    work_until(&w, &late, &["--once", "--max-mbps", "0.2"], "claimed").kill();
    let first = late.held().unwrap();
    // While the copy is live nobody else gets the star.
    assert!(raw_claim(&w, &next.token).task.is_none());
    // Two days pass (in the database).
    sql(&format!(
        "update compute_assignments set claimed_at = now() - interval '50 hours', \
         deadline = now() - interval '2 hours' where id = '{first}'"
    ));
    work_until(&w, &next, &["--once", "--max-mbps", "0.2"], "claimed").kill();
    let second = next.held().unwrap();
    assert_ne!(first, second);
    assert_eq!(copies("e2e-deadline", star.tic).len(), 2);

    // The late volunteer comes back first: its result is still wanted.
    run(w.work(&late, &["--once"]))
        .expect_code(0)
        .expect_stderr("sent result for TIC");
    let task = task_row("e2e-deadline", star.tic);
    assert_eq!(task.state, "done");
    // The other copy is over: its result is refused as gone and dropped,
    // and the program goes on asking for stars.
    let mut running = Running::spawn(w.work(&next, &["--once"]));
    running.wait_line("the site no longer wants the result for TIC");
    running.wait_line("no star to search right now");
    let ended = running.kill();
    assert!(!ended.stderr.contains("sent result"), "{}", ended.text());
    assert!(next.results().is_empty(), "{:?}", next.results());
    assert_eq!(
        next.state().unwrap()["entries"].as_array().unwrap().len(),
        0
    );
    let rows = copies("e2e-deadline", star.tic);
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(row.submitted, row.id == first, "{rows:?}");
    }
    assert_eq!(task_row("e2e-deadline", star.tic).agreed, task.agreed);
    assert_eq!(raw_me(&w, &next.token)["stars_analysed"], 0);
    assert_eq!(raw_me(&w, &late.token)["stars_analysed"], 1);
}

// ---------------------------------------------------------------------------
// 7. Unlinking

/// `unlink` frees the computer's unfinished star at once and its token is
/// dead; a computer removed from the account's list is told to link again;
/// a compute token and a reader session never stand in for each other.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_unlink_frees_the_work_and_kills_the_token() {
    let w = World::start("unlink");
    let star = quiet(11);
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-unlink", &[&star], 1, 0);
    let (leaver, next) = (w.volunteer(), w.volunteer());

    // The leaver holds the only copy; nobody else can have the star.
    work_until(&w, &leaver, &["--once", "--max-mbps", "0.2"], "claimed").kill();
    let held = leaver.held().unwrap();
    assert!(raw_claim(&w, &next.token).task.is_none());

    run(w.connection("unlink", &leaver))
        .expect_code(0)
        .expect_stdout("Disconnected. This computer is no longer linked to your account.");
    assert!(!leaver.token_file.exists());
    assert_eq!(
        sql_count(&format!(
            "select count(*) from compute_devices where id = '{}'",
            leaver.id
        )),
        0
    );
    // The copy is free at once, not at its deadline two days later.
    let rows = copies("e2e-unlink", star.tic);
    assert_eq!((rows.len(), rows[0].device.clone()), (1, None));
    let task = raw_task(&w, &next.token);
    assert_eq!(task.tic, star.tic);
    assert_ne!(task.id.to_string(), held);

    // The old token is refused everywhere.
    let dead = http(
        "GET",
        &w.url("api/v1/compute/me"),
        Call::compute(&leaver.token),
    )
    .expect(401);
    assert_eq!(dead.error(), "invalid_token");
    raw_submit(&w, &leaver.token, &held, &submission(&star, "{}")).expect(401);
    // The real program, with that token put back by hand, is told to link again.
    write_token_file(&leaver.token_file, false, &leaver.token);
    run(w.connection("status", &leaver))
        .expect_code(1)
        .expect_stderr("This computer is no longer connected: run `naturae link`");
    run(w.work(&leaver, &["--once"]))
        .expect_code(1)
        .expect_stderr("This computer is no longer connected");
    // Unlinking again cleans up here without an error.
    run(w.connection("unlink", &leaver))
        .expect_code(0)
        .expect_stdout("The site no longer knew this computer");
    assert!(!leaver.token_file.exists());
    run(w.connection("status", &leaver))
        .expect_code(1)
        .expect_stderr("This computer is not linked");

    // The new holder gives the star back; a second time there is nothing to give.
    let release = |token: &str, id: &str| {
        http(
            "POST",
            &w.url(&format!("api/v1/compute/tasks/{id}/release")),
            Call::compute(token).with_body(r#"{"reason":"stopped"}"#),
        )
    };
    release(&next.token, &task.id.to_string()).expect(204);
    release(&next.token, &task.id.to_string()).expect(410);

    // Removed from the account's own list (the account page's request, with
    // a reader session made by SQL): the computer's next start says so.
    let session = new_secret();
    sql(&format!(
        "insert into sessions (id, account_id, secret_hash, label, created_at, last_used_at, \
         renewed_at) values ('{}', '{}', decode('{}', 'hex'), 'e2e', now(), now(), now())",
        new_uuid(),
        next.account,
        sha256_hex(session.as_bytes())
    ));
    let reader = Call {
        bearer: Some(&session),
        ..Call::default()
    };
    let listed = http("GET", &w.url("api/v1/me/computers"), reader).expect(200);
    assert!(
        listed.body.contains(&next.id.to_string()),
        "{}",
        listed.body
    );
    assert!(!listed.body.contains(&next.token));
    let removed = http(
        "DELETE",
        &w.url(&format!("api/v1/me/computers/{}", next.id)),
        reader,
    );
    assert!(matches!(removed.status, 200 | 204), "{removed:?}");
    run(w.work(&next, &["--once"]))
        .expect_code(1)
        .expect_stderr("This computer is no longer connected");

    // A compute token is not a session, and a session is not a compute token.
    let third = w.volunteer();
    let as_reader = Call {
        bearer: Some(&third.token),
        ..Call::default()
    };
    http("GET", &w.url("api/v1/me"), as_reader).expect(401);
    http("GET", &w.url("api/v1/me/computers"), as_reader).expect(401);
    http("GET", &w.url("api/v1/compute/me"), Call::compute(&session)).expect(401);
}

// ---------------------------------------------------------------------------
// 8. The build volunteers get

/// The program built without the `e2e` feature has no `--server` and no
/// `--bucket`: it stops at its arguments, before any request.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_plain_build_refuses_server_and_bucket() {
    for option in ["--server", "--bucket"] {
        let mut command = std::process::Command::new(&env().plain_bin);
        command.args([
            option,
            "http://127.0.0.1:9/",
            "status",
            "--token-file",
            "/nonexistent",
        ]);
        run(command)
            .expect_code(2)
            .expect_stderr(&format!("unexpected argument '{option}'"));
    }
}

// ---------------------------------------------------------------------------
// 9. A sampled task

/// With every agreed task sampled, a star with nothing to find still waits
/// for the verifier, whose equal report finishes it without a candidate.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_sampled_task_goes_to_verifier() {
    let w = World::start("sampled");
    let star = quiet(12);
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-sampled", &[&star], 1, 1000);
    let c = w.volunteer();
    run(w.work(&c, &["--once"])).expect_code(0);
    let task = task_row("e2e-sampled", star.tic);
    assert_eq!((task.state.as_str(), task.signals), ("verifying", Some(0)));
    // A volunteer is never handed the check.
    assert!(raw_claim(&w, &w.volunteer().token).task.is_none());
    run(w.work(&verifier, &["--once"]))
        .expect_code(0)
        .expect_stderr("sent result for TIC");
    let task = task_row("e2e-sampled", star.tic);
    assert_eq!(task.state, "done");
    assert!(task.verified);
    let rows = copies("e2e-sampled", star.tic);
    let outcomes: Vec<_> = rows
        .iter()
        .map(|c| (c.role.as_str(), c.outcome.as_deref()))
        .collect();
    assert_eq!(
        outcomes,
        vec![("copy", Some("verified")), ("verify", Some("trusted"))]
    );
    assert_eq!(candidates(), 0);
}

// ---------------------------------------------------------------------------
// 10. Linking with a code

/// Approves by SQL the link named `label`, for `account`, as the site's own
/// tests do; the rights are checked again by the site at the next poll.
fn approve_link(label: &str, account: uuid::Uuid) {
    let updated = sql(&format!(
        "update compute_links set account_id = '{account}', approved_at = now() \
         where label = '{label}' and approved_at is null returning id"
    ));
    assert_eq!(updated.len(), 1, "one pending link named {label}");
}

/// The device-code flow with the real program and the real site: `link`
/// shows a code, the link is approved (by SQL, in place of the signed-in
/// browser), the program receives its token once and keeps it in its token
/// file, and the token works. A verifier link needs a listed account.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_link_by_code() {
    let w = World::start("link");
    let star = quiet(13);
    w.bucket.put(&star);
    let reader = w.account();
    let link = |token_file: &std::path::Path, name: &str, verifier: bool| {
        let mut command = w.program();
        command
            .args(["link", "--no-browser", "--name", name, "--token-file"])
            .arg(token_file);
        if verifier {
            command.arg("--verifier");
        }
        let mut running = Running::spawn(command);
        let shown = running.wait_line("Open http://127.0.0.1:");
        // The page is this site's, and the code has the site's shape.
        assert!(shown.starts_with(&format!("Open {}link and enter ", w.server())));
        running
    };
    let linked = |token_file: &std::path::Path, state_dir: std::path::PathBuf, verifier| {
        let text = std::fs::read_to_string(token_file).expect("the token file");
        let mut lines = text.lines();
        assert_eq!(
            lines.next(),
            Some(if verifier { "verifier" } else { "volunteer" })
        );
        let token = lines.next().expect("a token").to_string();
        let mode = std::fs::metadata(token_file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "the token file is private");
        // The site holds the token's SHA-256 and nothing else of it.
        let row = sql(&format!(
            "select id, account_id from compute_devices where token_hash = decode('{}', 'hex')",
            sha256_hex(token.as_bytes())
        ));
        assert_eq!(row.len(), 1);
        Computer {
            id: row[0][0].parse().unwrap(),
            account: row[0][1].parse().unwrap(),
            token,
            token_file: token_file.to_path_buf(),
            state_dir,
            verifier,
        }
    };

    // A volunteer.
    let (token_file, state_dir) = w.computer_paths();
    let running = link(&token_file, "e2e linked", false);
    assert_eq!(sql_count("select count(*) from compute_devices"), 0);
    approve_link("e2e linked", reader);
    let done = running
        .finish()
        .expect_code(0)
        .expect_stdout("This computer will be listed on your account as \"e2e linked\".")
        .expect_stdout("Connected as e2e linked. Run `naturae work` to start.");
    let volunteer = linked(&token_file, state_dir, false);
    assert_eq!(volunteer.account, reader);
    // The token is on disk and in the Authorization header, nowhere else.
    assert!(!done.stdout.contains(&volunteer.token));
    assert!(!done.stderr.contains(&volunteer.token));
    assert_eq!(sql_count("select count(*) from compute_links"), 0);
    run(w.connection("status", &volunteer))
        .expect_code(0)
        .expect_stdout("Computer: e2e linked (volunteer)");
    // Linking again over a token is refused before anything is asked.
    let mut again = w.program();
    again
        .args(["link", "--no-browser", "--name", "again", "--token-file"])
        .arg(&token_file);
    run(again)
        .expect_code(1)
        .expect_stderr("This computer is already linked");

    // A verifier link approved by an account that is not on the list is
    // refused at the poll, whatever the database says.
    let (refused_file, _) = w.computer_paths();
    let running = link(&refused_file, "e2e not listed", true);
    approve_link("e2e not listed", reader);
    running
        .finish()
        .expect_code(1)
        .expect_stderr("The link was refused on the site.");
    assert!(!refused_file.exists());
    assert_eq!(sql_count("select count(*) from compute_devices"), 1);

    // A verifier link approved by the listed account.
    let (verifier_file, verifier_state) = w.computer_paths();
    let running = link(&verifier_file, "e2e verifier", true);
    approve_link("e2e verifier", w.verifier_account);
    running
        .finish()
        .expect_code(0)
        .expect_stdout("Run `naturae work --verifier` to start.");
    let verifier = linked(&verifier_file, verifier_state, true);
    run(w.connection("status", &verifier))
        .expect_code(0)
        .expect_stdout("Computer: e2e verifier (verifier)");
    // A token file is of one connection: the other one is refused, not reused.
    let mut wrong = w.program();
    wrong.args(["status", "--token-file"]).arg(&verifier_file);
    run(wrong)
        .expect_code(1)
        .expect_stderr("holds the token of the verifier connection");

    // Both tokens do their work.
    w.upload_campaign(&verifier, "e2e-linked", &[&star], 1, 0);
    run(w.work(&volunteer, &["--once"]))
        .expect_code(0)
        .expect_stderr("sent result for TIC");
    assert_eq!(task_row("e2e-linked", star.tic).state, "done");

    // The page a person would open is there (and asks to sign in).
    let page = http("GET", &w.url("link"), Call::default());
    assert!(matches!(page.status, 200 | 302 | 303), "{page:?}");

    run(w.connection("unlink", &volunteer))
        .expect_code(0)
        .expect_stdout("Disconnected.");
    assert!(!token_file.exists());
    assert_eq!(sql_count("select count(*) from compute_devices"), 1);
}

// ---------------------------------------------------------------------------
// 11. A bucket that misbehaves

/// A redirect from the bucket is never followed and the star is kept for
/// later; a file that is not a light curve is fetched once more, then the
/// star is given back as a bad file; nothing is stored either time. The
/// account that gave it back never gets it again, so the next steps use new
/// accounts, and the star is still done once the bucket is right.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_bucket_redirect_and_bad_file() {
    let w = World::start("bucket");
    let star = quiet(14);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-bucket", &[&star], 1, 0);
    let c = w.volunteer();

    // A redirect, to a place on the same bucket that would answer.
    w.bucket.redirect(&star.key, "/elsewhere/file.fits");
    w.bucket
        .put_bytes("elsewhere/file.fits", std::sync::Arc::clone(&star.bytes));
    let mut running = Running::spawn(w.work(&c, &["--once"]));
    running.wait_line("could not download TIC");
    let text = running.kill();
    assert!(
        text.stderr.contains("trying again later"),
        "{}",
        text.text()
    );
    assert!(w.bucket.fetches(&star.key) >= 1);
    assert_eq!(
        w.bucket.fetches("elsewhere/file.fits"),
        0,
        "{:?}",
        w.bucket.seen()
    );
    let rows = copies("e2e-bucket", star.tic);
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].submitted && !rows[0].released, "{rows:?}");

    // Not a light curve at all.
    w.bucket.put_bytes(
        &star.key,
        std::sync::Arc::new(b"<html>not a light curve</html>".to_vec()),
    );
    let before = w.bucket.fetches(&star.key);
    let mut running = Running::spawn(w.work(&c, &["--once"]));
    running.wait_line("giving it back");
    running.wait_until("the release", || copies("e2e-bucket", star.tic)[0].released);
    let text = running.kill();
    assert!(
        text.stderr
            .contains("could not get a valid light curve for TIC"),
        "{}",
        text.text()
    );
    assert_eq!(
        w.bucket.fetches(&star.key),
        before + 2,
        "fetched once more, then no more"
    );
    let rows = copies("e2e-bucket", star.tic);
    assert_eq!(rows[0].release_reason.as_deref(), Some("bad_file"));
    assert!(!rows[0].submitted);
    assert_eq!(task_row("e2e-bucket", star.tic).state, "open");

    // The site never hands a star back to an account that held it before,
    // even when the bucket is right again: that account gets no star.
    run(w.work(&c, &["--once", "--no-wait"]))
        .expect_code(0)
        .expect_stderr("no star to search right now");
    assert_eq!(copies("e2e-bucket", star.tic).len(), 1);

    // The star of another TIC under this star's key: refused the same way,
    // on a second account.
    let second = w.volunteer();
    w.bucket
        .put_bytes(&star.key, std::sync::Arc::clone(&quiet(15).bytes));
    let mut running = Running::spawn(w.work(&second, &["--once"]));
    running.wait_line("giving it back");
    running.wait_until("the release", || {
        copies("e2e-bucket", star.tic).iter().all(|c| c.released)
    });
    let text = running.kill();
    assert!(text.stderr.contains("expected TIC"), "{}", text.text());
    let rows = copies("e2e-bucket", star.tic);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].account, Some(second.account.to_string()));
    assert_eq!(rows[1].release_reason.as_deref(), Some("bad_file"));
    assert_eq!(task_row("e2e-bucket", star.tic).state, "open");

    // The bucket is right again: a third account takes the star and does it.
    let third = w.volunteer();
    w.bucket.put(&star);
    run(w.work(&third, &["--once"]))
        .expect_code(0)
        .expect_stderr("sent result for TIC");
    let rows = copies("e2e-bucket", star.tic);
    assert_eq!(rows.len(), 3);
    assert!(rows[2].submitted);
    assert_eq!(rows[2].account, Some(third.account.to_string()));
    assert_eq!(task_row("e2e-bucket", star.tic).state, "done");
}

// ---------------------------------------------------------------------------
// 11b. A claim whose answer is lost

/// The key of a claim, as `claim.json` holds it.
fn intent_key(c: &Computer) -> Option<String> {
    let text = std::fs::read_to_string(c.state_dir.join("claim.json")).ok()?;
    let intent: serde_json::Value = serde_json::from_str(&text).ok()?;
    intent["key"].as_str().map(str::to_string)
}

/// The site hands out a star and its answer never reaches the program (the
/// relay cuts the connection when the answer comes back). Asked again with
/// the same key, the site gives the same assignment back: in the same run
/// after a failed claim, and at the next start after the program stopped
/// while it waited. A star the site still counts as held by a computer that
/// lost the record of it (an older program's claim record, with no key) is
/// given back at the next start, and `status` lists it meanwhile.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_lost_claim_answer_gets_the_same_star_back() {
    let w = World::start("lost-claim");
    let stars = [quiet(17), quiet(18), quiet(19)];
    for star in &stars {
        w.bucket.put(star);
    }
    let verifier = w.verifier();
    w.upload_campaign(
        &verifier,
        "e2e-lost",
        &stars.iter().collect::<Vec<_>>(),
        1,
        0,
    );
    let live_rows = |c: &Computer| {
        sql(&format!(
            "select id, claim_key from compute_assignments where device_id = '{}' \
             and submitted_at is null and released_at is null",
            c.id
        ))
    };

    // Lost on the network, in the middle of a run: the next claim of the
    // same run carries the same key and gets the same star.
    note("answer lost, same run");
    let first = w.volunteer();
    w.relay.lose_claim_answers(1);
    run(w.work(&first, &["--once"]))
        .expect_code(0)
        .expect_stderr("could not ask for a star")
        .expect_stderr("sent result for TIC");
    let rows = sql(&format!(
        "select id, claim_key, submitted_at is not null from compute_assignments \
         where device_id = '{}'",
        first.id
    ));
    assert_eq!(rows.len(), 1, "one assignment, not two: {rows:?}");
    assert_ne!(rows[0][1], "<null>", "the claim carried a key");
    assert_eq!(rows[0][2], "t");
    assert!(intent_key(&first).is_none());

    // Lost, and the program stops before it asks again: the next start
    // asks with the key from claim.json and does that very star.
    note("answer lost, program stopped");
    let second = w.volunteer();
    w.relay.lose_claim_answers(1);
    let mut running = Running::spawn(w.work(&second, &["--once"]));
    running.wait_line("could not ask for a star");
    running.kill();
    let key = intent_key(&second).expect("the claim record keeps its key");
    assert_eq!(
        second.state().unwrap()["entries"].as_array().unwrap().len(),
        0
    );
    let held = live_rows(&second);
    assert_eq!(held.len(), 1, "the site holds a star for it: {held:?}");
    assert_eq!(held[0][1], key);
    let id = held[0][0].clone();
    run(w.connection("status", &second))
        .expect_code(0)
        .expect_stdout("Held by this computer on the site: 1 star");
    run(w.work(&second, &["--once"]))
        .expect_code(0)
        .expect_stderr("asking again with the same request")
        .expect_stderr("sent result for TIC")
        .refuse_stderr("giving back");
    let rows = sql(&format!(
        "select id, submitted_at is not null from compute_assignments where device_id = '{}'",
        second.id
    ));
    assert_eq!(rows, vec![vec![id, "t".to_string()]]);
    assert!(intent_key(&second).is_none());
    assert!(!second.state_dir.join("claim.json").exists());

    // An older program's claim record (no key) and a star the site counts
    // as held: given back as stopped at the next start, at once instead of
    // at its deadline.
    note("record without a key");
    let third = w.volunteer();
    let lost = raw_task(&w, &third.token);
    std::fs::create_dir_all(&third.state_dir).unwrap();
    std::fs::set_permissions(&third.state_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(
        third.state_dir.join("claim.json"),
        r#"{"at":1796000000,"held":[]}"#,
    )
    .unwrap();
    run(w.work(&third, &["--once", "--no-wait"]))
        .expect_code(0)
        .expect_stderr("The last run stopped while it was asking")
        .expect_stderr(&format!("giving back TIC {}", lost.tic));
    let rows = sql(&format!(
        "select released_at is not null, release_reason from compute_assignments \
         where id = '{}'",
        lost.id
    ));
    assert_eq!(rows, vec![vec!["t".to_string(), "stopped".to_string()]]);
    assert!(live_rows(&third).is_empty());
}

// ---------------------------------------------------------------------------
// 12. Versions

/// A site whose only campaign is for another engine: the program ends with
/// exit code 3 and says which engine is needed. A request without the
/// protocol header, or with a version the site does not speak, gets 426
/// with the range.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_engine_mismatch_exits_3() {
    let w = World::start("engine");
    let verifier = w.verifier();
    let c = w.volunteer();
    let campaign = serde_json::json!({
        "name": "e2e-other-engine",
        "title": "Another engine",
        "engine": "transit-core 9.9.9",
        "params": serde_json::to_string(&Params::default()).unwrap(),
        "copies": 1,
        "verify_permille": 0,
        "deadline_hours": 48,
        "priority": 0,
        "experimental": true,
        "tasks": [{"tic": 990000099u64, "sectors": [1], "priority": 0}],
    });
    let file = w.dir.join("other-engine.json");
    std::fs::write(&file, campaign.to_string()).unwrap();
    w.upload_file(&verifier, &file).expect_code(0);
    run(w.work(&c, &["--once"]))
        .expect_code(3)
        .expect_stderr("This server needs engine transit-core 9.9.9")
        .expect_stderr(&format!("this program has {ALGORITHM}"));
    assert_eq!(sql_count("select count(*) from compute_assignments"), 0);

    // A campaign that is not experimental needs a cleared engine; none is.
    let mut real = campaign.clone();
    real["name"] = "e2e-not-experimental".into();
    real["experimental"] = false.into();
    let refused = http(
        "POST",
        &w.url("api/v1/compute/campaigns"),
        Call::compute(&verifier.token).with_body(&real.to_string()),
    )
    .expect(422);
    assert_eq!(refused.json()["reason"], "engine_not_cleared");
    // The program does not even send such a file.
    let file = w.dir.join("not-experimental.json");
    std::fs::write(&file, real.to_string()).unwrap();
    w.upload_file(&verifier, &file)
        .expect_code(1)
        .expect_stderr("is not marked experimental");

    // Protocol versions.
    let me = w.url("api/v1/compute/me");
    for protocol in [None, Some("99"), Some("0"), Some("one")] {
        let call = Call {
            bearer: Some(&c.token),
            protocol,
            body: None,
        };
        let answer = http("GET", &me, call).expect(426);
        assert_eq!(answer.error(), "upgrade_required");
        assert_eq!(answer.json()["max_protocol"], 1);
    }
    // No token, a malformed one, an unknown one.
    let unknown = harness::new_token();
    for token in [None, Some("nct_short"), Some(unknown.as_str())] {
        let call = Call {
            bearer: token,
            protocol: Some(harness::PROTOCOL_NOW),
            body: None,
        };
        let answer = http("GET", &me, call).expect(401);
        assert_eq!(answer.error(), "invalid_token");
    }
}

// ---------------------------------------------------------------------------
// 16. The work loop in this process, and a world for the desktop app

/// The kind of an event, for comparing orders.
fn kind(event: &Event) -> &'static str {
    match event {
        Event::Recovered { .. } => "recovered",
        Event::Claimed { .. } => "claimed",
        Event::NoStar { .. } => "no_star",
        Event::Downloading { .. } => "downloading",
        Event::Downloaded { .. } => "downloaded",
        Event::Searching { .. } => "searching",
        Event::Analysed { .. } => "analysed",
        Event::Sent { .. } => "sent",
        Event::GaveBack { .. } => "gave_back",
        Event::Dropped { .. } => "dropped",
        Event::Waiting { .. } => "waiting",
        Event::ComputeOff { .. } => "compute_off",
        Event::ComputeBack => "compute_back",
        Event::Stopping { .. } => "stopping",
        Event::Note(_) => "note",
    }
}

/// The assignment an event is about, if it is about one.
fn assignment(event: &Event) -> Option<uuid::Uuid> {
    match event {
        Event::Claimed { id, .. }
        | Event::Downloading { id, .. }
        | Event::Downloaded { id, .. }
        | Event::Searching { id, .. }
        | Event::Analysed { id, .. }
        | Event::Sent { id, .. }
        | Event::GaveBack { id, .. }
        | Event::Dropped { id, .. } => Some(*id),
        _ => None,
    }
}

/// Where the desktop app's tests keep recorded events.
const EVENT_FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../naturae-app/tests/fixtures/events"
);

/// The work loop run inside this test through the `naturae-client` library,
/// as the desktop app runs it, against the real site: one campaign of three
/// stars (pi Mensae and two quiet ones), `--no-wait`. Every star goes
/// through the same events in the same order; each report is the engine's
/// own and its digest is the one the site stored. With
/// `E2E_WRITE_FIXTURES=1` the events (light-curve bytes replaced by their
/// SHA-256) and the computer's `me` afterwards are written as the app's
/// test fixtures.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_library_drives_the_loop() {
    let w = World::start("library");
    let stars = [pi_men(), quiet(31), quiet(32)];
    for star in &stars {
        w.bucket.put(star);
    }
    let verifier = w.verifier();
    w.upload_campaign_titled(
        &verifier,
        "e2e-library",
        "Known planets, end-to-end test",
        &stars.iter().collect::<Vec<_>>(),
        2,
        0,
    );
    let c = w.volunteer();
    let api = HttpCoordinator::new(&w.server(), Some(c.token.clone())).unwrap();
    let settings = work::Settings {
        jobs: 1,
        limits: fetch::Limits {
            max_mbps: None,
            ..fetch::Limits::default()
        },
        once: false,
        max_tasks: None,
        no_wait: true,
        pause: work::Pause::default(),
        state_dir: c.state_dir.clone(),
        owner: api.fingerprint(),
    };
    let stop = AtomicBool::new(false);
    let seen: RefCell<Vec<(OffsetDateTime, Event)>> = RefCell::new(Vec::new());
    let observer = |event: &Event| {
        seen.borrow_mut()
            .push((OffsetDateTime::now_utc(), event.clone()))
    };
    let sleeper = |d| work::sleep_unless(d, &stop);
    let hooks = work::Hooks {
        sleeper: &sleeper,
        jitter: &|d| d / 2,
        now: &Instant::now,
        engine: work::default_engine(),
        analysis_limit: work::ANALYSIS_LIMIT,
        observer: &observer,
        thread_start: None,
    };
    let bucket = fetch::Bucket::local(&w.bucket.base());
    let summary = work::run_with(&api, &bucket, &settings, &stop, &hooks).expect("the run");
    assert_eq!(
        (
            summary.sent,
            summary.released,
            summary.dropped,
            summary.stopped
        ),
        (3, 0, 0, work::Stopped::NoWork)
    );
    let seen = seen.into_inner();
    let events: Vec<&Event> = seen.iter().map(|(_, e)| e).collect();
    note(&format!("{} events", events.len()));
    assert_eq!(kind(events[0]), "recovered");
    assert!(matches!(
        events.last(),
        Some(Event::NoStar { ending: true, .. })
    ));

    // Each star: the same events, in the same order.
    let mut ids: Vec<uuid::Uuid> = Vec::new();
    for event in &events {
        if let Event::Claimed { id, .. } = event {
            ids.push(*id);
        }
    }
    assert_eq!(ids.len(), 3);
    for id in &ids {
        let order: Vec<&str> = events
            .iter()
            .filter(|e| assignment(e) == Some(*id))
            .map(|e| kind(e))
            .collect();
        assert_eq!(
            order,
            [
                "claimed",
                "downloading",
                "downloaded",
                "searching",
                "analysed",
                "sent"
            ],
            "{id}"
        );
    }
    for event in &events {
        match event {
            // The bytes the engine got are the bucket's file.
            Event::Downloaded { tic, files, .. } => {
                let star = stars.iter().find(|s| s.tic == *tic).expect("a known star");
                assert_eq!(files.len(), 1);
                assert_eq!(sha256_hex(&files[0].1), star.sha256());
            }
            // The report is the engine's own, and the site stored its digest.
            Event::Analysed { tic, report, .. } => {
                let star = stars.iter().find(|s| s.tic == *tic).expect("a known star");
                let digest = sha256_hex(report.as_bytes());
                assert_eq!(digest, sha256_hex(honest_report(star).as_bytes()));
                let rows = copies("e2e-library", *tic);
                assert_eq!(rows.len(), 1, "{rows:?}");
                assert_eq!(rows[0].digest.as_deref(), Some(digest.as_str()));
            }
            _ => {}
        }
    }

    if std::env::var("E2E_WRITE_FIXTURES").as_deref() == Ok("1") {
        let dir = PathBuf::from(EVENT_FIXTURES);
        std::fs::create_dir_all(&dir).unwrap();
        let lines: String = seen
            .iter()
            .map(|(at, event)| Record::new(*at, event).to_line() + "\n")
            .collect();
        let me = serde_json::to_string_pretty(&api.me().expect("me")).unwrap() + "\n";
        for text in [&lines, &me] {
            assert!(!text.contains(&c.token), "a fixture holds the token");
            assert!(!text.contains(&verifier.token), "a fixture holds a token");
        }
        std::fs::write(dir.join("three-stars.jsonl"), lines).unwrap();
        std::fs::write(dir.join("three-stars.me.json"), me).unwrap();
        note(&format!("wrote the fixtures in {}", dir.display()));
    }
}

/// The pages the demo world's readers open before the app starts, most
/// read first, so that "most read" has an order to show. Each reader is a
/// `User-Agent` of its own: the site counts a page once per reader a day.
const DEMO_READS: [(&str, usize); 5] = [
    ("mechanics/gravitation-and-central-forces/keplers-laws", 5),
    (
        "astrophysics/observational-foundations/celestial-coordinates",
        4,
    ),
    ("thermodynamics/second-law/clausius-statement", 3),
    ("analysis/fourier-analysis-and-transforms/fourier-series", 2),
    ("thermodynamics/first-law/ideal-gas-processes", 1),
];

/// Opens the pages of [`DEMO_READS`] that the world's wiki has, as a few
/// readers. The site adds them to its counts within about a minute.
fn demo_readers(w: &World) {
    for (page, readers) in DEMO_READS {
        for reader in 0..readers {
            let answer = get_as(
                &w.url(&format!("/api/v1/pages/{page}")),
                &format!("demo-reader/{reader}"),
            );
            if answer.status != 200 {
                break;
            }
        }
    }
}

/// The demo wiki (`tools/e2e/wiki-demo`) served by the real site: the
/// pages the app's reading screens and its "How this works" links need,
/// a page of each status worded for the site's labels, the lists, the
/// search and a figure.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_demo_wiki_is_served() {
    let wiki = demo_wiki();
    let credits =
        std::fs::read_to_string(wiki.join("CREDITS.txt")).expect("the demo wiki's credit");
    assert!(credits.contains("Naturae, https://naturae.wiki, Naturae contributors, CC BY-SA 4.0"));
    let w = World::start_on("demo-wiki", Some(&wiki), |_| None);
    let get = |path: &str| http("GET", &w.url(path), Call::default());

    let kepler = "mechanics/gravitation-and-central-forces/keplers-laws";
    let page = get(&format!("/api/v1/pages/{kepler}")).expect(200).json();
    assert_eq!(page["id"], kepler);
    assert_eq!(page["title"], "Kepler's laws");
    assert_eq!(page["status"], "ai_draft");
    assert_eq!(page["subject"]["slug"], "physics");
    assert!(page["html"].as_str().unwrap().contains("application/x-tex"));
    assert_eq!(page["prerequisites"].as_array().unwrap().len(), 2);

    // One page of each status, as the site words them.
    let reviewed = get("/api/v1/pages/thermodynamics/second-law/clausius-statement")
        .expect(200)
        .json();
    assert_eq!(reviewed["status"], "reviewed");
    assert_eq!(reviewed["reviewed_by"], "A. Reviewer on 2026-12-01");
    let in_review = get("/api/v1/pages/thermodynamics/first-law/ideal-gas-processes")
        .expect(200)
        .json();
    assert_eq!(in_review["status"], "in_review");

    // Every page of the folder is served, by the API and as a web page.
    fn pages(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("the demo wiki") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pages(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "md") {
                let id = path.strip_prefix(root).unwrap().with_extension("");
                out.push(id.to_str().expect("a UTF-8 path").to_string());
            }
        }
    }
    let mut ids = Vec::new();
    pages(&wiki.join("content"), &wiki.join("content"), &mut ids);
    assert_eq!(ids.len(), 15, "{ids:?}");
    for id in &ids {
        get(&format!("/api/v1/pages/{id}")).expect(200);
        get(&format!("/{id}")).expect(200);
    }

    // The lists the app's Home reads.
    let subjects = get("/api/v1/subjects").expect(200).json();
    let count = |slug: &str| {
        subjects["subjects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["slug"] == slug)
            .map(|s| s["page_count"].as_u64().unwrap())
    };
    assert_eq!(count("mathematics"), Some(4));
    assert_eq!(count("physics"), Some(10));
    assert_eq!(count("astronomy"), Some(1));
    let physics = get("/api/v1/subjects/physics").expect(200).json();
    assert_eq!(physics["areas"].as_array().unwrap().len(), 2);
    let found = get("/api/search?q=kepler&limit=20").expect(200).json();
    assert_eq!(found["results"][0]["slug"], kepler);
    get("/api/v1/popular").expect(200);
    get("/figures/thermodynamics/first-law/four-processes.svg").expect(200);

    // The wiki's own macros reached the site: a formula that uses one is
    // rendered, not shown as an error.
    let gravitation =
        get("/api/v1/pages/mechanics/gravitation-and-central-forces/universal-gravitation")
            .expect(200)
            .json();
    assert!(
        !gravitation["html"]
            .as_str()
            .unwrap()
            .contains("katex-error")
    );
}

/// A world for the desktop app, kept until the app is done: a site, a
/// bucket with pi Mensae, twenty quiet stars and (with `E2E_DATA_DIR`) up
/// to `E2E_DEMO_REAL` real light curves (default 16), one campaign of them
/// that needs two copies, and a linked volunteer computer with a token
/// file. It writes the app's arguments to `world.env` in its folder.
///
/// Then, until a file `stop` appears there, it plays the other people of
/// the campaign with the program, one run at a time: a second volunteer
/// (another account, on a few computers in turn, so no computer comes near
/// the site's limit of claims per hour) does one star with `work --once
/// --no-wait`, then rests `E2E_DEMO_PACE` seconds (default 15); and when a
/// star with a signal waits for its check, the verifier checks it. So the
/// campaign's confirmed count and the app's agreement move while the app
/// is open, and the demo lasts several minutes. The verifier runs only
/// while a check waits: with none, it would take a plain copy, and a
/// verifier's copy settles a star alone.
///
/// `tools/e2e/app-demo.sh` starts it (with `E2E_APP_WORLD=1`) and the app;
/// with `E2E_APP_LINK=1` the app's computer starts unlinked and every code
/// the app asks for is approved here after a few seconds;
/// in a run of every scenario it does nothing, so `run.sh` never waits on
/// it.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/app-demo.sh"]
fn e2e_app_world() {
    if std::env::var("E2E_APP_WORLD").as_deref() != Ok("1") {
        note("e2e_app_world: not asked for (E2E_APP_WORLD=1); nothing to do");
        return;
    }
    let w = World::start("app-world");
    // With the demo wiki (`E2E_CONTENT_DIR`), a few readers before the app.
    demo_readers(&w);
    let real = std::env::var("E2E_DEMO_REAL")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(16);
    let pace = Duration::from_secs(
        std::env::var("E2E_DEMO_PACE")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(15),
    );
    let mut stars = vec![pi_men()];
    stars.extend((41..61).map(quiet));
    stars.extend(harness::real_stars(real));
    for star in &stars {
        w.bucket.put(star);
    }
    let verifier = w.verifier();
    w.upload_campaign_titled(
        &verifier,
        "demo-known-planets",
        "Demo campaign on this computer",
        &stars.iter().collect::<Vec<_>>(),
        2,
        0,
    );
    // With E2E_APP_LINK=1 (`app-demo.sh --link-by-code`) the app's computer
    // is not linked: the app asks the site for a code itself, and this
    // world approves it by SQL for `owner`, as `e2e_link_by_code` does, in
    // place of the signed-in browser.
    let link_by_code = std::env::var("E2E_APP_LINK").as_deref() == Ok("1");
    let owner = w.account();
    let args = if link_by_code {
        let (token_file, state_dir) = w.computer_paths();
        let path = |p: &std::path::Path| p.to_str().expect("a UTF-8 path").to_string();
        vec![
            "--server".to_string(),
            w.server(),
            "--bucket".to_string(),
            w.bucket.base(),
            "--token-file".to_string(),
            path(&token_file),
            "--state-dir".to_string(),
            path(&state_dir),
        ]
    } else {
        w.app_args(&w.computer(owner, false))
    };
    // One `NAME='value'` per line, for a POSIX shell to read: the values
    // are the harness's own loopback addresses and paths.
    let mut env = String::new();
    for (name, value) in [
        ("DEMO_SERVER", &args[1]),
        ("DEMO_BUCKET", &args[3]),
        ("DEMO_TOKEN_FILE", &args[5]),
        ("DEMO_STATE_DIR", &args[7]),
    ] {
        assert!(!value.contains('\''), "{value}");
        env.push_str(&format!("{name}='{value}'\n"));
    }
    let file = w.dir.join("world.env");
    std::fs::write(w.dir.join("world.env.part"), env).unwrap();
    std::fs::rename(w.dir.join("world.env.part"), &file).unwrap();
    note(&format!(
        "demo world ready: {} stars; the app's arguments: {}",
        stars.len(),
        args.join(" ")
    ));
    // The second volunteer: one account, three computers taken in turn.
    let other = w.account();
    let others: Vec<Computer> = (0..3).map(|_| w.computer(other, false)).collect();
    // A star with a signal that no verifier has taken yet.
    let check_waits = || {
        sql_count(
            "select count(*) from compute_tasks t where t.state = 'verifying' \
             and not exists (select 1 from compute_assignments a \
                 where a.task_id = t.id and a.role = 'verify')",
        ) > 0
    };
    let stop = w.dir.join("stop");
    // The app goes first: the second volunteer starts after one rest.
    let mut next = Instant::now() + pace;
    let mut turn = 0;
    let mut busy: Option<(Running, &str)> = None;
    while !stop.exists() {
        if link_by_code {
            // A code is approved once it has been on the screen for a few
            // seconds, so that the window is seen waiting first.
            let approved = sql(&format!(
                "update compute_links set account_id = '{owner}', approved_at = now() \
                 where approved_at is null and denied_at is null and created_at < now() - interval '5 seconds' \
                 returning label"
            ));
            for row in approved {
                note(&format!(
                    "demo world: approved the link of \"{}\"",
                    row.first().map_or("", String::as_str)
                ));
            }
        }
        let ended = busy.as_mut().map(|(running, _)| running.ended());
        match ended {
            Some(false) => {}
            Some(true) => {
                let (running, who) = busy.take().expect("a run");
                let done = running.finish();
                let last = done.stderr.lines().last().unwrap_or("").to_string();
                note(&format!(
                    "demo world: {who} ended ({:?}): {last}",
                    done.code
                ));
                // A check comes next without a rest; a copy rests first.
                if who == "the second volunteer" {
                    next = Instant::now() + pace;
                }
            }
            None if check_waits() => {
                let run = Running::spawn(w.work(&verifier, &["--once", "--no-wait"]));
                busy = Some((run, "the verifier"));
            }
            None if Instant::now() >= next => {
                let computer = &others[turn % others.len()];
                turn += 1;
                let run = Running::spawn(w.work(computer, &["--once", "--no-wait"]));
                busy = Some((run, "the second volunteer"));
            }
            None => {}
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // Dropping a run kills it.
    drop(busy);
    note("demo world: stop asked; cleaning up");
}

/// The phone app's library (`naturae-mobile`, through the same calls the
/// app's module makes) against the real site: a link by code, approved by
/// SQL as above, then one star searched and sent.
#[test]
#[ignore = "needs the site and a database: run tools/e2e/run.sh"]
fn e2e_phone_links_and_searches() {
    use naturae_mobile::{Compute, Config, Ended, LinkState, Phase, Share};

    let w = World::start("phone");
    let star = pi_men();
    w.bucket.put(&star);
    let verifier = w.verifier();
    w.upload_campaign(&verifier, "e2e-phone", &[&star], 1, 0);
    let owner = w.account();

    let app_dir = w.dir.join("phone");
    let phone = Compute::new(Config {
        app_dir: app_dir.display().to_string(),
        server: Some(w.server()),
        bucket: Some(w.bucket.base()),
    })
    .expect("the phone's library");
    assert!(!phone.is_linked().unwrap());

    let deadline = || Instant::now() + Duration::from_secs(60);
    phone.link_begin("e2e phone".into());
    let until = deadline();
    let code = loop {
        match phone.link_state() {
            LinkState::Code {
                user_code, page, ..
            } => break (user_code, page),
            LinkState::Asking | LinkState::Idle => {}
            other => panic!("unexpected link state {other:?}"),
        }
        assert!(Instant::now() < until, "no code came");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(code.1, format!("{}link", w.server()));
    approve_link("e2e phone", owner);
    let until = deadline();
    loop {
        match phone.link_state() {
            LinkState::Linked { label } => {
                assert_eq!(label, "e2e phone");
                break;
            }
            LinkState::Code { .. } => {}
            other => panic!("unexpected link state {other:?}"),
        }
        assert!(Instant::now() < until, "the link was never confirmed");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(phone.is_linked().unwrap());

    phone
        .start(Share {
            jobs: 1,
            max_mbps: None,
            max_seconds: Some(300),
            max_stars: Some(1),
            daily_bytes: Some(1_000_000_000),
            no_wait: true,
        })
        .expect("the search starts");
    assert!(phone.wait(300_000), "the search did not end");
    let status = phone.status();
    note(&format!("phone: {status:?}"));
    assert_eq!(status.ended, Some(Ended::Stopped));
    assert_eq!(status.phase, Phase::Idle);
    assert_eq!((status.analysed, status.sent), (1, 1));
    assert_eq!(status.tic, Some(star.tic));
    assert!(status.run_bytes > 0 && status.today_bytes >= status.run_bytes);
    assert!(!phone.log_since(0).is_empty());

    let rows = copies("e2e-phone", star.tic);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].submitted);
    assert_eq!(rows[0].account, Some(owner.to_string()));
    let client = sql_one(&format!(
        "select client from compute_assignments a join compute_tasks t on t.id = a.task_id \
         where t.tic = {} and a.account_id = '{owner}'",
        star.tic
    ));
    // The name is fixed once per process: alone, this scenario's process is
    // the phone's (`naturae-mobile`); after other scenarios it is the
    // command line's, which named it first.
    assert_eq!(client, naturae_client::api::client_info().client);
}
