//! `validate quiet`: builds the list of quiet stars for the injection test.
//!
//! Candidates are the TIC ids with a 2-minute light curve in sector 1 (then
//! sector 2), in the key order of the bucket listing, which is TIC order. A
//! candidate is rejected, in this order, when its TIC id is in the TOI
//! table, when its `TESSMAG` is missing or above [`TMAG_MAX`], or when
//! `analyze` on the unmodified file reports a periodic signal, a dip or a
//! periodic-variable label, or gives a sector noise factor above
//! [`QUIET_NOISE_FACTOR_MAX`] (or the sector has too few points): the quiet
//! star of the engine 0.4 note. The first [`QUIET_STARS`] that pass are
//! kept. Every examined candidate is recorded, so the dip counts over all
//! bright candidates without a TOI can be reported as well. The listing,
//! screening and analysis steps are shared with `validate field`
//! ([`super::listing`]).

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use serde::Serialize;
use transit_core::{ALGORITHM, Params, PeriodicSignal, PeriodicVariable, SectorStatus, SingleDip};

use super::field::QUIET_NOISE_FACTOR_MAX;
use super::listing::{
    CleanRun, Listing, Screen, download_and_analyse, fetch_toi, jobs_or_default, local_path,
    read_tmag, screen, tic_of_key, today_utc,
};
use super::{csv_rows, parse_field, write_output};

/// Stars kept.
pub const QUIET_STARS: usize = 20;
/// Sectors whose listings are searched, in this order.
pub const QUIET_SECTORS: [u16; 2] = [1, 2];

/// One row of `quiet.csv`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct QuietTarget {
    pub tic: u64,
    pub sector: u16,
    pub tmag: f64,
}

/// Parses `tic,sector,tmag`.
pub fn parse_quiet(text: &str) -> Result<Vec<QuietTarget>> {
    csv_rows(text, &["tic", "sector", "tmag"])?
        .into_iter()
        .map(|(n, f)| {
            Ok(QuietTarget {
                tic: parse_field(n, "tic", f[0])?,
                sector: parse_field(n, "sector", f[1])?,
                tmag: parse_field(n, "tmag", f[2])?,
            })
        })
        .collect()
}

/// What became of one candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Kept for `quiet.csv`.
    Selected,
    /// The TIC id is in the TOI table.
    HasToi,
    /// `TESSMAG` above [`super::listing::TMAG_MAX`].
    Faint,
    /// No readable `TESSMAG` in the primary header.
    NoMagnitude,
    /// The clean run reports a periodic signal (with or without dips).
    PeriodicSignal,
    /// The clean run reports dips but no periodic signal.
    DipsOnly,
    /// No signal and no dip, but a periodic-variable label.
    VariableLabel,
    /// Nothing reported, but a sector noise factor above
    /// [`QUIET_NOISE_FACTOR_MAX`].
    NoisySector,
    /// The sector has too few points after cleaning.
    InsufficientData,
    /// Download, header or analysis failure.
    Failed,
}

/// One examined candidate.
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub tic: u64,
    pub sector: u16,
    pub key: String,
    /// Read only for candidates without a TOI.
    pub tmag: Option<f64>,
    pub verdict: Verdict,
    pub error: Option<String>,
    /// Set only for candidates that were analysed.
    pub n_points: Option<usize>,
    /// Sector noise factor, set only for candidates that were analysed.
    pub noise_factor: Option<f64>,
    pub periodic: Option<PeriodicSignal>,
    pub dips: Vec<SingleDip>,
    /// Periodic-variable label of the sector, if any.
    pub variable: Option<PeriodicVariable>,
    pub analysis_seconds: Option<f64>,
}

/// Verdict of a clean run: selected when the sector was analysed and has
/// no periodic signal, no dip, no variable label and a noise factor of at
/// most [`QUIET_NOISE_FACTOR_MAX`].
pub fn clean_verdict(run: &CleanRun) -> Verdict {
    if run.status != SectorStatus::Analysed {
        Verdict::InsufficientData
    } else if run.periodic.is_some() {
        Verdict::PeriodicSignal
    } else if !run.dips.is_empty() {
        Verdict::DipsOnly
    } else if run.variable.is_some() {
        Verdict::VariableLabel
    } else if run.noise_factor > QUIET_NOISE_FACTOR_MAX {
        Verdict::NoisySector
    } else {
        Verdict::Selected
    }
}

/// Index of the candidate that completes the quota, if it is complete.
pub fn quota_end(candidates: &[Candidate], quota: usize) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| c.verdict == Verdict::Selected)
        .nth(quota.checked_sub(1)?)
        .map(|(i, _)| i)
}

