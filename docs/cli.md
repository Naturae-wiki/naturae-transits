# Command-line reference

The program is `naturae-transits` (the working name; the final name is not decided). Build it with `cargo build --release`; the binary is `./target/release/naturae-transits`. This page is written from `crates/naturae-transits/src/main.rs` and the program's own `--help`. What the analysis does is in [engine](engine.md); what the validation commands measure is in [validation](validation.md).

```
naturae-transits <COMMAND>
```

Global options: `-h, --help`, `-V, --version`. The version printed is the Cargo package version of the workspace, not the engine version. The engine version is the `algorithm` string in every report (`transit-core 0.5.0` in the source on this branch; 0.3 is the last validated version, 0.4 was not sent to the held-out test, 0.5 is measured on already-seen data only).

| Command | Purpose |
| --- | --- |
| `analyze` | Search the light curves of one star (files) or of many (`--tic-dir`). |
| `dump` | Write the cleaned light curve of one file as CSV. |
| `fetch` | Download 2-minute light curves of one star from the public TESS bucket. |
| `grid` | Print the engine's period grid for a baseline. |
| `validate` | Measure the engine: `planets`, `binaries`, `field`, `quiet`, `inject`. |

Commands that download use the public TESS bucket `https://stpubdata.s3.amazonaws.com/`. Only 2-minute light-curve files (`*-s_lc.fits`, not `fast-lc`) are used.

## Engine parameters file

`analyze` and every `validate` command take `--params <FILE>`. The file is JSON with **every** field of the engine's `Params`, in the form of the `params` object of a report. A partial file, a missing file and unknown field names are errors. Without the option the defaults are used ([engine](engine.md), section 10). The easy way to make a file is to copy the `params` object of a report and edit it. The choice fields are strings: `"detection_noise"` is `"Whole"` or `"MaskedPrimary"`; `"vetting_noise"` is `"Whole"`, `"MaskedPrimary"` or `"MaskedBoth"`. Since engine 0.5 the file must also hold the switches `"secondary_anywhere"` and `"phase_locked"` (`true` or `false`) and the five `PhaseLocked` thresholds `"phase_locked_corr_min"`, `"phase_locked_amp_ratio_min"`, `"phase_locked_min_cycles"`, `"phase_locked_bins"`, `"phase_locked_min_common_bins"`; a 0.4 parameters file is refused until they are added. `dump` and `grid` always use the defaults.

## `analyze`

```
naturae-transits analyze [OPTIONS] [FILES]...
naturae-transits analyze --tic-dir <DIR> [--out-dir <DIR>] [--jobs <N>] [--params <FILE>]
```

Files mode: give the SPOC light-curve files of **one** star, in any order. One report is written.

Directory mode: `--tic-dir` names a directory with one sub-directory of FITS files per star. Each sub-directory is analysed as one star and gives `<tic>.json`.

| Option | Meaning |
| --- | --- |
| `[FILES]...` | Light-curve files of one star. Required unless `--tic-dir` is given; cannot be combined with it. |
| `--tic-dir <DIR>` | Directory of star sub-directories. Cannot be combined with files or `--out`. |
| `--out <FILE>` | Files mode: write the report here instead of standard output. |
| `--out-dir <DIR>` | Directory mode only: where to write the `<tic>.json` reports. Default `.`; created if missing. |
| `--jobs <N>` | Directory mode only: stars analysed in parallel. Default: half the cores, at least 1. |
| `--params <FILE>` | Parameters file (see above). |

Output. The report is pretty-printed JSON (fields in [engine](engine.md), section 8). Since engine 0.5 every periodic signal also carries `secondary_anywhere_snr`, `secondary_anywhere_phase`, `phase_locked_corr` and `phase_locked_amplitude` (`null` when the rule is off or cannot be evaluated), and `flags` may hold `PhaseLocked`. In files mode the digest (SHA-256 of the report) is printed to standard error as `digest: <hex>`. In directory mode each star prints `<tic> digest: <hex>` to standard error. A failed star prints `error: ...`; after all stars are done the command fails if any failed. Errors name the file at fault: unreadable, not FITS, files of different stars, the same sector twice, no files, or an empty `--tic-dir`.

Examples:

```
naturae-transits analyze data/261136679/*.fits --out report.json
naturae-transits analyze --tic-dir data --out-dir reports --jobs 4
```

## `dump`

```
naturae-transits dump <FILE> --csv <CSV>
```

Cleans one file with the default parameters ([engine](engine.md), section 1) and writes `time,flux,flux_err` rows to `<CSV>`. Fails if fewer than `min_points` usable points remain. Used for plots and for the astropy reference script.

## `fetch`

```
naturae-transits fetch --tic <TIC> --sectors <S,S,...> --dir <DIR>
```

| Option | Meaning |
| --- | --- |
| `--tic <TIC>` | TIC identifier of the star. |
| `--sectors <LIST>` | Sectors to fetch, comma separated. Required. |
| `--dir <DIR>` | Download directory. Files go to `<DIR>/<tic>/`. |

For each sector the command looks up the 2-minute light curve in the bucket and downloads it, unless a readable copy is already there. It prints one line per sector: the path, or `no 2-minute file`. A download is checked as a valid light curve. The command fails if any sector fails; a sector with no 2-minute file is not a failure.

## `grid`

```
naturae-transits grid --baseline <DAYS>
```

Prints the engine's trial periods, one per line, for a sector baseline (last minus first time of the cleaned curve) in days, using the default parameters. Used by the astropy reference script so both searches use the same grid.

