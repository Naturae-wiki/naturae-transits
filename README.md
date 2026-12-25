# naturae-transits

A transit-search engine for TESS 2-minute light curves, written in Rust. A transit is the small, regular dip in a star's brightness when a planet passes in front of it. The engine reads the public light-curve files of one star, looks for periodic dips and for single dips, runs checks that separate planet-like signals from eclipsing binaries and variable stars, and writes a report. The same files and the same parameters give the same report on any machine.

The project is a research tool first. Its design is in [`docs/superpowers/specs/2026-12-08-naturae-transits-design.md`](docs/superpowers/specs/2026-12-08-naturae-transits-design.md) (in Italian). The working name is "Naturae Transits"; the final name of the program is not decided.

## Status

- **What the engine does (version 0.5, `transit-core 0.5.0`).** It cleans the light curve, searches it for periodic dips with a box search, and looks for single dips. It then runs checks that point to an eclipsing binary: odd and even depths, a dip at half phase, V shape, too deep a dip. Version 0.5 added two checks: a secondary eclipse at any phase, and a variation locked to the orbit (`PhaseLocked`). A flag is a warning; the signal stays in the report. Details are in [`docs/engine.md`](docs/engine.md).
- **Validation.** Engine 0.5 passed all twelve pre-registered criteria on data it had never seen, on 2026-12-10. The thresholds were fixed before the data was analysed. It is the first version to do so; every earlier version missed at least one criterion. On that data it recovered 96 of 100 known planets, identified 42 of 50 known eclipsing binaries as non-planets (threshold 40), recovered 179 of 180 injected periodic transits of 1000 ppm and deeper with periods up to 7 days, and showed 1 periodic signal without a binary flag per 100 unfiltered bright stars (limit 5). See [`docs/validation.md`](docs/validation.md) and [`validation/REPORT.md`](validation/REPORT.md).
- **Limits.** What the criteria do not cover (copied from the validation report of 0.5):
  1. **Noisy stars.** The injection test uses quiet stars only (noise factor <= 2). In the sector-40 field, 39 of the 90 stars with nothing reported are above that limit, and the informative test of 0.3 on such stars gave 76 % recovery where quiet stars gave 100 %. Sensitivity on roughly two in five bright stars is lower than the injection table of the report and is not covered by a criterion.
  2. **Binaries seen as planets.** 6 of 50 known binaries come out as unflagged signals at the right period. A candidate shown to a volunteer still needs a catalogue cross-match and follow-up; the engine alone does not make a planet.
  3. **Margin on binaries.** 42 against a threshold of 40, with 4 depending on rules written while looking at the previous list. The result is a pass on unseen data, with a small margin.
  4. **One sector, short periods.** All four missed planets have periods above 5 d. The tests say little about periods beyond 12 d.
  5. **Instrumental artefacts still get through.** By eye, the one unflagged periodic signal and the three unmatched dips on the sector-40 field are all instrumental (a one-day background pattern, a momentum-dump step). They are within the criteria, and none is astrophysical.
  6. **Platforms.** Bit-identical results are verified on Apple silicon, on x86_64 under emulation, and on the Linux and Windows machines of GitHub Actions, where the packaged program gives the pinned digest of the test file.
  7. **Known weakness of the noise mask.** The masked noise factor stays well above 1 on clean stars with short-period deep signals (about 1.9 at 1.7 d in a synthetic test), because detrending lifts the flux around each transit beyond the mask. The binary checks are less sensitive than intended; widening the mask is left for a later version.
