# Campaign feed: stars for volunteers, all the time

Design, 2026-12-24. Nothing here is built yet, and no token is stored anywhere. The first campaign, `tess-s80-bright-1` (`campaigns/tess-s80-bright/`), is ready. The runbook (`docs/compute-runbook.md`, stage 4) has its upload steps.

## The goal

The app and the phone always have stars to search, on engine `transit-core 0.5.0`. No campaign runs out while nobody is looking. Refilling depends neither on the owner's Mac nor on any one person being awake. No credential that can close campaigns or finish tasks ever leaves the site.

## Which stars, in what order

**The recipe is the one of `tess-s80-bright-1`**, unchanged (`campaigns/tess-s80-bright/README.md`):
- stars with a 2-minute light curve in the sector, in the key order of the public bucket listing;
- left out: stars in the TOI table, and stars with `TESSMAG` missing or above 10;
- no filter on what the engine finds.

The recipe is written before each list is built, and the lists are kept in the repository with their records.

**Supply:**
- a sector has about 13,000 two-minute light curves (bucket listing on 2026-12-24: 12,998 in sector 80, 12,996 in 81, 12,988 in 100, 12,996 in 105);
- in sector 80, 200 of the first 312 candidates passed the recipe;
- so a sector gives roughly 8,000 stars, which is 40 campaigns of 200.

At that rate the feed will not run short for a long time.

**Order: sector by sector, forward from 80.** First every star of sector 80 that passes the recipe (`tess-s80-bright-2`, `-3`, and so on, continuing the same listing), then 81, 82, and so on, up to the newest sector in the bucket. After that, back from 79, skipping the reserved sectors (below). Why:
- One sector at a time keeps the results of a campaign comparable: the same pointing, the same season of scattered light, the same instrument state. A person reviewing signals sees one set of systematics at a time.
- Going forward reaches the newest sectors, whose stars are the ones most likely still observable for follow-up.
- Starting at 80 continues the list already built, so nothing is redone.

**Reserved sectors, never put in a campaign.**
- 1, 14, 27, 40, 90 and 91 are used by the validation.
- The next tests of the engine need sectors nobody has looked at. The 0.7 plan (`docs/superpowers/specs/2026-12-24-engine-0.7-false-alarms-design.md`) asks for a fresh pair of consecutive sectors.
- So 92 to 99 are reserved for future validation and stay out of the feed. The list is written in `campaigns/RESERVED` (to add) and the builder refuses those sectors.

## Size and pace

- **Batch:** 200 stars, `copies` 2, `verify_permille` 100, `deadline_hours` 48. These are the settings of the first campaign. They are small enough that the verifier can keep up, since every star with a signal reaches a person.
- **Open at a time:** at most two campaigns active. A new one starts when the stars not yet handed out, across active campaigns, fall below **100**. With two copies of each star, that leaves the volunteers about 200 copies to take while the next batch arrives.
- **Done campaigns stay open** until their last copies come back. They are closed by hand, never by the feed.

## The refill

Three ways, from safest to fastest.

### A. A queue of reviewed files, pulled by the site (recommended)

1. **Build (GitHub Actions, free on this public repository).**
   - A scheduled workflow, `campaign-queue.yml`, runs weekly and on demand.
   - It keeps at least **10 batches** (2,000 stars) ready in `campaigns/queue/`.
   - When fewer are ready, it builds the next ones with `naturae validate field` on the next stars of the listing. That is about 200 × 20 s per batch on a runner, inside the 6-hour limit.
   - It opens a pull request with the new campaign files, their `stars.csv` and their records. It uses only the workflow's own `GITHUB_TOKEN`, and no secret.
2. **Review.** A person merges the pull request. Each file is plain JSON with the recipe in its README, as `tess-s80-bright-1` is now. Merging puts the batch in the queue: a file `campaigns/queue/INDEX` lists, in order, each batch's path and the SHA-256 of its campaign file.
3. **Load (the site).**
   - A small task in the site checks every 10 minutes the same numbers that `/api/v1/compute/stats` gives (`open` per active campaign).
   - Below the threshold, it fetches `INDEX` from this repository at the `main` branch, takes the first batch it has not loaded, and checks the file's SHA-256 against `INDEX`.
   - It inserts the campaign with the same checks as an upload: the engine is in `NATURAE_COMPUTE_CLEARED_ENGINES`, the name is unused, copies are 2.
   - It logs one line, `compute: feed loaded tess-s80-bright-2`.

**Why it is the safest:** nothing outside the server can write campaigns. The worst a stranger can do is open a pull request, which a person reads. The site only ever loads files that are merged on `main` and whose digest matches. A bad batch is paused by the verifier as today.

**What it needs:**
- In this repository:
  - an option `--skip N` for `validate field`, or `--after-tic`, to continue the listing from where the last batch stopped;
  - the workflow;
  - `campaigns/RESERVED`;
  - a check in `campaign build` that refuses reserved sectors.
- In the site (website repository):
  - the feeder task, about 150 lines with its tests;
  - two settings, `NATURAE_COMPUTE_FEED_URL` (the raw `INDEX` address) and `NATURAE_COMPUTE_FEED_BELOW` (100). Unset means no feed, as today.

### B. A narrow upload scope

The site gains a third link scope, `campaign_upload`, beside `volunteer` and `verifier`:
- it can only upload a new campaign;
- it cannot pause, resume, close or verify;
- it cannot finish tasks;
- it cannot list disputed tasks.

A computer linked with it, or the same workflow with its token as a repository secret, uploads the next batch when `open` is low.

**Risk:** the token lives outside the server, as a GitHub secret. A leak lets someone add campaigns of the cleared engine, though not close or corrupt existing ones. To limit that, the site would also check the name prefix (`tess-s`) and the sector against `RESERVED`.

It needs a scope in the protocol (`transit_protocol::Scope`), in the site's link flow and in the CLI's `naturae link`. That is more code than A, for a weaker guarantee.

### C. The verifier's token in a secret (not recommended)

The workflow would hold the existing verifier token. That token can close campaigns, and closing cannot be undone. It can also finish tasks, because its result is trusted without a second copy. Putting it in CI breaks rule 3 of the runbook ("never put it in a script that others can read"). Use C neither now nor as a stopgap.

## Until the feed exists

The verifier uploads batches by hand from the Mac, with the command of the runbook. With the `--skip` option, the next batch is built in about an hour:

```bash
naturae validate field --sector 80 --count 200 --skip 200 --dir lc --out records.json \
  --targets-out stars.csv --quiet-out quiet.csv
naturae campaign build --name tess-s80-bright-2 --title "TESS sector 80: bright stars, part 2" \
  --targets stars.csv --copies 2 --verify-permille 100 --deadline-hours 48 \
  --public --out tess-s80-bright-2.json
naturae campaign upload tess-s80-bright-2.json --confirm-public
```

(`--skip` does not exist yet; until it does, take `--count 400` and keep the second 200 lines.)

Building ten batches ahead (2,000 stars) is a single overnight run on a computer. It buys about a week at the pace of a few dozen volunteers.

## Decisions for the owner

1. Choose A, or B as a quicker but weaker path. C is ruled out.
2. Agree to reserve sectors 92 to 99 for validation.
3. Agree that merging a queue pull request counts as approving those batches for public loading.
