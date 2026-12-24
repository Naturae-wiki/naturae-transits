//! Single-dip search.

use crate::bls::{box_fit, weighted};
use crate::edges::Edges;
use crate::noise::{BoxStat, Prefix, box_series, factor_of};
use crate::types::SingleDip;
use crate::vet::has_gap_near;
use crate::{LightCurve, Params, PeriodicSignal};

/// A window that passed the signal-to-noise cut.
struct Candidate {
    /// `box.snr / noise_factor`
    snr: f64,
    t0: f64,
    duration: f64,
    noise_factor: f64,
    b: BoxStat,
}

/// Finds one-off dips: a box of every trial duration is centred on every
/// point (the single-box series of [`crate::noise`]); its `snr` is divided
/// by the noise factor of that duration (measured on the whole series);
/// windows whose centre is at an orbit edge ([`crate::edges`]) are dropped;
/// the others with corrected `snr >= single_snr_min` are taken best first,
/// skipping those that overlap an accepted one, up to `max_single_dips`.
/// The result is sorted by time.
pub fn search(
    sector: u16,
    lc: &LightCurve,
    periodic: Option<&PeriodicSignal>,
    p: &Params,
) -> Vec<SingleDip> {
    if p.max_single_dips == 0 {
        return Vec::new();
    }
    let Some(d) = weighted(lc) else {
        return Vec::new();
    };
    let prefix = Prefix::new(&d);
    let edges = Edges::new(lc, p);

    let mut found: Vec<Candidate> = Vec::new();
    for &hours in &p.single_durations_hours {
        let duration = hours / 24.0;
        let series = box_series(&d, &prefix, duration, p.noise_min_points);
        let noise_factor = factor_of(&series);
        for b in series {
            let snr = b.snr / noise_factor;
            if snr.is_finite() && snr >= p.single_snr_min && !edges.at_edge(b.t0) {
                found.push(Candidate {
                    snr,
                    t0: b.t0,
                    duration,
                    noise_factor,
                    b,
                });
            }
        }
    }

    found.sort_by(|a, b| {
        b.snr
            .total_cmp(&a.snr)
            .then(a.t0.total_cmp(&b.t0))
            .then(a.duration.total_cmp(&b.duration))
    });

    let mut accepted: Vec<&Candidate> = Vec::new();
    for c in &found {
        if accepted.len() >= p.max_single_dips {
            break;
        }
        let overlaps = accepted.iter().any(|a| {
            a.t0 - a.duration / 2.0 <= c.t0 + c.duration / 2.0
                && c.t0 - c.duration / 2.0 <= a.t0 + a.duration / 2.0
        });
        if !overlaps {
            accepted.push(c);
        }
    }
    accepted.sort_by(|a, b| a.t0.total_cmp(&b.t0));

    accepted
        .into_iter()
        .map(|c| SingleDip {
            sector,
            t0_btjd: c.t0,
            duration_days: c.duration,
            depth: c.b.depth,
            depth_err: c.b.depth_err,
            snr: c.snr,
            snr_white: c.b.snr,
            noise_factor: c.noise_factor,
            n_points: c.b.hi.saturating_sub(c.b.lo) as u32,
            shape_ratio: shape_ratio(&d.time, &d.w, &d.wy, c),
            near_gap: has_gap_near(lc, c.t0, c.duration, p),
            matches_periodic: periodic.is_some_and(|s| matches(s, c.t0)),
        })
        .collect()
}

/// Depth of the central half of the window over the depth of the whole
/// window; 1.0 without central points or without a positive full depth.
fn shape_ratio(time: &[f64], w: &[f64], wy: &[f64], c: &Candidate) -> f64 {
    let Some(&centre) = time.get(c.b.centre) else {
        return 1.0;
    };
    let (mut all_w, mut all_h) = (0.0, 0.0);
    let (mut core_w, mut core_h) = (0.0, 0.0);
    let window = time
        .iter()
        .zip(w)
        .zip(wy)
        .skip(c.b.lo)
        .take(c.b.hi.saturating_sub(c.b.lo));
    for ((&t, &wi), &hi) in window {
        all_w += wi;
        all_h += hi;
        if (t - centre).abs() < c.duration / 4.0 {
            core_w += wi;
            core_h += hi;
        }
    }
    if let (Some((full, _)), Some((core, _))) = (box_fit(all_w, all_h), box_fit(core_w, core_h))
        && full > 0.0
    {
        return core / full;
    }
    1.0
}

