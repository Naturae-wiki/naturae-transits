# By-eye classification, engine 0.5 held-out run

Written after the verdict in `validation/REPORT.md`; the verdict does not depend on it. One sector per star, by eye, so labels are opinions with the reason given.

Scripts (in `../scripts/`, run with `./py <script>` from there):

- `s40_lib.py`: loading (raw SPOC file from `validation/data/<tic>/`, cleaned curve from `/tmp/heldout/nt-0.5 dump`), folds, box scan. `BADFLAGS` includes `PhaseLocked`.
- `s40_plots.py`: `periodic_*`, `variable_*`, `dips_*`, `zoom_*`, `planet_*`, `binary_*` plots. Each periodic plot: raw PDCSAP, cleaned curve with epochs, folds at P (with the engine box) and at phase 0.5, folds at 2P and P/2, raw fold, odd/even, Lomb-Scargle of raw and cleaned.
- `s40_oneday.py`: TIC 10363353 test. Folds all 100 field stars at its ephemeris and fits the 1/P sinusoid to flux and background (`oneday_check.json`, `oneday_check.png`, `oneday_10363353_background.png`).
- `s40_phase035.py`: the phase-0.36 dip of TIC 372264750 (`planet_372264750_phase035.png`).
- `s40_binaries.py`: out-of-eclipse reflection and ellipsoidal terms and the phase-0.5 level of the six unflagged binaries (`binaries_b_modulation.json`).
- `s40_labels.py`: writes `labels.json` (labels, reasons, plot names).

Labels use the earlier vocabulary (`eclipsing_binary`, `variable`, `instrumental`, `spurious`, `unclear`, `part_of_eclipse`, `planet-like`). For planets D the verdict on the flag is `understandable`, `false_flag`, `real_secondary` or `unclear`. For missed planets it is `visible`, `marginal` or `not_visible`.

Limits: no catalogue was queried (no downloads). For missed planets the catalogue epoch was not available, so the epochs shown come from the best box at the catalogue period, and the counts in the data are given for that epoch and as a range over all epochs. The identification of TIC 354619337 with MASCARA-1 b comes from memory and was not checked.
