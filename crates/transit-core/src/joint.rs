//! Engine 0.6 (`joint_consecutive`): the periodic search over
//! several sectors of one star at once. Each sector is prepared as in
//! [`crate::analyze::analyze_sector`]; the cleaned curves are put one after
//! the other in time and searched as one curve (coherent: the phase must
//! carry from sector to sector). Design notes:
//! `docs/superpowers/specs/2026-12-22-joint-sectors-prototype-design.md`
//! (prototype) and `2026-12-22-engine-0.6-consecutive-sectors-design.md`.

use crate::analyze::vetting_noise_factor;
use crate::edges::Edges;
use crate::types::{LightCurve, Params, PeriodicSignal, SectorData};
use crate::{bls, events, prepare, vet};

/// The cleaned curves of `raws` in one curve, ascending in time. Sectors
/// with too few points are left out. `None` when none is left.
pub fn stitched(raws: &[SectorData], p: &Params) -> Option<LightCurve> {
    let mut rows: Vec<(f64, f64, f64)> = Vec::new();
    for raw in raws {
        if let Some(prep) = prepare::prepare_sector(raw, p) {
            let c = prep.clean;
            rows.extend(
                c.time
                    .iter()
                    .zip(&c.flux)
                    .zip(&c.flux_err)
                    .map(|((&t, &f), &e)| (t, f, e)),
            );
        }
    }
    if rows.is_empty() {
        return None;
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(LightCurve {
        time: rows.iter().map(|r| r.0).collect(),
        flux: rows.iter().map(|r| r.1).collect(),
        flux_err: rows.iter().map(|r| r.2).collect(),
    })
}

/// Longest trial period of the joint search, in days: about half a sector,
/// the longest the one-sector grid reaches.
pub const JOINT_PERIOD_MAX_DAYS: f64 = 15.0;

/// Trial periods of the joint search, ascending, from `period_min_days` to
/// [`JOINT_PERIOD_MAX_DAYS`]: frequencies `1/period_min - k * df` with
/// `df = d_min / (baseline * JOINT_PERIOD_MAX_DAYS)`, so that a transit
/// drifts by less than the shortest box over the whole baseline. (The
/// one-sector grid's `d_min / baseline^2` is the same rule with the longest
/// period at half the baseline, which for sectors two years apart would
/// mean tens of millions of periods.)
pub fn joint_grid(lc: &LightCurve, p: &Params) -> Vec<f64> {
    let (Some(first), Some(last), Some(&bins)) =
        (lc.time.first(), lc.time.last(), p.duration_bins.first())
    else {
        return Vec::new();
    };
    let baseline = last - first;
    let d_min = bins as f64 * p.bin_minutes / 1440.0;
    let df = d_min / (baseline * JOINT_PERIOD_MAX_DAYS);
    let f0 = 1.0 / p.period_min_days;
    if !(df > 0.0 && df.is_finite() && f0.is_finite()) {
        return Vec::new();
    }
    let mut grid = Vec::new();
    let mut k = 0u64;
    loop {
        let f = f0 - k as f64 * df;
        if f <= 1.0 / JOINT_PERIOD_MAX_DAYS {
            break;
        }
        grid.push(1.0 / f);
        k += 1;
    }
    grid
}

/// The periodic signal of the joint search, with the same threshold, the
/// two-event check and the binary checks of one sector, except the
/// phase-locked check (it needs one sector's uncleaned curve). The
/// signal's `sector` is the last sector of `raws`.
pub fn joint_periodic(raws: &[SectorData], p: &Params) -> Option<PeriodicSignal> {
    let lc = stitched(raws, p)?;
    let sector = raws.iter().map(|r| r.sector).max()?;
    let edges = Edges::new(&lc, p);
    let searches = bls::search_both_grid(&lc, p, &joint_grid(&lc, p));
    let na = searches.noise_aware?;
    if na.snr < p.periodic_snr_min {
        return None;
    }
    let k = &na.peak;
    let all = events::events(&lc, k.period, k.t0, k.duration, p);
    if !events::two_event_ok(&events::away_from_edges(&all, k.period, k.t0, &edges), p) {
        return None;
    }
    let vetting = vetting_noise_factor(&lc, &na, p);
    let mut q = p.clone();
    q.phase_locked = false;
    Some(vet::vet_periodic(
        sector,
        &lc,
        None,
        &na.peak,
        na.noise_factor,
        vetting,
        &q,
    ))
}

/// Runs of consecutive sector numbers, in the order of `sectors` (which
/// must be ascending): `[1, 2, 3, 5, 7, 8]` gives `[[1, 2, 3], [5], [7, 8]]`.
pub fn consecutive_runs(sectors: &[u16]) -> Vec<Vec<u16>> {
    let mut runs: Vec<Vec<u16>> = Vec::new();
    for &s in sectors {
        match runs.last_mut() {
            Some(run) if run.last().is_some_and(|&l| s == l + 1) => run.push(s),
            _ => runs.push(vec![s]),
        }
    }
    runs
}

/// The periodic signals of a report with `joint_consecutive` on: for each
/// run of two or more consecutive sectors of `raws` (ascending by sector)
/// that have enough data,
/// the one-sector signals of those sectors are replaced by the joint
/// signal of the run, if there is one, with `joint_sectors` set. Signals
/// of sectors outside such runs are kept. The result is in sector order.
pub fn replace_with_joint(
    raws: &[SectorData],
    single: Vec<PeriodicSignal>,
    p: &Params,
) -> Vec<PeriodicSignal> {
    // Only sectors with enough data count: one without is not searched,
    // so it neither joins a run nor bridges two others.
    let sectors: Vec<u16> = raws
        .iter()
        .filter(|r| prepare::prepare_sector(r, p).is_some())
        .map(|r| r.sector)
        .collect();
    let runs = consecutive_runs(&sectors);
    let joined: Vec<&Vec<u16>> = runs.iter().filter(|r| r.len() >= 2).collect();
    let mut out: Vec<PeriodicSignal> = single
        .into_iter()
        .filter(|s| !joined.iter().any(|r| r.contains(&s.sector)))
        .collect();
    for run in joined {
        let part: Vec<SectorData> = raws
            .iter()
            .filter(|r| run.contains(&r.sector))
            .cloned()
            .collect();
        if let Some(mut s) = joint_periodic(&part, p) {
            s.joint_sectors = run.clone();
            out.push(s);
        }
    }
    out.sort_by_key(|s| s.sector);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(times: &[f64]) -> LightCurve {
        LightCurve {
            time: times.to_vec(),
            flux: vec![1.0; times.len()],
            flux_err: vec![1e-3; times.len()],
        }
    }

    #[test]
    fn grid_spans_period_min_to_the_cap_and_is_ascending() {
        let p = Params::default();
        let g = joint_grid(&curve(&[0.0, 27.0, 730.0]), &p);
        assert!((g[0] - p.period_min_days).abs() < 1e-12);
        assert!(*g.last().unwrap() < JOINT_PERIOD_MAX_DAYS);
        assert!(g.windows(2).all(|w| w[0] < w[1]));
        // A transit drifts by less than the shortest box over the baseline.
        let d_min = p.duration_bins[0] as f64 * p.bin_minutes / 1440.0;
        let df = 1.0 / g[0] - 1.0 / g[1];
        assert!(730.0 * df * JOINT_PERIOD_MAX_DAYS <= d_min * (1.0 + 1e-9));
    }

    /// Two consecutive 13-day sectors of white noise with the same shallow
    /// box transit (P = 6 d), too shallow for one sector alone.
    fn two_sectors(depth: f64) -> Vec<SectorData> {
        let period = 6.0;
        let (t0, duration) = (3.0, 0.2);
        [(1u16, 0.0), (2u16, 14.0)]
            .iter()
            .map(|&(sector, start)| {
                let mut lc = crate::synth::flat_curve(start, 13.0, 2.0, 1e-3, 7 + sector as u64);
                crate::synth::inject_box(&mut lc, period, t0, duration, depth);
                let n = lc.time.len();
                SectorData {
                    tic: 1,
                    sector,
                    time: lc.time,
                    flux: lc.flux,
                    flux_err: lc.flux_err,
                    quality: vec![0; n],
                }
            })
            .collect()
    }

    #[test]
    fn joint_search_finds_what_each_sector_misses() {
        let p = Params::default();
        let raws = two_sectors(DEPTH);
        for r in &raws {
            let a = crate::analyze::analyze_sector(r, &p);
            assert!(
                a.signal.is_none(),
                "sector {} alone: {:?}",
                r.sector,
                a.signal
            );
        }
        let out = replace_with_joint(&raws, Vec::new(), &p);
        assert_eq!(out.len(), 1, "{out:?}");
        let s = &out[0];
        assert!((s.period_days - 6.0).abs() / 6.0 < 0.01, "{s:?}");
        assert_eq!(s.joint_sectors, vec![1, 2]);
        assert_eq!(s.sector, 2);
    }

    #[test]
    fn a_lone_sector_keeps_its_own_signal() {
        let p = Params::default();
        let mut raws = two_sectors(DEPTH);
        raws[1].sector = 3; // not consecutive: nothing is joined
        let kept = crate::analyze::analyze_sector(&raws[0], &p).signal;
        let out = replace_with_joint(&raws, kept.clone().into_iter().collect(), &p);
        assert_eq!(out, kept.into_iter().collect::<Vec<_>>());
    }

    const DEPTH: f64 = 3.5e-4;

    #[test]
    fn runs_split_at_every_jump() {
        assert_eq!(
            consecutive_runs(&[1, 2, 3, 5, 7, 8]),
            vec![vec![1, 2, 3], vec![5], vec![7, 8]]
        );
        assert_eq!(consecutive_runs(&[40]), vec![vec![40]]);
        assert!(consecutive_runs(&[]).is_empty());
    }

    #[test]
    fn grid_of_an_empty_curve_is_empty() {
        assert!(joint_grid(&curve(&[]), &Params::default()).is_empty());
    }
}
