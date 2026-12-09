# Validation report — engine 0.2

Engine `transit-core 0.2.0`, `Params::default()`. Run on 2026-12-09, release build, 6 jobs. The report for 0.1.0 is `REPORT-0.1.md`.

Design, changes and the pre-registered thresholds: `docs/superpowers/specs/2026-12-09-engine-0.2-false-alarms-design.md`. The thresholds were fixed before any of the data below was analysed and have not been changed.

**Outcome: the engine is not cleared for volunteers.** Three criteria pass, five are missed (two of them narrowly), one is still not measured.

## Verdict

| Criterion | Measured | Threshold | Verdict |
|---|---|---|---|
| Planets B recovered at the catalogue period | 93 of 100 | ≥ 85 | PASS |
| Recovered planets B flagged as likely eclipsing binaries | 11 of 93 (11.8 %) | ≤ 10 % | MISSED |
| Unfiltered stars with a periodic signal | 17 of 100 | ≤ 15 | MISSED |
| Dips on the unfiltered stars | 66 in 100 star-sectors | ≤ 50 | MISSED |
| Periodic injections, depth ≥ 1000 ppm and P ≤ 7 d | 160 of 180 (88.9 %) | ≥ 90 % | MISSED |
| Single injected dips, depth ≥ 2000 ppm | 33 of 40 (82.5 %) | ≥ 80 % | PASS |
| Single injected dips that become a periodic signal | 2 of 60 (3.3 %) | ≤ 5 % | PASS |
| Agreement with astropy, set B (white search) | 7 of 10 | 10 of 10 | MISSED |
| Eclipsing binaries recognised (Prša 2022) | — (VizieR unreachable) | ≥ 40 of 50 | NOT MEASURED |

## What changed from 0.1, on the data 0.1 was judged on

These numbers are on the stars the new rules were chosen with, so they are not evidence. They show only that the Rust engine does what the design says: it reproduces the Python replica on all 141 star-sectors (`validation/diagnosis/scripts/fidelity.py`).

| Measure | 0.1.0 | 0.2.0 |
|---|---|---|
| Bright sector-1 stars without a TOI that get a periodic signal | 21 of 41 | 2 of 41 |
| Dips on those stars | 83 | 12 |
| Known planets recovered (list A) | 93 of 100 | 91 of 100 |
| Recovered planets (list A) with `OddEvenMismatch` | 18 of 93 | 2 of 91 |
| Recovered planets (list A) flagged as likely binaries | 23 of 93 | 9 of 91 |
| Time per star, one thread (median) | 2.85 s | 1.87 s |

## Held-out data

- **Planets B**: `validation/targets/planets-b.csv`, the next 100 stars of the recipe of `planets.csv`. 54 different sectors (1 to 92). Results: `validation/results/planets-b.json`.
- **Unfiltered stars**: `validation/targets/field-s14.csv`, the first 100 stars of sector 14 with Tmag ≤ 10 and no TOI, in bucket order (226 candidates examined: 125 too faint, 1 in the TOI table). No filter on what the engine reports. Results: `validation/results/field-s14.json`.
- **Quiet stars B**: `validation/targets/quiet-b.csv`, the first 20 unfiltered stars on which the engine reports nothing. Results: `validation/results/inject-b.json` (seed 1).
- **Reference B**: `validation/targets/reference-b.csv`, the first 5 stars of planets B and of the unfiltered list.

```
naturae-transits validate planets --targets validation/targets/planets-b.csv --dir validation/data --out validation/results/planets-b.json
naturae-transits validate field --sector 14 --count 100 --dir validation/data --out validation/results/field-s14.json --targets-out validation/targets/field-s14.csv --quiet-out validation/targets/quiet-b.csv
naturae-transits validate inject --targets validation/targets/quiet-b.csv --dir validation/data --seed 1 --out validation/results/inject-b.json --selection validation/results/field-s14.json
uv run tools/reference/make_golden.py bls-list validation/targets/reference-b.csv crates/transit-core/tests/golden/reference-b
cargo test --release -p naturae-transits --test astropy_agreement -- --ignored --nocapture reference_b_set
```

## Known planets (list B)

