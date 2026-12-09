# Choice of detection_noise and vetting_noise (engine 0.4)

Data: `/tmp/choice-0.4/<detection>-<vetting>/`, variable label disabled. Rule: design note 2026-12-09-engine-0.4, point 1. Planets A/B/C without their 7 sector-40 rows (held out): 98 + 99 + 96 = 293 stars.

| measure | Whole / Whole | Whole / MaskedPrimary | Whole / MaskedBoth | MaskedPrimary / Whole | MaskedPrimary / MaskedPrimary | MaskedPrimary / MaskedBoth |
|---|---|---|---|---|---|---|
| planets recovered A / B / C | 88 / 91 / 87 | 88 / 91 / 87 | 88 / 91 / 87 | 89 / 91 / 87 | 89 / 91 / 87 | 89 / 91 / 87 |
| planets recovered, total (need >= 263) | 266 | 266 | 266 | 267 | 267 | 267 |
| recovered planets flagged, total (need <= 12) | 9 | 11 | 11 | 9 | 10 | 10 |
| s14: periodic signals / unflagged | 11 / 4 | 11 / 3 | 11 / 3 | 16 / 8 | 16 / 7 | 16 / 7 |
| s27: periodic signals / unflagged | 9 / 6 | 9 / 6 | 9 / 6 | 9 / 6 | 9 / 6 | 9 / 6 |
| non-real unflagged, s14 + s27 | 3 + 6 | 2 + 6 | 2 + 6 | 7 + 6 | 6 + 6 | 6 + 6 |
| non-real unflagged, total (need <= 9) | 9 | 8 | 8 | 13 | 12 | 12 |
| injections pooled (>= 1000 ppm, P <= 7 d), A+B+C | 520 / 540 | 520 / 540 | 520 / 540 | 520 / 540 | 520 / 540 | 520 / 540 |
| recovered injections flagged (need <= 5 %) | 1 / 867 (0.1 %) | 2 / 867 (0.2 %) | 2 / 867 (0.2 %) | 3 / 881 (0.3 %) | 4 / 881 (0.5 %) | 4 / 881 (0.5 %) |
| **binaries recognised (of 50)** | **32** | **32** | **34** | **33** | **35** | **36** |
| binaries: at P / at P/2 | 19 / 13 | 19 / 13 | 20 / 14 | 20 / 13 | 21 / 14 | 22 / 14 |
| binaries: matched_not_flagged | 11 | 11 | 9 | 11 | 9 | 8 |
| binaries: other_period_flagged | 0 | 0 | 0 | 0 | 0 | 0 |
| binaries: other_period_not_flagged | 1 | 1 | 1 | 1 | 1 | 1 |
| binaries: no_signal | 6 | 6 | 6 | 5 | 5 | 5 |
| binaries: failed | 0 | 0 | 0 | 0 | 0 | 0 |
| mean seconds per star, planets A/B/C (12 jobs; shared machine, load varied: not comparable) | 3.46 | 3.75 | 3.74 | 4.13 | 5.97 | 5.47 |
| constraints failed | none | none | none | non-real unflagged 13 > 9 | non-real unflagged 12 > 9 | non-real unflagged 12 > 9 |

## Signals by label (sector 14 under the 0.2 labels, sector 27 under the 0.3 labels)

