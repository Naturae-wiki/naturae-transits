//! Agreement of the box search with astropy's `BoxLeastSquares` on ten stars.
//!
//! Ignored by default: needs the FITS files in `validation/data/` (see
//! `validation/targets/reference.csv`). Run with
//! `cargo test -p naturae-transits --test astropy_agreement -- --ignored --nocapture`.

use std::path::{Path, PathBuf};

use transit_core::{Params, bls, fits, prepare};

const SNR_DETECTION: f64 = 10.0;
const PERIOD_TOL: f64 = 2e-3;
const DEPTH_TOL: f64 = 0.10;
const SNR_TOL: f64 = 0.15;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn targets() -> Vec<(u64, u16)> {
    let text = std::fs::read_to_string(root().join("validation/targets/reference.csv"))
        .expect("reading validation/targets/reference.csv");
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .skip(1)
        .map(|l| {
            let (tic, sector) = l.split_once(',').expect("tic,sector");
            (
                tic.trim().parse().expect("tic"),
                sector.trim().parse().expect("sector"),
            )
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

#[test]
#[ignore = "needs validation/data (see validation/targets/reference.csv)"]
fn agrees_with_astropy_on_ten_stars() {
    let params = Params::default();
    let mut failures = Vec::new();
    let stars = targets();
    assert_eq!(stars.len(), 10, "reference.csv must list ten stars");
    for (tic, sector) in stars {
        let bytes = std::fs::read(fits_file(tic, sector)).expect("reading FITS");
        let raw = fits::read_sector(&bytes).expect("parsing FITS");
        let lc = prepare::clean_sector(&raw, &params).expect("enough clean points");
        let peak = bls::search(&lc, &params);
        let golden: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(root().join(format!(
                "crates/transit-core/tests/golden/bls_{tic}_s{sector}.json"
            )))
            .expect("reading golden"),
        )
        .expect("golden JSON");
        let (ap, ad, asnr) = (
            num(&golden, "period"),
            num(&golden, "depth"),
            num(&golden, "depth_snr"),
        );
        let (ep, ed, esnr) = peak.map_or((f64::NAN, f64::NAN, 0.0), |b| (b.period, b.depth, b.snr));

        let mut why = Vec::new();
        if asnr >= SNR_DETECTION {
            let period_ok = rel(ep, ap) <= PERIOD_TOL
                || rel(ep, 2.0 * ap) <= PERIOD_TOL
                || rel(2.0 * ep, ap) <= PERIOD_TOL;
            if !period_ok {
                why.push(format!("period {:.3e} off", rel(ep, ap)));
            }
            let depth_ok = rel(ed, ad) <= DEPTH_TOL; // false for NaN
            if !depth_ok {
                why.push(format!("depth {:.1}% off", 100.0 * rel(ed, ad)));
            }
            let snr_ok = rel(esnr, asnr) <= SNR_TOL;
            if !snr_ok {
                why.push(format!("snr {:.1}% off", 100.0 * rel(esnr, asnr)));
            }
        } else if esnr >= SNR_DETECTION {
            why.push(format!(
                "engine snr {esnr:.2} >= {SNR_DETECTION} but astropy {asnr:.2}"
            ));
        }
        let verdict = if why.is_empty() {
            "PASS".to_string()
        } else {
            format!("FAIL ({})", why.join("; "))
        };
        println!(
            "TIC {tic} s{sector}: astropy P={ap:.6} depth={ad:.6e} snr={asnr:.2} | \
             engine P={ep:.6} depth={ed:.6e} snr={esnr:.2} | {verdict}"
        );
        if !why.is_empty() {
            failures.push(format!("TIC {tic} s{sector}: {}", why.join("; ")));
        }
    }
    assert!(
        failures.is_empty(),
        "disagreements:\n{}",
        failures.join("\n")
    );
}
