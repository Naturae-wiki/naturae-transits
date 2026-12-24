//! Planets, binaries, inject campaigns and their report.
//!
//! `validate planets|binaries` reads a target list (one star and one sector
//! per row), makes sure the 2-minute file of that sector is under `--dir`,
//! analyses each star with the run's parameters (`Params::default()`
//! unless `--params` names a file; recorded as `params` in every output)
//! and classifies the engine's
//! periodic signal against the catalogue period. `validate field` analyses
//! the first bright stars without a TOI of a sector, with no filter on the
//! engine's result, and writes the quiet stars among them; `validate quiet`
//! built the earlier quiet list; `validate inject` measures injection and
//! recovery on a quiet list (sub-modules). Every run is a measurement: it
//! completes whatever the counts are.
//!
//! The thresholds are those fixed before the held-out validation of engine
//! 0.4 (design note `docs/superpowers/specs/2026-12-09-engine-0.4-binaries-and-variables-design.md`,
//! section "Criteri"): the 0.3 criteria, plus planets labelled variable
//! instead of recovered, and binaries counted as identified non-planets
//! (flagged signal or periodic-variable label at the catalogue period or
//! half of it).

mod field;
mod inject;
mod listing;
mod quiet;

pub use field::field;
pub use inject::inject;
pub use quiet::quiet;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use rayon::prelude::*;
use serde::Serialize;
use transit_core::analyze::analyze;
use transit_core::{
    ALGORITHM, Flag, Params, PeriodicSignal, PeriodicVariable, SectorStatus, bls, fits, prepare,
};

/// Largest relative period difference that counts as a match.
pub const PERIOD_TOL: f64 = 0.01;
/// Pass: at least this many planets recovered at the catalogue period.
pub const PLANETS_RECOVERED_MIN: usize = 85;
/// Pass: recovered planets flagged as likely binaries are at most this
/// percentage of the recovered ones (`flagged * 100 <= 10 * recovered`).
pub const RECOVERED_FLAGGED_MAX_PERCENT: usize = 10;
/// Pass: planets with a periodic-variable label instead of a recovered
/// signal, at most this many per 100 listed planets and at most this many
/// in all ([`variable_share_ok`]; engine 0.4 note).
pub const PLANETS_VARIABLE_MAX_PER_100: usize = 3;
/// Pass: at least this many binaries identified as non-planets at the
/// catalogue period ([`identify_non_planet`]; engine 0.4 note).
pub const BINARIES_IDENTIFIED_MIN: usize = 40;

/// One row of `planets.csv`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PlanetTarget {
    pub tic: u64,
    pub sector: u16,
    pub period_days: f64,
    pub depth_ppm: f64,
    pub tmag: f64,
}

/// One row of `binaries.csv`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BinaryTarget {
    pub tic: u64,
    pub sector: u16,
    pub period_days: f64,
}

/// Data rows of a target list: `#` comment lines and blank lines are
/// skipped, the first other line must be `header`, every row has as many
/// fields as the header. Returns `(line number, fields)`.
fn csv_rows<'a>(text: &'a str, header: &[&str]) -> Result<Vec<(usize, Vec<&'a str>)>> {
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
    let Some((n, first)) = lines.next() else {
        bail!("no header line");
    };
    let got: Vec<&str> = first.split(',').map(str::trim).collect();
    if got != header {
        bail!(
            "line {n}: header is {first:?}, expected {:?}",
            header.join(",")
        );
    }
    lines
        .map(|(n, l)| {
            let fields: Vec<&str> = l.split(',').map(str::trim).collect();
            if fields.len() == header.len() {
                Ok((n, fields))
            } else {
                Err(anyhow!(
                    "line {n}: {} fields, expected {}",
                    fields.len(),
                    header.len()
                ))
            }
        })
        .collect()
}

fn parse_field<T: std::str::FromStr>(n: usize, name: &str, value: &str) -> Result<T>
where
    T::Err: std::error::Error + Send + Sync + 'static,
{
    value
        .parse()
        .with_context(|| format!("line {n}: {name} {value:?}"))
}

fn positive_period(n: usize, value: &str) -> Result<f64> {
    let p: f64 = parse_field(n, "period_days", value)?;
    if p > 0.0 && p.is_finite() {
        Ok(p)
    } else {
        bail!("line {n}: period_days must be positive, got {value}")
    }
}

/// Parses `tic,sector,period_days,depth_ppm,tmag`.
pub fn parse_planets(text: &str) -> Result<Vec<PlanetTarget>> {
    csv_rows(text, &["tic", "sector", "period_days", "depth_ppm", "tmag"])?
        .into_iter()
        .map(|(n, f)| {
            Ok(PlanetTarget {
                tic: parse_field(n, "tic", f[0])?,
                sector: parse_field(n, "sector", f[1])?,
                period_days: positive_period(n, f[2])?,
                depth_ppm: parse_field(n, "depth_ppm", f[3])?,
                tmag: parse_field(n, "tmag", f[4])?,
            })
        })
        .collect()
}

/// Parses `tic,sector,period_days`.
pub fn parse_binaries(text: &str) -> Result<Vec<BinaryTarget>> {
    csv_rows(text, &["tic", "sector", "period_days"])?
        .into_iter()
        .map(|(n, f)| {
            Ok(BinaryTarget {
                tic: parse_field(n, "tic", f[0])?,
                sector: parse_field(n, "sector", f[1])?,
                period_days: positive_period(n, f[2])?,
            })
        })
        .collect()
}

/// True when `period` is within [`PERIOD_TOL`] of `reference`, relative to
/// `reference`.
pub fn period_matches(period: f64, reference: f64) -> bool {
    ((period - reference) / reference).abs() <= PERIOD_TOL
}

/// Outcome for one known planet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanetClass {
    /// Signal within 1 % of the catalogue period.
    Recovered,
    /// Signal within 1 % of half the catalogue period.
    RecoveredHalf,
    /// Signal within 1 % of twice the catalogue period.
    RecoveredDouble,
    /// Signal at any other period.
    OtherPeriod,
    /// No periodic signal in the sector.
    NoSignal,
    /// The file could not be fetched or read.
    Failed,
}

/// Classifies the engine's periodic signal (if any) against `period_days`.
pub fn classify_planet(period_days: f64, signal: Option<&PeriodicSignal>) -> PlanetClass {
    let Some(s) = signal else {
        return PlanetClass::NoSignal;
    };
    if period_matches(s.period_days, period_days) {
        PlanetClass::Recovered
    } else if period_matches(s.period_days, period_days / 2.0) {
        PlanetClass::RecoveredHalf
    } else if period_matches(s.period_days, period_days * 2.0) {
        PlanetClass::RecoveredDouble
    } else {
        PlanetClass::OtherPeriod
    }
}

