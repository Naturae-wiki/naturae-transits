//! One star: files in, Report out, digest.

use sha2::{Digest, Sha256};

use crate::fits::FitsError;
use crate::types::{
    LightCurve, Params, PeriodicSignal, Report, SectorData, SectorStatus, SectorSummary, SingleDip,
};
use crate::{bls, dips, fits, prepare, vet};

/// Why a star could not be analysed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnalyzeError {
    #[error("no files given")]
    NoFiles,
    /// `index` is the position of the file in the slice given to [`analyze`].
    #[error("file {index}: {source}")]
    Fits {
        index: usize,
        #[source]
        source: FitsError,
    },
    #[error("files belong to different stars")]
    MixedStars,
    #[error("sector {0} appears more than once")]
    DuplicateSector(u16),
}

/// What the engine found in one sector.
#[derive(Debug, Clone, PartialEq)]
pub struct SectorAnalysis {
    pub status: SectorStatus,
    pub n_points: usize,
    pub baseline_days: f64,
    pub signal: Option<PeriodicSignal>,
    pub dips: Vec<SingleDip>,
    /// The cleaned curve; `None` when the sector has insufficient data.
    pub clean: Option<LightCurve>,
}

/// The per-sector pipeline: clean, box search, threshold, vetting, dips.
pub fn analyze_sector(raw: &SectorData, p: &Params) -> SectorAnalysis {
    let Some(lc) = prepare::clean_sector(raw, p) else {
        return SectorAnalysis {
            status: SectorStatus::InsufficientData,
            n_points: 0,
            baseline_days: 0.0,
            signal: None,
            dips: Vec::new(),
            clean: None,
        };
    };
    let baseline_days = match (lc.time.first(), lc.time.last()) {
        (Some(first), Some(last)) => last - first,
        _ => 0.0,
    };
    let signal = bls::search(&lc, p)
        .filter(|peak| peak.snr >= p.periodic_snr_min)
        .map(|peak| vet::vet_periodic(raw.sector, &lc, &peak, p));
    let dips = dips::search(raw.sector, &lc, signal.as_ref(), p);
    SectorAnalysis {
        status: SectorStatus::Analysed,
        n_points: lc.time.len(),
        baseline_days,
        signal,
        dips,
        clean: Some(lc),
    }
}

/// Analyses every sector file of one star and builds the report.
///
/// The result does not depend on the order of `files`: sectors are sorted
/// before any work is done. `periodic` and `dips` are ordered by sector,
/// then by time.
pub fn analyze(files: &[&[u8]], p: &Params) -> Result<Report, AnalyzeError> {
    let mut sectors: Vec<(SectorData, &[u8])> = Vec::with_capacity(files.len());
    for (index, bytes) in files.iter().enumerate() {
        let data =
            fits::read_sector(bytes).map_err(|source| AnalyzeError::Fits { index, source })?;
        sectors.push((data, bytes));
    }
    let tic = match sectors.first() {
        Some((d, _)) => d.tic,
        None => return Err(AnalyzeError::NoFiles),
    };
    if sectors.iter().any(|(d, _)| d.tic != tic) {
        return Err(AnalyzeError::MixedStars);
    }
    sectors.sort_by_key(|(d, _)| d.sector);
    for pair in sectors.windows(2) {
        if let [(a, _), (b, _)] = pair
            && a.sector == b.sector
        {
            return Err(AnalyzeError::DuplicateSector(a.sector));
        }
    }

    let mut summaries = Vec::with_capacity(sectors.len());
    let mut periodic: Vec<PeriodicSignal> = Vec::new();
    let mut dips: Vec<SingleDip> = Vec::new();
    for (raw, bytes) in &sectors {
        let sha256 = hex(&Sha256::digest(bytes));
        let a = analyze_sector(raw, p);
        summaries.push(SectorSummary {
            sector: raw.sector,
            sha256,
            status: a.status,
            n_points: a.n_points,
            baseline_days: a.baseline_days,
        });
        dips.extend(a.dips);
        periodic.extend(a.signal);
    }

    Ok(Report {
        algorithm: crate::ALGORITHM.to_string(),
        params: p.clone(),
        tic,
        sectors: summaries,
        periodic,
        dips,
    })
}

