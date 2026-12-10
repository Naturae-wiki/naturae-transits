//! The light curve shown in the window.
//!
//! With `--fits <file>` (or when the validation file of π Mensae is found in
//! the repository) the curve is read and cleaned by `transit-core`, the same
//! way the `dump` command does it, then binned for drawing. Otherwise the app
//! uses a copy of the mockup's `data.json`, built into the binary, which holds
//! the same curve already binned.

use std::path::Path;

use transit_core::Params;
use transit_core::fits::read_sector;
use transit_core::prepare::clean_sector;

/// The period and first dip of the best match, in days. They are the values
/// shown in the mockup; this prototype does not run the period search.
pub const PERIOD_DAYS: f64 = 6.27;
const FIRST_DIP_DAYS: f64 = 0.202;

/// Number of bins across the whole sector, and the fold window.
const BINS: usize = 360;
const FOLD_HALF_HOURS: f64 = 12.0;
const FOLD_BIN_HOURS: f64 = 0.4;

pub struct Curve {
    /// (day since the first measurement, brightness change in ppm)
    pub full: Vec<(f32, f32)>,
    /// (hours from the dip centre, brightness change in ppm)
    pub fold: Vec<(f32, f32)>,
    /// Days of the expected dips.
    pub transits: Vec<f32>,
    /// Measurements kept after cleaning.
    pub measurements: usize,
    /// Days from the first to the last measurement.
    pub span_days: f64,
    /// Where the numbers came from, for the log line at start.
    pub source: String,
}

/// Validation file of π Mensae, sector 1, relative to this crate.
const DEFAULT_FITS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../validation/data/261136679/tess2018206045859-s0001-0000000261136679-0120-s_lc.fits"
);

pub fn load(fits: Option<&Path>) -> Curve {
    let path = fits.unwrap_or_else(|| Path::new(DEFAULT_FITS));
    match from_fits(path) {
        Ok(curve) => curve,
        Err(why) => {
            if fits.is_some() {
                eprintln!("{}: {why}; using the built-in copy", path.display());
            }
            embedded()
        }
    }
}

fn from_fits(path: &Path) -> Result<Curve, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let raw = read_sector(&bytes).map_err(|e| e.to_string())?;
    let lc = clean_sector(&raw, &Params::default()).ok_or("too few usable points")?;
    let (Some(&t0), Some(&t1)) = (lc.time.first(), lc.time.last()) else {
        return Err("empty light curve".into());
    };
    let span = t1 - t0;

    // Whole sector: mean of each bin, placed at the bin centre.
    let width = span / BINS as f64;
    let mut sums = vec![(0.0f64, 0usize); BINS];
    for (&t, &f) in lc.time.iter().zip(&lc.flux) {
        let k = (((t - t0) / width) as usize).min(BINS - 1);
        sums[k].0 += f;
        sums[k].1 += 1;
    }
    let full = bins_to_points(&sums, |k| (k as f64 + 0.5) * width);

    // Folded on the best period, around the dip.
    let epoch = t0 + FIRST_DIP_DAYS;
    let n_fold = (2.0 * FOLD_HALF_HOURS / FOLD_BIN_HOURS).round() as usize;
    let mut fold_sums = vec![(0.0f64, 0usize); n_fold];
    for (&t, &f) in lc.time.iter().zip(&lc.flux) {
        let phase = (t - epoch + PERIOD_DAYS / 2.0).rem_euclid(PERIOD_DAYS) - PERIOD_DAYS / 2.0;
        let hours = phase * 24.0;
        if hours.abs() < FOLD_HALF_HOURS {
            let k = (((hours + FOLD_HALF_HOURS) / FOLD_BIN_HOURS) as usize).min(n_fold - 1);
            fold_sums[k].0 += f;
            fold_sums[k].1 += 1;
        }
    }
    let fold = bins_to_points(&fold_sums, |k| {
        -FOLD_HALF_HOURS + (k as f64 + 0.5) * FOLD_BIN_HOURS
    });

    let transits = (0..)
        .map(|k| FIRST_DIP_DAYS + k as f64 * PERIOD_DAYS)
        .take_while(|&d| d <= span)
        .map(|d| d as f32)
        .collect();

    Ok(Curve {
        full,
        fold,
        transits,
        measurements: lc.time.len(),
        span_days: span,
        source: format!("read with transit-core from {}", path.display()),
    })
}

fn bins_to_points(sums: &[(f64, usize)], x_of: impl Fn(usize) -> f64) -> Vec<(f32, f32)> {
    sums.iter()
        .enumerate()
        .filter(|(_, (_, n))| *n > 0)
        .map(|(k, (s, n))| (x_of(k) as f32, ((s / *n as f64 - 1.0) * 1e6) as f32))
        .collect()
}

/// The copy of the mockup's data.json (same file as docs/design/mockups/data.json).
fn embedded() -> Curve {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../assets/data.json")).expect("built-in data.json");
    let pairs = |key: &str| -> Vec<(f32, f32)> {
        json[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((p[0].as_f64()? as f32, p[1].as_f64()? as f32)))
            .collect()
    };
    let transits = json["transits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_f64().map(|d| d as f32))
        .collect();
    Curve {
        full: pairs("full"),
        fold: pairs("fold"),
        transits,
        // The mockup's subtitle numbers for the same file.
        measurements: 18_259,
        span_days: 27.9,
        source: "built-in copy of data.json".into(),
    }
}

/// "18259" -> "18,259".
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_puts_commas_every_three_digits() {
        assert_eq!(thousands(7), "7");
        assert_eq!(thousands(18_259), "18,259");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn built_in_curve_has_the_mockup_data() {
        let c = embedded();
        assert_eq!(c.full.len(), 346);
        assert_eq!(c.fold.len(), 60);
        assert_eq!(c.transits.len(), 5);
    }
}
