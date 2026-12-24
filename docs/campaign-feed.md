# Campaign feed: stars for volunteers, all the time

Design, 2026-12-24, with the owner's decisions taken the same day. No token is stored anywhere, and nothing here uploads anything. The first public campaign, `tess-s80-bright-1` (200 stars, `campaigns/tess-s80-bright/`), has been live since 2026-12-24 19:31 UTC. The feed carries on from it.

## The goal

The app and the phone always have stars to search, on engine `transit-core 0.5.0`. No campaign runs out while nobody is looking. Refilling depends neither on the owner's Mac nor on any one person being awake. No credential that can write campaigns, close them or finish tasks ever leaves the site.

## Decided

1. **A queue of reviewed campaign files in this repository, loaded by the site itself** (option A below). No upload credential exists outside the server. Options B and C are rejected (see "Rejected").
2. **Sectors 92 to 99 are reserved** for future validation and never go in the feed, beside 1, 14, 27, 40, 90 and 91, which the validation already used.
3. **Merging a queue pull request into `main` is the owner's approval** to load those batches publicly. Nobody approves them again later: the site loads what is merged, in order.
4. **A batch is one whole sector**: every bright (`TESSMAG` ≤ 10), non-TOI star with a 2-minute light curve in that sector, typically several thousand stars. Merges are therefore rare. Two or three approved batches are kept queued ahead.
5. **Stars of a whole-sector batch are chosen from the FITS primary header only** (`TESSMAG`, read with HTTP range requests), not by running the engine. Such batches carry no per-star records.
6. The first batches are **sectors 81, 82 and 83**.

## Which stars, in what order

**The recipe is the one of `tess-s80-bright-1`** (`campaigns/tess-s80-bright/README.md`), applied to a whole sector:
- candidates: the TIC ids with a 2-minute light curve (`*-s_lc.fits`) in the sector, in the key order of the public bucket listing;
- left out: stars in the NASA Exoplanet Archive `toi` table on the day the batch is built, and stars whose `TESSMAG` is missing or above 10;
- a star whose header cannot be read is left out and counted;
- no filter on what the engine finds. Here the engine is not even run, so it cannot filter anything.

The one change from `tess-s80-bright-1` is that the engine is not run before the campaign. For 200 stars, `naturae validate field` downloaded each light curve whole and wrote a record per star. For a sector of thousands, that would mean gigabytes and hours for records nobody needs before the campaign. The selection itself needs only `TESSMAG`, which sits in the first FITS header block. A range request for the first few kilobytes of each file is enough. The volunteers' agreed results are then the first analysis of these stars, and there is no local record to compare them with.

**The builder:** `tools/campaigns/build_queue.py`.
- It lists the sector, reads each candidate's primary header by range request and applies the recipe.
- It refuses the reserved sectors.
- It writes the campaign file with `copies` 2, `verify_permille` 100, `deadline_hours` 48 and `experimental` false.
- It writes the batch's README (the recipe, written before the list, and the counts afterwards) and its `stars.csv`.
- It needs no credential: the bucket and the TOI table are public. Today a person runs it. A scheduled workflow could run it later with only its own `GITHUB_TOKEN`, since opening a pull request needs nothing more.

**Supply:**
- a sector has about 13,000 two-minute light curves (bucket listing on 2026-12-24: 12,998 in sector 80, 12,996 in 81, 12,988 in 100, 12,996 in 105);
- about 37 % of a whole sector passes the recipe: 4,840 stars in sector 81, 4,688 in 82, 4,365 in 83 (the first 312 candidates of sector 80 passed at 64 %, because the low TIC numbers at the start of the listing are brighter stars);
- so a batch is about 4,500 stars. The exact number for each batch is in its README.

**Order: sector by sector, forward from 81.**
- Every sector after 81 comes next (82, 83 and so on, up to the newest one in the bucket), skipping the reserved sectors 90 to 99.
- After that, back from 79.
- The rest of sector 80 (the stars after the first 200) is not queued yet. It can be added later as one batch of the stars not in `tess-s80-bright-1`.

