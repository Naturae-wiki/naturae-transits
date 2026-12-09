//! Candidate stars from the bucket listing of a sector, shared by
//! `validate quiet` and `validate field`.
//!
//! Candidates are the TIC ids with a 2-minute light curve (`-s_lc.fits`, no
//! `fast-lc`) in a sector, in the key order of the paginated bucket listing
//! (which is TIC order). Each is screened, in this order: TIC id in the TOI
//! table; `TESSMAG` of the primary header missing or above [`TMAG_MAX`].
//! The ones that pass are downloaded and analysed with the run's parameters
//! (`Params::default()` unless `--params` is given).

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use transit_core::analyze::analyze;
use transit_core::{Params, PeriodicSignal, PeriodicVariable, SectorStatus, SingleDip};

use crate::mast;

/// Faintest magnitude kept: `TESSMAG <= TMAG_MAX`.
pub const TMAG_MAX: f64 = 10.0;
const TOI_URL: &str =
    "https://exoplanetarchive.ipac.caltech.edu/TAP/sync?query=select+tid+from+toi&format=csv";

/// TIC ids of the NASA Exoplanet Archive `toi` table.
#[derive(Debug, Clone, PartialEq)]
pub struct Toi {
    pub ids: HashSet<u64>,
    /// Rows of the table (a TIC id can have several TOIs).
    pub rows: usize,
}

/// Parses the CSV answer of `select tid from toi`: a `tid` header, then one
/// id per line.
pub fn parse_toi(text: &str) -> Result<Toi> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next() != Some("tid") {
        bail!("TOI table: unexpected header");
    }
    let mut ids = HashSet::new();
    let mut rows = 0usize;
    for l in lines {
        ids.insert(
            l.parse::<u64>()
                .with_context(|| format!("TOI table: bad tid {l:?}"))?,
        );
        rows += 1;
    }
    if ids.is_empty() {
        bail!("TOI table is empty");
    }
    Ok(Toi { ids, rows })
}

/// Downloads the TOI table.
pub fn fetch_toi() -> Result<Toi> {
    parse_toi(&mast::get_text(TOI_URL)?)
}

/// TIC id in a valid light-curve key such as
/// `.../tess2018206045859-s0001-0000000261136679-0120-s_lc.fits`.
pub fn tic_of_key(key: &str) -> Option<u64> {
    mast::parse_light_curve_key(key).map(|(tic, _)| tic)
}

/// Where the file of `key` goes: `<dir>/<tic>/<file name>`. Only for a
/// valid light-curve key of `tic`.
pub fn local_path(dir: &Path, tic: u64, key: &str) -> Result<PathBuf> {
    match mast::parse_light_curve_key(key) {
        Some((t, _)) if t == tic => {
            let name = key.rsplit('/').next().unwrap_or(key);
            Ok(dir.join(tic.to_string()).join(name))
        }
        _ => bail!("{key:?} is not a light-curve key of TIC {tic}"),
    }
}

/// Bucket prefix of the light curves of a sector.
pub fn sector_listing_prefix(sector: u16) -> String {
    format!("tess/public/tid/s{sector:04}/")
}

/// URL of the first listing page of a sector, for the records.
pub fn sector_listing_url(sector: u16) -> String {
    format!(
        "https://stpubdata.s3.amazonaws.com/?list-type=2&prefix={}",
        sector_listing_prefix(sector)
    )
}

/// The 2-minute light-curve keys of a sector, page by page as needed.
pub struct Listing {
    sector: u16,
    prefix: String,
    token: Option<String>,
    keys: VecDeque<String>,
    done: bool,
}

impl Listing {
    pub fn new(sector: u16) -> Self {
        Self {
            sector,
            prefix: sector_listing_prefix(sector),
            token: None,
            keys: VecDeque::new(),
            done: false,
        }
    }

