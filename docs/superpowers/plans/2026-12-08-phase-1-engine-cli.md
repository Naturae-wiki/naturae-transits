# Naturae Transits, phase 1: search engine and command line — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust library that finds transit signals in TESS 2-minute light curves with bit-identical results on every machine, a command-line tool around it, and a validation run on real data that says whether it is good enough to hand to volunteers.

**Architecture:** A Cargo workspace with two crates. `transit-core` is pure computation (bytes in, report out; no network, no files, no threads). `naturae-transits` is the binary: it downloads files from the public TESS bucket, runs the core in parallel across stars, and runs the validation campaigns. Every sector of a star is analysed on its own; one report per star.

**Tech Stack:** Rust 1.99 (edition 2024), serde + serde_json, sha2, thiserror, clap, ureq, rayon, anyhow. Python (astropy, numpy) through `uv run` only to regenerate reference values.

**Spec:** `docs/superpowers/specs/2026-12-08-naturae-transits-design.md` (Italian). This plan covers its phase 1 only. Phases 2–5 (coordinator, desktop app, candidate pages, first campaign) get their own plans; `transit-protocol` is created in phase 2.

## Global Constraints

- Repository root: `/Users/marchica/Progetti/naturae-transits`. Local git only: do not create a GitHub repository and do not push.
- Licence MIT, copyright "Naturae contributors". Code, comments, commit messages and docs in English.
- `transit-core` does no I/O and spawns no threads. Its arithmetic on `f64` uses only `+ - * /`, `sqrt`, `floor`, `round`, `abs`, `rem_euclid`, comparisons and integer conversions. No `sin`, `exp`, `ln`, `powf`, `mul_add`, no SIMD intrinsics, no `-C target-cpu`. This is what makes results bit-identical across platforms.
- Sums over samples run in index order. Sorting floats uses `f64::total_cmp`.
- No `unsafe`, no `unwrap`/`expect`/indexing that can panic on input data in non-test code of `transit-core`. Bad input is an `Err` or a sector status, never a panic.
- Input: SPOC 2-minute light curves (`*_lc.fits`), PDCSAP flux, rows with `QUALITY == 0` only.
- No model or tool names in commits. Commit after every task with a Conventional Commits subject.
- Tests that need the network or downloaded data are `#[ignore]` or CLI commands; `cargo test` works offline.
- The validation thresholds in Task 10 and 11 are fixed here, before any result exists. If a run misses them, stop and report the numbers. Do not change thresholds, parameters or target lists to make a run pass.

## Parameters (defaults, all in `Params`)

| Field | Default | Meaning |
| --- | --- | --- |
| `min_points` | `500` | fewer clean points in a sector: sector status `InsufficientData` |
| `detrend_window_days` | `1.0` | sliding median window |
| `clip_sigma` | `5.0` | upward-only outlier cut after detrending |
| `period_min_days` | `0.5` | |
| `bin_minutes` | `20.0` | phase bin width for BLS |
| `duration_bins` | `[3, 4, 6, 9, 12, 18]` | trial durations in bins (1 h to 6 h) |
| `max_duty_cycle` | `0.15` | a trial duration longer than this share of the period is skipped |
| `periodic_snr_min` | `7.1` | below this no periodic signal is reported |
| `single_durations_hours` | `[1.0, 2.0, 3.0, 4.0, 6.0, 8.0]` | |
| `single_snr_min` | `8.0` | |
| `max_single_dips` | `5` | per sector |
| `gap_hours` | `0.5` | a spacing above this between kept points is a gap |
| `odd_even_sigma_max` | `3.0` | above: flag `OddEvenMismatch` |
| `secondary_snr_max` | `5.0` | above: flag `SecondaryEclipse` |
| `shape_ratio_max` | `1.3` | above: flag `VShaped` |
| `depth_max` | `0.05` | above: flag `TooDeep` |
| `gap_fraction_max` | `0.5` | above: flag `NearGaps` |
| `min_transits` | `2` | below: flag `FewTransits` |

## Review Focus

