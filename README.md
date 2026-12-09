# naturae-transits

A transit-search engine for TESS 2-minute light curves, written in Rust. A transit is the small, regular dip in a star's brightness when a planet passes in front of it. The engine reads the public light-curve files of one star, looks for periodic dips and for single dips, runs checks that separate planet-like signals from eclipsing binaries and variable stars, and writes a report. The same files and the same parameters give the same report on any machine.

The project is a research tool first. Its design is in [`docs/superpowers/specs/2026-12-08-naturae-transits-design.md`](docs/superpowers/specs/2026-12-08-naturae-transits-design.md) (in Italian). The working name is "Naturae Transits"; the final name of the program is not decided.

## Status

- The engine works. On held-out data it finds known planets (91 of 100 in the last validation), finds injected transits of 1000 ppm and deeper with periods up to 7 days on quiet stars (180 of 180), and no longer turns one isolated dip into a periodic signal (0 of 60).
- **The engine is not cleared for volunteers.** The last validated version is 0.3. It passed 9 of 11 criteria and missed two: it recognised 32 of 50 real eclipsing binaries (need 40), and it showed 6 periodic signals per 100 unfiltered bright stars as planet candidates without a binary warning (limit 5). Every earlier version was also not cleared. See [`docs/validation.md`](docs/validation.md).
- Version 0.4 is in progress. The source on this branch already reports `transit-core 0.4.0` and has new parameters, but their defaults are not final and 0.4 has not been validated. Treat 0.3 as the last validated version.
- Nothing has been distributed. There is no installer, no public release and no candidate from this engine has been checked or published.

## Layout

| Path | What it holds |
| --- | --- |
| `crates/transit-core/` | The engine library: FITS reading, cleaning, box search, vetting, single dips, report. No network, no threads, no files except the bytes you give it. |
| `crates/naturae-transits/` | The command-line program. It reads files, downloads light curves from the public TESS bucket, runs the engine over many stars and runs the validation. |
| `docs/engine.md` | How the engine works, step by step. |
| `docs/validation.md` | How the engine is judged, the data each version used, the verdicts. |
| `docs/cli.md` | Every command and option of the program. |
| `docs/superpowers/specs/` | Design notes. The overall design and one note per engine version (0.2, 0.3, 0.4) with the pass thresholds written before the data was analysed. |
| `validation/` | Reports (`REPORT.md` for 0.3, `REPORT-0.2.md`, `REPORT-0.1.md`), target lists (`targets/`), result files (`results/`) and diagnosis notes and scripts (`diagnosis/`). `validation/data/` holds downloaded light curves and is not tracked. |
| `tools/reference/make_golden.py` | Python script that makes the reference values from astropy used to check the box search. Python is only for the references, not part of the pipeline. |
| `.github/workflows/ci.yml` | CI: format check, clippy and `cargo test` on Linux, macOS and Windows. |

## Build and test

You need a recent stable Rust toolchain (the crates use edition 2024).

```
cargo build --release
cargo test
```

The tests of the search run full period searches, so the workspace builds tests with optimisation (`[profile.test] opt-level = 3`). The astropy agreement tests need downloaded data and reference files, and are ignored by default; see [`docs/validation.md`](docs/validation.md).

## Analyse one star

The repository holds one small test file (TIC 261136679, sector 1). Analyse it, writing the report to a file:

```
./target/release/naturae-transits analyze \
    crates/transit-core/tests/fixtures/pimen_s0001_lc.fits --out report.json
```

The report goes to the file; the report digest (a SHA-256 of the report) is printed on standard error. Several sector files of one star can be given in any order. Without `--out` the report is printed on standard output. To fetch other files from the public TESS bucket and analyse them:

```
./target/release/naturae-transits fetch --tic <TIC> --sectors 1,2 --dir data
./target/release/naturae-transits analyze data/<TIC>/*.fits --out report.json
```

All options are in [`docs/cli.md`](docs/cli.md). What the fields of the report mean is in [`docs/engine.md`](docs/engine.md).

## Where to read next

- [`docs/engine.md`](docs/engine.md): how a signal is found and vetted.
- [`docs/validation.md`](docs/validation.md): why the numbers can be trusted, and what they say.
- [`validation/REPORT.md`](validation/REPORT.md): the full report of the last validated version (0.3).

## Licence

The code is under the MIT licence; the text is in [`LICENSE`](LICENSE). The design also plans CC BY 4.0 for published results; no results have been published.
