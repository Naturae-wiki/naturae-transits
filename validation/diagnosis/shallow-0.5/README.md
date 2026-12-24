# Engine 0.5 on shallow transits: why 500 ppm at 7 and 12 days is missed

Measured on 2026-12-22, following `docs/superpowers/specs/2026-12-22-engine-0.6-shallow-transits-design.md`. That note was committed before any of these runs (commit 679575d). **Everything here is on already-used data** (quiet stars D, seed 1; sector-40 field), so none of it is evidence about new stars.

## Outcome

**No variant meets the note's choice rule, so no engine 0.6 comes out of it.** The engine stays `transit-core 0.5.0`.

The losses are not caused by a check that throws good signals away. The missed trials are at the noise limit of one sector: lowering the detection threshold buys two or three trials and costs three extra unflagged false alarms on the sector-40 field.

## Injections, quiet stars D (20 stars, seed 1)

Recovered of 20 per cell. The last column is 500 ppm at 7 and 12 days, of 40. `injections.txt` has the full lines.

| Variant | 200 ppm, 1/3/7/12 d | 500 ppm, 1/3/7/12 d | 1000 ppm, 7/12 d | 500 ppm, 7+12 d | Recovered flagged as binary |
|---|---|---|---|---|---|
| 0.5 as released | 13 / 4 / 1 / 0 | 20 / 20 / 15 / 10 | 19 / 19 | **25** | 1 of 321 |
| `periodic_snr_min` 6.5 | 15 / 6 / 1 / 0 | 20 / 20 / 15 / 12 | 20 / 19 | **27** | 1 of 328 |
| `event_depth_ratio_min` 0.3 | identical to 0.5 | | | **25** | 1 of 321 |
| `event_cover_min` 0.3 | identical to 0.5 | | | **25** | 1 of 321 |
| `detection_noise` MaskedPrimary | 14 / 5 / 1 / 0 | 20 / 20 / 15 / 10 | 19 / 19 | **25** | 1 of 323 |
| duration grid + 5 h (15 bins) | identical to 0.5 | | | **25** | 1 of 321 |
| 6.5 and + 5 h | 15 / 6 / 1 / 0 | 20 / 20 / 15 / 13 | 20 / 19 | **28** | 1 of 329 |

The 0.5 row reproduces `validation/REPORT.md` exactly. The two duration-grid rows were not in the note's list. They were added after the per-trial diagnosis below, because the 7-day transits (4.6 h) fall between the grid's 4 h and 6 h boxes.

## Sector-40 field, false alarms (100 stars, already used)

| Variant | Periodic signals | Without a binary flag | Dips not matching a signal |
|---|---|---|---|
| 0.5 as released | 5 | 1 | 3 |
| `periodic_snr_min` 6.5 | 11 | **4** | 3 |
| duration grid + 5 h | 5 | 1 | 3 |
| 6.5 and + 5 h | 11 | **4** | 3 |

The note's rule asks for at most 3 unflagged signals and at least 32 of 40 at 500 ppm, 7 and 12 days. The lower threshold breaks the first and does not reach the second.

## Per-trial diagnosis

`per-trial-500ppm.txt` (script `diag.py`) has one line per 500-ppm trial at 7 and 12 days: recovered or not, period, TIC, transits with at least half of their flat bottom in the cleaned data, and an ideal SNR. The ideal SNR is depth × sqrt(Σ 1/err²) over the in-transit points of the cleaned curve without the injection, divided by the star's sector noise factor.

- All 15 missed trials have an ideal SNR between 4.4 and 9.0. All 25 recovered ones are between 8.8 and 22.8.
- Missed trials have as many full transits as recovered ones (2 at 12 d, 3 or 4 at 7 d). Gaps are not the cause.
- The engine's own SNR comes out at roughly 80 % of the ideal (binning, box shape, detrending). So a threshold of 7.1 sits near an ideal SNR of 9, which is where the misses stop.

## What would help (not done)

- **More than one sector per star.** Twice the transits gives about 1.4 times the SNR, more than any threshold change, at no cost in false alarms. Campaigns can already list several sectors per star (`--all-sectors`).
- **Less loss between ideal and measured SNR.** A finer phase grid or matched-filter weighting might win back part of the 20 %. That needs a design of its own and a held-out test.

## Files

`params-*.json` are the parameters of each run. `table.py` and `diag.py` make the two text files: `python3 table.py inject-*.json`; `python3 diag.py DIR`, where DIR holds `inject-base.json` and `dump/<tic>.csv` from `naturae dump`. The raw result files (several MB each) were not kept in the repository.
