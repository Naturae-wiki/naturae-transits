//! Per-epoch events of a periodic box and the two-event rule.
//!
//! - A point is in the box `(period P, t0, duration d)` when
//!   `(t - t0 + d/2).rem_euclid(P) < d`; its epoch is
//!   `floor((t - t0 + d/2) / P)`.
//! - Every epoch with at least one point in the box is an event: `n`
//!   points, `cover = n / (d / cadence)` (NaN when `cadence_minutes` is
//!   not finite and positive, so the event never counts), sums `w` and `h = sum w*y` in
//!   point order (weights and median level of [`crate::bls`]), `depth` and
//!   `depth_err` from [`crate::bls::box_fit`], `snr = depth / depth_err`.
//! - The centre of an event is `t0 + epoch * period`. The engine leaves out
//!   the events whose centre is at an orbit edge ([`crate::edges`],
//!   [`away_from_edges`]) before applying the two-event rule.
//! - Two-event rule: of the events with `cover >= event_cover_min`, sorted
//!   by `snr` descending (ties to the earlier epoch), at least two exist,
//!   the first has a positive depth and the second at least
//!   `event_depth_ratio_min` of it.

use crate::bls::{box_fit, weighted};
use crate::edges::Edges;
use crate::{LightCurve, Params};

/// One transit epoch of a periodic box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub epoch: i64,
    pub n: usize,
    /// `n` over the points the box would hold at the nominal cadence.
    pub cover: f64,
    /// Sum of the weights `1 / flux_err^2` of the event's points.
    pub w: f64,
    /// Sum of `w * (flux - median flux)` of the event's points.
    pub h: f64,
    pub depth: f64,
    pub depth_err: f64,
    pub snr: f64,
}

/// Events of the box, ascending by epoch. Empty when the box parameters
/// are not finite and positive (`t0` finite) or the curve has no usable
/// point.
pub fn events(lc: &LightCurve, period: f64, t0: f64, duration: f64, p: &Params) -> Vec<Event> {
    let valid = period > 0.0
        && period.is_finite()
        && duration > 0.0
        && duration.is_finite()
        && t0.is_finite();
    let Some(d) = weighted(lc).filter(|_| valid) else {
        return Vec::new();
    };
    let half = duration / 2.0;
    // (epoch, n, sum w, sum w*y), kept sorted by epoch.
    let mut acc: Vec<(i64, usize, f64, f64)> = Vec::new();
    for ((&t, &w), &wy) in d.time.iter().zip(&d.w).zip(&d.wy) {
        let x = t - t0 + half;
        if x.rem_euclid(period) >= duration {
            continue;
        }
        let epoch = (x / period).floor() as i64;
        // Points are usually in time order: try the last event first.
        let pos = match acc.last() {
            Some(&(e, ..)) if e == epoch => Ok(acc.len() - 1),
            _ => acc.binary_search_by_key(&epoch, |a| a.0),
        };
        match pos {
            Ok(i) => {
                if let Some(a) = acc.get_mut(i) {
                    a.1 += 1;
                    a.2 += w;
                    a.3 += wy;
                }
            }
            Err(i) => acc.insert(i, (epoch, 1, w, wy)),
        }
    }
    // A cadence that is not finite and positive gives NaN covers, which no
    // `event_cover_min` accepts.
    let cadence = p.cadence_minutes;
    let expected = if cadence > 0.0 && cadence.is_finite() {
        duration / (cadence / 1440.0)
    } else {
        f64::NAN
    };
    acc.into_iter()
        .map(|(epoch, n, w, h)| {
            let (depth, depth_err) = box_fit(w, h).unwrap_or((0.0, f64::INFINITY));
            Event {
                epoch,
                n,
                cover: n as f64 / expected,
                w,
                h,
                depth,
                depth_err,
                snr: depth / depth_err,
            }
        })
        .collect()
}

impl Event {
    /// Centre of the event: `t0 + epoch * period`.
    pub fn centre(&self, period: f64, t0: f64) -> f64 {
        t0 + self.epoch as f64 * period
    }
}

/// The events whose centre is not at an edge, in their order.
pub fn away_from_edges(events: &[Event], period: f64, t0: f64, edges: &Edges) -> Vec<Event> {
    events
        .iter()
        .filter(|e| !edges.at_edge(e.centre(period, t0)))
        .copied()
        .collect()
}

