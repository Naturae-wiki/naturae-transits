# Validation

This page explains how the engine is judged, what each version was judged on, and what the verdicts were. The full reports are in [`validation/`](../validation/): [`REPORT.md`](../validation/REPORT.md) (version 0.5), [`REPORT-0.3.md`](../validation/REPORT-0.3.md), [`REPORT-0.2.md`](../validation/REPORT-0.2.md) and [`REPORT-0.1.md`](../validation/REPORT-0.1.md). How the engine works is in [engine](engine.md); the commands are in [cli](cli.md).

**Current state.** Version 0.5 is the validated version. Verdict: **all twelve criteria pass**, the first version to do so, and so the first not held back by the rule below. The report lists limits the criteria do not cover (section "Version 0.5.0" below). Version 0.4 was never sent to the held-out test; 0.3 and earlier missed criteria. Version 0.6 (the joint search of consecutive sectors, behind `joint_consecutive`) missed one criterion of fifteen on 2026-12-23 ([`REPORT-0.6.md`](../validation/REPORT-0.6.md)) and is not used.

## The discipline

A search engine can be made to look good by choosing its rules and thresholds after seeing the answers. This project works against that in four ways. This is the basis of the numbers being believable.

1. **Thresholds are written before the data is looked at.** Each engine version has a design note in [`docs/superpowers/specs/`](superpowers/specs/) (in Italian) with a table of criteria and pass thresholds. The note is dated and fixed before the new data is analysed. The reports state that the thresholds were fixed before the data was analysed and have not been changed. For version 0.1 the thresholds were set in the phase-1 plan, which is not among the design notes in the repository.
2. **Each version is judged on data it has never seen.** Rules are chosen and tuned on data that has already been looked at. The verdict comes from new lists: new known planets, a new sector of unfiltered stars, new quiet stars for injection, new eclipsing binaries. Numbers measured on already-used data are labelled as not evidence. For example, the design note for 0.2 shows an improvement table "on the same data" and says it counts as no proof.
3. **The used sets are listed.** Every report names the target file of each set it used, and the target lists in [`validation/targets/`](../validation/targets/) record how each list was built (recipe, date, query). A set that has been judged on becomes tuning data for the next version, and the next version needs a new one.
4. **Selection rules are written down.** Where a parameter had to be chosen on seen data (for example `edge_days` in 0.3), the rule for choosing it was written in the design note first, and the table of the choice is kept ([`validation/diagnosis/edge-choice.md`](../validation/diagnosis/edge-choice.md)).

Other habits that follow: a verdict is "not cleared" while any criterion is missed or not measured, whatever the others say. A criterion that is met trivially is reported as such (version 0.1 reported a false-dip count that was zero by construction and gave the informative number beside it). Where a report guesses at a cause, it says "guess" and says what was checked.

## Which data each version used

Names: A is the first set (no letter in file names), then B, C, D. "Planets" are known planets from the NASA Exoplanet Archive TOI table; "unfiltered" stars are bright (Tmag at most 10) stars with a 2-minute light curve in a given sector and no TOI, taken in listing order with no filter on what the engine finds; "quiet" stars are unfiltered stars on which the engine finds nothing, used only for injection tests; "binaries" are eclipsing binaries from the Prsa et al. 2022 TESS catalogue.

