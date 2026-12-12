# naturae-transits

A transit-search engine for TESS 2-minute light curves, written in Rust. A transit is the small, regular dip in a star's brightness when a planet passes in front of it. The engine reads the public light-curve files of one star, looks for periodic dips and for single dips, runs checks that separate planet-like signals from eclipsing binaries and variable stars, and writes a report. The same files and the same parameters give the same report on any machine.

The project is a research tool first. Its design is in [`docs/superpowers/specs/2026-12-08-naturae-transits-design.md`](docs/superpowers/specs/2026-12-08-naturae-transits-design.md) (in Italian). The working name is "Naturae Transits"; the final name of the program is not decided.

## Status

- The engine works. On held-out data, engine 0.5 recovered 96 of 100 known planets, found 179 of 180 injected transits of 1000 ppm and deeper with periods up to 7 days on quiet stars, identified 42 of 50 known eclipsing binaries as non-planets, and showed 1 periodic signal per 100 unfiltered bright stars as a planet candidate without a binary warning.
- **Engine 0.5 is the first version to pass all twelve validation criteria** (run on 2026-12-10, thresholds fixed beforehand, data never seen by any earlier version). It is the version the validation clears for volunteers. Every earlier version missed at least one criterion; 0.4 was never sent to the held-out test. See [`docs/validation.md`](docs/validation.md) and [`validation/REPORT.md`](validation/REPORT.md).
- The pass has limits the criteria do not cover: sensitivity on noisy stars (about two in five bright stars) is lower; 6 of 50 known binaries still look like planets; the margin on binaries is small (42 against 40); periods beyond 12 days are barely tested; bit-identical results are not yet checked on Linux or Windows hardware. A candidate from the engine is not a planet until it is cross-matched and followed up.
- There is no installer and no public release, and no candidate from this engine has been checked or published.

## Layout

| Path | What it holds |
| --- | --- |
| `crates/transit-core/` | The engine library: FITS reading, cleaning, box search, vetting, single dips, report. No network, no threads, no files except the bytes you give it. |
| `crates/naturae-transits/` | The command-line program. It reads files, downloads light curves from the public TESS bucket, runs the engine over many stars and runs the validation. |
| `docs/engine.md` | How the engine works, step by step. |
| `docs/validation.md` | How the engine is judged, the data each version used, the verdicts. |
| `docs/cli.md` | Every command and option of the program. |
| `docs/superpowers/specs/` | Design notes. The overall design and one note per engine version (0.2, 0.3, 0.4, 0.5) with the pass thresholds written before the data was analysed. |
| `validation/` | Reports (`REPORT.md` for 0.5, `REPORT-0.3.md`, `REPORT-0.2.md`, `REPORT-0.1.md`), target lists (`targets/`), result files (`results/`) and diagnosis notes and scripts (`diagnosis/`). `validation/data/` holds downloaded light curves and is not tracked. |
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
- [`validation/REPORT.md`](validation/REPORT.md): the full report of the validated version (0.5).

## Licence

The code is under the MIT licence; the text is in [`LICENSE`](LICENSE). The design also plans CC BY 4.0 for published results; no results have been published.
