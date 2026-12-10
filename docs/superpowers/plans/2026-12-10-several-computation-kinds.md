# Several kinds of computation: protocol, client and coordinator — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The volunteer protocol, the program and the site coordinator handle more than one kind of computation. Today they know one kind, the TESS transit search. This plan adds a second kind, the exact count of lattice animals by size and perimeter (`lattice-core`), and leaves room for a third. It is finished when one program, linked once, takes both stars and prefix ranges from the site; two copies of a range are compared the way two copies of a star are; the verifier exports the agreed lattice reports and sums them on its own computer; and every transit test and end-to-end scenario of phase 2 still passes, with programs of the previous release still served.

**Architecture:** A kind belongs to a campaign. A kind fixes four things: the engine name, the shape of a task's input, the rules a report must meet, and how copies agree. The protocol crate gains a `Kind` and, for lattice, its own input and report rules; the transit rules stay as they are. The wire stays at protocol 1: every change is a new optional field, or a field that is missing only from messages a program of the previous release can never be sent (K2). The site keeps a transit task as today (`tic`, `sectors`) and a lattice task as canonical JSON with a key (K17). It checks a lattice report's shape and internal sums without enumerating anything, compares copies by digest, and exports agreed reports to the verifier. It still links no engine. The program links both engines, sends the engines of the projects its owner chose, runs each task with the engine of its kind, and opens no connection for a lattice task except to the site. Sums, spot checks and identities run in `lattice-core` on the verifier's computer.

**Tech stack:** As in phase 2. `lattice-core` adds no dependency (serde, serde_json, sha2 are already in the tree).

**Precondition:** The owner has chosen the lattice project (decision 1 of the proposal). Without that choice, no task here starts.

**Specs:** `docs/superpowers/specs/2026-12-10-second-compute-project-proposal.md` (Italian): "Riuso del coordinatore: cosa cambia" (the 11 changes), the section on the owner's decisions, and the appendix "Misure del 2026-12-10". `crates/lattice-core/README.md`. The phase 2 plan `docs/superpowers/plans/2026-12-09-phase-2-protocol-and-coordinator.md` (decisions D1–D18, the compatibility table, the data model). Where this plan departs from the proposal, the decision says why.

**Not in this plan:** a third kind; the rename of crates and binary (K16); checkpoints inside a lattice task (K8); an opt-in for naming volunteers in publications (K14); the public observatory page and the app (phase 3); running C1 itself.

### The proposal's 11 changes, and where they land

| Proposal change | Here | Note |
| --- | --- | --- |
| 1 Campaign kind | Task 5 | `kind` column with a check tied to the engine name (K18) |
| 2 Task input | Tasks 2, 3, 5 | Transit rows keep `tic` and `sectors`; lattice rows use `input` and `input_key` (K17) |
| 3 `Task` message | Task 2 | Additive: `kind` and `input` added, protocol stays 1 (K2) |
| 4 `ResultSubmission` | Task 2 | `files` and `missing_sectors` stay, empty for lattice |
| 5 Checks per kind | Tasks 3, 6 | Lattice rules in the protocol crate, not in the site (K3) |
| 6 Several engines | Tasks 2, 5, 8 | `ClientInfo.engines`; `engine_mismatch` only within a kind |
| 7 Signals and candidates | Task 6 | Transits only; lattice never has signals |
| 8 Export for the verifier | Tasks 7, 10 | Paged, verifier only (K12); plus a refute route (K13) |
| 9 Statistics and texts | Tasks 7, 8, 9 | Per kind; `stars_analysed` counts stars only (K15) |
| 10 Client | Tasks 8, 9, 10 | One program (K4); no rename now (K16) |
| 11 Limits, `est_seconds` | Tasks 2, 3, 9 | Report cap per kind; program-side caps (K9) |

## What was read, and what could not be verified

- Proposal, whole, with the appendix of measurements and corrections.
- `lattice-core` on branch `lattice-engine` at `30e4278`: `README.md`, `src/{lib,lattice,task,campaign,plan}.rs`, `src/engine.rs` (`run_range` and the node budget), the command list of `examples/lattice.rs`.
- On branch `phase-2-fetcher` at `d119178`: the phase 2 plan; `crates/transit-protocol` (all of `src`, `README.md`, the golden file list); `crates/naturae-transits/src/{api,work,campaign}.rs`, `src/NOTES.md`, `Cargo.toml`; the scenario list of `tests/e2e.rs`; `tools/e2e/README.md`; `tools/sync-protocol.sh`.
- Site worktree `compute-phase-2`, branch `claude/compute-phase-2` at `ea58ab8` (not merged into `origin/main`): `migrations/0011_compute.sql`, `src/compute/{mod,work,work_db,settings}.rs`, `tests/vendor_protocol.rs`, parts of `tests/compute_account.rs` and `tests/compute_work.rs`.

Found in the code. This plan follows the code where it differs from the phase 2 plan's text:

- The migration is `0011_compute.sql` (another branch took `0010`).
- `sector_prefix` returns `Option<String>`. `Refusal` has 13 variants (`BadClient`, `NoSectors`, `TooManySignals` and `StraySignal` were added).
- The site answers an unknown assignment with 410 `gone`, not 404.
- A claim locks all the account's computers (`for update`) before it counts live copies.
- The program stores whole `Task` values in `state.json`. Its analysis has a 2-hour wall-clock limit (`ANALYSIS_LIMIT`) and two attempts (`MAX_ATTEMPTS`). The first Ctrl-C waits for the running analysis to end.
- A release build talks only to `https://naturae.wiki/` and reads at most 1 MiB per answer.
- `LIVE_PER_DEVICE` (4) and `CLAIMS_PER_DEVICE_HOUR` (60) apply to verifier computers too.
- `stars_analysed` in `me` and in the public counts counts the tasks of every campaign.
- The claim, the dispute list and the account export read `t.tic` as a non-null integer.
- Site tests compare whole JSON bodies of `me` and of the public counts. They insert `compute_tasks` rows by SQL with only `tic`, `sectors`, `priority`, `needed` and `state`. Every engine string in the tests of both repositories starts with `transit-core `.
- `lattice-engine` has no `transit-protocol` and no phase 2 client: the two branches split at `5f4055e`.
- `lattice-core` cannot stop a run early, except through its node budget.
- `MAX_REPORT_BYTES` of the protocol is already 1 MiB, so proposal change 11 ("must admit about 64 KB") already holds. Lattice gets a tighter cap.

Not verified:

- Whether the transit closed test has started, and whether testers already hold a build of the current program (a volunteer quick start exists; no `validation/COMPUTE-TEST.md` and no runbook yet).
- Whether any shared database (staging, a tester's machine) has applied `0011`.
- Whether the site's `origin/main` or the two phase 2 branches move after this was written.
- Lattice task times on other hardware. V7 (three platforms) has not been run.
- Whether the lattice line changes `ALGORITHM` before Task 3. The protocol copies the report shape of `lattice-core 0.1.0`.

## Global constraints

- **Branches.** Transits repository: a new branch `several-kinds` from `phase-2-fetcher`, with `lattice-engine` merged in (Task 1), in a worktree of its own. Site: a new worktree on branch `claude/compute-kinds` from `claude/compute-phase-2`. Never commit directly on `phase-2-fetcher`, `lattice-engine` or `claude/compute-phase-2`; merge from them. No push, no pull request, no deploy without the owner.
- `transit-core` is not touched.
- `lattice-core` is changed only on `several-kinds` (Task 4), never in the `lattice-engine` worktree, where another line of work runs and commits. Merge `lattice-engine` again before Task 4 and before Task 11. Put README edits in a new section at its end, so those merges stay simple.
- The protocol crate depends on no engine. The site links no engine: `tests/vendor_protocol.rs` forbids both `transit-core` and `lattice-core`.
- The server stores every report as text, byte for byte (unchanged).
- A lattice task names no URL, no file and no code: three values in `params` and three in `input`, all bounded integers or a closed list. The program opens no connection for it except to the site.
- Site conventions of phase 2 hold: plain `sqlx::query` with `.bind`, lower-case SQL with a comment per change, `{"error": …}` bodies, `db_failed`, the injected clock, `Limits`, sqlx tests, `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` clean in both repositories.
- Words: lattice texts say "range" and "animals counted", never "signal", "candidate" or "star". Transit texts do not change.
- English for code, comments, commits and docs. Conventional Commits. No model or tool names. Commit after each task, in each repository it touched. No person's name in code, tests, examples or docs.
- Tests that need the network are `#[ignore]`. `cargo test` works offline.

## Decisions

Each item: the options, the recommendation this plan follows, and why. The owner decides; a different choice changes only the tasks named. K7 answers decision 4 of the proposal, K14 decision 6, K1 decision 2.

**K1. When.** *Options:* (a) now, before the site's phase 2 branch merges; (b) after the transit closed test, as protocol 2 with 30 days of coexistence. *Recommendation:* (a) for the wire, the schema and the program (Tasks 1–12). No lattice campaign opens to volunteers before the transit closed test ends and lattice V7 passes (K19). *Why:* the changes are additive (K2), so doing them now costs no protocol version and no coexistence code, and the closed test can run on the code that will ship. Programs of phase 2 keep working, so the closed test may also start before this lands. (All tasks.)

**K2. Protocol version.** *Options:* (a) stay at 1: only new optional fields; `tic` and `sectors` stay for transit tasks and are missing only from lattice tasks; (b) protocol 2 that replaces `tic` and `sectors` with `input` (proposal change 3), with `MIN_PROTOCOL = 2` at once; (c) protocol 2 with a 30-day window. *Recommendation:* (a). *Why:* a program of the previous release sends only its transit engine, and the site hands out only tasks for the engines a program sends. So no message that an old peer can receive or send ever lacks a field it needs. That is the "new optional field" row of the phase 2 compatibility table. Old programs need no update and no adapter is written. (b) would refuse every tester's program at once; (c) needs an adapter on the site. *Cost of (a):* a transit task spells its input in the old fields and a lattice task in `input`; a task with both forms or neither is invalid. Dropping the old fields is a later protocol 2, once no old program is left. (Tasks 2, 5, 8, 11.)

**K3. Where the lattice report rules live.** *Options:* (a) the protocol crate holds its own copy of the lattice report's shape and checks; (b) the protocol crate, and so the site, depends on `lattice-core`; (c) the site reads only an envelope (`algorithm`, `params`, `input`, `status`) and checks no sums. *Recommendation:* (a), tested against `lattice-core` in the program's crate, which links both. *Why:* (b) puts an enumerator into the site and pins the site to one engine version: a vendored `lattice-core 0.2` would refuse every `0.1` report, so two engine versions could not run side by side. (c) gives up cheap checks the proposal asks for. (a) costs a second copy of the shape, about 250 lines, kept honest by a test that runs engine reports and the V8 faults through both. (Task 3.)

**K4. One program, or one per project.** *Recommendation:* one program with both engines. *Why:* one link, one token, one state directory, one build to sign in phase 3. `lattice-core` is small and adds no dependency. *Cost:* a new version of either engine needs a program release, as today. (Tasks 8, 9.)

**K5. How a volunteer chooses projects.** *Options:* (a) a program flag, `work --projects transits,lattice` (default: all); (b) a setting on the account page. *Recommendation:* (a). *Why:* no new personal data, no new page, and a choice per computer (a laptop may want only ranges, which download nothing). The program sends only the engines of the chosen kinds. (Tasks 8, 9.)

**K6. Scheduling between kinds.** *Options:* (a) as today: campaign priority, then task priority, then id, across every kind a program runs; (b) a share per kind. *Recommendation:* (a). *Why:* simplest; the operator sets each campaign's priority and can pause one. Revisit with numbers from a real run. (Task 5.)

**K7. Agreement for lattice.** *Recommendation:* (1) a non-experimental lattice campaign needs `copies ≥ 2`; an experimental one may use 1. (2) A verifier's copy does not finish a lattice task alone (it does for transits); it counts as one copy. (3) For lattice campaigns, copies from two different computers of a verifier account count as two; volunteer accounts still need distinct accounts. *Why:* the V8 runs show that one copy plus the global checks sees each row only through a few moments. For the new rows of C1 that is count and mean of `g(20, t)`, and count, mean and variance of `g(19, t)`. Publishing the polynomials needs a second copy. Totals `A(n)` up to known values are checked by one copy plus the identities, so rehearsal campaigns can use one. The second copy guards against machine faults as much as against cheating; a second computer of a trusted verifier gives that. Without rule (3) the owner alone could never finish a two-copy campaign. *Alternative to (3):* a second reader account for a second computer (no code, but awkward). (Tasks 3, 6.)

**K8. Length of a lattice task.** *Options:* (a) about 15 minutes of CPU on a recent laptop for campaigns open to volunteers (C1: about 23,000–34,000 tasks); (b) 0.55–0.8 core-hours, as the lattice README recommends (about 10,000–11,000 tasks). *Recommendation:* (a) for volunteers; (b) is fine for the owner's own computers. No checkpoint inside a task; a run stops at the next prefix when asked (Task 4). *Why:* laptops sleep and get stopped, and a stopped run starts again from zero. A 15-minute task loses little. 34,000 tasks is far inside the campaign limit (100,000). The heaviest prefix at C1 is about 0.4–0.5 of a 0.55–0.8-hour task, so a handful of tasks will be one prefix of 15–25 minutes: acceptable, no deep split. A checkpoint would be a second way to build a report that must give the same bytes; not worth it at 15 minutes. (Tasks 4, 10.)

**K9. Limits per kind.** *Recommendation:*
- Report: lattice at most 65,536 bytes (the engine's own cap); transits 1 MiB (unchanged).
- Program-side caps on a lattice task, refused above them: `max_nodes ≤ 5·10^12` and `est_seconds ≤ 12 h`.
- Wall-clock limit of one analysis: transits 2 h (unchanged); lattice `max(2 h, 4 × est_seconds)`, at most 12 h.
- Verifier-scope computers: 16 live assignments and 240 claims per hour. Volunteer limits unchanged.

*Why:* the server picks `max_nodes`, so the program needs its own ceiling against a broken or hostile server; `5·10^12` animals is about 5–8 hours at the measured 3.6–6 ns each. The owner's computers will run most of the early lattice work; 4 live slots would leave most of their cores idle. (Tasks 3, 6, 8, 9.)

**K10. A report stopped by the node budget (`budget_exceeded`).** *Options:* (a) accept it like any report; copies agree by digest (the stop point is fixed by the algorithm); the verifier builds a remainder campaign; (b) the site inserts the remainder task itself; (c) refuse it. *Recommendation:* (a). *Why:* the report is correct work. (b) puts lattice logic in the site. (c) loops: the next computer stops at the same place. It should be rare, since the budget is a multiple of the planned work (Task 4). (Tasks 3, 4, 6.)

**K11. Two split sizes in one campaign (heavy prefixes, `deep`).** *Options:* (a) a sibling campaign for the deeper tasks; (b) a list of allowed `params` per campaign and an index per task; (c) `split` moved into `input`. *Recommendation:* (a). *Why:* at the recommended targets no prefix is heavy (lattice README), so this is a safeguard. (a) needs no schema change, and `lattice-core` already sums reports of two split sizes. (Task 10.)

**K12. Export of results to the verifier.** *Recommendation:* `GET /api/v1/compute/campaigns/{name}/results?after=<key>`, verifier computers only. It returns the agreed report of each done task, byte for byte, in key order, in pages of at most 768 KiB. *Why:* the program's answer cap stays 1 MiB. A page holds about 30 reports of 25 KB; C1 is about 1,000 requests, well inside the per-IP limit. The site still computes nothing. (Tasks 7, 10.)

**K13. A result found wrong after agreement.** *Options:* (a) a verifier-only route that marks the task disputed and its agreed copies refuted; (b) nothing on the site. *Recommendation:* (a). *Why:* spot checks run on the verifier's computer. Without (a) the site keeps credit for a wrong result, and the per-account count of refuted results, which is how a cheater is found (phase 2 review item 7), misses it. About 60 lines. (Tasks 7, 10.)

**K14. Credit per kind.** *Recommendation:* transits unchanged. Lattice has no finder. Each account gets "ranges counted" (results agreed, verified or trusted) and "animals counted" (the sum of `nodes` of the agreed reports it took part in). Publications thank volunteers by number, not by name, until an opt-in for being named exists (not in this plan: it needs a consent setting and a privacy-page change). Co-authorship only for those who verify or analyse: the owner confirms. *Why:* names in a public archive are personal data, and the privacy page promises results without names. (Tasks 6, 7.)

**K15. Public counts per kind.** *Recommendation:* `/api/v1/compute/stats` gains `kind` per campaign and a `kinds` block (tasks done, results and computers in 24 hours, units done). `stars_analysed` counts transit tasks only, in the public counts and in `me`. *Why:* today it counts every task, so with lattice it would count ranges as stars. (Task 7.)

**K16. Names.** *Options:* rename `transit-protocol` to `naturae-protocol` and `naturae-transits` to `naturae-compute` now (proposal change 10), or later. *Recommendation:* later, with the app in phase 3, in one step (crate, binary, state directory, vendored path, docs). *Why:* the user sees `PRODUCT_NAME` already. A rename now touches both repositories and the testers' instructions while phase 2 branches still move, and mixes churn into logic diffs.

**K17. Migration.** *Options:* (a) a new `0012_compute_kinds.sql`: transit rows keep `tic` and `sectors`, lattice rows use `input` and `input_key`, exactly one form per row; (b) edit `0011`; (c) move every task to `input` with a backfill (proposal change 2). *Recommendation:* (a). *Why:* `0011` may already be applied somewhere, and sqlx refuses a changed migration. (a) changes no transit row, query or test insert. (c) rewrites the transit path for no gain. Renumber before merging if `main` took `0012` (as D18). (Task 5.)

**K18. Engines and parameters allowed per kind.** *Recommendation:* the kind is read from the engine name: `transit-core …` is transits, `lattice-core …` is lattice. The protocol crate checks it, and so does a check constraint in the database. `NATURAE_COMPUTE_CLEARED_ENGINES` still gates non-experimental campaigns, per engine string. A non-experimental lattice campaign must use `sc` (`sq` and `hc4` are for validation). Parameters: transits accept any JSON object at upload, but the program runs only its own defaults (D5, unchanged); lattice accepts the engine's own limits, checked at upload by the protocol crate and again by the program with `lattice-core`. *Why:* no new table or setting, and a campaign cannot say one kind and name another kind's engine. (Tasks 2, 3, 5.)

**K19. The first lattice campaign.** *Recommendation:* C0 (`sc`, `n ≤ 18`, split 10, the plan of the lattice README) as an experimental campaign with copies 2, on the owner's computers and the closed-test volunteers, after the transit closed test. To go on: the summed table meets V1 to `n = 19` and V2 to `r = 18`; every task agreed or explained; V7 measured on the platforms that took part (equal digests on 100 of 100 tasks for each pair of platforms). C1 then runs only as non-experimental, with copies 2 and `lattice-core 0.1.0` in the cleared list. *Why:* C0's answers are known, so it tests the coordinator end to end. Its reports are also C1's probe. (Task 13.)

## Review focus

1. A program of the previous release gets the same transit tasks as before and never a lattice task; with only lattice campaigns active it gets "no work", not "update". (Tasks 5, 11)
2. The site accepts a lattice report exactly when `lattice-core`'s own `Report::from_json` and `check_internal` accept it against the task. (Task 3)
3. No lattice path makes the program open a connection other than to the site, or write outside its state directory. (Task 9)
4. The verifier-computer rule never lets a volunteer account hold two copies of one task, and claims never hand out more copies than needed. (Task 6)
5. With lattice campaigns present, every transit number (`stars_analysed`, signals, candidates, outcomes) is what it was. (Tasks 6, 7)
6. The site links no engine. (Task 5)

## The wire protocol after this plan

Protocol 1, unchanged header and routes, plus two verifier routes. New fields in the protocol crate (`wire.rs`; wire types still ignore unknown fields):

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind { #[default] Transits, Lattice, #[serde(other)] Unknown }

pub struct ClientInfo { pub client: String,
    /// The engine of the report, in a submission; the first engine run, in a claim.
    pub engine: String,
    /// Every engine this program will run now (empty from older programs: then `[engine]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub engines: Vec<String>,
    pub platform: String }

pub struct Task { pub id: Uuid, pub role: Role, pub campaign: String,
    #[serde(default)] pub kind: Kind,
    /// Transits only.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub tic: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub sectors: Option<Vec<u16>>,
    /// Every kind but transits: canonical JSON of the kind's input.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub input: Option<String>,
    pub engine: String, pub params: String,
    #[serde(with = "time::serde::rfc3339")] pub deadline: OffsetDateTime,
    pub experimental: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub est_seconds: Option<u32> }

pub struct ResultSubmission { /* as today; */ #[serde(default)] pub missing_sectors: Vec<u16>,
                              #[serde(default)] pub files: Vec<FileDigest>, /* … */ }   // always serialized, empty for lattice
pub struct MeResponse { /* as today, plus */ #[serde(default)] pub kinds: Vec<KindCounts> }
pub struct KindCounts { pub kind: Kind, pub tasks: u64, pub results_pending: u64,
                        pub results_agreed: u64, pub results_outvoted: u64, pub units: u64 }
pub struct CampaignProgress { /* as today, plus */ #[serde(default)] pub kind: Kind }
pub struct CampaignFile { /* as today, plus */ #[serde(default)] pub kind: Kind }
pub struct CampaignTask { #[serde(default, skip_serializing_if = "Option::is_none")] pub tic: Option<u64>,
                          #[serde(default, skip_serializing_if = "Option::is_none")] pub sectors: Option<Vec<u16>>,
                          #[serde(default, skip_serializing_if = "Option::is_none")] pub input: Option<String>,
                          #[serde(default)] pub priority: i32,
                          #[serde(default, skip_serializing_if = "Option::is_none")] pub est_seconds: Option<u32> }
```

Rules (protocol crate):

- A field of today's messages is always serialized when its kind uses it: a transit task always carries `tic` and `sectors`, and every submission carries `missing_sectors` and `files`, even empty. So an older peer always finds what it requires.
- A transit task has `tic` and `sectors` and no `input`. A lattice task has `input` and neither `tic` nor `sectors`. `Kind::of_engine(engine)` must equal `kind`. Anything else is invalid; the program gives such a task back as `refused_task`.
- `input` is at most 1 KiB (`MAX_INPUT_BYTES`), `est_seconds` at most 7 days.
- In a submission, `client.engine` is the engine that made the report (so the transit check stays as it is).

### Who talks to whom

| Program | Site | What happens |
| --- | --- | --- |
| previous release (transit engine only, no `engines`) | after this plan | transit tasks exactly as before; never a lattice task; with only lattice campaigns active, `task: null` and a wait, not `engine_mismatch` |
| after this plan | phase 2 site | transit work as before (new fields ignored); a program with `--projects lattice` only gets `engine_mismatch` from that site and exits with code 3 |
| after this plan, `lattice-core 0.1.0` | lattice campaigns at `lattice-core 0.2.0` only | 409 `engine_mismatch` listing lattice engines only; exit 3 with "update" |
| any, protocol header newer than the site | any | 426, as today |
| after a future protocol 2 drops `tic` and `sectors` | | `MIN_PROTOCOL` raised 30 days after, per the phase 2 table; old programs get 426 |

`engine_mismatch` (409) changes meaning only in that it looks within a kind: it is sent when, for a kind of an engine the program sent, active campaigns exist and none uses an engine the program sent. Its `engines` list holds only those kinds' engines.

### Examples

Claim from a program that runs both kinds:

```http
POST /api/v1/compute/tasks/claim
{"client":{"client":"naturae-transits 0.3.0","engine":"transit-core 0.5.0",
           "engines":["transit-core 0.5.0","lattice-core 0.1.0"],"platform":"macos-aarch64"}}

200 {"task":{"id":"7c2e…","role":"copy","campaign":"polycubes-c1","kind":"lattice",
     "input":"{\"first\":4812331,\"count\":160,\"max_nodes\":\"900000000000\"}",
     "engine":"lattice-core 0.1.0","params":"{\"lattice\":\"sc\",\"n_max\":20,\"split\":10}",
     "deadline":"2026-12-20T10:00:00Z","experimental":true,"est_seconds":900},"retry_after":null}
```

A transit task from the new site is today's message plus `"kind":"transits"`.

Result of a lattice task:

```http
POST /api/v1/compute/tasks/7c2e…/result
{"client":{"client":"naturae-transits 0.3.0","engine":"lattice-core 0.1.0",
           "engines":["transit-core 0.5.0","lattice-core 0.1.0"],"platform":"macos-aarch64"},
 "report":"{\"algorithm\":\"lattice-core 0.1.0\",\"params\":{…},\"input\":{…},\"status\":\"complete\",…}",
 "report_sha256":"4b1d…","missing_sectors":[],"files":[],"wall_seconds":871.4}

200 {"status":"accepted"}
422 {"error":"invalid_result","reason":"bad_sums"}
```

A lattice campaign file:

```json
{"name":"polycubes-c0","title":"Polycubes up to 18 cells (rehearsal)","kind":"lattice",
 "engine":"lattice-core 0.1.0","params":"{\"lattice\":\"sc\",\"n_max\":18,\"split\":10}",
 "copies":2,"verify_permille":0,"deadline_hours":72,"priority":10,"experimental":true,
 "tasks":[{"input":"{\"first\":0,\"count\":3,\"max_nodes\":\"40000000000\"}","priority":0,"est_seconds":60}]}
```

Export page (verifier):

```http
GET /api/v1/compute/campaigns/polycubes-c0/results?after=00000000000000004812

200 {"campaign":"polycubes-c0","kind":"lattice","engine":"lattice-core 0.1.0",
     "params":"{\"lattice\":\"sc\",\"n_max\":18,\"split\":10}",
     "counts":{"tasks":9199,"open":12,"verifying":0,"done":9180,"disputed":7},
     "results":[{"key":"00000000000000004813","input":"{…}","state":"done","verified":false,
                 "report_sha256":"…","report":"{…}"}],
     "next":"00000000000000004901"}
```

`key` is the task's `input_key` for lattice (`first`, 20 digits) and its TIC for transits. `next` is `null` on the last page.

Refute (verifier):

```http
POST /api/v1/compute/campaigns/polycubes-c0/tasks/00000000000000004813/refute
{"report_sha256":"<the agreed digest>"}

200 {"state":"disputed"}
409 {"error":"already_submitted"}     // the digest is not the task's agreed one
```

New `reason` values of 422 `invalid_result`: `wrong_input`, `bad_shape`, `bad_sums`, `unexpected_files` (lattice only; an older program never sees them). No new error code.

## Data model

`migrations/0012_compute_kinds.sql`:

```sql
-- Several kinds of computation. A campaign says what it computes, and its engine must be of
-- that kind. A transit task keeps its star in tic and sectors; a task of another kind keeps
-- its input as canonical JSON text, with a key unique in its campaign. Nothing about a person
-- is added.

alter table compute_campaigns
    add column kind text not null default 'transits' check (kind in ('transits', 'lattice')),
    add constraint compute_campaigns_engine_of_kind check (
        (kind = 'transits' and engine like 'transit-core %')
        or (kind = 'lattice' and engine like 'lattice-core %'));

alter table compute_tasks
    alter column tic drop not null,
    alter column sectors drop not null,
    add column input text null check (octet_length(input) <= 1024),
    add column input_key text null check (input_key ~ '^[0-9]{20}$'),
    -- Seconds of CPU the campaign builder expects, shown to the volunteer.
    add column est_seconds int null check (est_seconds between 0 and 604800),
    -- What the agreed result counted: sectors analysed (transits), animals (lattice).
    add column units bigint null check (units >= 0),
    add constraint compute_tasks_one_form check (
        (tic is not null and sectors is not null and input is null and input_key is null)
        or (tic is null and sectors is null and input is not null and input_key is not null)),
    add constraint compute_tasks_input_key_unique unique (campaign_id, input_key);

-- Whether the copy was claimed by a verifier's computer: lattice counts those per computer (K7).
alter table compute_assignments
    add column by_verifier boolean not null default false;

-- Every engine a computer said it runs at its last claim (the first one stays in engine).
alter table compute_devices
    add column engines text[] null;
```

The old `unique (campaign_id, tic)` stays: lattice rows have a null `tic`, and nulls never collide. The default `'transits'` stays, so campaigns uploaded by the phase 2 program, and the tests' SQL inserts, keep working.

## Agreement, verification and credit per kind

| | transits | lattice |
| --- | --- | --- |
| Quorum | campaign `copies` (1–3) | campaign `copies`; at least 2 unless experimental (K7) |
| "Distinct" means | account | account; for a verifier account, computer (K7) |
| A verifier's copy | finishes the task, verified | counts as one copy |
| To `verifying` | signals > 0, or sampled | sampled only (`verify_permille`) |
| `verify` role | full recomputation | full recomputation |
| Candidates | yes | never |
| `units` | sectors analysed | `nodes` of the agreed report |
| Checks on the site | phase 2 `check_submission` | shape, ranges, size, internal sums (Task 3) |
| Checks off the site | trusted recomputation | spot checks, coverage, `A(n)`, identity (7) of the 2011 paper (arXiv:1106.1078), `b(r)` (`lattice-core`) |
| Credit | stars analysed, signals found | ranges counted, animals counted (K14) |

`evaluate` stays a pure function. It gains a `Policy { trusted_copy_finishes: bool, verifier_computers_distinct: bool }`, taken from the kind: transits `(true, false)`, lattice `(false, true)`.

What the site checks on a lattice report, in order (first failure wins): at most 65,536 bytes (`too_large`, 413); digest (`digest_mismatch`); one JSON object exactly in the canonical form of the report, no unknown field (`bad_report`); program and platform strings (`bad_client`); `algorithm` and `client.engine` equal the campaign's engine (`wrong_engine`); `params` equal to the campaign's, byte for byte (`wrong_params`); `input` equal to the task's, byte for byte (`wrong_input`); `files` and `missing_sectors` empty (`unexpected_files`); `status` agrees with `prefixes_done`, one `prefix_totals` entry per prefix done, rows exactly `split..=n_max`, trimmed, every perimeter at most `(2d − 2)·n + 2`, every number a canonical `u64` string (`bad_shape`); `Σ_t g(split, t) = prefixes_done`, `Σ g = nodes`, `Σ N_p = Σ_t g(n_max, t)`, `Σ T_p = Σ_t t·g(n_max, t)`, `nodes ≤ max_nodes` (`bad_sums`); `wall_seconds` in range (`bad_timing`). What it cannot check is whether the numbers are right: that needs a second copy, a verifier, or the checks off the site.

## Files

```
naturae-transits (branch several-kinds)
  Cargo.toml                                    members: + crates/lattice-core (Task 1)
  crates/transit-protocol/
    src/kind.rs           Kind, of_engine, report caps per kind                       (2)
    src/wire.rs           new optional fields                                         (2)
    src/task.rs           Task::validate and CampaignFile::validate per kind          (2, 3)
    src/lattice.rs        LatticeParams, LatticeInput, the report copy, the check     (3)
    src/check.rs          ResultSpec, check_result dispatch                           (3)
    tests/golden/v1/*.json   today's golden files, kept as they are                   (2)
    tests/golden/*.json   re-blessed: today's keys plus the new ones                  (2)
    tests/compat.rs       old messages parse, new ones keep every old key             (2)
    tests/lattice.rs      lattice rules                                               (3)
    tests/reports/lattice_*.json   reports made by lattice-core                       (3)
  crates/lattice-core/
    src/engine.rs, src/task.rs   stop between prefixes                                (4)
    src/plan.rs           per-task budget and time estimate                           (4)
    src/campaign.rs       budget-stopped reports in the sum                           (4)
    examples/lattice.rs   spot, remainder                                             (4)
  crates/naturae-transits/
    Cargo.toml            + lattice-core                                              (8)
    src/api.rs            client_info with engines; export, refute                    (8, 10)
    src/work.rs           kinds, projects, lattice runner                             (2, 8, 9)
    src/lattice_run.rs    the lattice engine as the loop calls it                     (9)
    src/campaign.rs       build-lattice, export, refute                               (10)
    src/link.rs           status per kind                                             (8)
    src/main.rs           --projects; new campaign subcommands                        (8, 9, 10)
    tests/protocol_lattice.rs   protocol rules against lattice-core                   (3)
    tests/fixtures/state_v1.json   a state file of the phase 2 program                (8)
    tests/e2e.rs, tests/support/e2e_harness.rs   lattice scenarios                    (11)
  tools/e2e/README.md     new scenarios, compatibility runs                           (11)
  docs/compute-security-review.md   section "Several kinds" (create if missing)       (12)
  docs/compute-runbook.md   lattice campaigns (create if missing)                     (13)

website (branch claude/compute-kinds)
  vendor/transit-protocol/      re-synced                                              (5)
  migrations/0012_compute_kinds.sql                                                    (5)
  src/compute/work_db.rs        claim, create_campaign, submit, evaluate, counts       (5, 6, 7)
  src/compute/work.rs           handlers                                               (5, 6)
  src/compute/export.rs         export and refute routes                               (7)
  src/compute/mod.rs            limits for verifier computers; routes                  (6, 7)
  src/compute/db.rs             engines on the computer's row                          (5)
  tests/compute_kinds.rs, tests/compute_export.rs                                      (5, 6, 7)
  tests/vendor_protocol.rs      forbids lattice-core too                               (5)
```

## Interfaces

| Item | Produced by | Used by |
| --- | --- | --- |
| `Kind`, `Kind::of_engine`, `ClientInfo::runs`, `Task::input`, `TaskInput`, `KindCounts`, `star_input_json` | 2 | 3, 5–10 |
| `LatticeParams`, `LatticeInput`, `parse_lattice_params`, `parse_lattice_input`, `lattice_input_key`, `LatticeSpec`, `check_lattice_submission`, `ResultSpec`, `Checked`, `check_result`, the four new `Refusal` variants | 3 | 5, 6, 8, 9, 10 |
| `run_task_until`, `Error::Stopped`, `Plan::volunteer_tasks`, budget-stopped reports in `sum_reports`, `spot` and `remainder` commands | 4 | 9, 10, 11 |
| `Db::claim(device, engines, now)`, kind-aware `create_campaign` | 5 | 6, 7 |
| `Policy`, `evaluate(task, copies, arrival, policy, sample)`, kind-aware `submit` | 6 | 7 |
| `Db::{export_page, refute}`, counts per kind | 7 | 10, 11 |
| `Projects`, `client_info(&Projects)`, `accept_task` per kind | 8 | 9, 10 |
| `LatticeEngine` hook, lattice entries in the loop | 9 | 11 |
| `campaign build-lattice`, `campaign export`, `campaign refute` | 10 | 11, 13 |

## Agents

Levels: light = mechanical work and checks; medium = standard work with a known cause; high = delicate, many edge cases; xhigh = only for an unknown cause or confusing code. None is needed here.

| Task | Level | Why (one line) |
| --- | --- | --- |
| 1 Integration branches | light | merges and a baseline run; no logic |
| 2 Protocol: kinds, additive fields | medium | types spelled out here; compatibility pinned by golden files |
| 3 Protocol: lattice rules | high | a copy of the engine's report rules; a drift refuses honest work or lets bad work in |
| 4 lattice-core for volunteers | medium | small additions to a tested crate; report bytes must not move |
| 5 Site: schema, claim, campaigns | high | claim SQL under concurrency, and old programs must see nothing new |
| 6 Site: lattice results, agreement rule | high | the state machine whose mistakes silently corrupt results |
| 7 Site: export, refute, counts | medium | queries and two routes over known tables |
| 8 Program: engines, kinds, projects | medium | wire plumbing and state-file compatibility, tests named |
| 9 Program: lattice runner | high | stop, crash and resume paths in a 4,600-line loop |
| 10 Program: lattice campaigns, export | medium | glue over lattice-core and the protocol |
| 11 End-to-end | high | two repositories, two kinds and two compatibility runs at once |
| 12 Review | high | adversarial reading of new paths |
| 13 Rollout runbook | light | configuration and a runbook; the owner acts |
| Reviews of 1, 2, 4, 7, 8, 10, 13 | medium | |
| Reviews of 3, 5, 6, 9, 11 and the final one | high | |

If an agent at a lower level fails, raise its level by one and say why.

## Order and parallelism

1. **Task 1** alone.
2. **Tasks 2 and 4** in parallel (protocol crate; lattice-core).
3. **Task 3** (needs 2, and 1 for the cross-test).
4. **Tasks 5 and 8** in parallel (site; program). Both need 3.
5. **Task 6** (site, needs 5) in parallel with **Tasks 9 and 10** (program, need 4 and 8). 9 and 10 touch different files except `main.rs`; merge 9 first.
6. **Task 7** (site, needs 6). It may run beside 9 and 10.
7. **Task 11** (needs 7, 9, 10), then **12**, then **13**.

## Keeping the transit path working

Every task ends with all transit tests green in the repository it touched. The end-to-end suite also runs across versions. `tools/e2e/run.sh` builds the program from the checkout it runs in and the site from the path it is given, so an old side is a worktree at the commit named below.

| After task | Transit check, besides the repository's own tests |
| --- | --- |
| 1 | Baseline: the 14 e2e scenarios pass; write down the run time. |
| 2, 3 | e2e from this commit against the site at Task 1: the program's new types against the phase 2 site. |
| 4 | `git diff` of `crates/transit-core` is empty; the lattice report digest pinned in `tests/task.rs` is unchanged. |
| 5, 6, 7 | e2e from the transits commit of Task 1 (the phase 2 program) against this site: an old program against the new site. |
| 8, 9, 10 | e2e from this commit against the site at Task 1 (new program, old site) and at the latest site task (new against new). |
| 11 | All scenarios, old and new; both cross-version runs above, written down in `tools/e2e/README.md`. |

The only edits allowed to existing transit tests: new keys added to whole-body JSON comparisons (`me`, the public counts), and mechanical type changes where `task.tic` becomes an `Option`. No expected transit value changes.

---

### Task 1: Integration branches

**Files:** transits `Cargo.toml` (workspace members), `Cargo.lock`, conflict resolution only. Site: none.

**Depends on:** nothing. Do it at a moment when the lattice line has no run committing to `lattice-engine`.

- [ ] **Step 1:** Transits: create the worktree and branch `several-kinds` from `phase-2-fetcher`; `git merge lattice-engine`. Workspace members: `transit-core`, `transit-protocol`, `naturae-transits`, `lattice-core`. Resolve conflicts (expect `Cargo.toml`, `Cargo.lock`, maybe `docs/`); take both sides.
- [ ] **Step 2:** Site: a new worktree on branch `claude/compute-kinds` from `claude/compute-phase-2`.
- [ ] **Step 3:** Run `cargo test` (workspace, offline), clippy and fmt in both repositories; run `tools/e2e/run.sh <site-worktree>`. Write the baseline (tests passed, e2e time) into the task report.
- [ ] **Step 4:** Commit the merge: `chore: merge lattice-core into the phase 2 line`.

**Pass:** every test of both repositories and all 14 e2e scenarios pass; `cargo test -p lattice-core` passes in the merged workspace.

### Task 2: Protocol — kinds and the additive fields

**Files:** `crates/transit-protocol/src/{lib.rs,kind.rs,wire.rs,task.rs}`, `tests/golden/**`, `tests/golden.rs`, `tests/compat.rs`, `README.md`; the mechanical changes in `crates/naturae-transits/**` that make it compile with `Option` star fields.

**Depends on:** 1.

**Produces:** the types of "The wire protocol after this plan", and:

```rust
pub const MAX_INPUT_BYTES: usize = 1024;
pub const MAX_EST_SECONDS: u32 = 7 * 24 * 3600;
pub const MAX_ENGINES: usize = 8;
impl Kind {
    /// `transit-core <version>` → Transits, `lattice-core <version>` → Lattice, else None.
    pub fn of_engine(engine: &str) -> Option<Kind>;
    pub fn as_str(self) -> &'static str;               // "transits", "lattice", "unknown"
}
impl ClientInfo { pub fn runs(&self) -> Vec<&str> }   // `engines` (deduplicated, at most MAX_ENGINES), or [engine]
pub enum TaskInput<'a> { Star { tic: u64, sectors: &'a [u16] }, Lattice { input: &'a str } }
impl Task { pub fn input(&self) -> Result<TaskInput<'_>, ProtocolError> }
pub fn star_input_json(tic: u64, sectors: &[u16]) -> String  // {"tic":261136679,"sectors":[1]}
```

Rules:

- `Task::validate`: `Kind::of_engine(engine) == Some(kind)`; `Unknown` is invalid. Transits: `tic` and `sectors` present and valid as today, `input` absent. Lattice: `tic` and `sectors` absent, `input` present, at most `MAX_INPUT_BYTES`, a JSON object (its exact shape comes in Task 3). `est_seconds ≤ MAX_EST_SECONDS`. The rest as today.
- `CampaignFile::validate`: `Kind::of_engine(engine) == Some(kind)`. Transits: as today, every task in the star form. Lattice: refused with "lattice campaigns are checked from Task 3 on" until Task 3 replaces that line.
- `ClientInfo` in a claim: every engine string 1–64 printable ASCII characters; extra entries past `MAX_ENGINES` are ignored by `runs`.

- [ ] **Step 1:** Copy today's `tests/golden/*.json` to `tests/golden/v1/` unchanged. They are never re-blessed.
- [ ] **Step 2:** Tests, failing first:
  - `compat.rs::v1_files_still_parse`: every `v1/` file parses into the new type.
  - `compat.rs::new_transit_messages_keep_every_v1_key`: for each v1 message, the new example serialises to a JSON object that holds every v1 key with the same value (only keys added).
  - `task_without_kind_is_transits`; `campaign_without_kind_is_transits`.
  - `submission_always_sends_files_and_missing_sectors` (both present as `[]` when empty).
  - `transit_task_never_serialises_input`; `lattice_task_never_serialises_star`.
  - `task_forms` (table): transit with `input`; transit without `tic`; lattice with `tic`; lattice without `input`; `kind` lattice with a transit engine; unknown kind; `est_seconds` over 7 days. All refused.
  - `of_engine_names`: the two names; `"transit-core"` without a version and `"transit-corex 1"` give `None`.
  - `runs_falls_back_to_engine`; `runs_dedups_and_caps`.
  - Every existing test passes unchanged.
- [ ] **Step 3:** Implement. Re-bless `tests/golden/*.json` (`BLESS_GOLDEN=1`); the diff of each file adds keys only.
- [ ] **Step 4:** Make `naturae-transits` compile: where it reads `task.tic` or `task.sectors`, take them from `task.input()` (a `Star`) once per function. No behaviour change. The workspace tests pass.
- [ ] **Step 5:** Commit `feat(protocol): kinds of computation as optional fields`.

**Pass:** the tests above; `cargo test` for the workspace offline; the e2e run of "Keeping the transit path working" for Task 2.

### Task 3: Protocol — lattice rules and the lattice result check

**Files:** `crates/transit-protocol/src/{lattice.rs,check.rs,task.rs,lib.rs}`, `tests/lattice.rs`, `tests/reports/lattice_*.json`, `README.md`; `crates/naturae-transits/tests/protocol_lattice.rs` (and `lattice-core` as a dev-dependency of `naturae-transits`).

**Depends on:** 2 (and 1 for the cross-test).

**Produces:**

```rust
pub const MAX_LATTICE_REPORT_BYTES: usize = 65_536;   // equals lattice_core::task::MAX_REPORT_BYTES
pub const LATTICES: [(&str, u32); 3] = [("sq", 2), ("sc", 3), ("hc4", 4)];
pub const LATTICE_MAX_N: u32 = 24;
pub const LATTICE_SPLIT: std::ops::RangeInclusive<u32> = 6..=12;
pub const LATTICE_MAX_NODES: u64 = i64::MAX as u64;    // fits the site's bigint

/// The same field order as lattice-core's, deny_unknown_fields.
pub struct LatticeParams { pub lattice: String, pub n_max: u32, pub split: u32 }
pub struct LatticeInput { pub first: u64, pub count: u64, pub max_nodes: String }
pub fn parse_lattice_params(text: &str) -> Result<LatticeParams, ProtocolError>   // canonical form and limits
pub fn parse_lattice_input(text: &str) -> Result<LatticeInput, ProtocolError>     // canonical; count ≥ 1; first + count fits; max_nodes canonical, 1..=LATTICE_MAX_NODES
pub fn lattice_input_key(input: &LatticeInput) -> String                          // first, 20 digits zero-padded
pub fn max_perimeter(dim: u32, n: u32) -> u32                                    // (2d − 2)·n + 2

pub struct LatticeSpec<'a> { pub engine: &'a str, pub params: &'a str, pub input: &'a str }
pub enum LatticeStatus { Complete, BudgetExceeded }
pub struct LatticeChecked { pub status: LatticeStatus, pub prefixes_done: u64, pub nodes: u64 }
pub fn check_lattice_submission(spec: &LatticeSpec<'_>, sub: &ResultSubmission) -> Result<LatticeChecked, Refusal>

pub enum ResultSpec<'a> { Transits(TaskSpec<'a>), Lattice(LatticeSpec<'a>) }
pub struct Checked { pub signals: usize, pub units: u64 }
pub fn check_result(spec: &ResultSpec<'_>, sub: &ResultSubmission) -> Result<Checked, Refusal>
// Refusal gains WrongInput, BadShape, BadSums, UnexpectedFiles
// (codes wrong_input, bad_shape, bad_sums, unexpected_files)
```

Rules:

- `check_lattice_submission` applies the list in "Agreement, verification and credit per kind", in that order. Sums are in `u128` with checked arithmetic; an overflow is `BadSums`. The canonical-form test is the engine's: parse into the protocol's own report struct (`deny_unknown_fields`), serialise it again, compare with the text.
- Before adding `nodes ≤ max_nodes`, confirm in `lattice-core`'s `engine.rs` that every report it makes meets it (the run stops as soon as it would pass the budget and reports only the prefixes finished before). If not, leave the check out and say so.
- `check_result` for transits calls today's `check_submission` and sets `units` to the number of analysed sectors; for lattice, `signals = 0` and `units = nodes`.
- `Task::validate` for lattice: `parse_lattice_params(params)` and `parse_lattice_input(input)`.
- `CampaignFile::validate` for lattice: the params; each task's input; ranges disjoint (sorted by `first`, each ends before the next starts); `copies ≥ 2` unless experimental (K7); `lattice == "sc"` unless experimental (K18); `tic` and `sectors` absent.

- [ ] **Step 1:** Make fixtures with the `lattice-core` example: two complete reports (`sq` and `sc`) and one `budget_exceeded` report, saved as `tests/reports/lattice_*.json`.
- [ ] **Step 2:** Tests in `tests/lattice.rs`, failing first:
  - `accepts_engine_reports` (the three fixtures; `units` equals `nodes`).
  - One test per refusal, each built from a valid fixture with one change, named `lattice_<code>`: a byte over 65,536; wrong digest; a space added; an unknown field; `client.engine` of another kind; params with keys reordered; input `first` + 1; a file listed; a row missing; a row not trimmed; a perimeter over the maximum; a count `"01"`; `prefix_totals` one short; `Σ g` off by one; `Σ T_p` off by one; `nodes` over `max_nodes`; `wall_seconds` negative.
  - `params_rules`: a space, keys reordered, an unknown key, `n_max` 25, `split` 5 and 13, `split > n_max`, lattice `"fcc"`. All refused.
  - `input_rules`: `count` 0; `first + count` overflowing; `max_nodes` `"01"`, `"-1"`, `"9223372036854775808"`. All refused.
  - `campaign_overlap_refused`, `campaign_one_copy_needs_experimental`, `campaign_non_sc_needs_experimental`.
  - `input_key_orders_numerically` (keys of 9, 10 and 100 sort as numbers).
- [ ] **Step 3:** Cross-tests in `crates/naturae-transits/tests/protocol_lattice.rs` (links both crates), failing first:
  - `shapes_match_engine`: for 200 random valid params and inputs, the protocol's serialisation equals `lattice_core`'s, byte for byte.
  - `every_engine_report_passes`: 30 small tasks (`sq` to 10, `sc` to 8, `hc4` to 6, several splits, ranges and budgets, some stopped by the budget) run with `lattice_core::run_task`; each report passes, `units == nodes`, and `sha256_hex(report) == Report::digest()`.
  - `verdicts_match_engine`: the faults of `lattice-core/tests/faults.rs` that change one report (mirror the list as functions on a report value). For each, the protocol refuses exactly when `Report::from_json` plus `check_internal` refuses. Name any fault where they differ, and fix the protocol, not the test.
  - `max_perimeter_matches_engine` and `max_report_bytes_matches_engine`.
- [ ] **Step 4:** Implement; tests pass; clippy clean. README: the lattice section.
- [ ] **Step 5:** Commit `feat(protocol): lattice tasks and the checks a site can make on their reports`.

**Pass:** the tests above; `cargo tree -p transit-protocol` shows no engine.

### Task 4: lattice-core — what volunteers and the verifier need

**Files:** `crates/lattice-core/src/{engine.rs,task.rs,lib.rs,plan.rs,campaign.rs}`, `examples/lattice.rs`, `tests/{task,plan,campaign}.rs` (new tests only), `README.md` (a new section at the end).

**Depends on:** 1. Merge `lattice-engine` again first.

**Produces:**

```rust
/// Error::Stopped: `stop()` returned true; checked between prefixes. A stopped run gives no report.
pub fn run_task_until(task: &Task, stop: &dyn Fn() -> bool) -> Result<Report, Error>
impl Plan {
    /// One task per planned range, with its own `max_nodes` and `est_seconds`, integers only:
    /// expected nodes x = ceil(estimate · total / Σ estimates); max_nodes = factor · x (at least 10^6);
    /// est_seconds = ceil(x · ns_per_animal / 10^9). `total` is the campaign's expected animal count
    /// (Σ A(n) for n = split..=n_max), given by the caller. An error if a max_nodes would pass `cap`.
    pub fn volunteer_tasks(&self, total: u128, factor: u64, ns_per_animal: u64, cap: u64)
        -> Result<Vec<(Task, u32)>, Error>
}
// campaign::sum_reports: a budget_exceeded report covers [first, first + prefixes_done).
```

`examples/lattice.rs` gains:

- `spot <reports.jsonl> <per-report> <seed>`: for each report, recompute `per-report` prefixes chosen by a seeded integer generator (splitmix64, no float) and compare `[N_p, T_p]`. Print each mismatch with its report's `first`, and a total.
- `remainder < reports.jsonl > tasks.jsonl`: for each budget-stopped report, the task for the prefixes it did not cover (same params, `first + prefixes_done`, `count − prefixes_done`, `max_nodes` doubled).

- [ ] **Step 1:** Tests, failing first: `stop_between_prefixes` (stop after 3 prefixes: `Err(Stopped)`, then a full run gives the pinned digest); `never_stopped_is_run_task` (same bytes as `run_task` on 20 tasks); `volunteer_tasks_cover_plan` (same ranges as `Plan::tasks`; every budget ≥ factor × expected; every task validates); `volunteer_tasks_cap_is_an_error`; `stopped_report_plus_remainder_sums_to_unsplit` (`sq`, `n_max` 12); the existing fault "honest budget_exceeded report kept as final" is still caught by coverage; `spot_finds_moved_totals` (two `prefix_totals` swapped: found with `per-report` = count).
- [ ] **Step 2:** Implement. The digest pinned in `tests/task.rs` does not change, and `ALGORITHM` stays `lattice-core 0.1.0`.
- [ ] **Step 3:** Commit `feat(lattice-core): stop between prefixes, per-task budgets, remainders and spot checks`.

**Pass:** `cargo test -p lattice-core` (default suite); `git diff crates/transit-core` empty.

### Task 5: Site — schema, vendored protocol, claims and campaigns of both kinds

**Files:** `vendor/transit-protocol/**` (via `tools/sync-protocol.sh`), `migrations/0012_compute_kinds.sql`, `src/compute/{work_db.rs,work.rs,db.rs}`, `tests/compute_kinds.rs`, `tests/vendor_protocol.rs`, `deploy/README.md` (no new variable; a line on kinds).

**Depends on:** 3.

**Produces:**

```rust
pub async fn claim(&self, device: &Device, engines: &[String], now: OffsetDateTime) -> Result<ClaimOutcome>
// create_campaign: kind column; lattice tasks with input, input_key, est_seconds (unnest, as today)
// record_client: also `engines`
```

Rules:

- Claim: `engines = req.client.runs()`. Both pick queries match `c.engine = any($1::text[])`. The order stays campaign priority, task priority, id (K6). `by_verifier` is set on the new assignment from the computer's scope.
- The task sent: transits as today plus `kind`; lattice with `input` and `est_seconds` and no star.
- No task found: the kinds of the program's engines (`Kind::of_engine`); the active campaigns of those kinds. If there are some and none uses an engine the program sent, answer `EngineMismatch` with those engines only; otherwise `NoWork`.
- Upload: `CampaignFile::validate` (now kind-aware); `kind` and engine stored. The 422 `engine_not_cleared` rule is unchanged.
- Every read of `t.tic` copes with null: the dispute list and the account export show `kind` and `key` (the TIC for transits, `input_key` for lattice).
- `stars_analysed` in `compute_me` and `compute_stats` counts transit tasks only.
- `tests/vendor_protocol.rs::the_site_does_not_link_the_engine` also forbids `lattice-core`.
- Lattice results are not taken yet: until Task 6, `submit` answers 422 `invalid_result` with reason `bad_report` for a lattice task.

- [ ] **Step 1:** Sync the protocol crate. Write the migration verbatim.
- [ ] **Step 2:** Tests in `tests/compute_kinds.rs` (sqlx), failing first:
  - `old_transit_insert_still_works` (an insert with only today's columns); `lattice_row_needs_input_and_no_star`; `campaign_kind_must_match_engine`.
  - `old_program_claim_gets_v1_shaped_task`: a claim without `engines`; the answer parses with the v1 golden type and holds `tic` and `sectors`.
  - `old_program_never_gets_a_lattice_task`: only a lattice campaign active; a transit-only claim gets `task: null` and `retry_after`, not 409.
  - `both_kinds_by_priority`: lattice campaign priority 0, transit priority 1; a program with both engines gets the lattice task first, then, once the lattice tasks are taken, the star.
  - `engines_choose_the_kind`: `engines` lattice only gets only ranges; transit only gets only stars.
  - `engine_mismatch_within_a_kind`: active transit campaign at `transit-core 0.5.0` and a lattice campaign; a `transit-core 0.4.0` program gets 409 with `engines == ["transit-core 0.5.0"]`.
  - `upload_lattice_campaign` (tasks stored with input, key and estimate); `upload_lattice_overlap_422`; `upload_lattice_one_copy_non_experimental_422`.
  - `claim_lattice_task_has_input_and_estimate`.
  - `stars_analysed_ignores_lattice_tasks`.
  - `dispute_list_and_export_cope_with_lattice_rows`.
  - `by_verifier_is_set_from_scope`.
  - Every existing compute test passes; whole-body comparisons gain only new keys.
- [ ] **Step 3:** Implement; tests pass; clippy clean. Run the concurrency test of phase 2 (`concurrent_claims_never_overissue`) 20 times in a row.
- [ ] **Step 4:** Commit `feat(compute): campaigns and claims of several kinds`.

**Pass:** the tests above; the whole site suite; the cross-version e2e run for Tasks 5–7 (the phase 2 program against this site).

### Task 6: Site — lattice results and the agreement rule per kind

**Files:** `src/compute/work_db.rs` (`submit`, `evaluate`, `submitted_copies`, the claim conditions), `src/compute/mod.rs` (limits), `src/compute/work.rs`, `tests/compute_kinds.rs`.

**Depends on:** 5.

**Produces:**

```rust
pub struct Policy { pub trusted_copy_finishes: bool, pub verifier_computers_distinct: bool }
impl Policy { pub fn of(kind: Kind) -> Policy }        // Transits (true, false); Lattice (false, true)
pub fn evaluate(task: &Facts, copies: &[CopyResult], arrival: &Arrival, policy: Policy,
                sample: &mut dyn FnMut(u16) -> bool) -> Transition
// CopyResult gains `device: Option<Uuid>` and `by_verifier: bool`
pub const LIVE_PER_VERIFIER_DEVICE: i64 = 16;
pub const CLAIMS_PER_VERIFIER_DEVICE_HOUR: u32 = 240;
```

Rules:

- `submit` reads the campaign's kind under the task lock and builds a `ResultSpec`. It calls `check_result`; `TooLarge` is 413, any other refusal 422 with its code. For lattice it stores `files` and `missing_sectors` as null.
- "Distinct" in `evaluate`: a copy's identity is its account, except under `verifier_computers_distinct` for a copy with `by_verifier`, where it is its computer. A null account still counts alone.
- `trusted_copy_finishes = false`: a verifier's copy is one copy among the others; it gets outcome `trusted` only through the `verify` role.
- For lattice, `submitted_copies` does not re-read reports for signals (always 0).
- When a task gets `agreed_sha256`, write `units` (`Checked.units` of a copy with that digest; equal digests mean equal reports).
- Claim conditions for a lattice campaign and a verifier computer: "no copy held or sent by this account" becomes "no copy held or sent by this computer". Every other case is unchanged.
- Limits: verifier-scope computers get `LIVE_PER_VERIFIER_DEVICE` and `CLAIMS_PER_VERIFIER_DEVICE_HOUR` (K9).

- [ ] **Step 1:** Unit tests of `evaluate`, failing first. Every existing test passes unchanged with `Policy::of(Kind::Transits)`. New: `lattice_verifier_copy_does_not_finish_alone`, `lattice_two_verifier_computers_agree`, `lattice_two_computers_of_a_volunteer_do_not_agree`, `lattice_never_goes_to_verifying_without_sampling`, `lattice_sampled_goes_to_verifying`.
- [ ] **Step 2:** Integration tests: `lattice_two_accounts_agree_units_written`; `lattice_bad_sums_422`; `lattice_wrong_input_422`; `lattice_report_over_64k_413`; `lattice_files_listed_422`; `lattice_budget_exceeded_accepted_and_agrees`; `lattice_disagreement_asks_a_third_copy`; `lattice_verify_role_recomputes`; `verifier_account_two_computers_hold_two_copies_of_a_range`; `volunteer_account_still_one_copy_of_a_range`; `transit_verifier_copy_still_finishes` (unchanged behaviour); `verifier_limits_16_live`; `concurrent_claims_never_overissue_lattice` (as phase 2, on a lattice campaign with verifier computers in the mix).
- [ ] **Step 3:** Implement; tests pass; clippy clean; both concurrency tests 20 times in a row.
- [ ] **Step 4:** Commit `feat(compute): lattice results and the agreement rule of each kind`.

**Pass:** the tests above; the whole site suite; the cross-version e2e run.

### Task 7: Site — export, refute, counts per kind

**Files:** `src/compute/export.rs` (new), `src/compute/mod.rs` (routes), `src/compute/work_db.rs` (`compute_me`, `compute_stats`, `compute_export`, new queries), `src/compute/work.rs` (`me`), `tests/compute_export.rs`, `tests/compute_account.rs` (added keys only).

**Depends on:** 6.

**Produces:**

```rust
pub struct ExportRow { pub key: String, pub input: String, pub state: String, pub verified: bool,
                       pub report_sha256: String, pub report: String }
pub async fn export_page(&self, campaign: &str, after: Option<&str>, max_bytes: usize)
    -> Result<Option<(CampaignHead, Vec<ExportRow>, Option<String>)>>   // None: no such campaign
pub enum Refute { Done, AlreadyDisputed, WrongDigest, NotDone, NotFound }
pub async fn refute(&self, campaign: &str, key: &str, digest: &str, now: OffsetDateTime) -> Result<Refute>
```

Rules:

- Both routes go through the `Verifier` extractor (phase 2). The export answers `Cache-Control: no-store`.
- Export: done tasks in key order (lattice by `input_key`, transits by `tic`), after the cursor. Each row's `report` is the stored text of a copy whose digest is the agreed one; `input` is the stored input, or `star_input_json(tic, sectors)` for transits. Stop before the page's JSON passes 768 KiB, with at least one row. `counts` covers the whole campaign. An unknown campaign is 404 `not_found`; a malformed `after` is 400 `invalid_request`.
- Refute: lock the task. `digest` must equal `agreed_sha256`, else 409 `already_submitted`. The task must be `done`, else 410 `gone`. It sets the copies with outcome `agreed`, `verified` or `trusted` to `refuted`, the task to `disputed`, `verified` to false and `units` to null. Repeating it answers `{"state":"disputed"}` again and changes nothing. Log at `warn`.
- `me`: `kinds` (tasks with a result of this account, pending, agreed, outvoted, and `units` summed over the done tasks it agreed on); `kind` per campaign.
- Public counts: `kind` per campaign; `kinds` block (tasks done, results in 24 hours, computers in 24 hours, units done). No account, computer or label, as today.
- Account export: each result and unanswered copy gains `kind` and `key`; `tic` is null for lattice.

- [ ] **Step 1:** Tests, failing first: `export_needs_a_verifier`; `export_pages_stay_under_768k_and_resume` (100 lattice tasks with 60 KiB reports); `export_reports_are_byte_identical` (each row's SHA-256 equals its `report_sha256`); `export_works_for_transits`; `export_unknown_campaign_404`; `refute_marks_disputed_and_refuted`; `refute_wrong_digest_409`; `refute_twice_is_idempotent`; `refuted_counts_show_in_me`; `me_counts_per_kind`; `stats_per_kind_without_personal_data`; `transit_numbers_unchanged_with_lattice_present` (the phase 2 counts test with a lattice campaign added gives the same transit numbers); `account_export_lists_lattice_results`.
- [ ] **Step 2:** Implement; tests pass; clippy clean.
- [ ] **Step 3:** Commit `feat(compute): export and refute for the verifier, counts per kind`.

**Pass:** the tests above; the whole site suite.

### Task 8: Program — several engines, kinds and the choice of projects

**Files:** `crates/naturae-transits/src/{api.rs,work.rs,link.rs,main.rs}`, `Cargo.toml` (`lattice-core`), `tests/fixtures/state_v1.json`.

**Depends on:** 3.

**Produces:**

```rust
pub struct Projects { pub transits: bool, pub lattice: bool }
impl Projects { pub fn parse(list: &str) -> anyhow::Result<Projects>; pub fn engines(&self) -> Vec<String> }
pub fn client_info(projects: &Projects) -> ClientInfo  // engine: the first chosen; engines: all chosen
pub fn accept_task(task: &Task, projects: &Projects) -> Result<(), String>
pub const LATTICE_MAX_NODES_HERE: u64 = 5_000_000_000_000;
pub const LATTICE_MAX_EST_SECONDS: u32 = 12 * 3600;
```

Rules:

- `work --projects <list>`. The default in this task is `transits`; Task 9 changes it to both. An unknown name is an error naming the known ones.
- The claim sends `client_info(&projects)`. A submission sends `engine` = the task's engine.
- `accept_task`: transits exactly as today (D5, deadline). Lattice: the kind is chosen; compose `{"engine":…,"params":…,"input":…}` from the task's strings and parse it with `lattice_core::Task::from_json` (which checks every engine limit, including the count cap); `max_nodes ≤ LATTICE_MAX_NODES_HERE`; `est_seconds ≤ LATTICE_MAX_EST_SECONDS` when given. Anything else is given back as `refused_task`, as today.
- The User-Agent lists every engine sent: `naturae-transits/0.3.0 (transit-core 0.5.0, lattice-core 0.1.0; macos-aarch64)`.
- `status` prints one line per kind from `me.kinds`, plus today's lines. Lattice words: "ranges counted", "animals counted".
- A `state.json` written by the phase 2 program loads; its entries are transit tasks.
- `campaign build` still writes transit campaigns, now with `"kind":"transits"`.

- [ ] **Step 1:** Tests, failing first: `claim_sends_engines_of_chosen_projects`; `projects_parse` (unknown name, empty list, both); `submission_engine_is_the_task_engine`; `old_state_file_loads_and_finishes` (the fixture, written by the Task 1 build: one entry at each stage); `refuses_lattice_when_not_chosen`; `refuses_lattice_over_node_cap`; `refuses_lattice_over_count_cap` (`count = max_count + 1`); `refuses_lattice_with_star_fields`; `user_agent_lists_engines`; `status_prints_counts_per_kind`. Every existing test passes.
- [ ] **Step 2:** Implement; tests pass; clippy clean.
- [ ] **Step 3:** Commit `feat: several engines and a choice of projects`.

**Pass:** the tests above; the cross-version e2e runs for Tasks 8–10.

### Task 9: Program — the lattice runner in the work loop

**Files:** `crates/naturae-transits/src/{work.rs,lattice_run.rs,main.rs}`.

**Depends on:** 4, 8.

**Produces:**

```rust
/// The lattice engine as the loop calls it: the task as JSON in, the canonical report out;
/// `stop` is polled between prefixes.
pub type LatticeEngine = Arc<dyn Fn(&str, &dyn Fn() -> bool) -> Result<String, LatticeFailure> + Send + Sync>;
pub enum LatticeFailure { Stopped, Engine(String) }
pub fn default_lattice_engine() -> LatticeEngine          // lattice_core::run_task_until
// Hooks gains `lattice: LatticeEngine`
pub fn analysis_limit(task: &Task) -> Duration            // K9
```

Rules:

- A lattice entry goes from `Claimed` straight to `Analysed`. Nothing is downloaded, no `cache/` directory is made, and no request is sent except to the site.
- The run happens on the same pool as transit analyses. Its stop flag is the loop's own: the first Ctrl-C stops lattice runs at the next prefix. A run stopped that way is not a failed attempt: its attempt is taken back and saved. A kill, a panic or the wall-clock limit still counts, and after two the range is given back (`refused_task`), as for stars.
- The report becomes a `ResultSubmission` with `files: []`, `missing_sectors: []`, `wall_seconds`; it is self-checked with `check_result` before `results/<id>.json` is written. A failure there is a bug, handled as for stars (`.refused` file, stop loudly).
- `budget_exceeded` reports are sent like any other.
- Lines: `claimed range 4812331–4812490 (sc, sizes 10–20, about 15 min) for polycubes-c1`; `counted range 4812331–4812490 in 14 min: 812,345,678,901 animals`; for an experimental campaign add `(experimental: not published yet)`. `closing_line` names stars and ranges separately.
- The default of `--projects` becomes both kinds.

- [ ] **Step 1:** Tests with the `FakeCoordinator` and the stub bucket, failing first:
  - `lattice_once_claims_runs_submits` (an `sq` task; the digest equals `lattice_core::Report::digest()` of a direct run).
  - `lattice_makes_no_bucket_request` (the stub saw nothing).
  - `lattice_stop_is_quick_and_not_an_attempt` (the hook sees `stop` set after two prefixes; the state keeps the entry with `attempts == 0`; the next run sends the same digest).
  - `lattice_killed_twice_is_given_back`.
  - `resume_lattice_at_each_stage` (`Claimed`, `Analysed`).
  - `lattice_budget_exceeded_is_sent`.
  - `stars_and_ranges_in_one_run` (two tasks, one per kind, `--jobs 2`).
  - `lattice_limit_uses_estimate` (`analysis_limit` for `est_seconds` 1 h, 4 h, none).
  - `lattice_self_check_failure_stops` (an engine hook that returns a report with a wrong sum).
  - Every existing work-loop test passes unchanged.
- [ ] **Step 2:** Implement; tests pass; clippy clean. Update `docs/cli.md` and `docs/volunteer-quickstart.md` (`--projects`).
- [ ] **Step 3:** Commit `feat: count lattice animals in the work loop`.

**Pass:** the tests above; the cross-version e2e runs.

### Task 10: Program — lattice campaigns and the verifier's commands

**Files:** `crates/naturae-transits/src/{campaign.rs,api.rs,main.rs}`.

**Depends on:** 4, 8.

CLI:

- `campaign build-lattice --plan <plan.json> --name <name> --title <text> --total <animals> [--factor 4] [--ns-per-animal 6] [--copies 2] [--deadline-hours 72] [--priority N] --out <file>`: reads the plan in canonical form (`lattice_core::plan::Plan::from_json`), makes tasks with `Plan::volunteer_tasks` and the program's node cap, checks each with `lattice_core::Task::validate` and the file with `CampaignFile::validate`, and writes it. `experimental` is always true, as for transits in phase 2. Prints the task count, the largest `est_seconds` and the plan's SHA-256.
- `campaign upload` takes lattice files too and checks them with `lattice-core` before sending.
- `campaign export <name> --out <reports.jsonl>` (verifier token): follows `next` to the end; checks each report's SHA-256; writes one report per line, byte for byte; prints the counts by state. The output feeds `lattice sum`, `lattice spot` and `lattice remainder` directly. A sibling campaign (K10, K11) is exported to the same file with `--append`.
- `campaign refute <name> <key> <sha256>` (verifier token).
- `Coordinator` gains `export_page(name, after)` and `refute(name, key, digest)`. Both use the 1 MiB answer cap.

- [ ] **Step 1:** Tests, failing first: `build_lattice_from_plan` (a small `sq` plan made in the test: tasks cover it, estimates and budgets positive, the file validates); `build_lattice_refuses_non_canonical_plan`; `build_lattice_refuses_budget_over_cap`; `upload_checks_lattice_tasks_with_the_engine` (a count over the cap is refused before sending); `export_follows_pages_and_writes_bytes` (`FakeCoordinator` with three pages); `export_refuses_bad_digest`; `export_append`; `refute_sends_digest`.
- [ ] **Step 2:** Implement; tests pass; clippy clean. Document the verifier's steps in `docs/cli.md`: build, upload, export, `lattice sum`, `lattice spot`, `lattice remainder`, refute.
- [ ] **Step 3:** Commit `feat: build lattice campaigns and export their results`.

**Pass:** the tests above.

### Task 11: End-to-end — lattice scenarios and the cross-version runs

**Files:** `crates/naturae-transits/tests/e2e.rs`, `tests/support/e2e_harness.rs`, `tools/e2e/run.sh` (if a scenario needs it), `tools/e2e/README.md`.

**Depends on:** 7, 9, 10. Merge `lattice-engine` again first.

New scenarios (`#[ignore]`, each on a fresh campaign name, `sq` sizes small enough to take seconds):

- `e2e_lattice_campaign_two_accounts`: `campaign build-lattice` from a planned `sq` campaign (`n_max` 12, split 6); two volunteers work it; every task done with equal digests; `campaign export`; `lattice_core::campaign::sum_reports` over the export equals the unsplit enumeration, and `A(n)` equals OEIS A001168.
- `e2e_stars_and_ranges_one_program`: a transit and a lattice campaign active; one program does both in priority order; `--projects transits` takes only stars, `--projects lattice` only ranges.
- `e2e_lattice_forged_consistent_is_outvoted`: the second copy changes a middle row while keeping its moments and fixing every sum (a test-only coordinator wrapper); the site accepts it; a third copy is asked for; the forger is outvoted.
- `e2e_lattice_refusals`: by the raw client, `bad_sums`, `wrong_input`, `unexpected_files`, `too_large`.
- `e2e_lattice_no_bucket_traffic`: the fake bucket sees no request during the lattice scenarios.
- `e2e_lattice_stopped_and_killed`: SIGINT mid-run stops at once and the next start sends the same digest; SIGKILL twice gives the range back.
- `e2e_lattice_budget_then_remainder`: a small `max_nodes`; both copies agree on the stopped report; `lattice remainder` makes a sibling campaign; after it, the sum over both exports is complete.
- `e2e_old_program_only_stars`: requests made from the `v1/` golden files (no `engines`, no `kind`) get stars only; with only a lattice campaign active, `task: null`, not 409.
- `e2e_verifier_two_computers_finish_lattice`: one verifier account, two computers, copies 2: done.
- `e2e_refute_after_spot_check`: `lattice spot` on an export finds a forged range from a one-copy experimental campaign; `campaign refute` makes it disputed; `me` of the forger shows it outvoted or refuted.

Cross-version runs, written in `tools/e2e/README.md` with the commits used: the phase 2 program (Task 1 commit) against this site; this program against the site at Task 1.

- [ ] **Step 1:** Write the scenarios; run `tools/e2e/run.sh` on this Mac. Every scenario passes, or the report lists each failure with the side that caused it.
- [ ] **Step 2:** Run both cross-version runs. All transit scenarios pass.
- [ ] **Step 3:** Commit `test: end-to-end runs of two kinds of computation`.

**Pass:** all scenarios, old and new; both cross-version runs.

### Task 12: Review

**Depends on:** 11. **Output:** fixes in the task that owns the code, and a section "Several kinds" in `docs/compute-security-review.md` (create it if the phase 2 review has not yet). For each point: the test that covers it, or what is left open.

1. **Old programs.** No path gives a transit-only program a lattice task. Read both pick queries and the engine-mismatch rule.
2. **Lattice tasks on volunteers' computers.** Nothing in `params` or `input` reaches a URL, a path, a shell or an allocation that is not bounded by the engine's limits; the program's own caps hold against a hostile server (`max_nodes`, count cap, estimate, wall-clock limit).
3. **Parsing on the site.** The 64 KiB cap applies before parsing; nesting is bounded; every number is a canonical `u64`; the sums cannot overflow `u128` (at most about 1,000 entries of at most `2^64` each).
4. **Agreement.** The verifier-computer rule applies only to lattice campaigns and verifier accounts; a volunteer account never holds two copies; both concurrency tests run 20 times.
5. **Fabrication.** Write down what one cheater can do in a one-copy experimental campaign, and the spot-check rate that finds a forged range with 99 % per campaign. Write down that in a two-copy campaign two accounts of one person agreeing are caught only by spot checks and the identities. Point to the refuted counts per account and `NATURAE_COMPUTE_BLOCKED`.
6. **Engines on the site.** The site links neither engine (test); the vendored copy matches `SOURCE.txt`.
7. **Determinism.** V7 is not yet measured; no non-experimental lattice campaign before it is (K19).

- [ ] **Step 1:** Do the review; fix or file each finding; commit fixes with `fix(compute): …` or `fix: …`; commit the note `docs: review of several kinds of computation`.

### Task 13: Rollout — C0 as the closed test of the lattice kind

**Depends on:** 12, the transit closed test, and the owner. **Files:** `docs/compute-runbook.md` (lattice part; create the file if phase 2 has not yet).

Stages, each with the condition to move on:

1. **Merge dark.** The site branch merges with compute as phase 2 left it; `0012` runs. *Condition:* site CI green; the owner's review; `0012` still the next free number on `main` (renumber if not).
2. **Transit closed test**, as in phase 2 stage 3, on this code. *Condition:* its own conditions.
3. **C0, experimental.** Build C0 from the lattice README's plan (`sc`, `n_max` 18, split 10, probe 14); copies 2; upload; the owner's computers (verifier) and the closed-test volunteers run `work` (both projects by default). *Condition:* every task done or explained; `campaign export`, then `lattice sum` meets V1 to `n = 19` and V2 to `r = 18`; `lattice spot` on every report, 2 prefixes each, finds nothing; V7 written down (equal digests per pair of platforms that took part, at least 100 tasks per pair); no open finding of Task 12.
4. **C1.** Not in this plan. Needs: `NATURAE_COMPUTE_CLEARED_ENGINES` listing `lattice-core 0.1.0`; a non-experimental campaign with copies 2, planned from C0's verified reports; the owner's decisions K8 and K14.

Runbook contents for lattice: building a plan and a campaign; upload, pause, close; progress by state; export and the three `lattice` checks; what to do with a disputed range (recompute it with `lattice task`, compare, refute if the agreed one is wrong); remainder campaigns; the per-account refuted count.

The steps only the owner can do (merging, environment variables, starting C0, the go/no-go of stage 3) go on the owner's to-do list, by whatever means the session has for that.

- [ ] **Step 1:** Write the runbook part; check every query against the local database of Task 11. Commit `docs: runbook for lattice campaigns`.
- [ ] **Step 2:** Hand stages 1–3 to the owner.

---

## Risks

| Risk | Effect | What reduces it |
| --- | --- | --- |
| The protocol's copy of the lattice report drifts from `lattice-core` | honest reports refused (422), or a malformed one taken | the cross-tests of Task 3 run every engine report and the V8 faults through both; a new `ALGORITHM` needs a protocol update before its campaign opens |
| Lattice runs are long on slow or sleeping laptops | work lost, ranges given back | 15-minute tasks (K8); stop between prefixes; a clean stop is not an attempt; per-kind wall-clock limit |
| One kind starves the other | volunteers of one project get nothing | campaign priorities set by the operator; `--projects`; pause a campaign |
| The owner alone cannot finish a two-copy campaign | C1 stalls | K7 rule (3), or a second account |
| Cross-platform digests differ | many disputes | V7 in C0 before any non-experimental campaign; disputes are visible in the export counts |
| Old programs get a misleading "update" message | volunteers stop | engine mismatch within a kind only (Task 5 test) |
| `0011` already applied somewhere, or `0012` taken on `main` | migration refused | a new file, never an edit; renumber before merging |
| Phase 2 branches and the lattice line keep moving | merge conflicts | integration branch; merge `lattice-engine` before Tasks 4 and 11; README edits in a section of their own |
| Budget-stopped ranges | gaps in a campaign | rare by construction (budget = 4 × planned work); `lattice remainder` and the coverage check |
| Single-copy cheating in experimental campaigns | wrong credit, wrong rows if published | experimental campaigns are not published; spot checks; refute route; refuted counts per account |
| Export size and load | slow export, timeouts | 768 KiB pages; verifier only; key-ordered index |
| `NULL` TICs in old queries | 500 errors on export or the dispute list | Task 5 test `dispute_list_and_export_cope_with_lattice_rows` |
| Public counts change meaning | wrong "stars analysed" | Task 5 and Task 7 tests that transit numbers do not move |

## What must not change for the transit project

- `crates/transit-core`: no file changes. `ALGORITHM`, the canonical report bytes, its pinned digests and fixtures, the golden files of its tests.
- The protocol's transit rules: `check_submission`, `Task::validate` for stars, `valid_light_curve_key`, `sector_prefix`, `clean_label`. Every existing test passes unchanged.
- The transit wire: every v1 field stays, with the same meaning, always serialised when its kind uses it. Only keys are added (`tests/compat.rs`). The protocol version stays 1.
- The digest of a result: `sha256_hex(report)`; `protocol_digest_matches_engine` unchanged.
- The program's download rules: only `BUCKET`, keys derived from TIC and sector, no redirects, size caps; D5 (only its own default parameters for transits).
- `state.json` of the phase 2 program loads and its work finishes.
- The site: every existing compute test passes. Allowed edits: new keys in whole-body JSON comparisons. Existing SQL inserts work unchanged (column defaults and the one-form check).
- Transit numbers: `stars_analysed`, signals, candidates, outcomes, quorum, the trusted-copy rule, sampling.
- Volunteer limits: live slots, claims and results per hour and per day.
- The experimental wording for transits.
- The 14 e2e scenarios of phase 2 pass without change, in both cross-version runs.
- The vendored copy and its `SOURCE.txt` check; the site never links an engine.

## After the last task

Whole-branch review of both repositories (high). Then a short note to the owner with: the decisions taken as recommended and those changed; the e2e results, including both cross-version runs; and what C0 needs to start (the transit closed test finished, and the owner's go). Phase 3 (the app) starts from the same protocol crate; the rename (K16) happens there, once.
