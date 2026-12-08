//! Single-dip search.

use crate::bls::{box_fit, weighted};
use crate::types::SingleDip;
use crate::vet::has_gap_near;
use crate::{LightCurve, Params, PeriodicSignal};

/// Fewest points a dip window must hold.
const MIN_POINTS: usize = 5;

/// A window that passed the signal-to-noise cut.
struct Candidate {
    snr: f64,
    t0: f64,
    duration: f64,
    depth: f64,
    depth_err: f64,
    /// Index of the centre point.
    centre: usize,
    /// Window `lo..hi` in the weighted arrays.
    lo: usize,
    hi: usize,
}

/// Finds one-off dips: a box of every trial duration is centred on every
/// point; windows with `snr >= single_snr_min` are taken best first,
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
    let n = d.time.len();

    // Prefix sums in index order; a window is a difference of two entries.
    let mut pw = Vec::with_capacity(n + 1);
    let mut ph = Vec::with_capacity(n + 1);
    let (mut sw, mut sh) = (0.0, 0.0);
    pw.push(sw);
    ph.push(sh);
    for (&w, &wy) in d.w.iter().zip(&d.wy) {
        sw += w;
        sh += wy;
        pw.push(sw);
        ph.push(sh);
    }

    let mut found: Vec<Candidate> = Vec::new();
    for &hours in &p.single_durations_hours {
        let duration = hours / 24.0;
        if !(duration.is_finite() && duration > 0.0) {
            continue;
        }
        let half = duration / 2.0;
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
            if hi < lo || hi - lo < MIN_POINTS {
                continue;
            }
            let (Some(w_in), Some(h_in)) = (diff(&pw, lo, hi), diff(&ph, lo, hi)) else {
                continue;
            };
            let Some((depth, depth_err)) = box_fit(w_in, h_in) else {
                continue;
            };
            let snr = depth / depth_err;
            if snr.is_finite() && snr >= p.single_snr_min {
                found.push(Candidate {
                    snr,
                    t0: t,
                    duration,
                    depth,
                    depth_err,
                    centre: i,
                    lo,
                    hi,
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
            depth: c.depth,
            depth_err: c.depth_err,
            snr: c.snr,
            n_points: (c.hi - c.lo) as u32,
            shape_ratio: shape_ratio(&d.time, &d.w, &d.wy, c),
            near_gap: has_gap_near(lc, c.t0, c.duration, p),
            matches_periodic: periodic.is_some_and(|s| matches(s, c.t0)),
        })
        .collect()
}

/// `prefix[hi] - prefix[lo]`, `None` if an index is out of range.
fn diff(prefix: &[f64], lo: usize, hi: usize) -> Option<f64> {
    Some(prefix.get(hi)? - prefix.get(lo)?)
}

/// Depth of the central half of the window over the depth of the whole
/// window; 1.0 without central points or without a positive full depth.
fn shape_ratio(time: &[f64], w: &[f64], wy: &[f64], c: &Candidate) -> f64 {
    let Some(&centre) = time.get(c.centre) else {
        return 1.0;
    };
    let (mut all_w, mut all_h) = (0.0, 0.0);
    let (mut core_w, mut core_h) = (0.0, 0.0);
    let window = time
        .iter()
        .zip(w)
        .zip(wy)
        .skip(c.lo)
        .take(c.hi.saturating_sub(c.lo));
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
            sde: 0.0,
            n_transits: 0,
            odd_depth: 0.0,
            even_depth: 0.0,
            odd_even_sigma: 0.0,
            secondary_depth: 0.0,
            secondary_snr: 0.0,
            shape_ratio: 0.0,
            gap_fraction: 0.0,
            flags: Vec::new(),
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
        let dips = find(&gapped);
        assert_eq!(dips.len(), 1, "{dips:?}");
        assert!((dips[0].t0_btjd - 13.3).abs() < 0.05);
        assert!(dips[0].near_gap);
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
