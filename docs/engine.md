# How the engine works

This page describes `transit-core`, the engine library. It is written for a reader who knows physics and statistics but not astronomy. Every term is explained where it first appears.

Version note. The source on this branch says `transit-core 0.5.0`, and 0.5 is the validated version: on held-out data it passed all twelve criteria ([validation](validation.md)). Version 0.3 was the last version judged before it, and missed two criteria. Version 0.4 added a masked noise factor for the binary checks and a "periodic variable" label; its defaults were chosen on already-seen data, but it was not sent to the held-out test, because on the list of 50 known binaries it identified only 36 (the criterion asks 40). Version 0.5 adds two binary checks. Both versions are summarised in section 11; the parts they change are marked **0.4** or **0.5** below.

## What goes in and what comes out

The input is the light curve of one star: the star's brightness measured every 2 minutes for about 27 days (one TESS "sector"), possibly for several sectors. The files are SPOC light-curve files in FITS format, read from the public TESS archive. The engine reads four columns: `TIME`, `PDCSAP_FLUX`, `PDCSAP_FLUX_ERR` and `QUALITY`. PDCSAP is the flux after the mission pipeline has removed most instrument trends. Time is in BTJD (days). The engine has its own small FITS reader.

Each sector is analysed on its own. For each sector the engine reports at most one periodic signal, up to five single dips, and, since 0.4, at most one periodic-variable label. The report also stores the SHA-256 of every input file, the engine version and the exact parameters.

## 1. Cleaning

Code: `prepare.rs`. Steps, in this order:

1. Keep only rows with `QUALITY == 0` and finite time, flux and error. Rows with a quality flag set by the mission (for example around momentum dumps, when the spacecraft's reaction wheels are reset) are dropped.
2. If fewer than `min_points` (500) rows remain, the sector is `InsufficientData` and nothing else is done.
3. Divide flux and errors by the median flux, so the curve is around 1.
4. Remove slow trends. For every point, take the median flux of all points within half a window on each side (`detrend_window_days` = 1 day, so +/- 0.5 day) and divide by it. A transit lasts hours, so it survives; a drift lasting days does not. The window is a sliding median, which resists short dips.
5. Clip upward outliers: remove points above 1 + 5 sigma, where sigma = 1.4826 x the median of |flux - 1| (a robust standard deviation). Only upward: downward points may be transits.
6. If fewer than 500 points remain, the sector is `InsufficientData`.

**0.5.** The curve after step 3 (quality cut and normalisation, no sliding median, no clip) is kept beside the cleaned curve. Only the `PhaseLocked` check (section 5) reads it; everything else uses the cleaned curve as before.

Known weakness. The sliding median has data on one side only at the start and end of every data segment, and it bends there. This is the main source of false signals at orbit edges; see section 6.

## 2. The box search

Code: `bls.rs`. A transit is modelled as a box: flux lower by `depth` for a time `duration`, repeating every `period`. The box least squares (BLS) method tries many periods, folds the curve at each one, and finds the box position and length that lowers the flux most.

- **Period grid.** From `period_min_days` (0.5 d) up to half the sector baseline (so at least two transits can fit). The grid is uniform in frequency, with step `df = d_min / baseline^2`, where `d_min` is the shortest box (3 bins x 20 min = 1 h). Fixed step in frequency keeps the phase drift of a transit at the shortest duration to about one duration across the baseline. A longer baseline gives a finer and longer grid.
- **Folding.** For each period the time axis is folded into bins of `bin_minutes` (20 min). Points are summed per bin with weight `w = 1/flux_err^2`.
- **Boxes.** For each duration in `duration_bins` (3, 4, 6, 9, 12, 18 bins = 1 h, 1 h 20, 2 h, 3 h, 4 h, 6 h) and each start bin, the depth is the weighted mean deficit against the median flux, `depth_err = sqrt(1/sum w)`, and `snr = depth / depth_err`. Boxes longer than `max_duty_cycle` (15 %) of the period are skipped.
- **Score.** The best `snr` of a period is its score. The peak is the best score; ties go to the shortest period, then the shortest duration, then the earliest start. The engine also reports `sde`, which compares the peak with the mean and standard deviation of all scores. No threshold uses `sde`.

`bls::search` is the plain "white" search. It is kept unchanged because the validation compares it with astropy's `BoxLeastSquares` on the same grid.

## 3. The noise factor

"White noise" means each point has an independent error. The `snr` above assumes it: it treats the points in the box as independent measurements. Real stars do not behave that way. Brightness varies on scales from an hour to a day (granulation, rotation, pulsation, instrument systematics). Neighbouring points are correlated, so the box depth fluctuates more than `depth_err` says, and many noise bumps look like significant transits. This is why the plain `snr` fails on real stars: in version 0.1 half of the bright stars without a known planet got a periodic signal.

The fix is the **noise factor** `F` (code: `noise.rs`). For a box duration `D`:

1. Centre a box of length `D` on every point of the cleaned curve. Boxes with fewer than `noise_min_points` (5) points are dropped. For each, compute `snr = depth / depth_err`.
2. `F(D) = max(1, 1.4826 x median(|snr - median(snr)|))`.

If the noise were white, those `snr` values would have a standard deviation of 1 and `F` would be 1. If the noise is correlated, the spread is wider, and `F` is the factor by which. The median absolute deviation is used so that real transits, which are rare outliers, do not inflate it. The floor at 1 means the engine never claims more significance than white noise would.

Where it is used:

- **Detection.** For each box duration, the best white peak's `snr` is divided by `F` at that duration. The peak with the highest corrected `snr` wins and is reported only if the corrected `snr` is at least `periodic_snr_min` (7.1). `PeriodicSignal.snr` is the corrected value; `snr_white` and `noise_factor` are stored beside it.
- **Single dips**, with `F` of the dip's duration.
- **Binary checks** (`odd_even_sigma`, `secondary_snr`, section 5), since 0.3.
- **Sector summary.** `SectorSummary.noise_factor` is `F` for a 2-hour box (1 if the sector is not analysable). It tells you how well the engine can see on this star. On the held-out field of sector 27, half of the 100 bright stars had a sector noise factor above 2 (median 2.1, largest 37). On such stars "nothing found" means little.

**0.4: masked noise factor.** `F` is measured on the whole curve, so the transits or eclipses of the signal itself raise it. Version 0.4 adds a masked `F`: the same statistic, leaving out windows whose centre lies within one duration of a transit of the candidate (`MaskedPrimary`), and optionally also near half phase (`MaskedBoth`, vetting only). Two parameters choose it: `detection_noise` (`Whole` or `MaskedPrimary`) and `vetting_noise` (`Whole`, `MaskedPrimary`, `MaskedBoth`). If fewer than `noise_min_windows` (100) windows remain, the unmasked `F` is used. The choice was made on already-seen data by the rule of the design note ([`validation/diagnosis/choice-0.4.md`](../validation/diagnosis/choice-0.4.md)): **`detection_noise` = `Whole`** (the masked detection added unflagged false signals on sector 14) and **`vetting_noise` = `MaskedBoth`**. So the detection `snr` is as in 0.3, and the binary checks are divided by `F` measured without the windows around the primary and around half phase (`vetting_noise_factor` in the report). The mask is one duration wide, narrower than the halo the sliding median leaves around a deep eclipse, so the checks remain somewhat less sensitive than intended on clean stars (estimated 10 to 25 %).

## 4. The two-event rule and orbit edges

Code: `events.rs`, `edges.rs`.

An **event** is one transit epoch of the chosen box: all points of one passage in the box. For each, the engine computes the number of points, the **cover** (points found over points expected at the 2-minute cadence, `cadence_minutes`), and the depth and `snr` with the same weights.

A periodic signal is accepted only if the **two-event rule** holds. Among events with cover of at least `event_cover_min` (0.5), sorted by `snr`, there must be at least two, the strongest must have positive depth, and the second must have at least `event_depth_ratio_min` (0.5) of its depth. Without this rule, one strong dip plus any epoch about one period away makes a "two-transit signal". Version 0.1 turned 58 of 60 injected single dips into periodic signals this way. An isolated event is left to the single-dip search.

**Orbit edges.** TESS records in orbits of about 13.7 days with a data gap between them. A **segment** is a run of the cleaned curve with no step longer than `segment_gap_days` (0.5 d). An event or dip is "at an edge" when its centre is within `edge_days` (0.5 d) of the start or end of a segment. Edge events do not count for the two-event rule, and edge dips are discarded before the single-dip choice. The points themselves are not removed; they still count in `F`, the period grid and the checks. The reason: near a segment edge the 1-day median sees data on one side only and bends the curve, producing false dips. On sector 14 under version 0.2, almost all shared false dips and most spurious periodic signals sat there. The value 0.5 was chosen among 0, 0.1, 0.25 and 0.5 by a rule written beforehand ([`validation/diagnosis/edge-choice.md`](../validation/diagnosis/edge-choice.md)). The cost: with two or three transits in a sector, one often falls near an edge and is lost, so recovery at 12 d is lower (16 to 18 of 20 on quiet stars even at 2000 to 5000 ppm).

## 5. Vetting checks and flags

Code: `vet.rs`. After a periodic signal is accepted, the engine measures several properties and sets flags. A flag is a warning, not a rejection: the signal stays in the report. Four flags in the table below point to an eclipsing binary (two stars orbiting each other, so that one passes in front of the other); 0.5 adds a fifth, `PhaseLocked` (end of this section). `PeriodicSignal::likely_eclipsing_binary()` is true if any of them is set. The statistics below are measured against the median level with the same weights as the search.

| Flag | What it means | When it is wrong |
| --- | --- | --- |
| `OddEvenMismatch` | Odd-numbered transits are deeper or shallower than even-numbered ones. In a binary with two similar stars, the search can lock onto half the true period and the two eclipses then alternate. The statistic is `odd_even_sigma`: for each event, remove it, take the difference of the pooled odd and even depths over the other events, divide by its white error, and keep the smallest of these values. It is then divided by the vetting noise factor. The flag is set above `odd_even_sigma_max` (3). Leaving one event out stops a single odd transit from setting it. | A strong planet can show a few per cent difference from box placement on the 20-minute grid, period error, or one bad transit. Before 0.2 this flagged 18 of 93 known planets. A signal with two events cannot carry this flag (use `FewTransits`). Binaries with nearly equal eclipses are missed when the noise correction is strong. |
| `SecondaryEclipse` | A dip at half phase, where an eclipsing binary's second eclipse falls. `secondary_snr` is the white `snr` of a box at phase 0.5, divided by the vetting noise factor. Flag above `secondary_snr_max` (5). | Very hot giant planets really do show a small dip when they pass behind the star (an occultation). KELT-9, KELT-20 and WASP-121 were flagged in version 0.1. |
| `VShaped` | `shape_ratio` is the depth of the central half of the box divided by the depth of the whole box. A flat-bottomed planet transit gives about 1. A V-shaped eclipse is deeper in the middle. Flag above `shape_ratio_max` (1.3). | Grazing planets, which only clip the star's edge, are also V-shaped. TOI-564 and K2-31 were flagged in version 0.1. Noise in short boxes can push the ratio over 1.3: one injected transit was flagged with 1.304. |
| `TooDeep` | The box depth, or the depth of the deepest event with cover of at least `event_cover_min`, is above `depth_max` (5 %). Planets rarely block that much light. The deepest-event test was added in 0.3 because a clear binary (TIC 12029932) had a box depth of 4.9 % but eclipses of 6 to 20 %. | Giant planets on small stars can be deeper than 5 %. The test misses shallow binaries (0.2 to 3.9 %), which look like giant planets. In 0.3 this flag accounts for 26 of the 32 recognised binaries. |
| `NearGaps` | More than `gap_fraction_max` (0.5) of the transit epochs lie near a data gap: a gap longer than `gap_hours` (0.5 h) touches the transit window, the window has no points, or it reaches outside the curve. The signal may come from the gap, not the star. | A real planet whose transits happen to fall near gaps. Not a binary flag. |
| `FewTransits` | Fewer than `min_transits` (2) epochs hold at least 3 points in the box. Not a binary flag. | A real planet at long period with only one or two transits in the sector. |

`n_transits` counts epochs with at least 3 points in the box. It does not apply the edge rule or the cover test.

Other reported numbers: `odd_depth` and `even_depth` (pooled), `secondary_depth`, `gap_fraction`, `max_event_depth`, and `vetting_noise_factor` (the `F` used for the two binary checks).

**0.5: two more binary checks**, each switched on or off by a parameter (`secondary_anywhere`, `phase_locked`). A check that is off leaves its fields `null` and changes nothing else. They come from the diagnosis of the 14 known binaries that 0.4 missed ([`validation/diagnosis/binaries-0.4/README.md`](../validation/diagnosis/binaries-0.4/README.md)).

- **Secondary eclipse at any phase** (code: `anywhere.rs`). In an eccentric orbit the second eclipse is not at phase 0.5, so the half-phase box misses it. Boxes of the signal's duration `d` are placed on a phase grid with step `d/(4P)`, keeping only centres at least `2d` from the primary. Boxes holding less than half the median box weight of the grid are skipped (a box over a data gap). For each box the white `snr` is recomputed leaving out one transit epoch at a time, and the smallest value is kept, so a single dip in one epoch cannot make a secondary; a box needs at least two epochs. The largest value over the grid, divided by the vetting noise factor, is `secondary_anywhere_snr` (its phase, in units of the period from `t0`, is `secondary_anywhere_phase`). Above `secondary_snr_max` (5) it sets the existing `SecondaryEclipse` flag. The half-phase check is unchanged. Cost: one sort of the points by phase and about four box tests per point, plus `4 x span / d` epoch sums; not grid times points.
- **`PhaseLocked`** (code: `phase_locked.rs`), a new binary flag. Close binaries vary all the time with the orbit: the stars are stretched (ellipsoidal variation, two maxima per orbit), one heats the side of the other (reflection), or spots rotate in step with the orbit. The 1-day sliding median removes this, so the check reads the curve before detrending (section 1). It folds that curve at the signal's period, leaves out the points within one duration of phase 0 and 0.5 (the eclipses), splits the curve at its largest gap into two parts (the two TESS orbits) and takes weighted means in `phase_locked_bins` (10) equal phase bins, per part and pooled. It is evaluated only if every pooled bin holds points and each part spans at least `phase_locked_min_cycles` (2) periods. `phase_locked_corr` is the Pearson correlation of the two parts' bin means over the bins filled in both (at least `phase_locked_min_common_bins`, 6): a variation locked to the orbit repeats in both parts, while drifts, spots that evolve and noise do not. `phase_locked_amplitude` is the largest minus the smallest pooled mean. The flag is set when `corr >= phase_locked_corr_min` (0.8) and `amplitude >= phase_locked_amp_ratio_min` (0.5) x the box depth. When it cannot be evaluated both fields are `null`.

| Flag | What it means | When it is wrong |
| --- | --- | --- |
| `PhaseLocked` (0.5) | A variation at the orbital period, the same in both halves of the sector and at least half as large as the transit. | A planet around a star whose spots or tidal distortion are synchronised with the orbit gets it too. The planet lists used so far hold no such star, so this cost is not measured. |

With these, `likely_eclipsing_binary()` is true if any of `OddEvenMismatch`, `SecondaryEclipse`, `VShaped`, `TooDeep` or `PhaseLocked` is set.

The design note also planned a check for coincidence with momentum dumps. The engine has no such flag; flagged-quality rows are already dropped in cleaning and `NearGaps` covers gaps.

## 6. Single dips

Code: `dips.rs`. This search finds one dip that does not repeat. That is the likeliest signal for a planet with a long period, where only one transit falls in a sector.

For each trial duration in `single_durations_hours` (1, 2, 3, 4, 6, 8 h), a box is centred on every point (the same series as the noise factor). Its `snr` is divided by `F` of that duration. Candidates at an orbit edge are dropped. Those with corrected `snr` of at least `single_snr_min` (8) are sorted best first; each is kept unless it overlaps a kept dip, up to `max_single_dips` (5). Each dip stores depth, errors, both `snr` values, `noise_factor`, point count, `shape_ratio`, `near_gap` (a data gap close by) and `matches_periodic` (the dip lies inside a transit of the sector's periodic signal).

Dips inside the transits of a periodic signal are normal: they are the transits seen again. The validation counts only dips outside them as "extra".

## 7. Periodic-variable label (0.4)

Some stars vary all the time and periodically: contact binaries, pulsators. There the noise factor becomes very large (373 and 49 on two examples) and the engine reports nothing, although the white search sees the signal at the right period with `snr` 2223 and 305. Version 0.4 adds a label, `PeriodicVariable { sector, period_days, snr_white, amplitude, n_events }`, so such a star is shown as "strongly variable" and not "nothing found". It is not a planet candidate.

A sector gets it when it has no periodic signal and: the best white box has `snr_white` of at least `variable_snr_min`; at least `variable_min_events` (5) of its events have cover of at least `event_cover_min` and are away from orbit edges; and at least 80 % of those events have depth of at least half the median event depth (the variation repeats every cycle). `variable_min_events` is 5. `variable_snr_min` was chosen from 30, 100 and 300 by the rule of the 0.4 design note (the smallest value giving no label to any star of sectors 1, 14 and 27 with sector noise factor 2 or less): **30** ([`validation/diagnosis/choice-0.4.md`](../validation/diagnosis/choice-0.4.md)). A label at the catalogue period, or half of it, counts as "identified as a non-planet" in the binary validation.

## 8. The report and its digest

Code: `analyze.rs`, `types.rs`. `analyze(files, params)` returns a `Report` with: `algorithm` (the version string), `params` (every parameter used), `tic`, `sectors` (sector, SHA-256 of the file, status, point count, baseline, noise factor), `periodic`, `dips` and `variables` (the last since 0.4). Each periodic signal carries, since 0.5, `secondary_anywhere_snr`, `secondary_anywhere_phase`, `phase_locked_corr` and `phase_locked_amplitude` (`null` when the check is off or cannot be evaluated). Sectors are sorted before work starts, so the order of the files does not matter. Two files of the same sector, or files of two stars, are an error.

`Report::canonical_json()` is the compact JSON in fixed field order. `Report::digest()` is the SHA-256 of that text. The program prints the digest after each analysis. Two runs agree if the digests agree.

## 9. Determinism rules

The goal is the same report, bit for bit, on any machine. A server must be able to recompute a client's result a year later and get the same digest. The rules in `transit-core`:

- No input or output and no threads inside the library. Bytes in, report out. (The command-line program runs several stars in parallel, but each star is analysed on one thread.)
- 64-bit floats everywhere. Sums run in a fixed order (index order); no parallel reductions.
- Only exactly rounded operations: `+ - * /`, `sqrt`, `floor`, `round`, `abs`, `rem_euclid`, comparisons. No `sin`, `exp` or `ln`, whose results can differ between platforms.
- Sorting and ties use `total_cmp` with fixed tie rules (lowest period, lowest duration, earliest epoch). Random numbers (used only in tests and validation) come from a fixed generator, splitmix64, with explicit seeds.
- The parameters travel in the report, and the version string is in every report. Test fixtures pin the digest and are regenerated whenever the version changes.

The aim stated in the design is bit-identical results; if that fails between platforms, the comparison should use a declared tolerance. CI runs the tests on Linux, macOS and Windows. The validation reports do not include a cross-platform comparison of digests.

## 10. Parameters

Read from `Params::default()` in `crates/transit-core/src/types.rs`. The command-line program accepts a JSON file with every field (see [cli](cli.md)); unknown or missing fields are refused. Rows marked "0.4" or "0.5" are new in those versions.

| Parameter | Default | Meaning |
| --- | --- | --- |
| `min_points` | 500 | Fewest usable points for a sector to be analysed. |
| `detrend_window_days` | 1.0 | Width of the sliding median used to remove trends. |
| `clip_sigma` | 5.0 | Upward clip, in robust sigma. |
| `period_min_days` | 0.5 | Shortest period searched. |
| `bin_minutes` | 20.0 | Phase bin width in the box search. |
| `duration_bins` | 3, 4, 6, 9, 12, 18 | Box durations, in bins (1 h to 6 h). |
| `max_duty_cycle` | 0.15 | Longest box as a share of the period. |
| `periodic_snr_min` | 7.1 | Least corrected `snr` of a periodic signal. |
| `single_durations_hours` | 1, 2, 3, 4, 6, 8 | Durations tried for single dips. |
| `single_snr_min` | 8.0 | Least corrected `snr` of a single dip. |
| `max_single_dips` | 5 | Most single dips per sector. |
| `gap_hours` | 0.5 | A step between points longer than this is a gap (for `NearGaps`, `near_gap`). |
| `odd_even_sigma_max` | 3.0 | `OddEvenMismatch` above this. |
| `secondary_snr_max` | 5.0 | `SecondaryEclipse` above this. |
| `shape_ratio_max` | 1.3 | `VShaped` above this. |
| `depth_max` | 0.05 | `TooDeep` above this (fraction of flux). |
| `gap_fraction_max` | 0.5 | `NearGaps` above this share of epochs. |
| `min_transits` | 2 | `FewTransits` below this. |
| `event_cover_min` | 0.5 | Least cover for an event to count. |
| `event_depth_ratio_min` | 0.5 | Second-strongest event over strongest, least depth ratio. |
| `cadence_minutes` | 2.0 | Nominal cadence, for expected point counts. |
| `noise_min_points` | 5 | Fewest points in a window of the noise series. |
| `segment_gap_days` | 0.5 | A longer step ends a segment. |
| `edge_days` | 0.5 | Distance from a segment end that counts as an edge; zero or not finite and positive disables the rule. |
| `noise_min_windows` (0.4) | 100 | Windows needed for a masked noise factor. |
| `detection_noise` (0.4) | `Whole` | `Whole` or `MaskedPrimary`. |
| `vetting_noise` (0.4) | `MaskedBoth` | `Whole`, `MaskedPrimary` or `MaskedBoth`. |
| `variable_snr_min` (0.4) | 30.0 | Least white `snr` for the variable label; not finite and positive disables it. |
| `variable_min_events` (0.4) | 5 | Fewest good events for the variable label. |
| `secondary_anywhere` (0.5) | `true` | Secondary eclipse at any phase on or off. |
| `phase_locked` (0.5) | `true` | `PhaseLocked` on or off. |
| `phase_locked_corr_min` (0.5) | 0.8 | Least correlation of the two parts. |
| `phase_locked_amp_ratio_min` (0.5) | 0.5 | Least amplitude, as a share of the box depth. |
| `phase_locked_min_cycles` (0.5) | 2.0 | Fewest periods in each part. |
| `phase_locked_bins` (0.5) | 10 | Phase bins. |
| `phase_locked_min_common_bins` (0.5) | 6 | Fewest bins filled in both parts. |

Which data each version's rules and parameters were chosen on, and which data judged them, is in [validation](validation.md).

## 11. Versions 0.4 and 0.5 in short

**0.4** (`transit-core 0.4.0`; design note `docs/superpowers/specs/2026-12-09-engine-0.4-binaries-and-variables-design.md`). Two changes against 0.3: the masked noise factor for the binary checks (section 3) and the periodic-variable label (section 7). The defaults were chosen on already-seen data by rules written beforehand: `detection_noise` `Whole`, `vetting_noise` `MaskedBoth`, `variable_snr_min` 30. On the 50 known binaries of `binaries.csv` it identifies 36 as non-planets (0.3 recognised 32); the held-out criterion asks for 40, so 0.4 was not sent to the held-out test, and the held-out data were kept for 0.5.

**0.5** (`transit-core 0.5.0`; design note `docs/superpowers/specs/2026-12-09-engine-0.5-secondary-anywhere-and-phase-locked-design.md`). Two binary checks (section 5): the secondary eclipse at any phase and `PhaseLocked`, which reads the curve before detrending (section 1). Their thresholds were fixed before the Rust code was written; only whether each is on was chosen, on already-seen data ([`validation/diagnosis/choice-0.5.md`](../validation/diagnosis/choice-0.5.md)): **both on**. With both, 43 of the 50 known binaries are identified as non-planets (0.4: 36), while recovered planets flagged stay 11 of 266, recovered injections flagged 2 of 867, and unflagged non-real signals on sectors 14 and 27 drop from 8 to 7. The note's limits apply: the rules were designed looking at those 50 binaries, so 43 is optimistic for new data, and a planet around a star whose variation is locked to its orbit would get `PhaseLocked` (no such planet is in the lists used). With both off, a report is the 0.4 report plus `null` fields.

**0.5 on held-out data** (2026-12-10, [`validation/REPORT.md`](../validation/REPORT.md)): all twelve criteria pass. 96 of 100 new known planets recovered, 5 of them flagged; 42 of 50 new binaries identified as non-planets, 4 of them only through the 0.5 rules (without them, 38, below the threshold); 1 unflagged periodic signal on 100 unfiltered stars of sector 40, instrumental by eye. No recovered planet of the new list carries `PhaseLocked`.
