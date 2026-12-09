# Validation report — engine 0.3

Engine `transit-core 0.3.0`, `Params::default()`. Run on 2026-12-09, release build, 6 jobs. Earlier reports: `REPORT-0.1.md`, `REPORT-0.2.md`.

Design, changes and the pre-registered thresholds: `docs/superpowers/specs/2026-12-09-engine-0.3-edges-and-vetting-design.md`. The thresholds were fixed before any of the data below was analysed and have not been changed.

**Outcome: the engine is not cleared for volunteers.** Nine criteria pass. Two are missed: real eclipsing binaries recognised (32 of 50, need 40), and periodic signals shown without a binary flag (6 per 100 stars, limit 5).

## Verdict

| Criterion | Measured | Threshold | Verdict |
|---|---|---|---|
| Planets C recovered at the catalogue period | 91 of 100 | ≥ 85 | PASS |
| Recovered planets C flagged as likely eclipsing binaries | 3 of 91 (3.3 %) | ≤ 10 % | PASS |
| Unfiltered stars with a periodic signal | 9 of 100 | ≤ 15 | PASS |
| Periodic signals without a binary flag, unfiltered stars | 6 of 100 | ≤ 5 | MISSED |
| Dips outside the transits of a periodic signal, unfiltered stars | 7 in 100 star-sectors | ≤ 25 | PASS |
| Periodic injections, depth ≥ 1000 ppm and P ≤ 7 d | 180 of 180 | ≥ 90 % | PASS |
| Recovered injections flagged as likely binaries | 1 of 312 (0.3 %) | ≤ 5 % | PASS |
| Single injected dips, depth ≥ 2000 ppm | 40 of 40 | ≥ 80 % | PASS |
| Single injected dips that become a periodic signal | 0 of 60 | ≤ 5 % | PASS |
| Agreement with astropy, set C (white search) | 10 of 10 | 10 of 10 | PASS |
| Eclipsing binaries recognised (Prša 2022) | 32 of 50 | ≥ 40 | MISSED |

## Held-out data

- **Planets C**: `validation/targets/planets-c.csv`, the 100 stars after list B, same recipe. 48 sectors (1 to 107). Results: `validation/results/planets-c.json`.
- **Unfiltered stars C**: `validation/targets/field-s27.csv`, the first 100 stars of sector 27 with Tmag ≤ 10 and no TOI (308 candidates examined: 202 too faint, 6 in the TOI table). No filter on what the engine reports. Results: `validation/results/field-s27.json`.
- **Quiet stars C**: `validation/targets/quiet-c.csv`, the first 20 unfiltered stars with nothing reported and a sector noise factor ≤ 2. Results: `validation/results/inject-c.json` (seed 1).
- **Reference C**: `validation/targets/reference-c.csv`, the first 5 stars of planets C and of the unfiltered list with sector noise factor ≤ 2.
- **Eclipsing binaries**: `validation/targets/binaries.csv`, 50 stars from Prša et al. 2022 (VizieR `J/ApJS/258/16`), period 0.6–10 d, one ephemeris, first 50 by TIC with a 2-minute file, excluding stars used in any earlier list. The catalogue was read from the CfA mirror of VizieR (`vizier.cfa.harvard.edu`), because the Strasbourg site was still unreachable; it is the same catalogue. Results: `validation/results/binaries.json`. This is the first time this criterion is measured, for any version.

```
naturae-transits validate planets --targets validation/targets/planets-c.csv --dir validation/data --out validation/results/planets-c.json
naturae-transits validate field --sector 27 --count 100 --dir validation/data --out validation/results/field-s27.json --targets-out validation/targets/field-s27.csv --quiet-out validation/targets/quiet-c.csv
naturae-transits validate inject --targets validation/targets/quiet-c.csv --dir validation/data --seed 1 --out validation/results/inject-c.json --selection validation/results/field-s27.json
naturae-transits validate binaries --targets validation/targets/binaries.csv --dir validation/data --out validation/results/binaries.json
uv run tools/reference/make_golden.py bls-list validation/targets/reference-c.csv crates/transit-core/tests/golden/reference-c
cargo test --release -p naturae-transits --test astropy_agreement -- --ignored --nocapture reference_c_set
```

## What changed from 0.2

