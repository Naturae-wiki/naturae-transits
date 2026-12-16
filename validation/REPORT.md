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

- Periodic signals on 5 stars. Four carry binary flags (`SecondaryEclipse` with `TooDeep` on 7720507, 7849727, 7854182; `SecondaryEclipse` with `VShaped` on 10490229). One has no flag: TIC 10363353, P = 0.9997 d, snr 7.2, on a star with noise factor 5.0. Looked at by eye afterwards (last section), it is instrumental: a one-day pattern in the sector-40 background.
- Dips: 13 on 4 stars; 3 do not match a periodic signal.
- Periodic-variable labels (information): 3 stars (10126300, 10469316, 10589360), noise factors 4.4 to 6.9.
- Nothing reported on 90 stars. 39 of them have a noise factor above 2, so 51 were eligible as quiet stars.

The counts above are the engine's; the by-eye classification is in the last section.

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
5. **Instrumental artefacts still get through.** By eye (last section), the one unflagged periodic signal and the three unmatched dips on the sector-40 field are all instrumental (a one-day background pattern, a momentum-dump step). They are within the criteria, and none is astrophysical.
6. **Platforms.** Bit-identical results are verified on Apple silicon and on x86_64 under emulation. The pinned digests have not been checked on Linux or Windows hardware.
7. **Known weakness of the noise mask.** The masked noise factor stays well above 1 on clean stars with short-period deep signals (about 1.9 at 1.7 d in a synthetic test), because detrending lifts the flux around each transit beyond the mask. The binary checks are less sensitive than intended; widening the mask is left for a later version.

## Used data

Sector 40, planets D, binaries B, quiet stars D and reference set D are now used. A later engine version must be judged on another sector, the next 100 planets and the next 50 binaries.

## By-eye classification (added after the verdict)

Informative only: written after the verdict, which does not depend on it. One sector per star, by eye; plots, reasons and scripts in `validation/diagnosis/field-s40/` (labels in `labels.json`, method in its `README.md`). No catalogue was queried.

**Sector 40 field, periodic signals**

| TIC | flags | label | reason |
|---|---|---|---|
| 7720507 | SecondaryEclipse, TooDeep | eclipsing_binary | 15 % primary, 4.5 % secondary at phase 0.5, P = 1.577 d |
| 7849727 | SecondaryEclipse, TooDeep | eclipsing_binary | near-contact, 22 % / 21 % eclipses, true P = 1.987 d (also EB in sector 14) |
| 7854182 | SecondaryEclipse, TooDeep | eclipsing_binary | 39 % primary, 10 % secondary at phase 0.5 |
| 10490229 | SecondaryEclipse, VShaped | variable | delta Scuti (13–30 c/d); flags reject it rightly, but it is not a binary |
| 10363353 | none | instrumental | the 100-ppm dip follows the 1-day pattern of the sector-40 background (same shape and phase; flux tracks background, coefficient 0.22). Host is an M giant of ~110 R☉, so a 1-d orbit would lie inside the star |

**Sector 40 field, dips (13 on 4 stars)**

| TIC | dips | label | reason |
|---|---|---|---|
| 7720507 | 5 | part_of_eclipse | primary eclipses of the EB |
| 7854182 | 5 | part_of_eclipse | primary eclipses of the EB |
| 7584971 | 1 (2397.52) | instrumental | flux step at the momentum dump at 2397.567, turned into a dip by the 1-d filter |
| 10474531 | 2 (2397.38, 2397.49) | instrumental | same momentum dump, on another CCD |

**Sector 40 field, periodic-variable labels**

| TIC | labelled P (d) | label | reason |
|---|---|---|---|
| 10126300 | 1.683 | variable | multi-periodic gamma Dor-like pulsator (F star), strongest mode 1.665 d |
| 10469316 | 1.194 | variable | one coherent sinusoid at 0.598 d (half the labelled period); gamma Dor mode or rotation |
| 10589360 | 5.960 | variable | K giant with stochastic oscillation/granulation at 1–4 c/d; not periodic at 5.96 d |

