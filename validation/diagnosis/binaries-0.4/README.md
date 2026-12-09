# Engine 0.4: the 14 binaries of `binaries.csv` not identified as non-planets

Data: engine 0.4 with final defaults (`/tmp/heldout/nt-0.4`, params of `/tmp/choice-0.4/var-30`), sector of `binaries.csv` only. No held-out data was read. 0.4 identifies 36 of 50; the 14 others are below. `binaries.csv` holds only TIC, sector and period. Catalogue depth and morphology are not in it and were not downloaded, so the depths below are measured on the light curves.

Plots (`<tic>.png`) show the raw PDCSAP/median curve, the engine-cleaned curve, and folds at P, 2P and P/2. The black line is the binned clean curve, orange the binned raw curve and red the engine box. For matched stars the folds use the engine period, otherwise P_cat. Numbers are in `stars.json`. Scripts are in `../scripts/b04_*.py`.

## The 14 stars

"elsewhere" is the best box at any phase at least 2 durations from the primary: leave-one-epoch-out white snr divided by Fv (rule R1). "modulation" is the pre-detrending curve folded at P, out of eclipse, in 10 bins: peak-to-peak and the correlation between the two orbits (rule R4).

| TIC | P_cat d | 0.4 class | engine P / dur h / depth | snr / snr_white | F / Fv | odd_even | sec at 0.5 | events | elsewhere (phase, value) | modulation (amp, corr) | cause |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1103432 | 3.7260 | matched, not flagged | 3.7267 / 3.0 / 0.0138 | 29.8 / 48 | 1.6 / 1.5 | 0.55 | 1.82 | 4 | 0.65, 2.4 | 0.0035, 0.36 | Planet-like: flat 1.4 % eclipse, 3 h, no secondary anywhere, no modulation, odd = even. Cannot be told from a hot Jupiter in one sector. |
| 1220444 | 7.1621 | matched, not flagged | 7.1652 / 1.3 / 0.0393 | 225 / 846 | 3.8 / 3.6 | 0.04 | -1.50 | 4 | 0.27, 8.3 | 0.0030, -0.38 | Eccentric: 0.2 % secondary at phase 0.27, not at 0.5. |
| 2234723 | 2.4621 | matched, not flagged | 2.4620 / 1.0 / 0.0060 | 10.4 / 264 | 25.4 / 22.8 | 0.01 | 2.68 | 10 | 0.73, 8.3 | 0.0164, 1.00 | Continuous variable (1.6 % phase-locked light curve with several features) plus a narrow eclipse; F 25 divides every check. |
| 2353789 | 1.8717 | matched, not flagged | 1.8713 / 1.0 / 0.0259 | 38.5 / 205 | 5.3 / 4.9 | 0.01 | 4.69 | 10 | 0.50, 4.3 | 0.0041, 0.97 | Secondary at 0.5 just under threshold (4.69 against 5); the 2.6 % V eclipse is wider than the 1 h box, so shape_ratio is 1.06. |
| 2758565 | 3.7685 | matched, not flagged | 3.7815 / 1.0 / 0.0131 | 22.0 / 44 | 2.0 / 1.9 | 0.40 | 2.35 | 6 | 0.22, 3.5 | 0.0311, 0.84 | 1.3 to 2 % eclipse on a spotted star whose 3 % rotation is synchronised with the orbit; detrending removes the rotation; no secondary seen. |
| 5969274 | 1.0580 | matched, not flagged | 1.0587 / 1.0 / 0.0043 | 9.1 / 450 | 49.3 / 43.3 | 0.15 | -4.79 | 20 | 0.92, 4.3 | 0.0044, 1.00 | Continuous variable: one 0.7 % minimum per cycle, brightest at phase 0.5 (reflection or ellipsoidal). The "transit" is the bottom of the wave; F 49. |
| 6518047 | 1.8513 | matched, not flagged | 1.8512 / 2.0 / 0.0219 | 61.8 / 99 | 1.6 / 1.2 | 0.66 | 2.17 | 14 | 0.45, 67.6 | 0.0149, 1.00 | Eccentric: equal-depth secondary at phase 0.451, so the 0.5 box misses it and P/2 does not fold. |
| 7418947 | 1.0078 | matched, not flagged | 1.0093 / 1.35 / 0.0021 | 9.0 / 49 | 5.5 / 4.3 | 0.44 | 3.36 | 20 | 0.49, 2.6 | 0.0021, 0.83 | Shallow, wide (about 4 h) V eclipses on a phase-locked modulation; the box is much shorter than the eclipse; secondary 3.36 < 5. |
| 9209932 | 3.5225 | matched, not flagged | 3.5219 / 1.3 / 0.0028 | 30.7 / 69 | 2.2 / 2.1 | 1.56 | -2.20 | 8 | 0.92, 0.8 | 0.0027, 0.97 | 0.3 to 0.4 % eclipse plus a 0.3 % modulation locked to the orbit (spots or ellipsoidal), removed by detrending; no secondary. |
| 4254645 | 4.0388 | other period, not flagged | 3.9898 / 6.0 / 0.0145 | 32.5 / 932 | 28.7 / 25.1 | 1.95 | 0.64 | 6 | 0.27, 0.7 | 0.0011, -0.65 | Eclipse about 10 h long, beyond the 6 h box grid, on a pulsating star (F 29). Period off by 1.2 %, outside the 1 % match. |
| 2595273 | 2.1129 | no signal | none (white peak 12.45 d, snr_white 51) | | | | | | | | Clear 0.4 % V eclipses and a 0.2 % secondary, but a 4 % drop in the last 0.8 d of the sector wins the search and fails the two-event rule. Nothing is reported. |
| 5506314 | 8.2539 | no signal | none (white peak 11.91 d, snr_white 134) | | | | | | | | Ellipsoidal variable (5.5 % at P/2, both orbits agree, corr 0.995) removed by detrending; the residual artefacts and orbit edges dominate; eclipses not found. |
| 101462 | 4.1740 | no signal | none (white peak 7.18 d, snr_white 22) | | | | | | | | No eclipse in this sector; a 2 % slow variation that is not coherent at P (corr 0.38). Undetectable here. |
| 927579 | 6.0706 | no signal | none (white peak 7.72 d, snr_white 6) | | | | | | | | Faint, 1 % scatter per point; nothing at P, 2P or P/2. Undetectable here. |