/// True if `t` falls in a transit of the periodic signal.
fn matches(s: &PeriodicSignal, t: f64) -> bool {
    let ok = s.period_days > 0.0
        && s.period_days.is_finite()
        && s.duration_days.is_finite()
        && s.t0_btjd.is_finite();
    ok && (t - s.t0_btjd + s.duration_days / 2.0).rem_euclid(s.period_days) < s.duration_days
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{flat_curve, inject_box};

    const SIGMA: f64 = 3e-4;
    const DEPTH: f64 = 0.003;
    const DURATION: f64 = 4.0 / 24.0;

    fn curve(seed: u64) -> LightCurve {
        flat_curve(0.0, 27.0, 2.0, SIGMA, seed)
    }

    fn signal(period: f64, t0: f64, duration: f64) -> PeriodicSignal {
        PeriodicSignal {
            sector: 1,
            period_days: period,
            t0_btjd: t0,
            duration_days: duration,
            depth: 0.0,
            depth_err: 0.0,
            snr: 0.0,
            snr_white: 0.0,
            noise_factor: 1.0,
            vetting_noise_factor: 1.0,
            sde: 0.0,
            n_transits: 0,
            odd_depth: 0.0,
            even_depth: 0.0,
            odd_even_sigma: 0.0,
            secondary_depth: 0.0,
            secondary_snr: 0.0,
            shape_ratio: 0.0,
            gap_fraction: 0.0,
            max_event_depth: 0.0,
            secondary_anywhere_snr: None,
            secondary_anywhere_phase: None,
            phase_locked_corr: None,
            phase_locked_amplitude: None,
            flags: Vec::new(),
            joint_sectors: Vec::new(),
        }
    }

    fn find(lc: &LightCurve) -> Vec<SingleDip> {
        search(3, lc, None, &Params::default())
    }

    #[test]
    fn single_box_is_recovered() {
        let mut lc = curve(1);
        inject_box(&mut lc, 1000.0, 10.0, DURATION, DEPTH);
        let dips = find(&lc);
        assert_eq!(dips.len(), 1, "{dips:?}");
        let d = &dips[0];
        assert_eq!(d.sector, 3);
        assert!((d.t0_btjd - 10.0).abs() < 0.03, "t0 {}", d.t0_btjd);
        let hours = d.duration_days * 24.0;
        assert!([3.0, 4.0, 6.0].iter().any(|h| (hours - h).abs() < 1e-9));
        assert!(!d.near_gap);
        assert!(!d.matches_periodic);
        assert!(d.snr >= 8.0);
        assert!(d.n_points >= 5);
        assert!((d.depth - DEPTH).abs() < 4.0 * d.depth_err);
        assert!((d.shape_ratio - 1.0).abs() < 0.3, "{}", d.shape_ratio);
    }

    #[test]
    fn snr_is_corrected_by_the_noise_factor() {
        // A mild wiggle makes the noise correlated, so F is above 1 and the
        // division below is not trivially exact.
        let mut lc = curve(8);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f += 0.5 * SIGMA * crate::synth::wave(t / 0.7);
        }
        inject_box(&mut lc, 1000.0, 10.0, DURATION, DEPTH);
        let p = Params::default();
        let dips = find(&lc);
        assert_eq!(dips.len(), 1, "{dips:?}");
        let d = &dips[0];
        let f = crate::noise::noise_factor(&lc, d.duration_days, &p);
        assert_eq!(d.noise_factor.to_bits(), f.to_bits());
        assert!(d.noise_factor > 1.2, "{d:?}");
        assert_eq!(d.snr.to_bits(), (d.snr_white / d.noise_factor).to_bits());
        assert!(d.snr < d.snr_white);
        assert_eq!(d.depth / d.depth_err, d.snr_white);
    }

    #[test]
    fn slow_wiggle_gives_no_dips() {
        let mut lc = curve(9);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f += SIGMA * crate::synth::wave(t / 0.7);
        }
        // White, the troughs would pass the cut.
        let d = weighted(&lc).unwrap();
        let white = crate::noise::box_series(&d, &crate::noise::Prefix::new(&d), DURATION, 5);
        assert!(white.iter().any(|b| b.snr >= 8.0));
        assert!(find(&lc).is_empty());
    }

    #[test]
    fn flat_noise_gives_no_dips() {
        for seed in [1, 2, 3] {
            let dips = find(&curve(seed));
            assert!(dips.is_empty(), "seed {seed}: {dips:?}");
        }
    }

    #[test]
    fn eight_boxes_are_capped_at_five() {
        let mut lc = curve(4);
        for k in 0..8 {
            inject_box(&mut lc, 1000.0, 3.0 + 3.0 * k as f64, DURATION, DEPTH);
        }
        let dips = find(&lc);
        assert_eq!(dips.len(), 5, "{dips:?}");
        assert!(dips.windows(2).all(|w| w[0].t0_btjd < w[1].t0_btjd));
    }

    #[test]
    fn dip_just_after_a_gap_is_flagged() {
        let mut lc = curve(5);
        inject_box(&mut lc, 1000.0, 13.3, DURATION, DEPTH);
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| !(12.0 <= lc.time[i] && lc.time[i] < 13.2))
            .collect();
        let gapped = LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        };
        // 0.1 d after the gap: kept only without the edge rule.
        let p = Params {
            edge_days: 0.0,
            ..Params::default()
        };
        let dips = search(3, &gapped, None, &p);
        assert!(find(&gapped).is_empty());
        assert_eq!(dips.len(), 1, "{dips:?}");
        assert!((dips[0].t0_btjd - 13.3).abs() < 0.05);
        assert!(dips[0].near_gap);
    }

    /// `lc` without the points in `[a, b)`.
    fn cut(lc: &LightCurve, a: f64, b: f64) -> LightCurve {
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| !(a <= lc.time[i] && lc.time[i] < b))
            .collect();
        LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        }
    }

    #[test]
    fn dips_at_orbit_edges_are_dropped() {
        // Orbits [0, 12) and [13.2, 27): a dip 0.1 d before the first
        // ends, one 0.1 d after the second starts, two well inside.
        let mut lc = curve(5);
        for t in [11.9, 13.3, 15.0, 20.0] {
            inject_box(&mut lc, 1000.0, t, DURATION, DEPTH);
        }
        let lc = cut(&lc, 12.0, 13.2);
        let at = |edge_days: f64| {
            let p = Params {
                edge_days,
                ..Params::default()
            };
            search(3, &lc, None, &p)
        };
        let near = |dips: &[SingleDip], t: f64| {
            dips.iter().find(|d| (d.t0_btjd - t).abs() < 0.05).cloned()
        };
        let all = at(0.0);
        assert!(near(&all, 13.3).is_some(), "{all:?}");
        assert!(near(&all, 11.9).is_some(), "{all:?}");
        for edge_days in [0.25, 0.5] {
            let some = at(edge_days);
            assert!(
                some.iter()
                    .all(|d| d.t0_btjd <= 12.0 - edge_days || d.t0_btjd >= 13.2 + edge_days),
                "{edge_days}: {some:?}"
            );
            // The dips inside are the same records: F unchanged.
            for t in [15.0, 20.0] {
                assert!(near(&some, t).is_some(), "{edge_days}: {some:?}");
                assert_eq!(near(&some, t), near(&all, t));
            }
        }
        // Disabled rule: identical to no rule.
        for off in [-1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(at(off), all);
        }
    }

    #[test]
    fn edge_candidate_does_not_hide_an_overlapping_one() {
        // A deep dip right at the start of the second orbit and a shallower
        // one overlapping it further in: with the rule the second is kept.
        let mut lc = curve(6);
        inject_box(&mut lc, 1000.0, 13.25, DURATION, 3.0 * DEPTH);
        inject_box(&mut lc, 1000.0, 13.32, DURATION, DEPTH);
        let lc = cut(&lc, 12.0, 13.2);
        let at = |edge_days: f64| {
            let p = Params {
                edge_days,
                ..Params::default()
            };
            search(3, &lc, None, &p)
        };
        // Without the rule the stronger edge candidate wins the overlap.
        let off = at(0.0);
        assert!(
            off.iter().all(|d| (d.t0_btjd - 13.32).abs() >= 0.05),
            "{off:?}"
        );
        let dips = at(0.1);
        assert!(dips.iter().all(|d| d.t0_btjd - 13.2 >= 0.1), "{dips:?}");
        assert!(
            dips.iter().any(|d| (d.t0_btjd - 13.32).abs() < 0.05),
            "{dips:?}"
        );
    }

    #[test]
    fn periodic_dips_match_the_signal() {
        let (period, t0) = (3.0, 5.0);
        let mut lc = curve(6);
        inject_box(&mut lc, period, t0, DURATION, DEPTH);
        let s = signal(period, t0, DURATION);
        let dips = search(3, &lc, Some(&s), &Params::default());
        assert!(!dips.is_empty());
        assert!(dips.iter().all(|d| d.matches_periodic), "{dips:?}");
        let without = search(3, &lc, None, &Params::default());
        assert!(without.iter().all(|d| !d.matches_periodic));
    }

    #[test]
    fn brightening_gives_no_dips() {
        let mut lc = curve(7);
        inject_box(&mut lc, 1000.0, 10.0, DURATION, -DEPTH);
        assert!(find(&lc).is_empty());
    }

    #[test]
    fn degenerate_input_gives_empty_list() {
        let empty = LightCurve {
            time: Vec::new(),
            flux: Vec::new(),
            flux_err: Vec::new(),
        };
        assert!(find(&empty).is_empty());
        let mut lc = curve(1);
        inject_box(&mut lc, 1000.0, 10.0, DURATION, DEPTH);
        for hours in [vec![], vec![f64::NAN, -1.0, 0.0, f64::INFINITY]] {
            let p = Params {
                single_durations_hours: hours,
                ..Params::default()
            };
            assert!(search(1, &lc, None, &p).is_empty());
        }
        let p = Params {
            max_single_dips: 0,
            ..Params::default()
        };
        assert!(search(1, &lc, None, &p).is_empty());
    }
}