/// Outcome for one known eclipsing binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BinaryClass {
    /// Signal at the period or half of it, and `likely_eclipsing_binary()`.
    Recognised,
    /// Signal at the period or half of it, not flagged.
    MatchedNotFlagged,
    /// Signal at another period, flagged.
    OtherPeriodFlagged,
    /// Signal at another period, not flagged.
    OtherPeriodNotFlagged,
    /// No periodic signal in the sector.
    NoSignal,
    /// The file could not be fetched or read.
    Failed,
}

/// Which catalogue period a binary's signal matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BinaryMatch {
    Period,
    Half,
}

/// Classifies the engine's periodic signal (if any) against a binary's
/// catalogue period; also says whether the period or half of it matched.
pub fn classify_binary(
    period_days: f64,
    signal: Option<&PeriodicSignal>,
) -> (BinaryClass, Option<BinaryMatch>) {
    let Some(s) = signal else {
        return (BinaryClass::NoSignal, None);
    };
    let matched = if period_matches(s.period_days, period_days) {
        Some(BinaryMatch::Period)
    } else if period_matches(s.period_days, period_days / 2.0) {
        Some(BinaryMatch::Half)
    } else {
        None
    };
    let flagged = s.likely_eclipsing_binary();
    let class = match (matched.is_some(), flagged) {
        (true, true) => BinaryClass::Recognised,
        (true, false) => BinaryClass::MatchedNotFlagged,
        (false, true) => BinaryClass::OtherPeriodFlagged,
        (false, false) => BinaryClass::OtherPeriodNotFlagged,
    };
    (class, matched)
}

/// How a binary was identified as a non-planet at the catalogue period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NonPlanetBy {
    /// A periodic signal flagged as a likely eclipsing binary.
    FlaggedSignal,
    /// A periodic-variable label.
    VariableLabel,
}

/// The second classification of a binary: "identified as a non-planet at
/// the catalogue period" when the engine reports, at the catalogue period
/// or half of it (within [`PERIOD_TOL`]), a periodic signal flagged as a
/// likely eclipsing binary or a periodic-variable label. The engine gives a
/// sector at most one of the two.
pub fn identify_non_planet(
    period_days: f64,
    signal: Option<&PeriodicSignal>,
    variable: Option<&PeriodicVariable>,
) -> Option<NonPlanetBy> {
    let at = |p: f64| period_matches(p, period_days) || period_matches(p, period_days / 2.0);
    if signal.is_some_and(|s| s.likely_eclipsing_binary() && at(s.period_days)) {
        Some(NonPlanetBy::FlaggedSignal)
    } else if variable.is_some_and(|v| at(v.period_days)) {
        Some(NonPlanetBy::VariableLabel)
    } else {
        None
    }
}

/// The engine's periodic signal with the verdict of its flags.
#[derive(Debug, Clone, Serialize)]
pub struct SignalOut {
    #[serde(flatten)]
    pub signal: PeriodicSignal,
    pub likely_eclipsing_binary: bool,
}

/// Best box of the white search (`bls::search`), for sectors without a
/// reported signal: below `periodic_snr_min`, or rejected by the
/// noise-aware threshold or the two-event rule.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct WeakPeak {
    pub period_days: f64,
    pub duration_days: f64,
    pub depth: f64,
    /// White snr of the box (not divided by the noise factor).
    pub snr_white: f64,
}

/// What the engine made of one star's listed sector.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Outcome {
    /// Download or read failure; nothing else is set then.
    pub error: Option<String>,
    pub sector_status: Option<SectorStatus>,
    pub n_points: Option<usize>,
    pub baseline_days: Option<f64>,
    /// Sector noise factor (F of a 2-hour box).
    pub noise_factor: Option<f64>,
    pub signal: Option<SignalOut>,
    /// Periodic-variable label of the sector, if any.
    pub variable: Option<PeriodicVariable>,
    /// Only when there is no periodic signal: the best box below threshold.
    pub weak_peak: Option<WeakPeak>,
    pub n_dips: usize,
    /// Wall time of `analyze` for this star (one thread).
    pub analysis_seconds: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanetEntry {
    #[serde(flatten)]
    pub target: PlanetTarget,
    #[serde(flatten)]
    pub outcome: Outcome,
    pub classification: PlanetClass,
}

#[derive(Debug, Clone, Serialize)]
pub struct BinaryEntry {
    #[serde(flatten)]
    pub target: BinaryTarget,
    #[serde(flatten)]
    pub outcome: Outcome,
    pub classification: BinaryClass,
    pub matched: Option<BinaryMatch>,
    /// Identified as a non-planet at the catalogue period, and how
    /// ([`identify_non_planet`]); `None` when not.
    pub non_planet_at_period: Option<NonPlanetBy>,
}