Why the no-signal stars get no variable label (measured): white peaks have snr_white 22 and 6 (< 30), or are at 12.45 and 11.91 d (wrong period, at most 2 events).

## Groups

| group | stars | n |
|---|---|---|
| G1 secondary away from phase 0.5 (eccentric) | 1220444, 6518047 | 2 |
| G2 phase-locked continuous variation (ellipsoidal, reflection, synchronised spots); detrending removes it, F large or eclipse shallow | 2234723, 5969274, 9209932, 2758565, 7418947 | 5 |
| G3 secondary at 0.5 just below threshold | 2353789 | 1 |
| G4 planet-like in one sector | 1103432 | 1 |
| G5 eclipse longer than the 6 h grid, period off by more than 1 % | 4254645 | 1 |
| G6 edge artefact wins the search, real eclipses not reported | 2595273 | 1 |
| G7 ellipsoidal variable removed by detrending, eclipses not found | 5506314 | 1 |
| G8 nothing detectable in this sector | 101462, 927579 | 2 |

## Rules, measured offline

Method: `b04_features.py` recomputes each rule on every signal 0.4 reported. The signals are the 50 binaries, 266 recovered planets A/B/C, 21 field signals (s1/s14/s27) and 867 recovered periodic injections.

- Planets and field: engine `dump` curve.
- Injections: raw PDCSAP × trapezoid, cleaned in Python. The cleaning matches `dump` exactly on 3 quiet stars.
- Check: the engine's `secondary_snr` was reproduced exactly for all 1198 signals.