- Whole-Whole: s14 eclipsing_binary 1, eclipsing_binary (flagged) 6, spurious 1, variable 2, variable (flagged) 1; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 11145790 spurious P=2.038, 13017011 variable P=0.638, 13123877 variable P=2.514, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.371, 30504485 spurious P=6.206
- Whole-MaskedPrimary: s14 eclipsing_binary 1, eclipsing_binary (flagged) 6, spurious 1, variable 1, variable (flagged) 2; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 11145790 spurious P=2.038, 13123877 variable P=2.514, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.371, 30504485 spurious P=6.206
- Whole-MaskedBoth: s14 eclipsing_binary 1, eclipsing_binary (flagged) 6, spurious 1, variable 1, variable (flagged) 2; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 11145790 spurious P=2.038, 13123877 variable P=2.514, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.371, 30504485 spurious P=6.206
- MaskedPrimary-Whole: s14 eclipsing_binary 1, eclipsing_binary (flagged) 5, new 4, new (flagged) 2, spurious 1, variable 2, variable (flagged) 1; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 7684333 new P=4.583, 9864632 new P=3.411, 11145790 spurious P=2.038, 12145778 new P=0.686, 13017011 variable P=0.638, 13123877 variable P=2.507, 13780749 new P=0.796, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.372, 30504485 spurious P=6.206
- MaskedPrimary-MaskedPrimary: s14 eclipsing_binary 1, eclipsing_binary (flagged) 5, new 4, new (flagged) 2, spurious 1, variable 1, variable (flagged) 2; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 7684333 new P=4.583, 9864632 new P=3.411, 11145790 spurious P=2.038, 12145778 new P=0.686, 13123877 variable P=2.507, 13780749 new P=0.796, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.372, 30504485 spurious P=6.206
- MaskedPrimary-MaskedBoth: s14 eclipsing_binary 1, eclipsing_binary (flagged) 5, new 4, new (flagged) 2, spurious 1, variable 1, variable (flagged) 2; s27 eclipsing_binary (flagged) 1, spurious 3, unclear 1, variable 2, variable (flagged) 2
  non-real unflagged: 7684333 new P=4.583, 9864632 new P=3.411, 11145790 spurious P=2.038, 12145778 new P=0.686, 13123877 variable P=2.507, 13780749 new P=0.796, 1776724 variable P=1.344, 2211143 spurious P=10.548, 24694579 spurious P=9.415, 29778225 variable P=1.410, 30113151 unclear P=1.372, 30504485 spurious P=6.206

## Binaries that change against Whole / Whole

- Whole-MaskedPrimary: none
- Whole-MaskedBoth: 1230647 matched_not_flagged -> recognised; 8669966 matched_not_flagged -> recognised
- MaskedPrimary-Whole: 1129452 no_signal -> matched_not_flagged; 6518047 matched_not_flagged -> recognised
- MaskedPrimary-MaskedPrimary: 1129452 no_signal -> recognised; 6518047 matched_not_flagged -> recognised; 8669966 matched_not_flagged -> recognised
- MaskedPrimary-MaskedBoth: 1129452 no_signal -> recognised; 1230647 matched_not_flagged -> recognised; 6518047 matched_not_flagged -> recognised; 8669966 matched_not_flagged -> recognised

## Planets that change against Whole / Whole

- Whole-MaskedPrimary: 66818296 recovered -> recovered F; 100100827 recovered -> recovered F
- Whole-MaskedBoth: 66818296 recovered -> recovered F; 100100827 recovered -> recovered F
- MaskedPrimary-Whole: 71347873 no_signal -> recovered; 119638424 other_period -> no_signal; 166527623 no_signal -> other_period
- MaskedPrimary-MaskedPrimary: 71347873 no_signal -> recovered; 100100827 recovered -> recovered F; 119638424 other_period -> no_signal; 166527623 no_signal -> other_period
- MaskedPrimary-MaskedBoth: 71347873 no_signal -> recovered; 100100827 recovered -> recovered F; 119638424 other_period -> no_signal; 166527623 no_signal -> other_period

## Rule

- Whole-Whole: kept; binaries recognised 32
- Whole-MaskedPrimary: kept; binaries recognised 32
- Whole-MaskedBoth: kept; binaries recognised 34
- MaskedPrimary-Whole: dropped (non-real unflagged 13 > 9); binaries recognised 33
- MaskedPrimary-MaskedPrimary: dropped (non-real unflagged 12 > 9); binaries recognised 35
- MaskedPrimary-MaskedBoth: dropped (non-real unflagged 12 > 9); binaries recognised 36

Chosen: detection_noise = Whole, vetting_noise = MaskedBoth.

# Choice of variable_snr_min (engine 0.4, Whole / MaskedBoth)

Data: `/tmp/choice-0.4/var-<value>/`. Rule: design note 2026-12-09-engine-0.4, point 2.