    /// The next key in listing order; `None` after the last one.
    pub fn next_key(&mut self) -> Result<Option<String>> {
        loop {
            if let Some(k) = self.keys.pop_front() {
                return Ok(Some(k));
            }
            if self.done {
                return Ok(None);
            }
            let (keys, next) = mast::list_page(&self.prefix, self.token.as_deref())?;
            // Only valid light-curve keys of this sector; real listings
            // hold no other `-s_lc.fits` key.
            self.keys.extend(
                keys.into_iter().filter(|k| {
                    mast::parse_light_curve_key(k).is_some_and(|(_, s)| s == self.sector)
                }),
            );
            match next {
                Some(t) => self.token = Some(t),
                None => self.done = true,
            }
        }
    }
}

/// Outcome of the screening of one candidate.
#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    /// No TOI and `TESSMAG <= TMAG_MAX`: to be analysed.
    Pass(f64),
    /// The TIC id is in the TOI table (the magnitude is not read).
    HasToi,
    /// `TESSMAG` above [`TMAG_MAX`].
    Faint(f64),
    /// No readable, finite `TESSMAG`.
    NoMagnitude,
    /// The header could not be read.
    HeaderError(String),
}

impl Screen {
    /// The magnitude, when one was read.
    pub fn tmag(&self) -> Option<f64> {
        match *self {
            Screen::Pass(m) | Screen::Faint(m) => Some(m),
            _ => None,
        }
    }
}

/// The magnitude cut alone.
pub fn magnitude_screen(tmag: Option<f64>) -> Screen {
    match tmag {
        Some(m) if m.is_finite() => {
            if m > TMAG_MAX {
                Screen::Faint(m)
            } else {
                Screen::Pass(m)
            }
        }
        _ => Screen::NoMagnitude,
    }
}

/// Screens one candidate: the TOI table first, then the magnitude, which
/// `read_tmag` is called for only when there is no TOI.
pub fn screen(tic: u64, toi: &Toi, read_tmag: impl FnOnce() -> Result<Option<f64>>) -> Screen {
    if toi.ids.contains(&tic) {
        return Screen::HasToi;
    }
    match read_tmag() {
        Ok(m) => magnitude_screen(m),
        Err(e) => Screen::HeaderError(format!("{e:#}")),
    }
}

/// Magnitude from the local copy if there is one, otherwise from a range
/// request on the bucket.
pub fn read_tmag(key: &str, local: &Path) -> Result<Option<f64>> {
    let bytes = if local.is_file() {
        mast::local_header_bytes(local)?
    } else {
        mast::header_bytes(key)?
    };
    Ok(mast::header_value(&bytes, "TESSMAG").and_then(|v| v.parse().ok()))
}

/// What `analyze` reported on the unmodified file of one candidate.
#[derive(Debug, Clone)]
pub struct CleanRun {
    pub status: SectorStatus,
    pub n_points: usize,
    /// Sector noise factor of the report (F of a 2-hour box; 1 when the
    /// sector has insufficient data).
    pub noise_factor: f64,
    pub periodic: Option<PeriodicSignal>,
    pub dips: Vec<SingleDip>,
    /// Periodic-variable label of the sector, if any.
    pub variable: Option<PeriodicVariable>,
    pub seconds: f64,
}

/// Downloads the files of `(tic, key)` (sequentially, kept under
/// `<dir>/<tic>/`), then analyses them in parallel with `p`.
/// One result per item, in order.
pub fn download_and_analyse(
    items: &[(u64, String)],
    dir: &Path,
    pool: &rayon::ThreadPool,
    p: &Params,
) -> Vec<Result<CleanRun, String>> {
    let files: Vec<Result<PathBuf, String>> = items
        .iter()
        .map(|(tic, key)| {
            mast::download_key(key, *tic, &dir.join(tic.to_string())).map_err(|e| format!("{e:#}"))
        })
        .collect();
    pool.install(|| {
        files
            .par_iter()
            .map(|file| {
                let start = Instant::now();
                let path = file.clone()?;
                let bytes = crate::fetch::read_regular_file(&path, mast::MAX_FILE_BYTES)
                    .map_err(|e| format!("{e:#}"))?;
                let report =
                    analyze(&[&bytes], p).map_err(|e| format!("{}: {e}", path.display()))?;
                let summary = report
                    .sectors
                    .first()
                    .ok_or_else(|| "report without sector".to_string())?;
                Ok(CleanRun {
                    status: summary.status.clone(),
                    n_points: summary.n_points,
                    noise_factor: summary.noise_factor,
                    periodic: report.periodic.first().cloned(),
                    dips: report.dips,
                    variable: report.variables.first().cloned(),
                    seconds: start.elapsed().as_secs_f64(),
                })
            })
            .collect()
    })
}

