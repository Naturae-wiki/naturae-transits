# Choice of the engine 0.5 rules (secondary_anywhere, phase_locked)

Data: `/tmp/choice-0.5/<combination>/`, binary `/tmp/choice-0.5/naturae-transits-0.5`. Rule: design note 2026-12-09-engine-0.5, section "Regola di accettazione sui dati già visti". Other parameters: the 0.4 defaults (`detection_noise` Whole, `vetting_noise` MaskedBoth, `variable_snr_min` 30). Planets A/B/C without their 7 sector-40 rows (held out): 98 + 99 + 96 = 293 stars.

## Reproduction of engine 0.4 (both rules off)

Off/off against `/tmp/choice-0.4/var-30` (planets, binaries, fields) and `/tmp/choice-0.4/Whole-MaskedBoth` (injections), every record compared after removing version, parameters, timings and the new fields (checked to be null).

| file | records | differences | not compared (validation code changed after the 0.4 runs) |
|---|---|---|---|
| planets.json | 98 | 0 | planets_labelled_variable, criteria |
| planets-b.json | 99 | 0 | planets_labelled_variable, criteria |
| planets-c.json | 96 | 0 | planets_labelled_variable, criteria |
| binaries.json | 50 | 0 | recognised, criteria |
| field-s14 | 100 | 0 | - |
| field-s27 | 100 | 0 | - |
| inject.json | 460 | 0 | 0 trials with a variable label (the 0.4 injection run had the label off; not compared) |
| inject-b.json | 460 | 0 | 11 trials with a variable label (the 0.4 injection run had the label off; not compared) |
| inject-c.json | 460 | 0 | 0 trials with a variable label (the 0.4 injection run had the label off; not compared) |

Differences in all: 0.

## Table

| measure | both off | SecondaryAnywhere on | PhaseLocked on | both on |
|---|---|---|---|---|
| planets recovered A / B / C | 88 / 91 / 87 | 88 / 91 / 87 | 88 / 91 / 87 | 88 / 91 / 87 |
| planets recovered, total (need >= 263) | 266 | 266 | 266 | 266 |
| recovered planets flagged, total (need <= 12) | 11 | 11 | 11 | 11 |
| s14: periodic signals / unflagged | 11 / 3 | 11 / 2 | 11 / 2 | 11 / 2 |
| s27: periodic signals / unflagged | 9 / 6 | 9 / 6 | 9 / 6 | 9 / 6 |
| non-real unflagged, s14 + s27 | 2 + 6 | 1 + 6 | 1 + 6 | 1 + 6 |
| non-real unflagged, total (need <= 9) | 8 | 7 | 7 | 7 |
| injections pooled (>= 1000 ppm, P <= 7 d), A+B+C | 520 / 540 | 520 / 540 | 520 / 540 | 520 / 540 |
| recovered injections flagged (need <= 5 %) | 2 / 867 (0.2 %) | 2 / 867 (0.2 %) | 2 / 867 (0.2 %) | 2 / 867 (0.2 %) |
| **binaries identified as non-planets (of 50)** | **36** | **39** | **42** | **43** |
| binaries recognised (flagged signal at P or P/2, information) | 34 | 37 | 40 | 41 |
| binaries identified only through SecondaryAnywhere / PhaseLocked / either (information) | 0 / 0 / 0 | 3 / 0 / 3 | 0 / 6 / 6 | 1 / 4 / 7 |
| binaries: matched_not_flagged | 9 | 6 | 3 | 2 |
| binaries: other_period_flagged | 0 | 0 | 0 | 0 |
| binaries: other_period_not_flagged | 1 | 1 | 1 | 1 |
| binaries: no_signal | 6 | 6 | 6 | 6 |
| binaries: failed | 0 | 0 | 0 | 0 |
| mean seconds per star, planets A/B/C (8 jobs, shared machine) | 6.88 | 7.51 | 4.22 | 5.50 |
| constraints failed | none | none | none | none |

## Signals by label (sector 14 under the 0.2 labels, sector 27 under the 0.3 labels)