/// Dips and periodic signals over the candidates that were analysed (bright,
/// no TOI, enough points), whether or not they were kept.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnalysedStats {
    /// One sector per candidate.
    pub star_sectors: usize,
    pub dips: usize,
    /// Dips that do not fall in a transit of the sector's periodic signal.
    pub dips_not_matching_periodic: usize,
    pub dips_not_near_gap: usize,
    pub dips_per_star_sector: f64,
    pub star_sectors_with_dips: usize,
    pub star_sectors_with_periodic: usize,
    pub periodic_share: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SelectionSummary {
    pub examined: usize,
    pub examined_by_sector: BTreeMap<u16, usize>,
    pub verdicts: BTreeMap<Verdict, usize>,
    pub analysed: AnalysedStats,
}

pub fn summarize_selection(candidates: &[Candidate]) -> SelectionSummary {
    let mut verdicts = BTreeMap::new();
    let mut by_sector = BTreeMap::new();
    for c in candidates {
        *verdicts.entry(c.verdict).or_insert(0) += 1;
        *by_sector.entry(c.sector).or_insert(0) += 1;
    }
    let analysed: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| {
            matches!(
                c.verdict,
                Verdict::Selected
                    | Verdict::PeriodicSignal
                    | Verdict::DipsOnly
                    | Verdict::VariableLabel
                    | Verdict::NoisySector
            )
        })
        .collect();
    let n = analysed.len();
    let dips: usize = analysed.iter().map(|c| c.dips.len()).sum();
    let count = |pred: &dyn Fn(&SingleDip) -> bool| -> usize {
        analysed
            .iter()
            .map(|c| c.dips.iter().filter(|d| pred(d)).count())
            .sum()
    };
    let with_periodic = analysed.iter().filter(|c| c.periodic.is_some()).count();
    let ratio = |a: usize| if n == 0 { 0.0 } else { a as f64 / n as f64 };
    SelectionSummary {
        examined: candidates.len(),
        examined_by_sector: by_sector,
        verdicts,
        analysed: AnalysedStats {
            star_sectors: n,
            dips,
            dips_not_matching_periodic: count(&|d| !d.matches_periodic),
            dips_not_near_gap: count(&|d| !d.near_gap),
            dips_per_star_sector: ratio(dips),
            star_sectors_with_dips: analysed.iter().filter(|c| !c.dips.is_empty()).count(),
            star_sectors_with_periodic: with_periodic,
            periodic_share: ratio(with_periodic),
        },
    }
}

/// Downloads the pending candidates (sequentially) and analyses them in
/// parallel, filling in their verdicts.
fn analyse_pending(
    candidates: &mut [Candidate],
    pending: &mut Vec<usize>,
    dir: &Path,
    pool: &rayon::ThreadPool,
    p: &Params,
) {
    let idx: Vec<usize> = std::mem::take(pending);
    let items: Vec<(u64, String)> = idx
        .iter()
        .map(|&i| (candidates[i].tic, candidates[i].key.clone()))
        .collect();
    let runs = download_and_analyse(&items, dir, pool, p);
    for (i, r) in idx.into_iter().zip(runs) {
        let r = r.map(|run| {
            let mut c = candidates[i].clone();
            c.verdict = clean_verdict(&run);
            c.n_points = Some(run.n_points);
            c.noise_factor = Some(run.noise_factor);
            c.periodic = run.periodic;
            c.dips = run.dips;
            c.variable = run.variable;
            c.analysis_seconds = Some(run.seconds);
            c
        });
        match r {
            Ok(c) => {
                eprintln!(
                    "TIC {} s{} tmag {:.2}: {:?} ({} dips)",
                    c.tic,
                    c.sector,
                    c.tmag.unwrap_or(f64::NAN),
                    c.verdict,
                    c.dips.len()
                );
                candidates[i] = c;
            }
            Err(e) => {
                eprintln!("TIC {}: {e}", candidates[i].tic);
                candidates[i].verdict = Verdict::Failed;
                candidates[i].error = Some(e);
            }
        }
    }
}

#[derive(Debug, Serialize)]
struct SelectionOutput {
    algorithm: &'static str,
    params: Params,
    date_utc: String,
    rule: &'static str,
    toi_rows: usize,
    toi_distinct_tid: usize,
    jobs: usize,
    wall_seconds: f64,
    summary: SelectionSummary,
    candidates: Vec<Candidate>,
}