Why this order:
- One sector at a time keeps the results of a campaign comparable: the same pointing, the same season of scattered light, the same instrument state. A person reviewing signals sees one set of systematics at a time.
- Going forward reaches the newest sectors, whose stars are the ones most likely still observable for follow-up.

**Reserved sectors, never put in a campaign:** 1, 14, 27, 40, 90 and 91 (used by the validation) and 92 to 99 (kept for future validation). The 0.7 plan (`docs/superpowers/specs/2026-12-24-engine-0.7-false-alarms-design.md`) needs a fresh pair of consecutive sectors that nobody has looked at. The builder refuses all of them.

## Size and pace

- **Batch:** one sector, several thousand stars, `copies` 2, `verify_permille` 100, `deadline_hours` 48. These are the settings of `tess-s80-bright-1`. Every star with a signal still reaches a person; one agreed star in ten without a signal is checked by the verifier.
- **Queue:** at least six merged batches ahead of the site (about 27,000 stars). When fewer than four are left, the next pull request is built; the queue holds sectors 81 to 89 and 100 to 105 (90 to 99 are reserved); 106 to 109 were already in the bucket on 2026-12-24 and come next.
- **Pace, measured:** the first four stars of `tess-s80-bright-1` took 5, 7, 44 and 111 seconds end to end on one core of a Mac laptop (download, search, report), from the app's history on 2026-12-24. A batch of about 4,500 stars needs about 9,000 copies. At 40 seconds a copy that is 100 core-hours: one volunteer's 8-core Mac clears a batch in about half a day; a few dozen volunteers clear the first three batches (13,893 stars) in hours, not weeks. The queue must be refilled in days, not weeks.
- **The people behind it:** every star with a signal goes to a person. On the 200 stars of sector 80 the engine reported something on about one star in eight (17 periodic signals, dips on 15 stars, partly the same stars). At that rate a batch gives several hundred stars to look at, plus one agreed star in ten for the verifier. The verifier and the reviewers, not the computers, set how fast batches should be added: if signals wait unreviewed, pause the feed (`pause` on a campaign stops it, see "What the site does"), do not add sectors.
- **Refill:** the site loads the next batch when the stars not yet handed out, across active non-experimental campaigns, fall below **500** (`NATURAE_COMPUTE_FEED_BELOW`). With two copies of each star, that leaves the volunteers about 1,000 copies while the next batch loads, which takes at most one poll (10 minutes).
- **Done campaigns stay open** until their last copies come back. A verifier closes them by hand, never the feed.

## The queue

Files live in `campaigns/queue/`:

```
campaigns/queue/INDEX
campaigns/queue/<batch>/README.md     the recipe and the counts
campaigns/queue/<batch>/stars.csv     tic,sector,tmag
campaigns/queue/<batch>/<name>.json   the campaign file the site loads
```

`campaigns/queue/INDEX` lists the batches in load order, one per line:

```
# name             path (relative to this folder)        sha256 of the file
tess-s81-bright-1 tess-s81-bright/tess-s81-bright-1.json 1ec71908…(64 hex digits)
```

- Fields are separated by spaces or tabs.
- Lines starting with `#` are comments; blank lines are ignored.
- The path is relative to the folder that holds `INDEX`, so the site finds the file next to `INDEX` at the same address.
- A line is never edited or removed once merged: the site identifies a batch by its campaign name, and a loaded name is never loaded again.
- A new batch is a new line at the end.

**The flow:**
1. A person runs `build_queue.py` for the next sector and opens a pull request with the new folder and the new `INDEX` line.
2. The owner reads it (the README states the recipe and the counts) and merges it. That merge is the approval.
3. When stars run low, the site reads `INDEX` on `main`, loads the first batch it does not have, checks its SHA-256, and logs one line.
4. A bad batch is paused by the verifier as today. While any campaign is paused, the feed loads nothing (see below).

