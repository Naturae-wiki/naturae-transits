//! Measures the joint multi-sector prototype (`transit_core::joint`) on the
//! stars of a data folder that have two or more sectors, next to the 0.5
//! engine on each sector alone. One JSON line per star on stdout.
//!
//!     cargo run --release -p transit-core --example joint_proto -- DATA_DIR JOBS
//!
//! Design note: docs/superpowers/specs/2026-12-22-joint-sectors-prototype-design.md

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use serde_json::{Value, json};
use transit_core::analyze::analyze_sector;
use transit_core::fits;
use transit_core::joint::joint_periodic;
use transit_core::synth::Rng;
use transit_core::types::{Params, PeriodicSignal, SectorData};

const SEED: u64 = 1;
const DEPTHS_PPM: [f64; 2] = [300.0, 500.0];
const PERIODS: [f64; 2] = [7.0, 12.0];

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

fn inject(raw: &mut SectorData, period: f64, t0: f64, duration: f64, depth: f64) {
    for (t, f) in raw.time.iter().zip(raw.flux.iter_mut()) {
        if t.is_finite() {
            let phase = (t - t0).rem_euclid(period);
            *f *= trapezoid(phase.min(period - phase), duration, depth);
        }
    }
}

fn matches(s: Option<&PeriodicSignal>, period: f64) -> bool {
    s.is_some_and(|s| ((s.period_days - period) / period).abs() <= 0.01)
}

fn sig(s: Option<&PeriodicSignal>) -> Value {
    match s {
        None => Value::Null,
        Some(s) => {
            json!({"period": s.period_days, "snr": s.snr, "binary": s.likely_eclipsing_binary(),
            "flags": format!("{:?}", s.flags)})
        }
    }
}

fn star(dir: &Path, p: &Params) -> Option<Value> {
    let mut raws: Vec<SectorData> = Vec::new();
    for e in std::fs::read_dir(dir).ok()? {
        let path = e.ok()?.path();
        let name = path.file_name()?.to_str()?.to_string();
        if name.ends_with("-s_lc.fits") {
            let bytes = std::fs::read(&path).ok()?;
            raws.push(fits::read_sector(&bytes).ok()?);
        }
    }
    raws.sort_by_key(|r| r.sector);
    raws.dedup_by_key(|r| r.sector);
    if raws.len() < 2 {
        return None;
    }
    let tic = raws[0].tic;
    // The 0.5 engine on each sector alone.
    let mut single = Vec::new();
    let mut quiet = true;
    let mut single_secs = 0.0;
    for r in &raws {
        let start = Instant::now();
        let a = analyze_sector(r, p);
        single_secs += start.elapsed().as_secs_f64();
        let nothing = a.signal.is_none() && a.dips.is_empty() && a.variable.is_none();
        quiet &= a.clean.is_some() && nothing && a.noise_factor <= 2.0;
        single.push(json!({"sector": r.sector, "noise_factor": a.noise_factor,
            "signal": sig(a.signal.as_ref()), "dips": a.dips.len(), "variable": a.variable.is_some()}));
    }
    let start = Instant::now();
    let joint = joint_periodic(&raws, p);
    let joint_secs = start.elapsed().as_secs_f64();
    let mut trials = Vec::new();
    if quiet {
        let last = raws.last()?;
        let t_first = last.time.iter().copied().find(|t| t.is_finite())?;
        let mut index = 0u64;
        for depth in DEPTHS_PPM {
            for period in PERIODS {
                let mut rng = Rng::new(SEED ^ tic ^ index);
                index += 1;
                let t0 = t_first + rng.uniform() * period;
                let duration = 0.1 * period.cbrt();
                let mut modified = raws.clone();
                for r in &mut modified {
                    inject(r, period, t0, duration, depth * 1e-6);
                }
                let one = analyze_sector(modified.last()?, p).signal;
                let start = Instant::now();
                let both = joint_periodic(&modified, p);
                let secs = start.elapsed().as_secs_f64();
                trials.push(json!({"depth_ppm": depth, "period": period,
                    "single": matches(one.as_ref(), period), "joint": matches(both.as_ref(), period),
                    "single_signal": sig(one.as_ref()), "joint_signal": sig(both.as_ref()), "joint_secs": secs}));
            }
        }
    }
    Some(
        json!({"tic": tic, "sectors": raws.iter().map(|r| r.sector).collect::<Vec<_>>(),
        "quiet": quiet, "single": single, "single_secs": single_secs,
        "joint": sig(joint.as_ref()), "joint_secs": joint_secs, "trials": trials}),
    )
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data = PathBuf::from(&args[1]);
    let jobs: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(4);
    let p = Params::default();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&data)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .filter(|d| {
            std::fs::read_dir(d)
                .map(|it| {
                    it.filter_map(|e| e.ok())
                        .filter(|e| e.file_name().to_string_lossy().ends_with("-s_lc.fits"))
                        .count()
                })
                .unwrap_or(0)
                >= 2
        })
        .collect();
    dirs.sort();
    eprintln!("{} stars with two or more sector files", dirs.len());
    let queue = Mutex::new(dirs);
    let out = Mutex::new(());
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                loop {
                    let Some(d) = queue.lock().unwrap().pop() else {
                        break;
                    };
                    if let Some(v) = star(&d, &p) {
                        let _g = out.lock().unwrap();
                        println!("{v}");
                    }
                }
            });
        }
    });
}