/// A pass criterion with its measured value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Criterion {
    pub name: String,
    pub value: usize,
    pub threshold: String,
    pub pass: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanetSummary {
    pub stars: usize,
    pub counts: BTreeMap<PlanetClass, usize>,
    pub recovered_flagged_eclipsing_binary: usize,
    /// Planets not recovered whose sector carries a periodic-variable label.
    pub planets_labelled_variable: usize,
    /// How often each flag fired on recovered planets.
    pub flags_on_recovered: BTreeMap<String, usize>,
    pub criteria: Vec<Criterion>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BinarySummary {
    pub stars: usize,
    pub counts: BTreeMap<BinaryClass, usize>,
    /// Information only (the criterion up to engine 0.3): a signal at the
    /// catalogue period or half of it with a likely-binary flag.
    pub recognised: usize,
    pub recognised_at_period: usize,
    pub recognised_at_half: usize,
    /// The criterion's count (engine 0.4): identified as a non-planet at
    /// the catalogue period ([`identify_non_planet`]).
    pub identified_non_planet: usize,
    /// Of those, through a periodic-variable label.
    pub identified_non_planet_by_variable: usize,
    /// Information (engine 0.5): identified through a flagged signal that
    /// would carry no binary flag without the `secondary_anywhere` rule
    /// ([`still_flagged_without`]).
    pub identified_only_by_secondary_anywhere: usize,
    /// The same for the `phase_locked` rule.
    pub identified_only_by_phase_locked: usize,
    /// The same without both 0.5 rules together.
    pub identified_only_by_0_5_rules: usize,
    pub criteria: Vec<Criterion>,
}

fn flag_name(f: Flag) -> String {
    format!("{f:?}")
}

/// Whether `s` would still carry a likely-binary flag with the 0.5 rules
/// named here taken away: `SecondaryEclipse` stays when the half-phase
/// check alone raises it (`secondary_snr > secondary_snr_max`) or the
/// `secondary_anywhere` rule is kept; `PhaseLocked` stays when its rule is
/// kept; the other binary flags always stay.
pub fn still_flagged_without(
    s: &PeriodicSignal,
    p: &Params,
    without_anywhere: bool,
    without_locked: bool,
) -> bool {
    s.flags.iter().any(|f| match f {
        Flag::OddEvenMismatch | Flag::VShaped | Flag::TooDeep => true,
        Flag::SecondaryEclipse => !without_anywhere || s.secondary_snr > p.secondary_snr_max,
        Flag::PhaseLocked => !without_locked,
        Flag::NearGaps | Flag::FewTransits => false,
    })
}

/// `flagged <= 10 %` of `recovered`, in integers.
pub fn flagged_share_ok(flagged: usize, recovered: usize) -> bool {
    flagged * 100 <= RECOVERED_FLAGGED_MAX_PERCENT * recovered
}

/// Planets labelled variable instead of recovered: at most
/// [`PLANETS_VARIABLE_MAX_PER_100`] per 100 listed planets and at most that
/// many in all. The note fixes "3 of 100" on a list of 100; for other list
/// sizes both readings must hold (the stricter one).
pub fn variable_share_ok(labelled: usize, planets: usize) -> bool {
    labelled <= PLANETS_VARIABLE_MAX_PER_100
        && labelled * 100 <= PLANETS_VARIABLE_MAX_PER_100 * planets
}

/// Counts and pass criteria of a planet run.
pub fn summarize_planets(entries: &[PlanetEntry]) -> PlanetSummary {
    let mut counts = BTreeMap::new();
    let mut flags_on_recovered = BTreeMap::new();
    let mut flagged = 0usize;
    let mut labelled = 0usize;
    for e in entries {
        *counts.entry(e.classification).or_insert(0) += 1;
        if e.classification != PlanetClass::Recovered && e.outcome.variable.is_some() {
            labelled += 1;
        }
        if e.classification != PlanetClass::Recovered {
            continue;
        }
        if let Some(s) = &e.outcome.signal {
            if s.likely_eclipsing_binary {
                flagged += 1;
            }
            for &f in &s.signal.flags {
                *flags_on_recovered.entry(flag_name(f)).or_insert(0) += 1;
            }
        }
    }
    let recovered = counts.get(&PlanetClass::Recovered).copied().unwrap_or(0);
    PlanetSummary {
        stars: entries.len(),
        counts,
        recovered_flagged_eclipsing_binary: flagged,
        planets_labelled_variable: labelled,
        flags_on_recovered,
        criteria: vec![
            Criterion {
                name: "planets recovered at the catalogue period".into(),
                value: recovered,
                threshold: format!(">= {PLANETS_RECOVERED_MIN}"),
                pass: recovered >= PLANETS_RECOVERED_MIN,
            },
            Criterion {
                name: "recovered planets flagged as likely eclipsing binaries".into(),
                value: flagged,
                threshold: format!(
                    "<= {RECOVERED_FLAGGED_MAX_PERCENT} % of the {recovered} recovered"
                ),
                pass: flagged_share_ok(flagged, recovered),
            },
            Criterion {
                name: "planets labelled periodic variable instead of recovered".into(),
                value: labelled,
                threshold: format!(
                    "<= {PLANETS_VARIABLE_MAX_PER_100} per 100 of the {} listed, and <= {PLANETS_VARIABLE_MAX_PER_100}",
                    entries.len()
                ),
                pass: variable_share_ok(labelled, entries.len()),
            },
        ],
    }
}

/// Counts and pass criterion of a binary run. The criterion counts the
/// binaries identified as non-planets at the catalogue period (a flagged
/// signal or a periodic-variable label); the old "recognised" count is
/// kept as information, and so are the binaries identified only through
/// the 0.5 rules (`p` gives `secondary_snr_max`).
pub fn summarize_binaries(entries: &[BinaryEntry], p: &Params) -> BinarySummary {
    let mut counts = BTreeMap::new();
    let (mut at_period, mut at_half) = (0usize, 0usize);
    let (mut identified, mut by_variable) = (0usize, 0usize);
    let (mut only_anywhere, mut only_locked, mut only_new) = (0usize, 0usize, 0usize);
    for e in entries {
        *counts.entry(e.classification).or_insert(0) += 1;
        match e.non_planet_at_period {
            Some(NonPlanetBy::FlaggedSignal) => {
                identified += 1;
                if let Some(s) = &e.outcome.signal {
                    let s = &s.signal;
                    only_anywhere += usize::from(!still_flagged_without(s, p, true, false));
                    only_locked += usize::from(!still_flagged_without(s, p, false, true));
                    only_new += usize::from(!still_flagged_without(s, p, true, true));
                }
            }
            Some(NonPlanetBy::VariableLabel) => {
                identified += 1;
                by_variable += 1;
            }
            None => {}
        }
        if e.classification == BinaryClass::Recognised {
            match e.matched {
                Some(BinaryMatch::Period) => at_period += 1,
                Some(BinaryMatch::Half) => at_half += 1,
                None => {}
            }
        }
    }
    let recognised = counts.get(&BinaryClass::Recognised).copied().unwrap_or(0);
    BinarySummary {
        stars: entries.len(),
        counts,
        recognised,
        recognised_at_period: at_period,
        recognised_at_half: at_half,
        identified_non_planet: identified,
        identified_non_planet_by_variable: by_variable,
        identified_only_by_secondary_anywhere: only_anywhere,
        identified_only_by_phase_locked: only_locked,
        identified_only_by_0_5_rules: only_new,
        criteria: vec![Criterion {
            name: "binaries identified as non-planets at the catalogue period or half of it \
                   (flagged signal or periodic-variable label)"
                .into(),
            value: identified,
            threshold: format!(">= {BINARIES_IDENTIFIED_MIN}"),
            pass: identified >= BINARIES_IDENTIFIED_MIN,
        }],
    }
}

/// Wall times of a run.
#[derive(Debug, Clone, Copy, Serialize)]
struct Timing {
    jobs: usize,
    /// Fetching missing files, sequential.
    download_wall_seconds: f64,
    /// The parallel analysis phase (includes the weak-peak searches).
    analysis_wall_seconds: f64,
    /// Mean of the per-star `analysis_seconds` (one thread each).
    mean_star_analysis_seconds: f64,
}

/// The whole result file.
#[derive(Debug, Serialize)]
struct RunOutput<S, E> {
    algorithm: &'static str,
    params: Params,
    targets: String,
    timing: Timing,
    summary: S,
    stars: Vec<E>,
}

/// Path of the listed sector's 2-minute file under `<dir>/<tic>/`, fetched
/// from the bucket when missing. Only names that are valid light-curve
/// names of this star and sector are used; a kept file that reads as
/// another star or sector is an error for this star.
fn ensure_file(tic: u64, sector: u16, dir: &Path) -> Result<PathBuf> {
    crate::mast::check_task(tic, &[sector])?;
    let star_dir = dir.join(tic.to_string());
    let prefix = crate::mast::sector_prefix(tic, sector)
        .ok_or_else(|| anyhow!("TIC {tic} does not fit the bucket layout"))?;
    if let Ok(entries) = std::fs::read_dir(&star_dir) {
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    crate::mast::valid_light_curve_key(&format!("{prefix}{n}"), tic, sector)
                })
            })
            .collect();
        found.sort();
        if let Some(path) = found.into_iter().next() {
            crate::fetch::check_local_file(&path, tic, sector)?;
            return Ok(path);
        }
    }
    let key = crate::mast::find_light_curve(tic, sector)?
        .ok_or_else(|| anyhow!("no 2-minute file for TIC {tic} in sector {sector}"))?;
    crate::mast::download(&key, tic, sector, &star_dir)
}