## What the site does

This section is the implementation spec for the website repository (Rust, axum; compute code in `src/compute/`). Names below match that code as of `origin/main` on 2026-12-24.

### Settings

They are read at start by `ComputeSettings::from_lookup`, from the environment, which on the server is `/etc/naturae/naturae.env`. As with the other compute settings, a malformed value stops the server with a message naming the variable. Both are ignored unless `NATURAE_COMPUTE=on`.

| Variable | Default | Meaning |
|---|---|---|
| `NATURAE_COMPUTE_FEED_URL` | unset: feed off | The address of `INDEX`. Production value: `https://raw.githubusercontent.com/Naturae-wiki/naturae-transits/main/campaigns/queue/INDEX`. Must start with `https://` and contain at least one `/` after the host, otherwise error `NATURAE_COMPUTE_FEED_URL must be an https:// address`. Blank counts as unset. |
| `NATURAE_COMPUTE_FEED_BELOW` | `500` | Load the next batch when fewer stars than this are open across active non-experimental campaigns. An integer from 1 to 100000, otherwise error `NATURAE_COMPUTE_FEED_BELOW must be a whole number from 1 to 100000`. Set while the URL is unset: a startup warning, not an error. |

New field in `ComputeSettings`:

```rust
/// `NATURAE_COMPUTE_FEED_URL` and `NATURAE_COMPUTE_FEED_BELOW`: where the reviewed campaign
/// queue is read, and below how many open stars its next batch is loaded. `None`: no feed.
pub feed: Option<FeedSettings>,

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedSettings {
    pub url: String,
    pub below: u64,
}
```

The poll interval is a constant, like `cleanup::EVERY`: `const EVERY: Duration = Duration::from_secs(10 * 60);`.

`startup_lines` adds a line `compute: feed on, below 500, from <url>` when the feed is set, and nothing when it is not.

### Where it lives

- A new module, `src/compute/feed.rs`, declared in `src/compute/mod.rs`.
- `main.rs` spawns it beside the cleanup loop, only when `settings.feed` is `Some`:
  `tokio::spawn(naturae::compute::feed::run_loop(compute.clone()));`
- `run_loop` waits for `ctx.accounts.is_migrated()` like `cleanup::run_loop`. Then it calls `run_once` at once and every `EVERY` after that.
- It builds one `reqwest::Client` (the crate is already a dependency) with a 10 s connect timeout, a 60 s total timeout, no redirects (`redirect::Policy::none()`) and the user agent `naturae-compute-feed`.

```rust
pub async fn run_loop(ctx: Arc<ComputeContext>);
/// One poll. Public so the tests can call it with a client and a fake server.
pub async fn run_once(ctx: &ComputeContext, client: &reqwest::Client) -> anyhow::Result<Polled>;

#[derive(Debug, PartialEq, Eq)]
pub enum Polled {
    /// Feed off in the settings (run_once was called anyway).
    Off,
    /// Open stars at or above the threshold: nothing fetched.
    Enough { open: u64 },
    /// A campaign is paused: nothing fetched.
    Paused { campaign: String },
    /// Every batch in INDEX is already in the database.
    NothingNew,
    /// A batch was inserted.
    Loaded { name: String, tasks: u64 },
}
```

### One poll, in order

1. **Count.** In one read, the site counts `open`: the tasks with `t.state = 'open'` that **no account holds and no account has answered**, in campaigns that are not experimental and have `state = 'active'`. A star that someone is working on, or that waits only for its second copy, is not new work and does not count towards the threshold (still 500). The site's current release (2026-12-24) does not do this yet: it counts every open task, the way `Db::compute_stats` does, so until the new rule is out it loads the next batch later than described here. Closed campaigns hand out nothing, and paused ones are the next step. In the same read it takes the name of the oldest paused campaign, any campaign whose `state = 'paused'`, experimental or not. The new method is `Db::compute_feed_state(&self) -> Result<FeedState>`, with `FeedState { open: u64, paused: Option<String> }`. It does not go through the stats cache: one query every 10 minutes is cheap, and the cache could be up to a minute old.
2. **Paused?** If a campaign is paused, return `Paused` and fetch nothing.
3. **Enough?** If `open >= below`, return `Enough` and fetch nothing.
4. **Fetch INDEX** from `feed.url`.
   - Status 200 only. Anything else is an error.
   - At most **64 KiB**. Check `Content-Length` when present, and stop reading the body as soon as it passes the cap (read chunk by chunk; never `bytes()` on an unbounded body).
   - It must be UTF-8.
