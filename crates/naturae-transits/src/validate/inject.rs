//! `validate inject`: injection and recovery on the quiet stars.
//!
//! The quiet list (`tic,sector,tmag`) may name any sector: each star's file
//! of its listed sector is used (`--targets` from `validate field
//! --quiet-out`, or the older `validate quiet`).
//!
//! For each star the raw `PDCSAP_FLUX` of the listed sector is multiplied
//! by a trapezoid transit model, then the engine's per-sector steps run
//! from `clean_sector` on, with the run's parameters (`Params::default()`
//! unless `--params` is given), exactly as `analyze` runs them. The injection happens before cleaning, so the test includes
//! what detrending removes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use rayon::prelude::*;
use serde::Serialize;
use transit_core::analyze::analyze_sector;
use transit_core::synth::Rng;
use transit_core::{
    ALGORITHM, LightCurve, Params, PeriodicVariable, SectorData, SectorStatus, SingleDip, fits,
};

use super::quiet::{QuietTarget, parse_quiet};
use super::{PlanetClass, SignalOut, classify_planet, ensure_file, read_targets, write_output};

/// Periodic depths in ppm (outer loop of the cell numbering).
pub const DEPTHS_PPM: [f64; 5] = [200.0, 500.0, 1000.0, 2000.0, 5000.0];
/// Periods in days (inner loop of the cell numbering).
pub const PERIODS_DAYS: [f64; 4] = [1.0, 3.0, 7.0, 12.0];
/// Single-dip depths in ppm; their indices follow the periodic cells.
pub const DIP_DEPTHS_PPM: [f64; 3] = [1000.0, 2000.0, 5000.0];
/// Full duration of an injected single dip.
pub const DIP_DURATION_HOURS: f64 = 4.0;
/// A reported dip counts when its centre is within this of the injected one.
pub const DIP_TIME_TOL_DAYS: f64 = 0.05;
/// An injected dip centre keeps at least this distance from gaps and ends.
pub const DIP_GAP_MARGIN_DAYS: f64 = 1.0;
/// Draws of a dip time before the trial is recorded as failed.
pub const MAX_DRAWS: u32 = 1000;
/// Periodic criterion: pooled over cells with depth >= this ...
pub const PERIODIC_POOL_DEPTH_MIN_PPM: f64 = 1000.0;
/// ... and period <= this.
pub const PERIODIC_POOL_PERIOD_MAX_DAYS: f64 = 7.0;
/// Pass: at least this percentage recovered in the periodic pool.
pub const PERIODIC_RECOVERY_MIN_PERCENT: usize = 90;
/// Single-dip criterion: pooled over depths >= this.
pub const SINGLE_POOL_DEPTH_MIN_PPM: f64 = 2000.0;
/// Pass: at least this percentage recovered in the single-dip pool.
pub const SINGLE_RECOVERY_MIN_PERCENT: usize = 80;
/// Pass: at most this percentage of the analysed single-dip trials (all
/// depths) report a periodic signal.
pub const SINGLE_TO_PERIODIC_MAX_PERCENT: usize = 5;
/// Pass: recovered periodic injections flagged as likely eclipsing binaries,
/// at most this percent of the recovered.
pub const PERIODIC_FLAGGED_MAX_PERCENT: usize = 5;

/// One injected signal; `index` numbers them for the seed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Injection {
    Periodic {
        index: u64,
        depth_ppm: f64,
        period_days: f64,
    },
    Single {
        index: u64,
        depth_ppm: f64,
    },
}

impl Injection {
    pub fn index(&self) -> u64 {
        match *self {
            Injection::Periodic { index, .. } | Injection::Single { index, .. } => index,
        }
    }

    pub fn depth_ppm(&self) -> f64 {
        match *self {
            Injection::Periodic { depth_ppm, .. } | Injection::Single { depth_ppm, .. } => {
                depth_ppm
            }
        }
    }

    /// Full transit duration in days.
    pub fn duration_days(&self) -> f64 {
        match *self {
            Injection::Periodic { period_days, .. } => periodic_duration(period_days),
            Injection::Single { .. } => DIP_DURATION_HOURS / 24.0,
        }
    }
}

/// Every injection of one star: periodic cells (depths outer, periods
/// inner) numbered from 0, then the single dips.
pub fn injections() -> Vec<Injection> {
    let mut out = Vec::new();
    for depth_ppm in DEPTHS_PPM {
        for period_days in PERIODS_DAYS {
            out.push(Injection::Periodic {
                index: out.len() as u64,
                depth_ppm,
                period_days,
            });
        }
    }
    for depth_ppm in DIP_DEPTHS_PPM {
        out.push(Injection::Single {
            index: out.len() as u64,
            depth_ppm,
        });
    }
    out
}

/// Generator of one trial: `Rng::new(seed ^ tic ^ index)`.
pub fn trial_rng(seed: u64, tic: u64, index: u64) -> Rng {
    Rng::new(seed ^ tic ^ index)
}

/// Full duration of a periodic transit: `0.1 * period^(1/3)` days.
pub fn periodic_duration(period_days: f64) -> f64 {
    0.1 * period_days.cbrt()
}

/// Flux factor of a trapezoid transit at distance `dt` from its centre:
/// 1 outside the full duration, `1 - depth` on the flat bottom, linear in
/// between over an ingress (and egress) of a tenth of the duration.
pub fn trapezoid(dt: f64, duration: f64, depth: f64) -> f64 {
    let half = duration / 2.0;
    let ramp = duration / 10.0;
    let a = dt.abs();
    if a >= half {
        1.0
    } else if a <= half - ramp {
        1.0 - depth
    } else {
        1.0 - depth * (half - a) / ramp
    }
}

/// Multiplies the flux by periodic trapezoids centred on `t0 + k * period`.
pub fn apply_periodic(raw: &mut SectorData, period: f64, t0: f64, duration: f64, depth: f64) {
    for (t, f) in raw.time.iter().zip(raw.flux.iter_mut()) {
        if t.is_finite() {
            let phase = (t - t0).rem_euclid(period);
            *f *= trapezoid(phase.min(period - phase), duration, depth);
        }
    }
}

