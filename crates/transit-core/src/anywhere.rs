//! Secondary eclipse at any phase (engine 0.5, design note
//! `2026-12-09-engine-0.5-secondary-anywhere-and-phase-locked-design.md`).
//!
//! Inputs: the reported box `(P, t0, d)` and the cleaned curve, with the
//! weights `w = 1 / err^2` and `y = flux - median` of [`crate::bls`].
//!
//! 1. Box centres `c = k * d / (4P)`, `k = 0, 1, ...` while `c < 1`; only
//!    centres with `min(c, 1 - c) * P >= 2d` are kept (the grid).
//! 2. A point is in the box of `c` when
//!    `|((t - t0)/P - c + 0.5).rem_euclid(1) - 0.5| < d / (2P)`.
//! 3. Boxes whose weight `W` is below half the median box weight of the
//!    grid (every kept centre, empty boxes included) are skipped.
//! 4. Epoch of a point in a box: `e = floor((t - t0)/P - c + 0.5)`. Per
//!    epoch `W_e = sum w`, `H_e = sum w*y`; totals `W`, `H` (sums of the
//!    per-epoch sums in epoch order).
//! 5. Box statistic: the minimum over the epochs of
//!    `-(H - H_e) / sqrt(W - W_e)` (each epoch left out in turn); a box
//!    needs at least 2 epochs. A term with `W - W_e <= 0` or not finite
//!    is left out of the minimum.
//! 6. The result is the largest statistic over the grid (ties: the lowest
//!    centre) and its centre. [`crate::vet`] divides it by the vetting noise
//!    factor and flags `SecondaryEclipse` above `secondary_snr_max`.
//!
//! Cost. With `N` usable points, `G = 4P/d` centres and `E` epochs in the
//! span: one sort of the points by phase, `O(N log N)`; each point is
//! tested against the few boxes whose phase band holds it (about 4, the
//! boxes overlap by three quarters), `O(N)`; the per-epoch sums of every
//! box, `O(G * E)`, which is about `4 * span / d` whatever the period. Not
//! `O(G * N)`.
//!
//! The phase band of a box is located on the points sorted by
//! `((t - t0)/P).rem_euclid(1)` with a margin of [`BAND_MARGIN`]; the
//! membership itself is the literal test of point 2, so the margin only has
//! to cover the rounding difference between the two phase expressions
//! (below 1e-9 while `|t - t0| / P < 1e6`).

use crate::LightCurve;
use crate::bls::weighted;
use crate::prepare::median;

/// Phase margin around a box when locating its candidate points.
const BAND_MARGIN: f64 = 1e-6;
/// More centres than this: no result (absurd duration for the period).
const MAX_CENTRES: f64 = 1_000_000.0;
/// More `centres * epochs` than this: no result (absurd input).
const MAX_CELLS: f64 = 50_000_000.0;

/// Best box at any phase away from the primary, before the noise factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anywhere {
    /// Leave-one-epoch-out white snr of the best box.
    pub snr: f64,
    /// Its centre, in units of the period from `t0`.
    pub phase: f64,
}

/// Box of one centre: total weight and leave-one-epoch-out statistic.
struct GridBox {
    phase: f64,
    weight: f64,
    stat: Option<f64>,
}