| measure | variable_snr_min = 30 | variable_snr_min = 100 | variable_snr_min = 300 |
|---|---|---|---|
| s1 (41 stars): labels / on noise factor <= 2 | 0 / 0 | 0 / 0 | 0 / 0 |
| s14 (100 stars): labels / on noise factor <= 2 | 10 / 0 | 9 / 0 | 6 / 0 |
| s27 (100 stars): labels / on noise factor <= 2 | 7 / 0 | 1 / 0 | 0 / 0 |
| binaries identified as non-planets at P or P/2 (of 50) | 36 | 36 | 36 |
| ... of them through the variable label | 2 | 2 | 2 |
| binaries recognised (flagged signal, unchanged criterion) | 34 | 34 | 34 |
| binaries with a label at another period | 0 | 0 | 0 |
| planets A / B / C with a label instead of a signal | 0 / 3 / 1 | 0 / 2 / 1 | 0 / 2 / 0 |
| TIC 1129452 (binaries) | label P 0.7139, snr 2223, amp 0.0242, 25 ev, F 372.9, P_cat 0.714, variable_label | label P 0.7139, snr 2223, amp 0.0242, 25 ev, F 372.9, P_cat 0.714, variable_label | label P 0.7139, snr 2223, amp 0.0242, 25 ev, F 372.9, P_cat 0.714, variable_label |
| TIC 7584049 (s14) | no label (F 82.2) | no label (F 82.2) | no label (F 82.2) |

## Labels on the field stars

variable_snr_min = 30:
- s14 TIC 7718560: P 1.8847 d, snr 53, amplitude 0.00051, 12 events, sector noise factor 9.79
- s14 TIC 10988057: P 1.2559 d, snr 522, amplitude 0.00189, 13 events, sector noise factor 59.29
- s14 TIC 11698190: P 0.5110 d, snr 818, amplitude 0.01314, 31 events, sector noise factor 124.53
- s14 TIC 12249164: P 0.6082 d, snr 144, amplitude 0.00328, 24 events, sector noise factor 24.58
- s14 TIC 12486276: P 1.1567 d, snr 138, amplitude 0.00145, 15 events, sector noise factor 24.38
- s14 TIC 12578537: P 1.8737 d, snr 830, amplitude 0.00752, 7 events, sector noise factor 153.78
- s14 TIC 12921082: P 0.8866 d, snr 1417, amplitude 0.02006, 17 events, sector noise factor 276.66
- s14 TIC 13332837: P 0.5819 d, snr 274, amplitude 0.00589, 26 events, sector noise factor 36.32
- s14 TIC 13780749: P 1.5882 d, snr 1046, amplitude 0.02583, 11 events, sector noise factor 148.94
- s14 TIC 13973539: P 0.5709 d, snr 685, amplitude 0.00860, 27 events, sector noise factor 111.02
- s27 TIC 2028057: P 3.5227 d, snr 37, amplitude 0.00068, 7 events, sector noise factor 6.91
- s27 TIC 24706089: P 3.5178 d, snr 38, amplitude 0.00050, 6 events, sector noise factor 7.98
- s27 TIC 25080435: P 1.2996 d, snr 74, amplitude 0.00138, 16 events, sector noise factor 11.57
- s27 TIC 25117240: P 2.1195 d, snr 78, amplitude 0.00117, 10 events, sector noise factor 12.52
- s27 TIC 25117273: P 1.0568 d, snr 94, amplitude 0.00238, 20 events, sector noise factor 6.63
- s27 TIC 25132314: P 1.0444 d, snr 123, amplitude 0.00099, 21 events, sector noise factor 18.69
- s27 TIC 30319402: P 3.5340 d, snr 61, amplitude 0.00074, 6 events, sector noise factor 8.80

