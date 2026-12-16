//! Wire format, validation rules and result checks of `transit-protocol`.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt::Debug;
use time::macros::datetime;
use transit_protocol::*;
use uuid::Uuid;

const PIMEN_KEY: &str = "tess/public/tid/s0001/0000/0002/6113/6679/\
                         tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";

/// A named change to a valid value, which must then be refused.
type Case<T> = (&'static str, Box<dyn Fn(&mut T)>);

fn uuid(s: &str) -> Uuid {
    Uuid::parse_str(s).unwrap()
}

fn client() -> ClientInfo {
    ClientInfo {
        client: "naturae-transits 0.2.0".into(),
        engine: "transit-core 0.4.0".into(),
        platform: "macos-aarch64".into(),
    }
}

const PARAMS: &str = r#"{"min_points":500,"clip_sigma":5.0}"#;

fn task() -> Task {
    Task {
        id: uuid("5a1e0000-0000-4000-8000-000000000001"),
        role: Role::Copy,
        campaign: "known-planets-test-1".into(),
        tic: 261136679,
        sectors: vec![1],
        engine: "transit-core 0.4.0".into(),
        params: PARAMS.into(),
        deadline: datetime!(2026-12-12 10:00:00 UTC),
        experimental: true,
    }
}

fn report(tic: u64, sectors: &[u16], params: &str, engine: &str) -> String {
    let sectors: Vec<String> = sectors
        .iter()
        .map(|s| {
            format!(r#"{{"sector":{s},"sha256":"{s:064}","status":"Analysed","n_points":10}}"#)
        })
        .collect();
    format!(
        r#"{{"algorithm":"{engine}","params":{params},"tic":{tic},"sectors":[{}],"periodic":[{{"sector":1,"period_days":1.5}}],"dips":[]}}"#,
        sectors.join(",")
    )
}

fn submission() -> ResultSubmission {
    let text = report(261136679, &[1], PARAMS, "transit-core 0.4.0");
    ResultSubmission {
        client: client(),
        report_sha256: sha256_hex(text.as_bytes()),
        report: text,
        missing_sectors: vec![],
        files: vec![FileDigest {
            sector: 1,
            key: PIMEN_KEY.into(),
            sha256: format!("{:064}", 1),
            bytes: 2039040,
        }],
        wall_seconds: 3.1,
    }
}

fn golden<T: Serialize + DeserializeOwned + PartialEq + Debug>(name: &str, example: &T) {
    let path = format!("{}/tests/golden/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = serde_json::to_string_pretty(example).unwrap() + "\n";
    if std::env::var_os("BLESS_GOLDEN").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let file = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, file, "{name}: serialisation differs from the file");
    let parsed: T = serde_json::from_str(&file).unwrap();
    assert_eq!(&parsed, example, "{name}: parsing differs from the example");
}

#[test]
fn golden_link_request() {
    golden(
        "link_request",
        &LinkRequest {
            device: "Ada's MacBook Pro".into(),
            scope: Scope::Volunteer,
            client: client(),
        },
    );
}

#[test]
fn golden_link_start() {
    golden(
        "link_start",
        &LinkStart {
            device_code: "d".repeat(43),
            user_code: "WDJB-MJHT".into(),
            verification_uri: "https://naturae.wiki/link".into(),
            verification_uri_complete: "https://naturae.wiki/link?code=WDJB-MJHT".into(),
            expires_in: 600,
            interval: 5,
        },
    );
}

#[test]
fn golden_link_granted() {
    golden(
        "link_granted",
        &LinkGranted {
            token: format!("nct_{}", "t".repeat(43)),
            device_id: uuid("0b6f0000-0000-4000-8000-000000000002"),
            scope: Scope::Verifier,
        },
    );
}

#[test]
fn golden_claim_request() {
    // Without a key: the message of programs older than the key, unchanged.
    golden(
        "claim_request",
        &ClaimRequest {
            client: client(),
            claim_key: None,
        },
    );
}

#[test]
fn golden_claim_request_with_key() {
    golden(
        "claim_request_with_key",
        &ClaimRequest {
            client: client(),
            claim_key: Some(uuid("6f1c2a4e-0000-4000-8000-000000000003")),
        },
    );
}

#[test]
fn claim_request_without_key_reads_as_none() {
    let old = r#"{"client":{"client":"naturae-transits 0.1.0","engine":"transit-core 0.4.0","platform":"linux-x86_64"}}"#;
    let parsed: ClaimRequest = serde_json::from_str(old).unwrap();
    assert_eq!(parsed.claim_key, None);
    // And a request without a key is written without the field.
    let text = serde_json::to_string(&parsed).unwrap();
    assert!(!text.contains("claim_key"), "{text}");
}

#[test]
fn golden_claim_task() {
    golden(
        "claim_task",
        &ClaimResponse {
            task: Some(task()),
            retry_after: None,
        },
    );
}

#[test]
fn golden_claim_none() {
    golden(
        "claim_none",
        &ClaimResponse {
            task: None,
            retry_after: Some(900),
        },
    );
}

#[test]
fn golden_release_request() {
    golden(
        "release_request",
        &ReleaseRequest {
            reason: ReleaseReason::BadFile,
        },
    );
}

#[test]
fn golden_result_submission() {
    golden("result_submission", &submission());
}

#[test]
fn golden_result_receipt() {
    golden(
        "result_receipt",
        &ResultReceipt {
            status: ReceiptStatus::Duplicate,
        },
    );
}

#[test]
fn golden_me() {
    golden(
        "me",
        &MeResponse {
            device: MeDevice {
                id: uuid("0b6f0000-0000-4000-8000-000000000002"),
                label: "Ada's MacBook Pro".into(),
                scope: Scope::Volunteer,
            },
            account: MeAccount { name: "Ada".into() },
            stars_analysed: 12,
            results_pending: 1,
            results_agreed: 10,
            results_outvoted: 0,
            signals: 2,
            experimental: true,
            campaigns: vec![CampaignProgress {
                name: "known-planets-test-1".into(),
                title: "Test: known planets".into(),
                experimental: true,
                tasks: 100,
                done: 40,
            }],
            live: vec![LiveAssignment {
                id: uuid("5a1e0000-0000-4000-8000-000000000001"),
                tic: 261136679,
                campaign: "known-planets-test-1".into(),
                deadline: datetime!(2026-12-12 10:00:00 UTC),
            }],
        },
    );
}

#[test]
fn me_without_live_reads_as_empty() {
    // The answer of a site older than `live`.
    let mut value = serde_json::to_value(MeResponse {
        device: MeDevice {
            id: uuid("0b6f0000-0000-4000-8000-000000000002"),
            label: "e2e".into(),
            scope: Scope::Volunteer,
        },
        account: MeAccount { name: "A".into() },
        stars_analysed: 0,
        results_pending: 0,
        results_agreed: 0,
        results_outvoted: 0,
        signals: 0,
        experimental: false,
        campaigns: vec![],
        live: vec![],
    })
    .unwrap();
    value.as_object_mut().unwrap().remove("live");
    let parsed: MeResponse = serde_json::from_value(value).unwrap();
    assert!(parsed.live.is_empty());
}

fn campaign() -> CampaignFile {
    CampaignFile {
        name: "known-planets-test-1".into(),
        title: "Test: known planets".into(),
        engine: "transit-core 0.4.0".into(),
        params: PARAMS.into(),
        copies: 2,
        verify_permille: 100,
        deadline_hours: 72,
        priority: 0,
        experimental: true,
        tasks: vec![
            CampaignTask {
                tic: 261136679,
                sectors: vec![1],
                priority: 0,
            },
            CampaignTask {
                tic: 25155310,
                sectors: vec![12],
                priority: 5,
            },
        ],
    }
}

#[test]
fn golden_campaign_file() {
    golden("campaign_file", &campaign());
}

#[test]
fn golden_error_upgrade_required() {
    golden(
        "error_upgrade_required",
        &ErrorBody {
            error: ErrorCode::UpgradeRequired,
            reason: None,
            min_protocol: Some(2),
            max_protocol: Some(3),
            engines: vec![],
        },
    );
}

#[test]
fn golden_error_engine_mismatch() {
    golden(
        "error_engine_mismatch",
        &ErrorBody {
            error: ErrorCode::EngineMismatch,
            reason: None,
            min_protocol: None,
            max_protocol: None,
            engines: vec!["transit-core 0.4.0".into()],
        },
    );
}

#[test]
fn unknown_fields_are_ignored() {
    let mut value = serde_json::to_value(task()).unwrap();
    value["files_hint"] = serde_json::json!(["a", "b"]);
    let parsed: Task = serde_json::from_value(value).unwrap();
    assert_eq!(parsed, task());
}

#[test]
fn unknown_error_code_is_unknown() {
    let body: ErrorBody = serde_json::from_str(r#"{"error":"brand_new"}"#).unwrap();
    assert_eq!(body.error, ErrorCode::Unknown);
}

#[test]
fn task_validate_accepts_example() {
    assert_eq!(task().validate(), Ok(()));
}

#[test]
fn task_validate_rejects() {
    let cases: Vec<Case<Task>> = vec![
        ("tic 0", Box::new(|t| t.tic = 0)),
        ("tic max+1", Box::new(|t| t.tic = MAX_TIC + 1)),
        ("empty sectors", Box::new(|t| t.sectors = vec![])),
        ("descending", Box::new(|t| t.sectors = vec![2, 1])),
        ("duplicate", Box::new(|t| t.sectors = vec![1, 1])),
        ("sector 0", Box::new(|t| t.sectors = vec![0])),
        ("sector 1000", Box::new(|t| t.sectors = vec![1000])),
        ("121 sectors", Box::new(|t| t.sectors = (1..=121).collect())),
        (
            "campaign space",
            Box::new(|t| t.campaign = "Bad Name".into()),
        ),
        ("campaign upper", Box::new(|t| t.campaign = "Bad".into())),
        (
            "campaign dash first",
            Box::new(|t| t.campaign = "-a".into()),
        ),
        ("campaign empty", Box::new(|t| t.campaign = String::new())),
        ("campaign 65", Box::new(|t| t.campaign = "a".repeat(65))),
        ("engine newline", Box::new(|t| t.engine = "a\nb".into())),
        ("engine empty", Box::new(|t| t.engine = String::new())),
        ("engine 65", Box::new(|t| t.engine = "a".repeat(65))),
        ("engine non-ascii", Box::new(|t| t.engine = "é".into())),
        ("params array", Box::new(|t| t.params = "[1]".into())),
        ("params garbage", Box::new(|t| t.params = "{".into())),
        (
            "params 16 KiB",
            Box::new(|t| t.params = format!("{{\"a\":\"{}\"}}", "x".repeat(MAX_PARAMS_BYTES))),
        ),
    ];
    for (name, change) in cases {
        let mut t = task();
        change(&mut t);
        assert!(t.validate().is_err(), "{name} was accepted");
    }
    let mut t = task();
    t.campaign = "a".repeat(64);
    t.sectors = (1..=120).collect();
    t.tic = MAX_TIC;
    assert_eq!(t.validate(), Ok(()));
}

#[test]
fn campaign_validate_accepts_example() {
    assert_eq!(campaign().validate(), Ok(()));
}

#[test]
fn campaign_validate_rejects_duplicate_tic_and_zero_tasks() {
    let mut c = campaign();
    c.tasks.clear();
    assert!(c.validate().is_err());
    let mut c = campaign();
    c.tasks[1].tic = c.tasks[0].tic;
    assert!(c.validate().is_err());
}

#[test]
fn campaign_validate_rejects() {
    let cases: Vec<Case<CampaignFile>> = vec![
        ("copies 0", Box::new(|c| c.copies = 0)),
        ("copies 4", Box::new(|c| c.copies = 4)),
        ("permille", Box::new(|c| c.verify_permille = 1001)),
        ("hours 0", Box::new(|c| c.deadline_hours = 0)),
        ("hours 337", Box::new(|c| c.deadline_hours = 337)),
        ("title empty", Box::new(|c| c.title = String::new())),
        ("title 121", Box::new(|c| c.title = "t".repeat(121))),
        ("title control", Box::new(|c| c.title = "a\u{7}b".into())),
        ("name", Box::new(|c| c.name = "Bad Name".into())),
        ("engine", Box::new(|c| c.engine = "a\nb".into())),
        ("params", Box::new(|c| c.params = "[]".into())),
        ("bad task", Box::new(|c| c.tasks[0].sectors = vec![2, 1])),
    ];
    for (name, change) in cases {
        let mut c = campaign();
        change(&mut c);
        assert!(c.validate().is_err(), "{name} was accepted");
    }
    let mut c = campaign();
    c.tasks = (1..=MAX_CAMPAIGN_TASKS as u64 + 1)
        .map(|tic| CampaignTask {
            tic,
            sectors: vec![1],
            priority: 0,
        })
        .collect();
    assert!(c.validate().is_err());
    c.tasks.pop();
    assert_eq!(c.validate(), Ok(()));
}

#[test]
fn sector_prefix_layout() {
    assert_eq!(
        sector_prefix(261136679, 1).as_deref(),
        Some("tess/public/tid/s0001/0000/0002/6113/6679/")
    );
    assert_eq!(
        sector_prefix(25155310, 12).as_deref(),
        Some("tess/public/tid/s0012/0000/0000/2515/5310/")
    );
}

#[test]
fn sector_prefix_does_not_panic_on_long_tics() {
    assert!(sector_prefix(9_999_999_999_999_999, 1).is_some());
    assert_eq!(sector_prefix(10_000_000_000_000_000, 1), None);
    assert_eq!(sector_prefix(u64::MAX, u16::MAX), None);
}

#[test]
fn light_curve_key_rules() {
    let p = "tess/public/tid/s0001/0000/0002/6113/6679/";
    let name = "tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";
    let key = format!("{p}{name}");
    assert!(valid_light_curve_key(&key, 261136679, 1));
    let refused = [
        key.replace("-s0001-", "-s0002-"),
        key.replace("0000000261136679", "0000000261136670"),
        key.replace("-s_lc.fits", "-s_dvt.fits"),
        key.replace("-s_lc.fits", "-a_fast-lc.fits"),
        format!("{p}../{name}"),
        format!("{p}%2F{name}"),
        format!("{key}?x=1"),
        format!("/{key}"),
        format!("tess/public/tid/s0002/0000/0002/6113/6679/{name}"),
        format!("{p}tess201820604585-s0001-0000000261136679-0120-s_lc.fits"),
        format!("{p}tess2018206045859-s0001-0000000261136679-012a-s_lc.fits"),
        format!("{p}tess2018206045859-s0001-0000000261136679-0120-s_lc.fits\n"),
    ];
    for bad in &refused {
        assert!(!valid_light_curve_key(bad, 261136679, 1), "{bad}");
    }
    assert!(!valid_light_curve_key(&key, 261136679, 2));
    assert!(!valid_light_curve_key(&key, 1, 1));
    assert!(!valid_light_curve_key(&key, u64::MAX, 1));
    assert!(!valid_light_curve_key(&key, 261136679, u16::MAX));
    assert!(!valid_light_curve_key(&key, 0, 1));
}

#[test]
fn clean_label_rules() {
    assert_eq!(clean_label("A\u{0}B\u{7}C\n"), "ABC");
    assert_eq!(clean_label("Mac\u{202E}Book"), "MacBook");
    assert_eq!(
        clean_label("a\u{2066}b\u{2069}c\u{200E}d\u{200F}e"),
        "abcde"
    );
    assert_eq!(clean_label(&"x".repeat(70)), "x".repeat(60));
    assert_eq!(clean_label("   "), "Computer");
    assert_eq!(clean_label(""), "Computer");
    assert_eq!(clean_label("\u{202E}"), "Computer");
    assert_eq!(clean_label("  Home PC  "), "Home PC");
    // Cutting at 60 characters must not leave trailing space.
    assert_eq!(
        clean_label(&format!("{} y", "x".repeat(59))),
        "x".repeat(59)
    );
}

/// Engine reports kept beside these tests, so that a vendored copy of the
/// crate (see `tools/sync-protocol.sh`) runs them without the engine.
fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/reports/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn report_fixtures_match_the_engine_copies() {
    // In the engine's repository only; a vendored copy has no engine beside it.
    let engine = format!(
        "{}/../transit-core/tests/fixtures",
        env!("CARGO_MANIFEST_DIR")
    );
    if !std::path::Path::new(&engine).is_dir() {
        return;
    }
    for name in ["pimen_s0001_report_0.2.json", "pimen_s0001_report_0.3.json"] {
        let original = std::fs::read_to_string(format!("{engine}/{name}")).unwrap();
        assert_eq!(fixture(name), original, "{name}");
    }
}

#[test]
fn envelope_reads_engine_reports() {
    for name in ["pimen_s0001_report_0.2.json", "pimen_s0001_report_0.3.json"] {
        let text = fixture(name);
        let env = parse_envelope(&text).unwrap();
        assert_eq!(env.tic, 261136679, "{name}");
        assert_eq!(env.sectors.len(), 1);
        assert_eq!(env.sectors[0].sector, 1);
        assert!(env.algorithm.starts_with("transit-core 0."), "{name}");
        assert!(env.params.get().starts_with('{'));
        assert_eq!(env.signals(), env.periodic.len() + env.dips.len());
        assert!(env.signals() > 0);
    }
}

#[test]
fn envelope_ignores_new_engine_fields() {
    let text = r#"{"algorithm":"transit-core 9.0.0","params":{"a":1},"tic":5,
        "sectors":[{"sector":2,"sha256":"ab","status":"Analysed","noise_factor":2.0}],
        "periodic":[],"dips":[{"sector":2,"new":1}],
        "variables":[{"x":1}],"noise_factor":1.5,"something_new":{"a":[1]}}"#;
    let env = parse_envelope(text).unwrap();
    assert_eq!(env.signals(), 1);
    assert_eq!(env.params.get(), r#"{"a":1}"#);
}

#[test]
fn envelope_refuses_what_is_not_a_report() {
    for bad in ["", "[]", "{}", "null", r#"{"algorithm":"x"}"#] {
        assert!(parse_envelope(bad).is_err(), "{bad}");
    }
    // A repeated field is ambiguous: refuse it.
    let dup = r#"{"algorithm":"x","algorithm":"y","params":{},"tic":1,"sectors":[],"periodic":[],"dips":[]}"#;
    assert!(parse_envelope(dup).is_err());
}

fn spec_of<'a>(sectors: &'a [u16]) -> TaskSpec<'a> {
    TaskSpec {
        tic: 261136679,
        sectors,
        engine: "transit-core 0.4.0",
        params: PARAMS,
    }
}

fn refusal(sub: &ResultSubmission, sectors: &[u16]) -> Refusal {
    check_submission(&spec_of(sectors), sub).unwrap_err()
}

/// A submission whose report is `text`, with the digest recomputed.
fn with_report(text: String) -> ResultSubmission {
    let mut sub = submission();
    sub.report_sha256 = sha256_hex(text.as_bytes());
    sub.report = text;
    sub
}

#[test]
fn check_submission_accepts_valid() {
    let sub = submission();
    let env = check_submission(&spec_of(&[1]), &sub).unwrap();
    assert_eq!(env.signals(), 1);
    assert_eq!(env.tic, 261136679);
}

#[test]
fn check_submission_too_large() {
    let mut sub = submission();
    sub.report.push_str(&" ".repeat(MAX_REPORT_BYTES));
    assert_eq!(refusal(&sub, &[1]), Refusal::TooLarge);
    assert_eq!(Refusal::TooLarge.code(), "too_large");
}

#[test]
fn check_submission_digest_mismatch() {
    let mut sub = submission();
    sub.report_sha256 = "0".repeat(64);
    assert_eq!(refusal(&sub, &[1]), Refusal::DigestMismatch);
    let mut sub = submission();
    sub.report_sha256 = sub.report_sha256.to_uppercase();
    assert_eq!(refusal(&sub, &[1]), Refusal::DigestMismatch);
    let mut sub = submission();
    sub.report_sha256.pop();
    assert_eq!(refusal(&sub, &[1]), Refusal::DigestMismatch);
    let mut sub = submission();
    sub.report.push(' ');
    assert_eq!(refusal(&sub, &[1]), Refusal::DigestMismatch);
    assert_eq!(Refusal::DigestMismatch.code(), "digest_mismatch");
}

#[test]
fn check_submission_bad_report() {
    assert_eq!(refusal(&with_report("{".into()), &[1]), Refusal::BadReport);
    assert_eq!(refusal(&with_report("[]".into()), &[1]), Refusal::BadReport);
    assert_eq!(Refusal::BadReport.code(), "bad_report");
}

#[test]
fn check_submission_wrong_engine() {
    let text = report(261136679, &[1], PARAMS, "transit-core 0.3.0");
    assert_eq!(refusal(&with_report(text), &[1]), Refusal::WrongEngine);
    let mut sub = submission();
    sub.client.engine = "transit-core 0.3.0".into();
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongEngine);
    assert_eq!(Refusal::WrongEngine.code(), "wrong_engine");
}

