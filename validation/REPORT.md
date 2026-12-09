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

## Injection and recovery

All numbers in this section come from `validation/results/inject.json`. The selection of the quiet stars is copied into that file verbatim under `selection` (the same content as `validation/results/quiet-candidates.json`).

```
naturae-transits validate quiet --dir validation/data --out validation/targets/quiet.csv --candidates validation/results/quiet-candidates.json
naturae-transits validate inject --targets validation/targets/quiet.csv --dir validation/data --seed 1 --selection validation/results/quiet-candidates.json --out validation/results/inject.json
```

### Quiet stars

`validation/targets/quiet.csv` holds 20 stars (the rule is in its header). Candidates are the TIC ids with a 2-minute file in sector 1, in TIC order of the bucket listing. A candidate is rejected if its TIC id is in the TOI table, if its `TESSMAG` is above 10, or if `analyze` on the unmodified file reports any periodic signal or any dip. Sector 1 was enough: 76 candidates examined (TIC 8195886 to 25118098). Rejections: in the TOI table 0, `TESSMAG` > 10 35, periodic signal 21, dips without a periodic signal 0, too few points 0, failures 0. Kept 20, with Tmag 7.76–9.99. All 20 are sector 1, baseline 27.8–27.9 d, 14 or 15 gaps above 0.5 h.

### Method

For each star and each of the 23 injections, the raw `PDCSAP_FLUX` is multiplied by a trapezoid (flat bottom at 1 − depth, linear ingress and egress of a tenth of the duration each). Nothing else is scaled. Then the sector goes through the engine's own steps: `clean_sector`, `bls::search` (reported if snr ≥ 7.1), `vet_periodic`, `dips::search`, all with `Params::default()`. A unit test checks that these steps give exactly what `analyze` gives on the fixture file. The injection happens before cleaning, so the test includes what detrending removes.

- Periodic: depths 200, 500, 1000, 2000, 5000 ppm × periods 1, 3, 7, 12 d. Duration 0.1 × P^(1/3) d: 2.4 h at 1 d, 3.5 h at 3 d, 4.6 h at 7 d, 5.5 h at 12 d. Phase t0 = t_first + u × P, with u from `Rng::new(1 ^ tic ^ index)` and index 0–19 over the cells (depths outer). Recovered: a periodic signal with |P − P_inj| / P_inj ≤ 0.01.
- Single dips: one 4 h trapezoid of 1000, 2000 or 5000 ppm per trial (index 20–22). The centre is drawn uniformly over the cleaned curve and redrawn until it is at least 1 d from both ends and from every gap. No trial needed more than 5 draws. Recovered: a dip within 0.05 d of the injected centre with `near_gap == false`.
- 460 trials: 279.8 s wall with 6 jobs, 3.63 s per trial on one thread.

### Periodic recovery (recovered of 20 stars)

| depth \ period | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 ppm | 17 | 8 | 3 | 1 |
| 500 ppm | 20 | 20 | 20 | 14 |
| 1000 ppm | 20 | 20 | 20 | 20 |
| 2000 ppm | 20 | 20 | 20 | 20 |
| 5000 ppm | 20 | 20 | 20 | 20 |

Pooled over the nine cells with depth ≥ 1000 ppm and P ≤ 7 d: **180 of 180 (100 %)**, threshold ≥ 90 %: PASS.

What was found when the injection was not recovered (57 trials): no periodic signal in 55, and a signal at another period in 2. Both of those are on TIC 24750295 at 200 ppm: 8.003 d (snr 8.0) for a 7 d injection, and 10.999 d (snr 7.2) for a 12 d injection. No half or double periods. Among the 343 recovered injections the relative period error has median 2.5e-4 and maximum 5.2e-3. Recovered signals at 200 ppm have snr 7.2–21.2, at 500 ppm 7.1–51.9. The fall-off at 200 ppm and at 500 ppm / 12 d is the detection limit of one sector of a Tmag 8–10 star.

9 of the 343 recovered injected planets are flagged as likely eclipsing binaries, all by `OddEvenMismatch` (odd/even sigma 3.2–5.5, odd and even depths differing by 6–19 %, snr 38–120). The injected transits are identical at every epoch. This is the same mechanism as the 23 flagged planets of Task 10.

### Single-dip recovery

| depth | recovered of 20 | missed |
|---|---|---|
| 1000 ppm | 17 | 3: no dip reported (TIC 24693383, 25081091, 25117756) |
| 2000 ppm | 20 | 0 |
| 5000 ppm | 20 | 0 |

Pooled over 2000 and 5000 ppm: **40 of 40 (100 %)**, threshold ≥ 80 %: PASS. The recovered dips have snr from 9.2 (median 11.0) at 1000 ppm, median 21.1 at 2000 ppm and median 54.4 at 5000 ppm. The single-dip threshold is 8.

No single-dip trial reported a dip away from the injected one. However, **58 of the 60 single-dip trials also report a periodic signal** that the injection created. Its period is 7.3–13.9 d, it has 2 transits (3 in two cases), and its box covers the injected dip. 43 of the 58 carry `OddEvenMismatch` and 8 `NearGaps`. So one isolated event in an otherwise quiet sector comes out as a periodic candidate, usually flagged as a binary. The injected dip itself is then reported with `matches_periodic == true`. This is not a pass criterion, but a volunteer would see it.

