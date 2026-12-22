//! One star: files in, Report out, digest.

use sha2::{Digest, Sha256};

use crate::bls::NoiseAwarePeak;
use crate::edges::Edges;
use crate::fits::FitsError;
use crate::noise::NoiseMask;
use crate::types::{
    LightCurve, Params, PeriodicSignal, PeriodicVariable, Report, SectorData, SectorStatus,
    SectorSummary, SingleDip, VettingNoise,
};
use crate::{bls, dips, events, fits, noise, prepare, variable, vet};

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
    /// Periodic-variable label ([`crate::variable`]); only without a
    /// periodic signal.
    pub variable: Option<PeriodicVariable>,
    /// The cleaned curve; `None` when the sector has insufficient data.
    pub clean: Option<LightCurve>,
    /// The normalised curve before detrending
    /// ([`prepare::Prepared::normalised`]); `None` as `clean`.
    pub normalised: Option<LightCurve>,
}

/// The per-sector pipeline: clean; noise-aware box search, threshold on the
/// corrected snr, two-event rule over the events not at an orbit edge
/// ([`crate::edges`]), vetting with the vetting noise factor; without a
/// periodic signal, the periodic-variable label from the white peak of the
/// same search; dips; the sector noise factor.
pub fn analyze_sector(raw: &SectorData, p: &Params) -> SectorAnalysis {
    let Some(prepare::Prepared {
        normalised,
        clean: lc,
    }) = prepare::prepare_sector(raw, p)
    else {
        return SectorAnalysis {
            status: SectorStatus::InsufficientData,
            n_points: 0,
            baseline_days: 0.0,
            signal: None,
            dips: Vec::new(),
            noise_factor: 1.0,
            variable: None,
            clean: None,
            normalised: None,
        };
    };
    let baseline_days = match (lc.time.first(), lc.time.last()) {
        (Some(first), Some(last)) => last - first,
        _ => 0.0,
    };
    let edges = Edges::new(&lc, p);
    let searches = bls::search_both(&lc, p);
    let signal = searches
        .noise_aware
        .filter(|na| na.snr >= p.periodic_snr_min)
        .filter(|na| {
            let k = &na.peak;
            let all = events::events(&lc, k.period, k.t0, k.duration, p);
            events::two_event_ok(&events::away_from_edges(&all, k.period, k.t0, &edges), p)
        })
        .map(|na| {
            let vetting = vetting_noise_factor(&lc, &na, p);
            vet::vet_periodic(
                raw.sector,
                &lc,
                Some(&normalised),
                &na.peak,
                na.noise_factor,
                vetting,
                p,
            )
        });
    let variable = match signal {
        Some(_) => None,
        None => variable::label(raw.sector, &lc, searches.white.as_ref(), &edges, p),
    };
    let dips = dips::search(raw.sector, &lc, signal.as_ref(), p);
    let noise_factor = noise::noise_factor(&lc, SECTOR_NOISE_DURATION_DAYS, p);
    SectorAnalysis {
        status: SectorStatus::Analysed,
        n_points: lc.time.len(),
        baseline_days,
        signal,
        dips,
        noise_factor,
        variable,
        clean: Some(lc),
        normalised: Some(normalised),
    }
}

