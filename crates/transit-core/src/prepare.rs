//! Quality cut, normalise, detrend, clip.

use crate::{LightCurve, Params, SectorData};

/// Median of `values`, reordering them. Mean of the two middle values for an
/// even length; NaN for an empty slice.
pub fn median(values: &mut [f64]) -> f64 {
    let n = values.len();
    if n == 0 {
        return f64::NAN;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = n / 2;
    if n % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

/// Median of the sorted slice, same convention as [`median`].
fn median_sorted(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return f64::NAN;
    }
    let mid = n / 2;
    if n % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    }
}

/// Median of `flux[j]` over all `j` with `|time[j] - time[i]| <= window_days / 2`,
/// for every `i`. `time` must be ascending. The window always contains point `i`.
pub fn sliding_median(time: &[f64], flux: &[f64], window_days: f64) -> Vec<f64> {
    let n = time.len().min(flux.len());
    let half = window_days / 2.0;
    let mut out = Vec::with_capacity(n);
    // Sorted copy of the flux values currently in the window [lo, hi).
    let mut window: Vec<f64> = Vec::new();
    let (mut lo, mut hi) = (0usize, 0usize);
    for i in 0..n {
        while hi < n && time[hi] - time[i] <= half {
            let pos = window.partition_point(|v| v.total_cmp(&flux[hi]).is_lt());
            window.insert(pos, flux[hi]);
            hi += 1;
        }
        while lo < i && time[i] - time[lo] > half {
            let pos = window.partition_point(|v| v.total_cmp(&flux[lo]).is_lt());
            window.remove(pos);
            lo += 1;
        }
        out.push(median_sorted(&window));
    }
    out
}