#[test]
fn check_submission_wrong_params() {
    let text = report(
        261136679,
        &[1],
        r#"{"min_points":501,"clip_sigma":5.0}"#,
        "transit-core 0.4.0",
    );
    assert_eq!(refusal(&with_report(text), &[1]), Refusal::WrongParams);
    assert_eq!(Refusal::WrongParams.code(), "wrong_params");
}

#[test]
fn wrong_params_by_one_byte() {
    let text = report(
        261136679,
        &[1],
        r#"{"min_points":500, "clip_sigma":5.0}"#,
        "transit-core 0.4.0",
    );
    assert_eq!(refusal(&with_report(text), &[1]), Refusal::WrongParams);
}

#[test]
fn check_submission_wrong_star() {
    let text = report(261136680, &[1], PARAMS, "transit-core 0.4.0");
    assert_eq!(refusal(&with_report(text), &[1]), Refusal::WrongStar);
    assert_eq!(Refusal::WrongStar.code(), "wrong_star");
}

#[test]
fn check_submission_wrong_sectors() {
    // Report names a sector the task does not have.
    let text = report(261136679, &[1, 2], PARAMS, "transit-core 0.4.0");
    assert_eq!(refusal(&with_report(text), &[1]), Refusal::WrongSectors);
    // A task sector is neither analysed nor declared missing.
    assert_eq!(refusal(&submission(), &[1, 2]), Refusal::WrongSectors);
    // Missing sector overlapping an analysed one.
    let mut sub = submission();
    sub.missing_sectors = vec![1];
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongSectors);
    // Missing sectors not ascending.
    let mut sub = submission();
    sub.missing_sectors = vec![3, 2];
    assert_eq!(refusal(&sub, &[1, 2, 3]), Refusal::WrongSectors);
    // Missing sector outside the task.
    let mut sub = submission();
    sub.missing_sectors = vec![9];
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongSectors);
    // Report sectors out of order.
    let text = report(261136679, &[2, 1], PARAMS, "transit-core 0.4.0");
    assert_eq!(refusal(&with_report(text), &[1, 2]), Refusal::WrongSectors);
    assert_eq!(Refusal::WrongSectors.code(), "wrong_sectors");
}

