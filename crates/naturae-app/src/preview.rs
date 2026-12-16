//! The light curve of a downloaded file, for the screen only.
//!
//! The bytes are those of [`Event::Downloaded`], the same the engine read
//! (the loop deletes its copy after the analysis). They are read and
//! cleaned with the engine's own code (`transit_core::fits::read_sector`,
//! `prepare::clean_sector`) and the default parameters, then binned for
//! drawing. Nothing here reaches the report: what was sent was hashed and
//! written before the event that carries the bytes.
//!
//! [`Event::Downloaded`]: naturae_client::events::Event::Downloaded

use std::sync::Arc;

use transit_core::Params;
use transit_core::fits::read_sector;
use transit_core::prepare::clean_sector;

use crate::star_icon::{Look, look_of};

/// Bins across one sector in the big chart (the mockup's 360).
pub const BINS: usize = 360;
/// Bins across the window of the folded curve.
pub const FOLD_BINS: usize = 60;

/// One sector, cleaned, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub sector: u16,
    /// Measurements kept after cleaning (the report's `n_points` for the
    /// same file and parameters).
    pub n_points: usize,
    /// Days from the first kept measurement to the last (the report's
    /// `baseline_days`).
    pub span_days: f64,
    /// Time of the first kept measurement, BTJD: "day 0" of the chart.
    pub t0: f64,
    /// Every kept measurement: (days since `t0`, change from the usual
    /// brightness in parts per million). Kept for the fold.
    pub points: Vec<(f32, f32)>,
    /// [`BINS`] bins over the span: (day at the bin's centre, mean change
    /// in ppm). Empty bins (gaps in the data) are left out.
    pub bins: Vec<(f32, f32)>,
}

/// What became of one downloaded file.
#[derive(Debug, Clone, PartialEq)]
pub enum SectorCurve {
    Ready(Preview),
    /// Read, but too few good measurements are left to search (the
    /// engine says "insufficient data" for it as well).
    TooFew,
    /// The file could not be read; the engine's words.
    Unreadable(String),
}

/// The curves of one star, one per downloaded file, in sector order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StarCurves {
    pub sectors: Vec<(u16, SectorCurve)>,
    /// The star's brightness and temperature, from the first file whose
    /// header gives them.
    pub look: Look,
}

impl StarCurves {
    /// The curve of `sector`, if it was drawn.
    pub fn ready(&self, sector: u16) -> Option<&Preview> {
        self.sectors.iter().find_map(|(s, c)| match c {
            SectorCurve::Ready(p) if *s == sector => Some(p),
            _ => None,
        })
    }

    /// Every curve that can be drawn.
    pub fn previews(&self) -> impl Iterator<Item = &Preview> {
        self.sectors.iter().filter_map(|(_, c)| match c {
            SectorCurve::Ready(p) => Some(p),
            _ => None,
        })
    }

    /// The sectors, in order.
    pub fn sector_list(&self) -> Vec<u16> {
        self.sectors.iter().map(|(s, _)| *s).collect()
    }
}

/// Reads, cleans and bins one file. `Ok(None)`: too few good measurements.
pub fn preview_of(bytes: &[u8]) -> Result<Option<Preview>, String> {
    let raw = read_sector(bytes).map_err(|e| e.to_string())?;
    let Some(lc) = clean_sector(&raw, &Params::default()) else {
        return Ok(None);
    };
    let (Some(&t0), Some(&t1)) = (lc.time.first(), lc.time.last()) else {
        return Ok(None);
    };
    let span_days = t1 - t0;
    let points: Vec<(f32, f32)> = lc
        .time
        .iter()
        .zip(&lc.flux)
        .map(|(&t, &f)| ((t - t0) as f32, ppm(f)))
        .collect();
    let bins = bin(&points, span_days as f32, BINS);
    Ok(Some(Preview {
        sector: raw.sector,
        n_points: lc.time.len(),
        span_days,
        t0,
        points,
        bins,
    }))
}

/// The curves of every file of a star. Slow enough (tens of milliseconds
/// per sector) to be kept off the window's thread.
pub fn star_curves(files: &[(u16, Arc<[u8]>)]) -> StarCurves {
    let mut sectors: Vec<(u16, SectorCurve)> = files
        .iter()
        .map(|(sector, bytes)| {
            let curve = match preview_of(bytes) {
                Ok(Some(p)) => SectorCurve::Ready(p),
                Ok(None) => SectorCurve::TooFew,
                Err(why) => SectorCurve::Unreadable(why),
            };
            (*sector, curve)
        })
        .collect();
    sectors.sort_by_key(|(s, _)| *s);
    let look = files
        .iter()
        .map(|(_, bytes)| look_of(bytes))
        .find(Look::is_known)
        .unwrap_or_default();
    StarCurves { sectors, look }
}

/// A relative flux as a change in parts per million.
fn ppm(flux: f64) -> f32 {
    ((flux - 1.0) * 1e6) as f32
}

/// The mean of the points in each of `n` equal bins over `0..=span`,
/// placed at the bin's centre. Empty bins are left out, so gaps stay gaps.
pub fn bin(points: &[(f32, f32)], span: f32, n: usize) -> Vec<(f32, f32)> {
    if n == 0 || span.is_nan() || span <= 0.0 {
        return Vec::new();
    }
    let width = f64::from(span) / n as f64;
    let mut sums = vec![(0.0f64, 0u32); n];
    for &(x, y) in points {
        if !(x.is_finite() && y.is_finite()) || x < 0.0 {
            continue;
        }
        let k = ((f64::from(x) / width) as usize).min(n - 1);
        sums[k].0 += f64::from(y);
        sums[k].1 += 1;
    }
    sums.iter()
        .enumerate()
        .filter(|(_, (_, count))| *count > 0)
        .map(|(k, (sum, count))| {
            (
                ((k as f64 + 0.5) * width) as f32,
                (sum / f64::from(*count)) as f32,
            )
        })
        .collect()
}

