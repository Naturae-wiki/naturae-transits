//! Segments of the cleaned curve and the orbit-edge rule.
//!
//! - A segment is a maximal run of the finite times of the cleaned curve,
//!   in curve order, in which no step `t[i] - t[i-1]` exceeds
//!   `segment_gap_days`. A `segment_gap_days` that is not finite and
//!   positive gives a single segment.
//! - The ends of a segment are its first and last time (equal for a
//!   segment of one point).
//! - A time `t` is at an edge when some segment end `b` has
//!   `|t - b| < edge_days`. For a time inside a segment this means closer
//!   than `edge_days` to the start or the end of that segment (the ends of
//!   other segments are farther). For a time in a gap between segments, or
//!   before the first or after the last time, it means closer than
//!   `edge_days` to one of the two neighbouring ends. A time exactly
//!   `edge_days` from the nearest end is not at an edge.
//! - With `edge_days` not finite and positive, or a curve without finite
//!   times, no time is at an edge. A time that is not finite is never at
//!   an edge.
//!
//! The rule only decides which events and dips are counted
//! ([`crate::analyze`], [`crate::dips`]); no point of the curve is removed.

use crate::{LightCurve, Params};

/// `(first, last)` time of every segment of `time`, in curve order.
pub fn segments(time: &[f64], segment_gap_days: f64) -> Vec<(f64, f64)> {
    let gap_valid = segment_gap_days > 0.0 && segment_gap_days.is_finite();
    let mut out = Vec::new();
    let mut current: Option<(f64, f64)> = None;
    for &t in time.iter().filter(|t| t.is_finite()) {
        current = match current {
            None => Some((t, t)),
            Some((first, last)) => {
                if gap_valid && t - last > segment_gap_days {
                    out.push((first, last));
                    Some((t, t))
                } else {
                    Some((first, t))
                }
            }
        };
    }
    out.extend(current);
    out
}

/// The segment ends of a cleaned curve and the edge distance.
#[derive(Debug, Clone, PartialEq)]
pub struct Edges {
    /// Every segment end, ascending (`total_cmp`).
    ends: Vec<f64>,
    edge_days: f64,
}

impl Edges {
    /// Segments of `lc.time` with `p.segment_gap_days`, edge distance
    /// `p.edge_days`.
    pub fn new(lc: &LightCurve, p: &Params) -> Self {
        let mut ends: Vec<f64> = Vec::new();
        for (first, last) in segments(&lc.time, p.segment_gap_days) {
            ends.push(first);
            ends.push(last);
        }
        ends.sort_by(|a, b| a.total_cmp(b));
        Self {
            ends,
            edge_days: p.edge_days,
        }
    }