const RULE: &str = "TIC ids with a 2-minute light curve (*-s_lc.fits) in sector 1, in key \
     (= TIC) order of the paginated bucket listing \
     https://stpubdata.s3.amazonaws.com/?list-type=2&prefix=tess/public/tid/s0001/; sector 2 \
     only if sector 1 does not yield 20. Rejected, in this order: tid in the NASA Exoplanet \
     Archive toi table (select tid from toi); TESSMAG of the primary header missing or > 10; \
     `analyze` on the unmodified file with the parameters recorded in `params` reports any periodic signal, \
     any dip or a periodic-variable label, or a sector noise_factor above 2.0, or the sector has too few \
     points. The first 20 that pass are kept.";

fn csv_text(
    date: &str,
    toi: (usize, usize),
    summary: &SelectionSummary,
    kept: &[&Candidate],
) -> String {
    let v = |k: Verdict| summary.verdicts.get(&k).copied().unwrap_or(0);
    let by_sector: Vec<String> = summary
        .examined_by_sector
        .iter()
        .map(|(s, n)| format!("sector {s}: {n}"))
        .collect();
    let a = &summary.analysed;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# Quiet stars for the injection test of Task 11. Built by `naturae-transits validate quiet` on {date} (UTC)."
    );
    let _ = writeln!(
        s,
        "# Candidates: TIC ids with a 2-minute light curve (*-s_lc.fits, no fast-lc) in sector 1, in key (= TIC)"
    );
    let _ = writeln!(
        s,
        "#   order of the paginated bucket listing https://stpubdata.s3.amazonaws.com/?list-type=2&prefix=tess/public/tid/s0001/;"
    );
    let _ = writeln!(s, "#   sector 2 only if sector 1 does not yield 20.");
    let _ = writeln!(s, "# Rejected, in this order, when:");
    let _ = writeln!(
        s,
        "#   the tid is in the NASA Exoplanet Archive `toi` table (select tid from toi: {} rows, {} distinct tid);",
        toi.0, toi.1
    );
    let _ = writeln!(
        s,
        "#   TESSMAG (primary header keyword of the file) is missing or > 10;"
    );
    let _ = writeln!(
        s,
        "#   `analyze` on the unmodified file (with the parameters recorded in `params`) reports any periodic signal, any dip"
    );
    let _ = writeln!(
        s,
        "#   or a periodic-variable label, or a sector noise_factor above {QUIET_NOISE_FACTOR_MAX:.1}, or the sector has too few points."
    );
    let _ = writeln!(
        s,
        "# The first 20 that pass are kept. The list is fixed once built."
    );
    let _ = writeln!(
        s,
        "# Examined: {} ({}). Rejected: in TOI table {}, TESSMAG > 10 {}, no TESSMAG {},",
        summary.examined,
        by_sector.join(", "),
        v(Verdict::HasToi),
        v(Verdict::Faint),
        v(Verdict::NoMagnitude)
    );
    let _ = writeln!(
        s,
        "#   periodic signal {}, dips without periodic signal {}, variable label {}, noise_factor > {QUIET_NOISE_FACTOR_MAX:.1} {}, insufficient data {}, failed {}. Kept {}.",
        v(Verdict::PeriodicSignal),
        v(Verdict::DipsOnly),
        v(Verdict::VariableLabel),
        v(Verdict::NoisySector),
        v(Verdict::InsufficientData),
        v(Verdict::Failed),
        v(Verdict::Selected)
    );
    let _ = writeln!(
        s,
        "# Analysed (TESSMAG <= 10, no TOI, enough points): {} star-sectors, {} dips, {} with a periodic signal.",
        a.star_sectors, a.dips, a.star_sectors_with_periodic
    );
    let _ = writeln!(
        s,
        "# Per-candidate records: validation/results/quiet-candidates.json. Column tmag: TESSMAG parsed as f64."
    );
    s.push_str("tic,sector,tmag\n");
    for c in kept {
        let _ = writeln!(s, "{},{},{}", c.tic, c.sector, c.tmag.unwrap_or(f64::NAN));
    }
    s
}

