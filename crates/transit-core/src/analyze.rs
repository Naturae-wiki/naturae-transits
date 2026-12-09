//! One star: files in, Report out, digest.

use sha2::{Digest, Sha256};

use crate::edges::Edges;
use crate::fits::FitsError;
use crate::types::{
    LightCurve, Params, PeriodicSignal, Report, SectorData, SectorStatus, SectorSummary, SingleDip,
};
use crate::{bls, dips, events, fits, noise, prepare, vet};

/// Box duration of the sector noise factor: 2 hours.
pub const SECTOR_NOISE_DURATION_DAYS: f64 = 2.0 / 24.0;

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
    /// Noise factor of a 2-hour box ([`SECTOR_NOISE_DURATION_DAYS`]) on the
    /// cleaned curve; 1 when the sector has insufficient data.
    pub noise_factor: f64,
    /// The cleaned curve; `None` when the sector has insufficient data.
    pub clean: Option<LightCurve>,
}

/// The per-sector pipeline: clean; noise-aware box search, threshold on the
/// corrected snr, two-event rule over the events not at an orbit edge
/// ([`crate::edges`]), vetting; dips; the sector noise factor.
pub fn analyze_sector(raw: &SectorData, p: &Params) -> SectorAnalysis {
    let Some(lc) = prepare::clean_sector(raw, p) else {
        return SectorAnalysis {
            status: SectorStatus::InsufficientData,
            n_points: 0,
            baseline_days: 0.0,
            signal: None,
            dips: Vec::new(),
            noise_factor: 1.0,
            clean: None,
        };
    };
    let baseline_days = match (lc.time.first(), lc.time.last()) {
        (Some(first), Some(last)) => last - first,
        _ => 0.0,
    };
    let edges = Edges::new(&lc, p);
    let signal = bls::search_noise_aware(&lc, p)
        .filter(|na| na.snr >= p.periodic_snr_min)
        .filter(|na| {
            let k = &na.peak;
            let all = events::events(&lc, k.period, k.t0, k.duration, p);
            events::two_event_ok(&events::away_from_edges(&all, k.period, k.t0, &edges), p)
        })
        .map(|na| vet::vet_periodic(raw.sector, &lc, &na.peak, na.noise_factor, p));
    let dips = dips::search(raw.sector, &lc, signal.as_ref(), p);
    let noise_factor = noise::noise_factor(&lc, SECTOR_NOISE_DURATION_DAYS, p);
    SectorAnalysis {
        status: SectorStatus::Analysed,
        n_points: lc.time.len(),
        baseline_days,
        signal,
        dips,
        noise_factor,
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
            noise_factor: a.noise_factor,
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
    const FIXTURE_DIGEST: &str = "2428bdab1deaa4da39e28d1e1c2738b79eb554a3083c8f54dc0a542f68342107";
    const SYNTHETIC_DIGEST: &str =
        "74bddbfab295f235b9269d4dd052c4b59584eb3816f2b868c041c892cf9eacb4";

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

    fn sector(lc: LightCurve) -> SectorData {
        SectorData {
            tic: 9,
            sector: 4,
            quality: vec![0; lc.time.len()],
            time: lc.time,
            flux: lc.flux,
            flux_err: lc.flux_err,
        }
    }

    #[test]
    fn periodic_box_is_found_with_its_noise_factor() {
        let p = Params::default();
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, 31);
        inject_box(&mut lc, 3.7, 1326.3, 0.125, 0.002);
        let a = analyze_sector(&sector(lc), &p);
        let s = a.signal.expect("periodic signal");
        assert!((s.period_days - 3.7).abs() / 3.7 < 2e-3, "{s:?}");
        // F is measured on the whole cleaned curve, transits included: the
        // detrending lifts the flux around a deep transit, so F is above 1
        // here even on white noise.
        assert!(s.noise_factor >= 1.0 && s.noise_factor < 1.6, "{s:?}");
        assert_eq!(s.snr.to_bits(), (s.snr_white / s.noise_factor).to_bits());
        assert!(s.snr >= p.periodic_snr_min);
        assert!(s.flags.is_empty(), "{s:?}");
        assert!(a.dips.iter().all(|d| d.matches_periodic), "{:?}", a.dips);
    }

    #[test]
    fn single_box_is_a_dip_not_a_periodic_signal() {
        let p = Params::default();
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, 32);
        inject_box(&mut lc, 1000.0, 1338.2, 0.15, 0.004);
        let raw = sector(lc);
        // The box alone pairs with another epoch, white and noise-aware;
        // the two-event rule is what rejects it.
        let clean = prepare::clean_sector(&raw, &p).unwrap();
        let white = bls::search(&clean, &p).unwrap();
        assert!(white.snr >= p.periodic_snr_min, "{white:?}");
        let na = bls::search_noise_aware(&clean, &p).unwrap();
        assert!(na.snr >= p.periodic_snr_min, "{na:?}");
        let k = na.peak;
        let ev = events::events(&clean, k.period, k.t0, k.duration, &p);
        assert!(!events::two_event_ok(&ev, &p), "{ev:?}");
        let a = analyze_sector(&raw, &p);
        assert_eq!(a.signal, None);
        assert_eq!(a.dips.len(), 1, "{:?}", a.dips);
        let d = &a.dips[0];
        assert!((d.t0_btjd - 1338.2).abs() < 0.05, "{d:?}");
        assert!(!d.matches_periodic);
    }

    #[test]
    fn odd_parameters_give_neutral_sectors() {
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, 33);
        inject_box(&mut lc, 3.7, 1326.3, 0.125, 0.002);
        let raw = sector(lc);
        let variants = [
            Params {
                cadence_minutes: 0.0,
                ..Params::default()
            },
            Params {
                cadence_minutes: f64::NAN,
                ..Params::default()
            },
            Params {
                cadence_minutes: f64::INFINITY,
                ..Params::default()
            },
            Params {
                event_cover_min: f64::NAN,
                ..Params::default()
            },
            Params {
                event_depth_ratio_min: f64::INFINITY,
                ..Params::default()
            },
            Params {
                duration_bins: vec![],
                ..Params::default()
            },
            Params {
                periodic_snr_min: f64::NAN,
                ..Params::default()
            },
        ];
        for p in &variants {
            let a = analyze_sector(&raw, p);
            assert_eq!(a.status, SectorStatus::Analysed);
            assert_eq!(a.signal, None, "{p:?}");
        }
        for n in [0, 100_000] {
            let p = Params {
                noise_min_points: n,
                ..Params::default()
            };
            let a = analyze_sector(&raw, &p);
            assert!(a.signal.is_some(), "noise_min_points {n}");
        }
    }

    /// White noise plus a sinusoid of 0.37 d: noise correlated on the box
    /// time scales.
    fn wiggly(seed: u64, period: f64) -> LightCurve {
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, seed);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f += 5e-4 * (std::f64::consts::TAU * t / period).sin();
        }
        lc
    }

    #[test]
    fn threshold_applies_to_the_corrected_snr() {
        let p = Params::default();
        let raw = sector(wiggly(21, 0.37));
        let clean = prepare::clean_sector(&raw, &p).unwrap();
        let white = bls::search(&clean, &p).unwrap();
        let na = bls::search_noise_aware(&clean, &p).unwrap();
        println!("white {white:?}\nnoise-aware {na:?}");
        // The white peak, and the white snr of the chosen peak, pass 7.1;
        // the corrected snr does not.
        assert!(white.snr >= p.periodic_snr_min, "{white:?}");
        assert!(na.peak.snr >= p.periodic_snr_min, "{na:?}");
        assert!(na.snr < p.periodic_snr_min, "{na:?}");
        // The two-event rule would accept the box: only the threshold rejects it.
        let k = na.peak;
        let ev = events::events(&clean, k.period, k.t0, k.duration, &p);
        assert!(events::two_event_ok(&ev, &p), "{ev:?}");
        assert_eq!(analyze_sector(&raw, &p).signal, None);
        // With the threshold at the corrected snr the same box is reported.
        let at = Params {
            periodic_snr_min: na.snr,
            ..Params::default()
        };
        let s = analyze_sector(&raw, &at)
            .signal
            .expect("signal at the corrected snr");
        assert_eq!(s.snr.to_bits(), na.snr.to_bits());
        assert_eq!(s.period_days.to_bits(), k.period.to_bits());
    }

    #[test]
    fn noise_aware_choice_can_change_the_duration() {
        // Correlated noise on 0.15 d inflates the short boxes most: the white
        // peak is a short box at a period of the wiggle, the noise-aware
        // choice a longer box at the injected period.
        let p = Params::default();
        let mut lc = wiggly(31, 0.15);
        inject_box(&mut lc, 2.3, 1326.1, 1.0 / 24.0, 6e-4);
        let clean = prepare::clean_sector(&sector(lc), &p).unwrap();
        let white = bls::search(&clean, &p).unwrap();
        let na = bls::search_noise_aware(&clean, &p).unwrap();
        println!("white {white:?}\nnoise-aware {na:?}");
        let bw = p.bin_minutes / 1440.0;
        let bins = |k: &bls::BlsPeak| (k.duration / (k.period / (k.period / bw).floor())).round();
        assert_ne!(bins(&white), bins(&na.peak), "{white:?} {na:?}");
        assert!(na.peak.snr < white.snr);
        assert!((na.peak.period - 2.3).abs() / 2.3 < 0.01, "{na:?}");
        assert!(na.snr >= p.periodic_snr_min, "{na:?}");
    }

    /// A star with two orbits, [1325, 1337.5] and [1339, 1351] (2-min
    /// cadence), and a box of 12 d: two events, at 1327.1 (mid-orbit) and
    /// at 1339.1, 0.1 d after the second orbit starts.
    fn edge_star() -> SectorData {
        let mut lc = flat_curve(1325.0, 26.0, 2.0, 5e-4, 41);
        inject_box(&mut lc, 12.0, 1327.1, 0.125, 0.003);
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| !(lc.time[i] > 1337.5 && lc.time[i] < 1339.0))
            .collect();
        sector(LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        })
    }

    fn with_edge(edge_days: f64) -> Params {
        Params {
            edge_days,
            ..Params::default()
        }
    }

    #[test]
    fn an_event_at_an_orbit_edge_does_not_count() {
        let raw = edge_star();
        let off = analyze_sector(&raw, &with_edge(0.0));
        let s = off.signal.as_ref().expect("signal without the edge rule");
        assert!((s.period_days - 12.0).abs() / 12.0 < 0.01, "{s:?}");
        let near = |a: &SectorAnalysis, t: f64| a.dips.iter().any(|d| (d.t0_btjd - t).abs() < 0.05);
        assert!(near(&off, 1327.1) && near(&off, 1339.1), "{:?}", off.dips);

        // 0.1 d from the start of the orbit: at an edge for 0.25, not for
        // 0.05.
        let on = analyze_sector(&raw, &with_edge(0.25));
        assert_eq!(on.signal, None);
        assert!(near(&on, 1327.1) && !near(&on, 1339.1), "{:?}", on.dips);
        assert!(on.dips.iter().all(|d| !d.matches_periodic));
        let short = analyze_sector(&raw, &with_edge(0.05));
        assert_eq!(short.signal, off.signal);
        assert_eq!(short.dips, off.dips);

        // F, the cleaned curve and the counts are not touched by the rule.
        assert_eq!(on.noise_factor.to_bits(), off.noise_factor.to_bits());
        assert_eq!(on.clean, off.clean);
        assert_eq!(on.n_points, off.n_points);
    }

    #[test]
    fn sector_noise_factor_is_f_at_two_hours() {
        let p = Params::default();
        let raw = sector(wiggly(51, 0.7));
        let a = analyze_sector(&raw, &p);
        let lc = a.clean.as_ref().unwrap();
        let f = noise::noise_factor(lc, 2.0 / 24.0, &p);
        assert!(f > 1.5, "{f}");
        assert_eq!(a.noise_factor.to_bits(), f.to_bits());
        let nan = nan_file(5, 1);
        let r = analyze(&[&nan], &p).unwrap();
        assert_eq!(r.sectors[0].noise_factor, 1.0);
        assert_eq!(r.sectors[0].status, SectorStatus::InsufficientData);
    }

    /// With `edge_days = 0` the fixture gives the report of engine 0.2,
    /// bit for bit, except for the vetting changes: `odd_even_sigma` and
    /// `secondary_snr` divided by F, the new `max_event_depth` and the new
    /// sector `noise_factor`.
    #[test]
    fn edge_days_zero_reproduces_0_2_on_the_fixture() {
        use serde_json::Value;
        let old: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/pimen_s0001_report_0.2.json"
        ))
        .unwrap();
        assert_eq!(old["algorithm"], "transit-core 0.2.0");
        let r = analyze(&[FIXTURE], &with_edge(0.0)).unwrap();
        let mut new = serde_json::to_value(&r).unwrap();
        assert_eq!(r.periodic.len(), 1);
        let s = &r.periodic[0];
        let f = s.noise_factor;
        let old_s = &old["periodic"][0];
        let old_f = |k: &str| old_s[k].as_f64().unwrap();
        assert_eq!(
            s.odd_even_sigma.to_bits(),
            (old_f("odd_even_sigma") / f).to_bits()
        );
        assert_eq!(
            s.secondary_snr.to_bits(),
            (old_f("secondary_snr") / f).to_bits()
        );
        assert!((s.max_event_depth - s.depth).abs() < 2e-4, "{s:?}");
        assert!(s.flags.is_empty());
        let sig = new["periodic"][0].as_object_mut().unwrap();
        sig.insert("odd_even_sigma".into(), old_s["odd_even_sigma"].clone());
        sig.insert("secondary_snr".into(), old_s["secondary_snr"].clone());
        assert!(sig.remove("max_event_depth").is_some());
        let sec = new["sectors"][0].as_object_mut().unwrap();
        assert!(sec.remove("noise_factor").is_some());
        for k in ["tic", "sectors", "periodic", "dips"] {
            assert_eq!(new[k], old[k], "{k}");
        }
        assert!(!r.dips.is_empty());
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
