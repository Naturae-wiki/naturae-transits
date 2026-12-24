//! Checks on a periodic signal: transit count, odd/even depths, secondary
//! eclipse, shape, gap coverage and depth. Depths are measured against the
//! median level with the weights of [`crate::bls`]. `odd_depth` and
//! `even_depth` pool every in-box point of each parity; `odd_even_sigma` is
//! the leave-one-event-out minimum of [`odd_even_loo`], over the events of
//! [`crate::events`]. `odd_even_sigma` and `secondary_snr` are divided by
//! the vetting noise factor of the box (`vetting_noise`: of the whole
//! curve, or masked; a factor that is not finite and positive counts as 1
//! there); the detection `snr` by the detection factor. `TooDeep`
//! fires when the box depth, or the depth of the deepest event with
//! `cover >= event_cover_min` ([`max_event_depth`]), exceeds `depth_max`.
//!
//! Engine 0.5 adds two rules, each on or off: with `secondary_anywhere`,
//! the best box at any phase away from the primary ([`crate::anywhere`]),
//! divided by the same vetting factor, also raises `SecondaryEclipse`
//! above `secondary_snr_max`; with `phase_locked`, a variation of the
//! normalised curve locked to the orbit ([`crate::phase_locked`]) raises
//! `PhaseLocked`. A rule that is off leaves its fields `None`.

use crate::anywhere::secondary_anywhere;
use crate::bls::{BlsPeak, box_fit, box_stats, weighted};
use crate::events::{Event, events};
use crate::phase_locked::phase_locked;
use crate::{Flag, LightCurve, Params, PeriodicSignal};

/// Epochs at or above this count are not scanned for gaps (absurd input).
const MAX_EPOCHS: f64 = 1_000_000.0;

/// Metrics of a signal; neutral values for degenerate input.
struct Metrics {
    n_transits: u32,
    odd_depth: f64,
    even_depth: f64,
    odd_even_sigma: f64,
    secondary_depth: f64,
    secondary_snr: f64,
    shape_ratio: f64,
    gap_fraction: f64,
    max_event_depth: f64,
}

impl Metrics {
    fn neutral() -> Self {
        Self {
            n_transits: 0,
            odd_depth: 0.0,
            even_depth: 0.0,
            odd_even_sigma: 0.0,
            secondary_depth: 0.0,
            secondary_snr: 0.0,
            shape_ratio: 1.0,
            gap_fraction: 0.0,
            max_event_depth: 0.0,
        }
    }
}

/// Runs the checks on the peak found by the box search. `lc` is the
/// cleaned curve, `normalised` the curve before detrending (input of the
/// `PhaseLocked` rule; `None` leaves the rule unevaluated). `peak` holds
/// the white statistics; the reported `snr` is `peak.snr / noise_factor`,
/// and `odd_even_sigma`, `secondary_snr` and `secondary_anywhere_snr` are
/// divided by `vetting_noise_factor`.
pub fn vet_periodic(
    sector: u16,
    lc: &LightCurve,
    normalised: Option<&LightCurve>,
    peak: &BlsPeak,
    noise_factor: f64,
    vetting_noise_factor: f64,
    p: &Params,
) -> PeriodicSignal {
    let mut m = metrics(lc, peak, p);
    let f = if vetting_noise_factor > 0.0 && vetting_noise_factor.is_finite() {
        vetting_noise_factor
    } else {
        1.0
    };
    m.odd_even_sigma /= f;
    m.secondary_snr /= f;
    let anywhere = if p.secondary_anywhere {
        secondary_anywhere(lc, peak.period, peak.t0, peak.duration)
    } else {
        None
    };
    let anywhere_snr = anywhere.map(|a| a.snr / f);
    let locked = match normalised {
        Some(n) if p.phase_locked => {
            phase_locked(n, peak.period, peak.t0, peak.duration, peak.depth, p)
        }
        _ => None,
    };
    let mut flags = Vec::new();
    if m.odd_even_sigma > p.odd_even_sigma_max {
        flags.push(Flag::OddEvenMismatch);
    }
    if m.secondary_snr > p.secondary_snr_max
        || anywhere_snr.is_some_and(|s| s > p.secondary_snr_max)
    {
        flags.push(Flag::SecondaryEclipse);
    }
    if m.shape_ratio > p.shape_ratio_max {
        flags.push(Flag::VShaped);
    }
    if peak.depth > p.depth_max || m.max_event_depth > p.depth_max {
        flags.push(Flag::TooDeep);
    }
    if m.gap_fraction > p.gap_fraction_max {
        flags.push(Flag::NearGaps);
    }
    if m.n_transits < p.min_transits {
        flags.push(Flag::FewTransits);
    }
    if locked.is_some_and(|l| l.flagged) {
        flags.push(Flag::PhaseLocked);
    }
    PeriodicSignal {
        sector,
        period_days: peak.period,
        t0_btjd: peak.t0,
        duration_days: peak.duration,
        depth: peak.depth,
        depth_err: peak.depth_err,
        snr: peak.snr / noise_factor,
        snr_white: peak.snr,
        noise_factor,
        vetting_noise_factor,
        sde: peak.sde,
        n_transits: m.n_transits,
        odd_depth: m.odd_depth,
        even_depth: m.even_depth,
        odd_even_sigma: m.odd_even_sigma,
        secondary_depth: m.secondary_depth,
        secondary_snr: m.secondary_snr,
        shape_ratio: m.shape_ratio,
        gap_fraction: m.gap_fraction,
        max_event_depth: m.max_event_depth,
        secondary_anywhere_snr: anywhere_snr,
        secondary_anywhere_phase: anywhere.map(|a| a.phase),
        phase_locked_corr: locked.map(|l| l.corr),
        phase_locked_amplitude: locked.map(|l| l.amplitude),
        flags,
        joint_sectors: Vec::new(),
    }
}