- both off: s14 eclipsing_binary 1, eclipsing_binary (flagged) 6, spurious 1, variable 1, variable (flagged) 2; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 11145790 spurious P=2.038, 13123877 variable P=2.514, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.371, 30504485 spurious P=6.206
- SecondaryAnywhere on: s14 eclipsing_binary 1, eclipsing_binary (flagged) 6, spurious 1, variable (flagged) 3; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 11145790 spurious P=2.038, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.371, 30504485 spurious P=6.206
- PhaseLocked on: s14 eclipsing_binary 1, eclipsing_binary (flagged) 6, spurious 1, variable (flagged) 3; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 11145790 spurious P=2.038, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.371, 30504485 spurious P=6.206
- both on: s14 eclipsing_binary 1, eclipsing_binary (flagged) 6, spurious 1, variable (flagged) 3; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 11145790 spurious P=2.038, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.371, 30504485 spurious P=6.206

## What changes against both off

### SecondaryAnywhere on

- binaries (3): 1220444: matched_not_flagged -> recognised (P 7.1652, flags SecondaryEclipse, sec_any 8.27 at 0.274, corr -, amp/depth -); 2234723: matched_not_flagged -> recognised (P 2.4620, flags SecondaryEclipse, sec_any 8.25 at 0.733, corr -, amp/depth -); 6518047: matched_not_flagged -> recognised (P 1.8512, flags SecondaryEclipse, sec_any 67.62 at 0.451, corr -, amp/depth -)
- planets (1): C 200322593 other_period -> other_period F (P 0.7243, flags SecondaryEclipse, sec_any 6.71 at 0.115, corr -, amp/depth -)
- field (1): s14 13123877 (variable) unflagged -> flagged (P 2.5137, flags SecondaryEclipse, sec_any 21.30 at 0.033, corr -, amp/depth -)
- injections newly flagged (0): none

### PhaseLocked on

- binaries (6): 2234723: matched_not_flagged -> recognised (P 2.4620, flags PhaseLocked, sec_any -, corr 1.00, amp/depth 2.74); 2758565: matched_not_flagged -> recognised (P 3.7815, flags PhaseLocked, sec_any -, corr 0.84, amp/depth 2.38); 5969274: matched_not_flagged -> recognised (P 1.0587, flags PhaseLocked, sec_any -, corr 1.00, amp/depth 1.03); 6518047: matched_not_flagged -> recognised (P 1.8512, flags PhaseLocked, sec_any -, corr 1.00, amp/depth 0.68); 7418947: matched_not_flagged -> recognised (P 1.0093, flags PhaseLocked, sec_any -, corr 0.83, amp/depth 1.01); 9209932: matched_not_flagged -> recognised (P 3.5219, flags PhaseLocked, sec_any -, corr 0.97, amp/depth 0.98)
- planets (2): B 146520535 other_period -> other_period F (P 3.3887, flags PhaseLocked, sec_any -, corr 0.92, amp/depth 6.81); C 200322593 other_period -> other_period F (P 0.7243, flags PhaseLocked, sec_any -, corr 0.86, amp/depth 1.29)
- field (1): s14 13123877 (variable) unflagged -> flagged (P 2.5137, flags PhaseLocked, sec_any -, corr 1.00, amp/depth 10.01)
- injections newly flagged (0): none

### both on

- binaries (7): 1220444: matched_not_flagged -> recognised (P 7.1652, flags SecondaryEclipse, sec_any 8.27 at 0.274, corr -, amp/depth -); 2234723: matched_not_flagged -> recognised (P 2.4620, flags SecondaryEclipse,PhaseLocked, sec_any 8.25 at 0.733, corr 1.00, amp/depth 2.74); 2758565: matched_not_flagged -> recognised (P 3.7815, flags PhaseLocked, sec_any 3.46 at 0.221, corr 0.84, amp/depth 2.38); 5969274: matched_not_flagged -> recognised (P 1.0587, flags PhaseLocked, sec_any 4.33 at 0.918, corr 1.00, amp/depth 1.03); 6518047: matched_not_flagged -> recognised (P 1.8512, flags SecondaryEclipse,PhaseLocked, sec_any 67.62 at 0.451, corr 1.00, amp/depth 0.68); 7418947: matched_not_flagged -> recognised (P 1.0093, flags PhaseLocked, sec_any 2.57 at 0.486, corr 0.83, amp/depth 1.01); 9209932: matched_not_flagged -> recognised (P 3.5219, flags PhaseLocked, sec_any 0.78 at 0.921, corr 0.97, amp/depth 0.98)
- planets (2): B 146520535 other_period -> other_period F (P 3.3887, flags PhaseLocked, sec_any 1.74 at 0.901, corr 0.92, amp/depth 6.81); C 200322593 other_period -> other_period F (P 0.7243, flags SecondaryEclipse,PhaseLocked, sec_any 6.71 at 0.115, corr 0.86, amp/depth 1.29)
- field (1): s14 13123877 (variable) unflagged -> flagged (P 2.5137, flags SecondaryEclipse,PhaseLocked, sec_any 21.30 at 0.033, corr 1.00, amp/depth 10.01)
- injections newly flagged (0): none

