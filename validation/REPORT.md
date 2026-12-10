# Validation report — engine 0.5

Engine `transit-core 0.5.0`, `Params::default()`. Run on 2026-12-10, release build of commit d3301ca, 6 jobs. Earlier reports: `REPORT-0.1.md`, `REPORT-0.2.md`, `REPORT-0.3.md`.

Design and pre-registered thresholds: `docs/superpowers/specs/2026-12-09-engine-0.4-binaries-and-variables-design.md` (data and criteria) and `docs/superpowers/specs/2026-12-09-engine-0.5-secondary-anywhere-and-phase-locked-design.md` (the two rules added in 0.5; criteria unchanged). The thresholds were fixed before any of the data below was analysed and have not been changed. Engine 0.4 was never run on this data: on already-used data it identified 36 of 50 binaries, so it was not sent to the test.

**Outcome: all twelve criteria pass.** This is the first engine version to do so. What the criteria do not cover is listed under "Limits" and matters for how the engine may be used.

## Verdict

| Criterion | Measured | Threshold | Verdict |
|---|---|---|---|
| Planets D recovered at the catalogue period | 96 of 100 | ≥ 85 | PASS |
| Recovered planets D flagged as likely eclipsing binaries | 5 of 96 (5.2 %) | ≤ 10 % | PASS |
| Planets D labelled periodic variable instead of recovered | 0 of 100 | ≤ 3 | PASS |
| Unfiltered stars with a periodic signal | 5 of 100 | ≤ 15 | PASS |
| Periodic signals without a binary flag, unfiltered stars | 1 of 100 | ≤ 5 | PASS |
| Dips outside the transits of a periodic signal, unfiltered stars | 3 in 100 star-sectors | ≤ 25 | PASS |
| Periodic injections, depth ≥ 1000 ppm and P ≤ 7 d | 179 of 180 (99.4 %) | ≥ 90 % | PASS |
| Recovered injections flagged as likely binaries | 1 of 321 (0.3 %) | ≤ 5 % | PASS |
| Single injected dips, depth ≥ 2000 ppm | 39 of 40 (97.5 %) | ≥ 80 % | PASS |
| Single injected dips that become a periodic signal | 1 of 60 (1.7 %) | ≤ 5 % | PASS |
| Agreement with astropy, set D (white search) | 10 of 10 | 10 of 10 | PASS |
| Eclipsing binaries B identified as non-planets at the catalogue period or half of it | 42 of 50 | ≥ 40 | PASS |

## Held-out data

None of it had been analysed by any engine version before this run.

- **Planets D**: `validation/targets/planets-d.csv`, the 100 planets after list C, same recipe. Results: `validation/results/planets-d.json`.
- **Unfiltered stars**: the first 100 stars of sector 40 with TESSMAG ≤ 10 and no TOI (`validation/targets/field-s40.csv`; 188 candidates examined, 86 too faint, 2 with a TOI). Results: `validation/results/field-s40.json`.
- **Quiet stars D**: the first 20 of those with nothing reported (no signal, no dip, no variable label) and sector noise factor ≤ 2 (`validation/targets/quiet-d.csv`). Injections with seed 1: `validation/results/inject-d.json`.
- **Binaries B**: `validation/targets/binaries-b.csv`, the next 50 of the Prša 2022 catalogue, same recipe. Results: `validation/results/binaries-b.json`.
- **Astropy set D**: `validation/targets/reference-d.csv`, the first 5 by TIC of planets D and the first 5 by TIC of the sector-40 stars, among stars with sector noise factor ≤ 2 (the stricter reading of the note: the noise limit applies to all ten). Golden files: `crates/transit-core/tests/golden/reference-d/`.

Before the run, the build was checked to reproduce the archived choice run of 0.5 on the 50 already-used binaries with no difference in any star record. The code was reviewed first; the review found no defect that would change a report.

## Planets D

96 recovered, 4 with no signal, none at another period.

- Not recovered: TIC 296739893 (5.10 d, 2926 ppm), 363548415 (6.77 d, 2930 ppm), 366411016 (8.87 d, 1700 ppm), 388811663 (9.80 d, 1634 ppm). All four are on stars with noise factor below 2 and periods above 5 d: few transits in one sector.
- Flagged as likely binaries (5): `VShaped` on 306955329, 358516596, 381856447; `SecondaryEclipse` on 354619337 and 372264750. None is flagged by `PhaseLocked`.
- 79 of the 100 stars have a sector noise factor ≤ 2.

