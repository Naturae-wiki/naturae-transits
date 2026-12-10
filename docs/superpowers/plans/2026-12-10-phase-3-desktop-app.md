# Naturae, phase 3: the desktop app — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A volunteer installs one app, connects it to a naturae.wiki account with a short code, and leaves it running. It takes stars from the site, downloads their light curves, runs the engine and sends the reports back, exactly as `naturae-transits work` does today. The window shows only true things: the star in hand, its real light curve, the real result once there is one, the real counts. It runs in the background from the menu bar (macOS) or the tray (Windows, Linux), uses little of the computer, and never suggests a discovery. Finished when the owner can install a local build on a Mac, connect it to the local test site, watch it work for an hour, and read every number on screen back to its source.

**Architecture:** The work that lives in the binary crate `naturae-transits` today (work loop, link, token, API client, bucket fetcher) moves, unchanged, into a new library crate `naturae-client`. The command line and the app both link it. The loop reports what it does through typed events instead of printed lines; the command line prints each event as the exact line it prints today, and the app turns the same events into screens. The app (`naturae-app`, iced 0.14, all Rust) runs the loop on its own thread in the same process, with the analysis threads at background priority; pausing means "stop after the star in hand", which takes seconds because one sector takes about 3 s (median of the validation run). The engine (`transit-core`) is not touched; the app reads the finished report and draws from it.

**Tech stack:** Rust 1.99, edition 2024. App: iced 0.14 (`daemon`, `canvas`, `svg`), iced_test 0.14 for headless screenshots, tray-icon 0.28 (KSNI backend on Linux, no GTK), a start-at-login crate (auto-launch 0.6 or platform code, Task 14), cargo-packager 0.11 for bundles. Client library: what the command line already uses (ureq 3, keyring 3, directories 6, rayon). No web view, no JavaScript, no new network service.

**Specs:** `docs/superpowers/specs/2026-12-08-naturae-transits-design.md` ("L'app", "Ordine dei lavori" step 3), `docs/superpowers/specs/2026-12-09-brand-and-site-connection-design.md` ("Com'è fatto il programma", "Dove compare il marchio", "Il nome", "Serve da te"), the phase 2 plan (`2026-12-09-phase-2-protocol-and-coordinator.md`, decisions D14, D16, D17), the three approved mockups in `docs/design/mockups/` and the prototype `crates/naturae-app/`. Both specs say Tauri and HTML; the owner later chose iced on purpose (native, all Rust). This plan follows iced. Where the specs and this plan differ, see "Decisions".

**Not in this phase:** candidate pages, votes, MCP tools, the public profile (phase 4); any public release or announcement (phase 5); anything that publishes, uploads, signs with the owner's identity or deploys. Self-update is reduced to a notice (D16). Changes to the wire protocol are proposed only as optional later work (D6, D21).

## What was read, and what could not be verified

