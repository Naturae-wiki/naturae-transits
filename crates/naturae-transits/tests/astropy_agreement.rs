//! Agreement of the white box search with astropy's `BoxLeastSquares`.
//!
//! Sets of ten stars, all ignored by default (they need the FITS files in
//! `validation/data/` and golden files made with astropy):
//!
//! - `reference`: `validation/targets/reference.csv`, goldens in
//!   `crates/transit-core/tests/golden/`.
//! - `reference-b` (held-out validation): `validation/targets/reference-b.csv`,
//!   goldens in `crates/transit-core/tests/golden/reference-b/`.
//! - `reference-c`: `validation/targets/reference-c.csv`, goldens in
//!   `crates/transit-core/tests/golden/reference-c/`.
//! - `reference-d` (held-out validation of engine 0.4):
//!   `validation/targets/reference-d.csv`, goldens in
//!   `crates/transit-core/tests/golden/reference-d/`. Neither exists until
//!   the blind run builds them; the test fails, naming what is missing.
//!   Rule of the 0.4 note: 10 of 10 agree, tie rule as for C, and every
//!   star has a sector noise factor (`analyze`, default parameters) of at
//!   most [`NOISE_FACTOR_MAX`]; a star above it fails the set.
//!
//! Goldens for a set, from the repository root (fetches and dumps what is
//! missing under `validation/data/`):
//!
//! ```text
//! cargo build -p naturae-transits
//! uv run tools/reference/make_golden.py bls-list validation/targets/reference-b.csv \
//!     crates/transit-core/tests/golden/reference-b
//! ```
//!
//! Run:
//!
//! ```text
//! cargo test -p naturae-transits --test astropy_agreement -- --ignored --nocapture reference_set
//! cargo test -p naturae-transits --test astropy_agreement -- --ignored --nocapture reference_b_set
//! cargo test -p naturae-transits --test astropy_agreement -- --ignored --nocapture reference_d_set
//! ```
//!
//! A star agrees when astropy's snr is below 10 and the engine's too, or
//! when both detect (snr >= 10) and the engine's peak matches astropy's
//! period (or twice or half of it), depth and snr within the tolerances. A
//! tie also counts as agreement: the engine's best box at astropy's best
//! period ([`bls::best_box_at`]) has at least [`TIE_FRACTION`] of the
//! engine's own best snr, so the two searches see the same signal and the
//! peak choice is a near coin toss between periods.

use std::path::{Path, PathBuf};

use transit_core::analyze::analyze;
use transit_core::{Params, bls, fits, prepare};

const SNR_DETECTION: f64 = 10.0;
const PERIOD_TOL: f64 = 2e-3;
const DEPTH_TOL: f64 = 0.10;
const SNR_TOL: f64 = 0.15;
/// A tie: the engine's snr at astropy's period is at least this fraction of
/// its best snr.
const TIE_FRACTION: f64 = 0.95;
/// Sets with a noise cut (D): every star's sector noise factor is at most
/// this.
const NOISE_FACTOR_MAX: f64 = 2.0;

/// A list of stars and the directory of their golden files.
struct Set {
    list: &'static str,
    golden_dir: &'static str,
    stars: usize,
    /// Every star must have a sector noise factor of at most
    /// [`NOISE_FACTOR_MAX`].
    noise_cut: bool,
}

const REFERENCE: Set = Set {
    list: "validation/targets/reference.csv",
    golden_dir: "crates/transit-core/tests/golden",
    stars: 10,
    noise_cut: false,
};

const REFERENCE_B: Set = Set {
    list: "validation/targets/reference-b.csv",
    golden_dir: "crates/transit-core/tests/golden/reference-b",
    stars: 10,
    noise_cut: false,
};

const REFERENCE_C: Set = Set {
    list: "validation/targets/reference-c.csv",
    golden_dir: "crates/transit-core/tests/golden/reference-c",
    stars: 10,
    noise_cut: false,
};