1. `odd_even_sigma` and `secondary_snr` are divided by the noise factor.
2. Events and dips centred within 0.5 d of the start or end of a data segment do not count. The value 0.5 was chosen among 0, 0.1, 0.25 and 0.5 by a rule written before the comparison, on data already seen (`validation/diagnosis/edge-choice.md`): on sector 14 the signals labelled as not real go from 47 to 17, at the cost of 3 of 200 planets.
3. `TooDeep` also looks at the deepest single event.
4. Each sector reports its noise factor.

The code was reviewed against the design note; no defect was found (two tests were strengthened afterwards).

## Known planets (list C)

91 recovered, 1 at another period, 8 with no signal. Relative period error of the 91: median 1.9e-4, largest 3.3e-3. Median 3.1 s per star.

### Misses (9)

| TIC | Sector | P_cat (d) | Depth (ppm) | Tmag | Noise factor | Engine |
|---|---|---|---|---|---|---|
| 198385543 | 17 | 3.931 | 1637 | 11.8 | 1.2 | no signal; white box at the planet's period, snr 6.4 |
| 200322593 | 4 | 1.239 | 2319 | 11.5 | 5.1 | 0.724 d, snr 9.4 |
| 201604954 | 13 | 4.606 | 13793 | 12.0 | 22.6 | no signal; white best box 0.631 d, snr 117 |
| 203289099 | 44 | 3.356 | 1101 | 11.8 | 1.0 | no signal; white box at the planet's period, snr 5.8 |
| 207141131 | 2 | 4.137 | 1008 | 8.2 | 6.6 | no signal; white best box 12.62 d, snr 37 |
| 219698776 | 14 | 4.661 | 1725 | 11.2 | 1.1 | no signal; white box at the planet's period, snr 7.3 |
| 230055368 | 22 | 1.434 | 1028 | 11.6 | 1.1 | no signal; white box at the planet's period, snr 6.4 |
| 271169413 | 11 | 3.965 | 1161 | 10.9 | 1.1 | no signal; white box at the planet's period, snr 7.1 |
| 277833995 | 8 | 2.298 | 1355 | 11.8 | 1.1 | no signal; white box at the planet's period, snr 5.9 |

Six of the nine are faint stars (Tmag 10.9–11.8) with quiet light curves, where the best box is the planet but its snr is 5.8–7.3 against a threshold of 7.1. Two of those (219698776 at 7.3 and 271169413 at 7.1) pass the white threshold and fall just below after the noise correction or the edge rule; this was not checked further. The other three are on variable stars.

### Flags on the 91 recovered

`VShaped` 2 (shape ratios 1.58 and 1.76), `TooDeep` 1. The `TooDeep` one, TIC 236387002, has a box depth of 4.9 % and a deepest event of 5.0 %: it is flagged by the new deepest-event rule. No planet carries `OddEvenMismatch` or `SecondaryEclipse` (0.2 on list B: 3 and 7).

## Unfiltered stars (sector 27)

9 stars get a periodic signal (3 flagged as likely binaries). 11 dips on 5 stars, 7 of them outside a periodic signal. 88 stars get nothing.

Every signal was plotted and labelled by eye (`validation/diagnosis/field-s27/`, `labels.json`). One sector, one inspection: these are judgments.

| Periodic signals | Count | Flagged as likely binary |
|---|---|---|
| Eclipsing binary | 1 | 1 |
| Variable star (pulsation folded) | 4 | 2 |
| Spurious | 3 | 0 |
| Unclear | 1 | 0 |
| Transit-like | 0 | — |

| Dips | Count |
|---|---|
| Part of an eclipse of the binary | 5 |
| Instrumental | 5 |
| Unclear | 1 |

The six signals a volunteer would see as planet candidates (no binary flag):

| TIC | P (d) | Depth (ppm) | snr | Noise factor | Transits | Label |
|---|---|---|---|---|---|---|
| 1776724 | 1.344 | 380 | 7.7 | 14.5 | 17 | variable: smooth sinusoid |
| 2211143 | 10.548 | 222 | 7.5 | 5.9 | 3 | spurious: slow trends, no dip at the epochs |
| 24694579 | 9.415 | 343 | 7.2 | 1.1 | 3 | spurious: noise, two epochs near edges |
| 29778225 | 1.410 | 2848 | 7.1 | 44.7 | 18 | variable: multi-periodic modulation |
| 30113151 | 1.371 | 570 | 10.0 | 2.7 | 16 | unclear: repeatable 0.06 % rounded dip, 0.25 d wide |
| 30504485 | 6.206 | 113 | 12.0 | 8.0 | 3 | spurious: events after momentum dumps, Tmag 2.5 (saturated) |