#[test]
fn check_submission_accepts_missing_sectors() {
    let mut sub = submission();
    sub.missing_sectors = vec![2];
    assert!(check_submission(&spec_of(&[1, 2]), &sub).is_ok());
}

#[test]
fn check_submission_wrong_files() {
    let mut sub = submission();
    sub.files[0].sha256 = "f".repeat(64);
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongFiles);
    let mut sub = submission();
    sub.files.clear();
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongFiles);
    let mut sub = submission();
    sub.files[0].key = sub.files[0].key.replace("-s0001-", "-s0002-");
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongFiles);
    let mut sub = submission();
    sub.files[0].sector = 2;
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongFiles);
    let mut sub = submission();
    sub.files.push(sub.files[0].clone());
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongFiles);
    assert_eq!(Refusal::WrongFiles.code(), "wrong_files");
}

#[test]
fn files_out_of_order() {
    let text = report(261136679, &[1, 2], PARAMS, "transit-core 0.4.0");
    let mut sub = with_report(text);
    let key2 = PIMEN_KEY
        .replace("s0001/", "s0002/")
        .replace("-s0001-", "-s0002-");
    let file = |sector: u16, key: &str| FileDigest {
        sector,
        key: key.to_string(),
        sha256: format!("{sector:064}"),
        bytes: 1,
    };
    sub.files = vec![file(1, PIMEN_KEY), file(2, &key2)];
    assert!(check_submission(&spec_of(&[1, 2]), &sub).is_ok());
    sub.files.reverse();
    assert_eq!(refusal(&sub, &[1, 2]), Refusal::WrongFiles);
}