1. A sector whose flux is all NaN, or with fewer than `min_points` clean rows: the report lists it with status `InsufficientData`; other sectors are still analysed. (Task 3, Task 7)
2. A truncated or corrupt FITS file (interrupted download): `read_sector` returns `Err`, never panics, and the CLI names the file. (Task 2, Task 8)
3. A deep eclipse (flux down to 0.5): it survives cleaning, because clipping is upward only and normalisation uses the median. (Task 3)
4. The orbit gap of about a day in the middle of every sector: no single dip is reported at the edge of a gap without the `NearGaps` flag, and detrending does not divide by an empty window. (Task 3, Task 6)
5. The same files given in another order, or one file given twice: same report digest in the first case, `Err(DuplicateSector)` in the second. (Task 7)

## Files

```
Cargo.toml                      workspace
LICENSE  README.md  .gitignore  .github/workflows/ci.yml
crates/transit-core/src/
  lib.rs        re-exports, ALGORITHM constant
  types.rs      SectorData, LightCurve, Params, Report and its parts
  fits.rs       minimal FITS binary-table reader
  prepare.rs    quality cut, normalise, detrend, clip
  bls.rs        period grid and box search
  vet.rs        checks on a periodic signal
  dips.rs       single-dip search
  analyze.rs    one star: files in, Report out, digest
  synth.rs      deterministic noise and box injection (tests and validation)
crates/transit-core/tests/fixtures/pimen_s0001_lc.fits   (about 2 MB, public domain)
crates/transit-core/tests/golden/*.json                  reference values from Python
crates/naturae-transits/src/
  main.rs       clap commands
  mast.rs       file lookup and download from the public bucket
  run.rs        analyze / dump commands
  validate.rs   planets, binaries, inject campaigns and their report
tools/reference/make_golden.py   uv script, regenerates tests/golden
validation/targets/*.csv         target lists (committed)
validation/data/                 downloaded FITS (git-ignored)
validation/REPORT.md             results of Task 10 and 11
```

## Agents

| Task | Model | Effort | Why |
| --- | --- | --- | --- |
| 1 Scaffold and types | sonnet | low | mechanical, everything is spelled out |
| 2 FITS reader | sonnet | medium | well-known format, clear tests |
| 3 Cleaning | sonnet | medium | standard, a few edge cases named here |
| 4 BLS | opus | high | numerics, wrap-around, determinism; errors here are silent |
| 5 Vetting | sonnet | medium | formulas given |
| 6 Single dips | sonnet | medium | formulas given |
| 7 Analyze and CLI | sonnet | medium | glue with a strict ordering rule |
| 8 Download | sonnet | low | one HTTP listing and a download |
| 9 Python comparison | sonnet | medium | cross-language tolerance check |
| 10 Planets and binaries | opus | high | real data, external catalogues, failures of unknown cause |
| 11 Injection and report | opus | high | decides whether the engine passes |
| Reviews of 1–3, 5–9 | sonnet | medium | |
| Reviews of 4, 10, 11 and the final one | opus | high | |

---

### Task 1: Workspace and types

**Files:** Create everything under "Files" that is not owned by a later task: root files, both crates with empty modules declared in `lib.rs`, `types.rs`, `synth.rs`.

**Produces** (all `pub`, all data types derive `Debug, Clone, PartialEq, Serialize, Deserialize`):

```rust
pub const ALGORITHM: &str = "transit-core 0.1.0";

pub struct SectorData { pub tic: u64, pub sector: u16, pub time: Vec<f64>, pub flux: Vec<f64>, pub flux_err: Vec<f64>, pub quality: Vec<i32> }
pub struct LightCurve { pub time: Vec<f64>, pub flux: Vec<f64>, pub flux_err: Vec<f64> }   // time in BTJD days, ascending; flux around 1
pub struct Params { /* the table above, same names and types; impl Default */ }

pub enum SectorStatus { Analysed, InsufficientData }
pub struct SectorSummary { pub sector: u16, pub sha256: String, pub status: SectorStatus, pub n_points: usize, pub baseline_days: f64 }
pub enum Flag { OddEvenMismatch, SecondaryEclipse, VShaped, TooDeep, NearGaps, FewTransits }
pub struct PeriodicSignal { pub sector: u16, pub period_days: f64, pub t0_btjd: f64, pub duration_days: f64, pub depth: f64, pub depth_err: f64, pub snr: f64, pub sde: f64, pub n_transits: u32, pub odd_depth: f64, pub even_depth: f64, pub odd_even_sigma: f64, pub secondary_depth: f64, pub secondary_snr: f64, pub shape_ratio: f64, pub gap_fraction: f64, pub flags: Vec<Flag> }
pub struct SingleDip { pub sector: u16, pub t0_btjd: f64, pub duration_days: f64, pub depth: f64, pub depth_err: f64, pub snr: f64, pub n_points: u32, pub shape_ratio: f64, pub near_gap: bool, pub matches_periodic: bool }
pub struct Report { pub algorithm: String, pub params: Params, pub tic: u64, pub sectors: Vec<SectorSummary>, pub periodic: Vec<PeriodicSignal>, pub dips: Vec<SingleDip> }

impl PeriodicSignal { pub fn likely_eclipsing_binary(&self) -> bool }  // any of OddEvenMismatch, SecondaryEclipse, VShaped, TooDeep

// synth.rs
pub struct Rng;  impl Rng { pub fn new(seed: u64) -> Self; pub fn next_u64(&mut self) -> u64; pub fn uniform(&mut self) -> f64; pub fn gaussian(&mut self) -> f64 }
pub fn flat_curve(start: f64, days: f64, cadence_minutes: f64, sigma: f64, seed: u64) -> LightCurve   // flux = 1 + sigma*gaussian, flux_err = sigma
pub fn inject_box(lc: &mut LightCurve, period: f64, t0: f64, duration: f64, depth: f64)              // multiplies flux by (1 - depth) in transit
```