    /// True if `t` is at an edge; see the module documentation.
    pub fn at_edge(&self, t: f64) -> bool {
        let d = self.edge_days;
        if !(d > 0.0 && d.is_finite()) {
            return false;
        }
        // The nearest end is the first one at or after `t`, or the one
        // before it.
        let i = self.ends.partition_point(|&b| b < t);
        let near = |b: Option<&f64>| b.is_some_and(|&b| (t - b).abs() < d);
        near(self.ends.get(i)) || near(i.checked_sub(1).and_then(|j| self.ends.get(j)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(time: Vec<f64>) -> LightCurve {
        let n = time.len();
        LightCurve {
            time,
            flux: vec![1.0; n],
            flux_err: vec![1e-3; n],
        }
    }

    /// Points every 0.01 d over `[a, b]`.
    fn run(a: f64, b: f64) -> Vec<f64> {
        let n = ((b - a) / 0.01).round() as usize;
        (0..=n).map(|i| a + i as f64 * 0.01).collect()
    }

    fn params(edge_days: f64) -> Params {
        Params {
            edge_days,
            segment_gap_days: 0.5,
            ..Params::default()
        }
    }

    /// Two segments, [10, 20] and [21, 30] (gap of 1 d).
    fn two_orbits() -> LightCurve {
        let mut t = run(10.0, 20.0);
        t.extend(run(21.0, 30.0));
        curve(t)
    }

    #[test]
    fn segments_split_at_steps_longer_than_the_gap() {
        let t = vec![0.0, 0.5, 1.0, 1.6, 1.7, 3.0];
        assert_eq!(segments(&t, 0.5), vec![(0.0, 1.0), (1.6, 1.7), (3.0, 3.0)]);
        // A step of exactly the gap does not split.
        assert_eq!(segments(&[0.0, 0.5], 0.5), vec![(0.0, 0.5)]);
        assert!(segments(&[], 0.5).is_empty());
        assert_eq!(segments(&[2.0], 0.5), vec![(2.0, 2.0)]);
        // Non-finite times are skipped.
        assert_eq!(
            segments(&[0.0, f64::NAN, 0.4, f64::INFINITY, 2.0], 0.5),
            vec![(0.0, 0.4), (2.0, 2.0)]
        );
        // A gap that is not finite and positive gives one segment.
        for g in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(segments(&t, g), vec![(0.0, 3.0)], "gap {g}");
        }
    }

    #[test]
    fn edges_inside_segments() {
        let e = Edges::new(&two_orbits(), &params(0.25));
        for t in [10.0, 10.1, 10.2, 19.8, 19.9, 20.0, 21.0, 21.2, 29.9, 30.0] {
            assert!(e.at_edge(t), "{t}");
        }
        for t in [10.3, 15.0, 19.7, 21.3, 25.0, 29.7] {
            assert!(!e.at_edge(t), "{t}");
        }
    }

    #[test]
    fn exactly_edge_days_away_is_not_at_an_edge() {
        // Ends and edge distance exactly representable.
        let lc = curve(vec![0.0, 0.25, 0.5, 0.75, 1.0, 2.0, 2.25, 2.5]);
        let e = Edges::new(&lc, &params(0.25));
        assert!(!e.at_edge(0.25));
        assert!(!e.at_edge(0.75));
        assert!(!e.at_edge(2.25));
        assert!(!e.at_edge(-0.25));
        assert!(!e.at_edge(2.75));
        let below = 0.25 - f64::EPSILON;
        assert!(e.at_edge(below));
        assert!(e.at_edge(1.0 - below));
    }

    #[test]
    fn centres_in_a_gap() {
        // Gap between 20 and 21: within 0.25 of either neighbouring end.
        let e = Edges::new(&two_orbits(), &params(0.25));
        assert!(e.at_edge(20.1));
        assert!(e.at_edge(20.8));
        assert!(!e.at_edge(20.5));
        // A wide edge distance covers the whole gap.
        let wide = Edges::new(&two_orbits(), &params(0.6));
        assert!(wide.at_edge(20.5));
    }

    #[test]
    fn before_and_after_the_curve() {
        let e = Edges::new(&two_orbits(), &params(0.25));
        assert!(e.at_edge(9.9));
        assert!(!e.at_edge(9.7));
        assert!(e.at_edge(30.2));
        assert!(!e.at_edge(31.0));
    }

    #[test]
    fn single_segment_has_only_the_sector_ends() {
        let e = Edges::new(&curve(run(10.0, 30.0)), &params(0.5));
        assert!(e.at_edge(10.2));
        assert!(e.at_edge(29.8));
        for t in [10.6, 20.0, 20.5, 21.0, 29.4] {
            assert!(!e.at_edge(t), "{t}");
        }
    }

    #[test]
    fn disabled_rule_and_degenerate_input() {
        let lc = two_orbits();
        for d in [0.0, -0.1, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let e = Edges::new(&lc, &params(d));
            for t in [10.0, 10.05, 20.0, 20.5, 21.0, 30.0] {
                assert!(!e.at_edge(t), "edge_days {d}, t {t}");
            }
        }
        let e = Edges::new(&lc, &params(0.25));
        assert!(!e.at_edge(f64::NAN));
        assert!(!e.at_edge(f64::INFINITY));
        assert!(!e.at_edge(f64::NEG_INFINITY));
        let empty = Edges::new(&curve(vec![]), &params(0.25));
        assert!(!empty.at_edge(10.0));
        let nan = Edges::new(&curve(vec![f64::NAN, f64::NAN]), &params(0.25));
        assert!(!nan.at_edge(10.0));
        // An invalid segment gap: one segment, only the sector ends count.
        let one = Edges::new(
            &lc,
            &Params {
                segment_gap_days: f64::NAN,
                ..params(0.25)
            },
        );
        assert!(one.at_edge(10.1));
        assert!(!one.at_edge(20.1));
        assert!(!one.at_edge(21.1));
        assert!(one.at_edge(29.9));
    }

    #[test]
    fn unsorted_times_do_not_panic() {
        let lc = curve(vec![5.0, 1.0, 3.0, 0.0, 9.0]);
        let e = Edges::new(&lc, &params(0.25));
        for t in [-1.0, 0.0, 2.0, 5.0, 10.0] {
            let _ = e.at_edge(t);
        }
    }
}