/// Half the width of the fold's window, in hours, for a dip lasting
/// `duration_days`: three durations each side, at least six hours.
pub fn fold_half_hours(duration_days: f64) -> f64 {
    (duration_days * 24.0 * 3.0).max(6.0)
}

/// The curve folded on `period_days` around the dips at `t0_btjd + k·P`:
/// (hours from the dip's centre, mean change in ppm) in [`FOLD_BINS`] bins
/// over ± `half_hours`. Empty bins are left out.
pub fn fold(preview: &Preview, period_days: f64, t0_btjd: f64, half_hours: f64) -> Vec<(f32, f32)> {
    if !(period_days > 0.0 && half_hours > 0.0) {
        return Vec::new();
    }
    let width = 2.0 * half_hours / FOLD_BINS as f64;
    let mut sums = vec![(0.0f64, 0u32); FOLD_BINS];
    for &(day, y) in &preview.points {
        let t = preview.t0 + f64::from(day);
        let phase = (t - t0_btjd + period_days / 2.0).rem_euclid(period_days) - period_days / 2.0;
        let hours = phase * 24.0;
        if hours.abs() >= half_hours {
            continue;
        }
        let k = (((hours + half_hours) / width) as usize).min(FOLD_BINS - 1);
        sums[k].0 += f64::from(y);
        sums[k].1 += 1;
    }
    sums.iter()
        .enumerate()
        .filter(|(_, (_, count))| *count > 0)
        .map(|(k, (sum, count))| {
            (
                (-half_hours + (k as f64 + 0.5) * width) as f32,
                (sum / f64::from(*count)) as f32,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bins_average_and_keep_gaps() {
        // Ten days; points only in days 0-2 and 6-10.
        let mut points = Vec::new();
        for i in 0..200 {
            let x = i as f32 * 0.05;
            if !(2.0..6.0).contains(&x) {
                points.push((x, if x < 1.0 { 100.0 } else { 0.0 }));
            }
        }
        let bins = bin(&points, 10.0, 10);
        let days: Vec<f32> = bins.iter().map(|b| b.0).collect();
        assert_eq!(days, vec![0.5, 1.5, 6.5, 7.5, 8.5, 9.5]);
        assert_eq!(bins[0].1, 100.0);
        assert_eq!(bins[1].1, 0.0);
    }

    #[test]
    fn the_last_point_falls_in_the_last_bin() {
        let bins = bin(&[(0.0, 1.0), (4.0, 3.0)], 4.0, 4);
        assert_eq!(bins, vec![(0.5, 1.0), (3.5, 3.0)]);
    }

    #[test]
    fn nothing_to_bin_gives_nothing() {
        assert!(bin(&[], 4.0, 4).is_empty());
        assert!(bin(&[(0.0, 1.0)], 0.0, 4).is_empty());
        assert!(bin(&[(0.0, 1.0)], 4.0, 0).is_empty());
    }

    /// A flat curve with a 300 ppm box every 3 days, 2 hours long, centred
    /// on day 1 + 3k.
    fn boxed() -> Preview {
        let points: Vec<(f32, f32)> = (0..(12 * 720))
            .map(|i| {
                let day = i as f64 / 720.0;
                let phase = (day - 1.0 + 1.5).rem_euclid(3.0) - 1.5;
                let y = if phase.abs() < 1.0 / 24.0 {
                    -300.0
                } else {
                    0.0
                };
                (day as f32, y)
            })
            .collect();
        Preview {
            sector: 1,
            n_points: points.len(),
            span_days: 12.0,
            t0: 2000.0,
            bins: bin(&points, 12.0, BINS),
            points,
        }
    }

    #[test]
    fn the_fold_puts_the_dip_in_the_middle() {
        let p = boxed();
        let folded = fold(&p, 3.0, 2001.0, 6.0);
        assert_eq!(folded.len(), FOLD_BINS);
        for &(hours, y) in &folded {
            if hours.abs() < 0.8 {
                assert_eq!(y, -300.0, "at {hours} h");
            } else if hours.abs() > 1.2 {
                assert_eq!(y, 0.0, "at {hours} h");
            }
        }
        // The same dips seen from another epoch k·P away.
        assert_eq!(fold(&p, 3.0, 2007.0, 6.0), folded);
    }

    #[test]
    fn a_wrong_period_smears_the_dip() {
        let p = boxed();
        let folded = fold(&p, 3.3, 2001.0, 6.0);
        let deepest = folded.iter().map(|b| b.1).fold(f32::INFINITY, f32::min);
        assert!(deepest > -300.0, "{deepest}");
    }

    #[test]
    fn the_fold_window_follows_the_duration() {
        assert_eq!(fold_half_hours(0.01), 6.0);
        assert!((fold_half_hours(0.125) - 9.0).abs() < 1e-9);
        assert!(fold(&boxed(), 0.0, 2001.0, 6.0).is_empty());
    }

    #[test]
    fn an_unreadable_file_says_why() {
        let curves = star_curves(&[(3, Arc::from(&b"not a fits file"[..]))]);
        match &curves.sectors[0] {
            (3, SectorCurve::Unreadable(why)) => assert!(!why.is_empty()),
            other => panic!("{other:?}"),
        }
        assert!(curves.ready(3).is_none());
    }
}