/// Analyses one file and fills an [`Outcome`] for `sector`.
fn analyse_one(path: &Path, sector: u16, p: &Params) -> Outcome {
    let start = Instant::now();
    let result =
        crate::fetch::read_regular_file(path, crate::mast::MAX_FILE_BYTES).and_then(|bytes| {
            let report = analyze(&[&bytes], p).map_err(|e| anyhow!("{}: {e}", path.display()))?;
            Ok((bytes, report))
        });
    let analysis_seconds = start.elapsed().as_secs_f64();
    let (bytes, report) = match result {
        Ok(r) => r,
        Err(e) => {
            return Outcome {
                error: Some(format!("{e:#}")),
                analysis_seconds,
                ..Outcome::default()
            };
        }
    };
    let summary = report.sectors.iter().find(|s| s.sector == sector);
    let Some(summary) = summary else {
        return Outcome {
            error: Some(format!("file holds no sector {sector}")),
            analysis_seconds,
            ..Outcome::default()
        };
    };
    let signal = report
        .periodic
        .iter()
        .find(|s| s.sector == sector)
        .map(|s| SignalOut {
            likely_eclipsing_binary: s.likely_eclipsing_binary(),
            signal: s.clone(),
        });
    let weak_peak = if signal.is_none() && summary.status == SectorStatus::Analysed {
        weak_peak(&bytes, p)
    } else {
        None
    };
    Outcome {
        error: None,
        sector_status: Some(summary.status.clone()),
        n_points: Some(summary.n_points),
        baseline_days: Some(summary.baseline_days),
        noise_factor: Some(summary.noise_factor),
        signal,
        variable: report
            .variables
            .iter()
            .find(|v| v.sector == sector)
            .cloned(),
        weak_peak,
        n_dips: report.dips.iter().filter(|d| d.sector == sector).count(),
        analysis_seconds,
    }
}

/// The best box of a sector, for stars without a reported signal.
fn weak_peak(bytes: &[u8], p: &Params) -> Option<WeakPeak> {
    let raw = fits::read_sector(bytes).ok()?;
    let lc = prepare::clean_sector(&raw, p)?;
    bls::search(&lc, p).map(|peak| WeakPeak {
        period_days: peak.period,
        duration_days: peak.duration,
        depth: peak.depth,
        snr_white: peak.snr,
    })
}

/// Fetches missing files (sequentially), then analyses the stars in
/// parallel. The outcome of each star is in list order.
fn run_stars(
    stars: &[(u64, u16)],
    dir: &Path,
    jobs: Option<usize>,
    p: &Params,
) -> Result<(Vec<Outcome>, Timing)> {
    let download_start = Instant::now();
    let files: Vec<Result<PathBuf, String>> = stars
        .iter()
        .map(|&(tic, sector)| {
            let r = ensure_file(tic, sector, dir).map_err(|e| format!("{e:#}"));
            if let Err(e) = &r {
                eprintln!("TIC {tic} sector {sector}: {e}");
            }
            r
        })
        .collect();
    let download_wall = download_start.elapsed().as_secs_f64();

    let jobs = jobs
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2))
        .max(1);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(jobs).build()?;
    let analysis_start = Instant::now();
    let outcomes: Vec<Outcome> = pool.install(|| {
        stars
            .par_iter()
            .zip(files.par_iter())
            .map(|(&(_, sector), file)| match file {
                Ok(path) => analyse_one(path, sector, p),
                Err(e) => Outcome {
                    error: Some(e.clone()),
                    ..Outcome::default()
                },
            })
            .collect()
    });
    let analysis_wall = analysis_start.elapsed().as_secs_f64();
    let star_seconds: f64 = outcomes.iter().map(|o| o.analysis_seconds).sum();
    let timing = Timing {
        jobs,
        download_wall_seconds: download_wall,
        analysis_wall_seconds: analysis_wall,
        mean_star_analysis_seconds: star_seconds / outcomes.len().max(1) as f64,
    };
    println!(
        "downloads {download_wall:.1} s; analysis {analysis_wall:.1} s wall with {jobs} jobs, {:.2} s per star",
        timing.mean_star_analysis_seconds
    );
    Ok((outcomes, timing))
}

fn write_output<T: Serialize>(out: &Path, output: &T) -> Result<()> {
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(output)?;
    std::fs::write(out, json + "\n").with_context(|| format!("writing {}", out.display()))
}

fn print_criteria(criteria: &[Criterion]) {
    for c in criteria {
        let verdict = if c.pass { "PASS" } else { "MISSED" };
        println!("{}: {} (need {}) {verdict}", c.name, c.value, c.threshold);
    }
}

/// How the run's parameters are described on the console.
fn params_note(p: &Params) -> &'static str {
    if *p == Params::default() {
        "default parameters"
    } else {
        "NON-DEFAULT parameters (see `params` in the output)"
    }
}

fn read_targets(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
}

