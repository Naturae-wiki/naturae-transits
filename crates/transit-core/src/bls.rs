//! Period grid and box search (box least squares against the median level).
//!
//! - Points: those with finite time and flux and a finite weight
//!   `w = 1 / flux_err^2 > 0`. `y = flux - median(flux)`.
//! - Grid ([`period_grid`]): frequencies `1/period_min - k * df`,
//!   `df = d_min / baseline^2`, `d_min = duration_bins[0] * bin width`,
//!   while the period is at most half the baseline; periods ascending.
//! - Each period `P` is folded into `nb = floor(P / bin width)` phase bins
//!   (point bin `floor((t - t_first).rem_euclid(P) / P * nb)`, clamped to
//!   `nb - 1`), accumulating `w` and `w * y` per bin in point order.
//! - Boxes: every duration `m` of `duration_bins` with
//!   `m <= max_duty_cycle * nb`, every start bin `s`, wrapping past the last
//!   bin. `depth = -h_in / w_in`, `depth_err = sqrt(1 / w_in)`,
//!   `snr = depth / depth_err`; boxes with `w_in <= 0` are skipped.
//! - A period's score is its best `snr`; periods with no valid box have no
//!   score. The peak is the best score, ties to the lowest
//!   (period, duration, start) index. `sde` compares the peak with the mean
//!   and population standard deviation of all scores.
//! - [`best_box_at`] gives the best box of one fixed period, folded the
//!   same way.
//! - [`search_by_duration`] keeps, on the same pass, the best box of each
//!   duration over all periods (ties to the shorter period);
//!   [`search_noise_aware`] divides each by the noise factor
//!   ([`crate::noise`]) at its nominal length `m * bin_minutes` and keeps
//!   the highest corrected `snr`, ties to the earlier duration. The factor
//!   is that of the whole curve (`detection_noise` `Whole`), or with
//!   `MaskedPrimary` the masked factor of that box (its own period, `t0`
//!   and duration). Its `sde` is still measured against the white
//!   spectrum of all scores. [`search_both`] gives the white peak and the
//!   noise-aware one from a single pass.
//! - Sums run in a fixed order and only `+ - * /`, `sqrt`, `floor`,
//!   `rem_euclid` and comparisons are used, so results are bit-identical
//!   across platforms.

use crate::noise::{NoiseMask, Prefix, factor_at, factor_with};
use crate::prepare::median;
use crate::{DetectionNoise, LightCurve, Params};

/// Best box found by [`search`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlsPeak {
    pub period: f64,
    pub t0: f64,
    pub duration: f64,
    pub depth: f64,
    pub depth_err: f64,
    pub snr: f64,
    pub sde: f64,
}

/// Grids longer than this are refused (empty grid): they only arise from
/// absurd parameters and would exhaust memory and time.
const MAX_PERIODS: usize = 10_000_000;

/// Periods that would need more phase bins than this are skipped.
const MAX_BINS: usize = 1 << 22;

/// `(depth, depth_err)` reported by [`box_stats`] when the box is empty or
/// the input is unusable.
const NO_BOX: (f64, f64) = (0.0, f64::INFINITY);

/// Trial periods, ascending: frequencies `1/period_min - k * df` with
/// `df = d_min / baseline^2`, while the period is at most half the baseline.
/// Empty for unusable parameters (no durations, non-positive or non-finite
/// bin width, minimum period or baseline).
pub fn period_grid(baseline_days: f64, p: &Params) -> Vec<f64> {
    let Some(&first_bins) = p.duration_bins.first() else {
        return Vec::new();
    };
    let bw = p.bin_minutes / 1440.0;
    let d_min = first_bins as f64 * bw;
    let df = d_min / (baseline_days * baseline_days);
    let f0 = 1.0 / p.period_min_days;
    let half = baseline_days / 2.0;
    if !(df > 0.0 && df.is_finite() && f0 > 0.0 && f0.is_finite() && half > 0.0) {
        return Vec::new();
    }
    // Everything below is finite: an infinite baseline makes `df` zero, so
    // `half` is finite and positive here; no comparison meets a NaN.
    let estimate = (f0 - 1.0 / half) / df;
    if estimate >= MAX_PERIODS as f64 {
        return Vec::new();
    }
    let mut grid = Vec::new();
    for k in 0..MAX_PERIODS {
        let f = f0 - k as f64 * df;
        if f <= 0.0 {
            break;
        }
        let period = 1.0 / f;
        if period > half {
            break;
        }
        grid.push(period);
    }
    grid
}

