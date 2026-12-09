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
//! - Masked `F` of a box `(P, t0, d)` ([`NoiseMask`]): the same statistic
//!   over the windows of the series whose centre `t` is not near a transit
//!   of the box, i.e. `(t - t0 + d).rem_euclid(P) >= 2d`; with `both`, also
//!   not near half phase (the same test with `t0 + P/2`). When fewer than
//!   `noise_min_windows` windows are left, or the box is not finite and
//!   positive (`t0` finite), it is the unmasked `F`. At least 1, as `F`.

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

/// The windows to leave out of a masked noise factor: those centred within
/// `duration` of a transit centre of the box `(period, t0, duration)`, and
/// with `both` also within `duration` of half phase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseMask {
    pub period: f64,
    pub t0: f64,
    pub duration: f64,
    pub both: bool,
}

impl NoiseMask {
    /// Box parameters finite and positive, `t0` finite.
    fn valid(&self) -> bool {
        self.period > 0.0
            && self.period.is_finite()
            && self.duration > 0.0
            && self.duration.is_finite()
            && self.t0.is_finite()
    }

    /// True if a window centred on `t` is left out (for a valid mask).
    fn covers(&self, t: f64) -> bool {
        let (p, d) = (self.period, self.duration);
        let near = |c: f64| (t - c + d).rem_euclid(p) < 2.0 * d;
        near(self.t0) || (self.both && near(self.t0 + p / 2.0))
    }
}

/// Masked `F` of a series (see the module documentation).
pub(crate) fn factor_masked(series: &[BoxStat], mask: &NoiseMask, min_windows: usize) -> f64 {
    if !mask.valid() {
        return factor_of(series);
    }
    let kept: Vec<BoxStat> = series
        .iter()
        .filter(|b| !mask.covers(b.t0))
        .copied()
        .collect();
    if kept.len() < min_windows {
        factor_of(series)
    } else {
        factor_of(&kept)
    }
}

