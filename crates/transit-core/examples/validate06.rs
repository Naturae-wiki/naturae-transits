//! Measures engine 0.6 (`joint_consecutive` on) on the held-out lists, by
//! the rules of docs/superpowers/specs/2026-12-22-engine-0.6-consecutive-sectors-design.md
//! (section "Come si misura"). One JSON line per star on stdout; the
//! counting against the criteria is done by validation/scripts/v06_report.py.
//!
//!     cargo run --release -p transit-core --example validate06 -- report DATA_DIR TICS_FILE JOBS
//!     cargo run --release -p transit-core --example validate06 -- inject DATA_DIR TICS_FILE JOBS
//!
//! `report`: for each star, `analyze` on all its sector files with
//! `joint_consecutive` on, timed, plus the 0.5 per-sector result of each
//! sector (for the choice of the quiet stars).
//! `inject`: the injection grid of the note on each (quiet) star.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use serde_json::{Value, json};
use transit_core::analyze::{analyze, analyze_sector};
use transit_core::fits;
use transit_core::joint::replace_with_joint;
use transit_core::synth::Rng;
use transit_core::types::{Params, PeriodicSignal, SectorData, SingleDip};

const SEED: u64 = 1;
/// The cells of 0.5 (depths outer, periods inner: indices 0..19), then the
/// single dips (20..22), then 300 ppm at 7 and 12 days (23, 24).
const DEPTHS_PPM: [f64; 5] = [200.0, 500.0, 1000.0, 2000.0, 5000.0];
const PERIODS_DAYS: [f64; 4] = [1.0, 3.0, 7.0, 12.0];
const DIP_DEPTHS_PPM: [f64; 3] = [1000.0, 2000.0, 5000.0];
const EXTRA: [(f64, f64); 2] = [(300.0, 7.0), (300.0, 12.0)];
const DIP_DURATION_DAYS: f64 = 4.0 / 24.0;
const DIP_TIME_TOL_DAYS: f64 = 0.05;
const DIP_GAP_MARGIN_DAYS: f64 = 1.0;
const MAX_DRAWS: u32 = 1000;

fn params() -> Params {
    Params {
        joint_consecutive: true,
        ..Params::default()
    }
}

/// As `validate::inject::trapezoid` (0.5).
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

fn apply_periodic(raw: &mut SectorData, period: f64, t0: f64, duration: f64, depth: f64) {
    for (t, f) in raw.time.iter().zip(raw.flux.iter_mut()) {
        if t.is_finite() {
            let phase = (t - t0).rem_euclid(period);
            *f *= trapezoid(phase.min(period - phase), duration, depth);
        }
    }
}

