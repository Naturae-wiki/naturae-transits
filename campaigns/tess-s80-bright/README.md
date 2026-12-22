# First public campaign: bright stars of sector 80 without a TOI

Written on 2026-12-22, **before** the list was built. The method below is fixed here first; the numbers at the end are added once the list exists, and nothing in the method is changed after looking at them.

## What it is for

The first campaign whose results count in the site's public numbers, for engine `transit-core 0.5.0` (all twelve criteria passed, `validation/REPORT.md`, 2026-12-10). It searches stars that nobody has flagged yet. A signal it finds is a signal, not a planet: it goes to a person.

## How the stars are chosen

The same recipe as the unfiltered field sets of the validation (`naturae validate field`), on a sector the validation never used:

1. **Sector 80** (2024). The validation used sectors 14, 27 and 40 only. A recent sector whose 2-minute light curves are in the public TESS bucket.
2. **Candidates**: the TIC ids with a 2-minute light curve (`*-s_lc.fits`, not `fast-lc`) in sector 80, in the key order of the bucket listing `https://stpubdata.s3.amazonaws.com/?list-type=2&prefix=tess/public/tid/s0080/`. A star is a candidate only if its light curve is there, so every (star, sector) of the campaign has one.
3. **Rejected**, in this order: the TIC is in the NASA Exoplanet Archive `toi` table (already flagged); `TESSMAG` (primary header of the file) is missing or above 10 (bright stars: the injection test of the validation used such stars).
4. **No filter on the engine's result.** `validate field` analyses each star to write its record; no star is left out for what the engine says about it. A star whose file cannot be read or has too few points is left out and counted.
5. **200 stars**, the first 200 accepted in listing order.

Then `naturae campaign build --public --copies 2 --verify-permille 100 --deadline-hours 48`.

Why 200: a first public campaign small enough to check by hand (the verifier sees one agreed star in ten, and every star with a signal), large enough to test the site under real use. The next campaigns can take the following stars of the same listing.

What the local records are for: when the volunteers' agreed results come back, each one can be compared with the record made here. A difference is a reproducibility problem to look at, not a result.

## Files

- `stars.csv`: the 200 stars, `tic,sector,tmag`, with the recipe in its header (written by `validate field`).
- `records.json`: the record of every examined candidate (written by `validate field`).
- `tess-s80-bright.json`: the campaign file, **not uploaded**. Upload steps: `docs/compute-runbook.md`, stage 4.

## Numbers

Added after the list was built (2026-12-22, `naturae validate field --sector 80 --count 200`, transit-core 0.5.0, default parameters, the same as in the campaign file).

- Examined 312 candidates in listing order. Rejected: 5 in the TOI table (8183 rows, 7841 distinct TIC on that day), 106 with TESSMAG above 10. Left out: 1 whose file could not be read (TIC 9879140, the connection dropped while reading its header; recorded in `records.json`, not retried, as the method says).
- **200 stars** in the campaign, each with its sector-80 2-minute light curve: every one was downloaded and read for the record, and the campaign file names sector 80 for each.
- What the engine said here, for information only (this is not a validation run, and these stars judge nothing): 17 stars with a periodic signal, 9 of them without a likely-binary flag; 41 dips on 15 stars, 25 of them not matching a periodic signal; 9 periodic-variable labels; 167 with nothing reported, 83 of them noisier than the injection test's limit (noise factor above 2).

What to expect from the campaign: about 9 unflagged periodic signals and some unmatched dips, most of them binaries, variables or instrumental, as on the sector-40 field (`validation/REPORT.md`, "By-eye classification"). Each needs a person. On the noisy half of the stars the engine is less sensitive (`validation/REPORT.md`, limit 1).