In the periodic trials the engine reported 1059 dips. 1024 of them fall in a transit of the reported periodic signal. The other 35 all lie within 0.11 d of an injected mid-transit: they are 1 h dips on the ingress or egress of injected 12 d transits (34) and one 7 d transit, outside the reported box. None lies away from an injected transit.

### False dips

**On the 20 quiet stars: 0 dips in 20 unmodified star-sectors (and 0 periodic signals).** Threshold ≤ 1 per 20: met as written. But this number is zero **by construction**: the quiet stars were chosen because their unmodified sectors report no dip. It says nothing about the false-alarm rate. It is a limitation of the selection rule, not a result.

**The informative number** comes from all candidates of the selection that were analysed (Tmag ≤ 10, no TOI, before the "no signal" filter). These were 41 star-sectors in sector 1. They reported **83 dips, 2.0 per star-sector**, against a threshold of 0.05. 50 of the 83 do not fall in a transit of the sector's periodic signal (1.2 per star-sector), and 63 are not near a gap. **21 of the 41 (51 %) report a periodic signal**: periods 0.65–13.89 d, snr 7.8–94.5, 7 of them between 12.99 and 13.89 d. All 83 dips are on 19 of those 21 stars. None of the 20 stars without a periodic signal has a dip. These stars have no TOI, but their signals can still be real (variable stars, eclipsing binaries not in the TOI list). The signals were not inspected, so 2.0 per star-sector is an upper bound on the false-dip rate, not a measurement of it. Even so, it is 40 times the threshold. The criterion as literally written is trivially met; the informative number does not show that it is met.

### Limitations

- Every star is from sector 1 and has Tmag 7.8–10. Fainter stars and other sectors (other gap patterns, 52-day baselines) are not covered.
- The quiet stars were chosen because nothing else shows up in them. There, an injected signal has no competition for the one periodic slot per sector. On stars with variability or systematics, recovery will be lower; two of the seven misses of Task 10 were of this kind.
- One seed (1) and 20 trials per cell. One-sided 95 % lower bounds: 98.3 % for 180 of 180, 92.8 % for 40 of 40.

## Verdict

| Criterion | Measured | Threshold | Verdict |
|---|---|---|---|
| Agreement with astropy BLS (Task 9) | 9 of 10 | 10 of 10 | MISSED |
| Known planets recovered (Task 10) | 93 of 100 | ≥ 90 | PASS |
| Recovered planets flagged as likely eclipsing binaries (Task 10) | 23 of 93 | ≤ 10 | MISSED |
| Eclipsing binaries recognised (Task 10) | — (catalogue unreachable) | ≥ 40 of 50 | NOT MEASURED |
| Periodic injection recovery, depth ≥ 1000 ppm, P ≤ 7 d (Task 11) | 180 of 180 (100 %) | ≥ 90 % | PASS |
| Single-dip recovery, depth ≥ 2000 ppm (Task 11) | 40 of 40 (100 %) | ≥ 80 % | PASS |
| False dips on clean star-sectors (Task 11) | 0 in 20 | ≤ 1 per 20 | PASS as written, but trivially (zero by construction). On all 41 bright non-TOI candidates: 83 in 41, 2.0 per star-sector |

What the misses have in common: none of them is about finding a transit that is there. Planets are recovered (93 of 100), and injected transits and single dips at the stated depths are found every time. The misses are in what the engine says on top of that.
- `OddEvenMismatch` sets its sigma from white photometric errors only. It marks strong real planets as binaries (23 of 93), and injected identical transits too (9 of 343).
- The engine reports the single best box once it passes a white-noise snr threshold. So, in real light curves, half of the bright stars without a TOI get a periodic signal, the same stars get about two dips per sector, and one isolated event becomes a two-transit "periodic" candidate (58 of 60).
- Two near-equal weak peaks are decided by detail (median versus mean level), hence the astropy miss (TIC 8195886, a star that is also rejected here for its periodic signal).

Guess: the common thread is that the significance figures assume white noise, while TESS sectors carry correlated noise, systematics and strong signals for which a few per cent is many sigma. The eclipsing-binary criterion is still unmeasured.

**Outcome: the engine is not cleared for volunteers.** Two criteria are missed (astropy agreement 9 of 10; recovered planets flagged as binaries 23 of 93, limit 10). One is not measured (eclipsing binaries). The false-dip criterion is met only trivially, and the informative measurement (2.0 dips per star-sector) is far above its threshold.

What a follow-up design note should look at:
- How the significance of the odd/even test (and of the snr generally) accounts for noise that is not white: systematics between epochs, the phase grid, period errors.
- What the engine should report when the best periodic box rests on one event plus an epoch without one.
- A false-alarm measurement on stars not selected for being quiet, with the reported signals inspected and labelled as astrophysical or spurious, and the cluster of 13–14 d signals in sector 1.
- How to choose between near-equal peaks, and whether one periodic signal per sector is enough.
- The eclipsing-binary test, once the catalogue is reachable.