/// The two-event rule; see the module documentation.
pub fn two_event_ok(events: &[Event], p: &Params) -> bool {
    let mut kept: Vec<&Event> = events
        .iter()
        .filter(|e| e.n > 0 && e.cover >= p.event_cover_min)
        .collect();
    kept.sort_by(|a, b| b.snr.total_cmp(&a.snr).then(a.epoch.cmp(&b.epoch)));
    match (kept.first(), kept.get(1)) {
        (Some(a), Some(b)) => a.depth > 0.0 && b.depth / a.depth >= p.event_depth_ratio_min,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{flat_curve, inject_box};

    fn ev(epoch: i64, cover: f64, depth: f64, snr: f64) -> Event {
        Event {
            epoch,
            n: 50,
            cover,
            w: 1.0,
            h: -depth,
            depth,
            depth_err: depth / snr,
            snr,
        }
    }

    fn ok(events: &[Event]) -> bool {
        two_event_ok(events, &Params::default())
    }

    #[test]
    fn two_event_rule_cases() {
        assert!(!ok(&[]));
        assert!(!ok(&[ev(0, 1.0, 1e-3, 20.0)]));
        // Ratio 0.4 and 0.6 of the strongest.
        assert!(!ok(&[ev(0, 1.0, 1e-3, 20.0), ev(1, 1.0, 4e-4, 8.0)]));
        assert!(ok(&[ev(0, 1.0, 1e-3, 20.0), ev(1, 1.0, 6e-4, 12.0)]));
        // Exactly the ratio passes.
        assert!(ok(&[ev(0, 1.0, 1e-3, 20.0), ev(1, 1.0, 5e-4, 10.0)]));
        // A second event with cover 0.3 does not count; 0.5 does.
        assert!(!ok(&[ev(0, 1.0, 1e-3, 20.0), ev(1, 0.3, 1e-3, 12.0)]));
        assert!(ok(&[ev(0, 1.0, 1e-3, 20.0), ev(1, 0.5, 1e-3, 12.0)]));
        // A strong event with low cover is skipped, the next two decide.
        assert!(ok(&[
            ev(0, 0.2, 1e-2, 90.0),
            ev(1, 1.0, 1e-3, 20.0),
            ev(2, 1.0, 9e-4, 18.0)
        ]));
        // The strongest must be a dip.
        assert!(!ok(&[ev(0, 1.0, -1e-3, 20.0), ev(1, 1.0, -1e-3, 12.0)]));
        assert!(!ok(&[ev(0, 1.0, 0.0, 20.0), ev(1, 1.0, 1e-3, 12.0)]));
        // Ordered by snr, not depth: the deeper but noisier event is second,
        // so the ratio is 3 (ordered by depth it would be 1/3).
        assert!(ok(&[ev(0, 1.0, 3e-3, 10.0), ev(1, 1.0, 1e-3, 20.0)]));
        // Tie in snr: the earlier epoch comes first, whatever the input order.
        let late_deep = ev(5, 1.0, 1e-3, 15.0);
        let early_shallow = ev(2, 1.0, 4e-4, 15.0);
        assert!(ok(&[late_deep, early_shallow]));
        assert!(ok(&[early_shallow, late_deep]));
        // Ratio NaN never passes.
        let p = Params {
            event_depth_ratio_min: f64::NAN,
            ..Params::default()
        };
        assert!(!two_event_ok(
            &[ev(0, 1.0, 1e-3, 20.0), ev(1, 1.0, 1e-3, 20.0)],
            &p
        ));
    }

    #[test]
    fn events_at_edges_are_left_out() {
        // Two orbits: [0, 10] and [11, 20], points every 0.01 d.
        let mut time: Vec<f64> = (0..=1000).map(|i| i as f64 * 0.01).collect();
        time.extend((0..=900).map(|i| 11.0 + i as f64 * 0.01));
        let n = time.len();
        let lc = LightCurve {
            time,
            flux: vec![1.0; n],
            flux_err: vec![1e-3; n],
        };
        let p = Params {
            edge_days: 0.25,
            ..Params::default()
        };
        let edges = Edges::new(&lc, &p);
        // Centres 0.1, 3.1, ..., 18.1 with period 3 and t0 0.1; 9.1 and
        // 12.1 are inside, 10.1 does not occur.
        let (period, t0) = (3.0, 0.1);
        let all: Vec<Event> = (0..7).map(|k| ev(k, 1.0, 1e-3, 10.0)).collect();
        let kept = away_from_edges(&all, period, t0, &edges);
        let epochs: Vec<i64> = kept.iter().map(|e| e.epoch).collect();
        assert_eq!(epochs, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(all[2].centre(period, t0), t0 + 2.0 * period);
        // Centre in the gap, 0.2 d from the end of the first orbit; and
        // 0.5 d from both ends.
        let gap = [ev(0, 1.0, 1e-3, 10.0), ev(1, 1.0, 1e-3, 10.0)];
        assert!(away_from_edges(&gap, 10.2, 0.0, &edges).is_empty());
        assert_eq!(away_from_edges(&gap, 10.5, 0.0, &edges).len(), 1);
        let wide = Edges::new(
            &lc,
            &Params {
                edge_days: 0.5,
                ..Params::default()
            },
        );
        // Epoch 0 (centre 0) is at the start; 10.5 is exactly 0.5 away from
        // both ends: not at an edge.
        let kept: Vec<i64> = away_from_edges(&gap, 10.5, 0.0, &wide)
            .iter()
            .map(|e| e.epoch)
            .collect();
        assert_eq!(kept, vec![1]);
        // Disabled rule: everything is kept, bit for bit.
        let off = Edges::new(
            &lc,
            &Params {
                edge_days: 0.0,
                ..Params::default()
            },
        );
        assert_eq!(away_from_edges(&all, period, t0, &off), all);
        // Two good events, one of them at an edge: the rule fails.
        let two = [ev(0, 1.0, 1e-3, 20.0), ev(3, 1.0, 1e-3, 20.0)];
        assert!(ok(&two));
        let kept = away_from_edges(&two, 3.2, 0.1, &edges);
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert!(!two_event_ok(&kept, &p));
    }

    #[test]
    fn events_of_an_injected_box() {
        let (period, t0, duration, depth) = (3.7, 1327.0, 0.125, 0.003);
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 2e-4, 3);
        inject_box(&mut lc, period, t0, duration, depth);
        let ev = events(&lc, period, t0, duration, &Params::default());
        let epochs: Vec<i64> = ev.iter().map(|e| e.epoch).collect();
        assert_eq!(epochs, (0..7).collect::<Vec<_>>());
        for e in &ev {
            assert!((e.cover - 1.0).abs() <= 1.0 / 90.0 + 1e-12, "{e:?}");
            assert!((e.depth - depth).abs() < 4.0 * e.depth_err, "{e:?}");
            assert_eq!(e.snr, e.depth / e.depth_err);
            assert_eq!((e.depth, e.depth_err), box_fit(e.w, e.h).unwrap());
        }
        assert!(ok(&ev));
        // Sums are those of the points in the box, in point order.
        let d = weighted(&lc).unwrap();
        let (mut w, mut h) = (0.0, 0.0);
        for ((&t, &wi), &wy) in d.time.iter().zip(&d.w).zip(&d.wy) {
            let x = t - t0 + duration / 2.0;
            if x.rem_euclid(period) < duration && (x / period).floor() == 3.0 {
                w += wi;
                h += wy;
            }
        }
        assert_eq!((ev[3].w, ev[3].h), (w, h));
    }

    #[test]
    fn epochs_follow_the_box_window() {
        // Period 10, t0 0, duration 2: the box is [-1, 1) around each centre.
        let time = vec![-1.5, -1.0, 0.0, 0.999, 1.0, 9.0, 11.5, 19.5, -10.5];
        let n = time.len();
        let lc = LightCurve {
            time,
            flux: vec![1.0; n],
            flux_err: vec![0.1; n],
        };
        let p = Params {
            cadence_minutes: 1440.0,
            ..Params::default()
        };
        let ev = events(&lc, 10.0, 0.0, 2.0, &p);
        let got: Vec<(i64, usize)> = ev.iter().map(|e| (e.epoch, e.n)).collect();
        assert_eq!(got, vec![(-1, 1), (0, 3), (1, 1), (2, 1)]);
        assert_eq!(ev[1].cover, 1.5);
        assert!(ev.iter().all(|e| e.depth == 0.0 && e.snr == 0.0));
    }

    #[test]
    fn a_gap_lowers_cover() {
        let (period, t0, duration) = (5.0, 3.0, 0.2);
        let lc = flat_curve(0.0, 27.0, 2.0, 2e-4, 4);
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| !(lc.time[i] > 8.0 && lc.time[i] < 8.05))
            .collect();
        let gapped = LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        };
        let ev = events(&gapped, period, t0, duration, &Params::default());
        let e1 = ev.iter().find(|e| e.epoch == 1).unwrap();
        assert!(e1.cover > 0.7 && e1.cover < 0.8, "{e1:?}");
    }

    #[test]
    fn degenerate_input_gives_no_events() {
        let p = Params::default();
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        assert!(events(&empty, 3.0, 1.0, 0.1, &p).is_empty());
        let lc = flat_curve(0.0, 27.0, 2.0, 2e-4, 5);
        for (per, t0, dur) in [
            (0.0, 1.0, 0.1),
            (-3.0, 1.0, 0.1),
            (f64::NAN, 1.0, 0.1),
            (f64::INFINITY, 1.0, 0.1),
            (3.0, f64::NAN, 0.1),
            (3.0, 1.0, 0.0),
            (3.0, 1.0, f64::INFINITY),
        ] {
            assert!(events(&lc, per, t0, dur, &p).is_empty());
        }
        // A cadence that is not finite and positive gives covers that never
        // pass, whatever the minimum cover.
        for c in [0.0, -2.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for cover_min in [0.5, 0.0, -1.0, f64::NEG_INFINITY] {
                let q = Params {
                    cadence_minutes: c,
                    event_cover_min: cover_min,
                    ..Params::default()
                };
                let ev = events(&lc, 3.0, 1.0, 0.1, &q);
                assert!(!ev.is_empty());
                assert!(ev.iter().all(|e| e.cover.is_nan()), "{c} {ev:?}");
                assert!(!two_event_ok(&ev, &q), "cadence {c}, cover_min {cover_min}");
            }
        }
    }
}