## Unfiltered stars, sector 40

- Periodic signals on 5 stars. Four carry binary flags (`SecondaryEclipse` with `TooDeep` on 7720507, 7849727, 7854182; `SecondaryEclipse` with `VShaped` on 10490229). One has no flag: TIC 10363353, P = 0.9997 d, snr 7.2, on a star with noise factor 5.0. A period of one day at the detection limit on a noisy star is most likely not astrophysical; it has not yet been looked at by eye.
- Dips: 13 on 4 stars; 3 do not match a periodic signal.
- Periodic-variable labels (information): 3 stars (10126300, 10469316, 10589360), noise factors 4.4 to 6.9.
- Nothing reported on 90 stars. 39 of them have a noise factor above 2, so 51 were eligible as quiet stars.

The signals and the labels have not yet been classified by eye; the counts above are the engine's.

## Injections on quiet stars D

20 stars, 460 trials, seed 1. Recovered / trials:

| depth ppm | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 | 13/20 | 4/20 | 1/20 | 0/20 |
| 500 | 20/20 | 20/20 | 15/20 | 10/20 |
| 1000 | 20/20 | 20/20 | 19/20 | 19/20 |
| 2000 | 20/20 | 20/20 | 20/20 | 20/20 |
| 5000 | 20/20 | 20/20 | 20/20 | 20/20 |

Single dips: 15/20 at 1000 ppm, 19/20 at 2000 ppm, 20/20 at 5000 ppm. One single dip (1000 ppm) also gave a periodic signal. The unmodified quiet sectors gave no dip and no periodic signal.

## Binaries B

42 identified, all through a flagged signal (30 at the catalogue period, 12 at half of it); none through the variable label. Four of the 42 are identified only by the 0.5 rules (secondary at any phase 2, phase-locked 1, both 1): without them the count would be 38, below the threshold.

Not identified (8):

| TIC | catalogue P (d) | result | noise factor |
|---|---|---|---|
| 10048801 | 3.699 | right period, no flag | 4.4 |
| 11561667 | 3.088 | right period, no flag | 1.0 |
| 13349647 | 1.537 | right period, no flag | 1.2 |
| 13840107 | 2.766 | right period, no flag | 6.1 |
| 14091704 | 0.765 | right period, no flag | 1.5 |
| 14614418 | 0.838 | right period, no flag | 1.3 |
| 13062697 | 4.849 | other period (5.217 d), no flag | 4.4 |
| 14709809 | 9.391 | other period (9.187 d), flagged | 86.8 |

Six real binaries are therefore shown as unflagged transit-like signals at the right period. Four of them are on quiet stars (noise factor ≤ 1.5): in one sector they look like planets to every check the engine has.

## Astropy, set D

10 of 10 agree, none by the tie rule. All ten stars have a sector noise factor between 1.00 and 1.73.

## Limits

1. **Noisy stars.** The injection test uses quiet stars only (noise factor ≤ 2). In the sector-40 field, 39 of the 90 stars with nothing reported are above that limit, and the informative test of 0.3 on such stars gave 76 % recovery where quiet stars gave 100 %. Sensitivity on roughly two in five bright stars is lower than the table above and is not covered by a criterion.
2. **Binaries seen as planets.** 6 of 50 known binaries come out as unflagged signals at the right period. A candidate shown to a volunteer still needs a catalogue cross-match and follow-up; the engine alone does not make a planet.
3. **Margin on binaries.** 42 against a threshold of 40, with 4 depending on rules written while looking at the previous list. The result is a pass on unseen data, with a small margin.
4. **One sector, short periods.** All four missed planets have periods above 5 d. The tests say little about periods beyond 12 d.
5. **By-eye classification pending.** The sector-40 signals and variable labels have not been classified by eye.
6. **Platforms.** Bit-identical results are verified on Apple silicon and on x86_64 under emulation. The pinned digests have not been checked on Linux or Windows hardware.
7. **Known weakness of the noise mask.** The masked noise factor stays well above 1 on clean stars with short-period deep signals (about 1.9 at 1.7 d in a synthetic test), because detrending lifts the flux around each transit beyond the mask. The binary checks are less sensitive than intended; widening the mask is left for a later version.

## Used data

Sector 40, planets D, binaries B, quiet stars D and reference set D are now used. A later engine version must be judged on another sector, the next 100 planets and the next 50 binaries.