#[test]
fn check_submission_bad_timing() {
    for bad in [f64::NAN, f64::INFINITY, -1.0, 2_592_000.5] {
        let mut sub = submission();
        sub.wall_seconds = bad;
        assert_eq!(refusal(&sub, &[1]), Refusal::BadTiming, "{bad}");
    }
    for good in [0.0, 2_592_000.0] {
        let mut sub = submission();
        sub.wall_seconds = good;
        assert!(check_submission(&spec_of(&[1]), &sub).is_ok(), "{good}");
    }
    assert_eq!(Refusal::BadTiming.code(), "bad_timing");
}

#[test]
fn protocol_range() {
    assert!(protocol_supported(1));
    assert!(!protocol_supported(0));
    assert!(!protocol_supported(2));
}

#[test]
fn constants_match_the_plan() {
    assert_eq!(PROTOCOL_HEADER, "Naturae-Compute-Protocol");
    assert_eq!(TOKEN_PREFIX, "nct_");
    assert_eq!(BUCKET, "https://stpubdata.s3.amazonaws.com/");
    assert_eq!(MAX_TIC, 9_999_999_999);
    assert_eq!(MAX_SECTOR, 999);
    assert_eq!(MAX_SECTORS, 120);
    assert_eq!(MAX_REPORT_BYTES, 1 << 20);
}