`Rng` is splitmix64; `uniform` is the top 53 bits over 2^53; `gaussian` is the sum of 12 uniforms minus 6 (no transcendental functions).

- [ ] **Step 1:** `git init`, workspace, crates, `cargo add` the stack above, MIT licence, `.gitignore` (`target/`, `validation/data/`), README with one paragraph and the build command, CI running `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` on ubuntu, macos and windows.
- [ ] **Step 2:** Write tests in `types.rs` and `synth.rs`: `Params::default()` equals the table; `Report` round-trips through `serde_json`; `Rng::new(1)` gives the same first three `next_u64` values on two instances; `flat_curve(0.0, 27.0, 2.0, 5e-4, 7)` has 19440 points, mean flux within `1e-4` of 1; `inject_box` with depth 0.01 lowers exactly the points with `(t - t0 + duration/2).rem_euclid(period) < duration`; `likely_eclipsing_binary` is false for `[NearGaps, FewTransits]` and true for `[VShaped]`.
- [ ] **Step 3:** Run `cargo test` (fails), implement, run again (passes), `cargo clippy --all-targets -- -D warnings` clean.
- [ ] **Step 4:** Commit `feat: workspace, shared types and synthetic curves`.

### Task 2: FITS reader

**Files:** `crates/transit-core/src/fits.rs`, `tests/fixtures/pimen_s0001_lc.fits`, `tests/golden/pimen_s0001.json`, `tools/reference/make_golden.py`.

**Produces:**

```rust
pub enum FitsError { Truncated, NotFits, MissingKey(&'static str), MissingColumn(&'static str), UnsupportedColumn(String) }  // thiserror
pub fn read_sector(bytes: &[u8]) -> Result<SectorData, FitsError>
```

Format facts: 2880-byte blocks of 80-character cards, header ends at `END`; data is big-endian and padded to a block. `TICID` and `SECTOR` are integer cards in the primary header. The first extension is a `BINTABLE` with `NAXIS1` (row bytes), `NAXIS2` (rows), `TFIELDS`, `TTYPEn`, `TFORMn`. Needed columns: `TIME` (`D`), `PDCSAP_FLUX` (`E`), `PDCSAP_FLUX_ERR` (`E`), `QUALITY` (`J`). Column widths to step over: `D`=8, `E`=4, `J`=4, `I`=2, `K`=8, `B`=1, `L`=1, `A`=1, each times its repeat count; anything else is `UnsupportedColumn`. All rows are returned, NaN included; filtering is Task 3.

