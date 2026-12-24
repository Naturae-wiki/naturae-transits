# Validation report — engine 0.6 (joint search of consecutive sectors)

Engine `transit-core 0.6.0`: `Params::default()` with `joint_consecutive` on. The engine was frozen at commit 0af8c8a; `crates/transit-core/src` has not changed since. The run was made once, on 2026-12-23 between 22:50 and 23:46 UTC, on this Mac (Apple silicon, 12 cores, release build), with `crates/transit-core/examples/validate06.rs`. The counting was done by `validation/scripts/v06_report.py`. The owner gave the go for this run on 2026-12-23 at 21:16 UTC.

Design and thresholds: `docs/superpowers/specs/2026-12-22-engine-0.6-consecutive-sectors-design.md`. The criteria and the recipes of the lists were committed on 2026-12-22 (commit 1534e01), before any of this data was downloaded. The counting rules for stars with several sectors were committed at 0af8c8a (2026-12-23, 21:17 UTC), also before any list was built. Each list was committed before it was analysed: binaries C and field at e74ceda (22:48 UTC), planets E at 3411eaa (22:48 UTC), and quiet stars E at 3487d47 (23:17 UTC), before the injections. No threshold and no line of the engine has changed since.

## Verdict

**Engine 0.6 missed one criterion: it is not cleared.** It passed 14 of the 15 criteria. The one it missed:

- **Unflagged signals on unfiltered stars.** 4 of the 76 field stars (sectors 90 and 91) have a periodic signal without a binary flag. The limit is 5 per 100 stars, which is 3.8 for 76 stars.

By the order of work in the design note, version 0.6 is not used. The four lists are now used data.

## Criteria

| Criterion | Measured | Threshold | Verdict |
|---|---|---|---|
| Planets E recovered at the catalogue period | 39 of 42 | ≥ 85 % (35.7) | PASS |
| Recovered planets E flagged as likely eclipsing binaries | 1 of 39 (2.6 %) | ≤ 10 % | PASS |
| Planets E labelled periodic variable instead of recovered | 1 of 42 | ≤ 3 % (1.26) | PASS |
| Unfiltered stars (s90+91) with a periodic signal | 9 of 76 | ≤ 15 per 100 (11.4) | PASS |
| Periodic signals without a binary flag, unfiltered stars | 4 of 76 | ≤ 5 per 100 (3.8) | **MISSED** |
| Dips outside the transits of a periodic signal, unfiltered stars | 36 in 152 star-sectors | ≤ 25 per 100 star-sectors (38) | PASS |
| Periodic injections, depth ≥ 1000 ppm and P ≤ 7 d | 99 of 99 (100 %) | ≥ 90 % | PASS |
| Recovered injections flagged as likely binaries (the 20 cells of 0.5) | 0 of 190 (0 %) | ≤ 5 % | PASS |
| Single injected dips (second sector), depth ≥ 2000 ppm | 22 of 22 (100 %) | ≥ 80 % | PASS |
| Single injected dips that give a periodic signal | 1 of 33 (3.0 %) | ≤ 5 % | PASS |
| Agreement with astropy, set D (white search), `joint_consecutive` off | 10 of 10 | 10 of 10 | PASS |
| Eclipsing binaries C identified as non-planets at P or P/2 | 43 of 50 | ≥ 40 | PASS |
| Periodic injections at 500 ppm, P = 7 and 12 d, quiet stars E, both sectors | 19 of 22 (86.4 %) | ≥ 80 % | PASS |
| Periodic injections at 300 ppm, P = 7 and 12 d, same stars | 11 of 22 (50.0 %) | ≥ 30 % | PASS |
| Median time per field star, two sectors, this Mac, 10 stars at a time | 22.5 s | ≤ 30 s | PASS |

Notes on the counts:

- **The astropy check** is `cargo test -p naturae-transits --test astropy_agreement -- --ignored reference_d_set`, run with the parameter off: it passed. With the parameter off the engine's code is that of 0.5.
- **Flagged injections.** The criterion counts the 20 cells of 0.5. Counting the two 300 ppm cells as well, it is 0 of 201.

## Injections (quiet stars E: 11 stars, the same transit in sectors 90 and 91)