## Rule

- both off: kept; binaries identified 36
- SecondaryAnywhere on: kept; binaries identified 39
- PhaseLocked on: kept; binaries identified 42
- both on: kept; binaries identified 43

Chosen: both on: secondary_anywhere = True, phase_locked = True. Binaries identified 43 of 50.

## Against the offline emulation (b04_features.py, both rules on)

| set | signals | SecondaryAnywhere verdict agrees | PhaseLocked verdict agrees | largest abs. difference of sec_any / corr / amp over depth |
|---|---|---|---|---|
| binaries | 44 | 44 | 44 | 2.84e-14 / 2.22e-16 / 0 |
| planets | 266 | 266 | 266 | 1.78e-15 / 4.44e-16 / 0 |
| field | 20 | 20 | 20 | 3.55e-15 / 4.44e-16 / 0 |
| injections | 867 | 867 | 867 | 0.00428 / 3.33e-16 / 0 |

The defaults in `Params::default()` are set accordingly: `secondary_anywhere = true`, `phase_locked = true`, the five `PhaseLocked` thresholds as fixed in the note (0.8, 0.5, 2 cycles, 10 bins, 6 common bins). New digests: pi Men fixture `6be5a012a601ff5c535b6a145a6ff463f28afdc4113ad20de922b384fe187850`, synthetic three-sector star `a6309dd2152ed6fb998836b5110023c5d4e2b1a53c580ff4e0d500a83ebaa7f7`.

43 is at least 40: by the note, 0.5 may go to the held-out test.

# Against the offline numbers

The diagnosis (`binaries-0.4/README.md`, combination C1 = R1 + R4) predicted 43/50 binaries, 11/266 recovered planets flagged and 2/867 recovered injections flagged. The engine gives the same three numbers, and the same seven binaries (1220444, 2234723, 2758565, 5969274, 6518047, 7418947, 9209932). Per signal (last table above):

- Every verdict agrees, both rules, on all 1197 signals compared (44 binaries with a signal, 266 recovered planets, 20 field signals of sectors 14 and 27, 867 recovered injections). Sector 1 was part of the offline features but not of this rule, so its signal (24693528, newly flagged offline) is not compared.
- `secondary_anywhere_snr` equals the Python `sec_any_loo` to 1e-14 on binaries, planets and field signals. On injections it differs by up to 0.0043: the offline injections were cleaned by the Python copy of `prepare.rs` from the injected raw flux, the engine injects and cleans in Rust; the curves differ in the last bits and the leave-one-out minimum amplifies that a little. The closest injection is 1.8 below the threshold.
- `phase_locked_corr` and `phase_locked_amplitude` equal Python's `mod_corr` and `mod_amp` to 5e-16.
- The Python median of the box weights runs over the whole phase grid without the empty boxes; the engine runs it over the kept centres, empty boxes included (reading 3 below). On these data that changes no box that matters: the values agree to the bits shown.

So there is nothing to explain star by star: the differences between the offline emulation and the engine are rounding.

Margins in the engine, as offline: the highest SecondaryAnywhere value of an unflagged recovered planet is 3.94 (TIC 158324245) and of a recovered injection 3.2, against 5; the binaries it catches score 8.25, 8.27 and 67.6. `PhaseLocked` could be evaluated on 189 of the 255 unflagged recovered planets (the others have fewer than 2 cycles per orbit or an empty bin); among them the best correlation with amplitude at least half the depth is 0.58 (TIC 58542531), and the largest amplitude with correlation at least 0.8 is 0.05 of the depth (TIC 86396382). The nearest recovered injection has corr 0.74 at amplitude 0.61 of the depth, the thin side named in the diagnosis. The binaries it catches have corr 0.83 (7418947), 0.84 (2758565), then 0.97 to 1.00, and amplitude 0.68 to 2.74 of the depth: two of the seven sit within 0.05 of the correlation cut.

