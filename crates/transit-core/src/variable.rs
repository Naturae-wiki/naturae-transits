//! Periodic-variable label of a sector.
//!
//! A sector gets the label when all of these hold:
//! - it has no periodic transit signal (the caller's decision);
//! - `variable_snr_min` is finite and positive, and the best white box
//!   ([`crate::bls::search`]) has `snr >= variable_snr_min`;
//! - of that box's events ([`crate::events`]), those with
//!   `cover >= event_cover_min` whose centre is not at an orbit edge
//!   ([`crate::edges`]) number `n >= variable_min_events`, and `n >= 1`;
//! - at least 80 % of those `n` events (`5 * n_ok >= 4 * n`, integers) have
//!   a depth of at least half the median of their depths
//!   ([`crate::prepare::median`]): the variation repeats every cycle, it is
//!   not one event.
//!
//! The label reports the box's period, white `snr`, depth (`amplitude`) and
//! `n`. It says that the star varies strongly and periodically and that the
//! transit search sees little there; it is not a planet candidate.

use crate::bls::BlsPeak;
use crate::edges::Edges;
use crate::events::{away_from_edges, events};
use crate::prepare::median;
use crate::{LightCurve, Params, PeriodicVariable};

/// The label of a sector without a periodic transit signal, from its best
/// white box `white`; `None` when a condition of the module documentation
/// fails.
pub fn label(
    sector: u16,
    lc: &LightCurve,
    white: Option<&BlsPeak>,
    edges: &Edges,
    p: &Params,
) -> Option<PeriodicVariable> {
    let min = p.variable_snr_min;
    if !(min > 0.0 && min.is_finite()) {
        return None;
    }
    let k = white.filter(|k| k.snr >= min)?;
    let all = events(lc, k.period, k.t0, k.duration, p);
    let depths: Vec<f64> = away_from_edges(&all, k.period, k.t0, edges)
        .iter()
        .filter(|e| e.cover >= p.event_cover_min)
        .map(|e| e.depth)
        .collect();
    let n = depths.len();
    if n == 0 || n < p.variable_min_events {
        return None;
    }
    let half = median(&mut depths.clone()) / 2.0;
    let n_ok = depths.iter().filter(|&&d| d >= half).count();
    if n_ok.saturating_mul(5) < n.saturating_mul(4) {
        return None;
    }
    Some(PeriodicVariable {
        sector,
        period_days: k.period,
        snr_white: k.snr,
        amplitude: k.depth,
        n_events: u32::try_from(n).unwrap_or(u32::MAX),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bls::search;
    use crate::synth::{flat_curve, inject_box};

    const SIGMA: f64 = 5e-4;

    fn quiet(seed: u64) -> LightCurve {
        flat_curve(1325.0, 27.0, 2.0, SIGMA, seed)
    }

    /// `1 + a * sin(2 pi t / period)` on white noise ([`crate::synth::wave`]).
    fn sinusoid(seed: u64, period: f64, a: f64) -> LightCurve {
        let mut lc = quiet(seed);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f += a * crate::synth::wave(t / period);
        }
        lc
    }

    fn label_of(lc: &LightCurve, p: &Params) -> Option<PeriodicVariable> {
        let white = search(lc, p);
        label(3, lc, white.as_ref(), &Edges::new(lc, p), p)
    }

    #[test]
    fn large_sinusoid_is_a_variable() {
        let p = Params::default();
        let lc = sinusoid(1, 1.3, 0.01);
        let v = label_of(&lc, &p).expect("label");
        println!("{v:?}");
        let white = search(&lc, &p).unwrap();
        assert_eq!(v.sector, 3);
        assert_eq!(v.period_days.to_bits(), white.period.to_bits());
        assert_eq!(v.snr_white.to_bits(), white.snr.to_bits());
        assert_eq!(v.amplitude.to_bits(), white.depth.to_bits());
        assert!(v.snr_white >= p.variable_snr_min);
        assert!(v.n_events >= 5);
        // The box folds the sinusoid at its period (or a multiple of it).
        let cycles = v.period_days / 1.3;
        assert!((cycles - cycles.round()).abs() < 0.02, "{v:?}");
    }

    #[test]
    fn single_deep_event_is_not_a_variable() {
        let p = Params::default();
        let mut lc = quiet(2);
        inject_box(&mut lc, 1000.0, 1338.2, 0.2, 0.02);
        let white = search(&lc, &p).unwrap();
        assert!(white.snr >= p.variable_snr_min, "{white:?}");
        assert_eq!(label_of(&lc, &p), None);
        // Even when the box is forced to a short period with many events:
        // one deep event among flat ones fails the 80 % rule.
        let forced = BlsPeak {
            period: 2.0,
            t0: 1338.2,
            duration: 0.2,
            ..white
        };
        assert_eq!(label(3, &lc, Some(&forced), &Edges::new(&lc, &p), &p), None);
    }

    #[test]
    fn quiet_curve_is_not_a_variable() {
        let p = Params::default();
        for seed in [3, 4, 5] {
            let lc = quiet(seed);
            assert!(search(&lc, &p).unwrap().snr < p.variable_snr_min);
            assert_eq!(label_of(&lc, &p), None, "seed {seed}");
        }
    }

    #[test]
    fn threshold_and_event_count() {
        let lc = sinusoid(6, 1.3, 0.01);
        let base = Params::default();
        let white = search(&lc, &base).unwrap();
        let v = label_of(&lc, &base).unwrap();
        // Exactly at the threshold passes; just above does not.
        let at = Params {
            variable_snr_min: white.snr,
            ..Params::default()
        };
        assert_eq!(label_of(&lc, &at), Some(v.clone()));
        let above = Params {
            variable_snr_min: white.snr * (1.0 + 1e-12),
            ..Params::default()
        };
        assert_eq!(label_of(&lc, &above), None);
        // Not finite or not positive: disabled.
        for x in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let q = Params {
                variable_snr_min: x,
                ..Params::default()
            };
            assert_eq!(label_of(&lc, &q), None, "{x}");
        }
        // Event count: exactly n passes, n + 1 does not.
        let n = v.n_events as usize;
        let q = Params {
            variable_min_events: n,
            ..Params::default()
        };
        assert!(label_of(&lc, &q).is_some());
        let q = Params {
            variable_min_events: n + 1,
            ..Params::default()
        };
        assert_eq!(label_of(&lc, &q), None);
        // No white peak: no label.
        assert_eq!(label(3, &lc, None, &Edges::new(&lc, &base), &base), None);
    }

    /// A noiseless curve with one event per entry of `depths`, every 2 d
    /// from 1326, ending `tail` days after the last one; the label of the
    /// box at those events.
    fn by_depths(depths: &[f64], tail: f64, p: &Params) -> Option<PeriodicVariable> {
        let (period, t0, duration) = (2.0, 1326.0, 0.2);
        let end = t0 + (depths.len() as f64 - 1.0) * period + tail;
        let time: Vec<f64> = (0..)
            .map(|i| 1325.0 + f64::from(i) / 720.0)
            .take_while(|&t| t <= end)
            .collect();
        let n = time.len();
        let mut lc = LightCurve {
            time,
            flux: vec![1.0; n],
            flux_err: vec![SIGMA; n],
        };
        for (k, &d) in depths.iter().enumerate() {
            inject_box(&mut lc, 1000.0, t0 + k as f64 * period, duration, d);
        }
        let peak = BlsPeak {
            period,
            t0,
            duration,
            depth: 0.01,
            depth_err: 1e-4,
            snr: 100.0,
            sde: 10.0,
        };
        label(3, &lc, Some(&peak), &Edges::new(&lc, p), p)
    }

    #[test]
    fn eighty_percent_rule_by_hand() {
        let p = Params::default();
        let n_events = |d: &[f64]| by_depths(d, 1.0, &p).map(|v| v.n_events);
        // Five events, one shallow: 4 of 5 is exactly 80 %, a label.
        assert_eq!(n_events(&[0.01, 0.01, 0.001, 0.01, 0.01]), Some(5));
        // Two shallow: 3 of 5, none.
        assert_eq!(n_events(&[0.01, 0.001, 0.001, 0.01, 0.01]), None);
        // Thirteen events: 11 of 13 deep (85 %) passes, 10 of 13 (77 %) not.
        let mut d = vec![0.01; 13];
        d[0] = 0.001;
        d[7] = 0.001;
        assert_eq!(n_events(&d), Some(13));
        d[12] = 0.001;
        assert_eq!(n_events(&d), None);
        // The bar is half the median (0.005 here).
        assert_eq!(n_events(&[0.01, 0.0051, 0.0051, 0.01, 0.01]), Some(5));
        assert_eq!(n_events(&[0.01, 0.0049, 0.0049, 0.01, 0.01]), None);
    }

    #[test]
    fn events_counted_need_cover_and_no_edge() {
        let p = Params::default();
        // Four events: one fewer than the default minimum.
        assert_eq!(by_depths(&[0.01; 4], 1.0, &p), None);
        let four = Params {
            variable_min_events: 4,
            ..Params::default()
        };
        assert_eq!(
            by_depths(&[0.01; 4], 1.0, &four).map(|v| v.n_events),
            Some(4)
        );
        // The curve ends 0.3 d after the fifth event: at the edge, not
        // counted; with the edge rule off it counts.
        assert_eq!(by_depths(&[0.01; 5], 0.3, &p), None);
        let no_edge = Params {
            edge_days: 0.0,
            ..Params::default()
        };
        assert_eq!(
            by_depths(&[0.01; 5], 0.3, &no_edge).map(|v| v.n_events),
            Some(5)
        );
        // The curve ends inside the fifth event (cover about 0.25): not
        // counted.
        assert_eq!(by_depths(&[0.01; 5], -0.05, &no_edge), None);
        // A minimum of zero still needs one event.
        let zero = Params {
            variable_min_events: 0,
            ..Params::default()
        };
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        let peak = BlsPeak {
            period: 2.0,
            t0: 1326.0,
            duration: 0.2,
            depth: 0.01,
            depth_err: 1e-4,
            snr: 100.0,
            sde: 10.0,
        };
        assert_eq!(
            label(3, &empty, Some(&peak), &Edges::new(&empty, &zero), &zero),
            None
        );
    }
}