| depth ppm | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 | 10/11 | 5/11 | 1/11 | 2/11 |
| 300 | – | – | 8/11 | 3/11 |
| 500 | 11/11 | 11/11 | 9/11 | 10/11 |
| 1000 | 11/11 | 11/11 | 11/11 | 10/11 |
| 2000 | 11/11 | 11/11 | 11/11 | 11/11 |
| 5000 | 11/11 | 11/11 | 11/11 | 11/11 |

On one sector, engine 0.5 found 25 of 40 at 500 ppm and 7–12 d (`REPORT.md`, set D, other stars). On these two-sector stars, 0.6 finds 19 of 22. This is the gain the change was made for. It does not make up for the miss above.

## The lists were short

Every recipe gave fewer stars than it asked for. By the note's rule for short lists, every star that passed was used, and each threshold applies in proportion.

- **Planets E: 42 stars.** After planets D only 84 one-planet stars remain, and 42 of them have two consecutive 2-minute sectors.
- **Field sectors 90 + 91: 76 stars.** Only 129 stars have 2-minute files in both sectors. Of those, 8 are in the TOI table and 45 have TESSMAG > 10.
- **Quiet stars E: 11.** Engine 0.5 reports nothing in either sector for 52 of the 76 field stars, and 11 of those have a noise factor ≤ 2 in both sectors.
- **Binaries C: 50**, as asked.

With 76 field stars instead of 100, one star weighs 1.3 % of the field. The miss is 4 signals against a limit of 3.8.

## What the miss looks like (information, not evidence)

The four unflagged signals:

| TIC | period (d) | joint sectors | snr | depth (ppm) |
|---|---|---|---|---|
| 144296830 | 0.967 | 90, 91 | 8.2 | 228 |
| 152823977 | 14.26 | 90, 91 | 9.8 | 272 |
| 181861865 | 0.580 | 90, 91 | 7.2 | 141 |
| 183649782 | 1.154 | 90, 91 | 7.3 | 199 |

- **Shallow and near the threshold.** All four are shallow signals close to the detection threshold. Three of them are near one day or below. The fourth, 14.26 d, is close to the 15-day end of the joint grid.
- **Engine 0.5 on the same stars.** On the same 76 stars, each sector analysed alone, 0.5 has a periodic signal on 6 stars (flags not recorded).
- **Two of the four are quiet stars E:** 152823977 and 181861865. They were chosen because 0.5 reports nothing on them.
- **Not looked at by eye.** These signals have not been inspected. Nothing here was used to change the engine, and nothing will be on these lists.

## Planets E not recovered, or flagged

- TIC 410214986 (P = 8.138 d): signals at 2.87 d in several runs; the catalogue period is not found.
- TIC 435339847 (P = 8.200 d): no periodic signal in its 6 sectors.
- TIC 460205581 (P = 8.325 d): signals at 1.5 and 3.0 d, and periodic-variable labels at 1.49 d. It counts once, as "variable instead of recovered".
- TIC 427761355 (P = 1.903 d): recovered in every run, every time with `SecondaryEclipse`. It is the one flagged planet.

## Departures from the plan

- **Lists from full listings.** The lists were built from one full listing of each sector's prefix in the public bucket, not from one listing per star. The network of this Mac kept dropping, and per-star listings were too slow. The keys are the same. The field header says how its counts are grouped.
- **One extra star running during the field timing.** While the field was timed, the run of one binary was still going on one core of twelve (TIC 25078924, 24 sectors). The median of 22.5 s includes that load.
- **Numbering of the 300 ppm cells.** The trial generator gives them indices 23 and 24, after the 0.5 cells (0–19) and the single dips (20–22). The note did not fix these numbers before the run.

## Files

- `validation/targets/planets-e.csv`, `field-s90-91.csv`, `quiet-e.csv`, `binaries-c.csv`: the lists, each with its recipe in its header.
- `validation/results/0.6/*.jsonl`: one line per star or per injected star: everything the engine reported, with the times.
- `crates/transit-core/examples/validate06.rs`, `validation/scripts/v06_lists.py`, `validation/scripts/v06_report.py`: the programs.
