//! Variation locked to the orbit (engine 0.5, design note
//! `2026-12-09-engine-0.5-secondary-anywhere-and-phase-locked-design.md`).
//!
//! Ellipsoidal variation, reflection and spots synchronised with the orbit
//! repeat at the period of the eclipses; the sliding median of the cleaning
//! removes them, so the rule reads the normalised curve before the
//! detrending ([`crate::prepare::Prepared::normalised`]). Inputs: that
//! curve (usable points: finite time and flux, finite positive weight
//! `w = 1 / err^2`) and the reported box `(P, t0, d)` with its depth.
//!
//! 1. Phase `phi = ((t - t0)/P).rem_euclid(1)`. Points with
//!    `min(phi, 1 - phi) < d/P` or `|phi - 0.5| < d/P` are left out of the
//!    bins.
//! 2. The curve is split at its largest gap (the first largest step between
//!    consecutive usable points) into two parts. `phase_locked_bins` equal
//!    phase bins, bin `min(floor(phi * bins), bins - 1)`; weighted means of
//!    the flux per bin for each part and for both together (pooled).
//! 3. The rule is evaluated only when every pooled bin holds a point and
//!    `cycles = min(span of each part) / P >= phase_locked_min_cycles`
//!    (spans over all usable points of the part).
//! 4. `corr`: Pearson correlation of the two parts' bin means over the bins
//!    filled in both, which must be at least `phase_locked_min_common_bins`;
//!    0 when either part's means are all equal.
//! 5. `amp`: largest minus smallest pooled mean. `PhaseLocked` when
//!    `corr >= phase_locked_corr_min` and
//!    `amp >= phase_locked_amp_ratio_min * depth`.
//!
//! Cost `O(N + bins)`. Sums run in point order, then in bin order.

use crate::{LightCurve, Params};

/// Correlation and amplitude of the rule, and its verdict.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaseLock {
    pub corr: f64,
    pub amplitude: f64,
    pub flagged: bool,
}

/// Per-bin sums `(sum w, sum w*flux)`.
type Bins = Vec<(f64, f64)>;