- [ ] **Step 1:** Download the fixture: `curl -fL -o crates/transit-core/tests/fixtures/pimen_s0001_lc.fits https://stpubdata.s3.amazonaws.com/tess/public/tid/s0001/0000/0002/6113/6679/tess2018206045859-s0001-0000000261136679-0120-s_lc.fits`.
- [ ] **Step 2:** Write `tools/reference/make_golden.py` (PEP 723 header: `astropy`, `numpy`; run with `uv run`). Its `fits` subcommand writes `pimen_s0001.json` with: `tic`, `sector`, `n_rows`, `n_quality_zero`, and for row indices `0`, `1000`, `n_rows-1` the `time`, `pdcsap_flux`, `pdcsap_flux_err`, `quality` as `float.hex()` strings (NaN as `"nan"`). Run it and commit the JSON.
- [ ] **Step 3:** Write tests: fixture matches the golden file exactly (compare bits); a FITS built in the test with 3 rows and columns `TIME, PDCSAP_FLUX, PDCSAP_FLUX_ERR, QUALITY` reads back; fixture cut at byte 5000 and at `len - 1` gives `Err(Truncated)`; 2880 zero bytes gives `Err(NotFits)`; a table without `PDCSAP_FLUX` gives `Err(MissingColumn("PDCSAP_FLUX"))`. Expected `tic == 261136679`, `sector == 1`.
- [ ] **Step 4:** Run (fails), implement, run (passes), clippy clean. Commit `feat: read TESS light-curve FITS files`.

### Task 3: Cleaning

**Files:** `crates/transit-core/src/prepare.rs`.

**Consumes:** `SectorData`, `LightCurve`, `Params`. **Produces:**

```rust
pub fn clean_sector(raw: &SectorData, p: &Params) -> Option<LightCurve>   // None: fewer than p.min_points rows survive
pub fn sliding_median(time: &[f64], flux: &[f64], window_days: f64) -> Vec<f64>
pub fn median(values: &mut [f64]) -> f64                                  // mean of the two middle values for even length
```

Steps of `clean_sector`, in this order:
1. Keep rows with `quality == 0` and finite `time`, `flux`, `flux_err`, `flux_err > 0`. Sort by time.
2. Divide flux and error by the median flux.
3. Trend = `sliding_median` over points with `|t_j - t_i| <= window/2`. Divide flux and error by the trend.
4. `sigma = 1.4826 * median(|flux - 1|)`. Drop points with `flux > 1 + clip_sigma * sigma`. Nothing is dropped below 1.
5. Return `None` if fewer than `min_points` remain.

- [ ] **Step 1:** Write tests: rows with non-zero quality or NaN are gone; output time is ascending; a curve `1000 * (1 + 0.01 * t/27)` comes out within `1e-3` of 1 everywhere; a point at `1.05` on a `sigma = 5e-4` curve is removed and a point at `0.5` is kept (Review Focus 3); a curve with no points between day 12 and day 13.2 is cleaned without NaN or infinity in the output (Review Focus 4); all-NaN flux gives `None` (Review Focus 1); 499 good rows give `None`, 500 give `Some`; a box of depth 0.002 and duration 3 h keeps a mean in-transit depth above 0.0017 after cleaning.
- [ ] **Step 2:** Run (fails), implement, run (passes), clippy clean. Commit `feat: clean and detrend a sector`.

### Task 4: Box Least Squares

**Files:** `crates/transit-core/src/bls.rs`.

**Consumes:** `LightCurve`, `Params`. **Produces:**

```rust
pub struct BlsPeak { pub period: f64, pub t0: f64, pub duration: f64, pub depth: f64, pub depth_err: f64, pub snr: f64, pub sde: f64 }
pub fn period_grid(baseline_days: f64, p: &Params) -> Vec<f64>
pub fn search(lc: &LightCurve, p: &Params) -> Option<BlsPeak>     // None: empty grid
pub fn box_stats(lc: &LightCurve, period: f64, t0: f64, duration: f64) -> (f64, f64)   // (depth, depth_err) for a fixed box; used by Task 5
```

Algorithm (this is the part the signature does not determine):

