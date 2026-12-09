//! Noise factor of the single-box statistic.
//!
//! - The single-box series of a duration `D`: a box `[t - D/2, t + D/2]`
//!   centred on every usable point of the curve (weights and median level
//!   of [`crate::bls`]); `snr = depth / depth_err`. Boxes holding fewer than
//!   `noise_min_points` points are left out. The same series is what the
//!   dip search ([`crate::dips`]) ranks.
//! - `F(D) = max(1, 1.4826 * median(|snr - median(snr)|))` over the finite
//!   `snr` of the series: how much wider the statistic spreads than it
//!   would for independent points. 1 when the series is empty.

use crate::bls::{Weighted, box_fit, weighted};
use crate::prepare::median;
use crate::{LightCurve, Params};

/// Prefix sums of `w` and `w * y` in index order; a window is a difference
/// of two entries.
pub(crate) struct Prefix {
    w: Vec<f64>,
    h: Vec<f64>,
}

impl Prefix {
    pub(crate) fn new(d: &Weighted) -> Self {
        let n = d.w.len();
        let mut w = Vec::with_capacity(n + 1);
        let mut h = Vec::with_capacity(n + 1);
        let (mut sw, mut sh) = (0.0, 0.0);
        w.push(sw);
        h.push(sh);
        for (&wi, &wy) in d.w.iter().zip(&d.wy) {
            sw += wi;
            sh += wy;
            w.push(sw);
            h.push(sh);
        }
        Self { w, h }
    }

    /// `(sum w, sum w*y)` over points `lo..hi`; `None` if out of range.
    fn sums(&self, lo: usize, hi: usize) -> Option<(f64, f64)> {
        Some((
            self.w.get(hi)? - self.w.get(lo)?,
            self.h.get(hi)? - self.h.get(lo)?,
        ))
    }
}

/// One box of the single-box series.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BoxStat {
    /// Index and time of the centre point.
    pub(crate) centre: usize,
    pub(crate) t0: f64,
    /// Window `lo..hi` in the weighted arrays.
    pub(crate) lo: usize,
    pub(crate) hi: usize,
    pub(crate) depth: f64,
    pub(crate) depth_err: f64,
    pub(crate) snr: f64,
}

/// The single-box series of `duration` days, in point order. Empty for a
/// duration that is not finite and positive. `time` must be ascending for
/// the windows to be the intended ones (as after cleaning); otherwise the
/// result is meaningless but nothing panics.
pub(crate) fn box_series(
    d: &Weighted,
    prefix: &Prefix,
    duration: f64,
    min_points: usize,
) -> Vec<BoxStat> {
    if !(duration.is_finite() && duration > 0.0) {
        return Vec::new();
    }
    let half = duration / 2.0;
    let mut out = Vec::with_capacity(d.time.len());
    let (mut lo, mut hi) = (0usize, 0usize);
    for (i, &t) in d.time.iter().enumerate() {
        while d.time.get(lo).is_some_and(|&u| u - t < -half) {
            lo += 1;
        }
        if hi < lo {
            hi = lo;
        }
        while d.time.get(hi).is_some_and(|&u| u - t <= half) {
            hi += 1;
        }
        if hi < lo || hi - lo < min_points {
            continue;
        }
        let Some((w_in, h_in)) = prefix.sums(lo, hi) else {
            continue;
        };
        let Some((depth, depth_err)) = box_fit(w_in, h_in) else {
            continue;
        };
        out.push(BoxStat {
            centre: i,
            t0: t,
            lo,
            hi,
            depth,
            depth_err,
            snr: depth / depth_err,
        });
    }
    out
}

/// `1.4826 * median(|x - median(x)|)` over the finite values; NaN if none.
fn robust_std(values: impl Iterator<Item = f64>) -> f64 {
    let mut x: Vec<f64> = values.filter(|v| v.is_finite()).collect();
    let m = median(&mut x);
    let mut dev: Vec<f64> = x.iter().map(|v| (v - m).abs()).collect();
    1.4826 * median(&mut dev)
}

/// `F` of a series: its robust spread, at least 1.
pub(crate) fn factor_of(series: &[BoxStat]) -> f64 {
    let f = robust_std(series.iter().map(|b| b.snr));
    // Also catches NaN (empty series).
    if f > 1.0 { f } else { 1.0 }
}

/// `F(duration)` of a curve whose usable points and prefix sums are given.
pub(crate) fn factor_at(d: &Weighted, prefix: &Prefix, duration: f64, p: &Params) -> f64 {
    factor_of(&box_series(d, prefix, duration, p.noise_min_points))
}