/// The rule of the module documentation on the normalised curve `lc`;
/// `None` when it cannot be evaluated (box not finite and positive, fewer
/// than 2 bins or more bins than usable points, a pooled bin empty, too
/// few cycles or too few common bins).
pub fn phase_locked(
    lc: &LightCurve,
    period: f64,
    t0: f64,
    duration: f64,
    depth: f64,
    p: &Params,
) -> Option<PhaseLock> {
    let valid = period > 0.0
        && period.is_finite()
        && duration > 0.0
        && duration.is_finite()
        && t0.is_finite();
    if !valid {
        return None;
    }
    // Usable points, in the curve's order.
    let mut pts: Vec<(f64, f64, f64)> = Vec::with_capacity(lc.time.len());
    for ((&t, &f), &e) in lc.time.iter().zip(&lc.flux).zip(&lc.flux_err) {
        let w = 1.0 / (e * e);
        if t.is_finite() && f.is_finite() && w.is_finite() && w > 0.0 {
            pts.push((t, f, w));
        }
    }
    let nb = p.phase_locked_bins;
    if nb < 2 || nb > pts.len() {
        return None;
    }

    // The largest gap: the first largest step.
    let mut split = 0usize;
    let mut widest = f64::NEG_INFINITY;
    for (i, pair) in pts.windows(2).enumerate() {
        if let [a, b] = pair {
            let step = b.0 - a.0;
            if step > widest {
                widest = step;
                split = i + 1;
            }
        }
    }
    let (first, second) = pts.split_at(split);
    let span = |part: &[(f64, f64, f64)]| match (part.first(), part.last()) {
        (Some(a), Some(b)) => b.0 - a.0,
        _ => 0.0,
    };
    let cycles = span(first).min(span(second)) / period;
    let min = p.phase_locked_min_cycles;
    if cycles.is_nan() || min.is_nan() || cycles < min {
        return None;
    }

    let edge = duration / period;
    let nb_f = nb as f64;
    let mut parts: [Bins; 2] = [vec![(0.0, 0.0); nb], vec![(0.0, 0.0); nb]];
    let mut pooled: Bins = vec![(0.0, 0.0); nb];
    for (k, part) in [first, second].iter().enumerate() {
        for &(t, f, w) in part.iter() {
            let phi = ((t - t0) / period).rem_euclid(1.0);
            if phi.min(1.0 - phi) < edge || (phi - 0.5).abs() < edge {
                continue;
            }
            let b = (phi * nb_f).floor().min(nb_f - 1.0);
            if b.is_nan() || b < 0.0 {
                continue;
            }
            let b = b as usize;
            for bins in [parts.get_mut(k), Some(&mut pooled)].into_iter().flatten() {
                if let Some(x) = bins.get_mut(b) {
                    x.0 += w;
                    x.1 += w * f;
                }
            }
        }
    }

    // Pooled means: every bin filled.
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &(w, h) in &pooled {
        if w.is_nan() || w <= 0.0 {
            return None;
        }
        let m = h / w;
        lo = lo.min(m);
        hi = hi.max(m);
    }
    let amplitude = hi - lo;

    let [a, b] = &parts;
    let common: Vec<(f64, f64)> = a
        .iter()
        .zip(b)
        .filter(|(x, y)| x.0 > 0.0 && y.0 > 0.0)
        .map(|(x, y)| (x.1 / x.0, y.1 / y.0))
        .collect();
    if common.len() < p.phase_locked_min_common_bins || common.len() < 2 {
        return None;
    }
    let n = common.len() as f64;
    let (mut sa, mut sb) = (0.0, 0.0);
    for &(x, y) in &common {
        sa += x;
        sb += y;
    }
    let (ma, mb) = (sa / n, sb / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for &(x, y) in &common {
        let (dx, dy) = (x - ma, y - mb);
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    let den = (sxx * syy).sqrt();
    let corr = if den > 0.0 { sxy / den } else { 0.0 };
    if !(corr.is_finite() && amplitude.is_finite()) {
        return None;
    }
    let flagged =
        corr >= p.phase_locked_corr_min && amplitude >= p.phase_locked_amp_ratio_min * depth;
    Some(PhaseLock {
        corr,
        amplitude,
        flagged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{flat_curve, inject_box, wave};

    const SIGMA: f64 = 5e-4;
    const PERIOD: f64 = 2.3;
    const T0: f64 = 1326.0;
    const DUR: f64 = 0.125;
    const DEPTH: f64 = 0.01;

    /// Two orbits of 12.5 d with a 1.5 d gap, 2-min cadence.
    fn two_orbits(seed: u64) -> LightCurve {
        let lc = flat_curve(1325.0, 27.0, 2.0, SIGMA, seed);
        keep(&lc, |t| !(1337.5..1339.0).contains(&t))
    }

    fn keep(lc: &LightCurve, f: impl Fn(f64) -> bool) -> LightCurve {
        let idx: Vec<usize> = (0..lc.time.len()).filter(|&i| f(lc.time[i])).collect();
        LightCurve {
            time: idx.iter().map(|&i| lc.time[i]).collect(),
            flux: idx.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: idx.iter().map(|&i| lc.flux_err[i]).collect(),
        }
    }

    /// Ellipsoidal-like modulation: `-a cos(4 pi phase)` (two minima per
    /// orbit, at the eclipses), from [`wave`]; only where `on(t)`.
    fn modulate(lc: &mut LightCurve, a: f64, on: impl Fn(f64) -> bool) {
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            if on(*t) {
                let x = 2.0 * (t - T0) / PERIOD;
                *f -= a * wave(x + 0.25);
            }
        }
    }

    /// Box eclipses of `DEPTH` and an ellipsoidal modulation of
    /// semi-amplitude `a` (peak to peak `2a`; about `1.5a` once binned
    /// without the eclipse phases).
    fn eb(seed: u64, a: f64) -> LightCurve {
        let mut lc = two_orbits(seed);
        inject_box(&mut lc, PERIOD, T0, DUR, DEPTH);
        modulate(&mut lc, a, |_| true);
        lc
    }

    fn run(lc: &LightCurve) -> Option<PhaseLock> {
        phase_locked(lc, PERIOD, T0, DUR, DEPTH, &Params::default())
    }

    #[test]
    fn ellipsoidal_modulation_across_both_orbits_is_flagged() {
        // Binned peak to peak about 0.006 >= 0.5 * 0.01.
        let r = run(&eb(1, 0.004)).unwrap();
        println!("{r:?}");
        assert!(r.corr > 0.95, "{r:?}");
        assert!(r.amplitude > 0.0055 && r.amplitude < 0.008, "{r:?}");
        assert!(r.flagged);
    }

    #[test]
    fn reflection_at_the_period_is_flagged() {
        // One maximum per orbit, at phase 0.5: `-a cos(2 pi phase)`.
        let mut lc = two_orbits(15);
        inject_box(&mut lc, PERIOD, T0, DUR, DEPTH);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f -= 0.004 * wave((t - T0) / PERIOD + 0.25);
        }
        let r = run(&lc).unwrap();
        println!("{r:?}");
        assert!(r.corr > 0.95 && r.amplitude > 0.005 && r.flagged, "{r:?}");
    }

    #[test]
    fn planet_on_a_flat_star_is_not_flagged() {
        for seed in 2..8 {
            let mut lc = two_orbits(seed);
            inject_box(&mut lc, PERIOD, T0, DUR, DEPTH);
            let r = run(&lc).unwrap();
            assert!(!r.flagged, "seed {seed}: {r:?}");
            assert!(r.amplitude < 0.5 * DEPTH, "{r:?}");
        }
    }

    #[test]
    fn modulation_in_one_orbit_only_is_not_flagged() {
        let mut lc = two_orbits(9);
        inject_box(&mut lc, PERIOD, T0, DUR, DEPTH);
        modulate(&mut lc, 0.01, |t| t < 1337.5);
        let r = run(&lc).unwrap();
        println!("{r:?}");
        // Large pooled amplitude, but the second orbit is flat: no
        // correlation.
        assert!(r.amplitude >= 0.5 * DEPTH, "{r:?}");
        assert!(r.corr < 0.8, "{r:?}");
        assert!(!r.flagged);
    }

    #[test]
    fn amplitude_just_below_the_ratio_is_not_flagged() {
        let lc = eb(10, 0.004);
        let r = run(&lc).unwrap();
        assert!(r.flagged);
        // The same curve against a deeper box: amp / depth just under 0.5.
        let depth = r.amplitude / 0.5 * 1.0001;
        let p = Params::default();
        let below = phase_locked(&lc, PERIOD, T0, DUR, depth, &p).unwrap();
        assert_eq!(below.amplitude.to_bits(), r.amplitude.to_bits());
        assert!(!below.flagged);
        let at = phase_locked(&lc, PERIOD, T0, DUR, r.amplitude / 0.5, &p).unwrap();
        assert!(at.flagged);
        // Correlation threshold: just above the measured value.
        let strict = Params {
            phase_locked_corr_min: r.corr + 1e-12,
            ..Params::default()
        };
        assert!(
            !phase_locked(&lc, PERIOD, T0, DUR, DEPTH, &strict)
                .unwrap()
                .flagged
        );
    }

    #[test]
    fn fewer_than_two_cycles_cannot_be_evaluated() {
        // Period 7 d: each orbit of 12.5 d holds 1.8 cycles.
        let mut lc = two_orbits(11);
        inject_box(&mut lc, 7.0, T0, DUR, DEPTH);
        assert_eq!(
            phase_locked(&lc, 7.0, T0, DUR, DEPTH, &Params::default()),
            None
        );
        // One part much shorter than the other: the shorter one counts.
        let short = keep(&eb(12, 0.004), |t| !(1329.0..=1339.0).contains(&t));
        assert_eq!(run(&short), None);
        let loose = Params {
            phase_locked_min_cycles: 1.5,
            ..Params::default()
        };
        assert!(phase_locked(&short, PERIOD, T0, DUR, DEPTH, &loose).is_some());
    }

    #[test]
    fn empty_bins_cannot_be_evaluated() {
        // A pooled bin without points: phases 0.59 to 0.71 removed.
        let lc = eb(13, 0.004);
        let ph = |t: f64| ((t - T0) / PERIOD).rem_euclid(1.0);
        let holed = keep(&lc, |t| !(0.59..0.71).contains(&ph(t)));
        assert_eq!(run(&holed), None);
        // Bins empty in one part only: fewer than 6 common bins.
        let one = keep(&lc, |t| t < 1337.5 || (0.0..0.45).contains(&ph(t)));
        assert_eq!(run(&one), None);
        let five = Params {
            phase_locked_min_common_bins: 3,
            ..Params::default()
        };
        assert!(phase_locked(&one, PERIOD, T0, DUR, DEPTH, &five).is_some());
    }

    #[test]
    fn hostile_inputs_give_none_or_finite_values() {
        let p = Params::default();
        let mut lc = eb(14, 0.004);
        lc.flux[100] = f64::NAN;
        lc.flux_err[200] = 0.0;
        lc.flux_err[300] = f64::NAN;
        lc.time[400] = f64::NAN;
        let r = run(&lc).unwrap();
        assert!(r.corr.is_finite() && r.amplitude.is_finite() && r.flagged);
        for (period, t0, dur) in [
            (f64::NAN, T0, DUR),
            (PERIOD, f64::INFINITY, DUR),
            (0.0, T0, DUR),
            (PERIOD, T0, -1.0),
            // P larger than the span
            (40.0, T0, DUR),
            // d >= P/4: every point is near an eclipse
            (PERIOD, T0, PERIOD / 4.0),
        ] {
            assert_eq!(
                phase_locked(&lc, period, t0, dur, DEPTH, &p),
                None,
                "{period} {dur}"
            );
        }
        for bins in [0, 1, usize::MAX, lc.time.len() + 1] {
            let q = Params {
                phase_locked_bins: bins,
                ..Params::default()
            };
            assert_eq!(
                phase_locked(&lc, PERIOD, T0, DUR, DEPTH, &q),
                None,
                "{bins}"
            );
        }
        let nan = Params {
            phase_locked_min_cycles: f64::NAN,
            ..Params::default()
        };
        assert_eq!(phase_locked(&lc, PERIOD, T0, DUR, DEPTH, &nan), None);
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        assert_eq!(phase_locked(&empty, PERIOD, T0, DUR, DEPTH, &p), None);
        let zero = LightCurve {
            flux_err: vec![0.0; lc.time.len()],
            ..lc.clone()
        };
        assert_eq!(phase_locked(&zero, PERIOD, T0, DUR, DEPTH, &p), None);
        // A constant curve: correlation 0, no flag.
        let flat = LightCurve {
            flux: vec![1.0; lc.time.len()],
            ..lc.clone()
        };
        let r = phase_locked(&flat, PERIOD, T0, DUR, DEPTH, &p).unwrap();
        assert_eq!((r.corr, r.amplitude, r.flagged), (0.0, 0.0, false));
    }
}