93 recovered, 2 at an unrelated period, 5 with no signal. Relative period error of the 93: median 2.6e-4, largest 2.2e-3. Median 2.3 s per star.

### Misses (7)

"White snr" is the best box of the uncorrected search, for sectors with no reported signal.

| TIC | Sector | P_cat (d) | Depth (ppm) | Tmag | Engine |
|---|---|---|---|---|---|
| 98796344 | 4 | 5.359 | 2708 | 8.8 | no signal; white best box 1.389 d, snr 74 |
| 115524421 | 51 | 8.804 | 8360 | 11.6 | no signal; white best box 8.487 d, snr 25 |
| 117275513 | 44 | 4.689 | 1469 | 11.7 | no signal; white best box 4.683 d (the planet), snr 7.0 |
| 119638424 | 87 | 3.572 | 1300 | 11.3 | 7.012 d, snr 7.2, 2 transits |
| 146520535 | 32 | 4.328 | 1480 | 11.0 | 3.389 d, snr 14.0 |
| 164173105 | 16 | 3.073 | 10471 | 8.5 | no signal; white best box 0.586 d, snr 1531 |
| 166527623 | 11 | 6.959 | 4827 | 9.2 | no signal; white best box 1.417 d, snr 616 |

Not checked on the data. Guess for three of them (98796344, 164173105, 166527623): the star varies strongly, the uncorrected search locks on the variability, and after the noise correction nothing passes. A deep planet (1 %) is lost on 164173105. 0.1 would have reported the variability period instead, so these would be misses there as well.

### Flags on the 93 recovered

`SecondaryEclipse` 7, `OddEvenMismatch` 3, `VShaped` 3; 11 planets carry at least one. One more than the limit.

The detection snr is now corrected for correlated noise, but the two vetting statistics are not: `odd_even_sigma` and `secondary_snr` still use white errors. If both were divided by the star's noise factor, all 8 planets with `SecondaryEclipse` or `OddEvenMismatch` would fall below their thresholds, leaving 3 flagged of 93 (computed from the result file, after the fact; it is a lead, not a result). The 3 `VShaped` have shape ratios 1.33–1.45 against a limit of 1.3 and are untouched by that.

## Unfiltered stars (sector 14)

17 stars get a periodic signal, 10 of them flagged as likely binaries. 66 dips on 20 stars; 43 of the dips are outside the transits of a periodic signal. 73 stars get nothing.

Every signal was plotted and labelled by eye (`validation/diagnosis/field-s14/`, labels in `labels.json`). One sector, one inspection: these are judgments. The dips were labelled partly by rule (within 0.15 d of an orbit edge, or at a time shared with other stars).

| Periodic signals | Count | Flagged as likely binary |
|---|---|---|
| Eclipsing binary | 7 | 6 |
| Variable star (pulsation or rotation folded) | 3 | 2 |
| Spurious (orbit edges, gaps, one event, systematics) | 7 | 2 |
| Transit-like | 0 | — |

| Dips | Count |
|---|---|
| Part of an eclipse of a binary | 29 |
| Instrumental (orbit edge or shared between stars) | 33 |
| Stellar variability | 3 |
| Unclear | 1 |

What this says:

- The thresholds counted every signal, but 7 of the 17 periodic signals and 29 of the 66 dips are real eclipses. Of what is not real, 10 periodic signals and 37 dips remain: about 10 and 37 per 100 stars.
- **Six signals that are not real carry no binary flag**: the spurious TIC 10236432, 12339621, 13325866, 13869331 and 13252446 (this one has `NearGaps`), and the variable 13123877. A volunteer would see them as planet candidates. They are shallow (500–5000 ppm), have 2 or 3 transits (9 for the variable) and snr 7.4–20.
- **One clear eclipsing binary has no flag**: TIC 12029932, eclipses of 6–20 % every 5.28 d. The reported depth is 4.9 %, just under `depth_max` (5 %).
- **Orbit edges.** Every group of dips shared between stars lies within 0.1 d of the start or end of an orbit, and most spurious periodic signals have their events there. The 1-day sliding median bends at the edges of the data. The diagnosis on sector 1 had concluded that masking the edges helps little; on sector 14 the edges are the main source of false signals. That conclusion did not carry over.
- Noise factors on this field are much larger than on sector 1: up to 300 on the binaries and variables.