What this says:

- Compared with sector 14 under 0.2 (17 periodic signals, 43 dips outside transits), the unfiltered field is much cleaner: 9 and 7. The two fields are different stars, so the comparison is indicative; on sector 14 itself the 0.3 rules give 11 and 20 (`edge-choice.md`), but those rules were chosen on that sector.
- No dip is at an orbit edge, and no group of dips is shared between stars.
- Four of the six unflagged signals have snr between 7.1 and 7.7, right at the threshold; four sit on stars with a noise factor above 5. None looks like a transit by eye. The one labelled unclear (TIC 30113151) is the only one that repeats cleanly; it could be rotation, ellipsoidal modulation or a diluted binary, and it is too wide for a planet at that period.
- **Half of the field is noisy**: 51 of the 100 stars have a sector noise factor above 2 (median 2.1, largest 37), and 42 of the 88 stars with nothing reported are among them. Almost all are bright stars (Tmag 8–9) with large variability; the four noisiest look like γ Dor pulsators. On those stars "nothing found" means little: the injection test of 0.2 showed that a 5000 ppm transit can go unseen there.

## Injection and recovery (quiet stars C)

Recovered of 20 stars:

| depth \ period | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 ppm | 13 | 5 | 1 | 0 |
| 500 ppm | 20 | 19 | 15 | 9 |
| 1000 ppm | 20 | 20 | 20 | 16 |
| 2000 ppm | 20 | 20 | 20 | 16 |
| 5000 ppm | 20 | 20 | 20 | 18 |

Pooled, depth ≥ 1000 ppm and P ≤ 7 d: 180 of 180. At 12 d some injections are lost at every depth: with two or three transits in a sector, one of them often falls within 0.5 d of an orbit edge and no longer counts. That is the price of the edge rule (on list B, 2000 ppm at 12 d went from 15 to 11 of 20 between `edge_days` 0 and 0.5).

Single dips: 15, 20 and 20 of 20 at 1000, 2000 and 5000 ppm. No single-dip trial produced a periodic signal.

One of the 312 recovered injections is flagged (`VShaped`, shape ratio 1.304 against a limit of 1.3). None is flagged by `OddEvenMismatch` or `SecondaryEclipse` (0.2 on list B: 22 of 238).

These stars were selected with noise factor ≤ 2, so the numbers describe quiet stars only. 42 stars with nothing reported were excluded for a larger noise factor.

### Noisy stars (informative, not a criterion)

After the verdict, the same injections were run on the first 20 unfiltered stars of sector 27 with nothing reported and a sector noise factor above 2 (2.1 to 18.7): `validation/diagnosis/noisy-s27/`. These stars had already been looked at, so this is a measurement, not a test.

| depth \\ period | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 ppm | 1 | 0 | 0 | 0 |
| 500 ppm | 8 | 4 | 3 | 1 |
| 1000 ppm | 16 | 9 | 5 | 3 |
| 2000 ppm | 18 | 16 | 15 | 10 |
| 5000 ppm | 20 | 20 | 18 | 14 |

Pooled, depth ≥ 1000 ppm and P ≤ 7 d: 137 of 180 (76 %), against 180 of 180 on the quiet stars. Single dips of 2000 ppm or more: 21 of 40 (53 %), against 40 of 40. On the noisy half of a bright field the engine needs transits roughly two to five times deeper to find them.

## Agreement with astropy (set C)

10 of 10, none by the tie rule. Five stars have strong signals (snr 11–150) and agree in period, depth and snr. The other five have no signal above snr 10 in either search and pass on that ground alone; for those the test says little. The set is restricted to stars with noise factor ≤ 2, as the design note states and explains.

## Eclipsing binaries