/// The statistic of the module documentation; `None` when the box is not
/// finite and positive, no centre is kept, or no kept box has a statistic.
pub fn secondary_anywhere(
    lc: &LightCurve,
    period: f64,
    t0: f64,
    duration: f64,
) -> Option<Anywhere> {
    let valid = period > 0.0
        && period.is_finite()
        && duration > 0.0
        && duration.is_finite()
        && t0.is_finite();
    if !valid {
        return None;
    }
    let d = weighted(lc)?;
    let step = duration / (4.0 * period);
    let half = duration / (2.0 * period);
    if !(step > 0.0 && step.is_finite() && 1.0 / step <= MAX_CENTRES) {
        return None;
    }
    let mut centres: Vec<f64> = Vec::new();
    let mut k = 0.0;
    loop {
        let c = k * step;
        if c >= 1.0 {
            break;
        }
        if c.min(1.0 - c) * period >= 2.0 * duration {
            centres.push(c);
        }
        k += 1.0;
    }
    if centres.is_empty() {
        return None;
    }

    // Cycle number and phase of every point; epochs range over
    // floor(q) - 1 ..= floor(q) + 1 since |0.5 - c| <= 0.5.
    // (phase, q, w, w*y), sorted by phase (stable: ties in time order).
    let mut pts: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(d.time.len());
    let (mut q_lo, mut q_hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for ((&t, &w), &wy) in d.time.iter().zip(&d.w).zip(&d.wy) {
        let q = (t - t0) / period;
        q_lo = q_lo.min(q);
        q_hi = q_hi.max(q);
        pts.push((q.rem_euclid(1.0), q, w, wy));
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let e_base = q_lo.floor() - 1.0;
    let n_epochs = q_hi.floor() + 1.0 - e_base + 1.0;
    if !(n_epochs.is_finite() && n_epochs * centres.len() as f64 <= MAX_CELLS) {
        return None;
    }
    let n_epochs_f = n_epochs;
    let n_epochs = n_epochs as usize;

    let mut w_e = vec![0.0; n_epochs];
    let mut h_e = vec![0.0; n_epochs];
    let mut has = vec![false; n_epochs];
    let mut boxes: Vec<GridBox> = Vec::with_capacity(centres.len());
    let mut lo = 0usize;
    for &c in &centres {
        while pts.get(lo).is_some_and(|x| x.0 < c - half - BAND_MARGIN) {
            lo += 1;
        }
        w_e.fill(0.0);
        h_e.fill(0.0);
        has.fill(false);
        for &(ph, q, w, wy) in pts.get(lo..).unwrap_or(&[]) {
            if ph > c + half + BAND_MARGIN {
                break;
            }
            let v = q - c + 0.5;
            if (v.rem_euclid(1.0) - 0.5).abs() >= half {
                continue;
            }
            let e = v.floor() - e_base;
            if !(e >= 0.0 && e < n_epochs_f) {
                continue;
            }
            let e = e as usize;
            if let (Some(we), Some(he), Some(hs)) = (w_e.get_mut(e), h_e.get_mut(e), has.get_mut(e))
            {
                *we += w;
                *he += wy;
                *hs = true;
            }
        }
        boxes.push(leave_one_out(c, &w_e, &h_e, &has));
    }

    let mut weights: Vec<f64> = boxes.iter().map(|b| b.weight).collect();
    let floor = median(&mut weights) / 2.0;
    let mut best: Option<Anywhere> = None;
    for b in &boxes {
        if b.weight < floor {
            continue;
        }
        if let Some(s) = b.stat
            && best.is_none_or(|x| s > x.snr)
        {
            best = Some(Anywhere {
                snr: s,
                phase: b.phase,
            });
        }
    }
    best
}

/// Totals and the leave-one-epoch-out minimum of one box (points 4 and 5).
fn leave_one_out(phase: f64, w_e: &[f64], h_e: &[f64], has: &[bool]) -> GridBox {
    let (mut w, mut h) = (0.0, 0.0);
    let mut n = 0usize;
    for ((&we, &he), &hs) in w_e.iter().zip(h_e).zip(has) {
        if hs {
            w += we;
            h += he;
            n += 1;
        }
    }
    let mut stat: Option<f64> = None;
    if n >= 2 {
        for ((&we, &he), &hs) in w_e.iter().zip(h_e).zip(has) {
            if !hs {
                continue;
            }
            let rest = w - we;
            if rest.is_nan() || rest <= 0.0 {
                continue;
            }
            let s = -(h - he) / rest.sqrt();
            if s.is_finite() && stat.is_none_or(|m| s < m) {
                stat = Some(s);
            }
        }
    }
    GridBox {
        phase,
        weight: w,
        stat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{flat_curve, inject_box};

    const START: f64 = 1325.0;
    const SIGMA: f64 = 5e-4;
    const PERIOD: f64 = 3.1;
    const T0: f64 = 1326.0;
    const DUR: f64 = 0.125;

    fn curve(seed: u64) -> LightCurve {
        flat_curve(START, 27.0, 2.0, SIGMA, seed)
    }

    fn keep(lc: &LightCurve, f: impl Fn(f64) -> bool) -> LightCurve {
        let idx: Vec<usize> = (0..lc.time.len()).filter(|&i| f(lc.time[i])).collect();
        LightCurve {
            time: idx.iter().map(|&i| lc.time[i]).collect(),
            flux: idx.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: idx.iter().map(|&i| lc.flux_err[i]).collect(),
        }
    }

    /// The statistic computed the slow way: every centre against every
    /// point, in time order; `loo = false` gives the plain box snr.
    fn brute(
        lc: &LightCurve,
        period: f64,
        t0: f64,
        dur: f64,
        loo: bool,
        rule: bool,
    ) -> Option<Anywhere> {
        let d = weighted(lc)?;
        let (step, half) = (dur / (4.0 * period), dur / (2.0 * period));
        let mut boxes = Vec::new();
        let mut k = 0.0;
        while k * step < 1.0 {
            let c = k * step;
            k += 1.0;
            if c.min(1.0 - c) * period < 2.0 * dur {
                continue;
            }
            let mut per: Vec<(i64, f64, f64)> = Vec::new();
            for ((&t, &w), &wy) in d.time.iter().zip(&d.w).zip(&d.wy) {
                let v = (t - t0) / period - c + 0.5;
                if (v.rem_euclid(1.0) - 0.5).abs() < half {
                    let e = v.floor() as i64;
                    match per.iter_mut().find(|x| x.0 == e) {
                        Some(x) => {
                            x.1 += w;
                            x.2 += wy;
                        }
                        None => per.push((e, w, wy)),
                    }
                }
            }
            let w: f64 = per.iter().map(|x| x.1).sum();
            let h: f64 = per.iter().map(|x| x.2).sum();
            let stat = if !loo {
                (w > 0.0).then(|| -h / w.sqrt())
            } else if per.len() >= 2 {
                per.iter()
                    .map(|x| -(h - x.2) / (w - x.1).sqrt())
                    .min_by(|a, b| a.total_cmp(b))
            } else {
                None
            };
            boxes.push((c, w, stat));
        }
        let mut ws: Vec<f64> = boxes.iter().map(|b| b.1).collect();
        let floor = if rule { median(&mut ws) / 2.0 } else { 0.0 };
        let mut best: Option<Anywhere> = None;
        for (c, w, s) in boxes {
            if let Some(s) = s.filter(|_| w >= floor)
                && best.is_none_or(|b| s > b.snr)
            {
                best = Some(Anywhere { snr: s, phase: c });
            }
        }
        best
    }

    #[test]
    fn eccentric_secondary_at_phase_0_27_is_found() {
        let mut lc = curve(1);
        inject_box(&mut lc, PERIOD, T0, DUR, 0.02);
        inject_box(&mut lc, PERIOD, T0 + 0.27 * PERIOD, DUR, 0.001);
        let a = secondary_anywhere(&lc, PERIOD, T0, DUR).unwrap();
        println!("{a:?}");
        assert!((a.phase - 0.27).abs() <= DUR / PERIOD / 4.0, "{a:?}");
        assert!(a.snr > 10.0, "{a:?}");
        // Same numbers as the slow version.
        let b = brute(&lc, PERIOD, T0, DUR, true, true).unwrap();
        assert_eq!(a.phase.to_bits(), b.phase.to_bits());
        assert!((a.snr - b.snr).abs() < 1e-9 * b.snr, "{a:?} {b:?}");
    }

    #[test]
    fn grid_matches_the_slow_version_on_noise_and_gaps() {
        for seed in 2..6 {
            let lc = keep(&curve(seed), |t| !(1338.0..1339.5).contains(&t));
            for (period, t0, dur) in [
                (PERIOD, T0, DUR),
                (0.77, 1325.3, 1.0 / 24.0),
                (9.4, 1330.0, 0.25),
            ] {
                let a = secondary_anywhere(&lc, period, t0, dur).unwrap();
                let b = brute(&lc, period, t0, dur, true, true).unwrap();
                assert_eq!(a.phase.to_bits(), b.phase.to_bits(), "{seed} {period}");
                assert!((a.snr - b.snr).abs() < 1e-9 * b.snr.abs().max(1.0));
            }
        }
    }

    #[test]
    fn planet_on_a_flat_star_stays_low() {
        for seed in 10..20 {
            let mut lc = curve(seed);
            inject_box(&mut lc, PERIOD, T0, DUR, 0.005);
            let a = secondary_anywhere(&lc, PERIOD, T0, DUR).unwrap();
            assert!(a.snr < 5.0, "seed {seed}: {a:?}");
            // Centres at least 2 durations from the primary.
            assert!(a.phase.min(1.0 - a.phase) * PERIOD >= 2.0 * DUR, "{a:?}");
        }
    }

    #[test]
    fn single_dip_near_a_gap_is_left_out() {
        // One deep dip at phase 0.3 of epoch 5, the last epoch before a
        // gap: the plain box snr is high, leaving its epoch out removes it.
        let mut lc = curve(21);
        inject_box(&mut lc, PERIOD, T0, DUR, 0.005);
        let t_dip = T0 + 5.3 * PERIOD;
        inject_box(&mut lc, 1000.0, t_dip, DUR, 0.004);
        let lc = keep(&lc, |t| !(t_dip + 0.2..t_dip + 2.0).contains(&t));
        let plain = brute(&lc, PERIOD, T0, DUR, false, true).unwrap();
        assert!(
            plain.snr > 8.0 && (plain.phase - 0.3).abs() < 0.02,
            "{plain:?}"
        );
        let a = secondary_anywhere(&lc, PERIOD, T0, DUR).unwrap();
        println!("plain {plain:?} loo {a:?}");
        assert!(a.snr < 5.0, "{a:?}");
    }

    #[test]
    fn a_box_needs_two_epochs() {
        // Period longer than the span: one epoch per box, nothing.
        let mut lc = curve(22);
        inject_box(&mut lc, 40.0, 1330.0, DUR, 0.01);
        inject_box(&mut lc, 40.0, 1340.0, DUR, 0.01);
        assert_eq!(secondary_anywhere(&lc, 40.0, 1330.0, DUR), None);
    }

    #[test]
    fn light_boxes_are_skipped() {
        // Phases 0.30 +- 2 half-widths hold almost no points except an
        // island of 0.2 half-width at 0.30 with a deep dip in every epoch:
        // every box touching the island holds well under half the median
        // weight.
        let (period, t0, dur) = (PERIOD, T0, DUR);
        let half = dur / (2.0 * period);
        let mut lc = curve(23);
        inject_box(&mut lc, period, t0 + 0.30 * period, 0.2 * dur, 0.01);
        let ph = |t: f64| ((t - t0) / period).rem_euclid(1.0) - 0.30;
        let lc = keep(&lc, |t| {
            ph(t).abs() >= 2.0 * half || ph(t).abs() < 0.1 * half
        });
        let a = secondary_anywhere(&lc, period, t0, dur).unwrap();
        assert!((a.phase - 0.30).abs() > half, "{a:?}");
        assert!(a.snr < 5.0, "{a:?}");
        assert_eq!(brute(&lc, period, t0, dur, true, true), Some(a));
        // Without the weight rule the island would win.
        let island = brute(&lc, period, t0, dur, true, false).unwrap();
        assert!(
            (island.phase - 0.30).abs() < half && island.snr > 5.0,
            "{island:?}"
        );
    }

    #[test]
    fn hostile_inputs_give_none_or_finite_values() {
        let mut lc = curve(24);
        inject_box(&mut lc, PERIOD, T0, DUR, 0.01);
        // NaN flux and zero errors are not usable points.
        lc.flux[100] = f64::NAN;
        lc.flux_err[200] = 0.0;
        lc.flux_err[300] = f64::NAN;
        let a = secondary_anywhere(&lc, PERIOD, T0, DUR).unwrap();
        assert!(a.snr.is_finite() && a.phase.is_finite());
        for (period, t0, dur) in [
            (f64::NAN, T0, DUR),
            (PERIOD, f64::NAN, DUR),
            (PERIOD, T0, 0.0),
            (0.0, T0, DUR),
            (-1.0, T0, DUR),
            (PERIOD, T0, f64::INFINITY),
            (f64::INFINITY, T0, DUR),
            // d > P/4: no centre is 2 durations from the primary
            (PERIOD, T0, 0.26 * PERIOD),
            // absurd grids
            (PERIOD, T0, 1e-12),
            (1e-9, T0, 1e-11),
            (PERIOD, 1e300, DUR),
        ] {
            assert_eq!(
                secondary_anywhere(&lc, period, t0, dur),
                None,
                "{period} {t0} {dur}"
            );
        }
        // d = P/4 exactly: only the centre 0.5.
        let quarter = secondary_anywhere(&lc, 3.2, T0, 0.8).unwrap();
        assert_eq!(quarter.phase, 0.5);
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        assert_eq!(secondary_anywhere(&empty, PERIOD, T0, DUR), None);
        let nan = LightCurve {
            time: lc.time.clone(),
            flux: vec![f64::NAN; lc.time.len()],
            flux_err: lc.flux_err.clone(),
        };
        assert_eq!(secondary_anywhere(&nan, PERIOD, T0, DUR), None);
        let zero = LightCurve {
            time: lc.time.clone(),
            flux: lc.flux.clone(),
            flux_err: vec![0.0; lc.time.len()],
        };
        assert_eq!(secondary_anywhere(&zero, PERIOD, T0, DUR), None);
    }
}