fn apply_single(raw: &mut SectorData, centre: f64, duration: f64, depth: f64) {
    for (t, f) in raw.time.iter().zip(raw.flux.iter_mut()) {
        if t.is_finite() {
            *f *= trapezoid(t - centre, duration, depth);
        }
    }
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

fn gaps(time: &[f64], gap_days: f64) -> Vec<(f64, f64)> {
    time.windows(2)
        .filter_map(|w| match *w {
            [a, b] if b - a > gap_days => Some((a, b)),
            _ => None,
        })
        .collect()
}

fn clear_of_gaps(t: f64, first: f64, last: f64, gaps: &[(f64, f64)], margin: f64) -> bool {
    t - first >= margin
        && last - t >= margin
        && gaps
            .iter()
            .all(|&(a, b)| t <= a - margin || t >= b + margin)
}

/// The report's periodic signals and dips for already-read sectors: the
/// same steps as `analyze` (per-sector analysis, then the joint search).
fn report_of(raws: &[SectorData], p: &Params) -> (Vec<PeriodicSignal>, Vec<SingleDip>) {
    let mut periodic = Vec::new();
    let mut dips = Vec::new();
    for r in raws {
        let a = analyze_sector(r, p);
        periodic.extend(a.signal);
        dips.extend(a.dips);
    }
    (replace_with_joint(raws, periodic, p), dips)
}

fn sig(s: &PeriodicSignal) -> Value {
    json!({"sector": s.sector, "period": s.period_days, "t0": s.t0_btjd,
        "duration": s.duration_days, "depth": s.depth, "snr": s.snr,
        "binary": s.likely_eclipsing_binary(), "flags": format!("{:?}", s.flags),
        "joint_sectors": s.joint_sectors})
}

fn read_star(dir: &Path) -> Option<(Vec<Vec<u8>>, Vec<SectorData>)> {
    let mut files = Vec::new();
    for e in std::fs::read_dir(dir).ok()? {
        let path = e.ok()?.path();
        if path.to_string_lossy().ends_with("-s_lc.fits") {
            files.push(std::fs::read(&path).ok()?);
        }
    }
    let mut raws: Vec<SectorData> = files
        .iter()
        .filter_map(|b| fits::read_sector(b).ok())
        .collect();
    raws.sort_by_key(|r| r.sector);
    Some((files, raws))
}

fn report(dir: &Path, tic: u64) -> Value {
    let p = params();
    let Some((files, raws)) = read_star(dir) else {
        return json!({"tic": tic, "error": "no files"});
    };
    let refs: Vec<&[u8]> = files.iter().map(|b| b.as_slice()).collect();
    let start = Instant::now();
    let r = analyze(&refs, &p);
    let secs = start.elapsed().as_secs_f64();
    let r = match r {
        Ok(r) => r,
        Err(e) => return json!({"tic": tic, "error": e.to_string()}),
    };
    let p05 = Params::default();
    let single: Vec<Value> = raws
        .iter()
        .map(|raw| {
            let a = analyze_sector(raw, &p05);
            json!({"sector": raw.sector, "analysed": a.clean.is_some(),
                "noise_factor": a.noise_factor, "signal": a.signal.is_some(),
                "dips": a.dips.len(), "variable": a.variable.is_some()})
        })
        .collect();
    json!({"tic": tic, "algorithm": r.algorithm, "secs": secs,
        "sectors": r.sectors.iter().map(|s| json!({"sector": s.sector,
            "status": format!("{:?}", s.status), "noise_factor": s.noise_factor})).collect::<Vec<_>>(),
        "periodic": r.periodic.iter().map(sig).collect::<Vec<_>>(),
        "dips": r.dips.iter().map(|d| json!({"sector": d.sector, "t0": d.t0_btjd,
            "near_gap": d.near_gap, "snr": d.snr})).collect::<Vec<_>>(),
        "variables": r.variables.iter().map(|v| json!({"sector": v.sector,
            "period": v.period_days})).collect::<Vec<_>>(),
        "single05": single})
}

fn inject(dir: &Path, tic: u64) -> Value {
    let p = params();
    let Some((_, raws)) = read_star(dir) else {
        return json!({"tic": tic, "error": "no files"});
    };
    let Some(t_first) = raws.first().and_then(first_good_time) else {
        return json!({"tic": tic, "error": "no good time"});
    };
    let mut trials = Vec::new();
    let mut cells: Vec<(u64, f64, f64)> = Vec::new();
    let mut index = 0u64;
    for d in DEPTHS_PPM {
        for per in PERIODS_DAYS {
            cells.push((index, d, per));
            index += 1;
        }
    }
    let first_extra = index + DIP_DEPTHS_PPM.len() as u64;
    for (k, &(d, per)) in EXTRA.iter().enumerate() {
        cells.push((first_extra + k as u64, d, per));
    }
    for (index, depth_ppm, period) in cells {
        let mut rng = Rng::new(SEED ^ tic ^ index);
        let t0 = t_first + rng.uniform() * period;
        let duration = 0.1 * period.cbrt();
        let mut modified = raws.clone();
        for r in &mut modified {
            apply_periodic(r, period, t0, duration, depth_ppm * 1e-6);
        }
        let (periodic, _) = report_of(&modified, &p);
        let found = periodic
            .iter()
            .filter(|s| ((s.period_days - period) / period).abs() <= 0.01)
            .collect::<Vec<_>>();
        trials.push(
            json!({"kind": "periodic", "index": index, "depth_ppm": depth_ppm,
            "period": period, "recovered": !found.is_empty(),
            "flagged": !found.is_empty() && found.iter().all(|s| s.likely_eclipsing_binary()),
            "periodic": periodic.iter().map(sig).collect::<Vec<_>>()}),
        );
    }
    // Single dips in the second sector, by the 0.5 rule on its cleaned curve.
    let Some(last) = raws.last() else {
        return json!({"tic": tic, "error": "no sectors"});
    };
    let clean = transit_core::prepare::clean_sector(last, &Params::default());
    for (k, depth_ppm) in DIP_DEPTHS_PPM.iter().enumerate() {
        let index = (DEPTHS_PPM.len() * PERIODS_DAYS.len() + k) as u64;
        let mut rng = Rng::new(SEED ^ tic ^ index);
        let Some(lc) = clean.as_ref() else {
            trials.push(json!({"kind": "single", "index": index, "depth_ppm": depth_ppm, "status": "no_data"}));
            continue;
        };
        let (first, end) = (lc.time[0], lc.time[lc.time.len() - 1]);
        let g = gaps(&lc.time, Params::default().gap_hours / 24.0);
        let mut centre = None;
        for _ in 0..MAX_DRAWS {
            let t = first + rng.uniform() * (end - first);
            if clear_of_gaps(t, first, end, &g, DIP_GAP_MARGIN_DAYS) {
                centre = Some(t);
                break;
            }
        }
        let Some(c) = centre else {
            trials.push(json!({"kind": "single", "index": index, "depth_ppm": depth_ppm, "status": "no_time"}));
            continue;
        };
        let mut modified = raws.clone();
        let n = modified.len();
        apply_single(&mut modified[n - 1], c, DIP_DURATION_DAYS, depth_ppm * 1e-6);
        let (periodic, dips) = report_of(&modified, &p);
        let sector = modified[n - 1].sector;
        let recovered = dips.iter().any(|d| {
            d.sector == sector && (d.t0_btjd - c).abs() <= DIP_TIME_TOL_DAYS && !d.near_gap
        });
        trials.push(
            json!({"kind": "single", "index": index, "depth_ppm": depth_ppm,
            "status": "analysed", "centre": c, "recovered": recovered,
            "turned_periodic": !periodic.is_empty()}),
        );
    }
    json!({"tic": tic, "sectors": raws.iter().map(|r| r.sector).collect::<Vec<_>>(), "trials": trials})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args[1].clone();
    let data = PathBuf::from(&args[2]);
    let tics: Vec<u64> = std::fs::read_to_string(&args[3])
        .unwrap()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    let jobs: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(4);
    let queue = Mutex::new(tics.into_iter().rev().collect::<Vec<_>>());
    let out = Mutex::new(());
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                loop {
                    let Some(tic) = queue.lock().unwrap().pop() else {
                        break;
                    };
                    let dir = data.join(tic.to_string());
                    let v = if mode == "inject" {
                        inject(&dir, tic)
                    } else {
                        report(&dir, tic)
                    };
                    let _g = out.lock().unwrap();
                    println!("{v}");
                }
            });
        }
    });
}