| Version | Rules chosen and tuned on (already seen) | Held-out data it was judged on | Verdict |
| --- | --- | --- | --- |
| 0.1.0 | First version; no earlier data. | Planets A (`planets.csv`, 100); quiet stars A (`quiet.csv`, 20, sector 1, from 76 candidates); astropy reference set A (`reference.csv`, 10 stars); the 41 bright sector-1 stars without a TOI seen while building quiet stars A. Binaries: not measured. | Not cleared. 2 criteria missed, 1 not measured, 1 met only trivially. |
| 0.2.0 | Planets A and sector 1 (141 star-sectors in all), in a Python copy of the engine in `validation/diagnosis/`, plus a fidelity check that the Rust engine reproduces it. | Planets B (`planets-b.csv`, 100); unfiltered sector 14 (`field-s14.csv`, 100); quiet stars B (`quiet-b.csv`, 20); astropy reference B (`reference-b.csv`, 10). Binaries: not measured, catalogue unreachable. | Not cleared. 3 pass, 5 missed (two narrowly), 1 not measured. |
| 0.3.0 | Planets A and B, quiet stars A and B, sectors 1 and 14 (for choosing `edge_days`, and with labels of the sector-14 signals from the 0.2 inspection). | Planets C (`planets-c.csv`, 100); unfiltered sector 27 (`field-s27.csv`, 100); quiet stars C (`quiet-c.csv`, 20); astropy reference C (`reference-c.csv`, 10); binaries (`binaries.csv`, 50; first time measured for any version). | Not cleared. 9 pass, 2 missed. |
| 0.4.0 | Planets A, B and C; sectors 1, 14 and 27; binaries (`binaries.csv`). | None: on the already-used binaries it identified 36 of 50 (the criterion asks 40), so it was not sent to the test. | Not judged. |
| 0.5.0 | As 0.4; the two new rules were designed on the 14 binaries 0.4 missed, and whether each is on was chosen on the same already-used data. | Planets D (`planets-d.csv`, 100); unfiltered sector 40 (`field-s40.csv`, 100); quiet stars D (`quiet-d.csv`, 20); astropy reference D (`reference-d.csv`, 10); binaries B (`binaries-b.csv`, 50). Criteria and thresholds of the 0.4 design note, unchanged. | All twelve pass. |
| 0.6.0 | The joint search was measured on stars already used (prototype notes in `validation/diagnosis/joint-sectors-prototype/`). | Planets E (`planets-e.csv`, 42); unfiltered sectors 90 + 91 (`field-s90-91.csv`, 76); quiet stars E (`quiet-e.csv`, 11); binaries C (`binaries-c.csv`, 50); astropy set D with the parameter off. Short lists: thresholds in proportion. | 14 of 15 pass; missed: 4 unflagged periodic signals on 76 field stars (limit 3.8). Not used. |

## Verdicts

Counts are as printed in the reports.

### Version 0.1.0 (`REPORT-0.1.md`)

| Criterion | Measured | Threshold | Verdict |
| --- | --- | --- | --- |
| Agreement with astropy BLS | 9 of 10 | 10 of 10 | MISSED |
| Known planets recovered at the catalogue period | 93 of 100 | at least 90 | PASS |
| Recovered planets flagged as likely binaries | 23 of 93 | at most 10 (the report prints "10") | MISSED |
| Eclipsing binaries recognised | not measured (catalogue unreachable) | at least 40 of 50 | NOT MEASURED |
| Periodic injections, depth 1000 ppm or more, period 7 d or less | 180 of 180 | at least 90 % | PASS |
| Single-dip recovery, depth 2000 ppm or more | 40 of 40 | at least 80 % | PASS |
| False dips on clean star-sectors | 0 in 20 | at most 1 per 20 | PASS as written, trivially. On the 41 bright non-TOI candidates: 83 dips, 2.0 per star-sector. |

Also reported, not criteria: 21 of 41 bright stars without a TOI got a periodic signal, and 58 of 60 injected single dips also produced a periodic signal.

### Version 0.2.0 (`REPORT-0.2.md`)

