# Queued campaign: bright stars of sector 84 without a TOI

Built on 2026-12-24 by `tools/campaigns/build_queue.py --sector 84`. The method is the one of the first public campaign (`campaigns/tess-s80-bright/README.md`), fixed before the list was built, on the whole sector instead of the first 200 accepted stars. Nothing in the method was changed after looking at the numbers.

## What it is for

One batch of the campaign queue (`docs/campaign-feed.md`, `campaigns/queue/INDEX`), for engine `transit-core 0.5.0`. It searches stars that nobody has flagged yet. A signal it finds is a signal, not a planet: it goes to a person.

## How the stars are chosen

1. **Sector 84**. Not a validation sector (14, 27, 40) and not reserved (1, 90 to 99). Its 2-minute light curves are in the public TESS bucket.
2. **Candidates**: the TIC ids with a 2-minute light curve (`*-s_lc.fits`, not `fast-lc`) in sector 84, in the key order of the bucket listing `https://stpubdata.s3.amazonaws.com/?list-type=2&prefix=tess/public/tid/s0084/` (paginated with the continuation token). A star is a candidate only if its light curve is there, so every (star, sector) of the campaign has one.
3. **Rejected**, in this order: the TIC is in the NASA Exoplanet Archive `toi` table (already flagged); `TESSMAG` (primary header of the light-curve file) is missing or above 10 (bright stars: the injection test of the validation used such stars). The header is read with HTTP Range requests (`bytes=0-8639`, longer if the `END` card is not in it), never the whole file. A file whose header cannot be read after retries is left out and counted.
4. **No filter on the engine's result.** No engine is run here.
5. **Every accepted star** of the sector, in listing order.

Then `naturae campaign build --public --copies 2 --verify-permille 100 --deadline-hours 48` (sector of each line, no `--all-sectors`).

**Difference from `tess-s80-bright-1`: no per-star engine records.** For sector 80, `validate field` downloaded and analysed every accepted star to write `records.json`, which the volunteers' agreed results can be compared with. For a whole sector that would mean about 5574 full downloads (2 MB each), so it was not done. The checks that remain: the light curve of every star is in the listing, and its header was read.

## Files

- `stars.csv`: the stars, `tic,sector,tmag`, with the recipe and the numbers in its header.
- `tess-s84-bright-1.json`: the campaign file, **not uploaded**. It is loaded by the site from `campaigns/queue/INDEX` once merged, or by hand with `docs/compute-runbook.md`, stage 4.

## Numbers

- **Candidates**: 12997 TIC ids with a 2-minute light curve in sector 84.
- **Rejected, in TOI table**: 601 (`select tid from toi`: 8183 rows, 7841 distinct TIC, fetched 2026-12-24).
- **Rejected, TESSMAG above 10**: 6821. **No TESSMAG**: 0.
- **Unreadable** (header not read after retries): 0.
- **Left out, TIC above 9999999999** (outside the volunteer protocol; not always a star): 1 (TIC 10005000001).
- **Kept: 5574 stars**, each with its sector-84 2-minute light curve; the campaign file names sector 84 for each.
- Campaign file: `transit-core 0.5.0`, default parameters, copies 2, `verify_permille` 100, 48 hours, public (`experimental: false`), 5574 tasks, 535918 bytes, SHA-256 `90d0518c419038ebd307a6b634ef833a8c02079089b1e83044578527224d0747`.

What to expect: in proportion to the 200 stars of sector 80 (17 periodic signals, 9 without a binary flag), roughly 470 periodic signals, most of them binaries, variables or instrumental. Each needs a person; the verifier's load scales with the batch.
