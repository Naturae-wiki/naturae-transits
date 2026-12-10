//! What the screen takes from a finished report: the strongest periodic
//! signal, where its dips fall on the curve of one sector, the single dips
//! of that sector, and the range of periods the search tries.
//!
//! Only a finished report feeds these (plan, D5): nothing here is a
//! partial result of a search under way.

use transit_core::bls::period_grid;
use transit_core::{Flag, Params, PeriodicSignal, Report};

use crate::preview::{Preview, StarCurves};

/// The periodic signal with the highest signal-to-noise ratio.
#[derive(Debug, Clone, PartialEq)]
pub struct Strongest {
    pub sector: u16,
    pub period_days: f64,
    pub t0_btjd: f64,
    pub duration_days: f64,
    /// Relative depth (0.00025 = 0.025 %).
    pub depth: f64,
    pub snr: f64,
    pub n_transits: u32,
    pub flags: Vec<Flag>,
}

impl Strongest {
    /// `None` when the report has no periodic signal.
    pub fn from_report(report: &Report) -> Option<Self> {
        report
            .periodic
            .iter()
            .max_by(|a, b| a.snr.total_cmp(&b.snr))
            .map(Self::of)
    }

    fn of(s: &PeriodicSignal) -> Self {
        Self {
            sector: s.sector,
            period_days: s.period_days,
            t0_btjd: s.t0_btjd,
            duration_days: s.duration_days,
            depth: s.depth,
            snr: s.snr,
            n_transits: s.n_transits,
            flags: s.flags.clone(),
        }
    }
}

/// The words for each flag of a signal, in the order of the flags.
pub fn describe_flags(flags: &[Flag]) -> Vec<&'static str> {
    flags.iter().map(|f| crate::text::flag(*f)).collect()
}

/// A repeating pattern drawn on one sector.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub period_days: f64,
    pub depth: f64,
    /// Days (since the sector's first measurement) where it would dip.
    pub days: Vec<f64>,
}

/// The marks on the chart of one sector.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Marks {
    /// The periodic signal of this sector, if the report has one (the
    /// engine finds at most one per sector).
    pub pattern: Option<Pattern>,
    /// Single dips of this sector that are not on the pattern (those on it
    /// already have a mark), in days since the first measurement.
    pub single: Vec<f64>,
}

/// The marks of `report` on the curve `preview` (one sector).
pub fn marks(report: &Report, preview: &Preview) -> Marks {
    let end = preview.span_days;
    let pattern = report
        .periodic
        .iter()
        .filter(|s| s.sector == preview.sector)
        .max_by(|a, b| a.snr.total_cmp(&b.snr))
        .map(|s| Pattern {
            period_days: s.period_days,
            depth: s.depth,
            days: dip_days(s.t0_btjd - preview.t0, s.period_days, end),
        });
    let single = report
        .dips
        .iter()
        .filter(|d| d.sector == preview.sector && !d.matches_periodic)
        .map(|d| d.t0_btjd - preview.t0)
        .filter(|d| (0.0..=end).contains(d))
        .collect();
    Marks { pattern, single }
}

/// `first + k·period` for every whole `k` that lands in `0..=end`.
pub fn dip_days(first: f64, period: f64, end: f64) -> Vec<f64> {
    if !(period > 0.0 && first.is_finite() && end >= 0.0) {
        return Vec::new();
    }
    let k0 = (-first / period).ceil() as i64;
    let k1 = ((end - first) / period).floor() as i64;
    (k0..=k1).map(|k| first + k as f64 * period).collect()
}

/// The sector a star's chart opens on: that of the strongest signal when
/// its curve can be drawn, else the first curve that can.
pub fn first_sector(report: Option<&Report>, curves: &StarCurves) -> Option<u16> {
    let strongest = report.and_then(Strongest::from_report).map(|s| s.sector);
    strongest
        .filter(|s| curves.ready(*s).is_some())
        .or_else(|| curves.previews().next().map(|p| p.sector))
        .or_else(|| curves.sectors.first().map(|(s, _)| *s))
}

/// The shortest and longest period the search tries on these curves: the
/// ends of the engine's own period grid for each sector's span, with the
/// default parameters. The engine runs the grid more than once (one pass
/// per box duration and per noise model), so the screen gives the range,
/// never a count of trials.
pub fn period_range<'a>(previews: impl IntoIterator<Item = &'a Preview>) -> Option<(f64, f64)> {
    let params = Params::default();
    let mut range: Option<(f64, f64)> = None;
    for p in previews {
        let grid = period_grid(p.span_days, &params);
        let (Some(&lo), Some(&hi)) = (grid.first(), grid.last()) else {
            continue;
        };
        range = Some(match range {
            None => (lo, hi),
            Some((a, b)) => (a.min(lo), b.max(hi)),
        });
    }
    range
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dips_fall_every_period_inside_the_sector() {
        let days = dip_days(0.2, 6.27, 27.88);
        assert_eq!(days.len(), 5);
        assert!((days[0] - 0.2).abs() < 1e-12);
        assert!((days[4] - (0.2 + 4.0 * 6.27)).abs() < 1e-9);
        // An epoch before the sector, and one after.
        let before = dip_days(-12.34, 6.27, 27.88);
        assert!((before[0] - (-12.34 + 2.0 * 6.27)).abs() < 1e-9);
        assert!(before.iter().all(|d| (0.0..=27.88).contains(d)));
        let after = dip_days(40.0, 6.27, 27.88);
        assert!(after.iter().all(|d| (0.0..=27.88).contains(d)));
        assert_eq!(after.len(), 5);
        assert!(dip_days(1.0, 0.0, 10.0).is_empty());
    }

    #[test]
    fn every_flag_has_words() {
        let all = [
            Flag::OddEvenMismatch,
            Flag::SecondaryEclipse,
            Flag::VShaped,
            Flag::TooDeep,
            Flag::NearGaps,
            Flag::FewTransits,
            Flag::PhaseLocked,
        ];
        let words = describe_flags(&all);
        assert_eq!(words.len(), all.len());
        for w in &words {
            assert!(!w.is_empty());
            assert!(!w.contains('!'));
            assert!(!w.to_lowercase().contains("planet found"));
        }
        let mut unique = words.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), all.len(), "each flag its own words");
    }
}
