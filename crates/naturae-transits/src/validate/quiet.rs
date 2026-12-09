//! `validate quiet`: builds the list of quiet stars for the injection test.
//!
//! Candidates are the TIC ids with a 2-minute light curve in sector 1 (then
//! sector 2), in the key order of the bucket listing, which is TIC order. A
//! candidate is rejected, in this order, when its TIC id is in the TOI
//! table, when its `TESSMAG` is missing or above [`TMAG_MAX`], or when
//! `analyze` on the unmodified file reports a periodic signal or a dip (or
//! the sector has too few points). The first [`QUIET_STARS`] that pass are
//! kept. Every examined candidate is recorded, so the dip counts over all
//! bright candidates without a TOI can be reported as well.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use rayon::prelude::*;
use serde::Serialize;
use transit_core::analyze::analyze;
use transit_core::{ALGORITHM, Params, PeriodicSignal, SectorStatus, SingleDip};

use super::{csv_rows, field, write_output};
use crate::mast;

/// Stars kept.
pub const QUIET_STARS: usize = 20;
/// Sectors whose listings are searched, in this order.
pub const QUIET_SECTORS: [u16; 2] = [1, 2];
/// Faintest magnitude kept: `TESSMAG <= TMAG_MAX`.
pub const TMAG_MAX: f64 = 10.0;
const TOI_URL: &str =
    "https://exoplanetarchive.ipac.caltech.edu/TAP/sync?query=select+tid+from+toi&format=csv";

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
                tic: field(n, "tic", f[0])?,
                sector: field(n, "sector", f[1])?,
                tmag: field(n, "tmag", f[2])?,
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
    /// `TESSMAG` above [`TMAG_MAX`].
    Faint,
    /// No readable `TESSMAG` in the primary header.
    NoMagnitude,
    /// The clean run reports a periodic signal (with or without dips).
    PeriodicSignal,
    /// The clean run reports dips but no periodic signal.
    DipsOnly,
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
    pub periodic: Option<PeriodicSignal>,
    pub dips: Vec<SingleDip>,
    pub analysis_seconds: Option<f64>,
}

/// TIC id in a light-curve key such as
/// `.../tess2018206045859-s0001-0000000261136679-0120-s_lc.fits`.
pub fn tic_of_key(key: &str) -> Option<u64> {
    let name = key.rsplit('/').next()?;
    name.split('-').nth(2)?.parse().ok()
}

/// `None` when the magnitude passes, otherwise the rejection.
pub fn magnitude_verdict(tmag: Option<f64>) -> Option<Verdict> {
    match tmag {
        Some(m) if m.is_finite() => (m > TMAG_MAX).then_some(Verdict::Faint),
        _ => Some(Verdict::NoMagnitude),
    }
}