variable_snr_min = 100:
- s14 TIC 10988057: P 1.2559 d, snr 522, amplitude 0.00189, 13 events, sector noise factor 59.29
- s14 TIC 11698190: P 0.5110 d, snr 818, amplitude 0.01314, 31 events, sector noise factor 124.53
- s14 TIC 12249164: P 0.6082 d, snr 144, amplitude 0.00328, 24 events, sector noise factor 24.58
- s14 TIC 12486276: P 1.1567 d, snr 138, amplitude 0.00145, 15 events, sector noise factor 24.38
- s14 TIC 12578537: P 1.8737 d, snr 830, amplitude 0.00752, 7 events, sector noise factor 153.78
- s14 TIC 12921082: P 0.8866 d, snr 1417, amplitude 0.02006, 17 events, sector noise factor 276.66
- s14 TIC 13332837: P 0.5819 d, snr 274, amplitude 0.00589, 26 events, sector noise factor 36.32
- s14 TIC 13780749: P 1.5882 d, snr 1046, amplitude 0.02583, 11 events, sector noise factor 148.94
- s14 TIC 13973539: P 0.5709 d, snr 685, amplitude 0.00860, 27 events, sector noise factor 111.02
- s27 TIC 25132314: P 1.0444 d, snr 123, amplitude 0.00099, 21 events, sector noise factor 18.69

variable_snr_min = 300:
- s14 TIC 10988057: P 1.2559 d, snr 522, amplitude 0.00189, 13 events, sector noise factor 59.29
- s14 TIC 11698190: P 0.5110 d, snr 818, amplitude 0.01314, 31 events, sector noise factor 124.53
- s14 TIC 12578537: P 1.8737 d, snr 830, amplitude 0.00752, 7 events, sector noise factor 153.78
- s14 TIC 12921082: P 0.8866 d, snr 1417, amplitude 0.02006, 17 events, sector noise factor 276.66
- s14 TIC 13780749: P 1.5882 d, snr 1046, amplitude 0.02583, 11 events, sector noise factor 148.94
- s14 TIC 13973539: P 0.5709 d, snr 685, amplitude 0.00860, 27 events, sector noise factor 111.02

## Labels on planets and binaries

variable_snr_min = 30:
- planets B TIC 98796344 s4: P_cat 5.3588, label P 1.3885, snr 74, noise factor 12.4
- planets B TIC 164173105 s16: P_cat 3.0726, label P 0.5861, snr 1531, noise factor 287.3
- planets B TIC 166527623 s11: P_cat 6.9594, label P 1.4166, snr 616, noise factor 75.1
- planets C TIC 201604954 s13: P_cat 4.6062, label P 0.6313, snr 117, noise factor 22.6
- binaries TIC 1129452 s4: P_cat 0.7140, label P 0.7139, snr 2223, noise factor 372.9, variable_label
- binaries TIC 8766412 s21: P_cat 2.3193, label P 1.1598, snr 305, noise factor 49.0, variable_label

variable_snr_min = 100:
- planets B TIC 164173105 s16: P_cat 3.0726, label P 0.5861, snr 1531, noise factor 287.3
- planets B TIC 166527623 s11: P_cat 6.9594, label P 1.4166, snr 616, noise factor 75.1
- planets C TIC 201604954 s13: P_cat 4.6062, label P 0.6313, snr 117, noise factor 22.6
- binaries TIC 1129452 s4: P_cat 0.7140, label P 0.7139, snr 2223, noise factor 372.9, variable_label
- binaries TIC 8766412 s21: P_cat 2.3193, label P 1.1598, snr 305, noise factor 49.0, variable_label

variable_snr_min = 300:
- planets B TIC 164173105 s16: P_cat 3.0726, label P 0.5861, snr 1531, noise factor 287.3
- planets B TIC 166527623 s11: P_cat 6.9594, label P 1.4166, snr 616, noise factor 75.1
- binaries TIC 1129452 s4: P_cat 0.7140, label P 0.7139, snr 2223, noise factor 372.9, variable_label
- binaries TIC 8766412 s21: P_cat 2.3193, label P 1.1598, snr 305, noise factor 49.0, variable_label

## Rule

- 30: 0 labels on stars with noise factor <= 2
- 100: 0 labels on stars with noise factor <= 2
- 300: 0 labels on stars with noise factor <= 2

Chosen: variable_snr_min = 30.