5. **Parse INDEX**, all or nothing.
   - Trim each line. Skip blank lines and lines whose first character is `#`.
   - Every other line has exactly three fields separated by ASCII whitespace: `name path sha256`.
   - `name` passes the protocol's campaign-name rule (the one `CampaignFile::validate` applies, the same as the database check `^[a-z0-9][a-z0-9-]{0,63}$`).
   - `path` is 1 to 200 characters. It is `/`-separated segments of `[A-Za-z0-9._-]+`, no segment is `.` or `..`, and it neither starts nor ends with `/`.
   - `sha256` is exactly 64 lowercase hex digits.
   - No name appears twice.
   - Any bad line rejects the whole INDEX, with an error naming the line number. Nothing is loaded from a half-understood queue.
6. **Pick.** Read which INDEX names already exist in `compute_campaigns` in any state, closed included (`select name from compute_campaigns where name = any($1)`). Take the first line, in file order, whose name is not there. Loading is idempotent by name: a batch loaded once, then closed by a verifier, is never loaded again. If there is none, return `NothingNew`. Log `compute: feed has no new batch` only when the previous poll's result was not already `NothingNew`, so an empty queue does not log every 10 minutes.
7. **Fetch the file.**
   - Its address is `feed.url` up to and including its last `/`, followed by `path`. For the production URL that is `https://raw.githubusercontent.com/Naturae-wiki/naturae-transits/main/campaigns/queue/` + `tess-s81-bright/tess-s81-bright-1.json`.
   - Status 200 only.
   - At most `MAX_CAMPAIGN_BODY_BYTES` (32 MiB), the upload endpoint's limit, enforced the same way as for INDEX.
8. **Digest.** Compute the SHA-256 of the bytes as received (`sha2` is already a dependency), as lowercase hex. It must equal the INDEX field, otherwise error `feed: <name>: sha256 mismatch`. Nothing is parsed before this check.
9. **Parse and check, as the upload endpoint does** (`work::create_campaign`). Move those checks into one function that both callers use, so they cannot drift apart:
   - parse as `transit_protocol::CampaignFile` with `serde_json`, then trim `title`;
   - `file.validate()`: name rule, title, engine string, params, `copies` 1 to 3, `verify_permille` ≤ 1000, `deadline_hours` 1 to 336, 1 to 100,000 tasks, valid stars, no TIC twice;
   - `Kind::of_engine(&file.engine)` is `Some`, otherwise `unknown_engine`;
   - `file.engine` is in `ctx.settings.cleared_engines`, otherwise `engine_not_cleared`.

   The feed adds three checks the upload endpoint does not have:
   - `file.name` equals the INDEX name;
   - `file.experimental` is `false`. The feed never loads an experimental file, even though a verifier may upload one;
   - `file.copies` is at least 2, so a feed batch is never checked by one computer alone.