fn metrics(lc: &LightCurve, peak: &BlsPeak, p: &Params) -> Metrics {
    let (period, t0, duration) = (peak.period, peak.t0, peak.duration);
    let valid = period > 0.0
        && period.is_finite()
        && duration > 0.0
        && duration.is_finite()
        && t0.is_finite();
    let Some(d) = weighted(lc).filter(|_| valid) else {
        return Metrics::neutral();
    };
    let half = duration / 2.0;
    let mut m = Metrics::neutral();

    // In-transit sums: all, odd epochs, even epochs, central quarter.
    let (mut all_w, mut all_h) = (0.0, 0.0);
    let (mut odd_w, mut odd_h) = (0.0, 0.0);
    let (mut even_w, mut even_h) = (0.0, 0.0);
    let (mut core_w, mut core_h) = (0.0, 0.0);
    let mut epochs: Vec<i64> = Vec::new();
    for ((&t, &w), &wy) in d.time.iter().zip(&d.w).zip(&d.wy) {
        let x = t - t0 + half;
        let u = x.rem_euclid(period);
        if u >= duration {
            continue;
        }
        let epoch = (x / period).floor() as i64;
        epochs.push(epoch);
        all_w += w;
        all_h += wy;
        if epoch.rem_euclid(2) == 1 {
            odd_w += w;
            odd_h += wy;
        } else {
            even_w += w;
            even_h += wy;
        }
        if (u - half).abs() < duration / 4.0 {
            core_w += w;
            core_h += wy;
        }
    }

    epochs.sort_unstable();
    let mut n = 0u32;
    let mut i = 0;
    while i < epochs.len() {
        let mut j = i;
        while epochs.get(j) == epochs.get(i) {
            j += 1;
        }
        if j - i >= 3 {
            n += 1;
        }
        i = j;
    }
    m.n_transits = n;

    if let (Some((od, _)), Some((ed, _))) = (box_fit(odd_w, odd_h), box_fit(even_w, even_h)) {
        m.odd_depth = od;
        m.even_depth = ed;
    }
    let ev = events(lc, period, t0, duration, p);
    m.odd_even_sigma = odd_even_loo(&ev);
    m.max_event_depth = max_event_depth(&ev, p);

    let (sd, se) = box_stats(lc, period, t0 + period / 2.0, duration);
    m.secondary_depth = sd;
    m.secondary_snr = sd / se;

    if let (Some((full, _)), Some((core, _))) = (box_fit(all_w, all_h), box_fit(core_w, core_h))
        && full > 0.0
    {
        m.shape_ratio = core / full;
    }

    m.gap_fraction = gap_fraction(lc, period, t0, duration, p);
    m
}

/// Depth of the deepest event with `cover >= event_cover_min` and a finite
/// depth; 0 when there is none.
pub(crate) fn max_event_depth(events: &[Event], p: &Params) -> f64 {
    let mut deepest: Option<f64> = None;
    for e in events {
        if e.cover >= p.event_cover_min
            && e.depth.is_finite()
            && deepest.is_none_or(|d| e.depth > d)
        {
            deepest = Some(e.depth);
        }
    }
    deepest.unwrap_or(0.0)
}

