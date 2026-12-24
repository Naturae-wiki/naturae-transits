//! Diagnosis for engine 0.7, on already-used data only: for each periodic
//! signal of the 0.6 report (joint search on), the box at the signal's
//! ephemeris measured in each sector alone. With `inject`, the same for the
//! 300 and 500 ppm transits at 7 and 12 d injected as in REPORT-0.6.
//!
//!     cargo run --release -p transit-core --example diag07 -- report DATA_DIR TICS_FILE JOBS
//!     cargo run --release -p transit-core --example diag07 -- inject DATA_DIR TICS_FILE JOBS

use std::path::Path;
use std::sync::Mutex;

use serde_json::{Value, json};
use transit_core::analyze::analyze_sector;
use transit_core::fits;
use transit_core::joint::replace_with_joint;
use transit_core::synth::Rng;
use transit_core::types::{Params, PeriodicSignal, SectorData};

fn params() -> Params {
    Params {
        joint_consecutive: true,
        ..Params::default()
    }
}

fn trapezoid(dt: f64, duration: f64, depth: f64) -> f64 {
    let half = duration / 2.0;
    let ramp = duration / 10.0;
    let x = dt.abs();
    if x >= half {
        1.0
    } else if x <= half - ramp {
        1.0 - depth
    } else {
        1.0 - depth * (half - x) / ramp
    }
}

/// Box at (P, t0, duration) on the cleaned curve of one sector: depth,
/// white snr, snr divided by the sector's noise factor, transits covered.
fn per_sector(raw: &SectorData, s: &PeriodicSignal, p: &Params) -> Value {
    let a = analyze_sector(raw, p);
    let Some(lc) = a.clean else {
        return json!({"sector": raw.sector, "analysed": false});
    };
    let (mut si, mut ni, mut so, mut so2, mut no) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut events = std::collections::BTreeSet::new();
    for (&t, &f) in lc.time.iter().zip(&lc.flux) {
        let ph =
            (t - s.t0_btjd + s.period_days / 2.0).rem_euclid(s.period_days) - s.period_days / 2.0;
        if ph.abs() <= s.duration_days / 2.0 {
            si += f;
            ni += 1.0;
            events.insert(((t - s.t0_btjd) / s.period_days).round() as i64);
        } else {
            so += f;
            so2 += f * f;
            no += 1.0;
        }
    }
    if ni < 3.0 || no < 3.0 {
        return json!({"sector": raw.sector, "analysed": true, "n_in": ni});
    }
    let mo = so / no;
    let sd = (so2 / no - mo * mo).max(0.0).sqrt();
    let depth = mo - si / ni;
    let snr = depth / (sd / ni.sqrt());
    // Each transit alone: depth and white snr with the same noise.
    let mut per: std::collections::BTreeMap<i64, (f64, f64)> = Default::default();
    for (&t, &f) in lc.time.iter().zip(&lc.flux) {
        let ph =
            (t - s.t0_btjd + s.period_days / 2.0).rem_euclid(s.period_days) - s.period_days / 2.0;
        if ph.abs() <= s.duration_days / 2.0 {
            let e = per
                .entry(((t - s.t0_btjd) / s.period_days).round() as i64)
                .or_default();
            e.0 += f;
            e.1 += 1.0;
        }
    }
    // Fundamental of the fold, by projection: amplitude over the box depth.
    // About 2 q for a box of duty cycle q; about 1 for a sinusoid.
    let w = std::f64::consts::TAU / s.period_days;
    let m_all = lc.flux.iter().sum::<f64>() / lc.flux.len() as f64;
    let (mut c, mut sn) = (0.0, 0.0);
    for (&t, &f) in lc.time.iter().zip(&lc.flux) {
        let x = w * (t - s.t0_btjd);
        c += (f - m_all) * x.cos();
        sn += (f - m_all) * x.sin();
    }
    let n_all = lc.flux.len() as f64;
    let amplitude = 2.0 * (c * c + sn * sn).sqrt() / n_all;
    let sine_ratio = amplitude / depth;
    let event_snr: Vec<f64> = per
        .values()
        .map(|(sum, n)| (mo - sum / n) / (sd / n.sqrt()) / a.noise_factor)
        .collect();
    json!({"sector": raw.sector, "analysed": true, "n_in": ni, "events": events.len(),
        "depth_ppm": depth * 1e6, "snr_white": snr, "noise_factor": a.noise_factor,
        "snr": snr / a.noise_factor, "event_snr": event_snr, "sine_ratio": sine_ratio, "duty": s.duration_days / s.period_days, "own_signal": a.signal.map(|x| x.period_days)})
}