/// `validate quiet`.
pub fn quiet(
    dir: &Path,
    out: &Path,
    candidates_out: &Path,
    jobs: Option<usize>,
    p: &Params,
) -> Result<()> {
    let start = Instant::now();
    let toi = fetch_toi()?;
    let toi_rows = toi.rows;
    eprintln!("TOI table: {toi_rows} rows, {} distinct tid", toi.ids.len());
    let jobs = jobs_or_default(jobs);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(jobs).build()?;
    let batch = jobs * 2;

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut pending: Vec<usize> = Vec::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut end: Option<usize> = None;
    'sectors: for &sector in &QUIET_SECTORS {
        let mut listing = Listing::new(sector);
        while let Some(key) = listing.next_key()? {
            let tic = tic_of_key(&key).ok_or_else(|| anyhow!("no TIC id in key {key}"))?;
            if !seen.insert(tic) {
                continue;
            }
            let screened = screen(tic, &toi, || read_tmag(&key, &local_path(dir, tic, &key)?));
            let mut c = Candidate {
                tic,
                sector,
                key,
                tmag: screened.tmag(),
                verdict: Verdict::Failed,
                error: None,
                n_points: None,
                noise_factor: None,
                periodic: None,
                dips: Vec::new(),
                variable: None,
                analysis_seconds: None,
            };
            match screened {
                Screen::Pass(_) => pending.push(candidates.len()),
                Screen::HasToi => c.verdict = Verdict::HasToi,
                Screen::Faint(_) => c.verdict = Verdict::Faint,
                Screen::NoMagnitude => c.verdict = Verdict::NoMagnitude,
                Screen::HeaderError(e) => c.error = Some(e),
            }
            candidates.push(c);
            if pending.len() >= batch {
                analyse_pending(&mut candidates, &mut pending, dir, &pool, p);
                end = quota_end(&candidates, QUIET_STARS);
                if end.is_some() {
                    break 'sectors;
                }
            }
        }
        analyse_pending(&mut candidates, &mut pending, dir, &pool, p);
        end = quota_end(&candidates, QUIET_STARS);
        if end.is_some() {
            break;
        }
    }
    match end {
        Some(i) => candidates.truncate(i + 1),
        None => eprintln!(
            "warning: only {} quiet stars found",
            candidates
                .iter()
                .filter(|c| c.verdict == Verdict::Selected)
                .count()
        ),
    }

    let summary = summarize_selection(&candidates);
    let kept: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| c.verdict == Verdict::Selected)
        .collect();
    let date = today_utc();
    let csv = csv_text(&date, (toi_rows, toi.ids.len()), &summary, &kept);
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(out, csv).with_context(|| format!("writing {}", out.display()))?;
    println!(
        "examined {}, kept {}; verdicts {:?}",
        summary.examined,
        kept.len(),
        summary.verdicts
    );
    println!("analysed: {:?}", summary.analysed);
    let output = SelectionOutput {
        algorithm: ALGORITHM,
        params: p.clone(),
        date_utc: date,
        rule: RULE,
        toi_rows,
        toi_distinct_tid: toi.ids.len(),
        jobs,
        wall_seconds: start.elapsed().as_secs_f64(),
        summary,
        candidates,
    };
    write_output(candidates_out, &output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(verdict: Verdict, periodic: bool, dips: &[(bool, bool)]) -> Candidate {
        Candidate {
            tic: 1,
            sector: 1,
            key: String::new(),
            tmag: Some(9.0),
            verdict,
            error: None,
            n_points: Some(1000),
            noise_factor: Some(1.0),
            periodic: periodic.then(|| PeriodicSignal {
                sector: 1,
                period_days: 2.0,
                t0_btjd: 1330.0,
                duration_days: 0.1,
                depth: 0.001,
                depth_err: 0.0001,
                snr: 10.0,
                snr_white: 10.0,
                noise_factor: 1.0,
                vetting_noise_factor: 1.0,
                sde: 8.0,
                n_transits: 10,
                odd_depth: 0.001,
                even_depth: 0.001,
                odd_even_sigma: 0.1,
                secondary_depth: 0.0,
                secondary_snr: 0.0,
                shape_ratio: 1.0,
                gap_fraction: 0.0,
                max_event_depth: 0.0,
                secondary_anywhere_snr: None,
                secondary_anywhere_phase: None,
                phase_locked_corr: None,
                phase_locked_amplitude: None,
                flags: vec![],
                joint_sectors: Vec::new(),
            }),
            dips: dips
                .iter()
                .map(|&(near_gap, matches_periodic)| SingleDip {
                    sector: 1,
                    t0_btjd: 1330.0,
                    duration_days: 0.1,
                    depth: 0.001,
                    depth_err: 0.0001,
                    snr: 9.0,
                    snr_white: 9.0,
                    noise_factor: 1.0,
                    n_points: 70,
                    shape_ratio: 1.0,
                    near_gap,
                    matches_periodic,
                })
                .collect(),
            variable: None,
            analysis_seconds: Some(1.0),
        }
    }

    #[test]
    fn parses_quiet_list() {
        let text = "# rule\ntic,sector,tmag\n25155310,1,8.5\n";
        assert_eq!(
            parse_quiet(text).unwrap(),
            vec![QuietTarget {
                tic: 25155310,
                sector: 1,
                tmag: 8.5
            }]
        );
        assert!(parse_quiet("tic,sector\n1,2\n").is_err());
    }

    fn run(periodic: bool, dips: usize, variable: bool, noise_factor: f64) -> CleanRun {
        let c = cand(Verdict::Failed, periodic, &vec![(false, false); dips]);
        CleanRun {
            status: SectorStatus::Analysed,
            n_points: 1000,
            noise_factor,
            periodic: c.periodic,
            dips: c.dips,
            variable: variable.then_some(PeriodicVariable {
                sector: 1,
                period_days: 0.8,
                snr_white: 300.0,
                amplitude: 0.004,
                n_events: 25,
            }),
            seconds: 0.0,
        }
    }

    #[test]
    fn clean_verdicts() {
        let v = |periodic, dips, variable, nf| clean_verdict(&run(periodic, dips, variable, nf));
        assert_eq!(v(false, 0, false, 1.0), Verdict::Selected);
        assert_eq!(v(true, 0, false, 1.0), Verdict::PeriodicSignal);
        assert_eq!(v(true, 2, false, 1.0), Verdict::PeriodicSignal);
        assert_eq!(v(false, 1, false, 1.0), Verdict::DipsOnly);
        let mut insufficient = run(false, 0, false, 1.0);
        insufficient.status = SectorStatus::InsufficientData;
        assert_eq!(clean_verdict(&insufficient), Verdict::InsufficientData);
    }

    /// Engine 0.4 note: a quiet star has no signal, no dip, no variable
    /// label, and sector noise factor <= 2.
    #[test]
    fn variable_label_and_noisy_sector_are_not_quiet() {
        let v = |periodic, dips, variable, nf| clean_verdict(&run(periodic, dips, variable, nf));
        assert_eq!(v(false, 0, true, 1.0), Verdict::VariableLabel);
        assert_eq!(v(false, 0, false, 2.0), Verdict::Selected);
        assert_eq!(v(false, 0, false, 2.01), Verdict::NoisySector);
        // A label on a noisy sector: the label is named first.
        assert_eq!(v(false, 0, true, 5.0), Verdict::VariableLabel);
        // Signals and dips still come first.
        assert_eq!(v(false, 1, false, 5.0), Verdict::DipsOnly);
        assert_eq!(v(true, 0, false, 5.0), Verdict::PeriodicSignal);
        // Both are analysed candidates for the statistics.
        let c = vec![
            cand(Verdict::VariableLabel, false, &[]),
            cand(Verdict::NoisySector, false, &[]),
            cand(Verdict::Selected, false, &[]),
        ];
        assert_eq!(summarize_selection(&c).analysed.star_sectors, 3);
        assert!(RULE.contains("variable label"), "{RULE}");
        assert!(RULE.contains("noise_factor"), "{RULE}");
    }

    #[test]
    fn quota_end_is_the_nth_selected() {
        let c = vec![
            cand(Verdict::HasToi, false, &[]),
            cand(Verdict::Selected, false, &[]),
            cand(Verdict::Faint, false, &[]),
            cand(Verdict::Selected, false, &[]),
            cand(Verdict::Selected, false, &[]),
        ];
        assert_eq!(quota_end(&c, 2), Some(3));
        assert_eq!(quota_end(&c, 3), Some(4));
        assert_eq!(quota_end(&c, 4), None);
        assert_eq!(quota_end(&c, 0), None);
    }

    #[test]
    fn selection_summary_counts_analysed_only() {
        let c = vec![
            cand(Verdict::HasToi, false, &[]),
            cand(Verdict::Selected, false, &[]),
            cand(Verdict::Selected, false, &[]),
            cand(Verdict::DipsOnly, false, &[(true, false), (false, false)]),
            cand(Verdict::PeriodicSignal, true, &[(false, true)]),
            cand(Verdict::InsufficientData, false, &[]),
        ];
        let s = summarize_selection(&c);
        assert_eq!(s.examined, 6);
        assert_eq!(s.examined_by_sector[&1], 6);
        assert_eq!(s.verdicts[&Verdict::Selected], 2);
        let a = &s.analysed;
        assert_eq!(a.star_sectors, 4);
        assert_eq!(a.dips, 3);
        assert_eq!(a.dips_not_matching_periodic, 2);
        assert_eq!(a.dips_not_near_gap, 2);
        assert_eq!(a.dips_per_star_sector, 0.75);
        assert_eq!(a.star_sectors_with_dips, 2);
        assert_eq!(a.star_sectors_with_periodic, 1);
        assert_eq!(a.periodic_share, 0.25);
    }
}