- **The volunteer side is running.** The commands `link`, `work`, `status`, `unlink` and `campaign` (volunteers lend their computer; the site coordinator hands out stars and compares the reports), the desktop app and the phone library are in this repository; the site coordinator is in the site's own repository. The first public campaign, `tess-s80-bright-1`, was loaded on 2026-12-24; the next ones come from the queue in [`campaigns/queue/`](campaigns/queue/INDEX) ([`docs/campaign-feed.md`](docs/campaign-feed.md)). Taking part still needs an account the site lets in. A signal in a report is not a planet, and nobody calls it one on the strength of this program. See [`docs/volunteer-quickstart.md`](docs/volunteer-quickstart.md), [`docs/desktop-app.md`](docs/desktop-app.md) and [`docs/compute-runbook.md`](docs/compute-runbook.md).
- The packages of version 0.1.1 were published on 2026-12-25 in [`naturae-downloads`](https://github.com/Naturae-wiki/naturae-downloads/releases/latest). They are unsigned (see `docs/volunteer-quickstart.md`). No candidate from this engine has been checked or published.

## Layout

| Path | What it holds |
| --- | --- |
| `crates/transit-core/` | The engine library: FITS reading, cleaning, box search, vetting, single dips, report. No network, no threads, no files except the bytes you give it. |
| `crates/naturae-transits/` | The command-line program, `naturae`. It reads files, downloads light curves from the public TESS bucket, runs the engine over many stars and runs the validation. On this branch it also holds the volunteer commands (`link`, `work`, `status`, `unlink`, `campaign`, `service`) and reads the wiki in a terminal (`search`, `read`, `subjects`, `popular`). |
| `crates/naturae-app/` | The desktop app: the same volunteer work and the wiki, in a window. |
| `crates/naturae-client/`, `crates/transit-protocol/` | What the program and the app share: the connection to the site, the keychain, the messages. |
| `crates/naturae-wiki/` | Reading the wiki's pages, for the terminal and the app. |
| `packaging/` | The installer script and the texts that go in the packages. |
| `docs/engine.md` | How the engine works, step by step. |
| `docs/validation.md` | How the engine is judged, the data each version used, the verdicts. |
| `docs/cli.md` | Every command and option of the program. |
| `docs/volunteer-quickstart.md` | How a volunteer links a computer and runs `work`. |
| `docs/desktop-app.md` | The desktop app. |
| `docs/compute-runbook.md` | How the site owner and the verifier run the campaigns, and what was done of the closed-test plan. |
| `docs/superpowers/specs/` | Design notes. The overall design and one note per engine version (0.2, 0.3, 0.4, 0.5) with the pass thresholds written before the data was analysed. |
| `validation/` | Reports (`REPORT.md` for 0.5, `REPORT-0.3.md`, `REPORT-0.2.md`, `REPORT-0.1.md`), target lists (`targets/`), result files (`results/`) and diagnosis notes and scripts (`diagnosis/`). `validation/data/` holds downloaded light curves and is not tracked. |
| `tools/reference/make_golden.py` | Python script that makes the reference values from astropy used to check the box search. Python is only for the references, not part of the pipeline. |
| `.github/workflows/` | CI (`ci.yml`: format check, clippy and `cargo test` on Linux and Windows; `macos.yml`: the same on macOS, weekly), and the packages (`release.yml`, `release-cli.yml`), tried on clean machines before a draft release. |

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
./target/release/naturae analyze \
    crates/transit-core/tests/fixtures/pimen_s0001_lc.fits --out report.json
```

The report goes to the file; the report digest (a SHA-256 of the report) is printed on standard error. Several sector files of one star can be given in any order. Without `--out` the report is printed on standard output. To fetch other files from the public TESS bucket and analyse them:

```
./target/release/naturae fetch --tic <TIC> --sectors 1,2 --dir data
./target/release/naturae analyze data/<TIC>/*.fits --out report.json
```

All options are in [`docs/cli.md`](docs/cli.md). What the fields of the report mean is in [`docs/engine.md`](docs/engine.md).

## Where to read next

- [`docs/engine.md`](docs/engine.md): how a signal is found and vetted.
- [`docs/validation.md`](docs/validation.md): why the numbers can be trusted, and what they say.
- [`validation/REPORT.md`](validation/REPORT.md): the full report of the validated version (0.5).
- [`docs/volunteer-quickstart.md`](docs/volunteer-quickstart.md): the volunteer commands.

## Licence

The code is under the MIT licence; the text is in [`LICENSE`](LICENSE). The design also plans CC BY 4.0 for published results; no results have been published.