## Injection and recovery (quiet stars B)

Recovered of 20 stars:

| depth \ period | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 ppm | 6 | 0 | 0 | 0 |
| 500 ppm | 16 | 8 | 5 | 5 |
| 1000 ppm | 18 | 17 | 17 | 10 |
| 2000 ppm | 18 | 18 | 18 | 15 |
| 5000 ppm | 18 | 18 | 18 | 13 |

Pooled, depth ≥ 1000 ppm and P ≤ 7 d: 160 of 180. 18 of the 20 misses are on two stars, TIC 7584049 and TIC 7694175, where nothing is recovered at any depth. Both are multi-periodic pulsators with 0.5–1 % modulation near 0.9 d (by eye; guess: γ Dor type). The engine reports nothing on them, so the selection rule took them as quiet, but their noise factor is so large that a 5000 ppm transit does not pass. On the other 18 stars: 160 of 162.

Compared with sector 1 under 0.1 (`REPORT-0.1.md`), sensitivity at 500 ppm and at 12 d is clearly lower: 34 of 80 at 500 ppm against 74 of 80. Part is the price of the noise correction, part is that these stars are noisier. The two were not separated.

Single dips: 7, 15 and 18 of 20 at 1000, 2000 and 5000 ppm. Two of the 60 single-dip trials also produced a periodic signal (both at 1000 ppm); under 0.1 it was 58 of 60.

**Flags on injected transits.** 22 of the 238 recovered injections are flagged as likely binaries (`OddEvenMismatch` 18, `SecondaryEclipse` 8), although the injected transits are identical at every epoch and have no secondary. 16 of the 22 are on two stars with noise factors 10–17 (TIC 7618785, 7718560). Same cause as for the planets: the vetting statistics use white errors.

## Agreement with astropy (set B)

7 of 10, one of them by the tie rule (TIC 7584971). The three failures:

| TIC | Sector | What differs |
|---|---|---|
| 97921547 | 87 | same signal: period 2.1e-3 off (limit 2e-3), depth 14.8 % off, snr 15.3 % off |
| 98796344 | 4 | same period; depth 13.2 % off (limit 10 %) |
| 7584049 | 14 | astropy 0.887 d, engine 7.120 d (8 × 0.890); the pulsator above |

Guess for the first two: the engine measures depth against the median of the curve, astropy against the mean outside the box; on stars that vary the two levels differ. The third is a strongly variable star where a multiple of the pulsation period scores within 6 % of the best. None of the three is about a transit being found or lost. On the old set A the tie rule gives 10 of 10, but that rule was written for a star of that set.

## What is established and what is not

Established on held-out data:
- Planets are still found: 93 of 100 on a new list, with the corrected snr.
- One isolated event no longer becomes a periodic candidate (2 of 60 against 58 of 60).
- None of the 17 signals on the unfiltered stars looks like a transit by eye, but six that are not real would still be shown without a binary flag.

Not established:
- The false-signal rate. It went down a great deal on sector 1; on sector 14 it is about 10 spurious periodic signals and 37 spurious dips per 100 bright stars, mostly at orbit edges.
- The binary flags. They mark too many planets (11.8 %) and injected transits (9 %), and miss one obvious binary.
- Recognition of real eclipsing binaries: no measurement at all.
- Fainter stars (Tmag > 10) for false signals; all 100 unfiltered stars are bright.

## Leads for the next version

Each is a hypothesis from this report. Any of them needs a new design note and new held-out data (another sector, the next 100 planets), because sector 14 and list B have now been looked at.

1. Divide `odd_even_sigma` and `secondary_snr` by the noise factor.
2. Treat orbit edges explicitly: events and dips within a fixed distance of the start or end of a data segment should not count, or should be reported with a flag. The 1-day median at segment edges is the likely mechanism.
3. A binary test that does not depend on the fitted box depth staying under 5 % (TIC 12029932): for example the deepest event.
4. Stars with very large noise factors are a class of their own (pulsators, contact binaries). The engine is blind there; the report should say so for that star instead of saying "nothing found".
5. Choose quiet stars for injections by noise factor, not only by "nothing reported".
6. The eclipsing-binary test, when VizieR answers.
