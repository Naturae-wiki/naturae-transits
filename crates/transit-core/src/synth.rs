//! Deterministic noise and box injection, for tests and validation.

use crate::LightCurve;

/// splitmix64 generator.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1): top 53 bits over 2^53.
    pub fn uniform(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / 9_007_199_254_740_992.0
    }

    /// Approximately standard normal: sum of 12 uniforms minus 6.
    pub fn gaussian(&mut self) -> f64 {
        let mut s = 0.0;
        for _ in 0..12 {
            s += self.uniform();
        }
        s - 6.0
    }
}

/// Flat curve, flux = 1 + sigma * gaussian, flux_err = sigma.
pub fn flat_curve(
    start: f64,
    days: f64,
    cadence_minutes: f64,
    sigma: f64,
    seed: u64,
) -> LightCurve {
    let step = cadence_minutes / 1440.0;
    let n = (days / step).round() as usize;
    let mut rng = Rng::new(seed);
    let mut time = Vec::with_capacity(n);
    let mut flux = Vec::with_capacity(n);
    for i in 0..n {
        time.push(start + i as f64 * step);
        flux.push(1.0 + sigma * rng.gaussian());
    }
    LightCurve {
        time,
        flux,
        flux_err: vec![sigma; n],
    }
}

/// Multiplies flux by (1 - depth) inside a periodic box transit.
pub fn inject_box(lc: &mut LightCurve, period: f64, t0: f64, duration: f64, depth: f64) {
    for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
        if (t - t0 + duration / 2.0).rem_euclid(period) < duration {
            *f *= 1.0 - depth;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_reproducible() {
        let mut a = Rng::new(1);
        let mut b = Rng::new(1);
        for _ in 0..3 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn flat_curve_shape_and_mean() {
        let lc = flat_curve(0.0, 27.0, 2.0, 5e-4, 7);
        assert_eq!(lc.time.len(), 19440);
        assert_eq!(lc.flux.len(), 19440);
        let mean = lc.flux.iter().sum::<f64>() / lc.flux.len() as f64;
        assert!((mean - 1.0).abs() < 1e-4);
    }

    #[test]
    fn inject_box_lowers_exactly_in_transit_points() {
        let base = flat_curve(0.0, 27.0, 2.0, 5e-4, 7);
        let mut lc = base.clone();
        let (period, t0, duration) = (3.0, 1.0, 0.1);
        inject_box(&mut lc, period, t0, duration, 0.01);
        let mut n_in = 0;
        for i in 0..lc.time.len() {
            let inside = (lc.time[i] - t0 + duration / 2.0).rem_euclid(period) < duration;
            if inside {
                n_in += 1;
                assert_eq!(lc.flux[i], base.flux[i] * 0.99);
            } else {
                assert_eq!(lc.flux[i], base.flux[i]);
            }
        }
        assert!(n_in > 0);
    }
}