- `bw = bin_minutes / 1440`, `d_min = duration_bins[0] * bw`, `baseline = t_last - t_first`.
- Grid: frequencies `f_k = 1/period_min - k * df` with `df = d_min / baseline^2`, for `k = 0, 1, ...` while `1/f_k <= baseline / 2`. Periods are `1/f_k`, so ascending.
- Weights `w_i = 1 / flux_err_i^2`. `y_i = flux_i - median(flux)`: the level outside transit is the median of the cleaned curve, not the mean of the points outside the box, so that a periodic brightening is not read as a dip everywhere else.
- For each period `P`: `nb = floor(P / bw)` as an integer, at least `duration_bins.last() + 1`, otherwise skip the period. Bin index of a point: `floor(((t_i - t_first).rem_euclid(P)) / P * nb)`, clamped to `nb - 1`. Accumulate `w` and `w*y` per bin.
- For each `m` in `duration_bins` with `m <= max_duty_cycle * nb` and each start bin `s` in `0..nb`: sum the `m` bins from `s`, wrapping. `w_in`, `h_in`. Skip if `w_in <= 0`. `depth = -h_in / w_in`, `depth_err = sqrt(1/w_in)`, `snr = depth / depth_err`.
- The score of a period is its largest `snr`. The peak is the period with the largest score; ties go to the lower index (period, then `m`, then `s`). `t0 = t_first + (s + m/2) * P / nb`, `duration = m * P / nb`.
- `sde = (best_score - mean(scores)) / population_std(scores)`; `0.0` if the standard deviation is 0.

- [ ] **Step 1:** Write tests, all on `synth::flat_curve(1325.0, 27.0, 2.0, 5e-4, seed)`:
  - `period_grid(27.0, &Params::default())`: first value `0.5` exactly, ascending, last `<= 13.5`, length between 30000 and 40000.
  - Box `P = 3.7`, `t0 = 1326.3`, duration `0.125`, depth `0.002`, seed 11: `|period - 3.7| / 3.7 < 2e-3`, `|depth - 0.002| < 3e-4`, `snr > 20`, `sde > 8`, `((t0 - 1326.3 + 1.85).rem_euclid(3.7) - 1.85).abs() < 0.02`, `duration` between `0.08` and `0.17`.
  - Same with `t0 = 1325.01` (the transit straddles phase 0): same assertions. This is the wrap-around case.
  - No injection, seeds 1, 2, 3: `snr < 7.1`.
  - A brightening box (depth `-0.002`): `snr < 7.1`.
  - Two calls on the same input return values with identical bits (`to_bits`).
  - A 0.9-day curve returns `None`.
  - `box_stats` on the injected curve at the true parameters gives depth within `2e-4` of `0.002`.
- [ ] **Step 2:** Run (fails), implement, run (passes). The default-parameter search on one 27-day curve must take under 20 s in `--release` on this machine; say the measured time in the task report. Clippy clean.
- [ ] **Step 3:** Commit `feat: box least squares search`.

### Task 5: Vetting a periodic signal

**Files:** `crates/transit-core/src/vet.rs`.

**Consumes:** `BlsPeak`, `bls::box_stats`, `LightCurve`, `Params`. **Produces:**

```rust
pub fn vet_periodic(sector: u16, lc: &LightCurve, peak: &BlsPeak, p: &Params) -> PeriodicSignal
pub fn has_gap_near(lc: &LightCurve, t_center: f64, half_width: f64, p: &Params) -> bool   // also used by Task 6
```

Definitions. All depths are measured against the median of the curve, with the formulas of Task 4 (`depth = median - weighted mean of the selected points`, `depth_err = sqrt(1 / sum of their weights)`). In transit: `(t - t0 + duration/2).rem_euclid(period) < duration`, the same membership as `bls::box_stats`. Epoch number of a point: `floor((t - t0 + duration/2) / period)`.
- `n_transits`: epochs with at least 3 in-transit points.
- `odd_depth`, `even_depth`: depth from the in-transit points of odd epochs and of even epochs. `odd_even_sigma = |odd - even| / sqrt(odd_err^2 + even_err^2)`; all three are `0.0` if either side has no points.
- `secondary_depth`, `secondary_snr`: `box_stats` at `t0 + period / 2`, same duration.
- `shape_ratio`: depth from the in-transit points within `duration / 4` of the transit centre, divided by the depth from all in-transit points; `1.0` if there are none or the full depth is not positive.
- `has_gap_near`: true if two consecutive points more than `gap_hours` apart exist with either of them inside `[t_center - half_width, t_center + half_width]`, or if that interval contains no point, or if it reaches outside the curve.
- `gap_fraction`: share of epochs inside the time span for which `has_gap_near(center, duration, p)` is true.
- Flags per the parameter table.