## `validate`

```
naturae-transits validate [--params <FILE>] <KIND> [OPTIONS]
```

`--params` is global to all `validate` kinds. Every kind that analyses stars downloads missing files into `<DIR>/<tic>/`, writes a JSON result file and prints the pass criteria with PASS or MISSED. A run completes whatever the counts are. In all of them `--jobs <N>` sets the number of parallel stars, trials or candidates (default half the cores, at least 1). Target lists are CSV files with `#` comment lines, a header line and rows ([`validation/targets/`](../validation/targets/)).

### `validate planets`

```
naturae-transits validate planets --targets <CSV> --dir <DIR> --out <JSON> [--jobs <N>]
```

Known planets. List columns: `tic,sector,period_days,depth_ppm,tmag`. Each star's listed sector is analysed. A planet is recovered if the periodic signal has a period within 1 % of the catalogue period. "Flagged as a likely binary" means any of `OddEvenMismatch`, `SecondaryEclipse`, `VShaped`, `TooDeep` and, since engine 0.5, `PhaseLocked`; the same set is used by `binaries`, `field` and `inject`. Each record carries the engine's signal with all its fields. Criteria printed: planets recovered (at least 85), recovered planets flagged as likely binaries (at most 10 %) and, since engine 0.4, planets with a periodic-variable label instead of a recovered signal (at most 3 per 100 listed, and at most 3).

### `validate binaries`

```
naturae-transits validate binaries --targets <CSV> --dir <DIR> --out <JSON> [--jobs <N>]
```

Known eclipsing binaries. List columns: `tic,sector,period_days`. Since engine 0.4 the criterion is "identified as a non-planet at the catalogue period": a binary-flagged signal or a periodic-variable label at the catalogue period or half of it (within 1 %), at least 40. The old count, "recognised" (a binary-flagged signal at the period or half of it), is printed and recorded as information. Since engine 0.5 the summary also records, as information, the binaries identified only through the new rules: `identified_only_by_secondary_anywhere` (the signal would carry no binary flag without the `secondary_anywhere` rule: its only binary flag is `SecondaryEclipse` and the half-phase `secondary_snr` is not above `secondary_snr_max`), `identified_only_by_phase_locked` (its only binary flag is `PhaseLocked`) and `identified_only_by_0_5_rules` (no binary flag without both rules).

### `validate field`

```
naturae-transits validate field --sector <N> --count <N> --dir <DIR> --out <JSON> \
    --targets-out <CSV> --quiet-out <CSV> [--jobs <N>]
```

Unfiltered bright stars. The candidates are the TIC ids with a 2-minute light curve in the sector, in bucket listing order. A candidate is rejected if it is in the NASA Exoplanet Archive TOI table (fetched when the command runs) or its `TESSMAG` is missing or above 10. There is no filter on the engine's result. The run stops at the `--count`-th analysed star.

| Option | Meaning |
| --- | --- |
| `--sector` | Sector whose listing gives the candidates. |
| `--count` | Number of stars to analyse. |
| `--out` | JSON with every examined candidate, the summary and the criteria. |
| `--targets-out` | The analysed stars as `tic,sector,tmag`. |
| `--quiet-out` | The first 20 analysed stars with no periodic signal, no dip, no periodic-variable label (engine 0.4) and a sector noise factor of 2 or less, in the format `inject --targets` reads. |

Criteria printed, per 100 stars: periodic signals (at most 15), periodic signals without a binary flag (at most 5), dips not matching a periodic signal (at most 25). Since engine 0.4 the number of stars with a periodic-variable label is printed as information; labels are not periodic signals and do not enter the criteria.

### `validate quiet`

```
naturae-transits validate quiet --dir <DIR> --out <CSV> --candidates <JSON> [--jobs <N>]
```

The first way of building quiet stars: sectors 1 and 2, filtered by what the engine reports. Superseded by `validate field`; kept for the version 0.1 validation. Since engine 0.4 it applies the same quiet-star rule as `validate field` (no signal, no dip, no variable label, sector noise factor 2 or less), so it no longer reproduces the 0.1 list. `--out` is the list (`tic,sector,tmag`); `--candidates` is a JSON file with every examined candidate.

### `validate inject`

```
naturae-transits validate inject --targets <CSV> --dir <DIR> --seed <N> --out <JSON> \
    [--selection <JSON>] [--jobs <N>]
```

Injects transits into the raw flux of quiet stars and measures how many the engine recovers.

| Option | Meaning |
| --- | --- |
| `--targets` | Quiet-star list, `tic,sector,tmag` (from `validate field --quiet-out`, or the older `validate quiet`). |
| `--seed` | Seed for injection phases and dip times. The reports use 1. |
| `--selection` | The JSON of `validate field` (or `quiet`); copied into the output as provenance. |

The injection grid is fixed in the code: periodic depths 200, 500, 1000, 2000, 5000 ppm times periods 1, 3, 7, 12 d, and single dips of 1000, 2000 and 5000 ppm lasting 4 h. Criteria printed: periodic recovery (pooled, depth 1000 ppm or more and period 7 d or less, at least 90 %), recovered injections flagged as binaries (at most 5 %), single-dip recovery (depth 2000 ppm or more, at least 80 %), single dips that become a periodic signal (at most 5 %). Method details are in [validation](validation.md).

## Tests that are not commands

The agreement with astropy is a test, not a command; see [validation](validation.md) for how to run it.
