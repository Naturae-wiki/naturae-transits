//! Checks on a periodic signal: transit count, odd/even depths, secondary
//! eclipse, shape and gap coverage. Depths are measured against the median
//! level with the weights of [`crate::bls`]. `odd_depth` and `even_depth`
//! pool every in-box point of each parity; `odd_even_sigma` is the
//! leave-one-event-out minimum of [`odd_even_loo`], over the events of
//! [`crate::events`].

use crate::bls::{BlsPeak, box_fit, box_stats, weighted};
use crate::events::{Event, events};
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
        }
    }
}

/// Runs the checks on the peak found by the box search. `peak` holds the
/// white statistics; the reported `snr` is `peak.snr / noise_factor`.
pub fn vet_periodic(
    sector: u16,
    lc: &LightCurve,
    peak: &BlsPeak,
    noise_factor: f64,
    p: &Params,
) -> PeriodicSignal {
    let m = metrics(lc, peak, p);
    let mut flags = Vec::new();
    if m.odd_even_sigma > p.odd_even_sigma_max {
        flags.push(Flag::OddEvenMismatch);
    }
    if m.secondary_snr > p.secondary_snr_max {
        flags.push(Flag::SecondaryEclipse);
    }
    if m.shape_ratio > p.shape_ratio_max {
        flags.push(Flag::VShaped);
    }
    if peak.depth > p.depth_max {
        flags.push(Flag::TooDeep);
    }
    if m.gap_fraction > p.gap_fraction_max {
        flags.push(Flag::NearGaps);
    }
    if m.n_transits < p.min_transits {
        flags.push(Flag::FewTransits);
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
        sde: peak.sde,
        n_transits: m.n_transits,
        odd_depth: m.odd_depth,
        even_depth: m.even_depth,
        odd_even_sigma: m.odd_even_sigma,
        secondary_depth: m.secondary_depth,
        secondary_snr: m.secondary_snr,
        shape_ratio: m.shape_ratio,
        gap_fraction: m.gap_fraction,
        flags,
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
    m.odd_even_sigma = odd_even_loo(&events(lc, period, t0, duration, p));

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
        vet_periodic(7, lc, pk, 1.0, &Params::default())
    }

    #[test]
    fn snr_is_divided_by_the_noise_factor() {
        let mut lc = curve(11);
        inject_box(&mut lc, PERIOD, T0, DURATION, 0.003);
        let s = vet_periodic(7, &lc, &peak(PERIOD, T0, 0.003), 2.5, &Params::default());
        assert_eq!(s.snr_white, 20.0);
        assert_eq!(s.noise_factor, 2.5);
        assert_eq!(s.snr, 8.0);
        assert_eq!(s.depth_err, 1e-5);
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