- [ ] **Step 1:** Write tests on synthetic curves (sigma `2e-4`): a box of depth 0.003 gets no flags and `shape_ratio` within 0.15 of 1; alternating depths 0.004 and 0.002 give `OddEvenMismatch`; an extra box of depth 0.001 at half phase gives `SecondaryEclipse`; a triangular dip (depth falling linearly to 0 at the edges, peak 0.004) gives `shape_ratio > 1.3` and `VShaped`; depth 0.2 gives `TooDeep`; removing all points within 0.2 d of every second transit gives `gap_fraction >= 0.5` and `NearGaps`; a period of 20 d in a 27 d curve gives `n_transits == 1` and `FewTransits`. For each of the first four, `likely_eclipsing_binary()` matches the expectation.
- [ ] **Step 2:** Run (fails), implement, run (passes), clippy clean. Commit `feat: checks on periodic signals`.

### Task 6: Single dips

**Files:** `crates/transit-core/src/dips.rs`.

**Consumes:** `LightCurve`, `Params`, `vet::has_gap_near`, `PeriodicSignal`. **Produces:**

```rust
pub fn search(sector: u16, lc: &LightCurve, periodic: Option<&PeriodicSignal>, p: &Params) -> Vec<SingleDip>
```

Algorithm: with weights and `y` as in Task 4, for every duration `d` and every point index `i` as centre, take the points with `|t_j - t_i| <= d/2` (two moving indices, so the whole scan is linear per duration). Require at least 5 points. `depth`, `depth_err`, `snr` as in Task 4. Collect every `(i, d)` with `snr >= single_snr_min`, sort by `snr` descending (ties: earlier time, shorter duration), and accept greedily, skipping any whose interval overlaps an accepted one; stop at `max_single_dips`. Output sorted by time. `near_gap = has_gap_near(t0, d, p)`. `shape_ratio` as in Task 5. `matches_periodic`: the dip centre is within `duration/2` of a transit of `periodic`.

- [ ] **Step 1:** Write tests (27-day curve, sigma `3e-4`): one box of depth 0.003 and duration 4 h at day 10.0 gives exactly one dip, `|t0 - 10.0| < 0.03`, duration 3 h, 4 h or 6 h, `near_gap == false`; flat noise with seeds 1, 2, 3 gives none; eight boxes give 5 dips; the same box placed 0.1 d after a gap from day 12 to 13.2 gives `near_gap == true` (Review Focus 4); a periodic box signal with its `PeriodicSignal` passed in gives dips that all have `matches_periodic == true`; a brightening gives none.
- [ ] **Step 2:** Run (fails), implement, run (passes), clippy clean. Commit `feat: single-dip search`.

### Task 7: One star, one report; `analyze` and `dump` commands

**Files:** `crates/transit-core/src/analyze.rs`, `crates/naturae-transits/src/{main.rs,run.rs}`.

**Produces:**

```rust
pub enum AnalyzeError { NoFiles, Fits { index: usize, source: FitsError }, MixedStars, DuplicateSector(u16) }
pub fn analyze(files: &[&[u8]], p: &Params) -> Result<Report, AnalyzeError>
impl Report { pub fn canonical_json(&self) -> String; pub fn digest(&self) -> String }   // serde_json compact; lowercase hex SHA-256 of it
```

`analyze`: read every file, check one `tic`, reject repeated sectors, sort by sector. Per sector: SHA-256 of the file bytes, `clean_sector`; if `None`, status `InsufficientData` with `n_points = 0`, `baseline_days = 0.0`; otherwise BLS, and if `snr >= periodic_snr_min`, `vet_periodic` and push; then `dips::search`. `periodic` and `dips` are ordered by sector, then time.

CLI:
- `naturae-transits analyze <FILE>... [--out report.json]` prints the report (pretty) and, on stderr, `digest: <hex>`.
- `naturae-transits analyze --tic-dir <DIR> [--out-dir <DIR>] [--jobs N]`: `DIR` holds one sub-directory per star with its FITS files; stars run in parallel with rayon; one `<tic>.json` each. Default `--jobs` is half the cores.
- `naturae-transits dump <FILE> --csv out.csv`: `time,flux,flux_err` of the cleaned curve, values written with `{:?}` (shortest round-trip).