/// Multiplies the flux by one trapezoid centred on `centre`.
pub fn apply_single(raw: &mut SectorData, centre: f64, duration: f64, depth: f64) {
    for (t, f) in raw.time.iter().zip(raw.flux.iter_mut()) {
        if t.is_finite() {
            *f *= trapezoid(t - centre, duration, depth);
        }
    }
}

/// Earliest time of a row that passes the quality cut of `clean_sector`
/// (`QUALITY == 0`, finite time, flux and error, positive error).
pub fn first_good_time(raw: &SectorData) -> Option<f64> {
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

/// Spacings above `gap_days` between consecutive times, as `(before, after)`.
pub fn gaps(time: &[f64], gap_days: f64) -> Vec<(f64, f64)> {
    time.windows(2)
        .filter_map(|w| match *w {
            [a, b] if b - a > gap_days => Some((a, b)),
            _ => None,
        })
        .collect()
}

/// True if `t` is at least `margin` from both ends and from every gap.
pub fn clear_of_gaps(t: f64, first: f64, last: f64, gaps: &[(f64, f64)], margin: f64) -> bool {
    t - first >= margin
        && last - t >= margin
        && gaps
            .iter()
            .all(|&(a, b)| t <= a - margin || t >= b + margin)
}

/// Draws a dip centre uniformly in `[first, last]` until it is clear of
/// gaps, at most `max_draws` times. Returns the time and the draws used.
pub fn draw_dip_time(
    rng: &mut Rng,
    first: f64,
    last: f64,
    gaps: &[(f64, f64)],
    margin: f64,
    max_draws: u32,
) -> (Option<f64>, u32) {
    for draw in 1..=max_draws {
        let t = first + rng.uniform() * (last - first);
        if clear_of_gaps(t, first, last, gaps, margin) {
            return (Some(t), draw);
        }
    }
    (None, max_draws)
}

/// What the engine reported for one (possibly modified) sector.
#[derive(Debug, Clone, Serialize)]
pub struct SectorRun {
    pub sector_status: SectorStatus,
    pub n_points: usize,
    pub baseline_days: f64,
    /// Sector noise factor (F of a 2-hour box).
    pub noise_factor: f64,
    pub signal: Option<SignalOut>,
    pub dips: Vec<SingleDip>,
    /// Periodic-variable label of the sector, if any.
    pub variable: Option<PeriodicVariable>,
}

/// `transit_core::analyze::analyze_sector` in the shape of the report.
/// Also returns the cleaned curve.
pub fn run_sector(raw: &SectorData, p: &Params) -> (SectorRun, Option<LightCurve>) {
    let a = analyze_sector(raw, p);
    let run = SectorRun {
        sector_status: a.status,
        n_points: a.n_points,
        baseline_days: a.baseline_days,
        noise_factor: a.noise_factor,
        signal: a.signal.map(|s| SignalOut {
            likely_eclipsing_binary: s.likely_eclipsing_binary(),
            signal: s,
        }),
        dips: a.dips,
        variable: a.variable,
    };
    (run, a.clean)
}

/// Outcome of a single-dip trial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DipClass {
    /// A dip within [`DIP_TIME_TOL_DAYS`] with `near_gap == false`.
    Recovered,
    /// Only dips within the tolerance that are flagged `near_gap`.
    NearGap,
    /// Dips, none within the tolerance.
    OtherDips,
    /// No dip reported.
    NoDip,
    /// No dip time clear of gaps was found in [`MAX_DRAWS`] draws.
    NoTime,
    /// The file could not be read or the sector had too few points.
    Failed,
}

/// Classifies the reported dips against the injected centre.
pub fn classify_dip(t_inj: f64, found: &[SingleDip]) -> DipClass {
    let near: Vec<&SingleDip> = found
        .iter()
        .filter(|d| (d.t0_btjd - t_inj).abs() <= DIP_TIME_TOL_DAYS)
        .collect();
    if near.iter().any(|d| !d.near_gap) {
        DipClass::Recovered
    } else if !near.is_empty() {
        DipClass::NearGap
    } else if !found.is_empty() {
        DipClass::OtherDips
    } else {
        DipClass::NoDip
    }
}

/// One trial: a star, an injection, what the engine reported.
#[derive(Debug, Clone, Serialize)]
pub struct Trial {
    pub tic: u64,
    pub sector: u16,
    #[serde(flatten)]
    pub injection: Injection,
    pub duration_days: f64,
    /// Periodic: the mid-transit time `t0`; single: the dip centre.
    pub t_inj: Option<f64>,
    /// Single dips: draws used to find a time clear of gaps.
    pub draws: Option<u32>,
    pub error: Option<String>,
    pub run: Option<SectorRun>,
    /// Periodic trials only.
    pub period_class: Option<PlanetClass>,
    /// Single-dip trials only.
    pub dip_class: Option<DipClass>,
    pub recovered: bool,
    pub analysis_seconds: f64,
}

/// The unmodified sector of one quiet star.
#[derive(Debug, Clone, Serialize)]
pub struct CleanStar {
    #[serde(flatten)]
    pub target: QuietTarget,
    pub error: Option<String>,
    pub run: Option<SectorRun>,
    /// First time passing the quality cut: origin of the periodic phases.
    pub t_first: Option<f64>,
    /// First and last time of the cleaned curve, and its gaps.
    pub clean_first: Option<f64>,
    pub clean_last: Option<f64>,
    pub n_gaps: usize,
    pub analysis_seconds: f64,
}