/// Verdict of a clean run.
pub fn clean_verdict(status: &SectorStatus, has_periodic: bool, n_dips: usize) -> Verdict {
    if *status != SectorStatus::Analysed {
        Verdict::InsufficientData
    } else if has_periodic {
        Verdict::PeriodicSignal
    } else if n_dips > 0 {
        Verdict::DipsOnly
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
                Verdict::Selected | Verdict::PeriodicSignal | Verdict::DipsOnly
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

fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    civil_date(i64::try_from(secs / 86_400).unwrap_or(0))
}

/// TIC ids of the TOI table: (distinct ids, rows).
fn fetch_toi() -> Result<(HashSet<u64>, usize)> {
    let text = mast::get_text(TOI_URL)?;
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
    Ok((ids, rows))
}

/// Magnitude from the local copy if there is one, otherwise from a range
/// request on the bucket.
fn read_tmag(key: &str, local: &Path) -> Result<Option<f64>> {
    let bytes = if local.is_file() {
        mast::local_header_bytes(local)?
    } else {
        mast::header_bytes(key)?
    };
    Ok(mast::header_value(&bytes, "TESSMAG").and_then(|v| v.parse().ok()))
}

/// Downloads the pending candidates (sequentially) and analyses them in
/// parallel, filling in their verdicts.
fn analyse_pending(
    candidates: &mut [Candidate],
    pending: &mut Vec<usize>,
    dir: &Path,
    pool: &rayon::ThreadPool,
) {
    let files: Vec<(usize, Result<std::path::PathBuf, String>)> = pending
        .drain(..)
        .map(|i| {
            let c = &candidates[i];
            let r =
                mast::download(&c.key, &dir.join(c.tic.to_string())).map_err(|e| format!("{e:#}"));
            (i, r)
        })
        .collect();
    let results: Vec<(usize, Result<Candidate, String>)> = pool.install(|| {
        files
            .par_iter()
            .map(|(i, file)| {
                let start = Instant::now();
                let r = file.clone().and_then(|path| {
                    let bytes = std::fs::read(&path)
                        .map_err(|e| format!("reading {}: {e}", path.display()))?;
                    let report = analyze(&[&bytes], &Params::default())
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    let summary = report
                        .sectors
                        .first()
                        .ok_or_else(|| "report without sector".to_string())?;
                    let mut c = candidates[*i].clone();
                    c.verdict = clean_verdict(
                        &summary.status,
                        !report.periodic.is_empty(),
                        report.dips.len(),
                    );
                    c.n_points = Some(summary.n_points);
                    c.periodic = report.periodic.first().cloned();
                    c.dips = report.dips;
                    c.analysis_seconds = Some(start.elapsed().as_secs_f64());
                    Ok(c)
                });
                (*i, r)
            })
            .collect()
    });
    for (i, r) in results {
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
     `analyze` on the unmodified file with Params::default() reports any periodic signal or \
     any dip, or the sector has too few points. The first 20 that pass are kept.";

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
        "#   `analyze` on the unmodified file (Params::default()) reports any periodic signal or any dip,"
    );
    let _ = writeln!(s, "#   or the sector has too few points.");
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
        "#   periodic signal {}, dips without periodic signal {}, insufficient data {}, failed {}. Kept {}.",
        v(Verdict::PeriodicSignal),
        v(Verdict::DipsOnly),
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
pub fn quiet(dir: &Path, out: &Path, candidates_out: &Path, jobs: Option<usize>) -> Result<()> {
    let start = Instant::now();
    let (toi, toi_rows) = fetch_toi()?;
    eprintln!("TOI table: {toi_rows} rows, {} distinct tid", toi.len());
    let jobs = jobs
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2))
        .max(1);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(jobs).build()?;
    let batch = jobs * 2;

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut pending: Vec<usize> = Vec::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut end: Option<usize> = None;
    'sectors: for &sector in &QUIET_SECTORS {
        let prefix = format!("tess/public/tid/s{sector:04}/");
        let mut token: Option<String> = None;
        loop {
            let (keys, next) = mast::list_page(&prefix, token.as_deref())?;
            for key in keys {
                let tic = tic_of_key(&key).ok_or_else(|| anyhow!("no TIC id in key {key}"))?;
                if !seen.insert(tic) {
                    continue;
                }
                let mut c = Candidate {
                    tic,
                    sector,
                    key: key.clone(),
                    tmag: None,
                    verdict: Verdict::Failed,
                    error: None,
                    n_points: None,
                    periodic: None,
                    dips: Vec::new(),
                    analysis_seconds: None,
                };
                if toi.contains(&tic) {
                    c.verdict = Verdict::HasToi;
                } else {
                    let name = key.rsplit('/').next().unwrap_or(&key);
                    let local = dir.join(tic.to_string()).join(name);
                    match read_tmag(&key, &local) {
                        Ok(m) => {
                            c.tmag = m;
                            match magnitude_verdict(m) {
                                Some(v) => c.verdict = v,
                                None => pending.push(candidates.len()),
                            }
                        }
                        Err(e) => c.error = Some(format!("{e:#}")),
                    }
                }
                candidates.push(c);
                if pending.len() >= batch {
                    analyse_pending(&mut candidates, &mut pending, dir, &pool);
                    end = quota_end(&candidates, QUIET_STARS);
                    if end.is_some() {
                        break 'sectors;
                    }
                }
            }
            match next {
                Some(t) => token = Some(t),
                None => break,
            }
        }
        analyse_pending(&mut candidates, &mut pending, dir, &pool);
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
    let csv = csv_text(&date, (toi_rows, toi.len()), &summary, &kept);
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
        params: Params::default(),
        date_utc: date,
        rule: RULE,
        toi_rows,
        toi_distinct_tid: toi.len(),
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
                sde: 8.0,
                n_transits: 10,
                odd_depth: 0.001,
                even_depth: 0.001,
                odd_even_sigma: 0.1,
                secondary_depth: 0.0,
                secondary_snr: 0.0,
                shape_ratio: 1.0,
                gap_fraction: 0.0,
                flags: vec![],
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

    #[test]
    fn tic_from_key() {
        let k = "tess/public/tid/s0001/0000/0000/0819/5886/\
                 tess2018206045859-s0001-0000000008195886-0120-s_lc.fits";
        assert_eq!(tic_of_key(k), Some(8195886));
        assert_eq!(tic_of_key("garbage"), None);
    }

    #[test]
    fn magnitude_cut_is_inclusive() {
        assert_eq!(magnitude_verdict(Some(10.0)), None);
        assert_eq!(magnitude_verdict(Some(10.01)), Some(Verdict::Faint));
        assert_eq!(magnitude_verdict(None), Some(Verdict::NoMagnitude));
        assert_eq!(
            magnitude_verdict(Some(f64::NAN)),
            Some(Verdict::NoMagnitude)
        );
    }

    #[test]
    fn clean_verdicts() {
        let ok = SectorStatus::Analysed;
        assert_eq!(clean_verdict(&ok, false, 0), Verdict::Selected);
        assert_eq!(clean_verdict(&ok, true, 0), Verdict::PeriodicSignal);
        assert_eq!(clean_verdict(&ok, true, 2), Verdict::PeriodicSignal);
        assert_eq!(clean_verdict(&ok, false, 1), Verdict::DipsOnly);
        assert_eq!(
            clean_verdict(&SectorStatus::InsufficientData, false, 0),
            Verdict::InsufficientData
        );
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

    #[test]
    fn civil_dates() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(11_016), "2000-02-29");
        assert_eq!(civil_date(20_796), "2026-12-09");
    }
}
