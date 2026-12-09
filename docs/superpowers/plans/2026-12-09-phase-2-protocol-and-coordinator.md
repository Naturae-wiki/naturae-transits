# Naturae Transits, phase 2: protocol and coordinator — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Volunteers with a naturae.wiki reader account link the command-line program to their account with a short code, and the program then takes stars from the site, downloads their light curves from the public TESS bucket, runs the engine and sends the report back. The site hands out copies, compares them, sends every task with a signal (and a sample of the others) to a trusted verifier, and keeps the signals for later review. Finished when a closed test with a handful of accounts has run a known-planets campaign end to end.

**Architecture:** Three parts. `transit-protocol` is a new crate in this workspace: the wire types, the rules a task and a result must satisfy, and the digest of a result; it carries the engine's report as an opaque string and never depends on `transit-core`. The site (`Naturae-wiki/website`) gets a module `src/compute` next to `src/tasks` and `src/reviews`: six Postgres tables, a device-code link flow at `/link`, a JSON API under `/api/v1/compute/…` authenticated by a compute-only token, and a quorum and verification state machine. The CLI `naturae-transits` gets `link`, `unlink`, `status`, `work` and `campaign` commands; it only ever downloads from the fixed TESS bucket, at keys derived from the TIC and sector. The site never computes and never touches the FITS files.

**Tech Stack:** Rust 1.99, edition 2024 on both sides. Protocol: serde, serde_json (`raw_value`), sha2 0.11, time 0.3 (`serde-well-known`), uuid 1 (`serde`), thiserror. Site: what it already uses (axum 0.8, sqlx 0.8 plain queries, askama 0.16, the in-memory `Limits`, `auth::seal`). Client: ureq 3 (no redirects), keyring 3, directories 6, fs4 (lock file), rayon.

**Specs:** `docs/superpowers/specs/2026-12-08-naturae-transits-design.md` (phase 2 of "Ordine dei lavori"; "Compiti e campagne", "Verifica dei risultati", "Il coordinatore nel sito", "Crediti e dati") and `docs/superpowers/specs/2026-12-09-brand-and-site-connection-design.md` (link by code, the four calls, `transit-protocol`, the `compute` module). Both Italian. Where they leave something open or disagree with the site's code, see "Decisioni aperte"; every task follows the recommendation there unless Giuseppe decides otherwise before the task starts.

**Not in this phase:** the desktop app, installers, signing and self-update (phase 3); the `brand/` sync and the `/observatory` page (phase 3: nothing in a CLI uses them); candidate pages, votes, MCP tools, catalogue cross-match and the public profile (phase 4); any public announcement (phase 5).

## What was read, and what could not be verified