| Criterion | Measured | Threshold | Verdict |
| --- | --- | --- | --- |
| Planets B recovered at the catalogue period | 93 of 100 | at least 85 | PASS |
| Recovered planets B flagged as likely binaries | 11 of 93 (11.8 %) | at most 10 % | MISSED |
| Unfiltered stars with a periodic signal | 17 of 100 | at most 15 | MISSED |
| Dips on the unfiltered stars | 66 in 100 star-sectors | at most 50 | MISSED |
| Periodic injections, depth 1000 ppm or more, period 7 d or less | 160 of 180 (88.9 %) | at least 90 % | MISSED |
| Single injected dips, depth 2000 ppm or more | 33 of 40 (82.5 %) | at least 80 % | PASS |
| Single injected dips that become a periodic signal | 2 of 60 (3.3 %) | at most 5 % | PASS |
| Agreement with astropy, set B | 7 of 10 | 10 of 10 | MISSED |
| Eclipsing binaries recognised | not measured | at least 40 of 50 | NOT MEASURED |

### Version 0.3.0 (`REPORT-0.3.md`)

| Criterion | Measured | Threshold | Verdict |
| --- | --- | --- | --- |
| Planets C recovered at the catalogue period | 91 of 100 | at least 85 | PASS |
| Recovered planets C flagged as likely binaries | 3 of 91 (3.3 %) | at most 10 % | PASS |
| Unfiltered stars with a periodic signal | 9 of 100 | at most 15 | PASS |
| Periodic signals without a binary flag, unfiltered stars | 6 of 100 | at most 5 | MISSED |
| Dips outside the transits of a periodic signal, unfiltered stars | 7 in 100 star-sectors | at most 25 | PASS |
| Periodic injections, depth 1000 ppm or more, period 7 d or less | 180 of 180 | at least 90 % | PASS |
| Recovered injections flagged as likely binaries | 1 of 312 (0.3 %) | at most 5 % | PASS |
| Single injected dips, depth 2000 ppm or more | 40 of 40 | at least 80 % | PASS |
| Single injected dips that become a periodic signal | 0 of 60 | at most 5 % | PASS |
| Agreement with astropy, set C | 10 of 10 | 10 of 10 | PASS |
| Eclipsing binaries recognised (Prsa 2022) | 32 of 50 | at least 40 | MISSED |

What 0.3 established on held-out data: planets are found and not called binaries; injected transits of 1000 ppm or more with periods up to 7 d are found on quiet stars; one isolated event does not become a periodic candidate; orbit edges no longer produce dips or periodic signals in a new sector.

What it did not establish: real eclipsing binaries are recognised only when deep (26 of the 32 recognised carry `TooDeep`; 11 were found at the right period without a flag; 6 gave no signal; 1 at another period). About 5 signals per 100 bright stars still show as planet candidates and are not real (variables, systematics), nearly all at the detection threshold. On noisy stars the engine sees little, and half of a bright field is noisy by its own measure. False signals on stars fainter than Tmag 10 were never measured. Recovery at 12 d is lower (16 to 18 of 20 even at 2000 to 5000 ppm).

### Version 0.5.0 (`REPORT.md`)

| Criterion | Measured | Threshold | Verdict |
| --- | --- | --- | --- |
| Planets D recovered at the catalogue period | 96 of 100 | at least 85 | PASS |
| Recovered planets D flagged as likely binaries | 5 of 96 (5.2 %) | at most 10 % | PASS |
| Planets D labelled periodic variable instead of recovered | 0 of 100 | at most 3 | PASS |
| Unfiltered stars with a periodic signal | 5 of 100 | at most 15 | PASS |
| Periodic signals without a binary flag, unfiltered stars | 1 of 100 | at most 5 | PASS |
| Dips outside the transits of a periodic signal, unfiltered stars | 3 in 100 star-sectors | at most 25 | PASS |
| Periodic injections, depth 1000 ppm or more, period 7 d or less | 179 of 180 (99.4 %) | at least 90 % | PASS |
| Recovered injections flagged as likely binaries | 1 of 321 (0.3 %) | at most 5 % | PASS |
| Single injected dips, depth 2000 ppm or more | 39 of 40 (97.5 %) | at least 80 % | PASS |
| Single injected dips that become a periodic signal | 1 of 60 (1.7 %) | at most 5 % | PASS |
| Agreement with astropy, set D | 10 of 10 | 10 of 10 | PASS |
| Eclipsing binaries B identified as non-planets at the catalogue period or half of it | 42 of 50 | at least 40 | PASS |