A rule only adds a flag. Baselines are 36/50 binaries, planets flagged 4/88, 4/91, 3/87 (11/266), and injections 2/867.

| rule (flag if ...) | binaries gained | identified | planets flagged A / B / C | injections flagged | field newly flagged |
|---|---|---|---|---|---|
| R1 SecondaryAnywhere, leave-one-epoch-out > 5 | 1220444, 2234723, 6518047 | 39 | 4 / 4 / 3 | 2 | 2 |
| R1a same without leave-one-out, > 5 | same 3 | 39 | 5 / 4 / 4 | 3 | 2 |
| R2 secondary_snr > 4.5 (now 5) | 2353789 | 37 | 4 / 4 / 3 | 2 | 0 |
| R2 secondary_snr > 3.0 | 2353789, 7418947 | 38 | 6 / 6 / 4 | 2 | 1 |
| R3 noise_factor >= 20 | 2234723, 5969274 | 38 | 4 / 5 / 3 | 2 | 3 |
| R3 noise_factor >= 10 | same 2 | 38 | 4 / 5 / 3 | 20 (2.3 %) | 5 |
| R4 PhaseLocked: cycles >= 2, corr >= 0.8, amp >= 0.5 depth | 2234723, 2758565, 5969274, 6518047, 7418947, 9209932 | 42 | 4 / 4 / 3 | 2 | 2 |
| R4 with corr >= 0.9 | 2234723, 5969274, 6518047, 9209932 | 40 | 4 / 4 / 3 | 2 | 1 |
| R5 WideDip: depth(2d)/depth(d) >= 0.9 | 2234723, 5969274, 7418947 | 39 | 5 / 5 / 3 | 3 | 2 |
| R6 duration/period >= 0.06 | none | 36 | 6 / 7 / 4 | 254 (29 %) | 4 |
| R7 max(depth, max_event_depth) > 0.025 | 1220444, 2353789, 6518047 | 39 | 4 / 4 / 4 | 2 | 1 |
| R7 > 0.02 | + 2758565 | 40 | 9 / 6 / 11 (12.6 % on C) | 2 | 1 |
| **C1 = R1 + R4** | 1220444, 2234723, 2758565, 5969274, 6518047, 7418947, 9209932 | **43** | **4 / 4 / 3** | **2 (0.2 %)** | 2 (s14 13123877 "variable", s1 24693528 unlabelled) |
| C1 + R2 (> 4.5) | + 2353789 | 44 | 4 / 4 / 3 | 2 | 2 |
| C1 + R7 (> 0.025) | + 2353789 | 44 | 4 / 4 / 4 | 2 | 3 |

All sweeps are in `b04_rules.py`.

Margins of C1:

- **R1.** Caught binaries score 8.25, 8.27 and 67.6. The highest unflagged planet scores 3.94 and the highest injection 3.2. Without leave-one-out, one planet (TIC 239154970, `planet_239154970.png`) scores 8.8 from a single dip near a gap, so leave-one-out is needed.
- **R4.** Caught binaries have corr 0.83 to 1.00 and amp/depth 0.98 to 2.7. No unflagged planet with at least 2 cycles per orbit passes either cut with the other: the best planet with amp >= 0.5 depth has corr 0.58, and the best with corr >= 0.8 has amp/depth 0.05. The nearest injection has corr 0.74 at amp/depth 0.61, so the corr cut is the thin side.
- **Bin count.** With 8, 10 or 12 bins (`b04_mod_sensitivity.py`), C1 still gives 43. 8 bins loses 6518047 from R4, but R1 still catches it. 12 bins adds 1 injection.

Other options tried on the engine itself (parameter or input change, measured):