/// `validate planets`.
pub fn planets(
    targets: &Path,
    dir: &Path,
    out: &Path,
    jobs: Option<usize>,
    p: &Params,
) -> Result<()> {
    let list = parse_planets(&read_targets(targets)?)
        .with_context(|| format!("parsing {}", targets.display()))?;
    let stars: Vec<(u64, u16)> = list.iter().map(|t| (t.tic, t.sector)).collect();
    let (outcomes, timing) = run_stars(&stars, dir, jobs, p)?;
    let entries: Vec<PlanetEntry> = list
        .iter()
        .zip(outcomes)
        .map(|(t, outcome)| {
            let classification = if outcome.error.is_some() {
                PlanetClass::Failed
            } else {
                classify_planet(t.period_days, outcome.signal.as_ref().map(|s| &s.signal))
            };
            PlanetEntry {
                target: *t,
                outcome,
                classification,
            }
        })
        .collect();
    let summary = summarize_planets(&entries);
    println!("{ALGORITHM}, {}, {} stars", params_note(p), summary.stars);
    for (class, n) in &summary.counts {
        println!("{class:?}: {n}");
    }
    println!(
        "flags on recovered planets: {:?}",
        summary.flags_on_recovered
    );
    print_criteria(&summary.criteria);
    let output = RunOutput {
        algorithm: ALGORITHM,
        params: p.clone(),
        targets: targets.display().to_string(),
        timing,
        summary,
        stars: entries,
    };
    write_output(out, &output)
}