/// As `validate::inject::first_good_time` (0.5).
fn first_good_time(raw: &SectorData) -> Option<f64> {
    let n = raw
        .time
        .len()
        .min(raw.flux.len())
        .min(raw.flux_err.len())
        .min(raw.quality.len());
    (0..n)
        .filter(|&i| {
            raw.quality[i] == 0
                && raw.time[i].is_finite()
                && raw.flux[i].is_finite()
                && raw.flux_err[i].is_finite()
                && raw.flux_err[i] > 0.0
        })
        .map(|i| raw.time[i])
        .min_by(f64::total_cmp)
}

fn read(dir: &Path) -> Vec<SectorData> {
    let mut raws: Vec<SectorData> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().ends_with("-s_lc.fits"))
                .filter_map(|e| std::fs::read(e.path()).ok())
                .filter_map(|b| fits::read_sector(&b).ok())
                .collect()
        })
        .unwrap_or_default();
    raws.sort_by_key(|r| r.sector);
    raws
}

fn signals(raws: &[SectorData], p: &Params) -> Vec<PeriodicSignal> {
    let single: Vec<PeriodicSignal> = raws
        .iter()
        .filter_map(|r| analyze_sector(r, p).signal)
        .collect();
    replace_with_joint(raws, single, p)
}

fn describe(raws: &[SectorData], sig: &[PeriodicSignal], p: &Params) -> Vec<Value> {
    sig.iter()
        .map(|s| {
            json!({"period": s.period_days, "t0": s.t0_btjd, "duration": s.duration_days,
                "depth_ppm": s.depth * 1e6, "snr": s.snr, "binary": s.likely_eclipsing_binary(),
                "joint_sectors": s.joint_sectors,
                "sectors": raws.iter().filter(|r| s.joint_sectors.contains(&r.sector))
                    .map(|r| per_sector(r, s, p)).collect::<Vec<_>>()})
        })
        .collect()
}

fn report(dir: &Path, tic: u64) -> Value {
    let p = params();
    let raws = read(dir);
    let sig = signals(&raws, &p);
    json!({"tic": tic, "signals": describe(&raws, &sig, &p)})
}

fn inject(dir: &Path, tic: u64) -> Value {
    let p = params();
    let raws = read(dir);
    let Some(t_first) = raws.first().and_then(first_good_time) else {
        return json!({"tic": tic, "error": "no data"});
    };
    let mut trials = Vec::new();
    // Indices of REPORT-0.6: 500 ppm at 7 and 12 d are cells 6 and 7; 300 ppm are 23 and 24.
    for (index, depth_ppm, period) in [
        (6u64, 500.0, 7.0),
        (7, 500.0, 12.0),
        (23, 300.0, 7.0),
        (24, 300.0, 12.0),
    ] {
        let mut rng = Rng::new(1 ^ tic ^ index);
        let t0 = t_first + rng.uniform() * period;
        let duration = 0.1 * f64::cbrt(period);
        let mut m = raws.clone();
        for r in &mut m {
            for (t, f) in r.time.iter().zip(r.flux.iter_mut()) {
                if t.is_finite() {
                    let ph = (t - t0).rem_euclid(period);
                    *f *= trapezoid(ph.min(period - ph), duration, depth_ppm * 1e-6);
                }
            }
        }
        let sig = signals(&m, &p);
        let hit: Vec<PeriodicSignal> = sig
            .into_iter()
            .filter(|s| ((s.period_days - period) / period).abs() <= 0.01)
            .collect();
        trials.push(json!({"depth_ppm": depth_ppm, "period": period,
            "recovered": describe(&m, &hit, &p)}));
    }
    json!({"tic": tic, "trials": trials})
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let data = std::path::PathBuf::from(&a[2]);
    let tics: Vec<u64> = std::fs::read_to_string(&a[3])
        .unwrap()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    let jobs: usize = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(8);
    let q = Mutex::new(tics.into_iter().rev().collect::<Vec<_>>());
    let out = Mutex::new(());
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                loop {
                    let Some(t) = q.lock().unwrap().pop() else {
                        break;
                    };
                    let d = data.join(t.to_string());
                    let v = if a[1] == "inject" {
                        inject(&d, t)
                    } else {
                        report(&d, t)
                    };
                    let _g = out.lock().unwrap();
                    println!("{v}");
                }
            });
        }
    });
}