10. **Insert, in one transaction.**
    - Take `select pg_advisory_xact_lock(<FEED_LOCK>)`, with a fixed `i64` constant declared in `feed.rs`.
    - **Inside that transaction**, repeat steps 1 to 3 (the paused campaign, then the count). If a campaign is now paused, or `open` is no longer below the threshold, roll back and return `Paused` or `Enough`.
    - Otherwise insert the campaign and its tasks exactly as `Db::create_campaign` does (`state` `'active'`, `on conflict (name) do nothing`, then the tasks with `unnest`), and commit.
    - To share that code, split `create_campaign` into a function that takes `&mut PgConnection` (or `&mut Transaction<'_, Postgres>`) and the existing wrapper that begins and commits.
    - `created_by` becomes `Option<Uuid>`: the upload handler passes `Some(device.account)`, the feed passes `None`. The column is already nullable.
    - `created_at` is `ctx.now()`. The priority, copies, deadline and other fields come from the file, unchanged.
    - If the insert reports `NameTaken` (the other server slot loaded it a moment earlier), roll back and return `NothingNew`.
11. **Log** one line on success:
    `tracing::info!(target: "compute", "compute: feed loaded {name} ({tasks} tasks)")`
    For example: `compute: feed loaded tess-s81-bright-1 (4840 tasks)`. Return `Loaded`.

**At most one batch per poll.** After a load, the next poll counts again. If one sector is still below the threshold (a tiny sector), the next batch follows 10 minutes later, not at once.

**Errors.** Any error in steps 4 to 10 (network, timeout, status, size, bad INDEX, digest, parse, validation, database) is logged once as `tracing::warn!(target: "compute", "compute: feed: {e:#}")`, and the poll ends. The next poll tries again from step 1. The transaction in step 10 means a batch is inserted whole or not at all. A file that fails its checks blocks the queue at that line, on purpose, until someone fixes the repository. The warning repeats every 10 minutes until then, which is the signal to look.

### What the feed never does

- It never closes, pauses or resumes a campaign, and never touches a task, a copy or a result. It only inserts new campaigns.
- It never loads an experimental file, a file whose engine is not in `NATURAE_COMPUTE_CLEARED_ENGINES`, a file whose digest differs from INDEX, or a name that already exists.
- **It loads nothing while any campaign is paused.** A paused campaign's open stars are not available to volunteers, so counting them would hide that work is short. Leaving them out would make the feed refill around the pause. Neither is right. A pause is a verifier saying something is wrong with what is being handed out: a bad batch, an engine fault, a flood of disputes. The next batch comes from the same builder and the same engine, so loading it would hand out more of the same problem while the verifier looks, and undo the effect of their pause. The feed resumes by itself once the verifier resumes or closes the paused campaign. The cost: a pause forgotten for days starves the volunteers. That is visible on the public numbers and is the verifier's call to make, not the feed's.
- It never follows a redirect, and reads no address other than `feed.url` and files in the same folder.
- It holds no credential: the queue is public, read anonymously.

### Both server slots run it

The site runs two slots during a blue/green switch, and the cleanup loop already runs in both (`cleanup.rs`). The feed runs in both too, with no election between slots, because the insert is safe either way:
- The advisory lock in step 10 serialises the decision. The second slot recounts after the first one commits, sees enough open stars, and loads nothing. Without the lock, two slots polling together could each pick a different batch: slot A inserts the first new name, slot B reads names after A's commit, and inserts the second one.
- `on conflict (name) do nothing` and the unique name make a double insert of the same batch impossible even without the lock.
- The whole insert is one transaction, so a slot stopped mid-insert leaves nothing behind.

Choosing one slot instead would need a setting or a leader that changes at every switch. A slot that is wrongly configured would then silently stop the feed. Running it in both costs two cheap queries every 10 minutes.

### Tests the site should have

Integration tests in `tests/compute_feed.rs`, using the database helpers of `tests/common/compute.rs`. A fake HTTP server serves INDEX and campaign files: an axum `Router` on `TcpListener::bind("127.0.0.1:0")`, as in `tests/accounts_providers.rs`. The tests build `ComputeSettings` directly, so they may point `feed.url` at `http://127.0.0.1:<port>/queue/INDEX`. The `https://` rule is only in `from_lookup`. The fake server counts requests per path.