32 recognised (found at the catalogue period or half of it, and flagged): 19 at the period, 13 at half. Flags on the 32: `TooDeep` 26, `OddEvenMismatch` 12, `SecondaryEclipse` 12, `VShaped` 2.

The other 18:

| Outcome | Count | What they are |
|---|---|---|
| Found at the period, not flagged | 11 | box depths 0.2–3.9 %; odd/even and secondary below threshold after the noise correction |
| No signal | 6 | see below |
| Found at another period, not flagged | 1 | TIC 4254645: 3.990 d against 4.039 d (1.2 % off) |

The six with no signal:

| TIC | Sector | P_cat (d) | Noise factor | White best box |
|---|---|---|---|---|
| 101462 | 11 | 4.174 | 3.5 | 7.18 d, snr 22 |
| 927579 | 7 | 6.071 | 1.1 | 7.72 d, snr 5.9 |
| 1129452 | 4 | 0.714 | 372.9 | 0.714 d (the binary), snr 2223 |
| 2595273 | 19 | 2.113 | 2.2 | 12.45 d, snr 51 |
| 5506314 | 9 | 8.254 | 1.9 | 11.91 d, snr 134 |
| 8766412 | 21 | 2.319 | 49.0 | 1.160 d (half the period), snr 305 |

What this says (the curves were not inspected; the reading is from the numbers):

- **Recognition rests on depth.** 26 of the 32 recognised binaries are flagged because the eclipse is deeper than 5 %. The shallower ones mostly pass as planets: 11 are found and not flagged.
- **Dividing the two vetting statistics by the noise factor has a cost here.** It removed the false flags on planets and injections (see above), but five of the 11 unflagged binaries have noise factors of 7 to 85, and two of them have secondary values of 4.3 and 4.5 after the division, against a limit of 5. The eclipses themselves raise the noise factor, which is measured on the whole curve.
- **Binaries that vary all the time are not reported at all.** TIC 1129452 and 8766412 have enormous white signals at the right period and noise factors of 373 and 49: the binary's own light curve is counted as noise. The same happened to a clear variable in 0.2. For a transit search this is defensible (it is not a transit), but the star should come out as "strongly variable", not as "nothing found".
- Three with no signal have a strong white box at a long, unrelated period (TIC 101462, 2595273, 5506314) and noise factors of 2–3.5; guess: one deep eclipse plus an epoch at an orbit edge, rejected by the two-event or edge rule. Not checked.

## What is established and what is not

Established on held-out data, for bright and faint planet hosts and for quiet bright stars:
- Planets are found (91 of 100) and are not called binaries (3 of 91).
- Injected transits of 1000 ppm or more with periods up to 7 d are found on quiet stars (180 of 180), and are not called binaries (1 of 312).
- One isolated event does not become a periodic candidate (0 of 60).
- Orbit edges no longer produce dips or periodic signals in a new sector.

Not established, or shown to fail:
- **Real eclipsing binaries are recognised only when deep**: 32 of 50.
- **About 5 signals per 100 bright stars are shown as planet candidates and are not** (variables, systematics, one unclear). Nearly all are at the detection threshold.
- **On noisy stars the engine sees little**, and half of a bright field is noisy by its own measure. Sensitivity there was not measured in this round.
- False signals on faint stars (Tmag > 10): never measured; all unfiltered stars are bright.
- Long periods: recovery at 12 d is 16–18 of 20 even at 2000–5000 ppm.

## Leads for the next version

Hypotheses from this report. Each needs a design note and new held-out data: sector 27, list C and the 50 binaries have now been looked at.

1. Measure the noise factor with the reported signal masked out, so that a binary's own eclipses do not count as noise. This would act on the binaries with no signal and on those just under the secondary threshold. It has to be weighed against the false flags it may bring back.
2. A separate label for stars whose variation is continuous and periodic (contact binaries, pulsators) instead of silence, using the sector noise factor and the white periodogram.
3. For signals near the threshold on stars with a large noise factor (four of the six unflagged ones), require more: a higher threshold when the noise factor is large, or a check that the fold looks like a box rather than a sinusoid.
4. A depth-independent binary test for shallow eclipses: the 11 unflagged binaries have depths of 0.2–3.9 %, the range of giant planets. With one sector this may not be separable; the limit should then be stated to volunteers rather than hidden.
5. False-signal rate on faint stars.