What 0.5 established on held-out data: the 0.3 results on planets, injected transits and single dips hold on a new sector and new lists, and now known eclipsing binaries are mostly identified as non-planets (42 of 50, all through a binary-flagged signal), while only one signal in 100 bright unfiltered stars shows as a planet candidate. By eye, that one signal and the three unmatched dips are instrumental (a one-day background pattern in sector 40, a momentum-dump step).

What it did not establish (the report's limits): sensitivity on noisy stars, which are 39 of the 90 sector-40 stars with nothing reported, is not covered by a criterion; 6 of the 50 binaries are unflagged signals at the right period, four of them on quiet stars, so a candidate still needs a catalogue cross-match and follow-up; the margin on binaries is small (42 against 40), and 4 of the 42 depend on rules written while looking at the previous list; all four missed planets have periods above 5 d, and periods beyond 12 d are barely tested; bit-identical digests are checked on Apple silicon and on x86_64 under emulation, not on Linux or Windows hardware; the masked noise factor stays well above 1 on clean stars with short-period deep signals, so the binary checks are less sensitive than intended. The sets of 0.5 are now used: a later version needs another sector, the next 100 planets and the next 50 binaries.

## What each criterion measures, and its weaknesses

The weaknesses are those the reports state.

- **Planets recovered.** Known planets from the TOI table with disposition CP or KP, depth at least 1000 ppm, period 0.6 to 10 d, Tmag below 12, one planet per star, one sector per star (the lowest with a 2-minute light curve). Recovered means the engine's periodic signal in that sector has a period within 1 % of the catalogue period. Half or double the period does not count. The list is of strong, short-period planets; it says nothing about shallow or long-period ones. The misses of 0.3 are mostly faint stars (Tmag 10.9 to 11.8) whose best box is the planet but whose `snr` is 5.8 to 7.3 against a threshold of 7.1.
- **Recovered planets flagged as binaries.** Counts recovered planets with any of `OddEvenMismatch`, `SecondaryEclipse`, `VShaped`, `TooDeep` or, since engine 0.5, `PhaseLocked`. Some flags are right for real planets (hot Jupiters with occultations; grazing planets), so a threshold of zero would be wrong; the limit is 10 %.
- **Unfiltered stars with a periodic signal, and signals without a binary flag.** Unfiltered stars are not stars without signals: they include real variables and eclipsing binaries, so the limits are above zero (15 and 5 per 100). Each reported signal is plotted and labelled by eye (astrophysical, spurious, unclear). The labels are one inspection of one sector, and are judgments; they are reported as information, not as criteria. "Without a binary flag" is what a volunteer would see as a planet candidate. Only bright stars (Tmag 10 or less) are covered. In 0.3 the six signals without a flag were labelled: 2 variable, 3 spurious, 1 unclear; four of them have `snr` of 7.1 to 7.7, right at the threshold (the report's text says five; its table shows four).
- **Dips outside the transits of a periodic signal.** Version 0.2 counted all dips (at most 50 in 100 star-sectors). That counted real eclipses of binaries, 29 of 66 in sector 14, so 0.3 counts only dips outside periodic transits (at most 25).
- **Periodic injections.** A trapezoid transit (flat bottom, ingress and egress of a tenth of the duration each) is multiplied into the raw flux of 20 quiet stars, at depths 200, 500, 1000, 2000, 5000 ppm and periods 1, 3, 7, 12 d, with duration 0.1 x P^(1/3) d. The engine runs from cleaning on. Recovered means a periodic signal within 1 % of the injected period. The pooled criterion covers depth at least 1000 ppm and period at most 7 d (9 cells of 20 stars, 180 trials). Weaknesses: quiet stars only, with no competition for the one periodic slot per sector, so recovery on variable stars is lower; one seed and 20 trials per cell; since 0.3 the quiet stars must also have sector noise factor of 2 or less, because in 0.2 two pulsating stars taken as quiet caused 18 of the 20 misses. Low-depth and long-period cells are not in the criterion.
- **Injections flagged as binaries.** The injected transits are identical at every epoch and have no secondary, so any binary flag is a false flag. In 0.2 this was 22 of 238, which showed the vetting statistics used white errors.
- **Single dips injected.** One 4 h trapezoid of 1000, 2000 or 5000 ppm per trial, at a random time at least 1 d from the ends and from any gap. Recovered means a dip within 0.05 d of the injected centre. The criterion covers depth 2000 ppm or more.
- **Single dips that become a periodic signal.** Counts trials where the lone dip creates a periodic signal. In 0.1 this was 58 of 60.
- **Planets labelled variable instead of recovered (engine 0.4).** Planets whose sector carries a periodic-variable label and no recovered signal: at most 3 of 100. For other list sizes the code applies both readings (at most 3, and at most 3 per 100).
- **Agreement with astropy.** Ten stars (five planet hosts, five unfiltered stars). The reference is astropy's `BoxLeastSquares` on the engine's own period grid and duty-cycle cap, generated by `tools/reference/make_golden.py`. When astropy's best `snr` is at least 10, the engine's peak must match in period (within 2e-3, or twice or half), depth (10 %) and `snr` (15 %); when both are below 10 the star agrees. A tie also counts: the engine's best box at astropy's best period has at least 95 % of the engine's own best `snr`. Weaknesses: only the white search is compared, not the noise correction; in set C five of the ten stars have no signal above `snr` 10 and pass on that ground alone; sets B and C are restricted so the stars have little variability (C: sector noise factor 2 or less), because the engine measures depth against the median and astropy against the mean outside the box, which differ on variable stars. The tie rule was written for a star of set A. Set D (`reference_d_set`, used for engine 0.5) requires every star to have sector noise factor 2 or less, checked by the test; in 0.5 all ten were between 1.00 and 1.73 and none agreed by the tie rule.
- **Eclipsing binaries recognised.** Fifty binaries from the Prsa 2022 catalogue (VizieR `J/ApJS/258/16`), period 0.6 to 10 d, one ephemeris per star, first 50 by TIC with a 2-minute file, excluding stars used in any earlier list. Recognised means a periodic signal at the catalogue period or half of it (within 1 %) with a binary flag. In 0.3 the catalogue was read from the CfA mirror of VizieR because the Strasbourg site was unreachable. The report did not inspect the curves; its readings come from the numbers. The pass limit depends strongly on the depth of the eclipses, since `TooDeep` carries most of the recognition. Since engine 0.4 the criterion is "identified as a non-planet at the catalogue period": a binary-flagged signal or a periodic-variable label at the period or half of it, at least 40 of 50; "recognised" is kept as information. Quiet stars for injection, since 0.4, also need no periodic-variable label.

## How to reproduce each run

Commands are copied from the reports. Each needs downloaded light curves under `validation/data/` (the `--dir`; missing files are downloaded from the public TESS bucket). `validation/data/` is not tracked. `validate field` also fetches the TOI table from the NASA Exoplanet Archive. Use a release build: `cargo build --release`, then `./target/release/naturae` (written `naturae` below; until December 2026 the program was called `naturae-transits`, as in the reports). The commands use the current source. The stored results in [`validation/results/`](../validation/results/) were made by the engine version of each report; to reproduce a given report's numbers, build the commit whose engine reports that version string. Running them on this branch now gives output from engine 0.5.

**Version 0.1** (`planets.csv`, `quiet.csv`, `reference.csv`):

```
naturae validate planets --targets validation/targets/planets.csv --dir validation/data --out validation/results/planets.json
naturae validate quiet --dir validation/data --out validation/targets/quiet.csv --candidates validation/results/quiet-candidates.json
naturae validate inject --targets validation/targets/quiet.csv --dir validation/data --seed 1 --selection validation/results/quiet-candidates.json --out validation/results/inject.json
cargo test -p naturae-transits --test astropy_agreement -- --ignored --nocapture
```

**Version 0.2** (set B):

```
naturae validate planets --targets validation/targets/planets-b.csv --dir validation/data --out validation/results/planets-b.json
naturae validate field --sector 14 --count 100 --dir validation/data --out validation/results/field-s14.json --targets-out validation/targets/field-s14.csv --quiet-out validation/targets/quiet-b.csv
naturae validate inject --targets validation/targets/quiet-b.csv --dir validation/data --seed 1 --out validation/results/inject-b.json --selection validation/results/field-s14.json
uv run tools/reference/make_golden.py bls-list validation/targets/reference-b.csv crates/transit-core/tests/golden/reference-b
cargo test --release -p naturae-transits --test astropy_agreement -- --ignored --nocapture reference_b_set
```

**Version 0.3** (set C and binaries):

```
naturae validate planets --targets validation/targets/planets-c.csv --dir validation/data --out validation/results/planets-c.json
naturae validate field --sector 27 --count 100 --dir validation/data --out validation/results/field-s27.json --targets-out validation/targets/field-s27.csv --quiet-out validation/targets/quiet-c.csv
naturae validate inject --targets validation/targets/quiet-c.csv --dir validation/data --seed 1 --out validation/results/inject-c.json --selection validation/results/field-s27.json
naturae validate binaries --targets validation/targets/binaries.csv --dir validation/data --out validation/results/binaries.json
uv run tools/reference/make_golden.py bls-list validation/targets/reference-c.csv crates/transit-core/tests/golden/reference-c
cargo test --release -p naturae-transits --test astropy_agreement -- --ignored --nocapture reference_c_set
```

`make_golden.py` is run with `uv`, uses the debug binary (`cargo build -p naturae-transits` first) and needs astropy and numpy (declared in the script). The `validate` commands print each criterion as PASS or MISSED and write a JSON file. The source says every run is a measurement and completes whatever the counts are. The thresholds in the code are those of the held-out validation notes (since engine 0.4 the module comment names the 0.4 note).

**Version 0.4.** Not run on held-out data.

**Version 0.5** (set D and binaries B). The report gives no commands; these follow the pattern above with the file names it lists:

```
naturae validate planets --targets validation/targets/planets-d.csv --dir validation/data --out validation/results/planets-d.json
naturae validate field --sector 40 --count 100 --dir validation/data --out validation/results/field-s40.json --targets-out validation/targets/field-s40.csv --quiet-out validation/targets/quiet-d.csv
naturae validate inject --targets validation/targets/quiet-d.csv --dir validation/data --seed 1 --out validation/results/inject-d.json --selection validation/results/field-s40.json
naturae validate binaries --targets validation/targets/binaries-b.csv --dir validation/data --out validation/results/binaries-b.json
uv run tools/reference/make_golden.py bls-list validation/targets/reference-d.csv crates/transit-core/tests/golden/reference-d
cargo test --release -p naturae-transits --test astropy_agreement -- --ignored --nocapture reference_d_set
```

## Lessons the reports record

Each version's report ends with leads for the next, and each was turned into the next design note: the noise factor and two-event rule (0.2), edges and noise-corrected binary checks (0.3), masked noise and the periodic-variable label (0.4), the secondary eclipse at any phase and `PhaseLocked` (0.5). Leads still open after 0.5: a higher bar for signals near the threshold on noisy stars, the binaries that still look like planets in one sector, a false-signal rate on faint stars, a wider noise mask, and a check of the pinned digests on Linux and Windows hardware.