/// Noise factor of the binary checks for the chosen box: at the box's
/// nominal length, of the whole curve or masked by the box (`vetting_noise`).
pub fn vetting_noise_factor(lc: &LightCurve, na: &NoiseAwarePeak, p: &Params) -> f64 {
    let k = &na.peak;
    let mask = |both: bool| NoiseMask {
        period: k.period,
        t0: k.t0,
        duration: k.duration,
        both,
    };
    match p.vetting_noise {
        VettingNoise::Whole => noise::noise_factor(lc, na.nominal_duration, p),
        VettingNoise::MaskedPrimary => {
            noise::masked_noise_factor(lc, na.nominal_duration, &mask(false), p)
        }
        VettingNoise::MaskedBoth => {
            noise::masked_noise_factor(lc, na.nominal_duration, &mask(true), p)
        }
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
    let mut variables: Vec<PeriodicVariable> = Vec::new();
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
        variables.extend(a.variable);
    }
    if p.joint_consecutive {
        let raws: Vec<SectorData> = sectors.iter().map(|(d, _)| d.clone()).collect();
        periodic = crate::joint::replace_with_joint(&raws, periodic, p);
    }

    Ok(Report {
        algorithm: if p.joint_consecutive {
            crate::ALGORITHM_JOINT
        } else {
            crate::ALGORITHM
        }
        .to_string(),
        params: p.clone(),
        tic,
        sectors: summaries,
        periodic,
        dips,
        variables,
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
    use crate::types::{DetectionNoise, LightCurve, SectorData};

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/pimen_s0001_lc.fits");

    // A change to either digest below means the engine's output changed,
    // which requires bumping `ALGORITHM` in `lib.rs`. These values must be
    // identical on Linux, macOS and Windows.
    const FIXTURE_DIGEST: &str = "6be5a012a601ff5c535b6a145a6ff463f28afdc4113ad20de922b384fe187850";
    const SYNTHETIC_DIGEST: &str =
        "a6309dd2152ed6fb998836b5110023c5d4e2b1a53c580ff4e0d500a83ebaa7f7";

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
    fn joint_consecutive_off_leaves_the_05_report_and_on_names_06() {
        let nan = nan_file(42, 1);
        let box_file = sector_file(42, 2, 1325.0, 11, true);
        let flat = sector_file(42, 3, 1354.0, 12, false);
        let off = analyze(&[&nan, &box_file, &flat], &Params::default()).unwrap();
        assert_eq!(off.algorithm, crate::ALGORITHM);
        assert!(!off.canonical_json().contains("joint"));
        assert_eq!(off.digest(), SYNTHETIC_DIGEST);

        let p = Params {
            joint_consecutive: true,
            ..Params::default()
        };
        let on = analyze(&[&nan, &box_file, &flat], &p).unwrap();
        assert_eq!(on.algorithm, crate::ALGORITHM_JOINT);
        assert!(on.canonical_json().contains("\"joint_consecutive\":true"));
        // Sectors 2 and 3 are consecutive: the one signal is theirs together.
        assert_eq!(on.periodic.len(), 1, "{:?}", on.periodic);
        assert_eq!(on.periodic[0].joint_sectors, vec![2, 3]);
        assert!((on.periodic[0].period_days - 3.7).abs() / 3.7 < 0.01);
        // Dips and variables are still per sector.
        assert_eq!(on.dips, off.dips);
        assert_eq!(on.variables, off.variables);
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
            *f += 5e-4 * crate::synth::wave(t / period);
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
    /// `secondary_snr` divided by the vetting F, the new `max_event_depth`,
    /// `vetting_noise_factor` and sector `noise_factor`.
    #[test]
    fn edge_days_zero_reproduces_0_2_on_the_fixture() {
        use serde_json::Value;
        let old: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/pimen_s0001_report_0.2.json"
        ))
        .unwrap();
        assert_eq!(old["algorithm"], "transit-core 0.2.0");
        let p = Params {
            edge_days: 0.0,
            ..rules(false, false)
        };
        let r = analyze(&[FIXTURE], &p).unwrap();
        let mut new = serde_json::to_value(&r).unwrap();
        assert_eq!(r.periodic.len(), 1);
        let s = &r.periodic[0];
        // The checks are divided by the vetting factor (MaskedBoth by
        // default), the snr by the detection one.
        let f = s.vetting_noise_factor;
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
        assert!(sig.remove("vetting_noise_factor").is_some());
        remove_0_5_fields(sig);
        let sec = new["sectors"][0].as_object_mut().unwrap();
        assert!(sec.remove("noise_factor").is_some());
        for k in ["tic", "sectors", "periodic", "dips"] {
            assert_eq!(new[k], old[k], "{k}");
        }
        assert!(!r.dips.is_empty());
    }

    /// Removes the signal fields added in 0.5, which must be `null` (rules
    /// off).
    fn remove_0_5_fields(sig: &mut serde_json::Map<String, serde_json::Value>) {
        for k in [
            "secondary_anywhere_snr",
            "secondary_anywhere_phase",
            "phase_locked_corr",
            "phase_locked_amplitude",
        ] {
            assert_eq!(sig.remove(k), Some(serde_json::Value::Null), "{k}");
        }
    }

    fn noise(detection: DetectionNoise, vetting: VettingNoise) -> Params {
        Params {
            detection_noise: detection,
            vetting_noise: vetting,
            ..Params::default()
        }
    }

    /// With `Whole`/`Whole` the fixture gives the report of engine 0.3, bit
    /// for bit, except for the new `vetting_noise_factor` (equal to
    /// `noise_factor`), the new `variables` and the new parameters.
    #[test]
    fn whole_noise_reproduces_0_3_on_the_fixture() {
        use serde_json::Value;
        let old: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/pimen_s0001_report_0.3.json"
        ))
        .unwrap();
        assert_eq!(old["algorithm"], "transit-core 0.3.0");
        let p = Params {
            variable_snr_min: 30.0,
            secondary_anywhere: false,
            phase_locked: false,
            ..noise(DetectionNoise::Whole, VettingNoise::Whole)
        };
        let r = analyze(&[FIXTURE], &p).unwrap();
        assert_eq!(r.periodic.len(), 1);
        let s = &r.periodic[0];
        assert_eq!(s.vetting_noise_factor.to_bits(), s.noise_factor.to_bits());
        assert!(r.variables.is_empty());
        let mut new = serde_json::to_value(&r).unwrap();
        let sig = new["periodic"][0].as_object_mut().unwrap();
        assert!(sig.remove("vetting_noise_factor").is_some());
        remove_0_5_fields(sig);
        for k in ["tic", "sectors", "periodic", "dips"] {
            assert_eq!(new[k], old[k], "{k}");
        }
        // The old parameters are unchanged; only new ones were added.
        let (old_p, new_p) = (old["params"].as_object().unwrap(), &new["params"]);
        for (k, v) in old_p {
            assert_eq!(&new_p[k], v, "{k}");
        }
        assert_eq!(new_p.as_object().unwrap().len(), old_p.len() + 5 + 7);
    }

    fn rules(anywhere: bool, locked: bool) -> Params {
        Params {
            secondary_anywhere: anywhere,
            phase_locked: locked,
            ..Params::default()
        }
    }

    /// With both 0.5 rules off the fixture gives the report of engine 0.4,
    /// bit for bit, except for the version, the new signal fields (`null`)
    /// and the new parameters.
    #[test]
    fn rules_off_reproduce_0_4_on_the_fixture() {
        use serde_json::Value;
        let old: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/pimen_s0001_report_0.4.json"
        ))
        .unwrap();
        assert_eq!(old["algorithm"], "transit-core 0.4.0");
        let r = analyze(&[FIXTURE], &rules(false, false)).unwrap();
        assert_eq!(r.algorithm, crate::ALGORITHM);
        let mut new = serde_json::to_value(&r).unwrap();
        assert_eq!(r.periodic.len(), 1);
        let sig = new["periodic"][0].as_object_mut().unwrap();
        remove_0_5_fields(sig);
        for k in ["tic", "sectors", "periodic", "dips", "variables"] {
            assert_eq!(new[k], old[k], "{k}");
        }
        let (old_p, new_p) = (old["params"].as_object().unwrap(), &new["params"]);
        for (k, v) in old_p {
            assert_eq!(&new_p[k], v, "{k}");
        }
        assert_eq!(new_p.as_object().unwrap().len(), old_p.len() + 7);
    }

    /// The rules only add fields and flags: on the fixture (pi Men c, a
    /// planet) they flag nothing and change nothing else.
    #[test]
    fn rules_on_change_only_their_fields_on_the_fixture() {
        let off = analyze(&[FIXTURE], &rules(false, false)).unwrap();
        let on = analyze(&[FIXTURE], &rules(true, true)).unwrap();
        let (a, b) = (&off.periodic[0], &on.periodic[0]);
        println!("{b:?}");
        assert!(b.secondary_anywhere_snr.is_some_and(|s| s < 5.0), "{b:?}");
        assert!(b.flags.is_empty(), "{b:?}");
        let cleared = PeriodicSignal {
            secondary_anywhere_snr: None,
            secondary_anywhere_phase: None,
            phase_locked_corr: None,
            phase_locked_amplitude: None,
            ..b.clone()
        };
        assert_eq!(&cleared, a);
        assert_eq!(on.dips, off.dips);
        assert_eq!(on.sectors, off.sectors);
        assert_eq!(on.variables, off.variables);
    }

    /// A synthetic binary whose ellipsoidal variation (0.6 % semi-amplitude,
    /// two minima per orbit) is removed by the cleaning: found at its period
    /// with 1 % eclipses and no 0.4 flag; `PhaseLocked` with the rule.
    #[test]
    fn ellipsoidal_binary_is_phase_locked() {
        let (period, t0, d) = (2.3, 1326.1, 0.125);
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, 71);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f -= 0.006 * crate::synth::wave(2.0 * (t - t0) / period + 0.25);
        }
        inject_box(&mut lc, period, t0, d, 0.01);
        let keep: Vec<usize> = (0..lc.time.len())
            .filter(|&i| !(lc.time[i] > 1338.0 && lc.time[i] < 1339.5))
            .collect();
        let raw = sector(LightCurve {
            time: keep.iter().map(|&i| lc.time[i]).collect(),
            flux: keep.iter().map(|&i| lc.flux[i]).collect(),
            flux_err: keep.iter().map(|&i| lc.flux_err[i]).collect(),
        });
        let off = analyze_sector(&raw, &rules(false, false))
            .signal
            .expect("signal");
        let a = analyze_sector(&raw, &rules(false, true));
        let on = a.signal.clone().expect("signal");
        println!("off {off:?}\non {on:?}");
        assert!((on.period_days - period).abs() / period < 0.01, "{on:?}");
        assert!(!off.likely_eclipsing_binary(), "{off:?}");
        assert!(on.flags.contains(&crate::Flag::PhaseLocked), "{on:?}");
        assert!(on.likely_eclipsing_binary());
        assert!(on.phase_locked_corr.unwrap() > 0.95);
        // The normalised curve is kept beside the clean one.
        let (n, c) = (a.normalised.unwrap(), a.clean.unwrap());
        assert!(n.time.len() >= c.time.len());
        let norm = prepare::median(&mut raw.flux.clone());
        assert_eq!(n.time, raw.time);
        for (x, y) in n.flux.iter().zip(&raw.flux) {
            assert_eq!(x.to_bits(), (y / norm).to_bits());
        }
        assert_ne!(n.flux, c.flux);
    }

    #[test]
    fn vetting_factor_follows_the_parameter() {
        let raw = edge_free_box_star();
        let clean = prepare::clean_sector(&raw, &Params::default()).unwrap();
        for detection in [DetectionNoise::Whole, DetectionNoise::MaskedPrimary] {
            for vetting in [
                VettingNoise::Whole,
                VettingNoise::MaskedPrimary,
                VettingNoise::MaskedBoth,
            ] {
                let p = noise(detection, vetting);
                let na = bls::search_noise_aware(&clean, &p).unwrap();
                let s = analyze_sector(&raw, &p).signal.expect("signal");
                let k = na.peak;
                let mask = |both| NoiseMask {
                    period: k.period,
                    t0: k.t0,
                    duration: k.duration,
                    both,
                };
                let dur = na.nominal_duration;
                let want = match vetting {
                    VettingNoise::Whole => noise::noise_factor(&clean, dur, &p),
                    VettingNoise::MaskedPrimary => {
                        noise::masked_noise_factor(&clean, dur, &mask(false), &p)
                    }
                    VettingNoise::MaskedBoth => {
                        noise::masked_noise_factor(&clean, dur, &mask(true), &p)
                    }
                };
                println!(
                    "{detection:?}/{vetting:?}: F {} vetting {}",
                    s.noise_factor, s.vetting_noise_factor
                );
                assert_eq!(s.vetting_noise_factor.to_bits(), want.to_bits());
                assert_eq!(s.noise_factor.to_bits(), na.noise_factor.to_bits());
                assert_eq!(s.snr.to_bits(), (s.snr_white / s.noise_factor).to_bits());
                // Vetting with the detection's own mask gives the detection F.
                let same = matches!(
                    (detection, vetting),
                    (DetectionNoise::Whole, VettingNoise::Whole)
                        | (DetectionNoise::MaskedPrimary, VettingNoise::MaskedPrimary)
                );
                if same {
                    assert_eq!(s.vetting_noise_factor.to_bits(), s.noise_factor.to_bits());
                }
            }
        }
    }

    /// MaskedBoth doing its job on a synthetic eclipsing binary: a 2 %
    /// primary and a 0.012 % secondary at phase 0.5, period 2.3 d, on white
    /// noise. The deep primary inflates the whole-curve F; leaving out the
    /// windows around both eclipses brings the vetting factor down, so
    /// `secondary_snr` (white snr / vetting factor) goes up by the ratio of
    /// the two factors. Seed 42 puts the secondary near the flag threshold
    /// (5): about 4.3 with `Whole`, about 5.5 with `MaskedBoth`, so only
    /// `MaskedBoth` raises `SecondaryEclipse`. That flip is pinned to this
    /// seed (seeds 41, 44 and 45 stay below 5 with both, seed 43 crosses
    /// as well); the drop of the factor holds for every seed tried (ratio
    /// 1.2 to 1.3). Built with box injections only (no sin/cos/exp).
    #[test]
    fn masked_both_lowers_the_vetting_factor_of_an_eclipsing_binary() {
        let (period, t0, d) = (2.3, 1326.1, 0.15);
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, 42);
        inject_box(&mut lc, period, t0, d, 0.02);
        inject_box(&mut lc, period, t0 + period / 2.0, d, 0.00012);
        let raw = sector(lc);
        let run = |v: VettingNoise| {
            let p = Params {
                vetting_noise: v,
                ..Params::default()
            };
            analyze_sector(&raw, &p)
                .signal
                .expect("the primary is found")
        };
        let whole = run(VettingNoise::Whole);
        let both = run(VettingNoise::MaskedBoth);
        println!(
            "Whole: vF {} sec_snr {} flags {:?}; MaskedBoth: vF {} sec_snr {} flags {:?}",
            whole.vetting_noise_factor,
            whole.secondary_snr,
            whole.flags,
            both.vetting_noise_factor,
            both.secondary_snr,
            both.flags
        );
        // Same detection either way.
        assert_eq!(whole.period_days.to_bits(), both.period_days.to_bits());
        assert!((whole.period_days - period).abs() < 0.01);
        assert_eq!(whole.noise_factor.to_bits(), both.noise_factor.to_bits());
        assert_eq!(
            whole.vetting_noise_factor.to_bits(),
            whole.noise_factor.to_bits()
        );
        // The factor drops by a fifth or more.
        assert!(
            both.vetting_noise_factor * 1.15 < whole.vetting_noise_factor,
            "{} vs {}",
            both.vetting_noise_factor,
            whole.vetting_noise_factor
        );
        // secondary_snr scales by the inverse ratio of the factors.
        let scaled = whole.secondary_snr * whole.vetting_noise_factor / both.vetting_noise_factor;
        assert!((both.secondary_snr - scaled).abs() < 1e-9 * scaled);
        // The flag appears only with MaskedBoth (seed-pinned, see above).
        let max = Params::default().secondary_snr_max;
        assert_eq!(max, 5.0);
        assert!(whole.secondary_snr < max, "{}", whole.secondary_snr);
        assert!(both.secondary_snr > max, "{}", both.secondary_snr);
        assert!(!whole.flags.contains(&crate::Flag::SecondaryEclipse));
        assert!(both.flags.contains(&crate::Flag::SecondaryEclipse));
    }

    /// A 3.7 d box of 0.3 % on white noise, epochs away from the ends.
    fn edge_free_box_star() -> SectorData {
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, 31);
        inject_box(&mut lc, 3.7, 1326.3, 0.125, 0.003);
        sector(lc)
    }

    #[test]
    fn masked_detection_divides_each_duration_by_its_own_factor() {
        let p = noise(DetectionNoise::MaskedPrimary, VettingNoise::Whole);
        let raw = edge_free_box_star();
        let clean = prepare::clean_sector(&raw, &p).unwrap();
        let na = bls::search_noise_aware(&clean, &p).unwrap();
        let per = bls::search_by_duration(&clean, &p);
        let mut best: Option<(f64, f64)> = None;
        for (&m, k) in p.duration_bins.iter().zip(&per) {
            let k = k.unwrap();
            let f = noise::masked_noise_factor(
                &clean,
                m as f64 * p.bin_minutes / 1440.0,
                &NoiseMask {
                    period: k.period,
                    t0: k.t0,
                    duration: k.duration,
                    both: false,
                },
                &p,
            );
            let snr = k.snr / f;
            if best.is_none_or(|(b, _)| snr > b) {
                best = Some((snr, f));
            }
        }
        let (snr, f) = best.unwrap();
        assert_eq!(na.snr.to_bits(), snr.to_bits());
        assert_eq!(na.noise_factor.to_bits(), f.to_bits());
        // The detrending lifts the curve around the transits, so the whole
        // curve's F is above the masked one here.
        let whole = bls::search_noise_aware(&clean, &Params::default()).unwrap();
        println!("whole {whole:?}\nmasked {na:?}");
        assert!(na.noise_factor <= whole.noise_factor, "{na:?} {whole:?}");
        let s = analyze_sector(&raw, &p).signal.unwrap();
        assert_eq!(s.noise_factor.to_bits(), na.noise_factor.to_bits());
    }

    #[test]
    fn search_both_is_the_two_searches() {
        for p in [
            Params::default(),
            noise(DetectionNoise::MaskedPrimary, VettingNoise::MaskedBoth),
        ] {
            let clean = prepare::clean_sector(&edge_free_box_star(), &p).unwrap();
            let both = bls::search_both(&clean, &p);
            assert_eq!(both.white, bls::search(&clean, &p));
            assert_eq!(both.noise_aware, bls::search_noise_aware(&clean, &p));
            assert!(both.white.is_some() && both.noise_aware.is_some());
        }
        let empty = LightCurve {
            time: vec![],
            flux: vec![],
            flux_err: vec![],
        };
        let both = bls::search_both(&empty, &Params::default());
        assert_eq!((both.white, both.noise_aware), (None, None));
    }

    #[test]
    fn large_sinusoid_is_a_variable_not_a_transit() {
        let p = Params::default();
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, 61);
        for (t, f) in lc.time.iter().zip(lc.flux.iter_mut()) {
            *f += 0.02 * crate::synth::wave(t / 0.9);
        }
        let raw = sector(lc);
        let a = analyze_sector(&raw, &p);
        println!("{:?} {:?} F {}", a.signal, a.variable, a.noise_factor);
        assert_eq!(a.signal, None);
        let v = a.variable.clone().expect("variable label");
        assert_eq!(v.sector, 4);
        let white = bls::search(a.clean.as_ref().unwrap(), &p).unwrap();
        assert_eq!(v.period_days.to_bits(), white.period.to_bits());
        assert!(v.snr_white >= p.variable_snr_min && v.n_events >= 5);
        // The report carries it (the file holds the flux in single
        // precision, so the numbers differ slightly); disabled, it is gone
        // and nothing else moves.
        let file = write_sector(&raw);
        let r = analyze(&[&file], &p).unwrap();
        assert_eq!(r.variables.len(), 1, "{:?}", r.variables);
        assert_eq!(r.variables[0].sector, 4);
        assert_eq!(r.variables[0].n_events, v.n_events);
        assert!((r.variables[0].period_days - v.period_days).abs() < 1e-3);
        let off = Params {
            variable_snr_min: 0.0,
            ..Params::default()
        };
        let r_off = analyze(&[&file], &off).unwrap();
        assert!(r_off.variables.is_empty());
        assert_eq!(r_off.periodic, r.periodic);
        assert_eq!(r_off.dips, r.dips);
        assert_eq!(r_off.sectors, r.sectors);
    }

    #[test]
    fn variable_label_only_without_a_signal() {
        // A transit signal: no label, whatever the threshold.
        let low = Params {
            variable_snr_min: 1e-6,
            variable_min_events: 1,
            ..Params::default()
        };
        let a = analyze_sector(&edge_free_box_star(), &low);
        assert!(a.signal.is_some());
        assert_eq!(a.variable, None);
        // A single deep event: a dip, no signal and no label.
        let mut lc = flat_curve(1325.0, 27.0, 2.0, 5e-4, 32);
        inject_box(&mut lc, 1000.0, 1338.2, 0.15, 0.02);
        let a = analyze_sector(&sector(lc), &Params::default());
        assert_eq!(a.signal, None);
        assert_eq!(a.variable, None);
        assert_eq!(a.dips.len(), 1, "{:?}", a.dips);
        // A quiet curve: nothing.
        let a = analyze_sector(
            &sector(flat_curve(1325.0, 27.0, 2.0, 5e-4, 33)),
            &Params::default(),
        );
        assert_eq!((a.signal, a.variable), (None, None));
        // Insufficient data: no label.
        let nan = fits::read_sector(&nan_file(5, 1)).unwrap();
        assert_eq!(analyze_sector(&nan, &low).variable, None);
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