/// Usable points of a light curve, centred on their median flux.
pub(crate) struct Weighted {
    pub(crate) time: Vec<f64>,
    /// `1 / flux_err^2`
    pub(crate) w: Vec<f64>,
    /// `w * y`, with `y = flux - median flux`
    pub(crate) wy: Vec<f64>,
}

/// Keeps points with finite time and flux and a finite positive weight;
/// `None` if no point is left. The median is over the kept points.
pub(crate) fn weighted(lc: &LightCurve) -> Option<Weighted> {
    let n = lc.time.len().min(lc.flux.len()).min(lc.flux_err.len());
    let mut time = Vec::with_capacity(n);
    let mut flux = Vec::with_capacity(n);
    let mut w = Vec::with_capacity(n);
    for ((&t, &f), &e) in lc.time.iter().zip(&lc.flux).zip(&lc.flux_err) {
        let wi = 1.0 / (e * e);
        if t.is_finite() && f.is_finite() && wi.is_finite() && wi > 0.0 {
            time.push(t);
            flux.push(f);
            w.push(wi);
        }
    }
    if time.is_empty() {
        return None;
    }
    let level = median(&mut flux.clone());
    if !level.is_finite() {
        return None;
    }
    let wy = w
        .iter()
        .zip(&flux)
        .map(|(&wi, &f)| wi * (f - level))
        .collect();
    Some(Weighted { time, w, wy })
}

/// Depth below the median level and its error, for a box holding weight
/// `w_in` and `h_in = sum w*y`; `None` if the box has no weight.
pub(crate) fn box_fit(w_in: f64, h_in: f64) -> Option<(f64, f64)> {
    if w_in > 0.0 {
        Some((-h_in / w_in, (1.0 / w_in).sqrt()))
    } else {
        None
    }
}

/// Best box of one period for one duration.
#[derive(Clone, Copy)]
struct Candidate {
    snr: f64,
    depth: f64,
    depth_err: f64,
    m: usize,
    s: usize,
}

/// Phase-folding state shared by all trial periods of one search.
struct Folder<'a> {
    /// `t - t_first` of each usable point
    dt: Vec<f64>,
    d: &'a Weighted,
    /// bin width in days
    bw: f64,
    max_duty: f64,
    /// Per-bin sums of w and w*y, doubled (bins 0..nb then 0..nb again) so
    /// that a box wrapping past the last bin is a contiguous slice.
    bin_w: Vec<f64>,
    bin_h: Vec<f64>,
    /// Best box of the last folded period for each entry of
    /// `duration_bins`; `None` where the duration does not qualify or has
    /// no valid box.
    per_m: Vec<Option<Candidate>>,
}

impl<'a> Folder<'a> {
    /// Folding state for the usable points `d`; `None` when
    /// `max_duty_cycle` is not finite and positive or there is no point.
    /// Also returns the time of the first point, the phase origin.
    fn new(d: &'a Weighted, p: &Params) -> Option<(f64, Self)> {
        let t_first = *d.time.first()?;
        let max_duty = p.max_duty_cycle;
        if !(max_duty > 0.0 && max_duty.is_finite()) {
            return None;
        }
        let folder = Folder {
            dt: d.time.iter().map(|t| t - t_first).collect(),
            d,
            bw: p.bin_minutes / 1440.0,
            max_duty,
            bin_w: Vec::new(),
            bin_h: Vec::new(),
            per_m: Vec::with_capacity(p.duration_bins.len()),
        };
        Some((t_first, folder))
    }

    /// Folds one period and fills `per_m`; returns the period's bin count
    /// as `f64`, or `None` if the period is skipped or has no valid box.
    fn fold(&mut self, period: f64, duration_bins: &[u32]) -> Option<f64> {
        let nb_f = (period / self.bw).floor();
        if !(nb_f >= 1.0 && nb_f <= MAX_BINS as f64) {
            return None;
        }
        let nb = nb_f as usize;
        // A trial duration of m bins is used only if it spans at most
        // `max_duty_cycle` of the period (and fewer than all the bins).
        let max_m = self.max_duty * nb_f;
        let qualifies = |m: usize| m > 0 && m < nb && m as f64 <= max_m;
        if !duration_bins.iter().any(|&m| qualifies(m as usize)) {
            return None;
        }
        let (bin_w, bin_h, per_m, d) = (&mut self.bin_w, &mut self.bin_h, &mut self.per_m, self.d);
        bin_w.clear();
        bin_w.resize(nb, 0.0);
        bin_h.clear();
        bin_h.resize(nb, 0.0);
        for ((&x, &w), &wy) in self.dt.iter().zip(&d.w).zip(&d.wy) {
            let idx = ((x.rem_euclid(period) / period * nb_f).floor() as usize).min(nb - 1);
            if let (Some(bin_wi), Some(bin_hi)) = (bin_w.get_mut(idx), bin_h.get_mut(idx)) {
                *bin_wi += w;
                *bin_hi += wy;
            }
        }
        bin_w.extend_from_within(..nb);
        bin_h.extend_from_within(..nb);

        per_m.clear();
        for &m in duration_bins {
            let m = m as usize;
            if !qualifies(m) {
                per_m.push(None);
                continue;
            }
            let mut best: Option<Candidate> = None;
            let mut top = f64::NEG_INFINITY;
            for s in 0..nb {
                let (Some(ws), Some(hs)) = (bin_w.get(s..s + m), bin_h.get(s..s + m)) else {
                    continue;
                };
                let mut w_in = 0.0;
                let mut h_in = 0.0;
                for (&w, &h) in ws.iter().zip(hs) {
                    w_in += w;
                    h_in += h;
                }
                let Some((depth, depth_err)) = box_fit(w_in, h_in) else {
                    continue;
                };
                let snr = depth / depth_err;
                // Strict: on a tie the earlier start bin stays.
                if snr > top {
                    top = snr;
                    best = Some(Candidate {
                        snr,
                        depth,
                        depth_err,
                        m,
                        s,
                    });
                }
            }
            per_m.push(best);
        }
        per_m.iter().any(Option::is_some).then_some(nb_f)
    }