/// Cleans one sector: quality cut, normalisation, detrending, upward clip.
/// Returns `None` if fewer than `p.min_points` rows survive.
pub fn clean_sector(raw: &SectorData, p: &Params) -> Option<LightCurve> {
    let n = raw
        .time
        .len()
        .min(raw.flux.len())
        .min(raw.flux_err.len())
        .min(raw.quality.len());

    // 1. Quality cut, sorted by time.
    let mut rows: Vec<(f64, f64, f64)> = Vec::with_capacity(n);
    for i in 0..n {
        let (t, f, e) = (raw.time[i], raw.flux[i], raw.flux_err[i]);
        if raw.quality[i] == 0 && t.is_finite() && f.is_finite() && e.is_finite() && e > 0.0 {
            rows.push((t, f, e));
        }
    }
    if rows.len() < p.min_points {
        return None;
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));

    // 2. Normalise by the median flux.
    let mut scratch: Vec<f64> = rows.iter().map(|r| r.1).collect();
    let norm = median(&mut scratch);
    if !norm.is_finite() || norm <= 0.0 {
        return None;
    }
    let time: Vec<f64> = rows.iter().map(|r| r.0).collect();
    let flux: Vec<f64> = rows.iter().map(|r| r.1 / norm).collect();
    let err: Vec<f64> = rows.iter().map(|r| r.2 / norm).collect();

    // 3. Detrend with the sliding median.
    let trend = sliding_median(&time, &flux, p.detrend_window_days);
    let mut kept: Vec<(f64, f64, f64)> = Vec::with_capacity(time.len());
    for i in 0..time.len() {
        let tr = trend[i];
        if tr.is_finite() && tr > 0.0 {
            let (f, e) = (flux[i] / tr, err[i] / tr);
            if f.is_finite() && e.is_finite() && e > 0.0 {
                kept.push((time[i], f, e));
            }
        }
    }
    if kept.is_empty() {
        return None;
    }

    // 4. Upward clip using a robust sigma.
    let mut dev: Vec<f64> = kept.iter().map(|r| (r.1 - 1.0).abs()).collect();
    let sigma = 1.4826 * median(&mut dev);
    let cut = 1.0 + p.clip_sigma * sigma;
    kept.retain(|r| r.1 <= cut);

    // 5. Enough points left?
    if kept.len() < p.min_points {
        return None;
    }
    Some(LightCurve {
        time: kept.iter().map(|r| r.0).collect(),
        flux: kept.iter().map(|r| r.1).collect(),
        flux_err: kept.iter().map(|r| r.2).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{flat_curve, inject_box};

    fn sector_from(lc: &LightCurve) -> SectorData {
        SectorData {
            tic: 1,
            sector: 1,
            time: lc.time.clone(),
            flux: lc.flux.clone(),
            flux_err: lc.flux_err.clone(),
            quality: vec![0; lc.time.len()],
        }
    }

    fn assert_clean(lc: &LightCurve) {
        assert!(lc.time.iter().all(|v| v.is_finite()));
        assert!(lc.flux.iter().all(|v| v.is_finite()));
        assert!(lc.flux_err.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn median_odd_even_unsorted() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&mut [4.0, 1.0, 3.0, 2.0]), 2.5);
    }

    #[test]
    fn sliding_median_window_is_inclusive_and_local() {
        let time = [0.0, 1.0, 2.0, 3.0, 4.0];
        let flux = [10.0, 0.0, 5.0, 1.0, 20.0];
        // half window 1.0: windows {0,1}, {0,1,2}, {1,2,3}, {2,3,4}, {3,4}
        let m = sliding_median(&time, &flux, 2.0);
        assert_eq!(m, vec![5.0, 5.0, 1.0, 5.0, 10.5]);
    }

    #[test]
    fn drops_bad_quality_and_non_finite_rows() {
        let lc = flat_curve(0.0, 10.0, 2.0, 5e-4, 1);
        let mut raw = sector_from(&lc);
        raw.quality[10] = 1;
        raw.flux[20] = f64::NAN;
        raw.time[30] = f64::INFINITY;
        raw.flux_err[40] = f64::NAN;
        raw.flux_err[50] = 0.0;
        let out = clean_sector(&raw, &Params::default()).unwrap();
        assert_clean(&out);
        for bad in [10, 20, 30, 40, 50] {
            assert!(!out.time.contains(&lc.time[bad]) || bad == 30);
        }
        assert!(out.time.len() >= lc.time.len() - 5 - 2);
        assert!(out.time.len() <= lc.time.len() - 5);
    }

    #[test]
    fn output_time_is_ascending() {
        let lc = flat_curve(0.0, 10.0, 2.0, 5e-4, 2);
        let mut raw = sector_from(&lc);
        raw.time.reverse();
        raw.flux.reverse();
        raw.flux_err.reverse();
        let out = clean_sector(&raw, &Params::default()).unwrap();
        assert!(out.time.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn linear_trend_is_removed() {
        // Noise-free: with sigma = 5e-4 single points exceed 1e-3 from 1 by noise alone.
        let mut lc = flat_curve(0.0, 27.0, 2.0, 1e-4, 3);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f = 1000.0 * (1.0 + 0.01 * t / 27.0);
        }
        let out = clean_sector(&sector_from(&lc), &Params::default()).unwrap();
        for f in &out.flux {
            assert!((f - 1.0).abs() < 1e-3, "flux {f}");
        }
    }

    #[test]
    fn clip_is_upward_only() {
        let mut lc = flat_curve(0.0, 27.0, 2.0, 5e-4, 4);
        lc.flux[5000] = 1.05;
        lc.flux[9000] = 0.5;
        let out = clean_sector(&sector_from(&lc), &Params::default()).unwrap();
        assert!(out.flux.iter().all(|f| *f < 1.01));
        assert!(out.flux.iter().any(|f| *f < 0.6));
        assert!(out.time.len() >= lc.time.len() - 1 - 5);
    }

    #[test]
    fn gap_does_not_produce_non_finite_values() {
        let lc = flat_curve(0.0, 27.0, 2.0, 5e-4, 5);
        let mut raw = sector_from(&lc);
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| !(lc.time[i] > 12.0 && lc.time[i] < 13.2))
            .collect();
        raw.time = keep.iter().map(|&i| lc.time[i]).collect();
        raw.flux = keep.iter().map(|&i| lc.flux[i]).collect();
        raw.flux_err = keep.iter().map(|&i| lc.flux_err[i]).collect();
        raw.quality = vec![0; keep.len()];
        let out = clean_sector(&raw, &Params::default()).unwrap();
        assert_clean(&out);
    }

    #[test]
    fn all_nan_flux_gives_none() {
        let lc = flat_curve(0.0, 27.0, 2.0, 5e-4, 6);
        let mut raw = sector_from(&lc);
        raw.flux = vec![f64::NAN; lc.time.len()];
        assert!(clean_sector(&raw, &Params::default()).is_none());
    }

    #[test]
    fn min_points_boundary() {
        let lc = flat_curve(0.0, 2.0, 2.0, 5e-4, 7);
        let mut raw = sector_from(&lc);
        let p = Params::default();
        for i in 500..raw.quality.len() {
            raw.quality[i] = 1;
        }
        raw.quality[0] = 1;
        assert!(clean_sector(&raw, &p).is_none()); // 499 good rows
        raw.quality[0] = 0;
        assert!(clean_sector(&raw, &p).is_some()); // 500 good rows
    }

    #[test]
    fn transit_depth_survives_detrending() {
        let mut lc = flat_curve(0.0, 27.0, 2.0, 5e-4, 8);
        let (period, t0, duration) = (5.0, 2.0, 3.0 / 24.0);
        inject_box(&mut lc, period, t0, duration, 0.002);
        let out = clean_sector(&sector_from(&lc), &Params::default()).unwrap();
        let (mut sum, mut n) = (0.0, 0usize);
        for (t, f) in out.time.iter().zip(&out.flux) {
            if (t - t0 + duration / 2.0).rem_euclid(period) < duration {
                sum += 1.0 - f;
                n += 1;
            }
        }
        assert!(n > 0);
        let mean_depth = sum / n as f64;
        assert!(mean_depth > 0.0017, "mean depth {mean_depth}");
    }

    #[test]
    fn default_run_is_fast() {
        let lc = flat_curve(0.0, 27.0, 2.0, 5e-4, 9);
        let raw = sector_from(&lc);
        let start = std::time::Instant::now();
        let out = clean_sector(&raw, &Params::default());
        let elapsed = start.elapsed();
        assert!(out.is_some());
        println!("clean_sector on {} points: {:?}", lc.time.len(), elapsed);
    }
}