const REFERENCE_D: Set = Set {
    list: "validation/targets/reference-d.csv",
    golden_dir: "crates/transit-core/tests/golden/reference-d",
    stars: 10,
    noise_cut: true,
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `(tic, sector)` of the data rows: `#` lines and blank lines skipped, the
/// first other line is a header starting with `tic,sector`.
fn parse_targets(text: &str) -> Vec<(u64, u16)> {
    let mut rows = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && !l.is_empty());
    let header = rows.next().expect("header line");
    assert!(
        header.starts_with("tic,sector"),
        "header must start with tic,sector: {header:?}"
    );
    rows.map(|l| {
        let mut f = l.split(',').map(str::trim);
        let tic = f.next().and_then(|x| x.parse().ok()).expect("tic");
        let sector = f.next().and_then(|x| x.parse().ok()).expect("sector");
        (tic, sector)
    })
    .collect()
}

fn fits_file(tic: u64, sector: u16) -> PathBuf {
    let dir = root().join(format!("validation/data/{tic}"));
    let tag = format!("-s{sector:04}-");
    let found = std::fs::read_dir(&dir).ok().and_then(|rd| {
        rd.filter_map(Result::ok).map(|e| e.path()).find(|p| {
            p.to_string_lossy().contains(&tag) && p.to_string_lossy().ends_with("_lc.fits")
        })
    });
    found.unwrap_or_else(|| {
        panic!(
            "missing FITS for TIC {tic} sector {sector}; run: \
             cargo run -p naturae-transits -- fetch --tic {tic} --sectors {sector} --dir validation/data"
        )
    })
}