impl Report {
    /// Compact JSON in struct field order. The report holds only strings,
    /// numbers, vectors and plain enums, so serialisation cannot fail; the
    /// empty-string fallback exists only to avoid a panic path. Non-finite
    /// floats serialise as `null`.
    pub fn canonical_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Lowercase hex SHA-256 of [`Report::canonical_json`].
    pub fn digest(&self) -> String {
        hex(&Sha256::digest(self.canonical_json().as_bytes()))
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(char::from(DIGITS[usize::from(b >> 4)]));
        s.push(char::from(DIGITS[usize::from(b & 15)]));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fits::testutil::write_sector;
    use crate::synth::{flat_curve, inject_box};
    use crate::types::{LightCurve, SectorData};

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/pimen_s0001_lc.fits");

    // A change to either digest below means the engine's output changed,
    // which requires bumping `ALGORITHM` in `lib.rs`. These values must be
    // identical on Linux, macOS and Windows.
    const FIXTURE_DIGEST: &str = "584c7b7a6628f8e34c2fa5e580f8987548b1b0b5d3f518a2452195b7f8c6ff39";
    const SYNTHETIC_DIGEST: &str =
        "5dbf3d9c92a3f0a4faf5b3f9e4a960d52480c7256f35b505ac8a9635b107add8";

    fn sector_file(tic: u64, sector: u16, start: f64, seed: u64, inject: bool) -> Vec<u8> {
        let mut lc: LightCurve = flat_curve(start, 27.0, 2.0, 5e-4, seed);
        if inject {
            inject_box(&mut lc, 3.7, start + 1.0, 0.12, 0.002);
        }
        write_sector(&SectorData {
            tic,
            sector,
            quality: vec![0; lc.time.len()],
            time: lc.time,
            flux: lc.flux,
            flux_err: lc.flux_err,
        })
    }

    fn nan_file(tic: u64, sector: u16) -> Vec<u8> {
        let n = 1000;
        write_sector(&SectorData {
            tic,
            sector,
            time: (0..n).map(|i| 1300.0 + i as f64 / 720.0).collect(),
            flux: vec![f64::NAN; n],
            flux_err: vec![f64::NAN; n],
            quality: vec![0; n],
        })
    }

    #[test]
    fn empty_slice_is_an_error() {
        assert_eq!(
            analyze(&[], &Params::default()).unwrap_err(),
            AnalyzeError::NoFiles
        );
    }

    #[test]
    fn garbage_second_file_names_its_index() {
        let good = nan_file(7, 1);
        let err = analyze(&[&good, b"not a fits file"], &Params::default()).unwrap_err();
        assert!(
            matches!(err, AnalyzeError::Fits { index: 1, .. }),
            "{err:?}"
        );
    }

    #[test]
    fn same_sector_twice_is_rejected() {
        let a = nan_file(7, 1);
        let err = analyze(&[&a, &a], &Params::default()).unwrap_err();
        assert_eq!(err, AnalyzeError::DuplicateSector(1));
    }

    #[test]
    fn different_stars_are_rejected() {
        let a = nan_file(7, 1);
        let b = nan_file(8, 2);
        let err = analyze(&[&a, &b], &Params::default()).unwrap_err();
        assert_eq!(err, AnalyzeError::MixedStars);
    }

    #[test]
    fn order_of_files_does_not_change_the_report() {
        let p = Params::default();
        let nan = nan_file(42, 1);
        let box_file = sector_file(42, 2, 1325.0, 11, true);
        let flat = sector_file(42, 3, 1354.0, 12, false);

        let fwd = analyze(&[&nan, &box_file, &flat], &p).unwrap();
        let rev = analyze(&[&flat, &box_file, &nan], &p).unwrap();
        assert_eq!(fwd, rev);
        assert_eq!(fwd.canonical_json(), rev.canonical_json());
        assert_eq!(fwd.digest(), rev.digest());
        assert_eq!(fwd.digest().len(), 64);
        assert_eq!(fwd.digest(), SYNTHETIC_DIGEST);
        assert!(
            fwd.digest()
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );

        assert_eq!(fwd.algorithm, crate::ALGORITHM);
        assert_eq!(fwd.params, p);
        assert_eq!(fwd.tic, 42);
        let sectors: Vec<u16> = fwd.sectors.iter().map(|s| s.sector).collect();
        assert_eq!(sectors, vec![1, 2, 3]);
        let statuses: Vec<&SectorStatus> = fwd.sectors.iter().map(|s| &s.status).collect();
        assert_eq!(
            statuses,
            vec![
                &SectorStatus::InsufficientData,
                &SectorStatus::Analysed,
                &SectorStatus::Analysed
            ]
        );
        assert_eq!(fwd.sectors[0].n_points, 0);
        assert_eq!(fwd.sectors[0].baseline_days, 0.0);
        assert!(fwd.sectors[1].n_points > 15000);
        assert!(fwd.sectors[1].baseline_days > 26.0);
        assert_eq!(fwd.sectors[1].sha256.len(), 64);
        assert_ne!(fwd.sectors[1].sha256, fwd.sectors[2].sha256);

        assert_eq!(fwd.periodic.len(), 1, "{:?}", fwd.periodic);
        let sig: &PeriodicSignal = &fwd.periodic[0];
        assert_eq!(sig.sector, 2);
        assert!((sig.period_days - 3.7).abs() < 0.04, "{}", sig.period_days);
        assert!(fwd.dips.iter().all(|d: &SingleDip| d.sector != 1));
    }

    #[test]
    fn sha256_is_of_the_file_bytes() {
        let a = nan_file(7, 1);
        let r = analyze(&[&a], &Params::default()).unwrap();
        assert_eq!(r.sectors[0].sha256, hex(&Sha256::digest(&a)));
    }

    #[test]
    fn fixture_star_is_analysed() {
        let r = analyze(&[FIXTURE], &Params::default()).unwrap();
        assert_eq!(r.tic, 261136679);
        assert_eq!(r.sectors.len(), 1);
        assert_eq!(r.sectors[0].status, SectorStatus::Analysed);
        assert!(r.sectors[0].n_points > 15000, "{}", r.sectors[0].n_points);
        assert_eq!(r.digest(), FIXTURE_DIGEST);
    }
}