- Engine: `crates/transit-core/src/{types.rs,analyze.rs,lib.rs}` at `ALGORITHM = "transit-core 0.4.0"` (0.4 in progress: `variables`, `noise_factor`, `vetting_noise_factor` already in `Report`), `crates/naturae-transits/src/{main.rs,run.rs,mast.rs}`, `validation/REPORT.md` (engine 0.3: **not cleared**, 2 of 11 criteria missed).
- Site: `origin/main` at `8177b99` (2026-12-09 21:14 +0100) as already fetched into `/Users/marchica/Progetti/naturae-website-signin-reader`, read through `git archive` without touching either checkout. The working trees are older: `Naturae.wiki` is on `feat/encyclopedia` (no accounts, no migrations), `naturae-website-signin-reader` is on `local/signin-reader` (4 migrations, a local-only cookie change). **Not verified:** whether GitHub `main` has moved past `8177b99` (no fetch was run); production environment values (`NATURAE_MAINTAINERS`, Cloudflare and Caddy body limits beyond what `deploy/server/Caddyfile` shows); whether any open site branch also adds a migration `0010_*`.
- Site files this plan imitates, by name: `src/accounts/session.rs` (`new_secret`, `hash`, `bearer`, `SignedIn`, `SessionRejection`), `src/accounts/app.rs` (`device_label`, the app's bearer routes), `src/accounts/api.rs` (`Api` extractor, `error`, `db_failed`, `cross_site`, `rfc3339`, `export`, `delete_me`), `src/accounts/web.rs` (`Accounts` extractor, `signin_url`, `window`, `AccountTemplate`, `account_page`), `src/accounts/db.rs` (`Db`, `connect_lazy`, `migrate`, `create_session`, `delete_expired_sessions`, `delete_account_in`), `src/accounts/revoke.rs` (`run_loop`), `src/reviews/db.rs` (`impl Db` in another module, `try_worker_lock`, `delete_account_returning_handle`), `src/reviews/settings.rs` (`from_lookup`), `src/tasks/limits.rs` (`Limits::allow`), `src/tasks/mod.rs` (`Clock`, `Quota`, `TaskSettings::blocked`), `src/auth/oauth.rs` (`guarded`, `consent`, the private `ClientIp` extractor), `src/auth/seal.rs` (`seal`, `open`), `src/web/request.rs` (`client_ip`, `same_site_post`), `src/web/mod.rs` (`AppState`, `router`), `src/main.rs` (`serve`), `migrations/0001…0009`, `tests/common/accounts.rs` (`AccountsApp`, `Browser`, `send`), `tests/accounts_app.rs` (`call`), `.github/workflows/ci.yml` (Postgres 17 service, `DATABASE_URL`), `deploy/server/compose.yml` (blue/green: two server processes can run at once).

## Global Constraints

- Two repositories. Client side: `/Users/marchica/Progetti/naturae-transits`, local git only, as in phase 1. Site side: a **new git worktree** of `Naturae-wiki/website` on a branch `feat/compute` from `origin/main` (create it with superpowers:using-git-worktrees). Never edit `/Users/marchica/Progetti/Naturae.wiki` or `/Users/marchica/Progetti/naturae-website-signin-reader`. No push, no pull request, no deploy without Giuseppe.
- `transit-core` is not touched in phase 2 (another line of work is changing it). The protocol crate does not depend on it; only the CLI and the CLI's tests link both.
- The protocol never re-declares the report's fields. It carries the engine's `Report::canonical_json()` as a string, its SHA-256, and reads through a small, documented envelope only `algorithm`, `params` (raw), `tic`, `sectors[].{sector,sha256,status}` and the `sector` of each entry of `periodic` and `dips`. Everything else in the report may change without touching the protocol.
- The server stores the report **as text, byte for byte**, never as `jsonb` and never re-serialised: its digest must stay recomputable.
- The client receives no URLs, no file names and no code from the server: a TIC, a list of sectors, an engine string and the engine's parameters, which must equal its own `Params::default()` (D5). Every download URL is `BUCKET` + `sector_prefix(tic, sector)` + a key from that prefix's listing that passes `valid_light_curve_key`. Redirects are never followed.
- Site conventions, all mandatory: plain `sqlx::query` with `.bind` (no compile-time macros, no string-built SQL except constant column lists as in `reviews/db.rs`), lower-case SQL migrations with a comment per table, JSON errors `{"error": "<code>"}` via `accounts::api::error`, 503 with `Retry-After: 30` on database failure via `db_failed`, the injected `Clock`, in-memory `Limits` keyed per IP or per device, pages through `guarded(render(...))`, forms checked with `same_site_post`, tests with `#[sqlx::test(migrations = "./migrations")]` and a router harness like `AccountsApp`. `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` clean on both repositories.
- Tokens, device codes and user codes are never logged, never put in a URL path, and never stored except as SHA-256. Types holding them implement `Debug` with `<redacted>`.
- Language rules from the brand plan: user-facing text says *candidate*, never *planet found*. While a campaign is `experimental` (every campaign in phase 2), the client and the site say *signals* and *experimental engine, not candidates*; nothing is shown publicly.
- English for code, comments, commits and docs. Conventional Commits, no model or tool names. Commit after every task in the repository it touched.
- Tests needing the network are `#[ignore]`. `cargo test` works offline in the transits repository; the site's tests need only the Postgres that CI already provides.
- Product name: a single constant `PRODUCT_NAME` per repository (`"Naturae Observatory"`, placeholder until Giuseppe chooses). Code names stay `compute`, `transit-protocol`, `naturae-transits`.

## Decisioni aperte

Each item: the options, the recommendation this plan follows, and why. Giuseppe decides; a different choice changes only the tasks named.

**D1. Tables: five, five, or six.** The brand plan lists five (linked computers, campaigns, tasks, results, candidates); the design lists five (campaigns, tasks, assignments, results, candidates); the device-code flow needs a sixth thing, the pending link. *Recommendation:* six tables: `compute_links`, `compute_devices`, `compute_campaigns`, `compute_tasks`, `compute_assignments` (an assignment row also holds its result, so "assignments" and "results" are one table), `compute_candidates`. *Why:* a result never exists without the copy it answers, and one row per copy makes idempotency and expiry a single-row question. Pending links are short-lived and must not sit in the devices table, where a half-approved row would look like a token. (Tasks 3–5.)

**D2. What a task names.** The design says the server gives "l'identificativo TIC e l'elenco dei file"; the brand plan says "stella, settori, elenco dei file". The security requirement is that a malicious server cannot make the client fetch arbitrary URLs. *Options:* (a) server sends object keys, client validates them against the TIC and sector; (b) server sends TIC and sectors only, client lists the bucket itself. *Recommendation:* (b). *Why:* nothing the server sends becomes part of a URL except two integers, so the check is structural rather than a filter that must be right; the listing costs one small request per sector. The submitted result still names the keys and file SHA-256 it used, so copies are compared on the same files. (Tasks 1, 2, 8.)

**D3. Name of the loop command.** Brand plan: `work`. Request for this plan: "`run` loop". *Recommendation:* `work`. *Why:* the CLI already has `analyze`, `validate`, `fetch`; `run` reads as "run an analysis". (Task 8.)

**D4. One task = one star with all its sectors (design) vs the test campaign's lists.** The validation lists have one sector per star. *Recommendation:* keep the model (a task carries a sorted list of sectors, 1 to 120) and let the first campaign list one sector per star from `validation/targets/planets-c.csv`; `campaign build --all-sectors` probes the bucket for every sector and is used for real campaigns later. *Why:* the coordinator is tested on known answers first; multi-sector tasks cost nothing extra in the protocol. (Task 9.)

**D5. Parameters sent by the server.** The design allows "parametri entro limiti fissati nel programma". *Options:* (a) any `Params` within bounds hard-coded in the client; (b) only the client's own `Params::default()`. *Recommendation:* (b) for phase 2. *Why:* bounds that keep a volunteer's CPU safe were never measured, the engine is not cleared, and (b) is a strict subset of what the design allows: relaxing it later needs only a client release. (Tasks 1, 8.)

**D6. How the site gets `transit-protocol`.** The transits repository is local-only; the site builds in GitHub CI. *Options:* (a) git dependency on a public `Naturae-wiki/transits` at a tag; (b) publish on crates.io; (c) vendor a copy under `vendor/transit-protocol` in the site, as the site already does with `vendor/katex-rs`, plus a check that the copy matches. *Recommendation:* (c) until the transits repository is public, then (a). *Why:* works today with no account or publication, and mirrors the brand plan's "copia automatica con test". (Tasks 1, 3.)

**D7. How campaigns get into the site.** *Options:* (a) an admin API called by the CLI with a verifier token; (b) a server subcommand `naturae compute-import <file>` run inside the container; (c) SQL by hand. *Recommendation:* (a) `POST /api/v1/compute/campaigns`, verifier scope only. *Why:* testable with the router harness, no file copying into containers, and the site still does no computing (the CLI builds the list). (Tasks 5, 9.)

**D8. Who may hold a verifier token.** The site knows maintainers only through a GitHub login in `NATURAE_MAINTAINERS`, which lives in the task server's settings (`TaskSettings::is_maintainer_login`, used by `reviews::web::is_maintainer`). *Options:* (a) reuse that; (b) a separate `NATURAE_COMPUTE_VERIFIERS` list of account UUIDs. *Recommendation:* (b). *Why:* compute must not depend on the GitHub task server being configured, and a verifier key is a stronger right than a maintainer's task quota; account UUIDs are what the compute tables use. (Task 4.)

**D9. Comparing copies.** The design wants bit-identical results and allows a declared tolerance if platforms differ. A tolerance needs the engine's types, which the site does not link. *Recommendation:* exact digest equality in phase 2; the closed test measures cross-platform agreement (Task 12). If it is below 100 %, a tolerance comparator is designed for the verifier CLI, not the site. *Why:* keeps the site engine-free and makes the first measurement honest.

**D10. Late results.** *Recommendation:* a result for an expired assignment is accepted while its task still needs copies; a result for a finished task gets `410 gone`. *Why:* a volunteer's laptop that slept through a deadline still did the work; BOINC behaves the same.

**D11. Account deletion and results.** The site's privacy page says data is kept "until you delete your account". Results are science data published CC BY 4.0. *Options:* (a) delete the account's results; (b) keep them with `account_id` and `device_id` set to null. *Recommendation:* (b), stated on the privacy page and on the `/link` confirmation page before linking, with the candidate credit (`found_by`) set to null as reviewer credits are removed today. *Why:* deleting results would silently change quorum history and published archives; an unlinked report holds no personal data (TIC, parameters, file hashes, numbers). (Tasks 3, 6.)

**D12. Catalogue cross-match.** The design says the server cross-matches candidates with TOIs and binary catalogues; the site has no catalogue ingest and must stay light. *Recommendation:* phase 4, done by the verifier CLI, which attaches the matches when it confirms a task. Phase 2 stores signals only. *Why:* nobody sees candidates in phase 2.

**D13. Public profile.** The brand plan puts "stelle analizzate e candidati" on the public profile, but public profiles exist only for accounts with a GitHub sign-in (`/people/<github-login>`, `accounts/profile.rs`); Google- and Apple-only readers have none. *Recommendation:* no profile change in phase 2; decide with phase 4. *Why:* engine experimental; the profile model needs its own decision.

**D14. Token on headless Linux.** The brand plan says the OS keychain. Linux servers without Secret Service have none. *Recommendation:* keychain by default; `--token-file <path>` only when given explicitly, created `0600`, refused if group- or world-readable. *Why:* friends may run it on a home server; a silent file fallback would weaken every desktop install.

**D15. Token lifetime.** *Recommendation:* no fixed expiry; a device unused for 90 days is deleted, the same as `session::MAX_AGE`. *Why:* a running computer must not be signed out mid-campaign; an abandoned one should not stay valid for ever.

**D16. "Update required".** The brand plan says the program updates itself; self-update is phase 3. *Recommendation:* the CLI prints what version is needed and exits with code 3. *Why:* nothing to update with yet.

**D17. CPU priority.** The design says the engine runs at low priority. *Recommendation:* phase 2 defaults to `--jobs 1` and documents `nice -n 19`; real priority and pause-on-battery are the app's job in phase 3. *Why:* the CLI is for a closed test with friends; lowering priority portably needs platform code that belongs with the app.

**D18. Migration number.** Next free number on `origin/main` is `0010`. Another branch may take it. *Recommendation:* name it `0010_compute.sql`, check `migrations/` on `main` right before merging and renumber if needed (`set_ignore_missing(true)` tolerates gaps, not duplicates).

## Review Focus

1. A compute token is never accepted where a session is (`GET /api/v1/me` with it answers 401), and a session secret is never accepted by `/api/v1/compute/*`. (Task 4)
2. Two claims at the same instant never hold more live copies of a task than it needs, and one account never holds two copies of one task. (Task 5)
3. A submission is accepted only if its report's SHA-256, engine, parameters, TIC, sectors and file digests all match the assignment; the same submission twice is answered the same way and stored once. (Tasks 1, 5)
4. No path from server data to a URL other than `https://stpubdata.s3.amazonaws.com/` plus a key validated for that TIC and sector; a 3xx from the bucket or the site is an error. (Tasks 2, 7)
5. Deleting an account removes its devices and pending links and leaves its results unlinked; the export lists its computers and results. (Tasks 3, 6)
6. A task with any periodic signal or dip never yields a candidate without a matching trusted result. (Task 5)

## The wire protocol

All requests are JSON over HTTPS to `https://naturae.wiki`. Every request except the public `stats` carries `Naturae-Compute-Protocol: 1` and `User-Agent: naturae-transits/<version> (<engine>; <platform>)`. Authenticated requests carry `Authorization: Bearer nct_<43 base64url characters>`.

| Method and path | Auth | Purpose |
| --- | --- | --- |
| `POST /api/v1/compute/link` | none | Start linking: returns a device code and a user code |
| `POST /api/v1/compute/link/poll` | device code | Pending, denied, expired, or the token (once) |
| `POST /api/v1/compute/tasks/claim` | token | One task, or none with `retry_after` |
| `POST /api/v1/compute/tasks/{id}/result` | token | The report of assignment `{id}` |
| `POST /api/v1/compute/tasks/{id}/release` | token | Give an assignment back |
| `GET /api/v1/compute/me` | token | Counts for this account, for the program |
| `DELETE /api/v1/compute/device` | token | The computer unlinks itself |
| `POST /api/v1/compute/campaigns` | verifier token | Upload a campaign |
| `POST /api/v1/compute/campaigns/{name}/state` | verifier token | `active` / `paused` / `closed` |
| `GET /api/v1/compute/admin/disputed` | verifier token | Tasks waiting for a human |
| `GET /api/v1/compute/stats` | none | Public counts, no personal data |
| `GET /link`, `POST /link`, `POST /link/confirm` | site session | The page where the reader confirms a computer |
| `GET /api/v1/me/computers`, `DELETE /api/v1/me/computers/{id}` | site session | The account page's list and revoke |

`{id}` is the assignment's UUID: the client calls it the task id. Server-side task ids (`bigserial`) are never sent.

### Errors

Body `{"error": "<code>", ...}`. Unknown codes from a newer server parse as `unknown` and are treated as a retryable failure.

| Status | `error` | Extra fields | Client does |
| --- | --- | --- | --- |
| 400 | `invalid_request` | | stop, report a bug |
| 400 | `authorization_pending` / `slow_down` / `access_denied` / `expired_token` | | RFC 8628 meanings |
| 401 | `invalid_token` | | stop; tell the user to run `link` |
| 403 | `blocked`, `not_in_test`, `forbidden` | | stop, print the message |
| 404 | `not_found` | | drop that assignment |
| 404 (empty) | | | compute is off on this server |
| 409 | `already_submitted` | | keep the result file as `.conflict`, log |
| 409 | `engine_mismatch` | `engines: [..]` | exit 3: "this server needs engine X" |
| 409 | `too_many_devices` | | stop |
| 410 | `gone` | | drop that assignment |
| 413 | `too_large` | | drop, log |
| 422 | `invalid_result` | `reason` | drop, log: a client bug |
| 426 | `upgrade_required` | `min_protocol`, `max_protocol` | exit 3 |
| 429 | `rate_limited` | `Retry-After` header | back off |
| 503 | `unavailable` | `Retry-After` header | back off |

### Examples

Start linking:

```http
POST /api/v1/compute/link
{"device":"Giuseppe's MacBook Pro","scope":"volunteer",
 "client":{"client":"naturae-transits 0.2.0","engine":"transit-core 0.4.0","platform":"macos-aarch64"}}

200 {"device_code":"<43 chars>","user_code":"WDJB-MJHT",
     "verification_uri":"https://naturae.wiki/link",
     "verification_uri_complete":"https://naturae.wiki/link?code=WDJB-MJHT",
     "expires_in":600,"interval":5}
```

Poll:

```http
POST /api/v1/compute/link/poll
{"device_code":"<43 chars>"}

400 {"error":"authorization_pending"}
200 {"token":"nct_<43 chars>","device_id":"0b6f…","scope":"volunteer"}
```

Claim:

```http
POST /api/v1/compute/tasks/claim
{"client":{"client":"naturae-transits 0.2.0","engine":"transit-core 0.4.0","platform":"macos-aarch64"}}

200 {"task":{"id":"5a1e…","role":"copy","campaign":"known-planets-test-1","tic":261136679,
     "sectors":[1],"engine":"transit-core 0.4.0","params":"{\"min_points\":500,…}",
     "deadline":"2026-12-12T10:00:00Z","experimental":true},"retry_after":null}
200 {"task":null,"retry_after":900}
```

Result:

```http
POST /api/v1/compute/tasks/5a1e…/result
{"client":{…},
 "report":"{\"algorithm\":\"transit-core 0.4.0\",\"params\":{…},\"tic\":261136679,…}",
 "report_sha256":"9f2c…",
 "missing_sectors":[],
 "files":[{"sector":1,"key":"tess/public/tid/s0001/0000/0002/6113/6679/tess2018206045859-s0001-0000000261136679-0120-s_lc.fits","sha256":"77ab…","bytes":2039040}],
 "wall_seconds":3.1}

200 {"status":"accepted"}
200 {"status":"duplicate"}
422 {"error":"invalid_result","reason":"wrong_params"}
```

Me:

```http
GET /api/v1/compute/me
200 {"device":{"id":"0b6f…","label":"Giuseppe's MacBook Pro","scope":"volunteer"},
     "account":{"name":"Giuseppe"},
     "stars_analysed":12,"results_pending":1,"results_agreed":10,"results_outvoted":0,
     "signals":2,"experimental":true,
     "campaigns":[{"name":"known-planets-test-1","title":"Test: known planets","experimental":true,"tasks":100,"done":40}]}
```

### Compatibility rules

| Change | Protocol version | Effect |
| --- | --- | --- |
| New optional field in any message | unchanged | Both sides ignore unknown fields (no `deny_unknown_fields` on wire types) |
| New error code | unchanged | Old clients see `unknown`: back off and retry |
| New required field, removed field, changed meaning | `PROTOCOL_VERSION + 1` | Server keeps answering every version in `MIN_PROTOCOL..=PROTOCOL_VERSION`; raise `MIN_PROTOCOL` no sooner than 30 days after the new client is out; older clients get 426 |
| Client newer than server | | 426 with `max_protocol`: the client says "the server is older than this program, try later" |
| New engine version | not a protocol change | A new campaign with the new `engine`; clients on the old engine get 409 `engine_mismatch` once no active campaign uses their engine |
| Report fields change | not a protocol change | Only the envelope's fields are read; a change to those is an engine change that must keep them (tested by golden fixtures) |

The protocol version is sent only in the header; the `Compute` extractor checks it before anything else.

## Data model

`migrations/0010_compute.sql`:

```sql
-- Volunteer computing: computers linked to reader accounts, campaigns of stars to search, the
-- copies handed out with their results, and the signals waiting for review. No address is
-- stored, and nothing about a computer except the name its owner gives it, its platform and
-- the program's version.

-- A computer asking to be linked: the code it shows and the secret it polls with, both as
-- SHA-256. Deleted when the computer gets its token, and an hour after it expires.
create table compute_links (
    id uuid primary key,
    device_code_hash bytea not null unique,
    user_code_hash bytea not null unique,
    label text not null,
    platform text not null,
    client text not null,
    scope text not null check (scope in ('volunteer', 'verifier')),
    created_at timestamptz not null,
    expires_at timestamptz not null,
    account_id uuid null references accounts (id) on delete cascade,
    approved_at timestamptz null,
    denied_at timestamptz null,
    last_poll_at timestamptz null
);

-- A linked computer. The computer keeps a random token; only its SHA-256 is here. Deleted
-- when its owner unlinks it, and after 90 days without use.
create table compute_devices (
    id uuid primary key,
    account_id uuid not null references accounts (id) on delete cascade,
    token_hash bytea not null unique,
    label text not null,
    scope text not null check (scope in ('volunteer', 'verifier')),
    platform text not null,
    client text not null,
    engine text not null,
    created_at timestamptz not null,
    last_used_at timestamptz not null
);
create index compute_devices_account_idx on compute_devices (account_id);

-- A list of stars, the engine version and the parameters they are searched with.
create table compute_campaigns (
    id uuid primary key,
    name text not null unique check (name ~ '^[a-z0-9][a-z0-9-]{0,63}$'),
    title text not null,
    engine text not null,
    -- The engine's Params as canonical JSON, compared byte for byte with each report's.
    params text not null,
    copies int not null check (copies between 1 and 3),
    verify_permille int not null check (verify_permille between 0 and 1000),
    deadline_hours int not null check (deadline_hours between 1 and 336),
    priority int not null,
    experimental boolean not null,
    state text not null check (state in ('active', 'paused', 'closed')),
    created_at timestamptz not null,
    created_by uuid null references accounts (id) on delete set null
);

-- One star of a campaign with the sectors to search.
create table compute_tasks (
    id bigserial primary key,
    campaign_id uuid not null references compute_campaigns (id) on delete cascade,
    tic bigint not null check (tic between 1 and 9999999999),
    sectors smallint[] not null check (cardinality(sectors) between 1 and 120),
    priority int not null,
    -- Copies that must agree; starts at the campaign's `copies`, grows by one after a
    -- disagreement, at most 3.
    needed int not null check (needed between 1 and 3),
    state text not null check (state in ('open', 'verifying', 'done', 'disputed')),
    agreed_sha256 text null,
    signals int null,
    verified boolean not null default false,
    finished_at timestamptz null,
    unique (campaign_id, tic)
);
create index compute_tasks_work_idx on compute_tasks (campaign_id, priority, id)
    where state in ('open', 'verifying');

-- One copy handed to one computer, and its result once sent. The report is kept as the
-- engine wrote it, so its SHA-256 can always be checked again. Deleting an account keeps its
-- results without the account (they are published under CC BY 4.0 and hold no personal data).
create table compute_assignments (
    id uuid primary key,
    task_id bigint not null references compute_tasks (id) on delete cascade,
    role text not null check (role in ('copy', 'verify')),
    account_id uuid null references accounts (id) on delete set null,
    device_id uuid null references compute_devices (id) on delete set null,
    claimed_at timestamptz not null,
    deadline timestamptz not null,
    released_at timestamptz null,
    release_reason text null,
    submitted_at timestamptz null,
    client text null,
    platform text null,
    report text null,
    report_sha256 text null,
    missing_sectors smallint[] null,
    files jsonb null,
    wall_seconds double precision null,
    outcome text null check (outcome in ('pending', 'agreed', 'outvoted', 'verified', 'refuted', 'trusted')),
    check ((submitted_at is null) = (report is null)),
    check ((report is null) = (report_sha256 is null))
);
create index compute_assignments_task_idx on compute_assignments (task_id);
create index compute_assignments_account_idx on compute_assignments (account_id, claimed_at);
create index compute_assignments_live_idx on compute_assignments (device_id)
    where submitted_at is null and released_at is null;

-- A signal of a verified task: one periodic signal or one dip of the agreed report, by its
-- place in that list. Waits for review (phase 4); never public before it is approved.
create table compute_candidates (
    id bigserial primary key,
    task_id bigint not null references compute_tasks (id) on delete cascade,
    kind text not null check (kind in ('periodic', 'dip')),
    sector smallint not null,
    ordinal int not null,
    found_by uuid null references accounts (id) on delete set null,
    found_assignment uuid null references compute_assignments (id) on delete set null,
    status text not null check (status in ('experimental', 'unreviewed')),
    created_at timestamptz not null,
    unique (task_id, kind, ordinal)
);
```

An assignment is **live** when `submitted_at is null and released_at is null and device_id is not null and deadline > now`. Revoking a device (row deleted, `device_id` set null) therefore frees its tasks at once; nothing sweeps expired assignments for correctness.

### Task lifecycle

```
open ──(enough agreeing copies, no signals, not sampled)──────────────▶ done
open ──(enough agreeing copies, signals or sampled)──▶ verifying ──(verifier equal)──▶ done, verified, candidates
                                                         └──(verifier differs)──▶ disputed
open ──(copies disagree, needed < 3)──▶ open with needed + 1
open ──(3 results, no two equal)──▶ disputed
open ──(a verifier-scope result arrives as a copy)──▶ done, verified (its own digest is trusted)
```

"Agreeing" means equal `report_sha256` from results of **different accounts** (a null account counts as distinct). `signals` = `periodic.len() + dips.len()` of the agreed report's envelope; `variables` are not signals. Sampled: `rand::random::<u32>() % 1000 < verify_permille`. Outcomes: copies equal to the agreed digest become `agreed`, the rest `outvoted`; after verification, `agreed` becomes `verified` or `refuted`; the verifier's own result is `trusted`. Candidates are inserted only when a task reaches `done` with `verified = true` and `signals > 0`, one per periodic signal and per dip, `found_by` = the account of the earliest-submitted agreeing copy, `status = 'experimental'` if the campaign is experimental.

### Limits

Constants in `src/compute/mod.rs`, enforced with `Limits::allow` (in memory, per server process, as for wiki tasks; a blue/green switch briefly doubles them, which is acceptable).

| Key | Limit |
| --- | --- |
| Any `/api/v1/compute/*` request, per IP (before the token is looked up) | 300 / minute |
| `POST /link`, per IP | 10 / hour |
| `POST /link/poll`, per device code | 1 / `interval` (5 s); faster gets `slow_down` |
| Wrong user codes on `/link`, per account | 10 / 10 minutes |
| `/link` pages, per IP | the existing `Accounts` limit (20 / minute) |
| Claims, per device | 60 / hour |
| Results, per device | 120 / hour |
| Claims, per volunteer account | 600 / day (verifier accounts: no daily limit) |
| Live assignments, per device / per account | 4 / 16 |
| Linked devices, per account | 10 |
| Request body | 2 MiB; `POST /campaigns` 32 MiB (`DefaultBodyLimit` per route) |
| Report string | 1 MiB (`MAX_REPORT_BYTES`) |
| Campaign | 100 000 tasks |
| `retry_after` with no work | 600–1200 s, random |

### Personal data and how long it stays

| Where | What | Kept until |
| --- | --- | --- |
| `compute_links` | account (once approved), label, platform, client version, timestamps | token issued, or 1 hour after expiry |
| `compute_devices` | account, label (the owner's choice, default the host name), platform (`macos-aarch64`), client and engine versions, created and last-used times | unlinked, revoked, account deleted, or 90 days unused |
| `compute_assignments` without a result | account, device, claim and deadline times, release reason | 30 days after deadline or release |
| `compute_assignments` with a result | account and device (set null on deletion), times, client, platform, report, file digests, wall time | for good (science record); unlinked when the account is deleted |
| `compute_candidates` | `found_by` account | for good; `found_by` set null on deletion |
| Server memory | per-IP and per-device request counters | minutes; never written |
| Logs | assignment and task ids, device ids, outcomes; never tokens, codes, labels or IPs beyond the access log's existing behaviour | log rotation |

The report itself holds the TIC, the parameters, file SHA-256 and numbers: no personal data. No IP address, hardware identifier or email is stored. The account export (`GET /api/v1/me/export`) gains a `compute` section with the devices and the account's results (assignment id, campaign, TIC, submitted time, digest, outcome).

## Files

```
naturae-transits (this repository)
  Cargo.toml                                   add crates/transit-protocol to members
  crates/transit-protocol/
    Cargo.toml  README.md
    src/lib.rs        constants, re-exports
    src/wire.rs       message types
    src/task.rs       Task::validate, CampaignFile::validate, sector_prefix, valid_light_curve_key
    src/report.rs     sha256_hex, ReportEnvelope, parse_envelope
    src/check.rs      TaskSpec, check_submission, Refusal
    src/label.rs      clean_label
    tests/golden/*.json
    tests/golden.rs
  crates/naturae-transits/src/
    mast.rs           → uses transit_protocol::{BUCKET, sector_prefix}; no redirects; size caps
    fetch.rs          light_curves(tic, sectors, dir, limits) for `work`
    api.rs            HTTP client of the coordinator (trait Coordinator, HttpCoordinator)
    token.rs          keychain and --token-file storage
    link.rs           link / unlink / status commands
    work.rs           the work loop, state file, back-off
    campaign.rs       campaign build / upload
    main.rs           new subcommands
  crates/naturae-transits/tests/
    protocol_digest.rs   protocol digest == engine digest
    support/http_stub.rs tiny HTTP responder for client tests
    e2e.rs               #[ignore] end-to-end with a local site and a fake bucket
  tools/sync-protocol.sh   copies the protocol crate into a site checkout's vendor/
  tools/e2e/run.sh          starts Postgres, the site and the fake bucket, runs e2e.rs
  docs/compute-runbook.md   closed-test runbook (Task 12)

website (new worktree, branch feat/compute)
  Cargo.toml                        transit-protocol = { path = "vendor/transit-protocol" }
  vendor/transit-protocol/          vendored copy + SOURCE.txt (commit and tree hash)
  migrations/0010_compute.sql
  src/lib.rs                        pub mod compute;
  src/compute/mod.rs                ComputeContext, constants, routes()
  src/compute/settings.rs           ComputeSettings::from_lookup
  src/compute/auth.rs               Compute and Device extractors
  src/compute/db.rs                 impl Db: links, devices
  src/compute/work_db.rs            impl Db: campaigns, claim, submit, quorum, stats, cleanup, export
  src/compute/link.rs               /api/v1/compute/link*, /link pages, /api/v1/me/computers
  src/compute/work.rs               claim, result, release, me, unlink, campaigns, admin
  src/compute/stats.rs              /api/v1/compute/stats
  src/compute/cleanup.rs            run_loop
  templates/link.html  link_confirm.html  link_done.html
  templates/account.html            Computers card
  templates/privacy.html            Volunteer computing section
  assets/js/account-page.js         revoke a computer
  src/web/mod.rs  src/main.rs  src/accounts/api.rs  src/accounts/web.rs   (changes listed per task)
  tests/common/compute.rs  tests/compute_link.rs  tests/compute_work.rs  tests/compute_account.rs
  tests/vendor_protocol.rs
  deploy/README.md                  new environment variables
```

## Interfaces

| Item | Produced by | Used by |
| --- | --- | --- |
| `transit_protocol::{PROTOCOL_VERSION, MIN_PROTOCOL, PROTOCOL_HEADER, TOKEN_PREFIX, BUCKET, MAX_*}` | 1 | 3–8 |
| `ClientInfo, Scope, Role, LinkRequest, LinkStart, PollRequest, LinkGranted, ClaimRequest, ClaimResponse, Task, ReleaseRequest, ReleaseReason, ResultSubmission, FileDigest, ResultReceipt, ReceiptStatus, MeResponse, CampaignFile, CampaignTask, ErrorBody, ErrorCode` | 1 | 3–9 |
| `Task::validate`, `CampaignFile::validate` | 1 | 5, 8, 9 |
| `sector_prefix`, `valid_light_curve_key` | 1 | 2, 5 |
| `sha256_hex`, `parse_envelope`, `ReportEnvelope::signals` | 1 | 5, 8 |
| `TaskSpec`, `check_submission`, `Refusal::code` | 1 | 5, 8 |
| `clean_label` | 1 | 4, 7 |
| `fetch::light_curves`, `fetch::Limits` | 2 | 8 |
| `compute::ComputeContext`, `ComputeSettings`, `Compute`, `Device` extractors | 3 | 4, 5, 6 |
| `Db::{start_link, link_for_code, approve_link, deny_link, poll_link, device_by_token, touch_device, devices_of, delete_device, insert_device}` | 4 | 5, 6, tests |
| `Db::{create_campaign, set_campaign_state, claim, submit, release, disputed}` | 5 | 6 |
| `Db::{compute_me, compute_stats, compute_cleanup, compute_export}` | 6 | 6 |
| `api::{Coordinator, HttpCoordinator, ApiError}`, `token::{TokenStore, Keychain, TokenFile}` | 7 | 8, 9 |
| `work::{State, run}` | 8 | 10 |

## Agents

| Task | Model | Effort | Why |
| --- | --- | --- | --- |
| 1 Protocol crate | sonnet | medium | types and rules spelled out here; golden files |
| 2 Safe bucket access | sonnet | medium | small surface, security tests named |
| 3 Site: vendor, schema, skeleton | sonnet | medium | follows existing site patterns file by file |
| 4 Site: linking computers | opus | high | issues credentials: CSRF, code guessing, scope escalation, two token stores that must never cross |
| 5 Site: campaigns, claim, result, quorum | opus | high | concurrent claims, idempotency and a state machine whose mistakes silently corrupt science results |
| 6 Site: me, stats, cleanup, account, privacy | sonnet | medium | queries and pages over the tables of 4 and 5 |
| 7 Client: API, token, link/unlink/status | sonnet | medium | HTTP client and keychain, tests named |
| 8 Client: work loop | sonnet | medium | crash points listed; the server is idempotent, so a repeat is harmless |
| 9 Client: campaign build and upload | sonnet | light | glue over the listing code and the protocol types |
| 10 End-to-end harness | opus | high | first time both repositories run together; a failure can come from either side |
| 11 Security review | opus | high | adversarial reading of auth, fetch and submission paths |
| 12 Rollout and closed test | sonnet | light | configuration and a runbook; Giuseppe acts |
| Reviews of 1–3, 6–9, 12 | sonnet | medium | |
| Reviews of 4, 5, 10 and the final one | opus | high | |

Order and parallelism: **1 and 2** in parallel. Then **3, 7 and 9** in parallel (3 needs 1; 7 needs 1; 9 needs 1 and 2). Then **4 and 5** in parallel in separate worktrees of the site branch (they touch disjoint files created empty by 3; merge 4 first, then 5). Then **6** (needs 4, 5) and **8** (needs 2, 7) in parallel. Then **10**, **11**, **12** in sequence.

---

### Task 1: The `transit-protocol` crate

**Files:** `Cargo.toml` (workspace members), `crates/transit-protocol/**`, `tools/sync-protocol.sh`.

**Depends on:** nothing.

**Produces** (all public; wire types derive `Debug, Clone, PartialEq, Serialize, Deserialize`; enums `#[serde(rename_all = "snake_case")]`; no `deny_unknown_fields`):

```rust
pub const PROTOCOL_VERSION: u32 = 1;
pub const MIN_PROTOCOL: u32 = 1;
pub const PROTOCOL_HEADER: &str = "Naturae-Compute-Protocol";
pub const TOKEN_PREFIX: &str = "nct_";
pub const BUCKET: &str = "https://stpubdata.s3.amazonaws.com/";
pub const MAX_TIC: u64 = 9_999_999_999;
pub const MAX_SECTOR: u16 = 999;
pub const MAX_SECTORS: usize = 120;
pub const MAX_REPORT_BYTES: usize = 1 << 20;
pub const MAX_LABEL_CHARS: usize = 60;
pub const MAX_CAMPAIGN_TASKS: usize = 100_000;
pub const MAX_PARAMS_BYTES: usize = 16 * 1024;

pub struct ClientInfo { pub client: String, pub engine: String, pub platform: String }
pub enum Scope { Volunteer, Verifier }
pub enum Role { Copy, Verify }

pub struct LinkRequest { pub device: String, pub scope: Scope, pub client: ClientInfo }
pub struct LinkStart { pub device_code: String, pub user_code: String, pub verification_uri: String,
                       pub verification_uri_complete: String, pub expires_in: u32, pub interval: u32 }
pub struct PollRequest { pub device_code: String }
pub struct LinkGranted { pub token: String, pub device_id: Uuid, pub scope: Scope }

pub struct ClaimRequest { pub client: ClientInfo }
pub struct ClaimResponse { pub task: Option<Task>, pub retry_after: Option<u32> }
pub struct Task { pub id: Uuid, pub role: Role, pub campaign: String, pub tic: u64, pub sectors: Vec<u16>,
                  pub engine: String, /// canonical JSON of the engine's Params
                  pub params: String,
                  #[serde(with = "time::serde::rfc3339")] pub deadline: OffsetDateTime,
                  pub experimental: bool }
pub struct ReleaseRequest { pub reason: ReleaseReason }
pub enum ReleaseReason { Stopped, BadFile, RefusedTask, NoSpace }

pub struct ResultSubmission { pub client: ClientInfo, /// Report::canonical_json(), verbatim
                              pub report: String, pub report_sha256: String,
                              pub missing_sectors: Vec<u16>, pub files: Vec<FileDigest>, pub wall_seconds: f64 }
pub struct FileDigest { pub sector: u16, pub key: String, pub sha256: String, pub bytes: u64 }
pub struct ResultReceipt { pub status: ReceiptStatus }
pub enum ReceiptStatus { Accepted, Duplicate }

pub struct MeResponse { pub device: MeDevice, pub account: MeAccount, pub stars_analysed: u64,
                        pub results_pending: u64, pub results_agreed: u64, pub results_outvoted: u64,
                        pub signals: u64, pub experimental: bool, pub campaigns: Vec<CampaignProgress> }
pub struct MeDevice { pub id: Uuid, pub label: String, pub scope: Scope }
pub struct MeAccount { pub name: String }
pub struct CampaignProgress { pub name: String, pub title: String, pub experimental: bool, pub tasks: u64, pub done: u64 }

pub struct CampaignFile { pub name: String, pub title: String, pub engine: String, pub params: String,
                          pub copies: u8, pub verify_permille: u16, pub deadline_hours: u16, pub priority: i32,
                          pub experimental: bool, pub tasks: Vec<CampaignTask> }
pub struct CampaignTask { pub tic: u64, pub sectors: Vec<u16>, #[serde(default)] pub priority: i32 }

pub struct ErrorBody { pub error: ErrorCode,
                       #[serde(default, skip_serializing_if = "Option::is_none")] pub reason: Option<String>,
                       #[serde(default, skip_serializing_if = "Option::is_none")] pub min_protocol: Option<u32>,
                       #[serde(default, skip_serializing_if = "Option::is_none")] pub max_protocol: Option<u32>,
                       #[serde(default, skip_serializing_if = "Vec::is_empty")] pub engines: Vec<String> }
pub enum ErrorCode { InvalidRequest, InvalidToken, Blocked, NotInTest, Forbidden, NotFound, Gone,
                     AlreadySubmitted, EngineMismatch, TooManyDevices, TooLarge, InvalidResult,
                     UpgradeRequired, RateLimited, Unavailable, AuthorizationPending, SlowDown,
                     AccessDenied, ExpiredToken, #[serde(other)] Unknown }

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ProtocolError { #[error("{0}")] Invalid(&'static str) }

impl Task { pub fn validate(&self) -> Result<(), ProtocolError> }
impl CampaignFile { pub fn validate(&self) -> Result<(), ProtocolError> }
pub fn protocol_supported(version: u32) -> bool                       // MIN_PROTOCOL..=PROTOCOL_VERSION
pub fn sector_prefix(tic: u64, sector: u16) -> String                 // moved from naturae-transits/src/mast.rs, same output
pub fn valid_light_curve_key(key: &str, tic: u64, sector: u16) -> bool
pub fn sha256_hex(bytes: &[u8]) -> String                             // lowercase hex
pub fn clean_label(raw: &str) -> String

pub struct ReportEnvelope<'a> { pub algorithm: String, #[serde(borrow)] pub params: &'a RawValue,
                                pub tic: u64, pub sectors: Vec<EnvelopeSector>,
                                pub periodic: Vec<SignalRef>, pub dips: Vec<SignalRef> }
pub struct EnvelopeSector { pub sector: u16, pub sha256: String, pub status: String }
pub struct SignalRef { pub sector: u16 }
pub fn parse_envelope(report: &str) -> Result<ReportEnvelope<'_>, ProtocolError>
impl ReportEnvelope<'_> { pub fn signals(&self) -> usize }            // periodic.len() + dips.len()

pub struct TaskSpec<'a> { pub tic: u64, pub sectors: &'a [u16], pub engine: &'a str, pub params: &'a str }
pub enum Refusal { TooLarge, DigestMismatch, BadReport, WrongEngine, WrongParams, WrongStar,
                   WrongSectors, WrongFiles, BadTiming }
impl Refusal { pub fn code(&self) -> &'static str }                   // "too_large", "digest_mismatch", …
pub fn check_submission<'r>(spec: &TaskSpec<'_>, sub: &'r ResultSubmission) -> Result<ReportEnvelope<'r>, Refusal>
```

Rules the functions implement:

- `Task::validate`: `1 <= tic <= MAX_TIC`; `sectors` non-empty, at most `MAX_SECTORS`, strictly ascending, each `1..=MAX_SECTOR`; `campaign` matches `^[a-z0-9][a-z0-9-]{0,63}$`; `engine` 1–64 printable ASCII characters; `params` at most `MAX_PARAMS_BYTES` and a JSON object.
- `CampaignFile::validate`: the same for name, engine, params; `title` 1–120 characters without control characters; `copies` 1–3; `verify_permille` ≤ 1000; `deadline_hours` 1–336; 1 to `MAX_CAMPAIGN_TASKS` tasks, each passing the task rules, TICs unique.
- `valid_light_curve_key(key, tic, sector)`: `key == sector_prefix(tic, sector) + name` where `name` is exactly `tess` + 13 ASCII digits + `-s` + `{sector:04}` + `-` + `{tic:016}` + `-` + 4 ASCII digits + `-s_lc.fits`. No other character anywhere (so no `/`, `..`, `%`, `?`).
- `clean_label`: drop control characters and the bidirectional controls U+202A–U+202E, U+2066–U+2069, U+200E, U+200F; trim; keep at most `MAX_LABEL_CHARS` characters; empty becomes `"Computer"`. Same behaviour as the site's `accounts::app::device_label` plus the bidi rule.
- `check_submission`, in this order (first failure wins): `report.len() > MAX_REPORT_BYTES` → `TooLarge`; `report_sha256` not 64 lowercase hex or `!= sha256_hex(report)` → `DigestMismatch`; `parse_envelope` fails → `BadReport`; `algorithm != spec.engine` or `client.engine != spec.engine` → `WrongEngine`; `params.get() != spec.params` → `WrongParams`; `tic != spec.tic` → `WrongStar`; envelope sectors not strictly ascending, not a subset of `spec.sectors`, `missing_sectors` not ascending or overlapping them, or their union not equal to `spec.sectors` → `WrongSectors`; `files` not exactly one per envelope sector in the same order, a `sha256` different from that sector's, or a key failing `valid_light_curve_key` → `WrongFiles`; `wall_seconds` not finite or outside `0..=2_592_000` → `BadTiming`.
- The digest of a result is `sha256_hex(report.as_bytes())`. For a `report` equal to `Report::canonical_json()`, this equals `Report::digest()` (tested in `naturae-transits`, which links both crates).

`tools/sync-protocol.sh <site-checkout>`: copies `crates/transit-protocol/{Cargo.toml,src,README.md}` into `<site-checkout>/vendor/transit-protocol/` (replacing it), rewrites `version.workspace`/`edition.workspace`/`license.workspace` to literal values, and writes `SOURCE.txt` with the transits commit (`git rev-parse HEAD`, or `uncommitted`) and the SHA-256 of the sorted list of `sha256  path` lines of the copied files.

- [ ] **Step 1:** Create the crate, add it to the workspace. Golden files in `tests/golden/`: `link_request.json`, `link_start.json`, `link_granted.json`, `claim_request.json`, `claim_task.json`, `claim_none.json`, `release_request.json`, `result_submission.json`, `result_receipt.json`, `me.json`, `campaign_file.json`, `error_upgrade_required.json`, `error_engine_mismatch.json`; each is `serde_json::to_string_pretty` of an example value plus a newline.
- [ ] **Step 2:** Write the tests (fail first):
  - `tests/golden.rs`: for each golden file, `golden_<name>`: serialising the example equals the file bytes, and parsing the file equals the example.
  - `unknown_fields_are_ignored`: a `Task` JSON with an extra `"files_hint": [...]` parses and equals the example.
  - `unknown_error_code_is_unknown`: `{"error":"brand_new"}` parses with `error == ErrorCode::Unknown`.
  - `task_validate_accepts_example`, `task_validate_rejects` (table-driven: tic 0, tic `MAX_TIC + 1`, empty sectors, `[2, 1]`, `[1, 1]`, sector 0, sector 1000, 121 sectors, campaign `"Bad Name"`, campaign of 65 characters, engine with a newline, params `"[1]"`, params over 16 KiB).
  - `campaign_validate_rejects_duplicate_tic_and_zero_tasks`.
  - `sector_prefix_layout`: the two cases of phase 1 (`261136679, 1` and `25155310, 12`).
  - `light_curve_key_rules`: the real pi Men key passes; the same key with sector `s0002`, with another TIC, with `_dvt.fits`, `-a_fast-lc.fits`, a `../` inserted, a `%2F`, a `?x=1` suffix, a leading `/`, and the key under another prefix all fail.
  - `clean_label_rules`: control characters and `\u{202E}` removed, 70 characters cut to 60, `"   "` gives `"Computer"`.
  - `envelope_reads_engine_reports`: parses `../transit-core/tests/fixtures/pimen_s0001_report_0.2.json` and `..._0.3.json` (read as files, no crate dependency): `tic == 261136679`, one sector `1`, algorithm starts with `transit-core 0.`.
  - `envelope_ignores_new_engine_fields`: a report with `variables`, `noise_factor` and an unknown top-level field parses.
  - `check_submission_accepts_valid`, and one test per `Refusal` variant built from the valid case with one field changed (`check_submission_<variant>`), including `wrong_params_by_one_byte` (a space added inside params) and `files_out_of_order`.
  - `protocol_range`: `protocol_supported(1)`, not `0`, not `2`.
- [ ] **Step 3:** Implement; `cargo test -p transit-protocol` passes; clippy clean.
- [ ] **Step 4:** In `crates/naturae-transits/tests/protocol_digest.rs` (add `transit-protocol` as a dependency of the CLI): analyse the pi Men fixture with `Params::default()`; assert `sha256_hex(report.canonical_json().as_bytes()) == report.digest()`; `parse_envelope(&json)` succeeds, `params.get() == serde_json::to_string(&Params::default())`, `tic` and sectors match. Name: `protocol_digest_matches_engine`.
- [ ] **Step 5:** Replace `mast::sector_prefix` with a re-export of `transit_protocol::sector_prefix` (its tests stay and pass). Write `tools/sync-protocol.sh`. Commit `feat: transit-protocol crate with wire types and result checks`.

**Pass:** all tests above; `cargo test` for the workspace offline; no dependency of `transit-protocol` on `transit-core` (`cargo tree -p transit-protocol` shows none).

### Task 2: Safe access to the bucket

**Files:** `crates/naturae-transits/src/mast.rs`, new `crates/naturae-transits/src/fetch.rs`, `crates/naturae-transits/tests/support/http_stub.rs`.

**Depends on:** nothing (uses `sector_prefix` from Task 1 once merged; until then the local one).

Today `mast.rs` builds an agent with ureq's defaults, which follow redirects, and reads up to 1 GiB per file. `work` needs a fetcher that cannot be steered.

**Produces:**

```rust
pub struct Limits { pub max_file_bytes: u64, pub max_task_bytes: u64, pub max_mbps: Option<f64> }   // defaults 64 MiB, 1 GiB, 20.0
impl Default for Limits
pub struct Fetched { pub sector: u16, pub key: String, pub path: PathBuf, pub sha256: String, pub bytes: u64 }
pub struct StarFiles { pub found: Vec<Fetched>, pub missing: Vec<u16> }
pub fn light_curves(base: &Bucket, tic: u64, sectors: &[u16], dir: &Path, limits: &Limits) -> anyhow::Result<StarFiles>
pub struct Bucket { base: String }                   // private field
impl Bucket { pub fn public() -> Self }               // BUCKET
#[cfg(any(test, feature = "e2e"))] impl Bucket { pub fn local(base: &str) -> Self }   // only http://127.0.0.1:<port>/
```

Rules: one shared agent with `max_redirects(0)`, `https_only(true)` for `Bucket::public()`, connect timeout 15 s, global timeout 300 s per file. Listing URL is `base + "?list-type=2&prefix=" + query_escape(sector_prefix(tic, sector))`; listing body capped at 4 MiB; a truncated listing is an error (a single star-sector prefix never holds 1000 keys). Keys are filtered with `valid_light_curve_key`; several valid keys: the lexicographically first, as `find_light_curve` does today. The file name on disk is the part after the last `/` of a validated key, so it cannot escape `dir`. Download into `<name>.part` with the size cap enforced while reading, rate-limited to `max_mbps` by sleeping between 64 KiB chunks, then `fits::read_sector` must accept the bytes and its `tic`/`sector` must equal the requested ones, then rename. Sum of bytes over the task above `max_task_bytes` aborts.

- [ ] **Step 1:** Write `http_stub.rs`: a `std::net::TcpListener` on `127.0.0.1:0` serving a `HashMap<path_and_query, (status, headers, body)>` on a thread, recording the requests it saw. About 60 lines; no new dependency.
- [ ] **Step 2:** Tests in `fetch.rs` against the stub, with the pi Men fixture as the file:
  - `fetches_fixture_and_reports_digest`: listing with the real key; `found[0].sha256` equals `sha256_hex` of the fixture; file renamed, no `.part` left.
  - `missing_sector_is_reported`: empty listing for sector 2 gives `missing == [2]`.
  - `redirect_is_refused`: the file answers 302 to `http://127.0.0.1:<other>/x`; result is `Err`, and the stub on the other port saw no request.
  - `foreign_keys_are_ignored`: listing contains `../../etc/passwd`, a key for another TIC, and `-s_lc.fits` under another prefix; with no valid key the sector is `missing`, and the stub saw no GET other than the listing.
  - `oversized_file_is_aborted`: `max_file_bytes = 1000`; `Err`, no file and no `.part` left.
  - `file_for_other_star_is_refused`: serving the pi Men file under a key for TIC 1 gives `Err` naming both TICs.
  - `truncated_listing_is_error`.
  - `rate_limit_slows_download`: `max_mbps = 8.0` on the 2 MB fixture takes at least 1.5 s (`#[ignore]` if it proves flaky on CI; say so in the report).
  - `public_bucket_is_https_only`: `Bucket::public()`'s base starts with `https://stpubdata.s3.amazonaws.com/`.
- [ ] **Step 3:** Implement; make `mast.rs` use the same agent settings (no redirects) so `fetch` and `validate` keep working. `cargo test`, clippy clean. Commit `feat: bucket fetcher that only follows derived keys`.

**Pass:** the tests above; phase-1 commands `fetch` and `analyze --tic-dir` still work on the fixture.

### Task 3: Site — vendored protocol, schema, module skeleton

**Files:** `vendor/transit-protocol/**` (via `tools/sync-protocol.sh`), `Cargo.toml`, `migrations/0010_compute.sql`, `src/lib.rs`, `src/compute/{mod.rs,settings.rs,auth.rs,db.rs,work_db.rs,link.rs,work.rs,stats.rs,cleanup.rs}` (the last five as empty modules with a doc comment), `src/web/mod.rs`, `src/main.rs`, `tests/common/{mod.rs,compute.rs}`, `tests/vendor_protocol.rs`, `deploy/README.md`.

**Depends on:** 1.

**Produces:**

```rust
// src/compute/settings.rs
pub struct ComputeSettings {
    /// `NATURAE_COMPUTE_ACCOUNTS`: when set, only these accounts may link a computer (closed test).
    pub allowed: Option<Vec<Uuid>>,
    /// `NATURAE_COMPUTE_VERIFIERS`: accounts that may approve a verifier link (D8).
    pub verifiers: Vec<Uuid>,
    /// `NATURAE_COMPUTE_BLOCKED`: accounts whose devices get 403 `blocked`.
    pub blocked: Vec<Uuid>,
    /// `NATURAE_COMPUTE_CLEARED_ENGINES`: engine strings allowed in non-experimental campaigns.
    pub cleared_engines: Vec<String>,
}
impl ComputeSettings {
    /// `Ok(None)` unless `NATURAE_COMPUTE` is `on`; an error naming a malformed UUID or list.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, String>
}

// src/compute/mod.rs
pub struct ComputeContext { pub settings: ComputeSettings, pub accounts: Arc<AccountsContext>, pub limits: Limits }
impl ComputeContext { pub fn now(&self) -> OffsetDateTime; pub fn db(&self) -> &Db }
pub fn routes() -> Router<Arc<AppState>>          // merges link::routes(), work::routes(), stats::routes()

// src/compute/auth.rs
/// The compute context, extracted only when compute is on (else plain 404), the protocol header is
/// supported (else 426 upgrade_required with min and max), the caller's IP is within 300/min (else 429)
/// and the accounts database is migrated (else 503).
pub(crate) struct Compute(pub(crate) Arc<ComputeContext>);
impl FromRequestParts<Arc<AppState>> for Compute { type Rejection = Response; }
/// The same without the protocol header, for `GET /api/v1/compute/stats`, which browsers call.
pub(crate) struct ComputePublic(pub(crate) Arc<ComputeContext>);
impl FromRequestParts<Arc<AppState>> for ComputePublic { type Rejection = Response; }

/// The linked computer behind `Authorization: Bearer nct_…`.
#[derive(Debug, Clone)]
pub struct Device { pub id: Uuid, pub account: Uuid, pub scope: Scope, pub label: String }
impl FromRequestParts<Arc<AppState>> for Device { type Rejection = Response; }
```

Site changes in existing files:
- `src/lib.rs`: `pub mod compute;`.
- `src/web/mod.rs`: `AppState` gets `pub compute: Option<Arc<crate::compute::ComputeContext>>` (None in `starting` and `serving`), `with_compute`, and in `router` a merge `if state.compute.is_some() { routes.merge(crate::compute::routes()) }` next to the reviews merge.
- `src/main.rs`: read `ComputeSettings::from_lookup(|k| std::env::var(k).ok())` beside `ReviewsSettings` (panic with the message on error, as for reviews); when accounts are built and compute is on, build the context with its own `Limits::new()`, `state.with_compute(...)`, spawn `compute::cleanup::run_loop(ctx.clone())`; log `compute: on` / `compute: off` / `compute: off (needs accounts)`.
- `Cargo.toml`: `transit-protocol = { path = "vendor/transit-protocol" }`; `serde_json` gains feature `raw_value` through the vendored crate.
- `deploy/README.md`: the five variables and their formats.

`Device` extraction: `session::bearer(headers)`; missing or without `TOKEN_PREFIX` → 401 `invalid_token` without touching the database; else `db.device_by_token(&session::hash(token))`; none → 401; account in `blocked` → 403 `blocked`; `allowed` set and account not in it → 403 `not_in_test`; then `db.touch_device(id, now)` which writes only when `last_used_at < now - 1 minute`.

- [ ] **Step 1:** Run `tools/sync-protocol.sh` into the site worktree. `tests/vendor_protocol.rs::vendored_copy_matches_source_txt` recomputes the hash of `vendor/transit-protocol` and compares with `SOURCE.txt`, so a hand edit of the copy fails CI.
- [ ] **Step 2:** Write the migration above, verbatim. `tests/compute_account.rs::migration_applies_and_cascades` (sqlx test): insert an account, a device, a link, a campaign, a task, an assignment with a result and a candidate with `found_by`; delete the account with `Db::delete_account`; assert devices and links are gone, the assignment and candidate remain with `account_id`, `device_id`, `found_by` null, and the campaign's `created_by` is null.
- [ ] **Step 3:** `settings.rs` tests (unit, as in `reviews/settings.rs`): off without `NATURAE_COMPUTE`; on with empty lists; a malformed UUID in each list is an error naming the variable; `NATURAE_COMPUTE=yes` is an error (only `on` or unset).
- [ ] **Step 4:** `tests/common/compute.rs`: `ComputeApp::new(pool, settings)` builds what `AccountsApp::build` builds plus the compute context, with the same clock; helpers `account(&self, subject) -> Uuid` (through `Db::create_account`), `browser_for(&self, subject) -> Browser` (signed in through the real GitHub fake as `tests/accounts_app.rs::sign_in` does), `device(&self, account, scope) -> String` (inserts a device directly with `Db::insert_device`, returns the token), `call(&self, method, uri, bearer, body) -> Resp` adding the protocol header, `call_without_protocol(...)`.
- [ ] **Step 5:** `auth.rs` tests in `tests/compute_link.rs`: `compute_off_is_plain_404` (router without compute: `POST /api/v1/compute/tasks/claim` 404 empty body); `missing_protocol_header_is_426` and `protocol_2_is_426_with_range`; `no_bearer_is_invalid_token`; `bearer_without_prefix_does_not_query_db` (use a closed pool: still 401, not 503); `blocked_account_is_403`; `closed_test_other_account_is_403_not_in_test`. For these, mount a temporary `GET /api/v1/compute/me` that returns the device id (replaced in Task 6).
- [ ] **Step 6:** `cargo test`, clippy clean. Commit `feat(compute): schema, settings and the compute token extractor`.

**Pass:** the tests above; existing site tests unchanged and passing; with `NATURAE_COMPUTE` unset the router has no compute route.

### Task 4: Site — linking computers

**Files:** `src/compute/db.rs`, `src/compute/link.rs`, `templates/{link.html,link_confirm.html,link_done.html}`, `src/accounts/web.rs` (make `Accounts` and `unavailable` `pub(crate)`), `tests/compute_link.rs`.

**Depends on:** 3.

**Produces:**

```rust
// src/compute/db.rs (impl crate::accounts::Db)
pub struct NewLink<'a> { pub id: Uuid, pub device_code_hash: [u8; 32], pub user_code_hash: [u8; 32], pub label: &'a str,
                         pub platform: &'a str, pub client: &'a str, pub scope: Scope, pub now: OffsetDateTime, pub expires_at: OffsetDateTime }
pub struct LinkRow { pub id: Uuid, pub label: String, pub platform: String, pub client: String, pub scope: Scope,
                     pub created_at: OffsetDateTime, pub expires_at: OffsetDateTime, pub decided: bool }
pub enum PollOutcome { Pending, SlowDown, Denied, Expired, Granted { device: Uuid, scope: Scope } }
pub struct DeviceRow { pub id: Uuid, pub account: Uuid, pub label: String, pub scope: Scope, pub platform: String,
                       pub client: String, pub engine: String, pub created_at: OffsetDateTime, pub last_used_at: OffsetDateTime }

pub async fn start_link(&self, l: &NewLink<'_>) -> Result<()>
pub async fn link_for_code(&self, user_code_hash: &[u8; 32], now: OffsetDateTime) -> Result<Option<LinkRow>>   // undecided, unexpired
pub async fn approve_link(&self, id: Uuid, account: Uuid, now: OffsetDateTime) -> Result<bool>                 // false: decided or expired
pub async fn deny_link(&self, id: Uuid, account: Uuid, now: OffsetDateTime) -> Result<bool>
/// One transaction: lock the link; too soon after the last poll → SlowDown; denied → Denied (row deleted);
/// expired → Expired; approved → insert the device with `token_hash`, delete the link → Granted; else Pending.
pub async fn poll_link(&self, device_code_hash: &[u8; 32], token_hash: &[u8; 32], interval: Duration, now: OffsetDateTime) -> Result<PollOutcome>
pub async fn insert_device(&self, account: Uuid, token_hash: &[u8; 32], label: &str, scope: Scope, platform: &str, client: &str, engine: &str, now: OffsetDateTime) -> Result<Uuid>
pub async fn device_by_token(&self, token_hash: &[u8; 32]) -> Result<Option<DeviceRow>>
pub async fn touch_device(&self, id: Uuid, now: OffsetDateTime) -> Result<()>
pub async fn devices_of(&self, account: Uuid) -> Result<Vec<DeviceRow>>
pub async fn delete_device(&self, account: Uuid, id: Uuid) -> Result<bool>
pub async fn device_count(&self, account: Uuid) -> Result<i64>

// src/compute/link.rs
// ClientIp: the private extractor of src/auth/oauth.rs (`struct ClientIp(String)`), made pub(crate)
async fn link_start(Compute(ctx): Compute, ClientIp(ip): ClientIp, body: Result<Json<LinkRequest>, JsonRejection>) -> Response
async fn link_poll(Compute(ctx): Compute, body: Result<Json<PollRequest>, JsonRejection>) -> Response
async fn link_page(Accounts(ctx): Accounts, State(state): State<Arc<AppState>>, who: Result<SignedIn, SessionRejection>, query: Result<Query<CodeQuery>, QueryRejection>) -> Response
async fn link_submit(Accounts(ctx): Accounts, State(state): State<Arc<AppState>>, who: Result<SignedIn, SessionRejection>, headers: HeaderMap, form: Result<Form<CodeForm>, FormRejection>) -> Response
async fn link_confirm(Accounts(ctx): Accounts, State(state): State<Arc<AppState>>, who: Result<SignedIn, SessionRejection>, headers: HeaderMap, form: Result<Form<ConfirmForm>, FormRejection>) -> Response
async fn my_computers(Api(ctx): Api, who: SignedIn, State(state): State<Arc<AppState>>) -> Response          // GET /api/v1/me/computers
async fn delete_computer(Api(ctx): Api, who: SignedIn, State(state): State<Arc<AppState>>, headers: HeaderMap, Path(id): Path<Uuid>) -> Response
```

Flow details:
- **Codes.** `device_code` = `session::new_secret()` (32 random bytes, base64url). `user_code` = 8 characters from `BCDFGHJKLMNPQRSTVWXZ` drawn with `rand`, shown as `XXXX-XXXX`; stored as SHA-256 of the 8 characters without the dash. Input is normalised: uppercase, spaces and dashes removed; anything else than 8 characters of the alphabet is "not a code" without a database query. A collision on insert (unique violation) retries with a new code, at most 3 times.
- **Start.** `label = clean_label(device)`; scope `verifier` is accepted here and decided at approval. Expiry 10 minutes, `interval` 5 s. Per-IP 10 per hour.
- **Page.** `GET /link`: not signed in → 302 to `signin_url("/link?code=…")` (the query string is not written to the access log, which logs only the path); signed in → `link.html` with a code field (prefilled from `?code=`). `POST /link`: `same_site_post` else the refusal page; wrong or expired code counts against the account (10 per 10 minutes) and re-renders with "That code is not valid. Check it on your computer, or start again there."; found → `link_confirm.html` with the label, platform, client, scope, "asked N minutes ago", and a hidden `confirm` token `seal(token_key, "compute-link-confirm", &(link_id, account), now, Some(10 min))`.
- **Confirm page text** (brand rules, English, plain): heading "Connect this computer?"; the label in `<strong>`; for a verifier: "This computer will be a **verifier**: its results are trusted without a second copy."; then "Only continue if you started this on your own computer a moment ago. It will be able to take stars to search and send results as you. It cannot read or change your account." and "What you compute is published under CC BY 4.0. If you delete your account, your results stay, without your name." Buttons *Connect* and *Cancel*.
- **Confirm.** `POST /link/confirm` (`same_site_post`, `guarded`): open the sealed token, its account must equal the session's; `allowed` set and account not in it → page "The closed test is full" (`not_in_test`); scope verifier and account not in `verifiers` → page "Only verifiers can connect a verifier", link denied; `device_count >= 10` → page asking to remove a computer first; `approve_link` false → "This code has expired". Cancel → `deny_link`. Success → `link_done.html`: "This computer is connected. You can close this tab."
- **Poll.** RFC 8628: `authorization_pending`, `slow_down`, `access_denied`, `expired_token` as 400 with the `ErrorBody`; unknown device code → `expired_token`. On `Granted`, the token is `TOKEN_PREFIX + session::new_secret()`, generated before the transaction and stored as `session::hash(token)`; returned once.
- All three pages: `guarded(render(...))` and the response header `X-Robots-Tag: noindex` (the site has no per-page noindex today; `Page` has no such field).
- **Account API.** `GET /api/v1/me/computers` → `{"computers":[{"id","label","scope","platform","client","created_at","last_used_at"}]}` (RFC 3339 via `rfc3339`); `DELETE /api/v1/me/computers/{id}` → `cross_site` check, `delete_device(account, id)`, 204 or 404. Both on the `session::renewal` layer like `accounts::api::routes`.

- [ ] **Step 1:** Tests in `tests/compute_link.rs` (sqlx), all failing first:
  - `link_start_returns_codes_and_stores_hashes_only`: response shape and `expires_in == 600`, `interval == 5`; the `compute_links` row holds neither the device code nor the user code in any column (`select * … ::text` does not contain them).
  - `poll_before_approval_is_pending`; `poll_twice_within_interval_is_slow_down` (advance the clock 1 s between polls); `poll_after_interval_is_pending_again`.
  - `approve_then_poll_returns_token_once`: browser signs in, `GET /link?code=…`, `POST /link`, `POST /link/confirm` approve; poll returns a token starting `nct_`; a second poll is `expired_token`; `GET /api/v1/compute/me` with the token is 200.
  - `cancel_makes_poll_access_denied`.
  - `expired_code_is_refused_and_poll_expired` (advance 11 minutes).
  - `link_page_signed_out_redirects_to_signin_with_return`.
  - `link_post_cross_site_is_refused` and `confirm_cross_site_is_refused` (`sec-fetch-site: cross-site`): no device created.
  - `confirm_with_another_accounts_token_is_refused`: a sealed confirm made for account A posted by account B creates nothing.
  - `wrong_codes_are_limited_per_account`: 10 wrong codes, the 11th with the right code is refused with the limit message.
  - `malformed_code_does_not_query`: `POST /link` with `"<script>"` re-renders the form, no limit counted.
  - `confirm_page_escapes_label`: label `<img src=x onerror=alert(1)>` appears escaped (`&lt;img`) and no raw `<img` from it.
  - `label_bidi_and_control_removed`: label `"evil\u{202E}fdp.exe\u{0007}"` is stored without U+202E and U+0007.
  - `verifier_scope_needs_verifier_account`: non-verifier approving a verifier link sees the refusal, poll is `access_denied`; a verifier account gets a device with scope `verifier`.
  - `closed_test_refuses_other_accounts`.
  - `max_ten_devices`.
  - `compute_token_is_not_a_session`: `GET /api/v1/me` with the compute token → 401, and `GET /account` with it as bearer → redirect to sign-in.
  - `session_secret_is_not_a_compute_token`: the browser's session cookie value as bearer on `/api/v1/compute/tasks/claim` → 401 `invalid_token` (it lacks the prefix), and `nct_` + the session secret → 401 too.
  - `account_lists_and_revokes_computers`: list shows the device; `DELETE` same-site → 204; the token now gets 401; `DELETE` cross-site → 403 `cross_site`; another account's device id → 404.
  - `link_start_rate_limited_per_ip` (11th in an hour → 429 `rate_limited`).
- [ ] **Step 2:** Implement db functions, handlers and templates (extend `base.html`, layout like `consent.html`). Run the tests (pass), clippy clean.
- [ ] **Step 3:** Commit `feat(compute): link a computer with a code at /link`.

**Pass:** all the tests above; no existing test changes behaviour.

### Task 5: Site — campaigns, claim, result, quorum, verification

**Files:** `src/compute/work_db.rs`, `src/compute/work.rs`, `tests/compute_work.rs`.

**Depends on:** 3 (and the `DeviceRow` type of 4: if run in parallel, Task 3 defines `DeviceRow` in `db.rs` and Task 4 fills in the functions).

**Produces:**

```rust
// src/compute/work_db.rs (impl crate::accounts::Db)
pub enum CreateCampaign { Created { id: Uuid, tasks: u64 }, NameTaken }
pub async fn create_campaign(&self, c: &CampaignFile, by: Uuid, now: OffsetDateTime) -> Result<CreateCampaign>    // one transaction, tasks with unnest
pub async fn set_campaign_state(&self, name: &str, state: CampaignState) -> Result<bool>
pub struct Grant { pub task: Task, pub task_id: i64 }
pub enum ClaimOutcome { Granted(Grant), NoWork, EngineMismatch(Vec<String>), DeviceFull, AccountFull }
pub async fn claim(&self, device: &DeviceRow, engine: &str, now: OffsetDateTime) -> Result<ClaimOutcome>
pub enum SubmitOutcome { Accepted, Duplicate, Conflict, NotFound, Gone, Refused(Refusal) }
pub async fn submit(&self, device: &DeviceRow, assignment: Uuid, sub: &ResultSubmission, now: OffsetDateTime, sample: &mut dyn FnMut(u16) -> bool) -> Result<SubmitOutcome>
pub async fn release(&self, device: &DeviceRow, assignment: Uuid, reason: ReleaseReason, now: OffsetDateTime) -> Result<bool>
pub struct DisputedRow { pub task_id: i64, pub campaign: String, pub tic: i64, pub state: String, pub results: Vec<(Uuid, String, Option<String>)> }  // assignment, digest, outcome
pub async fn disputed(&self, limit: i64) -> Result<Vec<DisputedRow>>

// src/compute/work.rs
async fn claim(Compute(ctx): Compute, device: Device, body: Result<Json<ClaimRequest>, JsonRejection>) -> Response
async fn submit(Compute(ctx): Compute, device: Device, Path(id): Path<Uuid>, body: Result<Json<ResultSubmission>, JsonRejection>) -> Response
async fn release(Compute(ctx): Compute, device: Device, Path(id): Path<Uuid>, body: Result<Json<ReleaseRequest>, JsonRejection>) -> Response
async fn unlink_self(Compute(ctx): Compute, device: Device) -> Response                         // DELETE /api/v1/compute/device → 204
async fn create_campaign(Compute(ctx): Compute, device: Device, body: Result<Json<CampaignFile>, JsonRejection>) -> Response
async fn campaign_state(Compute(ctx): Compute, device: Device, Path(name): Path<String>, body: Result<Json<StateBody>, JsonRejection>) -> Response
async fn admin_disputed(Compute(ctx): Compute, device: Device) -> Response
```

**Claim**, in one transaction (`claim` in `work_db.rs`):

1. Count the device's and the account's live assignments; at the limit → `DeviceFull` / `AccountFull` (HTTP 200 with `task: null` and `retry_after: 600`, so a polite client just waits). Per-device hourly and per-account daily counters are checked in the handler with `Limits` before the transaction.
2. If the device's scope is `verifier`, first look for a verification job:

```sql
select t.id, t.tic, t.sectors, c.name, c.engine, c.params, c.deadline_hours, c.experimental
from compute_tasks t join compute_campaigns c on c.id = t.campaign_id
where c.state = 'active' and c.engine = $1 and t.state = 'verifying'
  and not exists (select 1 from compute_assignments a where a.task_id = t.id and a.role = 'verify'
                  and a.submitted_at is null and a.released_at is null and a.device_id is not null and a.deadline > $2)
  and not exists (select 1 from compute_assignments a where a.task_id = t.id and a.account_id = $3 and a.role = 'copy')
order by c.priority, t.priority, t.id
limit 1
for update of t skip locked
```

3. Else (or for volunteers) a copy:

```sql
select t.id, t.tic, t.sectors, c.name, c.engine, c.params, c.deadline_hours, c.experimental
from compute_tasks t join compute_campaigns c on c.id = t.campaign_id
where c.state = 'active' and c.engine = $1 and t.state = 'open'
  and (select count(*) from compute_assignments a
       where a.task_id = t.id and a.role = 'copy'
         and (a.submitted_at is not null
              or (a.released_at is null and a.device_id is not null and a.deadline > $2))) < t.needed
  and not exists (select 1 from compute_assignments a
                  where a.task_id = t.id and a.account_id = $3
                    and (a.submitted_at is not null
                         or (a.released_at is null and a.device_id is not null and a.deadline > $2)))
order by c.priority, t.priority, t.id
limit 1
for update of t skip locked
```

4. Found → insert the assignment (`id = Uuid::new_v4()`, `deadline = now + deadline_hours`), return `Granted`. Not found → if `select distinct engine from compute_campaigns where state = 'active'` is non-empty and does not contain `$1` → `EngineMismatch(engines)` (409), else `NoWork` (200, `task: null`, `retry_after` 600–1200). Note the `for update … skip locked` only locks the task row; the count subquery then sees committed rows, so two transactions cannot both pass the count for the same task.

**Submit**, in one transaction:

1. `select … from compute_assignments where id = $1 and device_id = $2 for update`. None → `NotFound` (404; also for another device's assignment, so ids cannot be probed).
2. Already submitted: same `report_sha256` → `Duplicate` (200 `{"status":"duplicate"}`); different → `Conflict` (409 `already_submitted`).
3. Lock the task and its campaign (`for update`). Task `done` or `disputed`, or role `verify` and task not `verifying` → `Gone` (410), nothing stored.
4. `check_submission(&TaskSpec { tic, sectors, engine, params }, sub)`; refusal → `Refused` (422 `invalid_result` with `reason = refusal.code()`), nothing stored, `tracing::warn!` with the assignment id and the code.
5. Store the result columns and `outcome = 'pending'` (`files` as JSON of the `FileDigest` list; `report` and `report_sha256` exactly as received).
6. Evaluate (pure function `evaluate(task, results, trusted_scope) -> Transition`, unit-tested on its own):
   - role `copy` from a verifier-scope device → task `done`, `verified = true`, `agreed_sha256` = this digest, `signals` from the envelope; this result `trusted`; other submitted copies `agreed` if equal, `outvoted` if not.
   - role `copy` otherwise: group the task's submitted copies by digest, counting distinct accounts (null = distinct). A group of size ≥ `needed` → agreed: set `agreed_sha256`, `signals`; outcomes `agreed` / `outvoted`; state `verifying` if `signals > 0` or `sample(verify_permille)`, else `done`. No such group and submitted copies ≥ `needed`: `needed < 3` → `needed + 1`, stay `open`; else `disputed`.
   - role `verify`: equal to `agreed_sha256` → `done`, `verified = true`, agreed copies → `verified`; different → `disputed`, agreed copies → `refuted`. The verifier's result → `trusted`.
7. On `done` with `verified` and `signals > 0`: insert one candidate per entry of the agreed report's `periodic` (kind `periodic`) and `dips` (kind `dip`), with the entry's `sector` and index, `found_by` / `found_assignment` = the earliest-submitted copy with the agreed digest, `status` = `experimental` if the campaign is.
8. Commit, then `tracing::info!(target: "compute", assignment = %id, task = task_id, state = %new_state, "result")`; `warn` on `disputed`.

**Campaigns.** Verifier scope only (403 `forbidden` otherwise). `CampaignFile::validate`; `experimental == false` and `engine` not in `cleared_engines` → 422 `invalid_result` with reason `engine_not_cleared`. `NameTaken` → 409 `already_submitted`. The route gets `DefaultBodyLimit::max(32 << 20)`. `POST /campaigns/{name}/state` with `{"state":"paused"}`.

- [ ] **Step 1:** Unit tests of `evaluate` in `work_db.rs` (no database): `single_copy_agrees`, `two_equal_copies_agree`, `two_different_copies_raise_needed`, `three_copies_two_equal_agree_third_outvoted`, `three_all_different_disputed`, `same_account_twice_does_not_agree` (two equal results with the same account id do not make a group of 2), `null_accounts_count_as_distinct`, `trusted_copy_finishes_and_verifies`, `signals_go_to_verifying`, `sampled_zero_signal_goes_to_verifying`, `verifier_equal_verifies`, `verifier_different_disputes`.
- [ ] **Step 2:** Integration tests in `tests/compute_work.rs` (sqlx, `ComputeApp`; reports built by a helper `report(tic, sectors, periodic_sectors, dip_sectors, salt) -> String` that writes compact JSON with `algorithm`, `params` = the campaign's `PARAMS` constant verbatim, `tic`, `sectors` with fake digests, `periodic`, `dips`, `variables: []` and a `salt` field so two "different" reports differ):
  - `claim_returns_task_with_params_and_deadline`; `claim_without_campaign_is_null_with_retry_after`; `claim_with_other_engine_is_engine_mismatch` (409, `engines` lists the active one); `paused_campaign_gives_no_work`.
  - `claim_order_is_campaign_priority_then_task_priority_then_id`.
  - `device_live_limit` (5th claim on one device: `task: null`); `account_live_limit` across 5 devices.
  - `same_account_never_gets_two_copies` (copies 2, two devices of one account: second gets no work).
  - `concurrent_claims_never_overissue`: 10 tasks with copies 1, 40 claims from 10 accounts run with `futures::join_all` over 4 pool connections; afterwards no task has more than one live copy, and exactly 10 assignments exist.
  - `expired_assignment_is_reissued` (advance past the deadline); `revoked_device_frees_its_tasks` (delete device, task claimable at once); `release_frees_at_once`.
  - `submit_valid_single_copy_finishes_task`; `submit_same_twice_is_duplicate` (one row, two 200s); `submit_different_after_submit_is_conflict`.
  - One test per refusal reaching the server: `submit_bad_digest_422`, `submit_wrong_engine_422`, `submit_wrong_params_422`, `submit_wrong_tic_422`, `submit_extra_sector_422`, `submit_bad_file_key_422`; each leaves the assignment unsubmitted.
  - `submit_too_large_is_413` (report of `MAX_REPORT_BYTES + 1` inside a 2 MiB body) and `body_over_2mib_is_413`.
  - `submit_other_devices_assignment_is_404`.
  - `two_copies_agree_done`; `two_copies_disagree_third_issued_then_majority`; `three_different_disputed_no_candidates`.
  - `signals_need_verifier_then_candidates`: copies 1, a report with one periodic signal in sector 1 and two dips; task `verifying`; a verifier device claims it (role `verify`), submits the same digest; task `done`, `verified`, three candidates with kinds and ordinals, `found_by` the volunteer, `status = 'experimental'`.
  - `verifier_disagrees_disputed_no_candidates`.
  - `verifier_copy_is_trusted` (a verifier device's ordinary copy with signals finishes the task verified with candidates).
  - `sampled_task_goes_to_verifier` (`verify_permille = 1000`, no signals) and `unsampled_task_done` (`0`).
  - `late_result_accepted_while_open` (deadline passed, task still needs it: accepted); `result_for_done_task_is_gone` (410, not stored).
  - `campaign_upload_requires_verifier` (volunteer → 403); `campaign_upload_validates` (duplicate TIC → 422); `campaign_name_taken_409`; `non_experimental_needs_cleared_engine`.
  - `unlink_self_deletes_device_and_frees_tasks`.
  - `admin_disputed_lists_disputed_tasks_for_verifier_only`.
- [ ] **Step 3:** Implement; tests pass; clippy clean. Measure `claim` on a campaign of 100 000 tasks with 50 000 done (seed with `generate_series`) in an `#[ignore]` test `claim_is_fast_on_large_campaign`; it must take under 50 ms on this machine; say the number in the task report.
- [ ] **Step 4:** Commit `feat(compute): campaigns, claims, results and verification`.

**Pass:** all tests above, including the concurrency test run 20 times in a row (`for i in $(seq 20); do cargo test --test compute_work concurrent_claims_never_overissue || break; done`).

### Task 6: Site — me, stats, cleanup, account page, export, privacy

**Files:** `src/compute/work.rs` (me), `src/compute/stats.rs`, `src/compute/cleanup.rs`, `src/compute/work_db.rs` (queries), `src/accounts/api.rs` (`export`), `src/accounts/web.rs` (`AccountTemplate`, `account_page`), `templates/account.html`, `assets/js/account-page.js`, `templates/privacy.html`, `tests/compute_account.rs`.

**Depends on:** 4, 5.

**Produces:**

```rust
pub async fn compute_me(&self, account: Uuid) -> Result<MeStats>            // counts for MeResponse
pub async fn compute_stats(&self, now: OffsetDateTime) -> Result<PublicStats>
pub struct CleanupCounts { pub links: u64, pub devices: u64, pub assignments: u64 }
pub async fn compute_cleanup(&self, now: OffsetDateTime) -> Result<CleanupCounts>
pub async fn compute_export(&self, account: Uuid) -> Result<serde_json::Value>
pub async fn run_loop(ctx: Arc<ComputeContext>)                                // cleanup every hour, as accounts::revoke::run_loop
```

- `GET /api/v1/compute/me` replaces Task 3's stub and returns `MeResponse`: `stars_analysed` = distinct tasks with a submitted result of this account; `results_pending` = submitted with outcome `pending`; `results_agreed` = outcomes `agreed`, `verified`, `trusted`; `results_outvoted` = `outvoted`, `refuted`; `signals` = candidates with `found_by` = account; `experimental` true if any active campaign is; `campaigns` = active campaigns with task and done counts. Name: `AccountView::shown_name()` via `db.account`.
- `GET /api/v1/compute/stats` (public, through `ComputePublic`, so no protocol header is needed; `Cache-Control: public, max-age=60`, computed at most once a minute and kept in memory): per active or closed campaign `name, title, experimental, tasks, open, verifying, done, disputed`; `results_24h`; `computers_24h` (distinct devices with a result in 24 h); `stars_analysed` (tasks done). No account, device or label.
- Cleanup (idempotent deletes, so no advisory lock is needed across blue/green slots): links with `expires_at < now - 1 hour`; devices with `last_used_at < now - 90 days`; assignments with `submitted_at is null` and `coalesce(released_at, deadline) < now - 30 days`. Logs the three counts at `info`.
- Account page: when `state.compute` is on, a **Computers** card after *Devices*, rows like the devices rows (`data-computer="{{ id }}"`, label, "verifier" badge, platform, "Last used …"), a *Remove* button handled in `account-page.js` by `call('DELETE', '/api/v1/me/computers/' + id)` like the sessions handler; empty state "No computers connected. Run `naturae-transits link` on a computer to connect it." Bump the `?v=` of `account-page.js` in `account.html`.
- Export: `"compute": {"computers": [...], "results": [{"assignment","campaign","tic","submitted_at","report_sha256","outcome"}]}`; `null` when compute is off.
- Privacy page: a section `<h2 id="compute">Volunteer computing</h2>` saying, in the page's style: what a linked computer sends (results, program and engine version, platform, the name you gave the computer); what is kept and for how long (the table above, in prose); that the program downloads star data only from the public TESS archive and never sends files from your computer; that results are published under CC BY 4.0 and stay, without your name, if you delete your account; that a computer can be removed on the account page and is removed after 90 days unused; that request counters are kept in memory only. The deletion paragraph (`#delete` area, "Deleting removes it …") gains "your connected computers" and the exception for results.

- [ ] **Step 1:** Tests in `tests/compute_account.rs`: `me_counts_after_agreement` (numbers after one agreed and one outvoted result); `me_signals_counts_candidates_found`; `stats_has_no_personal_data` (the JSON contains no account id, device id or label of the test data); `stats_cached_for_a_minute` (a new result within 60 s does not change the response, after 61 s it does); `cleanup_removes_old_links_devices_and_assignments_only` (submitted assignments and recent rows stay); `export_includes_computers_and_results`; `export_compute_null_when_off`; `account_page_lists_computers` (HTML contains the label escaped and the remove button); `account_page_without_compute_has_no_card`; `delete_account_keeps_results_unlinked_and_removes_computers` (through `DELETE /api/v1/me`); `privacy_mentions_compute` (`GET /privacy` contains `id="compute"` and "CC BY 4.0").
- [ ] **Step 2:** Implement; tests pass; clippy clean; open `/account` and `/privacy` in a local server (`NATURAE_DATABASE_URL` on a local Postgres) and check the layout at narrow and wide widths in both themes.
- [ ] **Step 3:** Commit `feat(compute): counts, cleanup, account card, export and privacy`.

**Pass:** the tests above; the whole site test suite passes.

### Task 7: Client — API, token storage, `link` / `unlink` / `status`

**Files:** `crates/naturae-transits/src/{api.rs,token.rs,link.rs,main.rs}`, `crates/naturae-transits/Cargo.toml`.

**Depends on:** 1.

**Produces:**

```rust
// api.rs
pub enum ApiError { Http { status: u16, body: ErrorBody }, Network(String), Protocol(String) }
pub trait Coordinator {
    fn link_start(&self, req: &LinkRequest) -> Result<LinkStart, ApiError>;
    fn link_poll(&self, device_code: &str) -> Result<LinkGranted, ApiError>;
    fn claim(&self, req: &ClaimRequest) -> Result<ClaimResponse, ApiError>;
    fn submit(&self, id: Uuid, sub: &ResultSubmission) -> Result<ResultReceipt, ApiError>;
    fn release(&self, id: Uuid, reason: ReleaseReason) -> Result<(), ApiError>;
    fn me(&self) -> Result<MeResponse, ApiError>;
    fn unlink(&self) -> Result<(), ApiError>;
    fn upload_campaign(&self, c: &CampaignFile) -> Result<(), ApiError>;
}
pub struct HttpCoordinator { /* base url, token (redacted Debug), agent */ }
impl HttpCoordinator { pub fn new(server: &str, token: Option<String>) -> anyhow::Result<Self> }
pub fn client_info() -> ClientInfo   // "naturae-transits <CARGO_PKG_VERSION>", transit_core::ALGORITHM, "<os>-<arch>"

// token.rs
pub enum Slot { Volunteer, Verifier }
pub trait TokenStore { fn load(&self, slot: Slot) -> anyhow::Result<Option<String>>; fn save(&self, slot: Slot, token: &str) -> anyhow::Result<()>; fn delete(&self, slot: Slot) -> anyhow::Result<()>; }
pub struct Keychain;                   // keyring: service "wiki.naturae.compute", user "volunteer" / "verifier"
pub struct TokenFile(PathBuf);         // --token-file; 0600; refuses wider permissions on Unix
```

Rules: `server` defaults to `https://naturae.wiki`, overridable with `--server` or `NATURAE_SERVER`; a non-`https` URL is refused unless its host is `127.0.0.1`, `::1` or `localhost`. The agent: `max_redirects(0)`, connect 15 s, global 60 s, response body cap 1 MiB, rustls with webpki roots (ureq's default). Every request sends the protocol header and the User-Agent. `ApiError::Http` parses `ErrorBody`, else wraps the status with an empty body. The token never appears in `Debug`, `Display`, errors or logs.

Commands:
- `naturae-transits link [--verifier] [--name <label>] [--no-browser] [--token-file <path>]`: label defaults to the host name (`hostname` from the OS via `std::env::var("HOSTNAME")`/`COMPUTERNAME` or the `hostname` command output, then `clean_label`). Prints "Open https://naturae.wiki/link and enter WDJB-MJHT" and opens `verification_uri_complete` with `open` (macOS), `xdg-open` (Linux) or `cmd /c start` (Windows) unless `--no-browser`; the URL opened is built locally from the server base, not taken from the response, and the response's `verification_uri` must start with the server base or the command stops. Polls every `interval`, adds 5 s on `slow_down`, stops at `expires_in`. Saves the token, prints "Connected as <device label>. Run `naturae-transits work` to start."
- `naturae-transits unlink [--verifier]`: `DELETE /api/v1/compute/device`, then deletes the stored token (even when the server says 401).
- `naturae-transits status [--verifier]`: `GET /me`, printed in plain lines; while `experimental`: "Signals found: 2 (experimental engine: these are not candidates)".

- [ ] **Step 1:** Tests with `tests/support/http_stub.rs` (in-crate tests reach it through `#[path]`): `link_flow_pending_then_token` (stub answers pending twice then a token; the `TokenStore` fake receives it); `link_slow_down_widens_interval` (with an injected sleeper that records durations); `link_refuses_foreign_verification_uri` (`verification_uri` = `https://evil.example/link` → error, nothing opened); `http_server_refused_unless_loopback`; `redirect_from_server_is_error` (302 on claim); `oversized_response_is_error` (2 MiB body); `error_body_parsed` (426 with `min_protocol`); `unknown_error_code_is_unknown`; `token_not_in_debug_output` (`format!("{:?}", coordinator)` lacks the token); `requests_carry_protocol_header_and_user_agent` (stub records headers); `token_file_refuses_world_readable` (Unix only, `#[cfg(unix)]`); `unlink_deletes_token_even_on_401`.
- [ ] **Step 2:** Implement; `cargo test`; clippy clean. Run `link` once by hand against a local site from Task 4 if available, else leave it to Task 10.
- [ ] **Step 3:** Commit `feat: link the command line to a naturae.wiki account`.

**Pass:** the tests above; the keychain itself is exercised only in Task 10 (it needs a desktop session).

### Task 8: Client — the `work` loop

**Files:** `crates/naturae-transits/src/{work.rs,main.rs}`, `crates/naturae-transits/Cargo.toml` (directories, fs4).

**Depends on:** 2, 7.

CLI: `naturae-transits work [--verifier] [--jobs N] [--max-mbps X] [--once] [--max-tasks N] [--state-dir <dir>] [--server <url>] [--token-file <path>]`. `--jobs` default 1, at most half the cores (refused above, with the reason). `--once`: stop after the first submitted result. `--max-tasks`: stop after N.

**Produces:**

```rust
pub struct Settings { pub jobs: usize, pub limits: fetch::Limits, pub once: bool, pub max_tasks: Option<u64>, pub state_dir: PathBuf }
pub enum Stage { Claimed, Downloaded, Analysed }
pub struct Entry { pub task: Task, pub stage: Stage, pub files: Vec<FileDigest>, pub missing: Vec<u16> }
pub struct State { pub version: u32, pub entries: Vec<Entry> }    // work/state.json
pub fn run(api: &dyn Coordinator, bucket: &Bucket, s: &Settings, stop: &AtomicBool, sleeper: &dyn Fn(Duration)) -> anyhow::Result<Summary>
pub fn accept_task(task: &Task) -> Result<(), String>      // Task::validate, engine == ALGORITHM, params == serde_json::to_string(&Params::default())
```

State directory: `directories::ProjectDirs::from("wiki", "Naturae", "naturae-transits").data_dir()/work` (or `--state-dir`): `state.json` (written to `state.json.tmp` then renamed), `cache/<tic>/` (downloads), `results/<assignment>.json` (a complete `ResultSubmission`, written atomically), `lock` (`fs4` exclusive lock; a second `work` exits with "another `work` is running"). Separate state directories for volunteer and verifier (`work/` and `verify/`).

The loop, each turn:
1. **Send what is ready.** For each file in `results/`, oldest first: `Accepted`/`Duplicate` → delete the file and the entry, count it; `404 not_found` or `410 gone` → delete, log one line; `409 already_submitted` → rename to `.conflict`, log; `422 invalid_result` → rename to `.refused`, log the reason (a client bug); `401` → stop with "This computer is no longer connected: run `naturae-transits link`"; network error, 429 or 503 → back off and go to step 3 without claiming.
2. **Claim** while live entries < `jobs` and `max_tasks` not reached: `task: null` → remember `retry_after` (clamped to 30 s – 6 h); `409 engine_mismatch` or `426` → exit with code 3 and the message of D16; a task failing `accept_task` → `release(RefusedTask)`, log, and no more claims this turn.
3. **Work** each entry: `Claimed` → `fetch::light_curves` into `cache/<tic>/` → `Downloaded` (entry records files and missing sectors). An invalid file → retry once from scratch, then `release(BadFile)` and drop. All sectors missing → submit nothing: `release(BadFile)` with a log line naming the TIC. `Downloaded` → read the files, `analyze(&slices, &params)` on a rayon pool of `jobs` threads → build `ResultSubmission` with `report = report.canonical_json()`, `report_sha256 = sha256_hex(...)`, `files`, `missing_sectors`, `wall_seconds`; self-check with `check_submission` (a failure is a bug: write `.refused`, log) → write `results/<id>.json` → `Analysed` → delete `cache/<tic>/`.
4. **Wait**: nothing to do → sleep `retry_after` or the back-off; Ctrl-C sets `stop`, the current step finishes, state is saved, exit 0.

Back-off: start 30 s, double on each consecutive failure, cap 1 h, full jitter (`rand` in `[0, d]`), `Retry-After` honoured (clamped to 6 h), reset on any success. Offline: steps 3 continue for cached work; results accumulate in `results/` and go out when the network returns. A deadline that passed is not a reason to drop work (D10); the server's 410 is.

Printed lines (stderr, one per event, no progress bars in phase 2): `claimed TIC 261136679 (sectors 1) for known-planets-test-1`, `downloaded 1 file, 2.0 MB`, `analysed TIC 261136679 in 3.1 s: 1 signal (experimental engine, not a candidate)`, `sent result for TIC 261136679`.

- [ ] **Step 1:** Tests with a `FakeCoordinator` (in-memory, scripted answers, records calls) and the stub bucket serving the pi Men fixture:
  - `once_claims_downloads_analyses_submits`: one claim, one submission whose `report_sha256` equals `Report::digest()` of a direct `analyze` on the fixture; cache emptied; `state.json` has no entries.
  - `resume_after_crash_at_each_stage`: for each of `Claimed`, `Downloaded`, `Analysed`, write a state at that stage (and the matching cache or result file), run `--once`, assert exactly one submission and the same digest.
  - `pending_results_sent_before_new_claims`.
  - `offline_keeps_results_and_backs_off`: coordinator fails with `Network` three times; the sleeper sees 3 increasing waits ≤ 1 h; the result file is still there; then success deletes it.
  - `retry_after_is_clamped` (server says 10 s → 30 s; 1 day → 6 h).
  - `refuses_task_with_custom_params` (release with `RefusedTask`, nothing downloaded).
  - `refuses_task_for_other_engine`.
  - `refuses_invalid_task` (sector 1000 → release, nothing downloaded, the stub saw no request).
  - `gone_drops_result`; `conflict_keeps_conflict_file`; `unauthorized_stops_with_message`.
  - `engine_mismatch_exits_with_code_3`.
  - `second_work_process_is_refused` (lock held).
  - `jobs_above_half_cores_refused`.
  - `missing_sector_is_reported_in_submission` (task sectors `[1, 2]`, only 1 in the bucket → `missing_sectors == [2]`).
- [ ] **Step 2:** Implement; tests pass; clippy clean. Commit `feat: work loop that takes stars from naturae.wiki`.

**Pass:** the tests above; `cargo test` offline.

### Task 9: Client — `campaign build` and `campaign upload`

**Files:** `crates/naturae-transits/src/{campaign.rs,main.rs}`.

**Depends on:** 1, 2 (and 7 for upload).

CLI:
- `naturae-transits campaign build --name <name> --title <text> --targets <csv> [--all-sectors --max-sector N] [--copies 1|2|3] [--verify-permille N] [--deadline-hours N] [--priority N] --out <file>`: reads `tic,sector,...` CSV (the validation format, `#` comment lines skipped); without `--all-sectors` each line's sector is the task's single sector (D4), several lines for the same TIC are merged into one task with sorted sectors; with `--all-sectors`, every sector `1..=N` is probed with one bucket listing per star-sector and only sectors with a valid key are kept (stars with none are left out and counted). `engine = ALGORITHM`, `params = serde_json::to_string(&Params::default())`, `experimental = true` always (there is no flag to turn it off in phase 2). The file is validated with `CampaignFile::validate` before writing. Prints the task count and the first three tasks.
- `naturae-transits campaign upload <file>` (verifier token): validates, uploads, prints the server's answer.
- `naturae-transits campaign pause|resume|close <name>` (verifier token).

- [ ] **Step 1:** Tests: `build_from_csv_one_sector_each` (on a 3-line CSV written in the test: three tasks, sectors as given, `experimental == true`, params equal the default's canonical JSON); `build_merges_lines_of_one_star`; `build_rejects_bad_tic` (TIC 0 in the CSV: error naming the line); `build_all_sectors_probes_bucket` (stub bucket with sector 1 and 13 for one TIC: task sectors `[1, 13]`); `upload_sends_campaign` (FakeCoordinator records it).
- [ ] **Step 2:** Implement; tests pass; clippy clean. Build the test campaign file `validation/campaigns/known-planets-test-1.json` from `validation/targets/planets-c.csv` with `--copies 2 --verify-permille 100 --deadline-hours 48` and commit it.
- [ ] **Step 3:** Commit `feat: build and upload campaigns`.

**Pass:** the tests above; the committed campaign has 100 tasks.

### Task 10: End-to-end with a local Postgres and a fake bucket

**Files:** `crates/naturae-transits/Cargo.toml` (feature `e2e`, off by default), `crates/naturae-transits/tests/e2e.rs`, `tools/e2e/run.sh`.

**Depends on:** 6, 8, 9.

`tools/e2e/run.sh <site-worktree>`: starts `postgres:17` with Docker on a random port (or uses `DATABASE_URL` if set), builds the site (`cargo build --release` in the worktree), starts `naturae serve` with `PORT=<free>` (the site reads `PORT`, `src/config.rs`), `NATURAE_PUBLIC_URL=http://127.0.0.1:<port>`, `NATURAE_DATABASE_URL`, `NATURAE_TOKEN_KEY=<64 hex>`, `NATURAE_COMPUTE=on`, `NATURAE_COMPUTE_VERIFIERS=<uuid of the verifier account it inserts>`, `NATURAE_CONTENT_REPO=` (empty: no clone) and `NATURAE_CONTENT_DIR=<site>/tests/fixtures/good` as `tests/common/accounts.rs::config` does, waits for `/healthz` and for the accounts migration, then runs `cargo test --release -p naturae-transits --features e2e --test e2e -- --ignored --test-threads 1` with `E2E_SERVER`, `E2E_DATABASE_URL`, and tears everything down. Accounts are inserted with SQL (`insert into accounts …`), because the real sign-in needs a provider; links are approved by updating `compute_links` the way `approve_link` does (`account_id`, `approved_at`). This shortcut is the only one: every other step goes through HTTP.

The fake bucket is the `http_stub` serving the pi Men fixture under its real key, plus a second star made by rewriting the fixture's `TICID` card and `OBJECT` card (same length) to TIC 1000001 under that TIC's key; the client reaches it through `Bucket::local`, which exists only with feature `e2e`.

Tests (`#[ignore]`, each on a fresh campaign name):
- `e2e_single_copy_done`: link (approved by SQL), upload a campaign with copies 1 and the two stars (verifier token), `work --once` twice → both tasks `done` in the database, `agreed_sha256` equal to the digest the client computed.
- `e2e_two_accounts_agree`: copies 2, two volunteer accounts → `agreed` for both.
- `e2e_tampered_report_outvoted`: copies 2; the second client submits a report changed by one byte inside `dips` and with its correct SHA-256 (a test-only `Coordinator` wrapper) → task `needed = 3`; a third account's copy agrees with the first; the tampered result is `outvoted`.
- `e2e_signal_goes_to_verifier`: campaign with `verify_permille = 1000`; volunteer result → `verifying`; `work --verifier --once` → `done`, `verified`.
- `e2e_resume_after_kill`: run `work` as a child process, kill it after the `analysed` line, run `--once` again → one result stored.
- `e2e_bucket_redirect_refused`: the stub answers 302 for the FITS → the task is released with `bad_file` after the retry, nothing stored.
- `e2e_engine_mismatch`: a campaign with engine `transit-core 9.9.9` only → `work` exits with code 3.
- `e2e_revoked_token`: delete the device through `DELETE /api/v1/me/computers/{id}` with a session made by SQL → next `work` stops with the "no longer connected" message.
- `e2e_keychain_round_trip` (`#[cfg(target_os = "macos")]`, needs a desktop session): `link` stores in the Keychain, `status` reads it, `unlink` removes it.

- [ ] **Step 1:** Write the script and tests; run `tools/e2e/run.sh` on this Mac. Every test passes, or the task report lists each failure with which side caused it.
- [ ] **Step 2:** Commit `test: end-to-end run of the command line against a local site`.

**Pass:** all e2e tests pass on macOS; the script runs on Linux too (run it in a Docker `rust:1.99` container or say it was not run).

### Task 11: Security review

**Depends on:** 10. **Output:** findings fixed in the task that owns the code, plus a short `docs/compute-security-review.md` in the transits repository listing each point below, the test that covers it, and anything left open.

Review, with the code and tests in hand (not this plan's claims):

1. **Token leakage.** Tokens only in the `Authorization` header; never in a path or query (access log logs paths); `Debug` redacted on `HttpCoordinator`, `LinkGranted` holders, `DeviceRow` (no token in it at all); no `tracing` field holds a token, device code or user code (`rg -n "token|device_code|user_code" src/compute` and read every log line); stored only as SHA-256; keychain by default, file only `0600` on request; prefix `nct_` so leaks are greppable; revocation deletes the row and the next request is 401.
2. **Phishing the link.** The confirm page names the device and warns; codes expire in 10 minutes; a code links the *confirming* account, so a stolen code gives the thief nothing; the attack is a victim confirming an attacker's code: impact limited to compute scope (no account read or write: check every `SignedIn` route rejects compute tokens).
3. **CSRF and clickjacking.** `POST /link`, `/link/confirm` and `DELETE /api/v1/me/computers/{id}` check `same_site_post` / `cross_site`; the pages are `guarded` (`frame-ancestors 'none'`, `X-Frame-Options: DENY`).
4. **Code guessing.** 20^8 user codes, per-account and per-IP limits; device codes are 256-bit.
5. **Scope escalation.** Verifier scope only through an account in `NATURAE_COMPUTE_VERIFIERS` at approval time; the scope is copied from the link row, never from a later request; verifier-only routes check `device.scope`.
6. **Replay and idempotency.** A result is bound to an assignment and its device; the same body twice is a duplicate; a different body is a conflict; a report from another star or campaign fails `check_submission`.
7. **Fabricated results.** A volunteer can invent a report with a correct digest. Defences and their limits, written down: second copy from another account (campaign `copies`), trusted recomputation of every signal and of `verify_permille` of the rest, outvoted/refuted counts per account (query in the runbook) and `NATURAE_COMPUTE_BLOCKED`. Not defended: two accounts of one person agreeing on a fabricated *negative* (a missed planet), caught only by sampling; say the sampling rate this needs.
8. **Malicious server.** The client builds every download URL from `BUCKET`, `sector_prefix` and a key passing `valid_light_curve_key`; no redirects on either agent; caps on every response size; params must equal defaults; nothing from the server reaches a shell, a path outside the state directory, or the file system beyond `cache/<tic>/<validated name>`; `retry_after` clamped; the `verification_uri` checked against the configured server.
9. **Denial of service on claim.** Per-IP limit before the token lookup; token lookup by unique index; the claim query uses `compute_tasks_work_idx` (check `explain analyze` on the large campaign of Task 5); per-device and per-account limits; body limits.
10. **SQL and template injection.** Every query uses `.bind`; no `format!` with input in SQL (`rg -n 'format!\(' src/compute` and read each); labels and titles rendered by askama with escaping on; campaign name constrained by a `check`; the `report` is never rendered.
11. **Account deletion.** Devices and links gone; results unlinked; nothing else of the account left in compute tables (`select` by the old account id across all six tables returns nothing).

- [ ] **Step 1:** Do the review; fix or file each finding; commit fixes in the owning repository with `fix(compute): …` / `fix: …`; commit the review note `docs: security review of the coordinator`.

### Task 12: Rollout and closed test

**Depends on:** 11 and Giuseppe. **Files:** `docs/compute-runbook.md` (transits repository), `deploy/README.md` (site, if not complete).

Stages, each with the condition to move on:

1. **Merge dark.** The site branch is merged with `NATURAE_COMPUTE` unset: every compute path is a plain 404, the migration runs. *Condition:* site CI green, Giuseppe's review.
2. **Verifier only.** Set `NATURAE_COMPUTE=on`, `NATURAE_COMPUTE_ACCOUNTS=<Giuseppe's account id>`, `NATURAE_COMPUTE_VERIFIERS=<the same>`. Giuseppe runs `link --verifier` and `link` on his Mac, uploads `validation/campaigns/known-planets-test-1.json` (experimental), runs `work` for a day. *Condition:* 100 tasks processed with no `disputed`, no error in the logs, `/account` lists the two computers, export contains them.
3. **Closed test.** Add up to five friends' account ids to `NATURAE_COMPUTE_ACCOUNTS`. They get a build from Giuseppe (no installer: on macOS the quarantine attribute must be removed by hand, which the runbook explains; Windows SmartScreen likewise), run `link` and `work`. Copies 2 so every task is computed twice on different machines. *Condition:* at least 500 results from at least three platforms among macOS arm64, Linux x86_64 and Windows x86_64; the cross-platform digest agreement rate measured and written into `validation/COMPUTE-TEST.md` (D9); account deletion and export tried once by a tester; no open finding from Task 11.
4. **Wider.** Not in phase 2. Opening beyond the closed list requires: the engine's validation verdict cleared for the campaign's engine version (`validation/REPORT.md` for that version says every criterion passes, and `NATURAE_COMPUTE_CLEARED_ENGINES` lists it); a non-experimental campaign; signed installers (phase 3); Giuseppe's decision. Until then the coordinator runs with `experimental = true` and every signal is shown only to its finder as "experimental engine, not a candidate".

`docs/compute-runbook.md` contents: the environment variables; how to find an account id (`select a.id, a.display_name, i.github_login from accounts a join identities i on i.account_id = a.id`); how to upload, pause and close a campaign; the queries for progress (`select state, count(*) from compute_tasks where campaign_id = … group by state`), disputed tasks (`/api/v1/compute/admin/disputed` or SQL), per-account outvoted and refuted counts, cross-platform agreement (`select platform, outcome, count(*) from compute_assignments where submitted_at is not null group by 1, 2`); how to block an account; what to do on a dispute (recompute with `naturae-transits analyze` from the files named in the results, compare reports field by field).

If `$MARCHICA_TODO` is set when this task runs, the steps only Giuseppe can do (production environment variables, inviting friends, the go/no-go of stage 3) go on his list with `node "$MARCHICA_TODO" "…"`.

- [ ] **Step 1:** Write the runbook; check every query against the local database of Task 10. Commit `docs: coordinator runbook and closed-test plan`.
- [ ] **Step 2:** Hand stages 1–3 to Giuseppe. Phase 2 ends with `validation/COMPUTE-TEST.md`.

---

## After the last task

Whole-branch review of both repositories (opus, high), then the closed-test report goes to Giuseppe with three numbers: results processed, cross-platform agreement rate, disputes and their causes. If agreement is below 100 %, the next step is a design note on comparing reports with a declared tolerance in the verifier, not a change to the site. Phase 3 (the app) can start from the same protocol crate whatever the engine's verdict; nothing goes to the public before the verdict is cleared.