    /// Best box of the last folded period over all durations. Strict: on a
    /// tie the earlier duration stays (then the earlier start bin, above).
    fn period_best(&self) -> Option<Candidate> {
        let mut best: Option<Candidate> = None;
        for c in self.per_m.iter().flatten() {
            if best.is_none_or(|b| c.snr > b.snr) {
                best = Some(*c);
            }
        }
        best
    }
}

/// A box found at one trial period: `(period, bin count, box)`.
type Found = (f64, f64, Candidate);

/// Result of one pass over the period grid.
struct Scan {
    t_first: f64,
    /// Best `snr` of every period with a valid box, in grid order.
    scores: Vec<f64>,
    /// Best box over all periods and durations.
    best: Option<Found>,
    /// Best box over all periods for each entry of `duration_bins`.
    per_duration: Vec<Option<Found>>,
}

/// One pass over [`period_grid`]; `None` when no search can run.
/// Across periods ties keep the shorter (earlier) period.
fn scan(d: &Weighted, p: &Params) -> Option<Scan> {
    let t_last = *d.time.last()?;
    let t_first = *d.time.first()?;
    scan_grid(d, p, &period_grid(t_last - t_first, p))
}

/// [`scan`] over a given grid of trial periods (prototype of the joint
/// multi-sector search, [`crate::joint`]).
fn scan_grid(d: &Weighted, p: &Params, grid: &[f64]) -> Option<Scan> {
    let (t_first, mut folder) = Folder::new(d, p)?;
    let mut scores: Vec<f64> = Vec::with_capacity(grid.len());
    let mut best: Option<Found> = None;
    let mut per_duration: Vec<Option<Found>> = vec![None; p.duration_bins.len()];
    for &period in grid {
        let Some(nb_f) = folder.fold(period, &p.duration_bins) else {
            continue;
        };
        let Some(c) = folder.period_best() else {
            continue;
        };
        scores.push(c.snr);
        // Strict: on a tie the shorter (earlier) period stays.
        if best.is_none_or(|(_, _, b)| c.snr > b.snr) {
            best = Some((period, nb_f, c));
        }
        for (slot, c) in per_duration.iter_mut().zip(&folder.per_m) {
            if let Some(c) = c
                && slot.is_none_or(|(_, _, b)| c.snr > b.snr)
            {
                *slot = Some((period, nb_f, *c));
            }
        }
    }
    Some(Scan {
        t_first,
        scores,
        best,
        per_duration,
    })
}

/// Mid-time and length in days of box `c` at `period` folded into `nb_f`
/// bins from `t_first`.
fn placed(t_first: f64, period: f64, nb_f: f64, c: &Candidate) -> (f64, f64) {
    (
        t_first + (c.s as f64 + c.m as f64 / 2.0) * period / nb_f,
        c.m as f64 * period / nb_f,
    )
}

impl Scan {
    /// The peak of a found box; `sde` compares its `snr` with the mean and
    /// population standard deviation of all period scores.
    fn peak(&self, (period, nb_f, c): Found) -> BlsPeak {
        let n = self.scores.len() as f64;
        let mut sum = 0.0;
        for &s in &self.scores {
            sum += s;
        }
        let mean = sum / n;
        let mut sq = 0.0;
        for &s in &self.scores {
            let r = s - mean;
            sq += r * r;
        }
        let std = (sq / n).sqrt();
        let sde = if std > 0.0 { (c.snr - mean) / std } else { 0.0 };
        let (t0, duration) = placed(self.t_first, period, nb_f, &c);
        BlsPeak {
            period,
            t0,
            duration,
            depth: c.depth,
            depth_err: c.depth_err,
            snr: c.snr,
            sde,
        }
    }
}