/// Odd/even sigma without each event in turn, the smallest of them:
/// for every event, `|odd - even| / sqrt(err_odd^2 + err_even^2)` over the
/// other events (sums of `w` and `w*y` per parity, parity
/// `epoch.rem_euclid(2)`). 0 when there is no event, when removing some
/// event leaves a parity without weight, or when a sigma is not finite.
pub(crate) fn odd_even_loo(events: &[Event]) -> f64 {
    let mut min = f64::INFINITY;
    for skip in 0..events.len() {
        let (mut odd_w, mut odd_h) = (0.0, 0.0);
        let (mut even_w, mut even_h) = (0.0, 0.0);
        for (k, e) in events.iter().enumerate() {
            if k == skip {
                continue;
            }
            if e.epoch.rem_euclid(2) == 1 {
                odd_w += e.w;
                odd_h += e.h;
            } else {
                even_w += e.w;
                even_h += e.h;
            }
        }
        let (Some((od, oe)), Some((ed, ee))) = (box_fit(odd_w, odd_h), box_fit(even_w, even_h))
        else {
            return 0.0;
        };
        let sigma = (od - ed).abs() / (oe * oe + ee * ee).sqrt();
        if !sigma.is_finite() {
            return 0.0;
        }
        if sigma < min {
            min = sigma;
        }
    }
    if min.is_finite() { min } else { 0.0 }
}

/// Share of epochs inside the time span whose transit window is near a gap.
fn gap_fraction(lc: &LightCurve, period: f64, t0: f64, duration: f64, p: &Params) -> f64 {
    let (Some(&first), Some(&last)) = (lc.time.first(), lc.time.last()) else {
        return 0.0;
    };
    let k_lo = ((first - t0) / period).floor();
    let k_hi = ((last - t0) / period).floor();
    if !(k_lo.is_finite() && k_hi.is_finite() && k_hi - k_lo < MAX_EPOCHS) {
        return 0.0;
    }
    let (mut total, mut near) = (0u32, 0u32);
    let mut k = k_lo;
    while k <= k_hi {
        let centre = t0 + k * period;
        if centre >= first && centre <= last {
            total += 1;
            if has_gap_near(lc, centre, duration, p) {
                near += 1;
            }
        }
        k += 1.0;
    }
    if total == 0 {
        0.0
    } else {
        near as f64 / total as f64
    }
}