/// `validate binaries`.
pub fn binaries(
    targets: &Path,
    dir: &Path,
    out: &Path,
    jobs: Option<usize>,
    p: &Params,
) -> Result<()> {
    let list = parse_binaries(&read_targets(targets)?)
        .with_context(|| format!("parsing {}", targets.display()))?;
    let stars: Vec<(u64, u16)> = list.iter().map(|t| (t.tic, t.sector)).collect();
    let (outcomes, timing) = run_stars(&stars, dir, jobs, p)?;
    let entries: Vec<BinaryEntry> = list
        .iter()
        .zip(outcomes)
        .map(|(t, outcome)| {
            let signal = outcome.signal.as_ref().map(|s| &s.signal);
            let (classification, matched) = if outcome.error.is_some() {
                (BinaryClass::Failed, None)
            } else {
                classify_binary(t.period_days, signal)
            };
            let non_planet_at_period =
                identify_non_planet(t.period_days, signal, outcome.variable.as_ref());
            BinaryEntry {
                target: *t,
                outcome,
                classification,
                matched,
                non_planet_at_period,
            }
        })
        .collect();
    let summary = summarize_binaries(&entries, p);
    println!("{ALGORITHM}, {}, {} stars", params_note(p), summary.stars);
    for (class, n) in &summary.counts {
        println!("{class:?}: {n}");
    }
    println!(
        "recognised (flagged signal at the period, information): {}, at the period {}, at half the period {}",
        summary.recognised, summary.recognised_at_period, summary.recognised_at_half
    );
    println!(
        "identified as a non-planet at the catalogue period: {}, of them by the variable label: {}",
        summary.identified_non_planet, summary.identified_non_planet_by_variable
    );
    println!(
        "identified only through the 0.5 rules (information): secondary anywhere {}, phase locked {}, either or both {}",
        summary.identified_only_by_secondary_anywhere,
        summary.identified_only_by_phase_locked,
        summary.identified_only_by_0_5_rules
    );
    print_criteria(&summary.criteria);
    let output = RunOutput {
        algorithm: ALGORITHM,
        params: p.clone(),
        targets: targets.display().to_string(),
        timing,
        summary,
        stars: entries,
    };
    write_output(out, &output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(period_days: f64, flags: Vec<Flag>) -> PeriodicSignal {
        PeriodicSignal {
            sector: 1,
            period_days,
            t0_btjd: 1330.0,
            duration_days: 0.1,
            depth: 0.01,
            depth_err: 0.001,
            snr: 20.0,
            snr_white: 20.0,
            noise_factor: 1.0,
            vetting_noise_factor: 1.0,
            sde: 10.0,
            n_transits: 5,
            odd_depth: 0.01,
            even_depth: 0.01,
            odd_even_sigma: 0.5,
            secondary_depth: 0.0,
            secondary_snr: 0.0,
            shape_ratio: 1.0,
            gap_fraction: 0.1,
            max_event_depth: 0.0,
            secondary_anywhere_snr: None,
            secondary_anywhere_phase: None,
            phase_locked_corr: None,
            phase_locked_amplitude: None,
            flags,
            joint_sectors: Vec::new(),
        }
    }

    fn outcome(sig: Option<PeriodicSignal>) -> Outcome {
        Outcome {
            signal: sig.map(|s| SignalOut {
                likely_eclipsing_binary: s.likely_eclipsing_binary(),
                signal: s,
            }),
            ..Outcome::default()
        }
    }

    #[test]
    fn parses_planet_list_with_comments() {
        let text = "# how the list was built\n# second line\n\
                    tic,sector,period_days,depth_ppm,tmag\n\
                    1003831,8,1.6511456,3205.5671437,10.6701\n\n\
                    1129033, 4, 1.3600283, 19427.69, 9.62713\n";
        let list = parse_planets(text).unwrap();
        assert_eq!(
            list,
            vec![
                PlanetTarget {
                    tic: 1003831,
                    sector: 8,
                    period_days: 1.6511456,
                    depth_ppm: 3205.5671437,
                    tmag: 10.6701,
                },
                PlanetTarget {
                    tic: 1129033,
                    sector: 4,
                    period_days: 1.3600283,
                    depth_ppm: 19427.69,
                    tmag: 9.62713,
                },
            ]
        );
    }

    #[test]
    fn parses_binary_list() {
        let text = "tic,sector,period_days\n1234,12,2.5\n";
        assert_eq!(
            parse_binaries(text).unwrap(),
            vec![BinaryTarget {
                tic: 1234,
                sector: 12,
                period_days: 2.5,
            }]
        );
    }

    #[test]
    fn bad_lists_are_errors() {
        assert!(parse_binaries("").is_err());
        assert!(parse_binaries("# only a comment\n").is_err());
        assert!(parse_binaries("tic,sector\n1,2\n").is_err());
        let err = parse_binaries("tic,sector,period_days\n1,2\n").unwrap_err();
        assert!(format!("{err:#}").contains("line 2"), "{err:#}");
        assert!(parse_binaries("tic,sector,period_days\n1,x,3\n").is_err());
        assert!(parse_binaries("tic,sector,period_days\n1,2,0\n").is_err());
        assert!(parse_binaries("tic,sector,period_days\n1,2,-1\n").is_err());
        assert!(parse_planets("tic,sector,period_days,depth_ppm,tmag\n1,2,3,4\n").is_err());
    }

    #[test]
    fn period_tolerance_is_one_percent_inclusive() {
        assert!(period_matches(5.05, 5.0));
        assert!(period_matches(4.95, 5.0));
        assert!(!period_matches(5.06, 5.0));
        assert!(!period_matches(4.94, 5.0));
    }

    #[test]
    fn planet_classes() {
        let c = |p: f64| classify_planet(4.0, Some(&signal(p, vec![])));
        assert_eq!(c(4.03), PlanetClass::Recovered);
        assert_eq!(c(2.01), PlanetClass::RecoveredHalf);
        assert_eq!(c(7.95), PlanetClass::RecoveredDouble);
        assert_eq!(c(4.1), PlanetClass::OtherPeriod);
        assert_eq!(c(1.333), PlanetClass::OtherPeriod);
        assert_eq!(classify_planet(4.0, None), PlanetClass::NoSignal);
    }

    #[test]
    fn binary_classes() {
        let flagged = vec![Flag::SecondaryEclipse];
        let not_flagged = vec![Flag::FewTransits, Flag::NearGaps];
        let c = |p: f64, f: &Vec<Flag>| classify_binary(3.0, Some(&signal(p, f.clone())));
        assert_eq!(
            c(3.01, &flagged),
            (BinaryClass::Recognised, Some(BinaryMatch::Period))
        );
        assert_eq!(
            c(1.5, &flagged),
            (BinaryClass::Recognised, Some(BinaryMatch::Half))
        );
        assert_eq!(
            c(1.5, &not_flagged),
            (BinaryClass::MatchedNotFlagged, Some(BinaryMatch::Half))
        );
        assert_eq!(c(6.0, &flagged), (BinaryClass::OtherPeriodFlagged, None));
        assert_eq!(
            c(0.9, &not_flagged),
            (BinaryClass::OtherPeriodNotFlagged, None)
        );
        assert_eq!(classify_binary(3.0, None), (BinaryClass::NoSignal, None));
    }

    fn planet(classification: PlanetClass, sig: Option<PeriodicSignal>) -> PlanetEntry {
        PlanetEntry {
            target: PlanetTarget {
                tic: 1,
                sector: 1,
                period_days: 3.0,
                depth_ppm: 2000.0,
                tmag: 10.0,
            },
            outcome: outcome(sig),
            classification,
        }
    }

    #[test]
    fn planet_summary_counts_flags_on_recovered_only() {
        let entries = vec![
            planet(
                PlanetClass::Recovered,
                Some(signal(3.0, vec![Flag::OddEvenMismatch, Flag::NearGaps])),
            ),
            planet(PlanetClass::Recovered, Some(signal(3.0, vec![]))),
            planet(
                PlanetClass::Recovered,
                Some(signal(3.0, vec![Flag::FewTransits])),
            ),
            planet(
                PlanetClass::OtherPeriod,
                Some(signal(5.0, vec![Flag::VShaped])),
            ),
            planet(PlanetClass::NoSignal, None),
            planet(PlanetClass::Failed, None),
        ];
        let s = summarize_planets(&entries);
        assert_eq!(s.stars, 6);
        assert_eq!(s.counts[&PlanetClass::Recovered], 3);
        assert_eq!(s.counts[&PlanetClass::OtherPeriod], 1);
        assert_eq!(s.counts[&PlanetClass::NoSignal], 1);
        assert_eq!(s.counts[&PlanetClass::Failed], 1);
        assert!(!s.counts.contains_key(&PlanetClass::RecoveredHalf));
        assert_eq!(s.recovered_flagged_eclipsing_binary, 1);
        let flags: Vec<(&str, usize)> = s
            .flags_on_recovered
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect();
        assert_eq!(
            flags,
            vec![("FewTransits", 1), ("NearGaps", 1), ("OddEvenMismatch", 1)]
        );
        assert_eq!(s.criteria.len(), 3);
        assert_eq!(s.criteria[0].value, 3);
        assert!(!s.criteria[0].pass);
        assert_eq!(s.criteria[1].value, 1);
        // 1 of 3 recovered is above 10 %.
        assert!(!s.criteria[1].pass);
    }

    #[test]
    fn planet_criteria_thresholds() {
        let recovered = |flags: Vec<Flag>| planet(PlanetClass::Recovered, Some(signal(3.0, flags)));
        let mut entries: Vec<PlanetEntry> = (0..85).map(|_| recovered(vec![])).collect();
        entries.extend((0..15).map(|_| planet(PlanetClass::NoSignal, None)));
        let s = summarize_planets(&entries);
        assert!(s.criteria[0].pass && s.criteria[1].pass);
        assert_eq!(s.criteria[0].threshold, ">= 85");

        entries[84] = planet(PlanetClass::NoSignal, None);
        assert!(!summarize_planets(&entries).criteria[0].pass);

        // 8 of 85 recovered flagged (9.4 %) passes; 9 of 85 (10.6 %) does not.
        let flagged = || recovered(vec![Flag::SecondaryEclipse]);
        let mut entries: Vec<PlanetEntry> = (0..77).map(|_| recovered(vec![])).collect();
        entries.extend((0..8).map(|_| flagged()));
        let s = summarize_planets(&entries);
        assert_eq!((s.criteria[0].value, s.criteria[1].value), (85, 8));
        assert!(s.criteria[1].pass);
        entries[0] = flagged();
        assert!(!summarize_planets(&entries).criteria[1].pass);
        // Flags that do not mark a likely binary do not count.
        let mut entries: Vec<PlanetEntry> = (0..20)
            .map(|_| recovered(vec![Flag::FewTransits]))
            .collect();
        assert!(summarize_planets(&entries).criteria[1].pass);
        entries.truncate(1);
        assert!(summarize_planets(&entries).criteria[1].pass);
    }

    /// Engine 0.4 note: "Pianeti D etichettati 'variabile periodica' invece
    /// che ritrovati: <= 3 su 100".
    #[test]
    fn planets_labelled_variable_instead_of_recovered() {
        let labelled = || {
            let mut e = planet(PlanetClass::NoSignal, None);
            e.outcome.variable = Some(variable(3.0));
            e
        };
        let recovered = || planet(PlanetClass::Recovered, Some(signal(3.0, vec![])));
        let mut entries: Vec<PlanetEntry> = (0..97).map(|_| recovered()).collect();
        entries.extend((0..3).map(|_| labelled()));
        let s = summarize_planets(&entries);
        assert_eq!(s.planets_labelled_variable, 3);
        assert_eq!(s.criteria.len(), 3);
        let c = &s.criteria[2];
        assert!(c.name.contains("variable"), "{}", c.name);
        assert_eq!(c.value, 3);
        assert!(c.pass, "{c:?}");
        entries[0] = labelled();
        let c = summarize_planets(&entries).criteria[2].clone();
        assert_eq!(c.value, 4);
        assert!(!c.pass);
        // A recovered planet never carries a label (the engine gives a
        // sector one or the other), but if it did it would not count.
        let mut both = recovered();
        both.outcome.variable = Some(variable(3.0));
        assert_eq!(summarize_planets(&[both]).planets_labelled_variable, 0);
        // Stricter reading for lists other than 100: at most 3 and at most
        // 3 per 100 listed planets.
        let mut small: Vec<PlanetEntry> = (0..49).map(|_| recovered()).collect();
        small.push(labelled());
        small.push(labelled());
        // 2 in 51 is 3.9 per 100.
        assert!(!summarize_planets(&small).criteria[2].pass);
        small.pop();
        // 1 in 50 is 2 per 100.
        assert!(summarize_planets(&small).criteria[2].pass);
        let mut big: Vec<PlanetEntry> = (0..196).map(|_| recovered()).collect();
        big.extend((0..4).map(|_| labelled()));
        // 4 in 200 is 2 per 100 but more than 3.
        assert!(!summarize_planets(&big).criteria[2].pass);
        assert!(variable_share_ok(0, 0));
        assert!(variable_share_ok(3, 100));
        assert!(!variable_share_ok(1, 0));
    }

    #[test]
    fn flagged_share_is_ten_percent_inclusive() {
        assert!(flagged_share_ok(10, 100));
        assert!(!flagged_share_ok(11, 100));
        assert!(flagged_share_ok(9, 90));
        assert!(!flagged_share_ok(9, 89));
        assert!(flagged_share_ok(0, 0));
        assert!(!flagged_share_ok(1, 0));
        assert!(flagged_share_ok(0, 5));
    }

    fn binary(classification: BinaryClass, matched: Option<BinaryMatch>) -> BinaryEntry {
        BinaryEntry {
            target: BinaryTarget {
                tic: 1,
                sector: 1,
                period_days: 2.0,
            },
            outcome: Outcome::default(),
            classification,
            matched,
            non_planet_at_period: None,
        }
    }

    #[test]
    fn binary_summary() {
        let mut entries: Vec<BinaryEntry> = (0..39)
            .map(|_| binary(BinaryClass::Recognised, Some(BinaryMatch::Period)))
            .collect();
        entries.push(binary(BinaryClass::Recognised, Some(BinaryMatch::Half)));
        entries.push(binary(
            BinaryClass::MatchedNotFlagged,
            Some(BinaryMatch::Period),
        ));
        entries.push(binary(BinaryClass::NoSignal, None));
        let s = summarize_binaries(&entries, &Params::default());
        assert_eq!(s.stars, 42);
        assert_eq!(s.counts[&BinaryClass::Recognised], 40);
        assert_eq!(s.counts[&BinaryClass::MatchedNotFlagged], 1);
        assert_eq!(s.recognised, 40);
        assert_eq!(s.recognised_at_period, 39);
        assert_eq!(s.recognised_at_half, 1);
    }

    /// Engine 0.4 note: the criterion is "identified as a non-planet at the
    /// catalogue period or half of it" (flagged signal or variable label),
    /// at least 40; the old "recognised" count is information only.
    #[test]
    fn binary_criterion_counts_non_planet_identifications() {
        let identified = |by: NonPlanetBy| {
            let mut e = binary(BinaryClass::NoSignal, None);
            e.non_planet_at_period = Some(by);
            e
        };
        // 30 by a flagged signal, 10 by a variable label: 40, passes,
        // although only 30 are "recognised" in the old sense.
        let mut entries: Vec<BinaryEntry> = (0..30)
            .map(|_| {
                let mut e = binary(BinaryClass::Recognised, Some(BinaryMatch::Period));
                e.non_planet_at_period = Some(NonPlanetBy::FlaggedSignal);
                e
            })
            .collect();
        entries.extend((0..10).map(|_| identified(NonPlanetBy::VariableLabel)));
        entries.extend((0..10).map(|_| binary(BinaryClass::MatchedNotFlagged, None)));
        let s = summarize_binaries(&entries, &Params::default());
        assert_eq!(s.stars, 50);
        assert_eq!(s.recognised, 30);
        assert_eq!(s.identified_non_planet, 40);
        assert_eq!(s.identified_non_planet_by_variable, 10);
        assert_eq!(s.criteria.len(), 1);
        let c = &s.criteria[0];
        assert!(c.name.contains("non-planet"), "{}", c.name);
        assert_eq!(c.value, 40);
        assert_eq!(c.threshold, ">= 40");
        assert!(c.pass);
        // 39 is not enough.
        entries[30].non_planet_at_period = None;
        let s = summarize_binaries(&entries, &Params::default());
        assert_eq!(s.criteria[0].value, 39);
        assert!(!s.criteria[0].pass);
        // 40 recognised without the identification field set do not pass:
        // the criterion reads the identification, not the old class.
        let old: Vec<BinaryEntry> = (0..40)
            .map(|_| binary(BinaryClass::Recognised, Some(BinaryMatch::Period)))
            .collect();
        let s = summarize_binaries(&old, &Params::default());
        assert_eq!(s.recognised, 40);
        assert!(!s.criteria[0].pass);
    }

    fn variable(period_days: f64) -> PeriodicVariable {
        PeriodicVariable {
            sector: 1,
            period_days,
            snr_white: 500.0,
            amplitude: 0.01,
            n_events: 20,
        }
    }

    #[test]
    fn non_planet_identification() {
        let flagged = |p: f64| signal(p, vec![Flag::TooDeep]);
        let plain = |p: f64| signal(p, vec![Flag::FewTransits]);
        let id = |s: Option<PeriodicSignal>, v: Option<PeriodicVariable>| {
            identify_non_planet(3.0, s.as_ref(), v.as_ref())
        };
        assert_eq!(
            id(Some(flagged(3.03)), None),
            Some(NonPlanetBy::FlaggedSignal)
        );
        assert_eq!(
            id(Some(flagged(1.485)), None),
            Some(NonPlanetBy::FlaggedSignal)
        );
        assert_eq!(id(Some(flagged(3.031)), None), None);
        assert_eq!(id(Some(flagged(6.0)), None), None);
        // An unflagged signal at the period is not an identification.
        assert_eq!(id(Some(plain(3.0)), None), None);
        assert_eq!(
            id(None, Some(variable(2.97))),
            Some(NonPlanetBy::VariableLabel)
        );
        assert_eq!(
            id(None, Some(variable(1.5))),
            Some(NonPlanetBy::VariableLabel)
        );
        assert_eq!(id(None, Some(variable(1.2))), None);
        assert_eq!(id(None, Some(variable(6.0))), None);
        assert_eq!(id(None, None), None);
        // A signal at another period does not hide a label at the period.
        assert_eq!(
            id(Some(plain(5.0)), Some(variable(3.0))),
            Some(NonPlanetBy::VariableLabel)
        );
    }

    #[test]
    fn phase_locked_is_a_binary_flag() {
        let s = signal(3.0, vec![Flag::PhaseLocked]);
        assert!(s.likely_eclipsing_binary());
        assert_eq!(classify_binary(3.0, Some(&s)).0, BinaryClass::Recognised);
        assert_eq!(
            identify_non_planet(3.0, Some(&s), None),
            Some(NonPlanetBy::FlaggedSignal)
        );
        assert_eq!(
            classify_binary(5.0, Some(&s)).0,
            BinaryClass::OtherPeriodFlagged
        );
        let entries = vec![PlanetEntry {
            target: PlanetTarget {
                tic: 1,
                sector: 1,
                period_days: 3.0,
                depth_ppm: 1000.0,
                tmag: 9.0,
            },
            outcome: outcome(Some(s)),
            classification: PlanetClass::Recovered,
        }];
        let sum = summarize_planets(&entries);
        assert_eq!(sum.recovered_flagged_eclipsing_binary, 1);
        assert_eq!(sum.flags_on_recovered["PhaseLocked"], 1);
    }

    #[test]
    fn binaries_identified_only_by_the_new_rules() {
        let p = Params::default();
        let sig = |flags: Vec<Flag>, secondary_snr: f64| PeriodicSignal {
            secondary_snr,
            secondary_anywhere_snr: Some(9.0),
            ..signal(2.0, flags)
        };
        let cases = [
            // (flags, half-phase secondary_snr, only anywhere, only locked, only new)
            (vec![Flag::SecondaryEclipse], 1.0, true, false, true),
            (vec![Flag::SecondaryEclipse], 6.0, false, false, false),
            (vec![Flag::PhaseLocked], 1.0, false, true, true),
            (
                vec![Flag::SecondaryEclipse, Flag::PhaseLocked],
                1.0,
                false,
                false,
                true,
            ),
            (
                vec![Flag::PhaseLocked, Flag::TooDeep],
                1.0,
                false,
                false,
                false,
            ),
            (
                vec![Flag::SecondaryEclipse, Flag::NearGaps],
                1.0,
                true,
                false,
                true,
            ),
            (vec![Flag::VShaped], 1.0, false, false, false),
        ];
        let mut entries = Vec::new();
        for (flags, sec, any, locked, new) in cases {
            let s = sig(flags, sec);
            assert_eq!(!still_flagged_without(&s, &p, true, false), any, "{s:?}");
            assert_eq!(!still_flagged_without(&s, &p, false, true), locked, "{s:?}");
            assert_eq!(!still_flagged_without(&s, &p, true, true), new, "{s:?}");
            assert!(still_flagged_without(&s, &p, false, false));
            let mut e = binary(BinaryClass::Recognised, Some(BinaryMatch::Period));
            e.outcome = outcome(Some(s));
            e.non_planet_at_period = Some(NonPlanetBy::FlaggedSignal);
            entries.push(e);
        }
        // Not identified: not counted, whatever its flags.
        let mut e = binary(BinaryClass::OtherPeriodFlagged, None);
        e.outcome = outcome(Some(sig(vec![Flag::PhaseLocked], 1.0)));
        entries.push(e);
        let s = summarize_binaries(&entries, &p);
        assert_eq!(s.identified_non_planet, 7);
        assert_eq!(s.identified_only_by_secondary_anywhere, 2);
        assert_eq!(s.identified_only_by_phase_locked, 1);
        assert_eq!(s.identified_only_by_0_5_rules, 4);
    }

    #[test]
    fn binary_summary_counts_the_second_classification() {
        let mut entries = vec![
            binary(BinaryClass::Recognised, Some(BinaryMatch::Period)),
            binary(BinaryClass::NoSignal, None),
            binary(BinaryClass::NoSignal, None),
            binary(BinaryClass::MatchedNotFlagged, Some(BinaryMatch::Half)),
        ];
        entries[0].non_planet_at_period = Some(NonPlanetBy::FlaggedSignal);
        entries[1].non_planet_at_period = Some(NonPlanetBy::VariableLabel);
        let s = summarize_binaries(&entries, &Params::default());
        assert_eq!(s.identified_non_planet, 2);
        assert_eq!(s.identified_non_planet_by_variable, 1);
        // The criterion counts the identifications; "recognised" is 1.
        assert_eq!(s.recognised, 1);
        assert_eq!(s.criteria.len(), 1);
        assert_eq!(s.criteria[0].value, 2);
        let json = serde_json::to_string(&entries[1]).unwrap();
        assert!(
            json.contains("\"non_planet_at_period\":\"variable_label\""),
            "{json}"
        );
    }

    #[test]
    fn records_carry_the_variable_label() {
        let mut e = planet(PlanetClass::NoSignal, None);
        e.outcome.variable = Some(variable(0.714));
        let json = serde_json::to_string(&e).unwrap();
        assert!(
            json.contains("\"variable\":{\"sector\":1,\"period_days\":0.714"),
            "{json}"
        );
        let none = serde_json::to_string(&planet(PlanetClass::NoSignal, None)).unwrap();
        assert!(none.contains("\"variable\":null"), "{none}");
    }

    #[test]
    fn summary_serialises_class_names() {
        let s = summarize_planets(&[planet(PlanetClass::RecoveredHalf, None)]);
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"recovered_half\":1"), "{json}");
    }

    #[test]
    fn planet_record_carries_the_sector_noise_factor() {
        let mut e = planet(PlanetClass::Recovered, None);
        e.outcome.noise_factor = Some(1.75);
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.contains("\"noise_factor\":1.75"), "{json}");
    }
}