/// Box least squares over [`period_grid`] of the curve's baseline.
/// Trial durations longer than `max_duty_cycle` of the period are skipped.
/// `None` if the grid is empty, `max_duty_cycle` is not finite and positive,
/// or no period has a valid box.
pub fn search(lc: &LightCurve, p: &Params) -> Option<BlsPeak> {
    let d = weighted(lc)?;
    let scan = scan(&d, p)?;
    Some(scan.peak(scan.best?))
}

/// The best box of every entry of `duration_bins` over the same grid and
/// folding as [`search`] (ties keep the shorter period), one entry per
/// duration, `None` where that duration has no valid box. `sde` is
/// measured against the same spectrum as in [`search`]: the best `snr` of
/// each period over all durations.
pub fn search_by_duration(lc: &LightCurve, p: &Params) -> Vec<Option<BlsPeak>> {
    weighted(lc)
        .and_then(|d| scan(&d, p))
        .map(|scan| {
            scan.per_duration
                .iter()
                .map(|f| f.map(|f| scan.peak(f)))
                .collect()
        })
        .unwrap_or_else(|| vec![None; p.duration_bins.len()])
}

/// Best box at one trial period.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeriodBox {
    pub period: f64,
    pub t0: f64,
    pub duration: f64,
    pub depth: f64,
    pub depth_err: f64,
    pub snr: f64,
}

/// The best white box at one fixed `period`, with the folding, durations,
/// duty-cycle cap and tie rules of [`search`] at that period (phase origin
/// the first usable point; ties to the earlier duration, then the earlier
/// start bin). The period need not be on [`period_grid`]; for one that is,
/// the `snr` is that period's score in [`search`]. `None` for a period that
/// is not finite and positive, one no duration qualifies for, a
/// `max_duty_cycle` that is not finite and positive, or no valid box.
pub fn best_box_at(lc: &LightCurve, period: f64, p: &Params) -> Option<PeriodBox> {
    if !(period > 0.0 && period.is_finite()) {
        return None;
    }
    let d = weighted(lc)?;
    let (t_first, mut folder) = Folder::new(&d, p)?;
    let nb_f = folder.fold(period, &p.duration_bins)?;
    let c = folder.period_best()?;
    let (t0, duration) = placed(t_first, period, nb_f, &c);
    Some(PeriodBox {
        period,
        t0,
        duration,
        depth: c.depth,
        depth_err: c.depth_err,
        snr: c.snr,
    })
}

/// Peak chosen by its snr corrected for correlated noise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseAwarePeak {
    /// The white peak of the chosen duration, as [`search_by_duration`]
    /// reports it.
    pub peak: BlsPeak,
    /// The nominal box length `m * bin_minutes`, in days, of the duration:
    /// the window length of the noise factor.
    pub nominal_duration: f64,
    /// `F` at `nominal_duration`, of the whole curve or masked by the box
    /// (`detection_noise`).
    pub noise_factor: f64,
    /// `peak.snr / noise_factor`.
    pub snr: f64,
}

/// Both searches of one pass over the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Searches {
    /// As [`search`].
    pub white: Option<BlsPeak>,
    /// As [`search_noise_aware`].
    pub noise_aware: Option<NoiseAwarePeak>,
}

/// Noise-aware search: for each entry of `duration_bins`, the best white
/// peak's `snr` is divided by the noise factor at the nominal box length
/// `m * bin_minutes` (whole curve, or masked by that peak's box with
/// `detection_noise` `MaskedPrimary`); the highest corrected `snr` wins,
/// ties to the earlier entry. `None` when no duration has a peak.
pub fn search_noise_aware(lc: &LightCurve, p: &Params) -> Option<NoiseAwarePeak> {
    search_both(lc, p).noise_aware
}

/// [`search`] and [`search_noise_aware`] from a single pass over the grid;
/// each is what the separate call returns.
pub fn search_both(lc: &LightCurve, p: &Params) -> Searches {
    let none = Searches {
        white: None,
        noise_aware: None,
    };
    let Some(d) = weighted(lc) else {
        return none;
    };
    let Some(scan) = scan(&d, p) else {
        return none;
    };
    Searches {
        white: scan.best.map(|f| scan.peak(f)),
        noise_aware: noise_aware_of(&d, &scan, p),
    }
}