- [ ] **Step 1:** Write tests in `analyze.rs`, building FITS bytes with a helper that writes a `SectorData` back to FITS (test-only): two sectors in either order give the same `digest()` (Review Focus 5); the same sector twice gives `Err(DuplicateSector(1))`; two different `tic` give `Err(MixedStars)`; an empty slice gives `Err(NoFiles)`; a sector of all-NaN flux beside a good one gives statuses `[InsufficientData, Analysed]` in sector order (Review Focus 1); garbage bytes as second file give `Err(Fits { index: 1, .. })`; a sector with an injected box (`P = 3.7`, depth 0.002) gives one `PeriodicSignal` with `sector` set; `report.algorithm == ALGORITHM`.
- [ ] **Step 2:** Write an `#[ignore]`-free integration test on the fixture: `analyze(&[pimen])` succeeds with status `Analysed` and `n_points > 15000`. Do not assert that the planet is found here; Task 10 measures that.
- [ ] **Step 3:** Run (fails), implement core and CLI, run (passes). Run `cargo run --release -p naturae-transits -- analyze crates/transit-core/tests/fixtures/pimen_s0001_lc.fits` twice and confirm the same digest. Clippy clean.
- [ ] **Step 4:** Commit `feat: analyse a star and report from the command line`.

### Task 8: Download from the public bucket

**Files:** `crates/naturae-transits/src/mast.rs`, command in `main.rs`.

**Produces:**

```rust
pub fn sector_prefix(tic: u64, sector: u16) -> String      // "tess/public/tid/s0001/0000/0002/6113/6679/" for (261136679, 1)
pub fn find_light_curve(tic: u64, sector: u16) -> anyhow::Result<Option<String>>   // object key ending in "_lc.fits", 2-minute product ("-s_lc.fits")
pub fn download(key: &str, dir: &Path) -> anyhow::Result<PathBuf>                   // skips if present and readable by read_sector
```

Lookup is the bucket's public listing: `https://stpubdata.s3.amazonaws.com/?list-type=2&prefix=<prefix>`; keys are in `<Key>` elements. Downloads go to a `.part` file and are renamed after `read_sector` accepts the bytes (Review Focus 2). CLI: `naturae-transits fetch --tic <N> --sectors 1,2,3 --dir <DIR>` saves into `<DIR>/<tic>/` and prints which sectors had no 2-minute file.

- [ ] **Step 1:** Unit tests: `sector_prefix(261136679, 1)` equals the string above; `sector_prefix(25155310, 12)` is `"tess/public/tid/s0012/0000/0000/2515/5310/"`; key extraction from a saved listing snippet picks the `-s_lc.fits` key and ignores `_dvt.fits`, `_tp.fits` and `fast-lc`.
- [ ] **Step 2:** `#[ignore]` network test: `find_light_curve(261136679, 1)` returns a key ending in `0000000261136679-0120-s_lc.fits`. Run it once with `cargo test -- --ignored`. If the listing is refused, stop and report the HTTP status.
- [ ] **Step 3:** Implement, tests pass, clippy clean. Commit `feat: fetch light curves from the public TESS bucket`.

### Task 9: Agreement with astropy

**Files:** `tools/reference/make_golden.py` (new `bls` subcommand), `validation/targets/reference.csv`, `crates/transit-core/tests/golden/bls_*.json`, `crates/naturae-transits/tests/astropy_agreement.rs`.

- [ ] **Step 1:** `reference.csv` (`tic,sector`): ten stars, five with a known transiting planet deeper than 1000 ppm and a period between 0.6 and 10 d, five without a TOI. Take them from the NASA Exoplanet Archive `toi` table (`https://exoplanetarchive.ipac.caltech.edu/TAP/sync?query=...&format=csv`, columns `tid, toi, tfopwg_disp, pl_orbper, pl_trandep, st_tmag`) and check with `fetch` that each has a 2-minute file. Fetch them into `validation/data/`.
- [ ] **Step 2:** For each, `dump` the cleaned curve to CSV. The `bls` subcommand reads a CSV, runs `astropy.timeseries.BoxLeastSquares(t, y, dy).power(periods, durations, objective="snr", oversample=3)` with the periods from `naturae-transits grid --baseline <days>` (add this small command: one period per line, `{:?}`) and durations `[3,4,6,9,12,18] * 20 / 1440` days, and writes the best `period`, `depth`, `depth_snr`. Commit the ten JSON files and the CSVs' SHA-256 beside them.
- [ ] **Step 3:** The Rust test (ignored unless `validation/data` has the files; it says so when it skips) runs `bls::search` on each cleaned curve and asserts, for stars where astropy's `depth_snr >= 10`: periods equal within `2e-3` relative, or one is twice the other within `2e-3`; depth within 10 %; snr within 15 %. For the others: both below 10.
- [ ] **Step 4:** Run it. Ten of ten must pass. A failure is a finding about the engine, not about the tolerance: report it. Commit `test: agreement with astropy on ten stars`.