#[test]
fn sha256_is_lowercase_hex() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn granted_token_is_redacted_in_debug() {
    let g = LinkGranted {
        token: format!("nct_{}", "t".repeat(43)),
        device_id: Uuid::nil(),
        scope: Scope::Volunteer,
    };
    let shown = format!("{g:?}");
    assert!(!shown.contains("ttttt"), "{shown}");
    assert!(shown.contains("<redacted>"));
    let s = LinkStart {
        device_code: "secretsecret".into(),
        user_code: "WDJB-MJHT".into(),
        verification_uri: String::new(),
        verification_uri_complete: String::new(),
        expires_in: 1,
        interval: 1,
    };
    let shown = format!("{s:?}");
    assert!(
        !shown.contains("secretsecret") && !shown.contains("WDJB"),
        "{shown}"
    );
    let p = PollRequest {
        device_code: "secretsecret".into(),
    };
    assert!(!format!("{p:?}").contains("secretsecret"));
}

// -- tightened rules (security review) ----------------------------------------

#[test]
fn check_submission_refuses_a_report_with_no_sector() {
    // Every sector missing: not a result (the client gives such a task back).
    let text = report(261136679, &[], PARAMS, "transit-core 0.4.0").replace(
        r#""periodic":[{"sector":1,"period_days":1.5}]"#,
        r#""periodic":[]"#,
    );
    let mut sub = with_report(text);
    sub.files.clear();
    sub.missing_sectors = vec![1];
    assert_eq!(refusal(&sub, &[1]), Refusal::NoSectors);
    assert_eq!(Refusal::NoSectors.code(), "no_sectors");
}