/// [`search_both`] over a given grid of trial periods instead of
/// [`period_grid`] (prototype of the joint multi-sector search).
pub fn search_both_grid(lc: &LightCurve, p: &Params, grid: &[f64]) -> Searches {
    let none = Searches {
        white: None,
        noise_aware: None,
    };
    let Some(d) = weighted(lc) else {
        return none;
    };
    let Some(scan) = scan_grid(&d, p, grid) else {
        return none;
    };
    Searches {
        white: scan.best.map(|f| scan.peak(f)),
        noise_aware: noise_aware_of(&d, &scan, p),
    }
}

fn noise_aware_of(d: &Weighted, scan: &Scan, p: &Params) -> Option<NoiseAwarePeak> {
    let prefix = Prefix::new(d);
    let mut best: Option<NoiseAwarePeak> = None;
    for (&m, found) in p.duration_bins.iter().zip(&scan.per_duration) {
        let Some(found) = found else {
            continue;
        };
        let peak = scan.peak(*found);
        let nominal_duration = m as f64 * p.bin_minutes / 1440.0;
        let noise_factor = match p.detection_noise {
            DetectionNoise::Whole => factor_at(d, &prefix, nominal_duration, p),
            DetectionNoise::MaskedPrimary => {
                let mask = NoiseMask {
                    period: peak.period,
                    t0: peak.t0,
                    duration: peak.duration,
                    both: false,
                };
                factor_with(d, &prefix, nominal_duration, Some(&mask), p)
            }
        };
        let snr = peak.snr / noise_factor;
        // Strict: on a tie the earlier duration stays.
        if best.is_none_or(|b| snr > b.snr) {
            best = Some(NoiseAwarePeak {
                peak,
                nominal_duration,
                noise_factor,
                snr,
            });
        }
    }
    best
}