/// Thread count: the given one, or half the cores; at least 1.
pub fn jobs_or_default(jobs: Option<usize>) -> usize {
    jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2))
        .max(1)
}

/// `YYYY-MM-DD` of a day count since 1970-01-01 (proleptic Gregorian).
pub fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Today's date in UTC.
pub fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    civil_date(i64::try_from(secs / 86_400).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;

    #[test]
    fn tic_from_key() {
        let k = "tess/public/tid/s0001/0000/0000/0819/5886/\
                 tess2018206045859-s0001-0000000008195886-0120-s_lc.fits";
        assert_eq!(tic_of_key(k), Some(8195886));
        assert_eq!(tic_of_key("garbage"), None);
        assert_eq!(
            local_path(Path::new("data"), 8195886, k).unwrap(),
            Path::new("data/8195886/tess2018206045859-s0001-0000000008195886-0120-s_lc.fits")
        );
        assert!(local_path(Path::new("data"), 8195887, k).is_err());
        assert!(local_path(Path::new("data"), 8195886, "x/../../y-s_lc.fits").is_err());
        assert_eq!(
            tic_of_key(
                "tess/public/tid/s0001/0000/0000/0819/5887/\
                 tess2018206045859-s0001-0000000008195886-0120-s_lc.fits"
            ),
            None
        );
    }

    #[test]
    fn listing_prefix_and_url() {
        assert_eq!(sector_listing_prefix(14), "tess/public/tid/s0014/");
        assert_eq!(
            sector_listing_url(1),
            "https://stpubdata.s3.amazonaws.com/?list-type=2&prefix=tess/public/tid/s0001/"
        );
    }

    #[test]
    fn magnitude_cut_is_inclusive() {
        assert_eq!(magnitude_screen(Some(10.0)), Screen::Pass(10.0));
        assert_eq!(magnitude_screen(Some(10.01)), Screen::Faint(10.01));
        assert_eq!(magnitude_screen(None), Screen::NoMagnitude);
        assert_eq!(magnitude_screen(Some(f64::NAN)), Screen::NoMagnitude);
        assert_eq!(magnitude_screen(Some(f64::INFINITY)), Screen::NoMagnitude);
    }

    #[test]
    fn toi_comes_before_the_magnitude() {
        let toi = parse_toi("tid\n5\n5\n7\n").unwrap();
        assert_eq!(toi.rows, 3);
        assert_eq!(toi.ids.len(), 2);
        let never = || -> Result<Option<f64>> { panic!("magnitude read for a TOI") };
        assert_eq!(screen(5, &toi, never), Screen::HasToi);
        assert_eq!(screen(6, &toi, || Ok(Some(9.0))), Screen::Pass(9.0));
        assert_eq!(screen(6, &toi, || Ok(Some(11.0))), Screen::Faint(11.0));
        assert_eq!(screen(6, &toi, || Ok(None)), Screen::NoMagnitude);
        let err = screen(6, &toi, || Err(anyhow!("range request failed")));
        assert_eq!(err, Screen::HeaderError("range request failed".into()));
        assert_eq!(err.tmag(), None);
        assert_eq!(Screen::Faint(11.0).tmag(), Some(11.0));
    }

    #[test]
    fn bad_toi_tables_are_errors() {
        assert!(parse_toi("").is_err());
        assert!(parse_toi("tid\n").is_err());
        assert!(parse_toi("toi\n1\n").is_err());
        assert!(parse_toi("tid\n1\nx\n").is_err());
        assert!(parse_toi(" tid \n\n 12 \n").is_ok());
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(11_016), "2000-02-29");
        assert_eq!(civil_date(20_796), "2026-12-09");
    }
}