/// A pooled pass criterion.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PooledCriterion {
    pub name: String,
    pub numerator: usize,
    pub denominator: usize,
    pub value: f64,
    pub threshold: String,
    pub pass: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PeriodicCell {
    pub index: u64,
    pub depth_ppm: f64,
    pub period_days: f64,
    pub duration_days: f64,
    pub trials: usize,
    pub recovered: usize,
    pub counts: BTreeMap<PlanetClass, usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DipCell {
    pub index: u64,
    pub depth_ppm: f64,
    pub trials: usize,
    pub recovered: usize,
    pub counts: BTreeMap<DipClass, usize>,
    /// Trials whose modified sector was analysed (sector status `Analysed`).
    pub analysed: usize,
    /// Of those, the ones that also report a periodic signal (any period).
    pub periodic_signals: usize,
}

/// Reports on the unmodified sectors of the quiet stars (information, no
/// longer a criterion).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CleanCounts {
    pub star_sectors: usize,
    pub dips: usize,
    pub periodic_signals: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InjectSummary {
    /// Periodic injections recovered, all depths and periods.
    pub periodic_recovered: usize,
    /// Of those, the ones whose signal is flagged as a likely eclipsing binary.
    pub periodic_recovered_flagged_binary: usize,
    pub periodic: Vec<PeriodicCell>,
    pub single: Vec<DipCell>,
    pub clean: CleanCounts,
    pub criteria: Vec<PooledCriterion>,
}

fn rate(n: usize, d: usize) -> f64 {
    if d == 0 { 0.0 } else { n as f64 / d as f64 }
}

/// True when the trial's modified sector was analysed.
fn analysed(t: &Trial) -> bool {
    t.run
        .as_ref()
        .is_some_and(|r| r.sector_status == SectorStatus::Analysed)
}

/// True when the trial's modified sector reports a periodic signal.
fn has_periodic(t: &Trial) -> bool {
    t.run.as_ref().is_some_and(|r| r.signal.is_some())
}

/// At most `max` percent: `count * 100 <= max * trials`; not met without
/// trials.
fn max_percent_criterion(name: &str, count: usize, trials: usize, max: usize) -> PooledCriterion {
    PooledCriterion {
        name: name.to_string(),
        numerator: count,
        denominator: trials,
        value: rate(count, trials),
        threshold: format!("<= {max} %"),
        pass: trials > 0 && count * 100 <= max * trials,
    }
}

/// Recovery percentage criterion; not met without trials.
fn percent_criterion(name: &str, recovered: usize, trials: usize, min: usize) -> PooledCriterion {
    PooledCriterion {
        name: name.to_string(),
        numerator: recovered,
        denominator: trials,
        value: rate(recovered, trials),
        threshold: format!(">= {min} %"),
        pass: trials > 0 && recovered * 100 >= min * trials,
    }
}

/// Tables and pass criteria of a run.
pub fn summarize(trials: &[Trial], clean: &[CleanStar]) -> InjectSummary {
    let mut periodic: Vec<PeriodicCell> = Vec::new();
    let mut single: Vec<DipCell> = Vec::new();
    for inj in injections() {
        let these: Vec<&Trial> = trials
            .iter()
            .filter(|t| t.injection.index() == inj.index())
            .collect();
        let recovered = these.iter().filter(|t| t.recovered).count();
        match inj {
            Injection::Periodic {
                index,
                depth_ppm,
                period_days,
            } => {
                let mut counts = BTreeMap::new();
                for t in &these {
                    let c = t.period_class.unwrap_or(PlanetClass::Failed);
                    *counts.entry(c).or_insert(0) += 1;
                }
                periodic.push(PeriodicCell {
                    index,
                    depth_ppm,
                    period_days,
                    duration_days: inj.duration_days(),
                    trials: these.len(),
                    recovered,
                    counts,
                });
            }
            Injection::Single { index, depth_ppm } => {
                let mut counts = BTreeMap::new();
                for t in &these {
                    let c = t.dip_class.unwrap_or(DipClass::Failed);
                    *counts.entry(c).or_insert(0) += 1;
                }
                single.push(DipCell {
                    index,
                    depth_ppm,
                    trials: these.len(),
                    recovered,
                    counts,
                    analysed: these.iter().filter(|t| analysed(t)).count(),
                    periodic_signals: these
                        .iter()
                        .filter(|t| analysed(t) && has_periodic(t))
                        .count(),
                });
            }
        }
    }

    let pooled = periodic.iter().filter(|c| {
        c.depth_ppm >= PERIODIC_POOL_DEPTH_MIN_PPM && c.period_days <= PERIODIC_POOL_PERIOD_MAX_DAYS
    });
    let (p_rec, p_n) = pooled.fold((0, 0), |(r, n), c| (r + c.recovered, n + c.trials));
    let pooled = single
        .iter()
        .filter(|c| c.depth_ppm >= SINGLE_POOL_DEPTH_MIN_PPM);
    let (s_rec, s_n) = pooled.fold((0, 0), |(r, n), c| (r + c.recovered, n + c.trials));
    let (s_periodic, s_analysed) = single
        .iter()
        .fold((0, 0), |(k, n), c| (k + c.periodic_signals, n + c.analysed));

    let recovered_periodic: Vec<&Trial> = trials
        .iter()
        .filter(|t| matches!(t.injection, Injection::Periodic { .. }) && t.recovered)
        .collect();
    let recovered_flagged = recovered_periodic
        .iter()
        .filter(|t| {
            t.run
                .as_ref()
                .and_then(|r| r.signal.as_ref())
                .is_some_and(|s| s.likely_eclipsing_binary)
        })
        .count();

    let analysed: Vec<&SectorRun> = clean
        .iter()
        .filter_map(|c| c.run.as_ref())
        .filter(|r| r.sector_status == SectorStatus::Analysed)
        .collect();
    let counts = CleanCounts {
        star_sectors: analysed.len(),
        dips: analysed.iter().map(|r| r.dips.len()).sum(),
        periodic_signals: analysed.iter().filter(|r| r.signal.is_some()).count(),
    };
    InjectSummary {
        criteria: vec![
            percent_criterion(
                "periodic recovery, depth >= 1000 ppm and period <= 7 d",
                p_rec,
                p_n,
                PERIODIC_RECOVERY_MIN_PERCENT,
            ),
            percent_criterion(
                "single-dip recovery, depth >= 2000 ppm",
                s_rec,
                s_n,
                SINGLE_RECOVERY_MIN_PERCENT,
            ),
            max_percent_criterion(
                "single injected dips that also give a periodic signal, all depths",
                s_periodic,
                s_analysed,
                SINGLE_TO_PERIODIC_MAX_PERCENT,
            ),
            max_percent_criterion(
                "recovered periodic injections flagged as likely eclipsing binaries, all depths and periods",
                recovered_flagged,
                recovered_periodic.len(),
                PERIODIC_FLAGGED_MAX_PERCENT,
            ),
        ],
        periodic_recovered: recovered_periodic.len(),
        periodic_recovered_flagged_binary: recovered_flagged,
        periodic,
        single,
        clean: counts,
    }
}

/// A quiet star with its raw sector loaded.
struct Star {
    clean: CleanStar,
    raw: Option<SectorData>,
    gaps: Vec<(f64, f64)>,
}

fn load_star(target: &QuietTarget, file: &Result<PathBuf, String>, p: &Params) -> Star {
    let start = Instant::now();
    let read = file.clone().and_then(|path| {
        let bytes = crate::fetch::read_regular_file(&path, crate::mast::MAX_FILE_BYTES)
            .map_err(|e| format!("{e:#}"))?;
        let raw = fits::read_sector(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if raw.tic != target.tic || raw.sector != target.sector {
            return Err(format!(
                "{} holds TIC {} sector {}",
                path.display(),
                raw.tic,
                raw.sector
            ));
        }
        Ok(raw)
    });
    let mut clean = CleanStar {
        target: *target,
        error: None,
        run: None,
        t_first: None,
        clean_first: None,
        clean_last: None,
        n_gaps: 0,
        analysis_seconds: 0.0,
    };
    let raw = match read {
        Ok(raw) => raw,
        Err(e) => {
            clean.error = Some(e);
            return Star {
                clean,
                raw: None,
                gaps: Vec::new(),
            };
        }
    };
    let (run, lc) = run_sector(&raw, p);
    let mut star_gaps = Vec::new();
    if let Some(lc) = &lc {
        star_gaps = gaps(&lc.time, p.gap_hours / 24.0);
        clean.clean_first = lc.time.first().copied();
        clean.clean_last = lc.time.last().copied();
    }
    clean.n_gaps = star_gaps.len();
    clean.t_first = first_good_time(&raw);
    clean.run = Some(run);
    clean.analysis_seconds = start.elapsed().as_secs_f64();
    Star {
        clean,
        raw: Some(raw),
        gaps: star_gaps,
    }
}

fn run_trial(star: &Star, inj: Injection, seed: u64, p: &Params) -> Trial {
    let start = Instant::now();
    let target = star.clean.target;
    let mut trial = Trial {
        tic: target.tic,
        sector: target.sector,
        injection: inj,
        duration_days: inj.duration_days(),
        t_inj: None,
        draws: None,
        error: None,
        run: None,
        period_class: None,
        dip_class: None,
        recovered: false,
        analysis_seconds: 0.0,
    };
    let failed = |mut t: Trial, why: String| {
        t.error = Some(why);
        match inj {
            Injection::Periodic { .. } => t.period_class = Some(PlanetClass::Failed),
            Injection::Single { .. } => t.dip_class = Some(DipClass::Failed),
        }
        t
    };
    let Some(raw) = &star.raw else {
        let why = star.clean.error.clone().unwrap_or_default();
        return failed(trial, why);
    };
    let mut rng = trial_rng(seed, target.tic, inj.index());
    let depth = inj.depth_ppm() * 1e-6;
    let mut modified = raw.clone();
    match inj {
        Injection::Periodic { period_days, .. } => {
            let Some(t_first) = star.clean.t_first else {
                return failed(trial, "no usable rows".into());
            };
            let t0 = t_first + rng.uniform() * period_days;
            trial.t_inj = Some(t0);
            apply_periodic(&mut modified, period_days, t0, trial.duration_days, depth);
        }
        Injection::Single { .. } => {
            let (Some(first), Some(last)) = (star.clean.clean_first, star.clean.clean_last) else {
                return failed(trial, "unmodified sector has too few points".into());
            };
            let (t, draws) = draw_dip_time(
                &mut rng,
                first,
                last,
                &star.gaps,
                DIP_GAP_MARGIN_DAYS,
                MAX_DRAWS,
            );
            trial.draws = Some(draws);
            let Some(t) = t else {
                trial.dip_class = Some(DipClass::NoTime);
                trial.error = Some(format!("no time clear of gaps in {draws} draws"));
                return trial;
            };
            trial.t_inj = Some(t);
            apply_single(&mut modified, t, trial.duration_days, depth);
        }
    }
    let (run, _) = run_sector(&modified, p);
    match inj {
        Injection::Periodic { period_days, .. } => {
            let class = if run.sector_status == SectorStatus::Analysed {
                classify_planet(period_days, run.signal.as_ref().map(|s| &s.signal))
            } else {
                PlanetClass::Failed
            };
            trial.period_class = Some(class);
            trial.recovered = class == PlanetClass::Recovered;
        }
        Injection::Single { .. } => {
            let class = match (run.sector_status == SectorStatus::Analysed, trial.t_inj) {
                (true, Some(t)) => classify_dip(t, &run.dips),
                _ => DipClass::Failed,
            };
            trial.dip_class = Some(class);
            trial.recovered = class == DipClass::Recovered;
        }
    }
    trial.run = Some(run);
    trial.analysis_seconds = start.elapsed().as_secs_f64();
    trial
}

#[derive(Debug, Clone, Copy, Serialize)]
struct InjectTiming {
    jobs: usize,
    download_wall_seconds: f64,
    clean_wall_seconds: f64,
    trials_wall_seconds: f64,
    mean_trial_seconds: f64,
}

#[derive(Debug, Serialize)]
struct Design {
    depths_ppm: [f64; 5],
    periods_days: [f64; 4],
    dip_depths_ppm: [f64; 3],
    dip_duration_hours: f64,
    rules: [&'static str; 8],
}

const RULES: [&str; 8] = [
    "flux: raw PDCSAP_FLUX multiplied by the model, nothing else scaled; then \
     analyze::analyze_sector with the parameters in `params`, the per-sector pipeline of analyze",
    "trapezoid: full duration T, flat bottom 1 - depth, linear ingress and egress of T/10 each \
     inside T; periodic T = 0.1 * period^(1/3) d, single T = 4 h",
    "seed: Rng::new(seed ^ tic ^ index); index numbers the periodic cells from 0 (depths outer, \
     periods inner), then the single dips",
    "periodic t0 = t_first + u * period, u the first uniform of the trial generator, t_first the \
     earliest time passing the quality cut; recovered: periodic signal with |P - P_inj| / P_inj <= 0.01",
    "single dip centre: uniform in [first, last] of the cleaned unmodified curve, redrawn with \
     the same generator until >= 1 d from both ends and from every spacing above gap_hours \
     between kept points, at most 1000 draws",
    "single dip recovered: a dip with |t0 - t_inj| <= 0.05 d and near_gap == false",
    "single dip turned periodic: the modified sector, analysed, reports a periodic signal at \
     any period; counted over the analysed single-dip trials of all depths",
    "periodic flagged: among the recovered periodic trials of all depths and periods, those whose \
     recovered signal has likely_eclipsing_binary set; at most 5 % of the recovered",
];

#[derive(Debug, Serialize)]
struct InjectOutput {
    algorithm: &'static str,
    params: Params,
    targets: String,
    seed: u64,
    design: Design,
    timing: InjectTiming,
    summary: InjectSummary,
    clean: Vec<CleanStar>,
    trials: Vec<Trial>,
    /// The selection provenance (result file of `validate field`, or of
    /// `validate quiet`), copied verbatim when given.
    selection: Option<serde_json::Value>,
}

fn print_summary(s: &InjectSummary) {
    println!("periodic recovery (recovered / trials):");
    print!("{:>10}", "depth ppm");
    for p in PERIODS_DAYS {
        print!("{:>10}", format!("{p} d"));
    }
    println!();
    for depth in DEPTHS_PPM {
        print!("{depth:>10}");
        for c in s.periodic.iter().filter(|c| c.depth_ppm == depth) {
            print!("{:>10}", format!("{}/{}", c.recovered, c.trials));
        }
        println!();
    }
    for c in &s.periodic {
        println!("  {} ppm {} d: {:?}", c.depth_ppm, c.period_days, c.counts);
    }
    println!("single dips:");
    for c in &s.single {
        println!(
            "  {} ppm: {}/{} {:?}; periodic signal in {} of {} analysed",
            c.depth_ppm, c.recovered, c.trials, c.counts, c.periodic_signals, c.analysed
        );
    }
    println!(
        "recovered periodic injections: {}, flagged as likely eclipsing binaries: {}",
        s.periodic_recovered, s.periodic_recovered_flagged_binary
    );
    println!(
        "unmodified quiet sectors: {} star-sectors, {} dips, {} periodic signals",
        s.clean.star_sectors, s.clean.dips, s.clean.periodic_signals
    );
    for c in &s.criteria {
        let verdict = if c.pass { "PASS" } else { "MISSED" };
        println!(
            "{}: {}/{} = {:.4} (need {}) {verdict}",
            c.name, c.numerator, c.denominator, c.value, c.threshold
        );
    }
}

/// `validate inject`.
pub fn inject(
    targets: &Path,
    dir: &Path,
    seed: u64,
    out: &Path,
    selection: Option<&Path>,
    jobs: Option<usize>,
    p: &Params,
) -> Result<()> {
    let list = parse_quiet(&read_targets(targets)?)
        .with_context(|| format!("parsing {}", targets.display()))?;
    let selection = match selection {
        Some(path) => Some(
            serde_json::from_str::<serde_json::Value>(&read_targets(path)?)
                .with_context(|| format!("parsing {}", path.display()))?,
        ),
        None => None,
    };
    let download_start = Instant::now();
    let files: Vec<Result<PathBuf, String>> = list
        .iter()
        .map(|t| {
            let r = ensure_file(t.tic, t.sector, dir).map_err(|e| format!("{e:#}"));
            if let Err(e) = &r {
                eprintln!("TIC {} sector {}: {e}", t.tic, t.sector);
            }
            r
        })
        .collect();
    let download_wall = download_start.elapsed().as_secs_f64();

    let jobs = jobs
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2))
        .max(1);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(jobs).build()?;

    let clean_start = Instant::now();
    let stars: Vec<Star> = pool.install(|| {
        list.par_iter()
            .zip(files.par_iter())
            .map(|(t, f)| load_star(t, f, p))
            .collect()
    });
    let clean_wall = clean_start.elapsed().as_secs_f64();
    eprintln!("unmodified sectors analysed in {clean_wall:.1} s");

    let work: Vec<(usize, Injection)> = (0..stars.len())
        .flat_map(|i| injections().into_iter().map(move |inj| (i, inj)))
        .collect();
    let trials_start = Instant::now();
    let trials: Vec<Trial> = pool.install(|| {
        work.par_iter()
            .map(|&(i, inj)| run_trial(&stars[i], inj, seed, p))
            .collect()
    });
    let trials_wall = trials_start.elapsed().as_secs_f64();
    let trial_seconds: f64 = trials.iter().map(|t| t.analysis_seconds).sum();
    let timing = InjectTiming {
        jobs,
        download_wall_seconds: download_wall,
        clean_wall_seconds: clean_wall,
        trials_wall_seconds: trials_wall,
        mean_trial_seconds: trial_seconds / trials.len().max(1) as f64,
    };
    println!(
        "{ALGORITHM}, {}, {} stars, {} trials, seed {seed}; trials {trials_wall:.1} s wall with {jobs} jobs, {:.2} s per trial",
        super::params_note(p),
        stars.len(),
        trials.len(),
        timing.mean_trial_seconds
    );

    let clean: Vec<CleanStar> = stars.into_iter().map(|s| s.clean).collect();
    let summary = summarize(&trials, &clean);
    print_summary(&summary);
    let output = InjectOutput {
        algorithm: ALGORITHM,
        params: p.clone(),
        targets: targets.display().to_string(),
        seed,
        design: Design {
            depths_ppm: DEPTHS_PPM,
            periods_days: PERIODS_DAYS,
            dip_depths_ppm: DIP_DEPTHS_PPM,
            dip_duration_hours: DIP_DURATION_HOURS,
            rules: RULES,
        },
        timing,
        summary,
        clean,
        trials,
        selection,
    };
    write_output(out, &output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use transit_core::analyze::analyze;

    const FIXTURE: &[u8] =
        include_bytes!("../../../transit-core/tests/fixtures/pimen_s0001_lc.fits");

    #[test]
    fn trapezoid_shape() {
        let (dur, depth) = (0.2, 0.004);
        // Flat bottom: |dt| <= 0.1 - 0.02.
        for dt in [0.0, 0.03, -0.05, 0.08, -0.08] {
            assert_eq!(trapezoid(dt, dur, depth), 1.0 - depth, "{dt}");
        }
        // Outside the full duration.
        for dt in [0.1, -0.1, 0.5, -3.0] {
            assert_eq!(trapezoid(dt, dur, depth), 1.0, "{dt}");
        }
        // Middle of ingress and egress: half depth.
        for dt in [0.09, -0.09] {
            assert!((trapezoid(dt, dur, depth) - (1.0 - depth / 2.0)).abs() < 1e-15);
        }
        // Linear and monotone along the ramp.
        let a = trapezoid(0.085, dur, depth);
        let b = trapezoid(0.095, dur, depth);
        assert!(1.0 - depth < a && a < b && b < 1.0);
        assert!((a - (1.0 - 0.75 * depth)).abs() < 1e-15);
    }

    #[test]
    fn durations() {
        assert!((periodic_duration(1.0) - 0.1).abs() < 1e-15);
        assert!((periodic_duration(8.0) - 0.2).abs() < 1e-15);
        assert!((periodic_duration(27.0) - 0.3).abs() < 1e-15);
        let single = Injection::Single {
            index: 20,
            depth_ppm: 1000.0,
        };
        assert_eq!(single.duration_days(), 4.0 / 24.0);
    }

    #[test]
    fn injection_numbering() {
        let all = injections();
        assert_eq!(all.len(), 23);
        for (i, inj) in all.iter().enumerate() {
            assert_eq!(inj.index(), i as u64);
        }
        let periodic = |i: usize| match all[i] {
            Injection::Periodic {
                depth_ppm,
                period_days,
                ..
            } => (depth_ppm, period_days),
            Injection::Single { .. } => panic!("{i} is a single dip"),
        };
        assert_eq!(periodic(0), (200.0, 1.0));
        assert_eq!(periodic(3), (200.0, 12.0));
        assert_eq!(periodic(4), (500.0, 1.0));
        assert_eq!(periodic(10), (1000.0, 7.0));
        assert_eq!(periodic(19), (5000.0, 12.0));
        let singles: Vec<(u64, f64)> = all[20..]
            .iter()
            .map(|inj| match *inj {
                Injection::Single { index, depth_ppm } => (index, depth_ppm),
                Injection::Periodic { .. } => panic!("not a single dip"),
            })
            .collect();
        assert_eq!(singles, vec![(20, 1000.0), (21, 2000.0), (22, 5000.0)]);
    }

    #[test]
    fn trial_seed_is_xor_of_seed_tic_index() {
        let mut a = trial_rng(1, 25155310, 7);
        let mut b = Rng::new(1 ^ 25155310 ^ 7);
        assert_eq!(a.next_u64(), b.next_u64());
        let mut c = trial_rng(1, 25155310, 8);
        let mut d = trial_rng(1, 25155310, 7);
        assert_ne!(c.next_u64(), d.next_u64());
    }

    fn sector(n: usize) -> SectorData {
        let time: Vec<f64> = (0..n).map(|i| 1000.0 + i as f64 / 720.0).collect();
        SectorData {
            tic: 1,
            sector: 1,
            flux: vec![500.0; n],
            flux_err: vec![1.0; n],
            quality: vec![0; n],
            time,
        }
    }

    #[test]
    fn periodic_injection_scales_flux_only() {
        let mut raw = sector(720 * 5);
        raw.time[3] = f64::NAN;
        let base = raw.clone();
        let (period, t0, dur, depth) = (1.0, 1000.5, 0.1, 0.01);
        apply_periodic(&mut raw, period, t0, dur, depth);
        assert_eq!(raw.time.len(), base.time.len());
        assert_eq!(raw.flux_err, base.flux_err);
        assert_eq!(raw.quality, base.quality);
        assert_eq!(raw.flux[3], 500.0);
        for k in 0..4 {
            // Point at the centre of transit k: 720 points per day.
            let i = 360 + 720 * k;
            assert!((raw.time[i] - (t0 + k as f64)).abs() < 1e-9);
            assert!((raw.flux[i] - 500.0 * (1.0 - depth)).abs() < 1e-9);
            // A quarter period away: untouched.
            assert_eq!(raw.flux[i + 180], 500.0);
        }
        let lowered = raw.flux.iter().filter(|&&f| f < 500.0).count();
        // About five transits of 0.1 d at 720 points per day.
        assert!((330..=370).contains(&lowered), "{lowered}");
    }

    #[test]
    fn single_injection_is_one_trapezoid() {
        let mut raw = sector(720 * 3);
        apply_single(&mut raw, 1001.5, 4.0 / 24.0, 0.002);
        let lowered: Vec<f64> = raw
            .time
            .iter()
            .zip(&raw.flux)
            .filter(|(_, f)| **f < 500.0)
            .map(|(t, _)| *t)
            .collect();
        assert!((119..=121).contains(&lowered.len()), "{}", lowered.len());
        assert!(lowered.iter().all(|t| (t - 1001.5).abs() < 2.0 / 24.0));
        assert!((raw.flux[1080] - 500.0 * 0.998).abs() < 1e-9);
    }

    #[test]
    fn first_good_time_skips_bad_rows() {
        let mut raw = sector(10);
        raw.quality[0] = 4;
        raw.flux[1] = f64::NAN;
        raw.flux_err[2] = 0.0;
        assert_eq!(first_good_time(&raw), Some(raw.time[3]));
        raw.quality = vec![1; 10];
        assert_eq!(first_good_time(&raw), None);
    }

    #[test]
    fn gaps_and_margins() {
        let mut time: Vec<f64> = (0..=720 * 6).map(|i| i as f64 / 720.0).collect();
        time.retain(|&t| !(3.0..3.5).contains(&t));
        let g = gaps(&time, 0.5 / 24.0);
        assert_eq!(g.len(), 1);
        let (a, b) = g[0];
        assert!(a < 3.0 && b >= 3.5);
        let ok = |t: f64| clear_of_gaps(t, 0.0, 6.0, &g, 1.0);
        assert!(!ok(0.5)); // near the start
        assert!(!ok(5.5)); // near the end
        assert!(!ok(2.5)); // before the gap
        assert!(!ok(4.2)); // after the gap
        assert!(!ok(3.2)); // in the gap
        assert!(ok(a - 1.0));
        assert!(ok(b + 1.0));
        assert!(ok(1.0) && ok(5.0));
        let mut rng = Rng::new(3);
        for _ in 0..50 {
            let (t, draws) = draw_dip_time(&mut rng, 0.0, 6.0, &g, 1.0, 1000);
            let t = t.unwrap();
            assert!(ok(t) && draws >= 1);
        }
        // A curve too short for the margin never yields a time.
        let (t, draws) = draw_dip_time(&mut Rng::new(3), 0.0, 1.5, &[], 1.0, 50);
        assert_eq!((t, draws), (None, 50));
    }

    fn dip(t0: f64, near_gap: bool) -> SingleDip {
        SingleDip {
            sector: 1,
            t0_btjd: t0,
            duration_days: 4.0 / 24.0,
            depth: 0.002,
            depth_err: 0.0001,
            snr: 20.0,
            snr_white: 20.0,
            noise_factor: 1.0,
            n_points: 120,
            shape_ratio: 1.0,
            near_gap,
            matches_periodic: false,
        }
    }

    #[test]
    fn dip_classes() {
        assert_eq!(classify_dip(10.0, &[]), DipClass::NoDip);
        assert_eq!(
            classify_dip(10.0, &[dip(10.04, false)]),
            DipClass::Recovered
        );
        assert_eq!(classify_dip(10.0, &[dip(9.96, false)]), DipClass::Recovered);
        assert_eq!(
            classify_dip(10.0, &[dip(10.06, false)]),
            DipClass::OtherDips
        );
        assert_eq!(classify_dip(10.0, &[dip(10.01, true)]), DipClass::NearGap);
        assert_eq!(
            classify_dip(10.0, &[dip(10.01, true), dip(9.99, false)]),
            DipClass::Recovered
        );
    }

    fn trial(inj: Injection, recovered: bool) -> Trial {
        Trial {
            tic: 1,
            sector: 1,
            injection: inj,
            duration_days: inj.duration_days(),
            t_inj: Some(1.0),
            draws: None,
            error: None,
            run: None,
            period_class: match inj {
                Injection::Periodic { .. } => Some(if recovered {
                    PlanetClass::Recovered
                } else {
                    PlanetClass::NoSignal
                }),
                Injection::Single { .. } => None,
            },
            dip_class: match inj {
                Injection::Single { .. } => Some(if recovered {
                    DipClass::Recovered
                } else {
                    DipClass::NoDip
                }),
                Injection::Periodic { .. } => None,
            },
            recovered,
            analysis_seconds: 0.0,
        }
    }

    fn sector_run(status: SectorStatus, periodic: bool) -> SectorRun {
        let signal = transit_core::PeriodicSignal {
            sector: 1,
            period_days: 2.0,
            t0_btjd: 1330.0,
            duration_days: 0.1,
            depth: 0.001,
            depth_err: 0.0001,
            snr: 10.0,
            snr_white: 10.0,
            noise_factor: 1.0,
            vetting_noise_factor: 1.0,
            sde: 8.0,
            n_transits: 10,
            odd_depth: 0.001,
            even_depth: 0.001,
            odd_even_sigma: 0.1,
            secondary_depth: 0.0,
            secondary_snr: 0.0,
            shape_ratio: 1.0,
            gap_fraction: 0.0,
            max_event_depth: 0.001,
            secondary_anywhere_snr: None,
            secondary_anywhere_phase: None,
            phase_locked_corr: None,
            phase_locked_amplitude: None,
            flags: vec![],
            joint_sectors: Vec::new(),
        };
        SectorRun {
            sector_status: status,
            n_points: 1000,
            baseline_days: 27.0,
            noise_factor: 1.0,
            signal: periodic.then_some(SignalOut {
                likely_eclipsing_binary: false,
                signal,
            }),
            dips: vec![],
            variable: None,
        }
    }

    /// A single-dip trial with a run: analysed or not, periodic or not.
    fn single_trial(depth_ppm: f64, status: SectorStatus, periodic: bool) -> Trial {
        let inj = injections()
            .into_iter()
            .find(|i| matches!(*i, Injection::Single { depth_ppm: d, .. } if d == depth_ppm))
            .unwrap();
        Trial {
            run: Some(sector_run(status, periodic)),
            ..trial(inj, true)
        }
    }

    fn clean_star(dips: usize) -> CleanStar {
        CleanStar {
            target: QuietTarget {
                tic: 1,
                sector: 1,
                tmag: 9.0,
            },
            error: None,
            run: Some(SectorRun {
                sector_status: SectorStatus::Analysed,
                n_points: 1000,
                baseline_days: 27.0,
                noise_factor: 1.0,
                signal: None,
                dips: (0..dips).map(|i| dip(i as f64, false)).collect(),
                variable: None,
            }),
            t_first: Some(0.0),
            clean_first: Some(0.0),
            clean_last: Some(27.0),
            n_gaps: 0,
            analysis_seconds: 0.0,
        }
    }

    #[test]
    fn pooling_uses_only_the_listed_cells() {
        let all = injections();
        // Ten stars. Pooled periodic cells (3 depths x 3 periods): star 0
        // missed, so 81 of 90; cells outside the pool: nothing recovered.
        // Single dips at 2000 and 5000 ppm: 8 of 10 each; at 1000 ppm none.
        let mut trials = Vec::new();
        for star in 0..10 {
            for inj in &all {
                let rec = match *inj {
                    Injection::Periodic {
                        depth_ppm,
                        period_days,
                        ..
                    } => depth_ppm >= 1000.0 && period_days <= 7.0 && star != 0,
                    Injection::Single { depth_ppm, .. } => depth_ppm >= 2000.0 && star >= 2,
                };
                trials.push(trial(*inj, rec));
            }
        }
        let clean: Vec<CleanStar> = (0..20).map(|i| clean_star(usize::from(i == 0))).collect();
        let s = summarize(&trials, &clean);
        assert_eq!(s.periodic.len(), 20);
        assert_eq!(s.single.len(), 3);
        assert_eq!(s.periodic[0].trials, 10);
        assert_eq!(s.periodic[0].recovered, 0);
        assert_eq!(s.periodic[0].counts[&PlanetClass::NoSignal], 10);
        assert_eq!(s.periodic[8].recovered, 9);
        assert_eq!(s.periodic[11].recovered, 0);
        let c = &s.criteria;
        assert_eq!((c[0].numerator, c[0].denominator), (81, 90));
        assert!(c[0].pass);
        assert_eq!((c[1].numerator, c[1].denominator), (16, 20));
        assert!(c[1].pass);
        // Trials without a run are not analysed: no denominator, not met.
        assert_eq!(c.len(), 4);
        assert_eq!((c[2].numerator, c[2].denominator), (0, 0));
        assert!(!c[2].pass);
        // Recovered periodic trials without a run carry no flag.
        assert_eq!(c[3].numerator, 0);
        assert_eq!(c[3].denominator, s.periodic_recovered);
        assert!(c[3].pass);
        assert_eq!(s.single[0].recovered, 0);
        assert_eq!(s.single[0].counts[&DipClass::NoDip], 10);
        // The unmodified sectors are still counted, for information.
        assert_eq!(s.clean.star_sectors, 20);
        assert_eq!(s.clean.dips, 1);
    }

    #[test]
    fn single_dips_turned_periodic() {
        let ok = SectorStatus::Analysed;
        // 20 stars x 3 depths = 60 analysed trials; 3 periodic is 5 %.
        let mut trials: Vec<Trial> = Vec::new();
        for star in 0..20 {
            for d in DIP_DEPTHS_PPM {
                trials.push(single_trial(d, ok.clone(), star == 0));
            }
        }
        // Not analysed: counted in neither part, even with a signal field.
        trials.push(single_trial(1000.0, SectorStatus::InsufficientData, true));
        trials.push(trial(injections()[20], false));
        let s = summarize(&trials, &[]);
        assert_eq!(
            s.single
                .iter()
                .map(|c| (c.trials, c.analysed, c.periodic_signals))
                .collect::<Vec<_>>(),
            vec![(22, 20, 1), (20, 20, 1), (20, 20, 1)]
        );
        let c = &s.criteria[2];
        assert_eq!((c.numerator, c.denominator), (3, 60));
        assert!(c.pass);
        assert_eq!(c.threshold, "<= 5 %");
        // A fourth one is 6.7 %.
        trials[3] = single_trial(1000.0, ok, true);
        let c = &summarize(&trials, &[]).criteria[2];
        assert_eq!((c.numerator, c.denominator), (4, 60));
        assert!(!c.pass);
        // Periodic trials do not enter this criterion.
        let periodic: Vec<Trial> = injections()[..20]
            .iter()
            .map(|&inj| Trial {
                run: Some(sector_run(SectorStatus::Analysed, true)),
                ..trial(inj, true)
            })
            .collect();
        let c = &summarize(&periodic, &[]).criteria[2];
        assert_eq!((c.numerator, c.denominator), (0, 0));
    }

    /// A recovered (or missed) periodic trial whose signal is flagged or not.
    fn periodic_trial(index: usize, recovered: bool, flagged: bool) -> Trial {
        let inj = injections()
            .into_iter()
            .filter(|i| matches!(i, Injection::Periodic { .. }))
            .nth(index % 20)
            .unwrap();
        let mut t = trial(inj, recovered);
        let mut run = sector_run(SectorStatus::Analysed, true);
        run.signal.as_mut().unwrap().likely_eclipsing_binary = flagged;
        t.run = Some(run);
        t
    }

    #[test]
    fn flagged_recovered_criterion_counts_and_boundary() {
        let flagged_idx = |k: usize, n: usize| -> InjectSummary {
            let mut trials: Vec<Trial> = (0..n).map(|i| periodic_trial(i, true, i < k)).collect();
            // Unrecovered flagged trials and single dips do not count.
            trials.push(periodic_trial(0, false, true));
            trials.push(single_trial(5000.0, SectorStatus::Analysed, true));
            summarize(&trials, &[])
        };
        let s = flagged_idx(5, 100);
        assert_eq!(
            (s.periodic_recovered, s.periodic_recovered_flagged_binary),
            (100, 5)
        );
        let c = &s.criteria[3];
        assert_eq!((c.numerator, c.denominator), (5, 100));
        assert!(c.pass, "{c:?}");
        let s = flagged_idx(6, 100);
        assert_eq!(s.periodic_recovered_flagged_binary, 6);
        assert!(!s.criteria[3].pass);
        // 1 of 20 is exactly 5 %; 1 of 19 is above.
        assert!(flagged_idx(1, 20).criteria[3].pass);
        assert!(!flagged_idx(1, 19).criteria[3].pass);
        // Nothing recovered: not met.
        let s = summarize(&[periodic_trial(0, false, false)], &[]);
        assert_eq!(s.periodic_recovered, 0);
        assert!(!s.criteria[3].pass);
    }

    #[test]
    fn criteria_thresholds() {
        let p = |rec: usize, n: usize| percent_criterion("x", rec, n, 90).pass;
        assert!(p(9, 10));
        assert!(!p(8, 10));
        assert!(p(108, 120));
        assert!(!p(107, 120));
        assert!(!p(0, 0));
        let s = |rec: usize, n: usize| percent_criterion("x", rec, n, 80).pass;
        assert!(s(32, 40));
        assert!(!s(31, 40));
        let m = |k: usize, n: usize| max_percent_criterion("x", k, n, 5).pass;
        assert!(m(0, 1));
        assert!(m(3, 60));
        assert!(!m(4, 60));
        assert!(m(5, 100));
        assert!(!m(6, 100));
        assert!(!m(0, 0));
        // Dips on the unmodified sectors are no longer a criterion.
        let clean: Vec<CleanStar> = (0..20).map(|_| clean_star(3)).collect();
        let s = summarize(&[], &clean);
        assert_eq!(s.clean.dips, 60);
        assert!(s.criteria.iter().all(|c| !c.name.contains("unmodified")));
    }

    #[test]
    fn run_sector_matches_analyze() {
        let p = Params::default();
        let report = analyze(&[FIXTURE], &p).unwrap();
        let raw = fits::read_sector(FIXTURE).unwrap();
        let (run, lc) = run_sector(&raw, &p);
        assert!(lc.is_some());
        let s = &report.sectors[0];
        assert_eq!(run.sector_status, s.status);
        assert_eq!(run.n_points, s.n_points);
        assert_eq!(run.baseline_days, s.baseline_days);
        assert_eq!(
            run.signal.map(|s| s.signal),
            report.periodic.first().cloned()
        );
        assert_eq!(run.dips, report.dips);
        assert_eq!(run.variable, report.variables.first().cloned());
    }
}