Not in the offline table but visible here: two planet-list stars whose signal is at another period than the planet (`other_period`, outside every constraint) gain a flag. B 146520535 (signal at 3.389 d, catalogue 4.328 d) has a 2.5 % variation locked to that period (corr 0.92, amplitude 6.8 times the box depth): `PhaseLocked`. C 200322593 (signal at 0.724 d, catalogue 1.239 d) gets `PhaseLocked` (corr 0.86) and `SecondaryEclipse` at phase 0.115 (6.7). Both signals are the star's variability, not the planet; the flags say so. The one field signal newly flagged is s14 13123877, labelled "variable" by eye (non-real), so the non-real unflagged count drops from 8 to 7.

# Readings of the note

Where the note left a choice, the most literal reading was taken:

1. **Median box weight** (SecondaryAnywhere, point 3): the median over the boxes of the grid of point 1, i.e. the kept centres, empty boxes included. The offline script took the median over the whole phase grid without empty boxes.
2. **Box membership**: strictly `|x| < d/(2P)` with `x = ((t - t0)/P - c + 0.5).rem_euclid(1) - 0.5` evaluated as written, epoch `floor((t - t0)/P - c + 0.5)`. The engine locates candidate points on the phase-sorted curve with a 1e-6 margin, then applies this test to each.
3. **"At least 2 epochs"**: epochs holding at least one point of the box. A leave-one-out term with `W - W_e <= 0` (only possible by rounding) is left out of the minimum, as the offline `+inf`.
4. **Ties**: the largest box statistic goes to the lowest phase; the largest gap is the first of equal largest steps.
5. **PhaseLocked means** are of the flux itself (flux over median), as in the offline script; correlation and peak-to-peak do not depend on the offset.
6. **corr when a part's bin means are all equal**: 0 (the rule is evaluated and does not flag), as the offline script.
7. **"Cannot be evaluated"** (both fields `null`, no flag): box not finite and positive, fewer than 2 bins or more bins than usable points, a pooled bin empty, cycles below `phase_locked_min_cycles`, fewer common bins than `phase_locked_min_common_bins`. The cycles and the split use all usable points of the normalised curve, eclipse points included, as offline. `phase_locked_min_cycles` is a real number (2.0).
8. **A rule that is off is not computed** and leaves its fields `null` (so an off/off report differs from 0.4 only by the version and four `null` fields).
9. **Several sectors**: as the existing checks, per sector. Each sector's signal is vetted on that sector's cleaned curve and that sector's normalised curve; the largest gap is the one inside the sector.
10. **Flag order**: `SecondaryEclipse` stays in its place and is raised once whichever of the two secondary checks fires; `PhaseLocked` comes last.
11. **"Identified by each new rule alone"** (`validate binaries`, information): identified through a flagged signal that would carry no binary flag without that rule (for SecondaryAnywhere: its only binary flag is `SecondaryEclipse` and the half-phase `secondary_snr` is not above 5). With both rules on: 1 by SecondaryAnywhere alone (1220444), 4 by PhaseLocked alone, 7 by the two together (2234723 and 6518047 carry both).
12. **Injections, reproduction check**: the 0.4 injection run (`Whole-MaskedBoth`) had the variable label off; these runs use the 0.4 defaults (label at 30). The trials are compared without their `variable` entry; 11 trials of quiet list B now carry a label. Nothing else differs. The summaries of the planet and binary runs gained counts and criteria in the validation code after the 0.4 runs (listed in the reproduction table); every star record is identical.

# Time per star

Same 20 stars (first 20 of planets A), `validate planets --jobs 4`, alternating binaries, mean of the per-star analysis time (`timing/` in the archive):

| run | 0.4 (`naturae-transits` at the 0.4 head) | 0.5, both rules on | 0.5, both off |
|---|---|---|---|
| 1 | 3.70 s | 3.63 s | 3.66 s |
| 2 | 3.48 s | 3.49 s | 3.60 s |

The two rules cost nothing measurable against the box search (a few milliseconds per signal: one sort by phase and about four box tests per point). The per-combination means in the table above (4.2 to 7.5 s) moved with the load of the shared machine, not with the rules.

# Files

`validation/diagnosis/choice-0.5-results.tar.gz`: the four combination directories (params, planet, binary and injection results, field reports), the target copies, `files.json`, `make_params.py`, `run.sh`, `run.log` and the timing runs. Script: `validation/diagnosis/scripts/choice_0_5.py`.