fn num(v: &serde_json::Value, key: &str) -> f64 {
    v[key]
        .as_f64()
        .unwrap_or_else(|| panic!("golden key {key}"))
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

/// What the engine measured on one star.
#[derive(Debug, Clone, Copy)]
struct Engine {
    period: f64,
    depth: f64,
    snr: f64,
    /// snr of the engine's best box at astropy's period (0 without a box).
    snr_at_astropy_period: f64,
}

/// What astropy measured on one star (the golden file).
#[derive(Debug, Clone, Copy)]
struct Astropy {
    period: f64,
    depth: f64,
    snr: f64,
}

/// True when the engine's snr at astropy's period is at least
/// [`TIE_FRACTION`] of its best snr.
fn is_tie(e: &Engine) -> bool {
    e.snr > 0.0 && e.snr_at_astropy_period >= TIE_FRACTION * e.snr
}

/// Reasons for disagreement; empty when the star agrees. The second value
/// says whether agreement came from the tie rule, which applies only when
/// both detect and the engine's peak is at another period: then the star
/// agrees whatever the depth and snr of that other peak.
fn compare(a: &Astropy, e: &Engine) -> (Vec<String>, bool) {
    let mut why = Vec::new();
    if a.snr >= SNR_DETECTION {
        let period_ok = rel(e.period, a.period) <= PERIOD_TOL
            || rel(e.period, 2.0 * a.period) <= PERIOD_TOL
            || rel(2.0 * e.period, a.period) <= PERIOD_TOL;
        if !period_ok {
            if is_tie(e) {
                return (Vec::new(), true);
            }
            why.push(format!("period {:.3e} off", rel(e.period, a.period)));
        }
        let depth_ok = rel(e.depth, a.depth) <= DEPTH_TOL; // false for NaN
        if !depth_ok {
            why.push(format!("depth {:.1}% off", 100.0 * rel(e.depth, a.depth)));
        }
        let snr_ok = rel(e.snr, a.snr) <= SNR_TOL;
        if !snr_ok {
            why.push(format!("snr {:.1}% off", 100.0 * rel(e.snr, a.snr)));
        }
    } else if e.snr >= SNR_DETECTION {
        why.push(format!(
            "engine snr {:.2} >= {SNR_DETECTION} but astropy {:.2}",
            e.snr, a.snr
        ));
    }
    (why, false)
}

/// Why the set's inputs are not there yet, if they are not.
fn missing_inputs(root: &Path, set: &Set) -> Option<String> {
    let dir = root.join(set.golden_dir);
    let list = root.join(set.list);
    let mut missing = Vec::new();
    if !dir.is_dir() {
        missing.push(format!("golden directory {}", set.golden_dir));
    }
    if !list.is_file() {
        missing.push(format!("target list {}", set.list));
    }
    (!missing.is_empty()).then(|| {
        format!(
            "missing {}: they are built during the blind run (see the module comment)",
            missing.join(" and ")
        )
    })
}

/// The noise cut: `Err` with the reason when the star is above it.
fn noise_cut(noise_factor: f64) -> Result<(), String> {
    if noise_factor <= NOISE_FACTOR_MAX {
        Ok(())
    } else {
        Err(format!(
            "sector noise factor {noise_factor:.3} > {NOISE_FACTOR_MAX} (not allowed in this set)"
        ))
    }
}

fn run_set(set: &Set) {
    let params = Params::default();
    if let Some(why) = missing_inputs(&root(), set) {
        panic!("{why}");
    }
    let list = root().join(set.list);
    let text = std::fs::read_to_string(&list)
        .unwrap_or_else(|e| panic!("reading {}: {e}", list.display()));
    let stars = parse_targets(&text);
    assert_eq!(
        stars.len(),
        set.stars,
        "{} must list {} stars",
        set.list,
        set.stars
    );
    let mut failures = Vec::new();
    let mut ties = 0usize;
    for (tic, sector) in stars {
        let bytes = std::fs::read(fits_file(tic, sector)).expect("reading FITS");
        let mut cut = Ok(());
        if set.noise_cut {
            let report = analyze(&[&bytes], &params).expect("analyze");
            let summary = report
                .sectors
                .iter()
                .find(|s| s.sector == sector)
                .unwrap_or_else(|| panic!("TIC {tic}: no sector {sector} in the report"));
            println!(
                "TIC {tic} s{sector}: sector noise factor {:.3}",
                summary.noise_factor
            );
            cut = noise_cut(summary.noise_factor);
        }
        let raw = fits::read_sector(&bytes).expect("parsing FITS");
        let lc = prepare::clean_sector(&raw, &params).expect("enough clean points");
        let golden_path = root()
            .join(set.golden_dir)
            .join(format!("bls_{tic}_s{sector}.json"));
        let golden: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&golden_path)
                .unwrap_or_else(|e| panic!("reading {}: {e}", golden_path.display())),
        )
        .expect("golden JSON");
        let a = Astropy {
            period: num(&golden, "period"),
            depth: num(&golden, "depth"),
            snr: num(&golden, "depth_snr"),
        };
        let peak = bls::search(&lc, &params);
        let at = bls::best_box_at(&lc, a.period, &params);
        let e = Engine {
            period: peak.map_or(f64::NAN, |b| b.period),
            depth: peak.map_or(f64::NAN, |b| b.depth),
            snr: peak.map_or(0.0, |b| b.snr),
            snr_at_astropy_period: at.map_or(0.0, |b| b.snr),
        };
        let (mut why, tie) = compare(&a, &e);
        if let Err(c) = cut {
            why.push(c);
        }
        let verdict = if !why.is_empty() {
            format!("FAIL ({})", why.join("; "))
        } else if tie {
            ties += 1;
            "PASS (tie)".to_string()
        } else {
            "PASS".to_string()
        };
        let at_text = at.map_or("none".to_string(), |b| {
            format!("depth={:.6e} snr={:.2}", b.depth, b.snr)
        });
        println!(
            "TIC {tic} s{sector}: astropy P={:.6} depth={:.6e} snr={:.2} | \
             engine P={:.6} depth={:.6e} snr={:.2} | engine at astropy P: {at_text} \
             ({:.3} of best) | {verdict}",
            a.period,
            a.depth,
            a.snr,
            e.period,
            e.depth,
            e.snr,
            e.snr_at_astropy_period / e.snr
        );
        if !why.is_empty() {
            failures.push(format!("TIC {tic} s{sector}: {}", why.join("; ")));
        }
    }
    println!(
        "{}: {} of {} agree ({ties} by the tie rule)",
        set.list,
        set.stars - failures.len(),
        set.stars
    );
    assert!(
        failures.is_empty(),
        "disagreements:\n{}",
        failures.join("\n")
    );
}

#[test]
#[ignore = "needs validation/data (see validation/targets/reference.csv)"]
fn reference_set() {
    run_set(&REFERENCE);
}

#[test]
#[ignore = "needs validation/targets/reference-b.csv, its goldens and validation/data"]
fn reference_b_set() {
    run_set(&REFERENCE_B);
}