### Task 10: Known planets and eclipsing binaries

**Files:** `validation/targets/{planets.csv,binaries.csv}`, `crates/naturae-transits/src/validate.rs`, `validation/REPORT.md`.

CLI: `naturae-transits validate planets|binaries --targets <csv> --dir validation/data --out <json>`.

- [ ] **Step 1:** `planets.csv` (`tic,sector,period_days,depth_ppm,tmag`): 100 TOIs with `tfopwg_disp` in `CP, KP`, depth at least 1000 ppm, period 0.6 to 10 d, `st_tmag < 12`, one planet per star, a 2-minute file in the listed sector. Order the archive result by `tid` and take the first 100 that qualify, so the list is not hand-picked. Record the query in the file header comment.
- [ ] **Step 2:** `binaries.csv` (`tic,sector,period_days`): 50 eclipsing binaries with period 0.6 to 10 d from the TESS eclipsing binary catalogue of Prša et al. 2022 (VizieR `J/ApJS/258/16`, via `https://tapvizier.cds.unistra.fr/TAPVizieR/tap/sync`), ordered by TIC, first 50 with a 2-minute file. If the catalogue cannot be reached, stop and report; do not substitute another list.
- [ ] **Step 3:** Implement the two commands. A planet is **recovered** when a `PeriodicSignal` in that sector has a period within 1 % of the catalogue period. Recovered at half or double the period is counted separately. A binary is **recognised** when a signal is found and `likely_eclipsing_binary()` is true; binaries are matched at the period or half of it.
- [ ] **Step 4:** Run both. Write `validation/REPORT.md` with the counts, the list of misses with one line each on the cause, and the wall time per star.

**Pass:** at least 90 of 100 planets recovered at the true period; at most 10 of the recovered planets flagged as likely binaries; at least 40 of 50 binaries recognised.

- [ ] **Step 5:** Commit `test: validation on known planets and eclipsing binaries` whatever the outcome, with the outcome in the commit body.

### Task 11: Injection and recovery, and the verdict

**Files:** `validation/targets/quiet.csv`, `validate.rs`, `validation/REPORT.md`.

CLI: `naturae-transits validate inject --targets <csv> --dir validation/data --seed 1 --out <json>`.

- [ ] **Step 1:** `quiet.csv`: 20 stars with `tmag <= 10` from sector 1 or 2 with a 2-minute file and no TOI, in order of TIC from the bucket listing of the sector; skip a star when its clean run reports any periodic signal or dip.
- [ ] **Step 2:** For each star, each depth in `200, 500, 1000, 2000, 5000` ppm and each period in `1, 3, 7, 12` d: read the raw sector, multiply `PDCSAP_FLUX` by a trapezoid transit (duration `0.1 * period^(1/3)` days computed in the CLI, ingress and egress one tenth of the duration each, phase from `Rng::new(seed ^ tic ^ index)`), then run the normal pipeline from `clean_sector` on. Recovered: period within 1 % and `snr >= periodic_snr_min`. The injection happens before cleaning so the test includes what detrending removes.
- [ ] **Step 3:** For the single-dip search: same stars, one transit of depth `1000, 2000, 5000` ppm and duration 4 h at a random time at least 1 d from any gap. Recovered: a dip within 0.05 d with `near_gap == false`. Also count dips reported on the clean stars per star-sector (the false-alarm rate).
- [ ] **Step 4:** Add to `REPORT.md` the recovery table (depth × period), the single-dip table, and the false-alarm rate.

**Pass:** recovery at least 90 % over the cells with depth `>= 1000` ppm and period `<= 7` d; single-dip recovery at least 80 % at 2000 ppm and above; at most 1 false dip per 20 clean star-sectors.

- [ ] **Step 5:** End `REPORT.md` with a verdict section: each criterion from Tasks 9, 10 and 11 with its number and pass or fail, and what the misses have in common. Commit `test: injection and recovery; validation verdict`.

---

## After the last task

Whole-branch review, then the verdict goes to Giuseppe. If every criterion passes, phase 2 (the coordinator in the website) can be planned. If not, the next step is a short design note on what to change in the engine, not a parameter tweak.