**Planets D, recovered and flagged (5)**

| TIC | flag | verdict on the flag | reason |
|---|---|---|---|
| 306955329 | VShaped | false_flag | transit distorted by delta Scuti pulsation (5.3 c/d) of the host |
| 358516596 | VShaped | false_flag | 3.2503 d vs catalogue 3.2440 d smears the fold over 1.2 h; host pulsates at 5.1 c/d; single transits are U-shaped |
| 381856447 | VShaped | understandable | genuinely V-shaped, 1.2 h at P = 1.77 d (high impact parameter) |
| 354619337 | SecondaryEclipse | real_secondary | ~200-ppm occultation at phase 0.51: dayside of a very hot Jupiter (matches MASCARA-1 b from memory, not checked) |
| 372264750 | SecondaryEclipse | unclear | real recurring ~250-ppm, 2-h dip at phase 0.36; not a circular-orbit occultation, origin not settled |

**Planets D, not recovered (4)**. The catalogue epoch is not in the repository, so the epochs below come from the best box at the catalogue period.

| TIC | by eye | transits in the data | reason |
|---|---|---|---|
| 296739893 | visible | 3 clean + 1 on the orbit-start ramp | ~2950 ppm, ~1 h; the engine reported them as 3 single dips |
| 363548415 | marginal | 2–4 (4 at the best epoch) | ~2500 ppm box at snr ~8, single events not convincing |
| 366411016 | not_visible | 2–3 | nothing at 1700 ppm above the noise |
| 388811663 | not_visible | 1–3 (2 at the best epoch) | nothing convincing at 1634 ppm |

**Binaries B, right period and no flag (6)**

| TIC | appearance | what could catch it |
|---|---|---|
| 10048801 | 0.09 % flat 3-h dip on a K giant (~10.6 R☉) | stellar density: the event is far too short for that star, so these are diluted eclipses of another star. Phase 0.5 is ~5σ low on white noise but under 1σ after the noise factor |
| 11561667 | 3.2 % flat dip, faint K dwarf, 2.7 % point scatter | none in one sector |
| 13349647 | 1.6 % U-shaped dip on a G dwarf | ellipsoidal variation at P/2, 160–290 ppm, marginal (3.5–6σ) |
| 13840107 | 3 % eclipse on a flaring M dwarf | shallow secondary just under threshold: ~0.35 % at phase 0.5, 1.9σ after the noise factor of 6 |
| 14091704 | 0.14 % V-shaped 1-h dip, P = 0.765 d | V shape just under threshold (shape_ratio 1.28 against 1.3) |
| 14614418 | 2 % flat dip, P = 0.838 d, faint G dwarf | none in one sector |

**Counts.**
- Field periodic signals: 3 eclipsing_binary, 1 variable, 1 instrumental.
- Field dips: 10 part_of_eclipse, 3 instrumental.
- Field variable labels: 3 variable, with the labelled period wrong on 2 of them.
- Planets D flags: 1 understandable, 1 real_secondary, 2 false_flag, 1 unclear.
- Planets D misses: 1 visible, 1 marginal, 2 not_visible.
- Binaries B: 2 with no test possible in one sector, 1 that only a stellar-density check would catch, and 3 that a specific check would catch: an ellipsoidal term (no such test exists yet), and the secondary and the V shape, both just under their thresholds.

None of the engine's unflagged outputs on the field is astrophysical. The only unflagged periodic signal (10363353) and all 3 unmatched dips are instrumental: a 1-day background pattern and one momentum dump. So the field gives no plausible new candidate, and no catalogue check was needed. The four flagged field signals are three real binaries and one delta Scuti star. Among planets D, two of the five binary flags come from host pulsation that the 1-day filter leaves in the curve. One missed planet (296739893) is plain to the eye but was split into single dips. Two of the six unflagged binaries cannot be told from planets in one sector, and the other four each point to a specific check for the next version: stellar density, ellipsoidal term, a secondary test with less red-noise penalty, and the V-shape threshold.