/// `F(duration)`, masked when `mask` is given, of a curve whose usable
/// points and prefix sums are given.
pub(crate) fn factor_with(
    d: &Weighted,
    prefix: &Prefix,
    duration: f64,
    mask: Option<&NoiseMask>,
    p: &Params,
) -> f64 {
    let series = box_series(d, prefix, duration, p.noise_min_points);
    match mask {
        Some(m) => factor_masked(&series, m, p.noise_min_windows),
        None => factor_of(&series),
    }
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

/// Masked noise factor of a box of `duration_days` on the cleaned curve
/// (see the module documentation); 1 where [`noise_factor`] is 1.
pub fn masked_noise_factor(
    lc: &LightCurve,
    duration_days: f64,
    mask: &NoiseMask,
    p: &Params,
) -> f64 {
    let Some(d) = weighted(lc) else {
        return 1.0;
    };
    factor_with(&d, &Prefix::new(&d), duration_days, Some(mask), p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{flat_curve, inject_box};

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
            *f += SIGMA * crate::synth::wave(t / 0.7);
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

    fn mask(period: f64, t0: f64, duration: f64, both: bool) -> NoiseMask {
        NoiseMask {
            period,
            t0,
            duration,
            both,
        }
    }

    /// Windows centred at 0, 1, ..., 99 with snr equal to their index.
    fn ramp() -> Vec<BoxStat> {
        (0..100)
            .map(|i| BoxStat {
                centre: i,
                t0: i as f64,
                lo: i,
                hi: i + 1,
                depth: i as f64,
                depth_err: 1.0,
                snr: i as f64,
            })
            .collect()
    }

    #[test]
    fn mask_leaves_out_windows_near_the_transits() {
        // Period 10, t0 3, d 1: centres in [2, 4) mod 10 are left out.
        let m = mask(10.0, 3.0, 1.0, false);
        let out: Vec<i32> = (0..20).filter(|&t| m.covers(f64::from(t))).collect();
        assert_eq!(out, vec![2, 3, 12, 13]);
        assert!(m.covers(3.999) && !m.covers(4.0) && m.covers(2.0) && !m.covers(1.999));
        // Both: also [7, 9) mod 10.
        let b = mask(10.0, 3.0, 1.0, true);
        let out: Vec<i32> = (0..20).filter(|&t| b.covers(f64::from(t))).collect();
        assert_eq!(out, vec![2, 3, 7, 8, 12, 13, 17, 18]);
        // Negative times and t0 far away: rem_euclid keeps the phase.
        assert!(m.covers(-7.0) && m.covers(-1007.5) && !m.covers(-5.0) && !m.covers(-1003.5));
    }

    #[test]
    fn masked_factor_by_hand() {
        let s = ramp();
        // Unmasked: median 49.5, |x - m| median 25, F = 1.4826 * 25.
        let whole = factor_of(&s);
        assert!((whole - 1.4826 * 25.0).abs() < 1e-9, "{whole}");
        // Mask the top 40 (period 1000, centred at 80, d 20 -> [60, 100)):
        // windows 0..60, median 29.5, deviations median 15.
        let m = mask(1000.0, 80.0, 20.0, false);
        assert_eq!(factor_masked(&s, &m, 60), factor_of(&s[..60]));
        assert!((factor_masked(&s, &m, 60) - 1.4826 * 15.0).abs() < 1e-9);
        // 60 left: fewer than 61 asked for gives the unmasked factor.
        assert_eq!(factor_masked(&s, &m, 61).to_bits(), whole.to_bits());
        // A mask that covers everything: unmasked.
        let all = mask(1.0, 0.0, 0.5, false);
        assert_eq!(factor_masked(&s, &all, 1).to_bits(), whole.to_bits());
        // Zero minimum and an empty remainder: F of nothing is 1.
        assert_eq!(factor_masked(&s, &all, 0), 1.0);
        // An invalid mask gives the unmasked factor.
        for bad in [
            mask(0.0, 80.0, 20.0, false),
            mask(f64::NAN, 80.0, 20.0, false),
            mask(1000.0, f64::INFINITY, 20.0, false),
            mask(1000.0, 80.0, -1.0, true),
            mask(1000.0, 80.0, f64::NAN, true),
        ] {
            assert_eq!(
                factor_masked(&s, &bad, 0).to_bits(),
                whole.to_bits(),
                "{bad:?}"
            );
        }
        // Floor at 1.
        let flat: Vec<BoxStat> = s.iter().map(|b| BoxStat { snr: 0.1, ..*b }).collect();
        assert_eq!(factor_masked(&flat, &m, 10), 1.0);
    }

    #[test]
    fn mask_leaving_too_few_windows_gives_the_whole_factor() {
        let p = Params::default();
        let mut lc = flat_curve(0.0, 27.0, 2.0, SIGMA, 7);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f += SIGMA * crate::synth::wave(t / 0.7);
        }
        let whole = noise_factor(&lc, 2.0 / 24.0, &p);
        // d = 0.25 of a 0.5 d period: every window is masked.
        let m = mask(0.5, 0.1, 0.25, false);
        assert_eq!(
            masked_noise_factor(&lc, 2.0 / 24.0, &m, &p).to_bits(),
            whole.to_bits()
        );
        // Half the windows masked, more than 100 left: a different value.
        let m = mask(1.0, 0.1, 0.25, false);
        let f = masked_noise_factor(&lc, 2.0 / 24.0, &m, &p);
        assert_ne!(f.to_bits(), whole.to_bits());
        // ... unless the minimum asks for more windows than there are.
        let many = Params {
            noise_min_windows: lc.time.len(),
            ..Params::default()
        };
        assert_eq!(
            masked_noise_factor(&lc, 2.0 / 24.0, &m, &many).to_bits(),
            whole.to_bits()
        );
        // No usable point: 1.
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        assert_eq!(masked_noise_factor(&empty, 0.1, &m, &p), 1.0);
    }

    #[test]
    fn deep_periodic_box_raises_whole_factor_not_masked() {
        // A deep box on white noise: the windows that straddle its transits
        // spread the statistic, so the whole-curve F is above 1; without
        // them F is that of white noise.
        let p = Params::default();
        // Duty cycle 15 %: about a quarter of the 3-hour windows touch a
        // transit.
        let (period, t0, d) = (1.0, 0.3, 0.15);
        let mut lc = flat_curve(0.0, 27.0, 2.0, SIGMA, 8);
        inject_box(&mut lc, period, t0, d, 0.02);
        let dur = 3.0 / 24.0;
        let whole = noise_factor(&lc, dur, &p);
        let primary = masked_noise_factor(&lc, dur, &mask(period, t0, d, false), &p);
        let both = masked_noise_factor(&lc, dur, &mask(period, t0, d, true), &p);
        println!("whole {whole}, primary {primary}, both {both}");
        assert!(whole > 1.3, "{whole}");
        assert!((1.0..1.15).contains(&primary), "{primary}");
        assert!((1.0..1.15).contains(&both), "{both}");
    }

    /// A curve with a periodic box, through `clean_sector` with `p`.
    fn cleaned_box_curve(period: f64, t0: f64, d: f64, seed: u64, p: &Params) -> LightCurve {
        let mut lc = flat_curve(0.0, 27.0, 2.0, SIGMA, seed);
        inject_box(&mut lc, period, t0, d, 0.02);
        let raw = crate::SectorData {
            tic: 1,
            sector: 1,
            quality: vec![0; lc.time.len()],
            time: lc.time,
            flux: lc.flux,
            flux_err: lc.flux_err,
        };
        crate::prepare::clean_sector(&raw, p).expect("enough points")
    }

    /// Companion of `deep_periodic_box_raises_whole_factor_not_masked`, on
    /// the curve the engine really measures: the output of `clean_sector`.
    ///
    /// `clean_sector` divides the flux by a 1-day sliding median. A 2 %
    /// box pulls that median down by an amount that depends on how many
    /// in-transit points the window holds, so the out-of-transit flux next
    /// to each transit is lifted unevenly, and the windows the mask keeps
    /// carry part of the signal. With a period of 1.7 d (not a divisor of
    /// the window) the masked F of a 3-hour box is about 2, not 1. With a
    /// period of exactly 1 d every window holds one whole transit, the lift
    /// is the same everywhere, and the masked F stays near 1: the raw-curve
    /// test above therefore happens to describe the cleaned curve too, but
    /// only for that period. The same curves cleaned with a 30-day window
    /// (a flat trend) give a masked F near 1, which pins the cause on the
    /// detrending. Seed 8; the ranges are wide enough for the spread of
    /// seeds 8 to 11 (primary 1.90 to 2.00, both 1.44 to 2.01).
    #[test]
    fn deep_periodic_box_after_clean_sector_keeps_some_masked_noise() {
        let p = Params::default();
        let wide = Params {
            detrend_window_days: 30.0,
            ..Params::default()
        };
        let dur = 3.0 / 24.0;
        let t0 = 0.3;

        let (period, d) = (1.7, 0.2);
        let lc = cleaned_box_curve(period, t0, d, 8, &p);
        let whole = noise_factor(&lc, dur, &p);
        let primary = masked_noise_factor(&lc, dur, &mask(period, t0, d, false), &p);
        let both = masked_noise_factor(&lc, dur, &mask(period, t0, d, true), &p);
        println!("P 1.7 d, 1-day detrending: whole {whole}, primary {primary}, both {both}");
        assert!((2.2..3.0).contains(&whole), "{whole}");
        assert!((1.6..2.3).contains(&primary), "{primary}");
        assert!((1.3..2.3).contains(&both), "{both}");
        // The mask still removes most of the excess.
        assert!(primary < whole && both < whole);

        let flat = cleaned_box_curve(period, t0, d, 8, &wide);
        let primary_flat = masked_noise_factor(&flat, dur, &mask(period, t0, d, false), &p);
        println!("P 1.7 d, 30-day detrending: primary {primary_flat}");
        assert!((1.0..1.15).contains(&primary_flat), "{primary_flat}");

        let (period, d) = (1.0, 0.15);
        let lc = cleaned_box_curve(period, t0, d, 8, &p);
        let primary = masked_noise_factor(&lc, dur, &mask(period, t0, d, false), &p);
        println!("P 1 d, 1-day detrending: primary {primary}");
        assert!((1.0..1.15).contains(&primary), "{primary}");
    }
}