/// Noise factor `F` of a box of `duration_days` on the cleaned curve; 1 for
/// a curve without usable points or a duration that is not finite and
/// positive.
pub fn noise_factor(lc: &LightCurve, duration_days: f64, p: &Params) -> f64 {
    let Some(d) = weighted(lc) else {
        return 1.0;
    };
    factor_at(&d, &Prefix::new(&d), duration_days, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::flat_curve;

    const SIGMA: f64 = 5e-4;
    const HOURS: [f64; 4] = [1.0, 2.0, 4.0, 6.0];

    fn raw_spread(lc: &LightCurve, hours: f64) -> f64 {
        let d = weighted(lc).unwrap();
        let s = box_series(&d, &Prefix::new(&d), hours / 24.0, 5);
        robust_std(s.iter().map(|b| b.snr))
    }

    #[test]
    fn white_noise_gives_one() {
        let p = Params::default();
        for seed in [1, 2, 3] {
            let lc = flat_curve(0.0, 27.0, 2.0, SIGMA, seed);
            for h in HOURS {
                let raw = raw_spread(&lc, h);
                let f = noise_factor(&lc, h / 24.0, &p);
                println!("seed {seed} {h} h: spread {raw}, F {f}");
                assert!((raw - 1.0).abs() < 0.15, "seed {seed} {h} h: {raw}");
                assert!((1.0..1.15).contains(&f), "seed {seed} {h} h: {f}");
            }
        }
    }

    #[test]
    fn overstated_errors_floor_at_one() {
        let p = Params::default();
        let mut lc = flat_curve(0.0, 27.0, 2.0, SIGMA, 4);
        for e in lc.flux_err.iter_mut() {
            *e *= 2.0;
        }
        for h in HOURS {
            assert!(raw_spread(&lc, h) < 0.7);
            assert_eq!(noise_factor(&lc, h / 24.0, &p), 1.0);
        }
    }

    #[test]
    fn slow_wiggle_raises_factor() {
        let p = Params::default();
        let mut lc = flat_curve(0.0, 27.0, 2.0, SIGMA, 5);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f += SIGMA * (std::f64::consts::TAU * t / 0.7).sin();
        }
        for h in [1.0, 2.0, 4.0] {
            let f = noise_factor(&lc, h / 24.0, &p);
            println!("{h} h: F {f}");
            assert!(f > 2.0, "{h} h: {f}");
        }
    }

    #[test]
    fn windows_are_closed_and_short_ones_skipped() {
        // Points at 0, 1, ..., 9; a box of 2 holds [t - 1, t + 1].
        let lc = LightCurve {
            time: (0..10).map(f64::from).collect(),
            flux: vec![1.0; 10],
            flux_err: vec![0.01; 10],
        };
        let d = weighted(&lc).unwrap();
        let prefix = Prefix::new(&d);
        let s = box_series(&d, &prefix, 2.0, 3);
        let windows: Vec<(usize, usize, usize)> =
            s.iter().map(|b| (b.centre, b.lo, b.hi)).collect();
        let expected: Vec<(usize, usize, usize)> = (1..9).map(|i| (i, i - 1, i + 2)).collect();
        assert_eq!(windows, expected);
        assert!(s.iter().all(|b| b.depth == 0.0 && b.snr == 0.0));
        assert_eq!(box_series(&d, &prefix, 2.0, 2).len(), 10);
        assert!(box_series(&d, &prefix, 2.0, 4).is_empty());
    }

    #[test]
    fn degenerate_input_gives_one() {
        let p = Params::default();
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        assert_eq!(noise_factor(&empty, 0.1, &p), 1.0);
        let lc = flat_curve(0.0, 27.0, 2.0, SIGMA, 6);
        for dur in [0.0, -0.1, f64::NAN, f64::INFINITY] {
            assert_eq!(noise_factor(&lc, dur, &p), 1.0, "{dur}");
        }
        // Every box is too short.
        let many = Params {
            noise_min_points: 100_000,
            ..Params::default()
        };
        assert_eq!(noise_factor(&lc, 0.1, &many), 1.0);
        // No usable point.
        let bad = LightCurve {
            time: vec![1.0, 2.0],
            flux: vec![f64::NAN, 1.0],
            flux_err: vec![0.1, 0.0],
        };
        assert_eq!(noise_factor(&bad, 0.1, &p), 1.0);
        // Zero minimum: every point is its own box at least.
        let zero = Params {
            noise_min_points: 0,
            ..Params::default()
        };
        assert!(noise_factor(&lc, 0.1, &zero) >= 1.0);
    }
}