/// True if two consecutive points more than `gap_hours` apart exist with
/// either of them inside `[t_center - half_width, t_center + half_width]`,
/// or if that interval holds no point, or reaches outside the curve.
pub fn has_gap_near(lc: &LightCurve, t_center: f64, half_width: f64, p: &Params) -> bool {
    let (Some(&first), Some(&last)) = (lc.time.first(), lc.time.last()) else {
        return true;
    };
    let (lo, hi) = (t_center - half_width, t_center + half_width);
    if !(lo.is_finite() && hi.is_finite()) || lo < first || hi > last {
        return true;
    }
    let gap = p.gap_hours / 24.0;
    let mut any = false;
    let mut prev: Option<f64> = None;
    for &t in &lc.time {
        let inside = t >= lo && t <= hi;
        any |= inside;
        if let Some(q) = prev
            && t - q > gap
            && (inside || (q >= lo && q <= hi))
        {
            return true;
        }
        prev = Some(t);
    }
    !any
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{flat_curve, inject_box};

    const START: f64 = 1325.0;
    const SIGMA: f64 = 2e-4;
    const PERIOD: f64 = 3.7;
    const T0: f64 = 1327.0;
    const DURATION: f64 = 0.125;

    fn curve(seed: u64) -> LightCurve {
        flat_curve(START, 27.0, 2.0, SIGMA, seed)
    }

    fn peak(period: f64, t0: f64, depth: f64) -> BlsPeak {
        BlsPeak {
            period,
            t0,
            duration: DURATION,
            depth,
            depth_err: 1e-5,
            snr: 20.0,
            sde: 10.0,
        }
    }

    fn vet(lc: &LightCurve, pk: &BlsPeak) -> PeriodicSignal {
        vet_periodic(7, lc, None, pk, 1.0, 1.0, &Params::default())
    }

    #[test]
    fn snr_is_divided_by_the_noise_factor() {
        let mut lc = curve(11);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
        let s = vet_periodic(
            7,
            &lc,
            None,
            &peak(PERIOD, T0, 0.003),
            2.5,
            4.0,
            &Params::default(),
        );
        assert_eq!(s.snr_white, 20.0);
        assert_eq!(s.noise_factor, 2.5);
        assert_eq!(s.vetting_noise_factor, 4.0);
        assert_eq!(s.snr, 8.0);
        assert_eq!(s.depth_err, 1e-5);
    }

    #[test]
    fn binary_checks_are_divided_by_the_noise_factor() {
        let p = Params::default();
        let mut lc = curve(12);
        inject_box(&mut lc, 2.0 * PERIOD, T0, DURATION, 0.004);
        inject_box(&mut lc, 2.0 * PERIOD, T0 + PERIOD, DURATION, 0.002);
        inject_box(&mut lc, PERIOD, T0 + PERIOD / 2.0, DURATION, 0.001);
        let pk = peak(PERIOD, T0, 0.003);
        let white = vet_periodic(7, &lc, None, &pk, 1.0, 1.0, &p);
        assert!(white.flags.contains(&Flag::OddEvenMismatch), "{white:?}");
        assert!(white.flags.contains(&Flag::SecondaryEclipse), "{white:?}");
        // The detection factor does not touch the checks.
        let det = vet_periodic(7, &lc, None, &pk, 1e3, 1.0, &p);
        assert_eq!(det.odd_even_sigma.to_bits(), white.odd_even_sigma.to_bits());
        assert_eq!(det.secondary_snr.to_bits(), white.secondary_snr.to_bits());
        assert_eq!(det.flags, white.flags);
        assert_eq!(det.snr, 20.0 / 1e3);
        let f = 1e3;
        let s = vet_periodic(7, &lc, None, &pk, 1.0, f, &p);
        assert_eq!(s.snr, 20.0);
        assert_eq!(
            s.odd_even_sigma.to_bits(),
            (white.odd_even_sigma / f).to_bits()
        );
        assert_eq!(
            s.secondary_snr.to_bits(),
            (white.secondary_snr / f).to_bits()
        );
        // Thresholds unchanged: a large factor removes both flags; the
        // depths are not scaled.
        assert!(!s.flags.contains(&Flag::OddEvenMismatch), "{s:?}");
        assert!(!s.flags.contains(&Flag::SecondaryEclipse), "{s:?}");
        assert_eq!(s.odd_depth, white.odd_depth);
        assert_eq!(s.secondary_depth, white.secondary_depth);
        // A factor that is not finite and positive counts as 1.
        for bad in [0.0, -2.0, f64::NAN, f64::INFINITY] {
            let b = vet_periodic(7, &lc, None, &pk, 1.0, bad, &p);
            assert_eq!(b.odd_even_sigma, white.odd_even_sigma, "{bad}");
            assert_eq!(b.secondary_snr, white.secondary_snr, "{bad}");
        }
    }

    #[test]
    fn deepest_event_flags_too_deep() {
        let mut lc = curve(24);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.03);
        // Epoch 2 only is deeper: about 1 - 0.97 * 0.96.
        inject_box(&mut lc, 100.0, T0 + 2.0 * PERIOD, DURATION, 0.04);
        let s = vet(&lc, &peak(PERIOD, T0, 0.03));
        assert!((s.max_event_depth - 0.0688).abs() < 2e-3, "{s:?}");
        assert!(s.flags.contains(&Flag::TooDeep), "{s:?}");
        assert!(s.likely_eclipsing_binary());
        // Without the deeper epoch: the box depth, no flag.
        let mut plain = curve(24);
        inject_box(&mut plain, PERIOD, T0, DURATION, 0.03);
        let s = vet(&plain, &peak(PERIOD, T0, 0.03));
        assert!((s.max_event_depth - 0.03).abs() < 2e-3, "{s:?}");
        assert!(!s.flags.contains(&Flag::TooDeep), "{s:?}");
    }

    #[test]
    fn deep_event_with_low_cover_is_not_counted() {
        let mut lc = curve(25);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.03);
        let deep = T0 + 2.0 * PERIOD;
        inject_box(&mut lc, 100.0, deep, DURATION, 0.04);
        // Keep only the last 30 % of epoch 2: cover 0.3.
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| {
                let off = lc.time[i] - deep;
                !(-DURATION..DURATION / 2.0 - 0.3 * DURATION).contains(&off)
            })
            .collect();
        let gapped = LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        };
        let ev = events(&gapped, PERIOD, T0, DURATION, &Params::default());
        let e2 = ev.iter().find(|e| e.epoch == 2).unwrap();
        assert!(e2.cover < 0.5 && e2.depth > 0.06, "{e2:?}");
        let s = vet(&gapped, &peak(PERIOD, T0, 0.03));
        assert!((s.max_event_depth - 0.03).abs() < 2e-3, "{s:?}");
        assert!(!s.flags.contains(&Flag::TooDeep), "{s:?}");
    }

    #[test]
    fn max_event_depth_by_hand() {
        let e = |epoch: i64, cover: f64, depth: f64| Event {
            epoch,
            n: 10,
            cover,
            w: 1.0,
            h: -depth,
            depth,
            depth_err: 1.0,
            snr: depth,
        };
        let p = Params::default();
        assert_eq!(max_event_depth(&[], &p), 0.0);
        assert_eq!(max_event_depth(&[e(0, 0.4, 0.2)], &p), 0.0);
        assert_eq!(
            max_event_depth(&[e(0, 0.5, 0.01), e(1, 1.0, 0.03), e(2, 0.2, 0.5)], &p),
            0.03
        );
        // Only brightenings: the deepest is still the largest depth.
        assert_eq!(
            max_event_depth(&[e(0, 1.0, -0.02), e(1, 1.0, -0.01)], &p),
            -0.01
        );
        assert_eq!(max_event_depth(&[e(0, 1.0, f64::NAN)], &p), 0.0);
        let nan_cover = Params {
            event_cover_min: f64::NAN,
            ..Params::default()
        };
        assert_eq!(max_event_depth(&[e(0, 1.0, 0.03)], &nan_cover), 0.0);
    }

    #[test]
    fn plain_box_has_no_flags() {
        let mut lc = curve(11);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
        let s = vet(&lc, &peak(PERIOD, T0, 0.003));
        assert_eq!(s.sector, 7);
        assert_eq!(s.period_days, PERIOD);
        assert_eq!(s.snr, 20.0);
        assert_eq!(s.n_transits, 7);
        assert!(s.flags.is_empty(), "{:?}", s.flags);
        assert!((s.shape_ratio - 1.0).abs() < 0.15);
        assert_eq!(s.gap_fraction, 0.0);
        assert!(!s.likely_eclipsing_binary());
    }

    #[test]
    fn alternating_depths_flag_odd_even() {
        let mut lc = curve(12);
        inject_box(&mut lc, 2.0 * PERIOD, T0, DURATION, 0.004);
        inject_box(&mut lc, 2.0 * PERIOD, T0 + PERIOD, DURATION, 0.002);
        let s = vet(&lc, &peak(PERIOD, T0, 0.003));
        assert!(s.flags.contains(&Flag::OddEvenMismatch));
        assert!(s.odd_depth < s.even_depth);
        assert!(s.likely_eclipsing_binary());
    }

    /// Odd/even sigma of all events together (the 0.1 statistic).
    fn all_event_sigma(ev: &[Event]) -> f64 {
        let (mut ow, mut oh, mut ew, mut eh) = (0.0, 0.0, 0.0, 0.0);
        for e in ev {
            if e.epoch.rem_euclid(2) == 1 {
                ow += e.w;
                oh += e.h;
            } else {
                ew += e.w;
                eh += e.h;
            }
        }
        let ((od, oe), (ed, ee)) = (box_fit(ow, oh).unwrap(), box_fit(ew, eh).unwrap());
        (od - ed).abs() / (oe * oe + ee * ee).sqrt()
    }

    #[test]
    fn alternating_depths_have_enough_events_per_parity() {
        let mut lc = curve(12);
        inject_box(&mut lc, 2.0 * PERIOD, T0, DURATION, 0.004);
        inject_box(&mut lc, 2.0 * PERIOD, T0 + PERIOD, DURATION, 0.002);
        let ev = events(&lc, PERIOD, T0, DURATION, &Params::default());
        let odd = ev.iter().filter(|e| e.epoch.rem_euclid(2) == 1).count();
        assert!(odd >= 3 && ev.len() - odd >= 3, "{ev:?}");
        let s = vet(&lc, &peak(PERIOD, T0, 0.003));
        assert!(s.odd_even_sigma > 3.0 && s.odd_even_sigma < all_event_sigma(&ev));
    }

    #[test]
    fn one_outlying_transit_does_not_flag_odd_even() {
        let mut lc = curve(22);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
        // Epoch 2 only is deeper.
        inject_box(&mut lc, 100.0, T0 + 2.0 * PERIOD, DURATION, 0.002);
        let ev = events(&lc, PERIOD, T0, DURATION, &Params::default());
        assert!(all_event_sigma(&ev) > 10.0, "{}", all_event_sigma(&ev));
        let s = vet(&lc, &peak(PERIOD, T0, 0.003));
        println!("loo sigma {}", s.odd_even_sigma);
        assert!(s.odd_even_sigma < 3.0, "{s:?}");
        assert!(!s.flags.contains(&Flag::OddEvenMismatch));
        // The depths stay those of all the events.
        assert!(s.even_depth - s.odd_depth > 3e-4, "{s:?}");
    }

    #[test]
    fn two_events_give_zero_odd_even_sigma() {
        let mut lc = curve(23);
        let (period, t0) = (12.0, 1330.0);
        inject_box(&mut lc, 2.0 * period, t0, DURATION, 0.006);
        inject_box(&mut lc, 2.0 * period, t0 + period, DURATION, 0.002);
        let ev = events(&lc, period, t0, DURATION, &Params::default());
        assert_eq!(ev.len(), 2);
        assert!(all_event_sigma(&ev) > 10.0);
        let s = vet(&lc, &peak(period, t0, 0.004));
        assert_eq!(s.odd_even_sigma, 0.0);
        assert!(!s.flags.contains(&Flag::OddEvenMismatch));
        assert!(s.even_depth > s.odd_depth + 0.003);
    }

    #[test]
    fn leave_one_out_by_hand() {
        let e = |epoch: i64, w: f64, depth: f64| Event {
            epoch,
            n: 10,
            cover: 1.0,
            w,
            h: -depth * w,
            depth,
            depth_err: (1.0 / w).sqrt(),
            snr: depth * w.sqrt(),
        };
        assert_eq!(odd_even_loo(&[]), 0.0);
        assert_eq!(odd_even_loo(&[e(0, 1.0, 1.0)]), 0.0);
        assert_eq!(odd_even_loo(&[e(0, 1.0, 1.0), e(1, 1.0, 5.0)]), 0.0);
        // Three events, two even: removing the odd one empties a parity.
        assert_eq!(
            odd_even_loo(&[e(0, 1.0, 1.0), e(1, 1.0, 5.0), e(2, 1.0, 1.0)]),
            0.0
        );
        // Epochs 0..3, unit weights: the sigma of each removal, by hand.
        let ev = [
            e(0, 1.0, 1.0),
            e(1, 1.0, 2.0),
            e(2, 1.0, 1.0),
            e(3, 1.0, 4.0),
        ];
        let sig =
            |od: f64, ow: f64, ed: f64, ew: f64| (od - ed).abs() / (1.0 / ow + 1.0 / ew).sqrt();
        let expected = [
            sig(3.0, 2.0, 1.0, 1.0),
            sig(4.0, 1.0, 1.0, 2.0),
            sig(3.0, 2.0, 1.0, 1.0),
            sig(2.0, 1.0, 1.0, 2.0),
        ];
        let min = expected.iter().copied().fold(f64::INFINITY, f64::min);
        assert!((odd_even_loo(&ev) - min).abs() < 1e-12);
        // Negative epochs: parity is rem_euclid(2).
        let shifted: Vec<Event> = ev
            .iter()
            .map(|x| Event {
                epoch: x.epoch - 4,
                ..*x
            })
            .collect();
        assert_eq!(odd_even_loo(&shifted), odd_even_loo(&ev));
    }

    #[test]
    fn half_phase_box_flags_secondary() {
        let mut lc = curve(13);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
        inject_box(&mut lc, PERIOD, T0 + PERIOD / 2.0, DURATION, 0.001);
        let s = vet(&lc, &peak(PERIOD, T0, 0.003));
        assert!(s.flags.contains(&Flag::SecondaryEclipse));
        assert!(s.likely_eclipsing_binary());
    }

    /// Two orbits, [1325, 1338.5) and [1340, 1352).
    fn orbits(seed: u64) -> LightCurve {
        let lc = curve(seed);
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| !(1338.5..1340.0).contains(&lc.time[i]))
            .collect();
        LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        }
    }

    fn with_rules(anywhere: bool, locked: bool) -> Params {
        Params {
            secondary_anywhere: anywhere,
            phase_locked: locked,
            ..Params::default()
        }
    }

    #[test]
    fn eccentric_secondary_flags_only_with_the_rule() {
        // Secondary of 0.1 % at phase 0.27: the half-phase box sees nothing.
        let mut lc = curve(26);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
        inject_box(&mut lc, PERIOD, T0 + 0.27 * PERIOD, DURATION, 0.001);
        let pk = peak(PERIOD, T0, 0.003);
        let off = vet_periodic(7, &lc, None, &pk, 1.0, 1.0, &with_rules(false, false));
        assert!(off.secondary_snr < 5.0, "{off:?}");
        assert!(off.flags.is_empty(), "{off:?}");
        assert_eq!(off.secondary_anywhere_snr, None);
        assert_eq!(off.secondary_anywhere_phase, None);
        let on = vet_periodic(7, &lc, None, &pk, 1.0, 1.0, &with_rules(true, false));
        println!("{on:?}");
        assert!(on.secondary_anywhere_snr.unwrap() > 10.0, "{on:?}");
        assert!((on.secondary_anywhere_phase.unwrap() - 0.27).abs() < 0.01);
        assert_eq!(on.flags, vec![Flag::SecondaryEclipse]);
        assert!(on.likely_eclipsing_binary());
        // Everything else is unchanged.
        assert_eq!(on.secondary_snr.to_bits(), off.secondary_snr.to_bits());
        assert_eq!(on.odd_even_sigma.to_bits(), off.odd_even_sigma.to_bits());
        // Divided by the vetting factor, against the same threshold.
        let f = on.secondary_anywhere_snr.unwrap() / 4.0;
        let big = vet_periodic(7, &lc, None, &pk, 1.0, f, &with_rules(true, false));
        let s = big.secondary_anywhere_snr.unwrap();
        assert!((s - 4.0).abs() < 1e-12, "{s}");
        assert!(big.flags.is_empty(), "{big:?}");
    }

    #[test]
    fn planet_on_a_flat_star_gets_no_new_flag() {
        for seed in 30..36 {
            let mut lc = orbits(seed);
            inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
            let s = vet_periodic(
                7,
                &lc,
                Some(&lc),
                &peak(PERIOD, T0, 0.003),
                1.0,
                1.0,
                &with_rules(true, true),
            );
            assert!(s.flags.is_empty(), "seed {seed}: {s:?}");
            assert!(s.secondary_anywhere_snr.unwrap() < 5.0);
            assert!(s.phase_locked_corr.is_some() && s.phase_locked_amplitude.is_some());
        }
    }

    #[test]
    fn phase_locked_needs_the_normalised_curve_and_the_rule() {
        // Reflection-like modulation of 0.4 % semi-amplitude, the box of
        // 0.3 %; the vetted (clean) curve is flat, the normalised one is
        // not.
        let clean = {
            let mut lc = orbits(27);
            inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
            lc
        };
        let mut norm = clean.clone();
        for (t, f) in norm.time.iter().zip(norm.flux.iter_mut()) {
            *f -= 0.004 * crate::synth::wave((t - T0) / PERIOD + 0.25);
        }
        let pk = peak(PERIOD, T0, 0.003);
        let on = vet_periodic(
            7,
            &clean,
            Some(&norm),
            &pk,
            1.0,
            1.0,
            &with_rules(false, true),
        );
        println!("{on:?}");
        assert_eq!(on.flags, vec![Flag::PhaseLocked]);
        assert!(on.likely_eclipsing_binary());
        assert!(on.phase_locked_corr.unwrap() > 0.95);
        assert!(on.phase_locked_amplitude.unwrap() > 0.005);
        // Rule off, or no normalised curve: no flag and no fields.
        for s in [
            vet_periodic(
                7,
                &clean,
                Some(&norm),
                &pk,
                1.0,
                1.0,
                &with_rules(false, false),
            ),
            vet_periodic(7, &clean, None, &pk, 1.0, 1.0, &with_rules(false, true)),
        ] {
            assert!(s.flags.is_empty(), "{s:?}");
            assert_eq!(
                (s.phase_locked_corr, s.phase_locked_amplitude),
                (None, None)
            );
        }
        // Not divided by any noise factor.
        let f = vet_periodic(
            7,
            &clean,
            Some(&norm),
            &pk,
            9.0,
            9.0,
            &with_rules(false, true),
        );
        assert_eq!(f.phase_locked_corr, on.phase_locked_corr);
        assert_eq!(f.flags, vec![Flag::PhaseLocked]);
    }

    #[test]
    fn triangular_dip_flags_v_shape() {
        let mut lc = curve(14);
        let half = DURATION / 2.0;
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            let u = (t - T0 + half).rem_euclid(PERIOD);
            if u < DURATION {
                *f *= 1.0 - 0.004 * (1.0 - (u - half).abs() / half);
            }
        }
        let s = vet(&lc, &peak(PERIOD, T0, 0.002));
        assert!(s.shape_ratio > 1.3);
        assert!(s.flags.contains(&Flag::VShaped));
        assert!(s.likely_eclipsing_binary());
    }

    #[test]
    fn deep_box_flags_too_deep() {
        let mut lc = curve(15);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.2);
        let s = vet(&lc, &peak(PERIOD, T0, 0.2));
        assert!(s.flags.contains(&Flag::TooDeep));
    }

    #[test]
    fn gaps_around_every_second_transit_flag_near_gaps() {
        let mut lc = curve(16);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| {
                let k = ((lc.time[i] - T0 + PERIOD / 2.0) / PERIOD).floor() as i64;
                let off = lc.time[i] - (T0 + k as f64 * PERIOD);
                !(k.rem_euclid(2) == 0 && off.abs() < 0.2)
            })
            .collect();
        let gapped = LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        };
        let s = vet(&gapped, &peak(PERIOD, T0, 0.003));
        assert!(s.gap_fraction >= 0.5);
        assert!(s.flags.contains(&Flag::NearGaps));
    }

    #[test]
    fn long_period_gives_one_transit() {
        let mut lc = curve(17);
        inject_box(&mut lc, 20.0, 1335.0, DURATION, 0.003);
        let s = vet(&lc, &peak(20.0, 1335.0, 0.003));
        assert_eq!(s.n_transits, 1);
        assert!(s.flags.contains(&Flag::FewTransits));
    }

    #[test]
    fn degenerate_input_does_not_panic() {
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        let s = vet(&empty, &peak(PERIOD, T0, 0.003));
        assert_eq!(s.n_transits, 0);
        assert_eq!(s.shape_ratio, 1.0);
        assert_eq!(s.gap_fraction, 0.0);
        assert_eq!(s.depth, 0.003);
        assert_eq!(s.max_event_depth, 0.0);
        assert_eq!(s.flags, vec![Flag::FewTransits]);
        let lc = curve(18);
        for (per, dur) in [
            (0.0, 0.1),
            (-1.0, 0.1),
            (f64::NAN, 0.1),
            (3.0, 0.0),
            (3.0, f64::INFINITY),
        ] {
            let mut pk = peak(per, T0, 0.003);
            pk.duration = dur;
            let s = vet(&lc, &pk);
            assert_eq!(s.n_transits, 0);
            assert_eq!(s.shape_ratio, 1.0);
            assert_eq!(s.odd_even_sigma, 0.0);
            assert_eq!(s.max_event_depth, 0.0);
        }
    }

    #[test]
    fn has_gap_near_cases() {
        let p = Params::default();
        let lc = curve(19);
        assert!(!has_gap_near(&lc, 1335.0, 0.1, &p));
        // reaches outside the curve
        assert!(has_gap_near(&lc, 1325.01, 0.1, &p));
        assert!(has_gap_near(&lc, 1351.99, 0.1, &p));
        // empty interval / empty curve
        assert!(has_gap_near(&lc, 2000.0, 0.1, &p));
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        assert!(has_gap_near(&empty, 1.0, 0.1, &p));
        // a 1 h hole: spacing across it exceeds 0.5 h
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| (lc.time[i] - 1335.0).abs() > 1.0 / 48.0)
            .collect();
        let holed = LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        };
        assert!(has_gap_near(&holed, 1335.0, 0.1, &p));
        // a gap just outside the interval, neither point inside: not near
        assert!(!has_gap_near(&holed, 1335.0 + 0.3, 0.05, &p));
        // one point inside the interval and the gap partner outside: near
        assert!(has_gap_near(&holed, 1335.0 + 0.03, 0.01, &p));
    }
}