/// `(depth, depth_err)` of a fixed box: a point is inside when
/// `(t - t0 + duration / 2).rem_euclid(period) < duration`, as in
/// [`crate::synth::inject_box`]. Weights and centring as in [`search`].
/// Returns `(0.0, f64::INFINITY)` when the box has no usable point, or the
/// box parameters are not finite and positive.
pub fn box_stats(lc: &LightCurve, period: f64, t0: f64, duration: f64) -> (f64, f64) {
    let valid = period > 0.0
        && period.is_finite()
        && duration > 0.0
        && duration.is_finite()
        && t0.is_finite();
    if !valid {
        return NO_BOX;
    }
    let Some(d) = weighted(lc) else {
        return NO_BOX;
    };
    let half = duration / 2.0;
    let mut w_in = 0.0;
    let mut h_in = 0.0;
    for ((&t, &w), &wy) in d.time.iter().zip(&d.w).zip(&d.wy) {
        if (t - t0 + half).rem_euclid(period) < duration {
            w_in += w;
            h_in += wy;
        }
    }
    box_fit(w_in, h_in).unwrap_or(NO_BOX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{flat_curve, inject_box};

    const START: f64 = 1325.0;
    const PERIOD: f64 = 3.7;
    const DURATION: f64 = 0.125;
    const DEPTH: f64 = 0.002;

    fn curve(seed: u64) -> LightCurve {
        flat_curve(START, 27.0, 2.0, 5e-4, seed)
    }

    fn injected(t0: f64, depth: f64) -> LightCurve {
        let mut lc = curve(11);
        inject_box(&mut lc, PERIOD, t0, DURATION, depth);
        lc
    }

    fn assert_recovers(t0_true: f64) {
        let peak = search(&injected(t0_true, DEPTH), &Params::default()).unwrap();
        println!("t0_true {t0_true}: {peak:?}");
        assert!((peak.period - PERIOD).abs() / PERIOD < 2e-3, "{peak:?}");
        assert!((peak.depth - DEPTH).abs() < 3e-4, "{peak:?}");
        assert!(peak.snr > 20.0, "{peak:?}");
        assert!(peak.sde > 8.0, "{peak:?}");
        let half = PERIOD / 2.0;
        let dt = ((peak.t0 - t0_true + half).rem_euclid(PERIOD) - half).abs();
        assert!(dt < 0.02, "dt {dt}, {peak:?}");
        assert!(peak.duration >= 0.08 && peak.duration <= 0.17, "{peak:?}");
    }

    #[test]
    fn grid_for_a_sector() {
        let grid = period_grid(27.0, &Params::default());
        println!("grid length {}, last {:?}", grid.len(), grid.last());
        assert_eq!(grid.first().copied(), Some(0.5));
        assert!(grid.windows(2).all(|w| w[0] < w[1]));
        assert!(*grid.last().unwrap() <= 13.5);
        assert!(grid.len() >= 30000 && grid.len() <= 40000);
    }

    #[test]
    fn recovers_injected_box() {
        assert_recovers(1326.3);
    }

    #[test]
    fn recovers_box_straddling_phase_zero() {
        assert_recovers(1325.01);
    }

    #[test]
    fn noise_alone_stays_below_threshold() {
        for seed in [1, 2, 3] {
            let peak = search(&curve(seed), &Params::default()).unwrap();
            println!("seed {seed}: {peak:?}");
            assert!(peak.snr < 7.1, "seed {seed}: {peak:?}");
        }
    }

    #[test]
    fn brightening_is_not_a_transit() {
        let peak = search(&injected(1326.3, -DEPTH), &Params::default()).unwrap();
        println!("brightening: {peak:?}");
        assert!(peak.snr < 7.1, "{peak:?}");
    }

    #[test]
    fn search_is_bit_identical_between_calls() {
        let lc = injected(1326.3, DEPTH);
        let a = search(&lc, &Params::default()).unwrap();
        let b = search(&lc, &Params::default()).unwrap();
        for (x, y) in [
            (a.period, b.period),
            (a.t0, b.t0),
            (a.duration, b.duration),
            (a.depth, b.depth),
            (a.depth_err, b.depth_err),
            (a.snr, b.snr),
            (a.sde, b.sde),
        ] {
            assert_eq!(x.to_bits(), y.to_bits());
        }
    }

    #[test]
    fn peak_duration_respects_duty_cycle() {
        let curves = [
            ("box", injected(1326.3, DEPTH)),
            ("box at phase 0", injected(1325.01, DEPTH)),
            ("seed 1", curve(1)),
            ("seed 2", curve(2)),
            ("seed 3", curve(3)),
            ("brightening", injected(1326.3, -DEPTH)),
        ];
        for (name, lc) in &curves {
            let peak = search(lc, &Params::default()).unwrap();
            let ratio = peak.duration / peak.period;
            println!("{name}: duration/period {ratio}");
            assert!(ratio <= 0.15 * (1.0 + 1e-12), "{name}: {peak:?}");
        }
    }

    fn bits(k: &BlsPeak) -> [u64; 7] {
        [
            k.period,
            k.t0,
            k.duration,
            k.depth,
            k.depth_err,
            k.snr,
            k.sde,
        ]
        .map(f64::to_bits)
    }

    #[test]
    fn per_duration_peaks_agree_with_search() {
        for p in [
            Params::default(),
            Params {
                duration_bins: vec![4, 3, 3, 18, 9],
                ..Params::default()
            },
        ] {
            for lc in [injected(1326.3, DEPTH), curve(2)] {
                let all = search(&lc, &p).unwrap();
                let per = search_by_duration(&lc, &p);
                assert_eq!(per.len(), p.duration_bins.len());
                // The overall peak is the first per-duration peak with the top snr.
                let mut top: Option<&BlsPeak> = None;
                for k in per.iter().flatten() {
                    if top.is_none_or(|b| k.snr > b.snr) {
                        top = Some(k);
                    }
                }
                assert_eq!(bits(top.unwrap()), bits(&all), "{p:?}");
                for (&m, k) in p.duration_bins.iter().zip(&per) {
                    let k = k.unwrap();
                    let nb = (k.period / (p.bin_minutes / 1440.0)).floor();
                    assert!((k.duration - m as f64 * k.period / nb).abs() < 1e-12);
                    assert!(k.snr <= all.snr);
                }
            }
        }
    }

    #[test]
    fn duplicate_durations_give_the_same_peak() {
        let p = Params {
            duration_bins: vec![6, 6],
            ..Params::default()
        };
        let per = search_by_duration(&injected(1326.3, DEPTH), &p);
        assert_eq!(bits(&per[0].unwrap()), bits(&per[1].unwrap()));
    }

    #[test]
    fn noise_aware_recovers_injected_box() {
        let lc = injected(1326.3, DEPTH);
        let p = Params::default();
        let na = search_noise_aware(&lc, &p).unwrap();
        println!("{na:?}");
        let k = na.peak;
        assert!((k.period - PERIOD).abs() / PERIOD < 2e-3, "{na:?}");
        assert!(na.noise_factor >= 1.0 && na.noise_factor < 1.15, "{na:?}");
        assert_eq!(na.snr.to_bits(), (k.snr / na.noise_factor).to_bits());
        assert!(na.snr > 20.0);
        // The white peak of the chosen duration, with sde from the white spectrum.
        let per = search_by_duration(&lc, &p);
        assert!(per.iter().flatten().any(|x| bits(x) == bits(&k)));
        // Correcting can only lower the snr.
        for n in [1, 2, 3] {
            let na = search_noise_aware(&curve(n), &p).unwrap();
            assert!(na.snr <= na.peak.snr && na.snr < 7.1, "{na:?}");
        }
    }

    #[test]
    fn noise_aware_choice_uses_the_corrected_snr() {
        // Correlated noise on 1 to 2 h scales: the white snr is inflated, the
        // corrected one is not, and the choice is the best corrected snr.
        let mut lc = curve(21);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f += 5e-4 * crate::synth::wave(t / 0.37);
        }
        let p = Params::default();
        let na = search_noise_aware(&lc, &p).unwrap();
        let white = search(&lc, &p).unwrap();
        println!("white {white:?}\nnoise-aware {na:?}");
        assert!(white.snr > p.periodic_snr_min);
        assert!(na.noise_factor > 2.0);
        assert!(na.snr < white.snr);
        // Corrected, the peak no longer reaches the periodic threshold
        // (`analyze_sector` applies it to this snr).
        assert!(na.snr < p.periodic_snr_min, "{na:?}");
        for (&m, k) in p.duration_bins.iter().zip(search_by_duration(&lc, &p)) {
            let k = k.unwrap();
            let f = crate::noise::noise_factor(&lc, m as f64 * p.bin_minutes / 1440.0, &p);
            assert!(k.snr / f <= na.snr, "m {m}");
        }
    }

    #[test]
    fn noise_aware_degenerate_input() {
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        let p = Params::default();
        assert!(search_noise_aware(&empty, &p).is_none());
        assert_eq!(search_by_duration(&empty, &p), vec![None; 6]);
        let lc = curve(11);
        for q in [
            Params {
                duration_bins: vec![],
                ..Params::default()
            },
            Params {
                bin_minutes: f64::NAN,
                ..Params::default()
            },
            Params {
                max_duty_cycle: 0.0,
                ..Params::default()
            },
        ] {
            assert!(search_noise_aware(&lc, &q).is_none(), "{q:?}");
            assert!(search_by_duration(&lc, &q).iter().all(Option::is_none));
        }
        // A duration no period can hold has no peak; the others still do.
        let q = Params {
            duration_bins: vec![4000, 3],
            ..Params::default()
        };
        let per = search_by_duration(&lc, &q);
        assert!(per[0].is_none() && per[1].is_some());
        assert!(search_noise_aware(&lc, &q).is_some());
    }

    #[test]
    fn best_box_at_a_grid_period_is_the_search_box() {
        let p = Params::default();
        for lc in [injected(1326.3, DEPTH), injected(1325.01, DEPTH), curve(2)] {
            let peak = search(&lc, &p).unwrap();
            let k = best_box_at(&lc, peak.period, &p).unwrap();
            let got = [k.period, k.t0, k.duration, k.depth, k.depth_err, k.snr].map(f64::to_bits);
            let want = [
                peak.period,
                peak.t0,
                peak.duration,
                peak.depth,
                peak.depth_err,
                peak.snr,
            ]
            .map(f64::to_bits);
            assert_eq!(got, want);
        }
    }

    #[test]
    fn best_box_at_any_period_is_at_most_the_peak() {
        let p = Params::default();
        let lc = injected(1326.3, DEPTH);
        let peak = search(&lc, &p).unwrap();
        let grid = period_grid(lc.time[lc.time.len() - 1] - lc.time[0], &p);
        // Every grid period scores at most the peak, and the best of them is it.
        let mut top = f64::NEG_INFINITY;
        for &period in grid.iter().step_by(97) {
            let k = best_box_at(&lc, period, &p).unwrap();
            assert!(k.snr <= peak.snr);
            assert!(k.duration / k.period <= 0.15 * (1.0 + 1e-12));
            top = top.max(k.snr);
        }
        assert!(top <= peak.snr);
        // Off the grid, near the true period, the box is still found.
        let k = best_box_at(&lc, PERIOD, &p).unwrap();
        assert!(k.snr > 0.9 * peak.snr, "{k:?} {peak:?}");
        assert!((k.depth - DEPTH).abs() < 3e-4, "{k:?}");
        // Half the true period folds two boxes onto one phase: weaker.
        let half = best_box_at(&lc, PERIOD / 2.0, &p).unwrap();
        assert!(half.snr < 0.9 * k.snr, "{half:?}");
    }

    #[test]
    fn best_box_at_degenerate_input() {
        let p = Params::default();
        let lc = curve(11);
        for period in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(best_box_at(&lc, period, &p), None, "{period}");
        }
        // Too short a period for any duration under the duty-cycle cap.
        assert_eq!(best_box_at(&lc, 0.05, &p), None);
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        assert_eq!(best_box_at(&empty, 3.0, &p), None);
        let q = Params {
            max_duty_cycle: f64::NAN,
            ..Params::default()
        };
        assert_eq!(best_box_at(&lc, 3.0, &q), None);
        let q = Params {
            duration_bins: vec![],
            ..Params::default()
        };
        assert_eq!(best_box_at(&lc, 3.0, &q), None);
    }

    #[test]
    fn short_curve_has_no_grid() {
        let lc = flat_curve(START, 0.9, 2.0, 5e-4, 11);
        assert_eq!(search(&lc, &Params::default()), None);
    }

    #[test]
    fn depth_is_measured_against_the_median() {
        // Ten points at 1.0, three in the box at 0.997, one bright outlier.
        let time: Vec<f64> = (0..14).map(|i| i as f64).collect();
        let mut flux = vec![1.0; 14];
        flux[2] = 0.997;
        flux[3] = 0.997;
        flux[4] = 0.997;
        flux[10] = 1.5;
        let lc = LightCurve {
            time,
            flux,
            flux_err: vec![0.01; 14],
        };
        // Box over t in [1.5, 4.5): points 2, 3, 4. Median level is 1.0.
        let (depth, depth_err) = box_stats(&lc, 100.0, 3.0, 3.0);
        assert!((depth - 0.003).abs() < 1e-12, "depth {depth}");
        assert!(
            (depth_err - (1.0f64 / 30000.0).sqrt()).abs() < 1e-15,
            "err {depth_err}"
        );
        // A box holding every point is valid now: no out-of-box level needed.
        let (all, _) = box_stats(&lc, 100.0, 49.0, 99.0);
        assert!(all.is_finite());
    }

    #[test]
    fn box_stats_at_true_parameters() {
        let lc = injected(1326.3, DEPTH);
        let (depth, depth_err) = box_stats(&lc, PERIOD, 1326.3, DURATION);
        println!("box_stats: depth {depth}, depth_err {depth_err}");
        assert!((depth - DEPTH).abs() < 2e-4);
        assert!(depth_err > 0.0 && depth_err < 1e-4);
    }

    #[test]
    fn odd_input_does_not_panic() {
        let lc = curve(11);
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        let one = LightCurve {
            time: vec![START],
            flux: vec![1.0],
            flux_err: vec![5e-4],
        };
        assert_eq!(search(&empty, &Params::default()), None);
        assert_eq!(search(&one, &Params::default()), None);
        assert_eq!(
            box_stats(&empty, PERIOD, 1326.3, DURATION),
            (0.0, f64::INFINITY)
        );

        let variants: Vec<Params> = vec![
            Params {
                duration_bins: vec![],
                ..Params::default()
            },
            Params {
                duration_bins: vec![0, 3],
                ..Params::default()
            },
            Params {
                bin_minutes: 0.0,
                ..Params::default()
            },
            Params {
                bin_minutes: -20.0,
                ..Params::default()
            },
            Params {
                bin_minutes: f64::NAN,
                ..Params::default()
            },
            Params {
                period_min_days: 0.0,
                ..Params::default()
            },
            Params {
                period_min_days: f64::INFINITY,
                ..Params::default()
            },
            Params {
                period_min_days: f64::NAN,
                ..Params::default()
            },
        ];
        for p in &variants {
            assert!(period_grid(27.0, p).is_empty(), "{p:?}");
            assert_eq!(search(&lc, p), None, "{p:?}");
        }
        for baseline in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(period_grid(baseline, &Params::default()).is_empty());
        }
        for q in [0.0, -0.15, f64::NAN, f64::INFINITY] {
            let p = Params {
                max_duty_cycle: q,
                ..Params::default()
            };
            assert_eq!(search(&lc, &p), None, "max_duty_cycle {q}");
        }

        // Unsorted durations, one longer than some periods have bins: no panic.
        let p = Params {
            duration_bins: vec![3, 4000, 4],
            ..Params::default()
        };
        let _ = search(&lc, &p);

        // Bad points are ignored, mismatched lengths are clamped.
        let mut bad = injected(1326.3, DEPTH);
        bad.flux[5] = f64::NAN;
        bad.flux_err[6] = 0.0;
        bad.flux_err[7] = f64::INFINITY;
        bad.time.pop();
        assert!(search(&bad, &Params::default()).is_some());
        let (depth, _) = box_stats(&bad, PERIOD, 1326.3, DURATION);
        assert!(depth.is_finite());
        for (period, duration) in [(0.0, DURATION), (f64::NAN, DURATION), (PERIOD, 0.0)] {
            assert_eq!(
                box_stats(&lc, period, 1326.3, duration),
                (0.0, f64::INFINITY)
            );
        }
    }
}