#[test]
fn targets_take_the_first_two_columns() {
    let text = "# comment\n\ntic,sector,tmag\n1003831,8,10.5\n 42 , 14 \n";
    assert_eq!(parse_targets(text), vec![(1003831, 8), (42, 14)]);
}

fn engine(period: f64, snr: f64, at: f64) -> Engine {
    Engine {
        period,
        depth: 1e-3,
        snr,
        snr_at_astropy_period: at,
    }
}

const DETECTED: Astropy = Astropy {
    period: 3.0,
    depth: 1e-3,
    snr: 20.0,
};

#[test]
fn matching_period_agrees_without_the_tie_rule() {
    for p in [3.0, 6.0, 1.5, 3.005] {
        assert_eq!(compare(&DETECTED, &engine(p, 20.0, 20.0)), (vec![], false));
    }
    // At the matching period the snr must still agree: no tie excuse.
    let (why, tie) = compare(&DETECTED, &engine(3.0, 30.0, 30.0));
    assert!(
        !tie && why.len() == 1 && why[0].starts_with("snr"),
        "{why:?}"
    );
}

#[test]
fn tie_rule_is_inclusive_at_95_percent() {
    let other = |at: f64| compare(&DETECTED, &engine(4.4, 20.0, at));
    assert_eq!(other(19.0), (vec![], true));
    assert_eq!(other(20.0), (vec![], true));
    let (why, tie) = other(18.99);
    assert!(
        !tie && why.len() == 1 && why[0].starts_with("period"),
        "{why:?}"
    );
    // The tie also covers depth and snr differences that come from the
    // other period.
    let e = Engine {
        depth: 2e-3,
        ..engine(4.4, 25.0, 24.0)
    };
    assert_eq!(compare(&DETECTED, &e), (vec![], true));
    // No engine peak is never a tie.
    let none = Engine {
        period: f64::NAN,
        depth: f64::NAN,
        snr: 0.0,
        snr_at_astropy_period: 0.0,
    };
    assert!(!compare(&DETECTED, &none).0.is_empty());
}

#[test]
fn no_detection_on_either_side_agrees() {
    let weak = Astropy {
        snr: 7.0,
        ..DETECTED
    };
    assert_eq!(compare(&weak, &engine(4.4, 7.5, 5.0)), (vec![], false));
    // The engine detects, astropy does not: the tie rule does not apply.
    let (why, tie) = compare(&weak, &engine(4.4, 11.0, 11.0));
    assert!(!tie && why.len() == 1, "{why:?}");
}

#[test]
#[ignore = "needs validation/targets/reference-c.csv, its goldens and validation/data"]
fn reference_c_set() {
    run_set(&REFERENCE_C);
}

#[test]
#[ignore = "needs validation/targets/reference-d.csv and its goldens, built in the blind run of engine 0.4"]
fn reference_d_set() {
    run_set(&REFERENCE_D);
}

#[test]
fn set_d_has_the_noise_cut_and_the_others_do_not() {
    let cuts: Vec<bool> = [&REFERENCE, &REFERENCE_B, &REFERENCE_C, &REFERENCE_D]
        .iter()
        .map(|s| s.noise_cut)
        .collect();
    assert_eq!(cuts, vec![false, false, false, true]);
    assert_eq!(REFERENCE_D.stars, 10);
    assert!(REFERENCE_D.golden_dir.ends_with("golden/reference-d"));
}

#[test]
fn noise_cut_is_inclusive_at_two() {
    assert_eq!(noise_cut(2.0), Ok(()));
    assert_eq!(noise_cut(1.0), Ok(()));
    let err = noise_cut(2.001).unwrap_err();
    assert!(err.contains("noise factor 2.001 > 2"), "{err}");
}

#[test]
fn missing_inputs_are_named() {
    let empty = std::env::temp_dir().join("naturae-astropy-missing-inputs");
    let why = missing_inputs(&empty, &REFERENCE_D).expect("nothing exists there");
    assert!(why.contains("golden directory crates/transit-core/tests/golden/reference-d"));
    assert!(why.contains("target list validation/targets/reference-d.csv"));
    assert!(why.contains("blind run"));
    // Set A is complete in the repository.
    assert_eq!(missing_inputs(&root(), &REFERENCE), None);
}