- **Duration grid with 8 h and 12 h boxes.** 4254645 becomes recognised (P 4.0024, VShaped), but 7724421 and 8989778 move to a wrong period: binaries 35/50, a net loss of 1. Planets are unchanged (88/91/87 recovered, 4/4/3 flagged). Rejected; the field and injection runs were stopped.
- **2595273 with the last 0.8 d flagged bad in a copy of the file.** Found at P/2 (1.0610 d) with OddEvenMismatch, so it would count. A rule "if the best peak fails the two-event rule, mask it and take the next" would do this. Its cost on planets, injections and fields cannot be measured without changing the engine.
- **Variable label on the pre-detrending curve.** The engine run with a 3 d or 100 d detrending window gives no label on 5506314, 101462 or 927579. Lowering `variable_min_events` does not help either, because the white peaks of the no-signal stars are at the wrong period. 5506314 could only be caught by a phase-locked-variable label with its own period search: not built, cost unknown.

## Rule definitions (arithmetic only)

**R1 SecondaryAnywhere.** Inputs: the reported box (P, t0, d), the cleaned curve, w = 1/err², y = flux − median.

1. Put box centres c on a grid in phase with step d/(4P). Keep only centres with min(c, 1−c)·P ≥ 2d.
2. A point is in the box if |((t − t0)/P − c + 0.5).rem_euclid(1) − 0.5| < d/(2P).
3. Skip boxes whose weight is below half the median box weight over the grid.
4. Epoch e = floor((t − t0)/P − c + 0.5). Sum W_e = Σw and H_e = Σwy per epoch, with totals W and H.
5. The box statistic is the minimum over e of −(H − H_e)/sqrt(W − W_e); this needs at least 2 epochs.
6. S is the maximum of that statistic over c, divided by `vetting_noise_factor`. Flag `SecondaryEclipse` if S > `secondary_snr_max` (5).

**R4 PhaseLocked** (new binary flag). Inputs: the pre-detrending curve (quality 0, flux/median, before the sliding median, no clip). The engine must keep it.

1. Phase φ = ((t − t0)/P).rem_euclid(1). Drop points with min(φ, 1−φ) < d/P or |φ − 0.5| < d/P.
2. Split the curve at its largest gap into two parts (the orbits). Bin into 10 equal phase bins and take weighted means per part and pooled.
3. Require all 10 pooled bins filled, and cycles = min(part spans)/P ≥ 2.
4. corr = Pearson correlation of the two parts' bin means, over bins filled in both (at least 6). The sqrt is the only non-basic operation.
5. amp = max − min of the pooled means. Flag if corr ≥ 0.8 and amp ≥ 0.5 × depth.

## What the offline emulation cannot capture

- The Python grid, bin edges and summation order are not the engine's. Margins have to be re-measured after the Rust version. The exact `secondary_snr` match shows the curves and weights are right, not that the new rules will match.
- The rules were designed while looking at these 50 binaries, so 43 is optimistic for Binaries B.
- Field signals can only gain flags. The field criterion improves by at most 1 (13123877 is a non-real unflagged signal in s14).
- Injection cost covers only the injection grid (200 to 5000 ppm, 1 to 12 d, quiet stars). Planets on synchronised or ellipsoidal hosts are absent from A/B/C, and R4 would flag them.

## Recommendation

Add R1 (leave-one-out, threshold `secondary_snr_max`) and R4 (corr ≥ 0.8, amp ≥ 0.5 depth, at least 2 cycles per orbit). On this list: 43/50 identified (measured offline, +7). Planets flagged stay 4/88, 4/91, 3/87 (11/266). Injections stay 2/867. Two more field signals are flagged.

This is a margin of 3 over 40, on the list it was designed on. For Binaries B the estimate is about 43 ± 3 if its mix of causes is similar, not measured: roughly an 80 % chance of reaching 40.

Nothing cheap pushes it further. R2 at 4.5 or R7 at 0.025 add one star (2353789) but sit on a threshold fitted to that one star. A second search after a failed peak (G6) and a pre-detrending variable label (G7) each need engine changes whose cost cannot be measured offline.

The criterion counts stars that cannot be identified from this sector's 2-minute light curve:

- 2 have no detectable eclipse (G8).
- 1 cannot be told from a planet by any one-sector test (G4).

So the reachable maximum here is 47/50 even with ideal detection.
