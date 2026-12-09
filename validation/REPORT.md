# Validation report

Engine `transit-core 0.1.0` (`ALGORITHM`), parameters `Params::default()`, unchanged. Release build, 6 jobs (half of 12 cores). Run on 2026-12-09.

All planet numbers come from `validation/results/planets.json`.

## Known planets

100 stars from `validation/targets/planets.csv` (the selection recipe is in its header), one sector each.

```
naturae-transits validate planets --targets validation/targets/planets.csv --dir validation/data --out validation/results/planets.json
```

A planet counts as recovered when the engine's periodic signal in the listed sector has |P_engine − P_cat| / P_cat ≤ 0.01.

### Pass criteria

| Criterion | Measured | Threshold | Verdict |
|---|---|---|---|
| planets recovered at the catalogue period | 93 of 100 | ≥ 90 | PASS |
| recovered planets flagged as likely eclipsing binaries | 23 of 93 | ≤ 10 | MISSED |

Other outcomes: half period 0, double period 0, unrelated period 5, no signal 2, download or read failures 0. Every sector was analysed (no `InsufficientData`). Relative period error among the 93 recovered: median 2.3e-4, largest 1.4e-3.

### Misses (7)

"Checked" means it was checked on the data, outside this repository; "guess" means it was not. The checks put a box at the catalogue ephemeris (`pl_tranmid`, `pl_trandurh` from the `toi` table) on the cleaned curve (`naturae-transits dump`). Depth is measured against the median, and the rough snr is depth / (point MAD / √n_in). That rough snr is not the engine's statistic, and the script that computed it is not in the repository.

| TIC (host) | Sector | P_cat (d) | Engine | Likely cause |
|---|---|---|---|---|
| 4610830 (K2-138) | 42 | 8.2617 | no signal; best box 3.5545 d, snr 6.2 | Checked: 2 transits in the sector; rough snr at the catalogue ephemeris 3.2 (the catalogue depth would give about 7.4). Below the noise in this sector. Guess: the 3.55 d box is near K2-138 c (about 3.56 d). |
| 6892385 (K2-105) | 44 | 8.2670 | no signal; best box 8.2729 d, snr 6.4 | Checked: the best box is at the planet's period but its snr is 6.4, below 7.1. 2 transits. Too shallow for the noise in one sector. |
| 9989136 (TOI-5734) | 20 | 6.1842 | 9.9253 d, snr 56.6, 6 h box, odd/even 42σ, secondary 7.5σ | Checked that another signal wins: all 4 transits are in the data (rough snr about 27), but a stronger 9.93 d signal takes the one periodic slot. Guess: variability or systematics. |
| 17385917 (TOI-5543) | 43 | 3.5424 | 11.4687 d, snr 20.5, 6 h box, 2 events | Checked that another signal wins: 6 of 7 transits are in the data (rough snr about 14), but a 2-event 6 h box scores higher. Guess: systematics or variability. |
| 26078330 (K2-178) | 42 | 8.7547 | 10.3316 d, snr 7.2, 2 events | Checked: 2 transits in the data, rough snr 6.1 at the catalogue ephemeris. The reported signal is at an unrelated period. Guess: a noise peak. |
| 46020827 (WASP-185) | 91 | 9.3911 | 6.2600 d, snr 58.0, gap fraction 0.75, `NearGaps` | Checked: alias at 2/3 of the period (9.3911 × 2/3 = 6.2607). Only 2 of the 3 catalogue epochs have data; the middle one falls in a gap. |
| 48506505 (Kepler-447) | 40 | 7.7942 | 7.3180 d, snr 9.2, 6 h box | Checked: 2 short transits (0.97 h), rough snr 1.8 at the catalogue ephemeris. Below the noise; the reported signal is unrelated. Guess: published as grazing. |

What the misses have in common:

- Five of the seven have P > 7.7 d and only 2 transits in the sector. Four of those stars are faint (Tmag 11.2–11.9); the fifth, WASP-185, is the gap alias above. Guess: at the catalogue ephemeris the faint ones are too shallow for the noise of one sector (the comparison rests on the rough snr, not the engine's).
- The other two keep the planet in the data but lose the single periodic slot to a stronger 6 h signal. The engine reports one periodic signal per sector.
- None comes from a period outside the searched range.

### Flags on recovered planets (of 93)

`OddEvenMismatch` 18, `SecondaryEclipse` 5, `VShaped` 2, `NearGaps` 1, `TooDeep` 0, `FewTransits` 0; no flag at all 69. 23 recovered planets carry a binary flag; 16 of them have `OddEvenMismatch` alone.

**`OddEvenMismatch` (pattern recomputed from the result file).** The lowest snr among the 18 is 46. Recovered planets flagged as binaries, by snr band:

| snr | flagged |
|---|---|
| < 20 | 0 of 6 |
| 20–50 | 2 of 17 |
| 50–100 | 3 of 26 |
| 100–200 | 10 of 25 |
| > 200 | 8 of 19 |

Odd and even depths differ by a median of 7 % (largest 43 %, TIC 39414571), while the sigma (3.1–10.3) uses only the photometric errors of the in-box points: `vet.rs` has no floor for systematic differences. On a strong signal a few per cent is many sigma. Guess for where the few per cent come from: box placement on a 20-minute phase grid, period errors of 1–5e-4, and boxes shorter than the transit. These are known planets (WASP-121, KELT-9, HAT-P-20, WASP-54 and others).

**`SecondaryEclipse`.** KELT-9 (44.7σ), WASP-121 (8.4), WASP-17 (7.4), KELT-20 (5.3), WASP-101 (5.1). Guess: KELT-9, KELT-20 and WASP-121 are ultra-hot Jupiters with occultations published from TESS, so the flag reflects a real property. WASP-17 and WASP-101 are not in that group; WASP-101 and KELT-20 sit near the 5.0 threshold.

**`VShaped`.** TOI-564 (shape ratio 1.56) and K2-31 (1.53), both with a 1 h box. Guess: both are published as grazing.

### Wall time

- One star (one sector, one thread): median 2.85 s, mean 3.22 s, range 1.25–24.0 s.
- The two slowest (sector 97, 24.0 and 18.1 s) have a 52-day baseline and therefore a longer period grid. All others took 4.5 s or less.
- Analysis of 100 stars: 66.4 s wall with 6 jobs. Downloads of the 97 missing files: 179.5 s, sequential.

## Eclipsing binaries

**Not measured.** The catalogue named in the plan (Prša et al. 2022, VizieR `J/ApJS/258/16`) could not be reached: `tapvizier.cds.unistra.fr` refused connections throughout the run on 2026-12-09, and VizieR's other interface on `vizier.cds.unistra.fr` answered "Page unavailable". No other list was substituted. `validation/targets/binaries.csv` was not built, and the criterion (at least 40 of 50 recognised) has no number. `naturae-transits validate binaries` is implemented and unit-tested but has not run on real data.