/// A report of sector 1 with `n` periodic signals and `m` dips in `sector`.
fn report_with_signals(n: usize, m: usize, sector: u16) -> String {
    let one = format!(r#"{{"sector":{sector},"period_days":1.5}}"#);
    let list = |k: usize| vec![one.clone(); k].join(",");
    report(261136679, &[1], PARAMS, "transit-core 0.4.0").replace(
        r#""periodic":[{"sector":1,"period_days":1.5}],"dips":[]"#,
        &format!(r#""periodic":[{}],"dips":[{}]"#, list(n), list(m)),
    )
}

#[test]
fn check_submission_caps_signals_per_sector() {
    let at_cap = with_report(report_with_signals(1, MAX_SIGNALS_PER_SECTOR - 1, 1));
    assert!(check_submission(&spec_of(&[1]), &at_cap).is_ok());
    let over = with_report(report_with_signals(1, MAX_SIGNALS_PER_SECTOR, 1));
    assert_eq!(refusal(&over, &[1]), Refusal::TooManySignals);
    assert_eq!(Refusal::TooManySignals.code(), "too_many_signals");
}

#[test]
fn check_submission_refuses_a_signal_of_another_sector() {
    let sub = with_report(report_with_signals(0, 1, 2));
    assert_eq!(refusal(&sub, &[1]), Refusal::StraySignal);
    assert_eq!(Refusal::StraySignal.code(), "stray_signal");
}

#[test]
fn check_submission_refuses_deep_or_padded_reports() {
    // Nesting beyond serde_json's limit, hidden in a field the envelope ignores.
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let text = submission()
        .report
        .replacen('{', &format!(r#"{{"deep":{deep},"#), 1);
    assert!(
        parse_envelope(&text).is_ok(),
        "the envelope alone accepts it"
    );
    assert_eq!(refusal(&with_report(text), &[1]), Refusal::BadReport);
    let shallow = format!("{}{}", "[".repeat(100), "]".repeat(100));
    let text = submission()
        .report
        .replacen('{', &format!(r#"{{"deep":{shallow},"#), 1);
    assert!(check_submission(&spec_of(&[1]), &with_report(text)).is_ok());
    for padded in [
        format!(" {}", submission().report),
        format!("{}\n", submission().report),
        format!("\t{}\r", submission().report),
    ] {
        assert_eq!(refusal(&with_report(padded), &[1]), Refusal::BadReport);
    }
}

#[test]
fn check_submission_refuses_bad_file_digests_and_sizes() {
    let mut sub = submission();
    sub.files[0].sha256 = sub.files[0].sha256.to_uppercase().replace('0', "A");
    assert_eq!(refusal(&sub, &[1]), Refusal::WrongFiles);
    for bytes in [0, FILE_BYTES_CEILING + 1, u64::MAX] {
        let mut sub = submission();
        sub.files[0].bytes = bytes;
        assert_eq!(refusal(&sub, &[1]), Refusal::WrongFiles, "{bytes}");
    }
    let mut sub = submission();
    sub.files[0].bytes = FILE_BYTES_CEILING;
    assert!(check_submission(&spec_of(&[1]), &sub).is_ok());
    assert_eq!(FILE_BYTES_CEILING, 256 << 20);
}

#[test]
fn check_submission_refuses_bad_client_strings() {
    let cases: Vec<Case<ResultSubmission>> = vec![
        (
            "client empty",
            Box::new(|s| s.client.client = String::new()),
        ),
        ("client 65", Box::new(|s| s.client.client = "c".repeat(65))),
        (
            "client newline",
            Box::new(|s| s.client.client = "a\nb".into()),
        ),
        (
            "client escape",
            Box::new(|s| s.client.client = "a\u{1b}[2J".into()),
        ),
        (
            "client non-ascii",
            Box::new(|s| s.client.client = "naturae é".into()),
        ),
        (
            "platform empty",
            Box::new(|s| s.client.platform = String::new()),
        ),
        (
            "platform 65",
            Box::new(|s| s.client.platform = "p".repeat(65)),
        ),
        (
            "platform bidi",
            Box::new(|s| s.client.platform = "a\u{202e}b".into()),
        ),
    ];
    for (name, change) in cases {
        let mut sub = submission();
        change(&mut sub);
        assert_eq!(refusal(&sub, &[1]), Refusal::BadClient, "{name}");
    }
    let mut sub = submission();
    sub.client.client = "c".repeat(64);
    sub.client.platform = "p".repeat(64);
    assert!(check_submission(&spec_of(&[1]), &sub).is_ok());
    assert_eq!(Refusal::BadClient.code(), "bad_client");
}

#[test]
fn refusal_codes_are_snake_case_and_distinct() {
    let all = [
        Refusal::TooLarge,
        Refusal::DigestMismatch,
        Refusal::BadReport,
        Refusal::BadClient,
        Refusal::WrongEngine,
        Refusal::WrongParams,
        Refusal::WrongStar,
        Refusal::NoSectors,
        Refusal::WrongSectors,
        Refusal::TooManySignals,
        Refusal::StraySignal,
        Refusal::WrongFiles,
        Refusal::BadTiming,
    ];
    let codes: std::collections::HashSet<&str> = all.iter().map(Refusal::code).collect();
    assert_eq!(codes.len(), all.len());
    for code in codes {
        assert!(
            code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "{code}"
        );
    }
}

#[test]
fn clean_label_drops_invisible_characters() {
    for (class, c) in [
        ("arabic letter mark", '\u{061C}'),
        ("zero width space", '\u{200B}'),
        ("zero width non-joiner", '\u{200C}'),
        ("zero width joiner", '\u{200D}'),
        ("word joiner", '\u{2060}'),
        ("invisible plus", '\u{2064}'),
        ("unassigned invisible", '\u{2065}'),
        ("mongolian vowel separator", '\u{180E}'),
        ("byte order mark", '\u{FEFF}'),
        ("line separator", '\u{2028}'),
        ("paragraph separator", '\u{2029}'),
        ("tag begin", '\u{E0001}'),
        ("tag letter", '\u{E0041}'),
        ("cancel tag", '\u{E007F}'),
        ("hangul choseong filler", '\u{115F}'),
        ("hangul jungseong filler", '\u{1160}'),
        ("hangul filler", '\u{3164}'),
        ("halfwidth hangul filler", '\u{FFA0}'),
    ] {
        assert_eq!(clean_label(&format!("Mac{c}Book")), "MacBook", "{class}");
        assert_eq!(clean_label(&format!("{c}{c}")), "Computer", "{class}");
        assert_eq!(visible_text(&format!("a{c}b")), "ab", "{class}");
    }
}

#[test]
fn clean_label_caps_combining_marks() {
    let zalgo = format!("e{}x", "\u{0301}".repeat(10));
    assert_eq!(clean_label(&zalgo), format!("e{}x", "\u{0301}".repeat(3)));
    assert_eq!(
        visible_text(&format!("a{}", "\u{20D0}\u{1DC0}\u{FE20}\u{0483}\u{1AB0}")),
        "a\u{20D0}\u{1DC0}\u{FE20}"
    );
    // Marks alone are invisible: the default name.
    assert_eq!(clean_label("\u{0301}\u{0302}"), "Computer");
    assert_eq!(clean_label("\u{3000}"), "Computer");
    // Ordinary accents stay.
    assert_eq!(clean_label("Café"), "Café");
}

#[test]
fn campaign_title_refuses_invisible_characters() {
    for title in [
        "a\u{200B}b".to_string(),
        "a\u{E0041}".to_string(),
        "a\u{2028}b".to_string(),
        "a\u{180E}b".to_string(),
        "a\u{2065}b".to_string(),
        "\u{3164}".to_string(),
        format!("e{}", "\u{0301}".repeat(4)),
    ] {
        let mut c = campaign();
        c.title = title.clone();
        assert!(c.validate().is_err(), "{title:?}");
    }
    let mut c = campaign();
    c.title = format!("Café e{}", "\u{0301}".repeat(3));
    assert_eq!(c.validate(), Ok(()));
}

#[test]
fn golden_standings_request() {
    golden(
        "standings_request",
        &StandingsRequest {
            ids: vec![uuid("8d2f6a52-4b0e-4f3c-9a51-2c7e1d9b0a11")],
        },
    );
}

#[test]
fn golden_standings_response() {
    golden(
        "standings_response",
        &StandingsResponse {
            results: vec![
                Standing {
                    id: uuid("8d2f6a52-4b0e-4f3c-9a51-2c7e1d9b0a11"),
                    state: StandingState::Agreed,
                    others: 1,
                    checked: true,
                },
                Standing {
                    id: uuid("0b7c3e95-61d4-4a2b-8f07-5e9a2d4c6b33"),
                    state: StandingState::Pending,
                    others: 0,
                    checked: false,
                },
            ],
        },
    );
}

#[test]
fn golden_devices_response() {
    golden(
        "devices_response",
        &DevicesResponse {
            devices: vec![
                AccountDevice {
                    id: uuid("8d2f6a52-4b0e-4f3c-9a51-2c7e1d9b0a11"),
                    label: "Studio Mac".into(),
                    scope: Scope::Volunteer,
                    platform: "macos-aarch64".into(),
                    client: "naturae-desktop 0.1.0".into(),
                    linked_at: datetime!(2026-12-10 09:00:00 UTC),
                    last_used_at: datetime!(2026-12-13 13:08:00 UTC),
                    this: true,
                    stars_sent: 200,
                    holding: 2,
                },
                AccountDevice {
                    id: uuid("0b7c3e95-61d4-4a2b-8f07-5e9a2d4c6b33"),
                    label: "Old laptop".into(),
                    scope: Scope::Volunteer,
                    platform: "linux-x86_64".into(),
                    client: "naturae-transits 0.1.0".into(),
                    linked_at: datetime!(2026-12-01 18:30:00 UTC),
                    last_used_at: datetime!(2026-12-02 07:15:00 UTC),
                    this: false,
                    stars_sent: 12,
                    holding: 0,
                },
            ],
        },
    );
}