1. **Loads the first new batch:** INDEX lists two batches, open is 0. One `run_once` returns `Loaded` for the first; the campaign is `active`, `created_by` is null, and its task count equals the file's. A second `run_once` (open still below) loads the second batch.
2. **Threshold respected:** an active campaign with `below` open stars. `run_once` returns `Enough` and the fake server got no request. With `below - 1` open, it loads.
3. **Experimental and closed campaigns:** open stars in an experimental campaign or a closed one do not count toward the threshold.
4. **Existing name skipped:** the first INDEX name exists as a closed campaign. The second batch loads, and the first file is never fetched.
5. **All names exist:** returns `NothingNew` and inserts nothing.
6. **Digest mismatch refused:** the served file differs by one byte from the digest in INDEX. Error, nothing inserted. After INDEX is fixed, the next poll loads it.
7. **Engine not cleared refused:** a valid file whose engine is not in `cleared_engines`. Error, nothing inserted.
8. **Experimental file refused**, **copies 1 refused**, and **name differing from INDEX refused**.
9. **Invalid campaign refused:** a file failing `validate` (for example a TIC listed twice). Error, nothing inserted.
10. **Paused campaign blocks loading:** any paused campaign plus open 0 returns `Paused`, and the fake server got no request. After the campaign is resumed, the next poll loads.
11. **Bad INDEX refused whole:** a line with two fields, a path with `..`, an upper-case digest, a duplicate name. Each is an error naming the line, and nothing is inserted even when a valid line precedes it.
12. **Size caps:** an INDEX of 64 KiB + 1 byte, and a file over the cap, are refused without reading past the cap.
13. **HTTP failures:** a 404, a 302 (not followed), and a server that never answers (with a short client timeout in the test) are errors. A later poll succeeds.
14. **Two slots at once:** two `run_once` calls run concurrently on the same database, with INDEX listing two batches and open 0. Exactly one batch is loaded.
15. **Transaction:** a batch whose task insert fails leaves no campaign row behind. In the test, create a trigger on `compute_tasks` that raises an exception for one TIC of the file. `run_once` then returns an error, and `compute_campaigns` has no row of that name. After the trigger is dropped, the next poll loads the batch.

Unit tests:
- the INDEX parser (comments, blank lines, tabs, every rejection above);
- the address join (`…/queue/INDEX` + `a/b.json` gives `…/queue/a/b.json`).

Settings tests in `tests/compute_settings.rs`:
- feed unset or blank gives `None`; URL only gives `below` 500;
- `http://…` and `https://` alone are rejected;
- `FEED_BELOW` of `0`, `-1`, `abc` and `100001` is rejected;
- `FEED_BELOW` without the URL is a warning in `startup_lines`, not an error.

### The public stats need no change

A loaded batch is an ordinary active, non-experimental campaign. `/api/v1/compute/stats`, `/compute` and `GET /me` show it within the stats cache's minute, as they would an uploaded one.

## Until the site feeds itself

The verifier loads the queue by hand, in INDEX order, from the Mac, as the runbook says (`docs/compute-runbook.md`, stage 4):

```bash
shasum -a 256 campaigns/queue/tess-s81-bright/tess-s81-bright-1.json   # must equal INDEX
naturae campaign upload campaigns/queue/tess-s81-bright/tess-s81-bright-1.json --confirm-public
```

The campaign name is the same either way. A batch loaded by hand is therefore skipped by the feed once it runs: idempotency by name.

## Rejected

### B. A narrow upload scope

A third link scope, `campaign_upload`, that can only upload a new campaign, with its token as a repository secret used by a workflow.
- It needs a new scope in `transit_protocol::Scope`, in the site's link flow and in `naturae link`.
- The token would still live outside the server, so a leak lets someone add public campaigns of a cleared engine.
- It is more code than A for a weaker guarantee.

### C. The verifier's token in a secret

The verifier token can close campaigns, and closing is final. It can also finish tasks, because its result is trusted without a second copy. Putting it in CI breaks rule 3 of the runbook ("never put it in a script that others can read").