- This repository at `1820b92` (branch `app-prototype`, on `phase-2-fetcher`): `crates/naturae-transits/src/{main.rs,work.rs,link.rs,token.rs,api.rs,fetch.rs,campaign.rs,NOTES.md}`, `crates/naturae-transits/tests/{e2e.rs,support/e2e_harness.rs}`, `tools/e2e/{run.sh,README.md}`, `crates/transit-protocol/src/wire.rs`, `crates/transit-core/src/{lib.rs,analyze.rs,types.rs}` (engine `transit-core 0.5.0`), `crates/naturae-app/src/{main.rs,data.rs,style.rs}`, the three mockup PNGs, `docs/volunteer-quickstart.md`, `docs/compute-runbook.md`, `validation/REPORT.md` (median 3.1 s per star-sector).
- Site, read only: the site worktree `Naturae.wiki/.claude/worktrees/compute-phase-2`, files `src/compute/{work.rs,work_db.rs,stats.rs}`. `me` counts are **per account**, not per computer (`compute_me(device.account)`); `me.signals` counts `compute_candidates` rows, which exist only after a trusted recomputation; `me.campaigns` lists every active campaign, not the ones this computer worked on; nothing gives the outcome of one assignment.
- Public documentation, read on 2026-12-10:
  - iced CHANGELOG (github.com/iced-rs/iced): 0.14.0 released 2025-12-07; it lists "Headless mode testing" (#2698), "First-class end-to-end testing" (#3059), "System theme reactions" (#3051), focus operations (`unfocus`, `is_focused`, `find`). **Nothing about accessibility.**
  - iced issue #552 "Accessibility": **open**; the last maintainer statement shown is from June 2024 ("planned for the release after the next one"); AccessKit work lives in forks (the COSMIC / pop-os fork is named in a 2025 comment). Upstream iced 0.14 has no accessibility tree: screen readers cannot read an iced window.
  - docs.rs `iced` 0.14.0: `iced::daemon` starts with no window and "will not stop running when all its windows are closed"; `window::Settings` has `position`, `level`, `decorations`, `transparent`, `visible`, `exit_on_close_request`, `icon`, `platform_specific`; `Subscription::run` and `Subscription::run_with` build a subscription from a stream (the documented way to run a background worker).
  - docs.rs `iced_test` 0.14.0: `simulator`, `Simulator::snapshot(&Theme)`, `Snapshot::matches_image(path)` and `matches_hash(path)`; **both create the reference file when it is missing and return true**; a `screenshot` function renders a program with a theme, viewport and scale factor; an `Emulator` runs an app headless.
  - docs.rs `tray-icon` 0.28.0: on macOS the icon must be created on the main thread while the event loop runs; on Windows and with the AppIndicator backend an event loop must run on that thread; the KSNI backend runs its D-Bus service on a worker thread and needs no GTK. Events come from `TrayIconEvent::receiver()`.
  - docs.rs `cargo-packager` 0.11.8: `.app`, `.dmg`, NSIS `.exe`, WiX `.msi`, `.deb`, AppImage, pacman; config in `Packager.toml` or `[package.metadata.packager]`; an updater add-on exists (`cargo-packager-updater`).
  - docs.rs `auto-launch` 0.6.1: macOS LaunchAgent plist (default) or AppleScript; Windows `Run` key, **trying `HKEY_LOCAL_MACHINE` first**; Linux XDG autostart or systemd. No mention of `SMAppService`.
  - docs.rs `user-idle` 0.6.0: an idle time; the page does not say which backends it has.
- **Not verified** (each task that depends on it checks it first and says so in its report): whether iced_test's headless renderer is the CPU renderer on every platform; whether `TrayIconEvent::Click` carries the icon's rectangle; whether winit 0.30 (under iced 0.14) passes macOS "reopen" (Dock icon clicked) to the app; which idle backends `user-idle` has on Wayland; the current prices and eligibility rules of Apple and Windows code signing.

## Global constraints

- Repository: this one, local git only. Never `git push`. No release, upload, signing with the owner's identity, notarisation or deploy without the owner. The site is read only, except Task 20, which works in a **new** site worktree and never deploys.
- Another agent may be editing `crates/naturae-app/` (the brand mark animation). Tasks that touch that crate start only after its commit lands, and rebase on it.
- English for code, comments, commits and docs. Conventional Commits. Commit after every task.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` clean for the workspace. `cargo test` works offline. Tests needing a site, a bucket or a GUI session are `#[ignore]` and run by the end-to-end script or by hand.
- Tests never touch the real OS keychain (see "Resource use and trust").
- User-facing words: *signal*, never *planet found*; *experimental* on every signal of an experimental campaign; no score, no leaderboard, no exclamation marks. The sentence "Experimental campaign. A signal is not a planet." (or, once a campaign is not experimental, "A signal is not a planet until people have checked it.") is visible on every screen that shows a star or a signal.
- One constant for the product name: `PRODUCT_NAME` in `crates/naturae-app/src/brand.rs`, working value `"Naturae"`. Nothing else spells the name: window titles, menus, notifications, the bundle's display name (checked by a test against `Packager.toml`). Folder names, the keychain service and the bundle identifier never derive from it (D9).

## What must not change

These hold after **every** task, and each task's "Pass" repeats the relevant ones.

1. **Engine results.** `transit-core` is not edited (Task 18 is optional and has its own guard). `cargo test -p transit-core` passes; the pi Mensae digest tests and `crates/naturae-transits/tests/protocol_digest.rs` pass unchanged.
2. **The protocol.** `transit-protocol` is not edited. Its golden files are unchanged.
3. **The command line.** Same commands, flags, exit codes (3 for "update required"), stdout and stderr text, byte for byte. The end-to-end scenarios grep stderr for exact lines (`"sent result for TIC"`, `"analysed TIC"`, `"stopped (computing is off): 0 sent, 0 given back, 0 dropped"`, …), so a changed word breaks them.
4. **The state folder.** `state.json` version 1, `results/`, `cache/`, `claim.json`, `lock`, and the list of names the program may delete (`OWN_NAMES` in `work.rs`). The app writes nothing inside it.
5. **The keychain.** Service `wiki.naturae.compute` (and `wiki.naturae.compute.e2e` for e2e builds), slots `volunteer` and `verifier`.
6. **Tests.** Every existing unit test passes (moved, not rewritten), and `tools/e2e/run.sh <site>` passes all its scenarios after Tasks 1, 2, 3 and 19 (the owner runs it; it needs the local Postgres).

## Decisions

Each item: the options, the recommendation this plan follows, and why. **Owner** marks the ones only the owner can take; the rest are technical and follow the recommendation unless the owner says otherwise. A different choice changes only the tasks named.

**D1. How the window talks to the work.** *Options:* (a) run `naturae-transits work` as a child process and read its printed lines; (b) move the work code into a library crate and run the loop on a thread inside the app; (c) (b) plus the engine in a child process of its own. *Recommendation:* (b). *Why:* (a) parses human sentences, which change, and cannot show the curve or the report without re-reading files the loop deletes. (b) gives typed events and keeps one code path for both front ends. (c) would allow freezing an analysis mid-way and isolate crashes, but one sector takes about 3 s, so "stop after this star" is quick enough, and engine panics are already caught (`catch_unwind` in `analyse_all`). The seam for (c) already exists (`work::Engine` is a closure), so it can be added later without touching the loop. Revisit (c) if the median analysis time of real tasks goes above 2 minutes or an engine abort is ever seen. (Tasks 1, 2, 5.)

**D2. Progress during the search.** *Options:* (a) a progress callback inside the engine; (b) progress from what the loop knows (claimed, downloading, searching, checked, sent), plus the size of the period grid, which is a pure function of the light curve and the parameters. *Recommendation:* (b) now; (a) later and optional (Task 18). *Why:* the engine rules (no I/O, no threads, deterministic) allow a callback in principle, but `transit-core` is being changed by another line of work, and a 3-second search makes a bar flash, not inform. (b) is true without touching the engine. (Tasks 2, 6, 18.)

**D3. What the main screen holds.** One star takes seconds; the site allows a computer 60 claims an hour. A screen that follows the star in hand would jump every few seconds and then sit empty. *Recommendation:* the large chart and the result card show **the last star whose report is finished**, held for at least 20 seconds; a step strip above them shows the star in hand ("TIC 149603524 · downloading"). Before the first report there is no chart, only the step strip. *Why:* calm, and nothing is drawn that does not exist yet. (Tasks 5, 6.)

**D4. The moving scan line.** The prototype sweeps a line across the time axis. The search does not move through time; it tries periods. *Recommendation:* drop the scan line. The brand mark carries the motion (it is always animated, as the owner asked). *Why:* the line suggests that the program looks at a part of the curve. (Task 6.)

**D5. "Best match".** *Recommendation:* rename it "Strongest signal" and show it only once the report exists: the periodic signal with the highest `snr` in the report, its period, depth, number of transits and flags in words. No signal: "No repeating dip in this star." Never a partial maximum during the search. *Why:* a partial BLS maximum is not a result and the engine does not expose it; "match" suggests a planet was matched. (Task 6.)

**D6. Star common names. Owner.** The site sends only TIC numbers. *Options:* (a) TIC only; (b) a table of names bundled in the app; (c) a lookup at a third-party service (SIMBAD, MAST) at run time; (d) an optional `name` in the campaign file, sent with the task (a new optional wire field: no protocol version change, but a site change). *Recommendation:* (a) in phase 3; (d) later if wanted. Never (c). *Why:* (c) tells a third party which stars this computer searches and adds a network dependency; (b) goes stale and covers only famous stars, which in a known-planets campaign primes people to believe they found the known planet. (Tasks 5, 8.)

**D7. The name of the main screen. Owner.** The mockups say "Tonight" and "stars tonight". The app also works at noon. *Recommendation:* "Now" for the screen and "today" for the counter (local calendar day). *Why:* true at any hour. (Task 5.)

**D8. Mockup B, the calm one. Owner.** *Options:* (a) B is only the day palette of layout A; (b) B is a second layout of the main screen ("Simple view"), in both themes, chosen in *This computer*; (c) drop B. *Recommendation:* (b), built after A is real (Task 15). *Why:* the owner liked all three; B explains the work in plain sentences, which suits people who do not read charts and people who turn on Reduce Motion; it shares the data model with A, so only the view is new. The day theme exists anyway (see "Themes and accessibility").

**D9. Where things are kept, and fixed identifiers.** *Recommendation:* the app uses the command line's state folder (`<data>/naturae-transits/work`) and keychain item, so a volunteer who switches from one to the other keeps the link and the work in hand; the folder lock already stops both from working at once, and the app says so. The app's own files go beside it, in `<data>/naturae-transits/app/` (settings, history, log), never inside the state folder. The bundle identifier is `wiki.naturae.desktop`, fixed now. *Why:* folder names, the keychain service and the bundle identifier must not move when the product name changes: macOS ties keychain access, login items and notarisation to the identifier. (Tasks 5, 9, 16.)

**D10. The name. Owner.** Working name "Naturae", one constant. The brand plan proposed "Naturae Observatory". *Recommendation:* "Naturae Observatory" for the app (installer, Applications folder, menu bar), with "Naturae" kept as the short form only where the constant allows it (`PRODUCT_SHORT`), and decide **before** Task 16 produces a bundle anyone else will see. *Why:* matches the planned page `naturae.wiki/observatory`; leaves room for other searches (see `2026-12-10-second-compute-project-proposal.md`).

**D11. Apple developer account. Owner.** *Options:* individual (installers show the owner's personal name) or organisation (shows "Naturae"; needs a legal entity and a D-U-N-S number). *Recommendation:* no paid account until the closed test of the app has run with ad-hoc-signed builds (the runbook already explains unsigned builds, section 8); then an organisation account if a legal entity exists, otherwise individual. *Why:* nothing in Tasks 1–20 needs an account; the name shown at install time is the owner's choice of public identity.

**D12. The public page. Owner.** *Recommendation:* `naturae.wiki/observatory`, drafted on a site branch (Task 20) and not deployed until the owner decides to release. *Why:* the brand plan names it; it will hold the download, what the app uses of a computer, what it does not do, and the live counts of `GET /api/v1/compute/stats`.

**D13. Default share of the computer. Owner.** *Recommendation:* one star at a time, analysis threads at background priority (on Apple silicon this keeps them on the efficiency cores), at most `min(half the cores, 4)` (4 = the site's live assignments per computer, `LIVE_PER_DEVICE`). *Why:* each star uses one core for a few seconds; the site's claim limit (60 per hour per computer) means more parallel stars mostly wait; a laptop should stay cool and quiet. The design's "half the cores" stays the ceiling.

**D14. Start at login by default. Owner.** *Recommendation:* off; offered once, as an unticked box, at the end of the first run. *Why:* the design says start at login is an explicit choice.

**D15. Language. Owner.** *Recommendation:* English only in phase 3, every sentence in one file (`crates/naturae-app/src/text.rs`) so a translation can be added later; Italian as the first translation after the closed test. *Why:* the site is English; one language halves the screenshot goldens and the review work.

**D16. Updates.** *Options:* signed self-update now; a notice. *Recommendation:* a notice. When the site answers "update required" (HTTP 426, or 409 `engine_mismatch`: the command line's exit code 3), the app stops working, keeps its files and shows "naturae.wiki needs a newer version" with a button that opens the download page. Self-update with a signed manifest comes after signing exists. *Why:* an updater that installs code must verify signatures with a key the owner holds; that needs D11 first.

**D17. Default rules.** *Recommendation:* pause on battery: on. Pause when macOS reports serious thermal pressure: on. Work only when idle: off. Time window: off. *Why:* at background priority and one star at a time the work is hard to notice; idle-only would cut most of the contribution. All four are visible and changeable in *This computer*.

**D18. Network budget.** At the site's limits a computer may claim up to 600 stars a day (per account), about 2 MB each per sector: about 1.2 GB a day at most. *Recommendation:* a daily download cap, default 500 MB, shown in *This computer* with today's use; the existing rate cap (`--max-mbps`, default 20) stays. *Why:* people on metered connections should not find out from their bill. Detecting metered networks is platform-specific and comes later.

**D19. The mark in the menu bar, and Reduce Motion. Owner.** The owner wants the brand mark always animated, as on the website. The brand plan said the mark is still while paused. *Recommendation:* in the window and the panel the mark is always animated; in the menu bar / tray it pulses slowly (at most 4 frames a second) while working and is still otherwise, so the icon tells the state at a glance and costs no CPU when idle. With the system's Reduce Motion on, the mark's wave becomes a slow change of brightness, without movement. *Why:* a menu-bar icon that always moves cannot show "paused"; Reduce Motion is an accessibility setting people turn on for a reason.

**D20. Screen readers.** Upstream iced 0.14 exposes no accessibility tree. *Options:* stay on upstream and say so; move to a fork with AccessKit. *Recommendation:* stay on upstream; make the native parts accessible (the tray/menu-bar menu is a native menu; notifications are native; the command line's `status` works with any screen reader); say plainly on the download page that the window cannot be read by a screen reader yet; revisit when upstream merges AccessKit. *Why:* a fork of a GUI toolkit is a maintenance burden this project cannot carry, and its claims were not verified here.

**D21. The outcome of one star. Owner (site change).** Mockup B shows "two copies agreed" per star. The protocol gives only account totals. *Recommendation:* phase 3 shows the account's agreement ratio only; per-star outcomes need an optional `me.recent` list on the site (no protocol version change), to be planned with phase 4. *Why:* nothing else can tell the app which copy agreed.

**D22. Screenshot goldens.** *Recommendation:* rendered headless by iced_test, compared exactly on one reference platform (macOS on Apple silicon, the owner's machine); on other platforms the same tests run but only check that a picture is produced. *Why:* font rasterising and floating-point paths may differ between platforms; one exact reference is stable, many are not.

**D23. Linux tray.** *Recommendation:* tray-icon's KSNI backend (D-Bus, no GTK). Where no tray host exists (GNOME without the AppIndicator extension), closing the window asks whether to keep working with no icon or to quit. *Why:* no system GTK dependency; GNOME has no tray by default.

## Review focus

1. The command line's output and exit codes are byte-identical before and after Tasks 1–3 (the e2e scenarios and the line table test of Task 2 prove it).
2. No path from the app to the real keychain in any test, and the e2e feature reaches every crate that has a keychain service (Task 1).
3. No number on screen without a named source in "Honest content"; no signal without the experimental sentence; nothing drawn before the report that depends on the report.
4. Quitting, pausing, sleeping and losing the network never lose a finished result and never count a user-requested stop as a failed attempt.
5. The single-instance channel accepts nothing but "show the window", only from the same user (Task 11, reviewed in Task 19).
6. Nothing in the app contacts any host but the coordinator and the TESS bucket, and the browser is opened only on pages built from the coordinator's base address.

## Architecture in detail

### Crates after this phase

| Crate | Kind | Holds |
| --- | --- | --- |
| `transit-core` | lib | the engine; unchanged |
| `transit-protocol` | lib | wire types; unchanged |
| `naturae-client` | lib, **new** | `api`, `token`, `link`, `work`, `fetch`, `mast`, `events` (new), moved from `naturae-transits` with their tests; features `keychain` (default) and `e2e` |
| `naturae-transits` | bin | `main.rs`, `run.rs`, `validate.rs`, `campaign.rs`; prints events as lines |
| `naturae-app` | bin | the window, the panel, the tray, settings, history |

`naturae-transits/Cargo.toml` forwards its features: `keychain = ["naturae-client/keychain"]`, `e2e = ["naturae-client/e2e"]`. `naturae-app` gets the same two features, so the demo build (Task 4) uses the e2e keychain service and the loopback server and bucket.

### The loop thread and the window

```
 iced (main thread)                       loop thread                   pool threads (rayon)
 ────────────────────                     ───────────                   ────────────────────
 Model ◀── Message::Event(e) ◀── channel ◀── Hooks.observer(&Event)      engine(files) → report
   │                                           work::run_with(...) ────▶ (background priority,
   ├── Pause/Resume/Quit ──▶ Control { stop: Arc<AtomicBool>, ... }       set by Hooks.thread_start)
   └── me thread (HttpCoordinator, same token): GET me on start, after a send (≥ 2 min apart),
       on window open (≥ 1 min apart), every 15 min while working
```

- The app spawns one `std::thread` that calls `work::run_with(api, bucket, settings, stop, hooks)`. When it returns, the thread sends `Message::LoopEnded(Result<Summary, LoopError>)`. Pausing sets `stop`; resuming starts a new run (the loop's `recover` picks up the work in hand). Changing the number of stars at a time is stop, then start.
- Events reach iced through `Subscription::run_with(<run id>, …)`, a stream over a `futures` channel fed by the observer. The observer never blocks: the channel is unbounded but events are small, and `Downloaded` carries the light-curve bytes as `Arc<[u8]>` (no copy).
- The light-curve preview (cleaned and binned curve for the chart) is computed by the app on a worker task with `transit_core::prepare::clean_sector` and the default `Params`, from the bytes in `Downloaded`. It is display only: it never reaches the report. The loop deletes `cache/<id>/` after the analysis, so the app must not read files from there.
- The finished report arrives as a string in `Analysed` (the canonical JSON the loop already holds). The app parses it into `transit_core::Report` (it derives `Deserialize`) to draw signals. Parsing for display cannot change what was sent: the string was hashed and written before the event.

### Events

`naturae_client::events::Event`, sent through `Hooks::observer: &dyn Fn(&Event)`. `Event::line()` returns the exact text the command line prints today; the command line's observer is `|e| eprintln!("{}", e.line())` for every event that has a line.

| Event | When | Fields (besides `id`, `tic` where meaningful) | Line today (examples) |
| --- | --- | --- | --- |
| `Recovered` | after `recover` | `held: usize`, `waiting: usize`, `lost_claim: bool` | the existing recovery lines |
| `Claimed` | a task was accepted | `TaskBrief { campaign, sectors, deadline, experimental, role }` | `claimed TIC …` |
| `NoStar` | the site has nothing | `retry_in: Duration`, `ending: bool` | `no star to search right now; asking again in …` |
| `Downloading` | before `fetch::light_curves` | `sectors` | none (new, silent on the command line) |
| `Downloaded` | files checked and hashed | `files: Vec<(u16, Arc<[u8]>)>`, `bytes`, `missing: Vec<u16>` | `downloaded 1 file, 2.0 MB` |
| `Searching` | just before the pool runs the engine | `attempt`, `periods: Option<u32>` (filled by the app, not the loop) | none |
| `Analysed` | report written, own check passed | `wall_seconds`, `signals`, `report: Arc<str>`, `experimental` | `analysed TIC … in 3.1 s: no signal (experimental engine, not candidates)` |
| `Sent` | site took the result | `status: Accepted \| Duplicate` | `sent result for TIC …` |
| `GaveBack` | a release | `reason: ReleaseReason`, `why: String` | `gave back TIC …: …` |
| `Dropped` | result no longer wanted | `why` | existing lines |
| `Waiting` | back-off or `Retry-After` | `why: Network \| Server(u16) \| RateLimited \| Unknown`, `seconds` | `could not go on just now; trying again in …` |
| `ComputeOff` / `ComputeBack` | site switched computing off / on | — | `Computing is paused on naturae.wiki; waiting` / `… back …` |
| `Stopping` | the stop flag was seen | `after_current: bool` | `stopping after the current analysis …` |
| `Note` | every other line | `String` | printed as is |

Errors that end the run stay errors, but typed: `LoopError::{UpdateRequired(String), Disconnected, NotInTest, Blocked, TooManyDevices, Busy /* lock held */, Other(anyhow::Error)}`, each with a `Display` equal to today's message (which names `naturae-transits link` and so on: the app shows its own words, built from the variant).

### Pause, quit, sleep

- **Pause** (button, panel, tray menu, or a rule): set `stop`. Between turns the loop ends at once. During an analysis it says `Stopping { after_current: true }`, uncounts the attempt (as for Ctrl-C today) and ends when the star is done, seconds later. The status reads "Pausing after this star…" until `LoopEnded`.
- **Quit:** set `stop`, wait for `Stopping` or `LoopEnded` for at most 2 seconds, then exit the process. If an analysis is still running, the process ends it; its attempt was already uncounted, so the next start redoes it without penalty. If the app is killed before the uncount, the attempt counts, as with a second Ctrl-C today (two such kills give the star back: already the command line's rule).
- **Sleep:** the app never prevents sleep. The loop's waits and deadlines use the clock; the link expiry is measured on the clock. Known edge: the analysis limit (`ANALYSIS_LIMIT`, 2 h, `Instant`) — on Windows the monotonic clock may count time asleep; a star analysed across a long sleep could trip it and end the run with an error. The app treats that error as "restart the loop once", and Task 10 tests it with a fake clock.

## Honest content, screen by screen

Rules for every screen:

- Every number has one source from this list: **local** (the app's history file, the state folder, settings, the machine), **me** (`GET /api/v1/compute/me`: account-wide), **task** (the task in hand, from the site), **report** (the finished report of a star, from the engine), **preview** (the app's own cleaned curve of a downloaded file).
- When a source is missing, the element says so in words ("—" only inside a number card, with a caption). Never a placeholder number.
- Account-wide numbers say "your account"; this computer's numbers say "this computer". `me` counts every computer of the account; the history counts only what this app saw.
- The experimental sentence is visible wherever a star or a signal is.

### Now (mockup A)

| Element | Shows | Source | When there is none |
| --- | --- | --- | --- |
| Window title, brand | `PRODUCT_NAME`, animated mark | constant | — |
| Campaign card | title of the campaign of the star shown; "Experimental. A signal here is not a planet."; "40 of 100 stars done, all volunteers" | task `campaign` → `me.campaigns[].title`, `done`, `tasks`; `task.experimental` | before any task: the first active campaign of `me`, or "No campaign is open right now." |
| Account footer | account name; computer name; "connected" / "offline" / "disconnected" | `me.account.name`, `me.device.label`; connection state from the last call | not connected: "Not connected" and a Connect button. No photo: a circle with the initial |
| Status pill | Working · Pausing after this star · Paused by you · Paused: on battery / not idle / outside hours / too warm · Waiting for a star (next ask 14:32) · Offline (trying again at …) · Computing is paused on naturae.wiki · Update needed · Not connected | loop events and rules | — |
| Step strip (new) | "TIC 149603524 · sector 12 · Downloaded → **Searching** → Checked → Sent" | `Claimed`, `Downloaded`, `Searching`, `Analysed` (= own check passed), `Sent` | hidden when nothing is in hand |
| Heading | "TIC 261136679" of the **last finished** star (D3); label "LAST SEARCHED" or "SEARCHED 2 MIN AGO" | history / `Analysed` | "No star searched yet on this computer." |
| Subtitle | "TESS sector 1 · 18,259 measurements over 27.9 days" | report `sectors[].n_points`, `baseline_days` of the sector shown | sector with `InsufficientData`: "too few good measurements to search" |
| Chart | the cleaned, binned brightness of one sector; a dotted line at the strongest signal's depth; marks at `t0 + k·P` for a periodic signal of that sector; a different mark for each single dip | preview + report | no preview kept: the numbers only, "the curve is not kept for this star". Several sectors: a small sector switcher |
| Chart legend | "Brightness of the star", and under the marks "where a 6.27-day pattern would dip" | report | no signal: no marks, caption "No repeating dip found in this sector." |
| Strongest signal card | period, depth in %, number of dips, SNR; flags in words ("odd and even dips differ: often two stars eclipsing each other"); a fold of the preview on that period | report (highest `snr` periodic signal), preview | "No repeating dip in this star." plus "2 single dips" or "The star's brightness varies by itself (every 3.1 days)" from `dips`, `variables` |
| Today | results sent today by this computer | local history | 0 is shown as 0 |
| All time | stars analysed by your account | `me.stars_analysed` | offline: this computer's count from history, captioned "this computer" |
| Agreement | `agreed / (agreed + outvoted)` in %, caption "copies matching another computer, your account"; "N waiting" | `me.results_agreed`, `results_outvoted`, `results_pending` | denominator 0: "—" and "no copy compared yet" |
| Experimental line | always | `task.experimental` / campaign | — |

During the search the period grid size can be shown truthfully ("trying 23,412 periods from 0.5 to 13.9 days"): `transit_core::bls::period_grid(baseline, &Params::default())` is pure and runs on the preview's baseline. If Task 6 finds the count differs from what the engine searches (several passes, several durations), the line says only the range.

### Simple view (mockup B, D8)

Same data as *Now*. The sentence "Now this computer is looking at TIC 261136679." uses the star in hand (it is a sentence, not a chart, so it may follow the live star); "It reads 27.9 days of brightness measured by TESS…" uses the preview of that star once downloaded, else a fixed sentence without numbers. "Earlier today" lists the last five finished stars from history: TIC, time, "nothing periodic" / "one signal · experimental" / "given back: no light curve". No per-star "copies agreed" (D21). The figure caption names the TIC, the sector and, only when the report has one, the period. "Open on naturae.wiki" opens the account page (`<base>account`), where the computer is listed; there is no per-star page before phase 4.

### Menu-bar panel (mockup C)

Status pill; "NOW SEARCHING" with the TIC in hand, or "LAST SEARCHED" with the last finished one; a small chart of the last finished star (no marks until its report, which it has by definition); three cards: today (local), all time (`me`, account), "1 of 8 cores" (stars at a time from settings / `available_parallelism`); the experimental line; Pause/Resume; "Open window". Nothing else.

### My stars

A list, newest first, from the local history: TIC, sectors, campaign title, finished time, analysis time, result in words, and what happened to it ("sent", "already sent by this computer", "given back: no 2-minute light curve", "dropped: the site no longer needed it"). A row opens the star: the chart and signal table of *Now*, if the preview was kept (last 200 stars), else numbers only. Header: "Stars this app has searched on this computer. Your account has searched N in all." (`me`). Empty: "No star yet. When this computer has searched one, it appears here."

### Signals

Every periodic signal and single dip in reports this app **sent**, newest first: TIC, sector, period (or "single dip"), depth, SNR, flags in words, date. A fixed paragraph at the top, always: "A signal is a pattern the engine flagged. It is not a planet. Most signals are eclipsing binary stars, spots, or noise of the telescope. Every campaign is experimental: nobody reviews these signals yet." Below it, from `me.signals`: "Signals of your account that a trusted computer recomputed and confirmed: N. They are still not planets: they wait for people to review them (not before phase 4)." Empty: "No signal so far. Most stars have none."

### This computer

| Group | Content | Source |
| --- | --- | --- |
| Work | stars at a time (1 … `min(half cores, 4)`), "this computer has 8 cores"; Pause / Resume | settings, `available_parallelism`, D13 |
| When to work | pause on battery; pause when warm (macOS); only when idle for N minutes; only between HH:MM and HH:MM | settings (Task 10) |
| Start at login | a switch | OS state, read back (Task 14) |
| Network | rate cap (Mbit/s); daily cap (MB); downloaded today | settings, history |
| Appearance | follow the system / night / day; layout: Observatory / Simple | settings |
| Account | account name, computer name, "Disconnect this computer" (asks; says how many results are still waiting; uses `link::unlink`) | `me`, state folder |
| Data | the three folders with their sizes and a "Show" button; "Nothing leaves this computer except the reports, their file digests, the program's version and the platform." | `default_state_dir`, app folder |
| About | app version, engine (`transit_core::ALGORITHM`), protocol version, licence, fonts' licences | constants |

### Star names (D6)

TIC only. "π Mensae" from the mockups does not appear anywhere.

## Flows and states

### First run

1. **Welcome.** What the app does in three sentences, what it uses (one star at a time, low priority, pauses on battery, about 2 MB per star), and "Connect this computer to your naturae.wiki account". A field with the computer's name (default `api::default_label()`).
2. **Code.** `link::start` returns the user code. The window shows it large in JetBrains Mono, opens `<base>link?code=…` in the browser once (a button opens it again), says "Sign in on naturae.wiki and confirm. The code works for 10 minutes", and counts down from `expires_in`. The mark pulses while waiting.
3. **Waiting.** `link::poll_once` every `interval` seconds on a worker; `slow_down` widens it (the existing rule).
4. **Done.** "Connected as <label>." Summary of the defaults, an **unticked** "Start Naturae when I log in" (D14), and a "Start working" button. Work starts only on that click.

Errors, each with its own words and one action: denied ("The link was refused on naturae.wiki." → Try again); expired ("The code expired." → Get a new code); network ("naturae.wiki cannot be reached." → keeps trying, then Try again); `upgrade_required` (→ Update needed state); 409 `too_many_devices` ("Your account already has 10 computers. Remove one on your account page." → Open account page); 403 `not_in_test` ("This account is not in the closed test."); a token that cannot be saved (the existing `LISTED_HINT` text, in plain words); already linked (the CLI linked this computer: skip to Done).

### States after the first run

| State | How it is entered | Shown | Action |
| --- | --- | --- | --- |
| Working | loop running | step strip, last star | Pause |
| Pausing | stop set during an analysis | "Pausing after this star…" | — |
| Paused by you | stop by the user | mark animated, "Paused. Your computer is free." | Resume |
| Paused by a rule | Task 10 rules | "Paused: on battery" etc. | Resume now (until the rule changes) |
| Waiting for a star | `NoStar` | "No star to search right now. Asking again at 14:32." Last star stays | — |
| Offline | `Waiting { Network }` | "naturae.wiki cannot be reached. Trying again at 14:20. Finished work is kept." | — |
| Computing off on the site | `ComputeOff` | "Computing is paused on naturae.wiki. Your finished work is kept and sent when it is back." | — |
| Update needed | `LoopError::UpdateRequired` (the exit-code-3 case) | "naturae.wiki needs a newer version of Naturae (it asks for engine X; this one has Y). Nothing is lost: finished results were sent first." | Get the new version (opens the download page) |
| Disconnected by the site | `LoopError::Disconnected` (401) | "This computer is no longer connected to your account." | Connect again (deletes the local token first, as `unlink --local`) |
| Not in test / blocked | 403 | the site's reason in words | Open account page |
| Busy | `LoopError::Busy` (lock held) | "The command-line program is working in this folder. Stop it to work from here." | Try again |
| Error | anything else | the error's text, the folder of the log | Try again; Show log |

## Background, menu bar, tray

- The app is an `iced::daemon`. It starts with no window when launched at login, and opens the main window otherwise. Closing the main window keeps the work going; the first time, a one-line notice says "Naturae keeps working in the menu bar. Quit from there." Quit is in the tray menu, the panel, the app menu (⌘Q on macOS) and on Windows Alt+F4 only closes the window.
- **macOS:** a status item (tray-icon) created on the main thread after the event loop has started (tray-icon's rule; Task 11 finds the right moment in iced's start-up, e.g. the first `window` or `system` task). Left click toggles the panel (mockup C): an undecorated, always-on-top iced window (`decorations: false`, `level: AlwaysOnTop`, `transparent: true`) placed under the icon, closed when it loses focus. Right click: a native menu (Pause/Resume, Open window, Quit). The Dock icon shows while the main window is open and hides when it closes (activation policy "accessory"; needs a few lines of `objc2`). If winit does not pass the "reopen" event, a Dock icon that does nothing on click must not stay visible: another reason to hide it.
- **Windows:** a tray icon, left click opens the panel above the taskbar near the icon, right click the native menu.
- **Linux:** KSNI tray (D23). Wayland does not let a program place its own windows, so on Wayland a tray click opens the main window instead of the panel. No tray host: see D23.
- **One instance:** a lock file in the app folder plus a local channel (a Unix socket with mode 0600 in the app folder; a named pipe on Windows restricted to the current user). A second launch sends `show` and exits. The channel accepts exactly that word; anything else is ignored. On macOS LaunchServices already sends a second launch to the running app; the channel is for Windows, Linux and the command `open -n`.
- The tray icon changes with the state (D19): slow pulse while working (at most 4 frames a second), still when paused, a small badge for "update needed" and "disconnected".

## Themes and accessibility

- **One token table.** `style.rs` keeps the two palettes (`NIGHT`, `DAY`) as today; every colour in a view comes from `Tokens`. Mode: follow the system (`system::theme` and `theme_changes`, already in the prototype), or a manual choice saved in settings.
- **Contrast.** A unit test computes WCAG contrast for every text-token / background pair the views use. Today `DAY.faint` (#8a8178) on `DAY.bg` is 3.49:1, below the 4.5:1 for small text (it is used for times and axis labels), and the green live dot on the day background is 1.68:1 (below 3:1 for a non-text marker). Task 12 darkens `faint` in the day palette and never lets a colour carry meaning alone (the dot always comes with the word).
- **Fonts.** Newsreader 16 pt, Hanken Grotesk Regular and Medium, JetBrains Mono, bundled with their OFL texts, as today. Mockup B's italic needs Newsreader Italic, added only with Task 15. iced cannot set variable-font axes (noted in `style.rs`); one static cut per face.
- **Keyboard.** iced 0.14 gives text inputs focus and has focus operations, but the docs show no built-in Tab order across buttons. The app adds: ⌘/Ctrl+1…4 for the four screens, Space for Pause/Resume, ⌘/Ctrl+, for *This computer*, Esc closes the panel, and a simple focus ring of its own for the few actions of each screen (Tab / Shift+Tab, Enter). Tested with the simulator.
- **Reduce Motion.** iced does not expose it. The app reads it: macOS `NSWorkspace.accessibilityDisplayShouldReduceMotion`, Windows `SPI_GETCLIENTAREAANIMATION`, GNOME `org.gnome.desktop.interface enable-animations`; plus a switch in settings. Effect: D19.
- **Screen readers.** Not possible in the window with upstream iced 0.14 (D20). What works: the native tray/menu-bar menu (its first item is the status line), native notifications for state changes that need the person (update needed, disconnected), the window title (it carries the status: "Naturae — Working"), and the command line.
- **Text size.** iced follows the display's scale factor, not the system's text size. A "Larger text" switch (scale 1.25) in *Appearance*.

## Resource use and trust

- **CPU.** One star at a time by default (D13); analysis threads at background priority, set by a `Hooks::thread_start` callback that the loop passes to rayon's `start_handler`: macOS `pthread_set_qos_class_self_np(QOS_CLASS_BACKGROUND)`, Linux `setpriority(PRIO_PROCESS, gettid(), 19)`, Windows `SetThreadPriority(THREAD_PRIORITY_IDLE)`. The loop thread itself sleeps most of the time. The UI redraws only when something changes, plus the mark's animation at 30 frames a second while the window is visible (none when hidden or minimised; the prototype already uses a 33 ms tick).
- **Heat and battery.** Pause on battery and on thermal pressure (D17). No sleep prevention, ever (no power assertion, no wake lock).
- **Network.** Only `https://naturae.wiki/` (or the loopback server in the e2e build) and `https://stpubdata.s3.amazonaws.com/` (loopback bucket in e2e), through the existing client code (no redirects, size caps). Rate cap and daily cap (D18). The browser is opened only on `<base>link…` and `<base>account` and the download page, built from the compiled base address.
- **What is stored, where.** State folder (the loop's, unchanged); app folder: `settings.json`, `history.jsonl` (bounded: summaries of the last 10 000 stars, previews of the last 200, about 5 MB at most), `app.log` (the event lines, rotated at 1 MB, never a token: events carry none); the token in the keychain (or a token file in the e2e/demo build). *This computer* lists them with sizes.
- **No telemetry.** The app sends only what the protocol defines (and the `User-Agent` with version, engine and platform). No crash reporter, no analytics, no update check (D16), no font or image from the network. `ClientInfo.client` becomes `"naturae-desktop <version>"` for the app (`"naturae-transits <version>"` for the command line, unchanged): the site and the runbook can tell them apart; the product name is not in it (D9).
- **Keychain safety.** Unit tests of `naturae-client` use the in-memory `fake::MemoryStore` (exists); `Keychain`'s methods panic under `cfg(test)` so a stray use fails loudly; the app takes a `Box<dyn TokenStore>` and its tests pass a fake; e2e and demo builds use the service `wiki.naturae.compute.e2e` and a `--token-file`. A test in each crate asserts that with feature `e2e` the service name ends in `.e2e`. On macOS a keychain item created by the command line may ask once before the app can read it (different code signature); unsigned rebuilds may ask again each time: developers use a token file.

## Packaging and updates

| Item | Can be built and tested here, now, without any account | Waits for the owner |
| --- | --- | --- |
| macOS `.app` and `.dmg` (cargo-packager), `Info.plist` with bundle id `wiki.naturae.desktop`, version, minimum macOS, `NSHighResolutionCapable` | yes; ad-hoc signature (`codesign -s -`) so it runs on this Mac | Developer ID signature, hardened runtime check by Apple, notarisation and stapling (D11) |
| Icon: `.icns` from the brand mark SVG (render with `resvg`, pack with `iconutil`); menu-bar template images 1x/2x; Windows `.ico`; Linux PNGs | yes | the owner approves the drawing |
| Windows NSIS installer, per-user, no admin rights; tray; HKCU start at login | config and a build script here; the build and a test run need a Windows machine | code signing certificate or a cloud signing service; SmartScreen reputation |
| Linux AppImage and `.deb` | config here; build and run on a Linux machine or container | nothing to sign; optional detached signature |
| "Update needed" notice | yes (Task 5/7) | the download page (D12) |
| Signed self-update | no | after D11 and a signing key the owner keeps offline |

The command line stays a separate download for headless machines; the app bundle does not include it in phase 3 (one binary per job, smaller review).

## Testing

- **Library (`naturae-client`).** Every test that exists today moves with its module. New: the line table (each event's `line()` equals today's literal, Task 2); event order for a full star against the in-process stub coordinator (`Claimed → Downloading → Downloaded → Searching → Analysed → Sent`); `Stopping` during an analysis uncounts the attempt; typed errors for 401, 403, 409 and 426; `link::start` / `poll_once` against the HTTP stub.
- **App logic.** The model (`model.rs`) is a plain struct updated by events and clock ticks; tests feed it event sequences, including ones **recorded from the end-to-end run** (Task 4 writes `crates/naturae-app/tests/fixtures/events/*.jsonl`), and check each element of the "Honest content" tables: what is shown and what is shown when the source is missing. The scheduler (Task 10) is tested with a fake clock, fake battery and fake idle time.
- **Screenshots.** `naturae-app --screenshot OUT.png --fixture <name> --theme night|day [--scale 1|2] [--headless]`. A fixture is a JSON file under `crates/naturae-app/tests/fixtures/screens/` holding the model (no clock, no network). `--headless` renders through iced_test, the same function the golden tests call (`render_fixture(fixture, theme, scale) -> Rgba`). Stability: fonts bundled; window size fixed (1180×760, panel 360×420); the animation clock frozen (`AnimClock::Fixed(0.35)`); the system theme ignored; `now` fixed inside the fixture; goldens compared exactly on the reference platform only (D22); a missing golden **fails** (the wrapper refuses iced_test's create-on-missing unless `NATURAE_UPDATE_GOLDEN=1`). States with a golden, each in night and day: not connected, code shown, working (no report yet), working (last star with a signal), waiting for a star, paused by you, paused on battery, offline, computing off, update needed, disconnected, busy; My stars (empty, full); Signals (empty, full); This computer; panel (working, paused); simple view (working).
- **End to end.** `tools/e2e/run.sh` keeps its scenarios. New ignored tests in `crates/naturae-transits/tests/e2e.rs`: `e2e_library_drives_the_loop` (the loop run in-process through `naturae-client` with an event recorder against the real local site: the event order, and the report digest equal to the one the command-line process sends for the same star), and `e2e_app_world` (Task 4: sets up a site, a bucket, a linked token file and a campaign, prints the app command line, and waits until the app exits). The app itself is not driven by the harness; its logic is covered by the replayed events.
- **Only the owner.** Install the `.dmg` on a clean user account; the menu bar on a notched MacBook (icon hidden behind the notch?); light and dark switching live; battery unplugging; sleep for an hour and wake; Reduce Motion and Larger Text; VoiceOver (to confirm D20's wording); the keychain prompt when the command line linked first; Windows and Linux runs on real machines; reading every number of one hour of work back to its source.

## Files

```
Cargo.toml                                 members += crates/naturae-client
crates/naturae-client/
  Cargo.toml  README.md
  src/lib.rs        pub mod api, token, link, work, fetch, mast, events
  src/api.rs  src/token.rs  src/link.rs  src/work.rs  src/fetch.rs  src/mast.rs  src/NOTES.md   (moved)
  src/events.rs     Event, TaskBrief, WaitReason, LoopError, line()
  tests/support/http_stub.rs                (moved; naturae-transits keeps a path to it)
crates/naturae-transits/
  Cargo.toml        depends on naturae-client; features forwarded
  src/main.rs       uses naturae_client::*; observer prints lines
  src/run.rs  src/validate.rs  src/campaign.rs   (stay)
  tests/e2e.rs      + e2e_library_drives_the_loop, e2e_app_world
  tests/support/e2e_harness.rs   + World::app_command()
crates/naturae-app/
  Cargo.toml        naturae-client, iced (+ daemon), iced_test (dev), tray-icon, features keychain/e2e
  Packager.toml
  src/main.rs       arguments, daemon set-up
  src/brand.rs      PRODUCT_NAME, PRODUCT_SHORT, BUNDLE_ID, CLIENT_NAME
  src/text.rs       every sentence the person reads
  src/app.rs        App, Message, update, subscriptions, windows
  src/model.rs      Model, Connection, Status, Shown (last finished star), Counts
  src/runner.rs     loop thread, Control, me thread, event stream
  src/preview.rs    clean + bin a sector for display; fold
  src/report_view.rs  strongest signal, flags in words, marks
  src/history.rs    history.jsonl read/write, bounds
  src/settings.rs   settings.json, defaults, validation
  src/rules.rs      battery, thermal, idle, time window → pause reasons
  src/platform/{mod.rs,macos.rs,windows.rs,linux.rs}   priority, battery, idle, reduce motion, dock policy
  src/tray.rs       tray icon, menu, panel placement
  src/instance.rs   single instance and the `show` channel
  src/login.rs      start at login
  src/screens/{now.rs,simple.rs,stars.rs,signals.rs,computer.rs,first_run.rs,panel.rs}
  src/chart.rs  src/style.rs  src/view.rs        (prototype files, reshaped)
  tests/fixtures/events/*.jsonl  tests/fixtures/screens/*.json  tests/golden/*.png
  tests/model.rs  tests/screens.rs
tools/e2e/app-demo.sh                      start the demo world and the app (Task 4)
tools/package/macos.sh  tools/package/icon.sh  tools/package/windows.ps1  tools/package/linux.sh
docs/desktop-app.md                        how to run, build and package the app (Task 16)
```

## Interfaces

| Item | Produced by | Used by |
| --- | --- | --- |
| `naturae_client::{api, token, link, work, fetch, mast}` (same public items as today) | 1 | 2–11 |
| `events::{Event, TaskBrief, WaitReason, ReceiptKind, LoopError}`, `Event::line()` | 2 | 4–11 |
| `work::Hooks { observer, thread_start, .. }`, `work::run_with` | 2 | 5, 9 |
| `api::ClientName { name: &'static str, version: &'static str }`, `api::set_client_name` | 2 | 5 |
| `link::{start, Pending, Pending::poll_once, PollOutcome}` | 3 | 7 |
| `World::app_command()`, `tools/e2e/app-demo.sh`, recorded event fixtures | 4 | 5–8, 13 |
| `model::{Model, Status, Shown}`, `runner::{Control, spawn_loop, spawn_me}` | 5 | 6–15 |
| `preview::{Preview, preview_of, fold}`, `report_view::{Strongest, describe_flags}` | 6 | 8, 13, 15 |
| `history::{History, Record}` | 8 | 13, 15 |
| `settings::{Settings, Rules}` | 9 | 10, 11, 12, 14 |
| `rules::{PauseReason, evaluate}` | 10 | 11 |
| `render_fixture`, golden wrapper | 13 | 15, 16 |

## Agents

| Task | Level | Why (one line) |
| --- | --- | --- |
| 1 Library crate | medium | a move, but feature forwarding decides which keychain service an e2e build uses |
| 2 Events and typed errors | medium | mechanical per line, but the 43 `say` calls of `work.rs` must print byte-identical lines and the hook must not change the loop's order |
| 3 Linking as steps | medium | splits one function in two; the existing tests name every case |
| 4 Demo world and recorded events | medium | reuses the harness; one new in-process scenario |
| 5 App skeleton, loop thread, Now screen real | medium | threads and channels with a known shape; the first slice |
| 6 Preview and the report on screen | medium | display maths over known types; honesty rules spelled out |
| 7 First run in the window | medium | a state machine over Task 3's steps; error list given |
| 8 History, My stars, Signals | medium | a bounded file and two lists |
| 9 This computer, settings, priority | medium | settings file and three small platform calls |
| 10 Rules: battery, warmth, idle, hours | high | three platforms' power and idle APIs, sleep and wake, a scheduler whose mistakes heat laptops or stop work silently |
| 11 Background, tray, panel, one instance | high | event-loop ownership on three platforms, macOS main-thread rules, Wayland limits, a local channel that must not become an attack surface |
| 12 Themes, contrast, keyboard, motion | medium | token audit and shortcuts; rules given |
| 13 Screenshot goldens | medium | fixtures and a frozen clock; stability rules given |
| 14 Start at login | light | one crate or three small platform calls; the HKLM trap named |
| 15 Simple view (if D8) | medium | a second view over the same model |
| 16 macOS bundle, icon, local signature | medium | packaging config, icon pipeline, ad-hoc signing |
| 17 Windows and Linux packages | light | configuration; run by the owner on those machines |
| 18 Engine progress hook (optional) | medium | a callback with a digest-equality guard; coordinate with the engine line |
| 19 Security and privacy review | high | adversarial reading of the token, the folders, the local channel and every URL opened |
| 20 `/observatory` page draft (site worktree) | medium | one page in the site's patterns, no deploy |
| 21 Signing and notarisation with the owner | light | the owner acts; the agent writes the commands and checks |
| Reviews of 1–9, 12–18, 20, 21 | medium | |
| Reviews of 10, 11, 19 and the final one | high | |

If an agent at a level fails a task, the next attempt goes one level up and the report says why.

## Order and parallelism

Each step ends with something the owner can open.

1. **Task 1** (nothing visible changes: the owner runs the command line as before).
2. **Tasks 2 and 3** in parallel (2 touches `work.rs`, `api.rs`, `events.rs`, `main.rs`; 3 touches `link.rs` only). Then the owner runs `tools/e2e/run.sh` once.
3. **Task 4** (needs 2). The owner can run `tools/e2e/app-demo.sh` and see the command line work against a local site.
4. **Task 5** (needs 2, 4, and the other agent's commit in `naturae-app`). **First real look:** the Now screen, driven by the real loop, against the local site.
5. **Tasks 6, 7, 9, 12** in parallel (separate files under `screens/` and `src/`, created empty by Task 5). Then **8** (needs 6), **10** (needs 9), **11** (needs 5, 9), **13** (needs 6, 12), in parallel.
6. **Tasks 14, 15, 16** in parallel (14 needs 9; 15 needs 6, 8, 13; 16 needs 5). The owner installs the `.dmg` on this Mac.
7. **Task 17** and **Task 20** whenever the owner wants (no dependency inside this repository beyond 16 for 17). **Task 18** any time after 2, only if the owner asks.
8. **Task 19**, then the final review, then **Task 21** after D11.

---

### Task 1: The library crate `naturae-client`

**Files:** `Cargo.toml`, `crates/naturae-client/**` (new), `crates/naturae-transits/{Cargo.toml,src/main.rs,src/campaign.rs,src/run.rs,src/validate.rs}`, `crates/naturae-transits/tests/*` (imports only).

**Depends on:** nothing. Does not touch `naturae-app`.

**Produces:** a library with the modules `api`, `token`, `link`, `work`, `fetch`, `mast` moved by `git mv`, their public items unchanged, their unit tests unchanged. `NOTES.md` moves with `work.rs`. `http_stub.rs` moves to `crates/naturae-client/tests/support/` and both crates include it by `#[path]`. `main.rs` replaces `mod api;` etc. with `use naturae_client::{…}`.

Features: `naturae-client` has `default = ["keychain"]`, `keychain = ["dep:keyring"]`, `e2e = []`, with the same `cfg` lines as today. `naturae-transits` keeps its own `keychain` and `e2e` features and forwards them: `keychain = ["naturae-client/keychain"]`, `e2e = ["naturae-client/e2e"]`, and depends on `naturae-client` with `default-features = false`.

- [ ] **Step 1:** Write first, in `crates/naturae-client/src/token.rs`: `e2e_service_follows_the_feature` (with feature `e2e` the service is `wiki.naturae.compute.e2e`, without it `wiki.naturae.compute`) and, in `crates/naturae-transits/tests/release_build.rs`, `cli_e2e_build_uses_the_e2e_service` (build the CLI with `--features e2e`, run a hidden check or read `naturae_client::token::service_name()` through a test-only `pub fn`, assert `.e2e`). This is the trap of the move: a forgotten forward makes an e2e build read the real keychain.
- [ ] **Step 2:** Under `cfg(test)`, `Keychain`'s `load`, `save`, `delete` panic with "tests must not touch the OS keychain"; run the whole suite to prove nothing used it.
- [ ] **Step 3:** Move the files, fix imports. `cargo test --workspace`, `cargo test -p naturae-transits --features e2e --test e2e --no-run`, `cargo build -p naturae-transits --no-default-features`, clippy, fmt.
- [ ] **Step 4:** Compare `naturae-transits --help` and every subcommand's `--help` before and after (saved to a temp folder): identical. Commit `refactor: move the volunteer client into the naturae-client library`.

**Pass:** the steps above; "What must not change" 1–6 (the owner runs `tools/e2e/run.sh`); `cargo tree -p naturae-client` shows no `clap`.

### Task 2: Events instead of printed lines; typed errors; the client's name

**Files:** `crates/naturae-client/src/{events.rs,work.rs,api.rs,lib.rs}`, `crates/naturae-transits/src/main.rs`.

**Depends on:** 1.

**Produces:**

```rust
// events.rs
pub enum Event { Recovered { held: usize, waiting: usize, lost_claim: bool },
                 Claimed { id: Uuid, tic: u64, task: TaskBrief },
                 NoStar { retry_in: Duration, ending: bool },
                 Downloading { id: Uuid, tic: u64, sectors: Vec<u16> },
                 Downloaded { id: Uuid, tic: u64, files: Vec<(u16, Arc<[u8]>)>, bytes: u64, missing: Vec<u16> },
                 Searching { id: Uuid, tic: u64, attempt: u32 },
                 Analysed { id: Uuid, tic: u64, wall_seconds: f64, signals: usize, report: Arc<str>, experimental: bool },
                 Sent { id: Uuid, tic: u64, status: ReceiptKind },
                 GaveBack { id: Uuid, tic: u64, reason: ReleaseReason, why: String },
                 Dropped { id: Uuid, tic: Option<u64>, why: String },
                 Waiting { why: WaitReason, seconds: u64 },
                 ComputeOff, ComputeBack,
                 Stopping { after_current: bool },
                 Note(String) }
impl Event { pub fn line(&self) -> Option<String> }     // None for the silent ones (Downloading, Searching)
pub struct TaskBrief { pub campaign: String, pub sectors: Vec<u16>, pub deadline: OffsetDateTime,
                       pub experimental: bool, pub role: Role }
pub enum WaitReason { Network, Server(u16), RateLimited, Unknown }
pub enum ReceiptKind { Accepted, Duplicate }
#[derive(thiserror::Error)] pub enum LoopError { UpdateRequired(String), Disconnected, NotInTest, Blocked,
                       TooManyDevices, Busy, Other(anyhow::Error) }   // Display = today's text

// work.rs
pub struct Hooks<'a> { /* existing fields */ pub observer: &'a dyn Fn(&Event),
                       pub thread_start: Option<Arc<dyn Fn() + Send + Sync>> }
// api.rs
pub struct ClientName { pub name: &'static str, pub version: &'static str }
pub fn set_client_name(n: ClientName)       // once, before any request; default naturae-transits + its version
```

`Loaded.data` becomes `Arc<[u8]>` (the engine still receives `&[u8]`). `run()` keeps its signature and uses the printing observer. `Lock::acquire`'s "another `naturae-transits work` is running" becomes `LoopError::Busy` with the same text.

- [ ] **Step 1:** Mechanical pass: `say(x)` becomes `self.tell(Event::Note(x))`; the CLI observer prints `line()`. All tests and the e2e build pass. Commit.
- [ ] **Step 2:** Write `events::tests::lines_are_unchanged` first: one row per typed event, with today's literal copied from the current `say` calls (including the `plural` and `minutes` forms and both experimental suffixes). Then turn each matching `Note` into its typed event. `Downloading` and `Searching` are new and silent.
- [ ] **Step 3:** Tests in `work.rs` with the existing stub coordinator and a recording observer: `events_of_one_star_in_order`; `stop_during_analysis_says_stopping_and_uncounts`; `no_star_event_carries_the_wait`; `compute_off_and_back`; `network_failure_is_waiting_network`; `downloaded_event_holds_the_hashed_bytes` (the bytes' SHA-256 equals the file digest in the result); `thread_start_runs_on_each_pool_thread` (counts calls = `jobs`).
- [ ] **Step 4:** `api.rs`: `client_name_defaults_to_the_command_line` (the existing user-agent test stays as it is) and `client_name_can_be_set_once`. Typed errors: `user_error` keeps its text; a new `classify_stop(&ApiError) -> LoopError` with one test per variant (401, 403 blocked, 403 not_in_test, 409 too_many_devices, 409 engine_mismatch, 426).
- [ ] **Step 5:** Commit `feat(client): the work loop reports typed events`.

**Pass:** the tests above; "What must not change" 1–6; e2e run by the owner.

### Task 3: Linking as steps

**Files:** `crates/naturae-client/src/link.rs`.

**Depends on:** 1. In parallel with 2.

**Produces:**

```rust
pub struct Pending { pub user_code: String, pub page: String /* <base>link */, pub page_with_code: String,
                     expires_at: Instant, interval: u32, device_code: Secret, slot: Slot, scope: Scope, label: String }
pub enum PollOutcome { Waiting { next_in: Duration }, Linked { label: String }, Refused, Expired }
pub fn start(api: &dyn Coordinator, base: &str, store: &dyn TokenStore, slot: Slot, label: &str) -> Result<Pending>
impl Pending { pub fn poll_once(&mut self, api: &dyn Coordinator, store: &dyn TokenStore, now: Instant) -> Result<PollOutcome>
               pub fn expires_in(&self, now: Instant) -> Duration }
```

`link()` (the command) is rewritten on top of these and keeps its output. `device_code` is held as a `Secret` (redacted `Debug`).

- [ ] **Step 1:** The existing tests stay and must pass unchanged. Add first: `start_validates_like_link` (foreign verification URI, bad user code, zero expiry, already linked), `poll_once_pending_then_linked`, `poll_once_slow_down_widens`, `poll_once_after_expiry_is_expired_without_a_request`, `poll_once_failures_tolerated_then_error` (same count as today), `pending_debug_hides_the_device_code`.
- [ ] **Step 2:** Implement. Commit `refactor(client): linking in two steps for the window`.

**Pass:** all `link.rs` tests; `e2e_link_by_code` (owner's e2e run).

### Task 4: The demo world and recorded events

**Files:** `crates/naturae-transits/tests/{e2e.rs,support/e2e_harness.rs}`, `tools/e2e/{app-demo.sh,README.md}`, `crates/naturae-app/tests/fixtures/events/` (written by the test).

**Depends on:** 2.

**Produces:** `e2e_library_drives_the_loop` (ignored): a world with one campaign (pi Mensae and two quiet stars), a linked token file, `naturae_client::work::run_with` in the test process with a recording observer and `--no-wait` settings; asserts the event order for each star, that `Analysed.report`'s SHA-256 equals what the site stored, and writes the events (bytes replaced by their SHA-256, report kept) to `crates/naturae-app/tests/fixtures/events/three-stars.jsonl` when `E2E_WRITE_FIXTURES=1`. `e2e_app_world` (ignored): builds the same world, prints the command to start the app (`naturae-app --server … --bucket … --token-file … --state-dir …`), and waits for a file `stop` in its temp folder or Ctrl-C. `tools/e2e/app-demo.sh <site>`: the `run.sh` preamble (build site, database, cleanup), builds `naturae-app --features e2e`, runs `e2e_app_world` and starts the app with the printed command.

- [ ] **Step 1:** Write the two tests; run `tools/e2e/run.sh <site> e2e_library_drives_the_loop`.
- [ ] **Step 2:** Write `app-demo.sh` (until Task 5 lands it starts `naturae-transits work` instead of the app, so the script is testable now). Commit `test(e2e): the loop in process, and a demo world for the app`.

**Pass:** both scenarios pass; the fixture file exists and holds no token; the demo script leaves no database or process behind (checked as `run.sh` is).

### Task 5: App skeleton, the loop thread, the Now screen made real

**Files:** `crates/naturae-app/**` (reshape the prototype: `main.rs` arguments, `app.rs`, `model.rs`, `runner.rs`, `brand.rs`, `text.rs`, `screens/now.rs`; empty `screens/{stars,signals,computer,first_run,panel,simple}.rs` with a doc comment), `crates/naturae-app/Cargo.toml`.

**Depends on:** 2, 4, and the other agent's commit in `naturae-app`.

**Produces:** an `iced::daemon` that opens the main window; `runner::spawn_loop(settings, store, server, bucket) -> Control` running `work::run_with` on a thread with the observer feeding a channel; `runner::spawn_me`; `Model` updated by `Message::Event`; the Now screen per the table, except the chart and the strongest-signal card (Task 6), which show their "none" text; the status pill and step strip; Pause/Resume/Quit as in "Pause, quit, sleep". Arguments: `--server`, `--bucket`, `--token-file`, `--state-dir` (only with feature `e2e`, as in the CLI), `--screenshot`, `--fixture`, `--theme`. `set_client_name(ClientName { name: "naturae-desktop", .. })`. The data module's invented numbers (`PERIOD_DAYS`, `FIRST_DIP_DAYS`, the 12 / 348 / 100 % cards) are deleted. Without a token: a plain "Not connected" screen (Task 7 makes it a flow).

- [ ] **Step 1:** `tests/model.rs` first: replay `three-stars.jsonl` and assert, after each event, the status, the step strip, today's count, and that the heading shows the last **finished** star (D3); `waiting_for_a_star_keeps_the_last_star`; `update_required_is_a_state`; `disconnected_is_a_state`; `busy_is_a_state`; `all_time_falls_back_to_this_computer_when_offline` (caption changes); `agreement_is_dash_without_comparisons`.
- [ ] **Step 2:** `runner` tests with the stub coordinator from `naturae-client` (dev-dependency on its test support via `#[path]`): `pause_then_resume_runs_twice_and_keeps_the_work`; `quit_waits_at_most_two_seconds`.
- [ ] **Step 3:** Implement; `app-demo.sh` now starts the app. Commit `feat(app): the real loop drives the Now screen`.

**Pass:** tests; clippy; the owner runs `tools/e2e/app-demo.sh <site>`, sees the pill change, the TIC and the counts, presses Pause and Resume, quits, starts again and sees the work resumed.

### Task 6: The star on screen: preview, marks and the strongest signal

**Files:** `crates/naturae-app/src/{preview.rs,report_view.rs,chart.rs,screens/now.rs}`.

**Depends on:** 5.

**Produces:** `preview_of(bytes) -> Result<Preview>` (clean with `Params::default()`, bin to 360 points, keep `n_points`, `span_days`, `t0`); `fold(preview, period, t0) -> Vec<(f32,f32)>`; `Strongest::from(&Report) -> Option<Strongest>`; `describe_flags(&[Flag]) -> Vec<&'static str>` (words for `OddEvenMismatch`, `SecondaryEclipse`, `VShaped`, `TooDeep`, `NearGaps`, `FewTransits`, `PhaseLocked`); marks for periodic signals of the sector shown and for single dips; the sector switcher; the grid line (D2); no scan line (D4).

- [ ] **Step 1:** Tests first: `preview_counts_equal_the_report` (pi Men fixture: `n_points` and `baseline_days` of the preview equal the report's sector summary; if they differ, the screen uses the report's and the test documents why); `no_marks_before_the_report` (model with `Downloaded` only); `marks_only_for_the_sector_shown`; `strongest_is_highest_snr`; `no_periodic_says_so_with_dip_and_variable_counts`; `every_flag_has_words`; `grid_line_matches_bls_period_grid_or_shows_range_only`.
- [ ] **Step 2:** Implement; preview computed off the UI thread (`Task::perform`). Commit `feat(app): the light curve and the result, only once they exist`.

**Pass:** tests; in the demo, pi Mensae shows its marks and card only after "Checked".

### Task 7: First run and connection in the window

**Files:** `crates/naturae-app/src/screens/first_run.rs`, `app.rs`, `text.rs`.

**Depends on:** 3, 5.

**Produces:** the flow and error list of "First run", polling on a worker with `Pending::poll_once`, the countdown, the browser opened once (`link::open_in_browser` on `page_with_code`), the unticked login box (wired in Task 14), "Start working". Also "Connect again" from the Disconnected state.

- [ ] **Step 1:** Tests with the HTTP stub: `code_then_linked_then_start`; `expired_offers_a_new_code`; `denied_says_refused`; `too_many_devices_points_to_account_page`; `already_linked_skips_to_done`; `work_does_not_start_before_the_click`.
- [ ] **Step 2:** Implement. Commit `feat(app): connect this computer with a short code`.

**Pass:** tests; the owner links the demo app with the real device-code flow against the local site (the harness approves by SQL, as `e2e_link_by_code` does: `app-demo.sh --link-by-code`).

### Task 8: History, My stars, Signals

**Files:** `crates/naturae-app/src/{history.rs,screens/stars.rs,screens/signals.rs}`.

**Depends on:** 6.

**Produces:** `history.jsonl` in the app folder: one record per assignment (`id, tic, campaign, sectors, claimed_at, analysed_at, sent_at, wall_seconds, outcome, signals: [{kind, sector, period_days, depth, snr, flags}], preview: Option<…>`), appended on `Analysed`, `Sent`, `GaveBack`, `Dropped`; bounds (10 000 records, 200 previews, compaction on start); the two screens per "Honest content".

- [ ] **Step 1:** Tests first: `history_bounds_hold`; `corrupt_line_is_skipped_not_fatal`; `history_never_written_inside_the_state_folder`; `signals_list_only_sent_reports`; `signals_screen_always_has_the_paragraph`; `my_stars_empty_text`.
- [ ] **Step 2:** Implement. Commit `feat(app): my stars and signals from this computer's history`.

**Pass:** tests; demo shows the three stars and pi Mensae's signal with the paragraph.

### Task 9: This computer, settings and analysis priority

**Files:** `crates/naturae-app/src/{settings.rs,screens/computer.rs,platform/*}`.

**Depends on:** 5.

**Produces:** `settings.json` (versioned; unknown fields kept; invalid values replaced by defaults with a note in the log); the screen per the table except rules (Task 10) and login (Task 14); `thread_start` setting background priority per platform; stars at a time limited to `min(half cores, 4)`; Disconnect via `link::unlink` after stopping the loop; folder sizes; daily download cap enforced by not starting a new claim when today's bytes exceed it (a pause reason "daily download limit reached", from history).

- [ ] **Step 1:** Tests first: `defaults_match_d13_d17_d18`; `jobs_clamped_to_half_cores_and_four`; `changing_jobs_restarts_the_loop`; `daily_cap_pauses_and_resumes_after_midnight` (fake clock); `disconnect_stops_then_unlinks_and_reports_waiting_results`; on macOS and Linux, `background_priority_is_set` (read the thread's QoS / nice value back).
- [ ] **Step 2:** Implement. Commit `feat(app): this computer, its settings and a quiet analysis`.

**Pass:** tests; in the demo, Activity Monitor (macOS) shows the analysis threads as background.

### Task 10: Rules — battery, warmth, idle, hours

**Files:** `crates/naturae-app/src/{rules.rs,platform/*}`.

**Depends on:** 9.

**Produces:** `rules::evaluate(&Settings, &Machine, now) -> Option<PauseReason>` (pure), and `Machine` readers: on battery (macOS IOKit power sources, Windows `GetSystemPowerStatus`, Linux `/sys/class/power_supply`), thermal state (macOS `NSProcessInfo.thermalState`; others: unknown), idle seconds (macOS `HIDIdleTime`, Windows `GetLastInputInfo`, Linux X11 or the D-Bus idle monitor; Wayland without one: unknown, and the "only when idle" switch says it cannot work here). Checked every 30 s and on power-change notifications where cheap. A rule pause uses the same stop flag as the user's pause. After wake from sleep the rules run before any claim.

- [ ] **Step 1:** Tests first (fake `Machine`, fake clock): each rule alone; rules together (first reason wins in a fixed order); a time window across midnight; unknown readings never pause and are shown as unknown; user's Resume overrides a rule until that rule's state changes; `analysis_limit_after_sleep_restarts_once`.
- [ ] **Step 2:** Implement per platform; each reader has a manual check listed in its doc comment. Commit `feat(app): pause on battery, warmth, use and hours`.

**Pass:** tests; owner unplugs the Mac in the demo and sees "Paused: on battery" within 30 s and resume on plugging in.

### Task 11: Background, menu bar and tray, panel, one instance

**Files:** `crates/naturae-app/src/{tray.rs,instance.rs,screens/panel.rs,app.rs,platform/*}`.

**Depends on:** 5, 9.

**Produces:** as in "Background, menu bar, tray": daemon life cycle; tray-icon created at the right moment (find it, write it down in `tray.rs`); panel window placement from the click rectangle (or near the cursor if the event has none), closed on unfocus; native menu; Dock policy on macOS; KSNI on Linux, Wayland fallback, no-tray fallback (D23); single instance with the `show` channel; quit paths; icon states (D19).

- [ ] **Step 1:** Check the three "not verified" items of this area (click rectangle, macOS reopen, iced start-up moment for the tray) with a throwaway example; record the answers in the task report.
- [ ] **Step 2:** Tests first: `instance_channel_accepts_only_show` (garbage, long input, `show\n` twice); `instance_socket_is_private` (mode 0600, owner only); `second_launch_shows_and_exits`; `closing_the_window_keeps_working`; `quit_from_tray_saves_and_exits`; panel `screens.rs` fixture states.
- [ ] **Step 3:** Implement. Commit `feat(app): keep working in the menu bar and the tray`.

**Pass:** tests; the owner closes the window, sees the menu-bar icon pulse, opens the panel, pauses from it, quits from the menu.

### Task 12: Themes, contrast, keyboard, motion

**Files:** `crates/naturae-app/src/{style.rs,view.rs,screens/*,platform/*}`.

**Depends on:** 5.

**Produces:** theme setting (system / night / day); the contrast test and fixed day tokens; Reduce Motion read per platform plus a switch, applied to the mark and the tray (D19); keyboard shortcuts and the app's own focus ring; Larger Text.

- [ ] **Step 1:** Tests first: `text_tokens_meet_aa` (4.5:1 small, 3:1 large and markers) for both palettes; `status_never_by_colour_alone` (every status has a word); `shortcuts_switch_screens_and_pause` (simulator); `reduce_motion_stops_movement` (the mark's frame at two times differs only in brightness).
- [ ] **Step 2:** Implement. Commit `feat(app): night and day, contrast, keyboard and reduced motion`.

**Pass:** tests; owner toggles the system appearance and Reduce Motion live.

### Task 13: Screenshot goldens

**Files:** `crates/naturae-app/{tests/screens.rs,tests/fixtures/screens/*.json,tests/golden/*.png,src/main.rs}`.

**Depends on:** 6, 12.

**Produces:** `render_fixture`, the `--fixture` and `--headless` flags, the golden wrapper (missing golden fails unless `NATURAE_UPDATE_GOLDEN=1`), fixtures and goldens for every state listed in "Testing", night and day, scale 1 (and scale 2 for Now and the panel).

- [ ] **Step 1:** Confirm which renderer iced_test uses headless; if it needs a GPU, mark the golden tests `#[ignore]` outside the reference platform and say so.
- [ ] **Step 2:** `rendering_twice_is_identical` (same fixture, two renders, same bytes) before any golden is written; then the goldens.
- [ ] **Step 3:** Commit `test(app): golden screenshots of every state`.

**Pass:** goldens pass twice in a row on the reference Mac; a changed token makes a golden fail.

### Task 14: Start at login

**Files:** `crates/naturae-app/src/login.rs`, `screens/{computer.rs,first_run.rs}`.

**Depends on:** 9.

**Produces:** enable / disable / read back; macOS LaunchAgent (auto-launch) for unsigned builds, with a note to move to `SMAppService` once signed; Windows **HKCU** only (never HKLM: auto-launch tries HKLM first, so set the user scope explicitly or write the key directly); Linux XDG autostart. Launched at login, the app starts with no window (`--background`).

- [ ] **Step 1:** Tests with a temporary home folder: `enable_then_read_back_then_disable` (macOS plist path, Linux `.desktop` path); on Windows, a test that the key is under HKCU. Implement. Commit `feat(app): start at login when asked`.

**Pass:** tests; owner logs out and in with the switch on, then off.

### Task 15: Simple view (only if D8 is yes)

**Files:** `crates/naturae-app/src/screens/simple.rs`, fonts (Newsreader Italic + OFL), fixtures and goldens.

**Depends on:** 6, 8, 13.

- [ ] **Step 1:** Fixture tests of the "Simple view" table (sentence follows the live star; numbers only when the preview exists; list from history; no per-star agreement). Goldens in both themes. Implement. Commit `feat(app): the simple view`.

**Pass:** tests; goldens.

### Task 16: macOS bundle, icon and a local signature

**Files:** `crates/naturae-app/Packager.toml`, `tools/package/{macos.sh,icon.sh}`, `crates/naturae-app/assets/icon/*`, `docs/desktop-app.md`.

**Depends on:** 5 (better after 11, so the bundle has the menu-bar icon).

**Produces:** `tools/package/macos.sh` builds release, makes the `.icns` and the menu-bar template images from the brand mark SVG (`crates/naturae-app/assets/`, as the brand-mark work leaves it), runs cargo-packager for `.app` and `.dmg`, signs ad hoc, and prints the paths. `Info.plist`: `CFBundleIdentifier = wiki.naturae.desktop`, display name from `PRODUCT_NAME`, version from the workspace. `docs/desktop-app.md`: run, demo, build, package, where files go, how to remove everything.

- [ ] **Step 1:** Test `packager_name_matches_product_name` (reads `Packager.toml`). Script run on this Mac; `codesign --verify` on the ad-hoc bundle; the bundle opens and links to the demo site. Commit `build(app): a macOS bundle and disk image built locally`.

**Pass:** the `.dmg` installs on this Mac and runs; nothing is uploaded.

### Task 17: Windows and Linux packages

**Files:** `Packager.toml` (NSIS, AppImage, `.deb` sections), `tools/package/{windows.ps1,linux.sh}`, `docs/desktop-app.md`.

**Depends on:** 16.

- [ ] **Step 1:** Configuration and scripts; per-user NSIS install with no admin rights; AppImage with the fonts inside the binary (already); `.deb` dependencies: none beyond libc and D-Bus for the keychain. A checklist in `docs/desktop-app.md` for the owner to run on each machine. Commit `build(app): Windows and Linux package configuration`.

**Pass:** the owner builds and runs both on real machines (not possible here).

### Task 18: Engine progress hook (optional, D2)

**Files:** `crates/transit-core/src/analyze.rs` (only with the engine line's agreement), `crates/naturae-client/src/work.rs`, `crates/naturae-app/src/model.rs`.

**Depends on:** 2. Only if the owner asks.

**Produces:** `pub fn analyze_observed(files: &[&[u8]], p: &Params, progress: &mut dyn FnMut(Progress)) -> Result<Report, AnalyzeError>` with `Progress { sector_index: usize, sectors: usize, step: Step }`, `Step::{Read, Clean, Search, Vet}`; `analyze(files, p)` becomes `analyze_observed(files, p, &mut |_| {})`. The callback returns nothing, reads no time, and is called at fixed points (per sector and step), so it cannot change the result. The loop's `Engine` closure forwards it as `Event::Progress` across the pool thread with a channel.

- [ ] **Step 1:** Tests first: `observed_report_equals_plain_report` (digest equality on the pi Men fixture and on a multi-sector synthetic star); `progress_sequence_is_deterministic` (two runs, same sequence); `progress_is_monotonic`. The engine's existing digest tests pass unchanged; `ALGORITHM` does not change.
- [ ] **Step 2:** Implement; the step strip shows "sector 2 of 5". Commit `feat(engine): optional progress callback that cannot change the report`.

**Pass:** tests; "What must not change" 1.

### Task 19: Security and privacy review

**Files:** read all; fixes as separate commits.

**Depends on:** 1–14.

Read adversarially: no token in an event, a log line, an error string, a screenshot fixture or a panic message; the local channel (Task 11); every URL the app opens or fetches; the app folder's permissions (`0700` / `0600` as the state folder); history and settings parsing (size caps, no path from the server); the e2e flags absent from a plain build (`e2e_plain_build_refuses_server_and_bucket` extended to the app); the keychain service per feature; Disconnect really deletes the token; nothing written inside the state folder; the `User-Agent` and `ClientInfo` carry no product name and no personal data. Report findings with severity; the owner runs `tools/e2e/run.sh` afterwards.

**Pass:** findings fixed or accepted by the owner in writing in the report.

### Task 20: The `/observatory` page, drafted on a site branch

**Files:** a **new** site worktree on a branch `feat/observatory` from the site's `main` (never the existing checkouts): a template, a route, the stats call on the page, a test.

**Depends on:** D12. Independent of this repository.

Content: what the program does; what it uses (one star at a time, about 2 MB per star, low priority, pauses on battery); what it never does (no telemetry, no other site contacted, no planet claims); "A signal is not a planet"; the screen-reader limit (D20); download buttons that are disabled until the owner releases; live counts from `/api/v1/compute/stats`. Site conventions as in the phase 2 plan. No deploy, no push.

**Pass:** the site's tests and clippy; the owner looks at the page locally.

### Task 21: Signing and notarisation, with the owner

**Depends on:** D11 and the owner's account. The agent prepares, the owner runs every command that uses his identity: Developer ID certificate in his keychain, `codesign --options runtime --timestamp`, `notarytool submit --wait`, `stapler staple`, `spctl --assess`; move login items to `SMAppService`; Windows signing with the chosen service. Nothing is published.

**Pass:** `spctl --assess --type execute` accepts the bundle on a second Mac user account.

## Checks only the owner can do

- Every "Pass" that says "the owner".
- `tools/e2e/run.sh <site>` after Tasks 1, 2, 3 and 19 (needs the local Postgres).
- One hour of the demo, reading each number back to its source with "Honest content" in hand.
- The keychain prompt when the command line linked first; a clean macOS user account; notch; sleep and wake; battery; Reduce Motion; Larger Text; VoiceOver (to word D20 honestly on the page).
- Windows and Linux machines (Task 17).
- Decisions D6, D7, D8, D10, D11, D12, D13, D14, D15, D19, D21.

## Known traps

- **The command line's sentences are a test interface.** The e2e scenarios grep exact lines; Task 2 must keep the 43 lines `work.rs` prints byte-identical.
- **Feature forwarding decides the keychain.** After the move, an `e2e` build that does not forward the feature to `naturae-client` uses the real keychain service. Task 1 starts with that test.
- **Library messages speak command-line.** `user_error`, the lock message and the link messages tell people to run `naturae-transits …`. The app must show its own words from typed errors, not these strings.
- **The client's name is compiled in.** `client_info()` uses `env!("CARGO_PKG_VERSION")` and the word `naturae-transits`; after the move the version would be the library's. Task 2 makes it settable.
- **The cache is deleted after the analysis.** The app cannot read the light curve from the state folder afterwards; it gets the bytes in the `Downloaded` event.
- **A star takes seconds; the site allows one a minute.** The screen cannot follow the star in hand (D3); "waiting for a star" is a main state, not an error.
- **No per-star outcome and account-wide counts.** `me` counts every computer of the account; `me.signals` counts only verified candidates. Labels must say which.
- **The analysis cannot be interrupted in process.** Pause and quit are "after this star"; Windows' clock may count sleep against the 2-hour limit.
- **Four live stars per computer.** More than four stars at a time can never be used, whatever the cores.
- **iced 0.14 limits.** No accessibility tree; no built-in Tab order across buttons; no Reduce Motion; no variable-font axes; tray integration must respect macOS's main-thread rule inside iced's event loop; Wayland cannot place the panel.
- **iced_test creates missing goldens and passes.** The wrapper must refuse that.
- **`auto-launch` tries HKLM first on Windows.** Per-user only.
- **macOS identity.** Keychain access, login items and notarisation follow the bundle identifier and the signature; changing either later costs every user a prompt or a broken login item. Fix the identifier now (D9) and keep the name out of it.
