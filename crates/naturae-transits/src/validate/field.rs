//! `validate field`: the engine on unfiltered bright stars of one sector.
//!
//! Candidates are the TIC ids with a 2-minute light curve in sector `S`, in
//! the key order of the bucket listing ([`super::listing`]). A candidate is
//! rejected when its TIC id is in the TOI table, or its `TESSMAG` is missing
//! or above 10. There is no filter on the engine's result: every other
//! candidate is analysed with the run's parameters (`Params::default()`
//! unless `--params` is given). A candidate whose sector
//! has too few points, or whose file cannot be fetched or read, is recorded
//! with that outcome and does not count. The run stops at the `N`-th
//! analysed star; the record ends there too, so it does not depend on how
//! many candidates were analysed in parallel.
//!
//! Outputs: the JSON record of every examined candidate with the summary and
//! the two criteria (periodic signals and dips per 100 analysed stars); the
//! list of the analysed stars; and the quiet list for `validate inject`: the
//! first [`QUIET_OUT_STARS`] analysed stars, in order, with neither a
//! periodic signal nor a dip.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use serde::Serialize;
use transit_core::{ALGORITHM, Params, SectorStatus, SingleDip};

use super::inject::PooledCriterion;
use super::listing::{
    CleanRun, Listing, Screen, TMAG_MAX, Toi, download_and_analyse, fetch_toi, jobs_or_default,
    local_path, read_tmag, screen, sector_listing_url, tic_of_key, today_utc,
};
use super::{SignalOut, write_output};

/// Pass: stars with a periodic signal, at most this many per 100 analysed.
pub const PERIODIC_MAX_PER_100: usize = 15;
/// Pass: dips, at most this many per 100 analysed stars (star-sectors).
pub const DIPS_MAX_PER_100: usize = 50;
/// Length of the quiet list written for `validate inject`.
pub const QUIET_OUT_STARS: usize = 20;

/// What became of one candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldStatus {
    /// Analysed: counts towards `N`.
    Analysed,
    /// Rejected: the TIC id is in the TOI table.
    HasToi,
    /// Rejected: `TESSMAG` above 10.
    Faint,
    /// Rejected: no readable `TESSMAG`.
    NoMagnitude,
    /// Not counted: the sector has too few points after cleaning.
    InsufficientData,
    /// Not counted: header, download, read or analysis failure.
    Failed,
}

/// One examined candidate.
#[derive(Debug, Clone, Serialize)]
pub struct FieldStar {
    pub tic: u64,
    pub sector: u16,
    pub key: String,
    /// Read only for candidates without a TOI.
    pub tmag: Option<f64>,
    pub status: FieldStatus,
    pub error: Option<String>,
    /// Set for analysed candidates (and those with insufficient data).
    pub n_points: Option<usize>,
    /// The periodic signal of the sector, if any.
    pub periodic: Option<SignalOut>,
    /// Every dip of the sector.
    pub dips: Vec<SingleDip>,
    pub analysis_seconds: Option<f64>,
}

impl FieldStar {
    fn new(tic: u64, sector: u16, key: String) -> Self {
        Self {
            tic,
            sector,
            key,
            tmag: None,
            status: FieldStatus::Failed,
            error: None,
            n_points: None,
            periodic: None,
            dips: Vec::new(),
            analysis_seconds: None,
        }
    }

    /// Fills in the screening outcome; true when the candidate is to be
    /// analysed.
    fn apply_screen(&mut self, s: Screen) -> bool {
        self.tmag = s.tmag();
        match s {
            Screen::Pass(_) => return true,
            Screen::HasToi => self.status = FieldStatus::HasToi,
            Screen::Faint(_) => self.status = FieldStatus::Faint,
            Screen::NoMagnitude => self.status = FieldStatus::NoMagnitude,
            Screen::HeaderError(e) => {
                self.status = FieldStatus::Failed;
                self.error = Some(e);
            }
        }
        false
    }

    /// Fills in the outcome of the analysis.
    fn apply_run(&mut self, r: Result<CleanRun, String>) {
        match r {
            Ok(run) => {
                self.status = if run.status == SectorStatus::Analysed {
                    FieldStatus::Analysed
                } else {
                    FieldStatus::InsufficientData
                };
                self.n_points = Some(run.n_points);
                self.periodic = run.periodic.map(|s| SignalOut {
                    likely_eclipsing_binary: s.likely_eclipsing_binary(),
                    signal: s,
                });
                self.dips = run.dips;
                self.analysis_seconds = Some(run.seconds);
            }
            Err(e) => {
                self.status = FieldStatus::Failed;
                self.error = Some(e);
            }
        }
    }

    /// Analysed, without a periodic signal and without dips.
    pub fn is_quiet(&self) -> bool {
        self.status == FieldStatus::Analysed && self.periodic.is_none() && self.dips.is_empty()
    }
}

/// Index of the `n`-th analysed star, if there are that many (`None` for
/// `n == 0`).
pub fn nth_analysed(stars: &[FieldStar], n: usize) -> Option<usize> {
    stars
        .iter()
        .enumerate()
        .filter(|(_, s)| s.status == FieldStatus::Analysed)
        .nth(n.checked_sub(1)?)
        .map(|(i, _)| i)
}

/// The record up to and including the `n`-th analysed star (all of it when
/// there are fewer).
pub fn truncate_at_quota(stars: &mut Vec<FieldStar>, n: usize) {
    if let Some(i) = nth_analysed(stars, n) {
        stars.truncate(i + 1);
    }
}

/// The first `n` quiet stars, in record order.
pub fn quiet_stars(stars: &[FieldStar], n: usize) -> Vec<&FieldStar> {
    stars.iter().filter(|s| s.is_quiet()).take(n).collect()
}

/// Candidates rejected before the analysis, by reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rejections {
    pub in_toi_table: usize,
    pub tessmag_above_10: usize,
    pub no_tessmag: usize,
}

/// Candidates that passed the cuts but do not count towards `N`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotCounted {
    pub insufficient_data: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldSummary {
    /// `N` as asked.
    pub requested: usize,
    /// True when `N` stars were analysed.
    pub complete: bool,
    pub candidates_examined: usize,
    pub rejected: Rejections,
    pub not_counted: NotCounted,
    pub stars_analysed: usize,
    pub stars_with_periodic: usize,
    /// Stars whose periodic signal is flagged as a likely eclipsing binary.
    pub stars_with_periodic_likely_binary: usize,
    pub dips: usize,
    /// Dips that do not fall in a transit of their sector's periodic signal.
    pub dips_not_matching_periodic: usize,
    pub stars_with_dips: usize,
    /// Analysed stars with neither a periodic signal nor a dip.
    pub quiet_stars: usize,
    pub criteria: Vec<PooledCriterion>,
}

/// At most `max` per 100 analysed stars: `count * 100 <= max * analysed`;
/// not met without analysed stars.
pub fn per_100_criterion(name: &str, count: usize, analysed: usize, max: usize) -> PooledCriterion {
    PooledCriterion {
        name: name.to_string(),
        numerator: count,
        denominator: analysed,
        value: if analysed == 0 {
            0.0
        } else {
            count as f64 / analysed as f64
        },
        threshold: format!("<= {max} per 100 analysed stars"),
        pass: analysed > 0 && count * 100 <= max * analysed,
    }
}

/// Counts and criteria of a field run.
pub fn summarize_field(stars: &[FieldStar], requested: usize) -> FieldSummary {
    let count = |st: FieldStatus| stars.iter().filter(|s| s.status == st).count();
    let analysed: Vec<&FieldStar> = stars
        .iter()
        .filter(|s| s.status == FieldStatus::Analysed)
        .collect();
    let n = analysed.len();
    let with_periodic = analysed.iter().filter(|s| s.periodic.is_some()).count();
    let dips: usize = analysed.iter().map(|s| s.dips.len()).sum();
    FieldSummary {
        requested,
        complete: n >= requested,
        candidates_examined: stars.len(),
        rejected: Rejections {
            in_toi_table: count(FieldStatus::HasToi),
            tessmag_above_10: count(FieldStatus::Faint),
            no_tessmag: count(FieldStatus::NoMagnitude),
        },
        not_counted: NotCounted {
            insufficient_data: count(FieldStatus::InsufficientData),
            failed: count(FieldStatus::Failed),
        },
        stars_analysed: n,
        stars_with_periodic: with_periodic,
        stars_with_periodic_likely_binary: analysed
            .iter()
            .filter(|s| {
                s.periodic
                    .as_ref()
                    .is_some_and(|p| p.likely_eclipsing_binary)
            })
            .count(),
        dips,
        dips_not_matching_periodic: analysed
            .iter()
            .map(|s| s.dips.iter().filter(|d| !d.matches_periodic).count())
            .sum(),
        stars_with_dips: analysed.iter().filter(|s| !s.dips.is_empty()).count(),
        quiet_stars: analysed.iter().filter(|s| s.is_quiet()).count(),
        criteria: vec![
            per_100_criterion(
                "analysed stars with a periodic signal",
                with_periodic,
                n,
                PERIODIC_MAX_PER_100,
            ),
            per_100_criterion("dips on the analysed stars", dips, n, DIPS_MAX_PER_100),
        ],
    }
}

/// The selection rule in words.
pub fn field_rule(sector: u16, n: usize) -> String {
    format!(
        "TIC ids with a 2-minute light curve (*-s_lc.fits, no fast-lc) in sector {sector}, in key \
         (= TIC) order of the paginated bucket listing {}. Rejected, in this order: tid in the \
         NASA Exoplanet Archive toi table (select tid from toi); TESSMAG of the primary header \
         missing or > {TMAG_MAX}. No filter on the engine's result: every other candidate is \
         analysed with `analyze` on the unmodified file and the parameters in `params`. A candidate whose \
         sector has too few points, or whose file fails to download or read, is recorded and \
         does not count. The run stops once {n} stars are analysed. Quiet list: the first \
         {QUIET_OUT_STARS} analysed stars, in this order, with no periodic signal and no dip.",
        sector_listing_url(sector)
    )
}

/// Comment lines shared by both CSV files: how the candidates were chosen.
fn csv_rule_lines(s: &mut String, sector: u16, n: usize, toi: (usize, usize), sum: &FieldSummary) {
    let _ = writeln!(
        s,
        "# Candidates: TIC ids with a 2-minute light curve (*-s_lc.fits, no fast-lc) in sector {sector}, in key (= TIC)"
    );
    let _ = writeln!(
        s,
        "#   order of the paginated bucket listing {};",
        sector_listing_url(sector)
    );
    let _ = writeln!(s, "# Rejected, in this order, when:");
    let _ = writeln!(
        s,
        "#   the tid is in the NASA Exoplanet Archive `toi` table (select tid from toi: {} rows, {} distinct tid);",
        toi.0, toi.1
    );
    let _ = writeln!(
        s,
        "#   TESSMAG (primary header keyword of the file) is missing or > 10."
    );
    let _ = writeln!(
        s,
        "# No filter on the engine's result: every other candidate is analysed (`analyze`, parameters of the JSON record)."
    );
    let _ = writeln!(
        s,
        "#   Too few points, or a file that fails to download or read: recorded, not counted."
    );
    let _ = writeln!(s, "# The run stops once {n} stars are analysed.");
    let r = &sum.rejected;
    let c = &sum.not_counted;
    let _ = writeln!(
        s,
        "# Examined: {}. Rejected: in TOI table {}, TESSMAG > 10 {}, no TESSMAG {}. Not counted: insufficient data {}, failed {}.",
        sum.candidates_examined,
        r.in_toi_table,
        r.tessmag_above_10,
        r.no_tessmag,
        c.insufficient_data,
        c.failed
    );
    let _ = writeln!(
        s,
        "# Analysed: {} stars, {} with a periodic signal, {} dips on {} stars, {} with neither.",
        sum.stars_analysed, sum.stars_with_periodic, sum.dips, sum.stars_with_dips, sum.quiet_stars
    );
}

fn csv_rows(s: &mut String, stars: &[&FieldStar]) {
    s.push_str("tic,sector,tmag\n");
    for st in stars {
        let _ = writeln!(
            s,
            "{},{},{}",
            st.tic,
            st.sector,
            st.tmag.unwrap_or(f64::NAN)
        );
    }
}

/// Header of a CSV file written by this command.
pub struct CsvHeader<'a> {
    pub date: &'a str,
    pub sector: u16,
    pub requested: usize,
    /// TOI table: (rows, distinct tid).
    pub toi: (usize, usize),
    /// Path of the JSON record, named in the header.
    pub record: &'a str,
}

/// The list of analysed stars, `tic,sector,tmag`, in record order.
pub fn targets_csv(h: &CsvHeader, sum: &FieldSummary, stars: &[FieldStar]) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# Unfiltered bright stars without a TOI, sector {}. Built by `naturae-transits validate field` on {} (UTC), {ALGORITHM}.",
        h.sector, h.date
    );
    csv_rule_lines(&mut s, h.sector, h.requested, h.toi, sum);
    let _ = writeln!(
        s,
        "# Rows: the analysed stars, in listing order. Per-candidate records: {}. Column tmag: TESSMAG parsed as f64.",
        h.record
    );
    let analysed: Vec<&FieldStar> = stars
        .iter()
        .filter(|s| s.status == FieldStatus::Analysed)
        .collect();
    csv_rows(&mut s, &analysed);
    s
}

/// The quiet list for `validate inject --targets`, `tic,sector,tmag`.
pub fn quiet_csv(h: &CsvHeader, sum: &FieldSummary, stars: &[FieldStar]) -> String {
    let quiet = quiet_stars(stars, QUIET_OUT_STARS);
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# Quiet stars for the injection test, sector {}. Built by `naturae-transits validate field` on {} (UTC), {ALGORITHM}.",
        h.sector, h.date
    );
    csv_rule_lines(&mut s, h.sector, h.requested, h.toi, sum);
    let _ = writeln!(
        s,
        "# Rows: the first {QUIET_OUT_STARS} analysed stars, in listing order, on which the engine reports no periodic"
    );
    let _ = writeln!(
        s,
        "#   signal and no dip ({} found). Per-candidate records: {}. The list is fixed once built.",
        quiet.len(),
        h.record
    );
    csv_rows(&mut s, &quiet);
    s
}

/// Analyses the pending candidates and fills in their outcomes.
fn analyse_pending(
    stars: &mut [FieldStar],
    pending: &mut Vec<usize>,
    dir: &Path,
    pool: &rayon::ThreadPool,
    p: &Params,
) {
    let idx: Vec<usize> = std::mem::take(pending);
    let items: Vec<(u64, String)> = idx
        .iter()
        .map(|&i| (stars[i].tic, stars[i].key.clone()))
        .collect();
    let runs = download_and_analyse(&items, dir, pool, p);
    for (i, r) in idx.into_iter().zip(runs) {
        let st = &mut stars[i];
        st.apply_run(r);
        eprintln!(
            "TIC {} s{} tmag {:.2}: {:?}{}{}",
            st.tic,
            st.sector,
            st.tmag.unwrap_or(f64::NAN),
            st.status,
            if st.periodic.is_some() {
                ", periodic signal"
            } else {
                ""
            },
            match st.dips.len() {
                0 => String::new(),
                k => format!(", {k} dips"),
            }
        );
        if let Some(e) = &st.error {
            eprintln!("  {e}");
        }
    }
}

#[derive(Debug, Serialize)]
struct FieldOutput {
    algorithm: &'static str,
    params: Params,
    date_utc: String,
    sector: u16,
    requested: usize,
    rule: String,
    toi_rows: usize,
    toi_distinct_tid: usize,
    jobs: usize,
    wall_seconds: f64,
    summary: FieldSummary,
    stars: Vec<FieldStar>,
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

/// Candidates analysed together: `batch`, but no more than the stars still
/// missing (at least 1). Only saves work: the record is cut at the quota.
pub fn batch_size(batch: usize, count: usize, stars: &[FieldStar]) -> usize {
    let done = stars
        .iter()
        .filter(|s| s.status == FieldStatus::Analysed)
        .count();
    batch.min(count.saturating_sub(done)).max(1)
}

/// Walks the listing of `sector` until `count` stars are analysed.
fn collect(
    sector: u16,
    count: usize,
    toi: &Toi,
    dir: &Path,
    pool: &rayon::ThreadPool,
    batch: usize,
    p: &Params,
) -> Result<Vec<FieldStar>> {
    let mut stars: Vec<FieldStar> = Vec::new();
    let mut pending: Vec<usize> = Vec::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut listing = Listing::new(sector);
    while nth_analysed(&stars, count).is_none() {
        let Some(key) = listing.next_key()? else {
            analyse_pending(&mut stars, &mut pending, dir, pool, p);
            break;
        };
        let tic = tic_of_key(&key).ok_or_else(|| anyhow!("no TIC id in key {key}"))?;
        if !seen.insert(tic) {
            continue;
        }
        let screened = screen(tic, toi, || read_tmag(&key, &local_path(dir, tic, &key)));
        let mut st = FieldStar::new(tic, sector, key);
        if st.apply_screen(screened) {
            pending.push(stars.len());
        }
        stars.push(st);
        if pending.len() >= batch_size(batch, count, &stars) {
            analyse_pending(&mut stars, &mut pending, dir, pool, p);
        }
    }
    truncate_at_quota(&mut stars, count);
    Ok(stars)
}

/// `validate field`.
#[allow(clippy::too_many_arguments)]
pub fn field(
    sector: u16,
    count: usize,
    dir: &Path,
    out: &Path,
    targets_out: &Path,
    quiet_out: &Path,
    jobs: Option<usize>,
    p: &Params,
) -> Result<()> {
    if count == 0 {
        anyhow::bail!("--count must be at least 1");
    }
    let start = Instant::now();
    let toi = fetch_toi()?;
    eprintln!(
        "TOI table: {} rows, {} distinct tid",
        toi.rows,
        toi.ids.len()
    );
    let jobs = jobs_or_default(jobs);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(jobs).build()?;
    let stars = collect(sector, count, &toi, dir, &pool, jobs * 2, p)?;

    let summary = summarize_field(&stars, count);
    if !summary.complete {
        eprintln!(
            "warning: the listing ended after {} analysed stars of {count}",
            summary.stars_analysed
        );
    }
    let quiet_found = quiet_stars(&stars, QUIET_OUT_STARS).len();
    if quiet_found < QUIET_OUT_STARS {
        eprintln!("warning: only {quiet_found} quiet stars of {QUIET_OUT_STARS}");
    }
    let date = today_utc();
    let record = out.display().to_string();
    let header = CsvHeader {
        date: &date,
        sector,
        requested: count,
        toi: (toi.rows, toi.ids.len()),
        record: &record,
    };
    write_text(targets_out, &targets_csv(&header, &summary, &stars))?;
    write_text(quiet_out, &quiet_csv(&header, &summary, &stars))?;

    println!(
        "{ALGORITHM}, sector {sector}: examined {}, analysed {}, rejected {:?}, not counted {:?}",
        summary.candidates_examined, summary.stars_analysed, summary.rejected, summary.not_counted
    );
    println!(
        "periodic signals {} ({} likely binaries); dips {} on {} stars ({} not matching a periodic signal); quiet {}",
        summary.stars_with_periodic,
        summary.stars_with_periodic_likely_binary,
        summary.dips,
        summary.stars_with_dips,
        summary.dips_not_matching_periodic,
        summary.quiet_stars
    );
    for c in &summary.criteria {
        let verdict = if c.pass { "PASS" } else { "MISSED" };
        println!(
            "{}: {} of {} (need {}) {verdict}",
            c.name, c.numerator, c.denominator, c.threshold
        );
    }
    let output = FieldOutput {
        algorithm: ALGORITHM,
        params: p.clone(),
        date_utc: date,
        sector,
        requested: count,
        rule: field_rule(sector, count),
        toi_rows: toi.rows,
        toi_distinct_tid: toi.ids.len(),
        jobs,
        wall_seconds: start.elapsed().as_secs_f64(),
        summary,
        stars,
    };
    write_output(out, &output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::quiet::parse_quiet;
    use transit_core::PeriodicSignal;

    fn signal(flags: Vec<transit_core::Flag>) -> PeriodicSignal {
        PeriodicSignal {
            sector: 14,
            period_days: 2.0,
            t0_btjd: 1690.0,
            duration_days: 0.1,
            depth: 0.001,
            depth_err: 0.0001,
            snr: 10.0,
            snr_white: 12.0,
            noise_factor: 1.2,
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
            flags,
        }
    }

    fn dip(matches_periodic: bool) -> SingleDip {
        SingleDip {
            sector: 14,
            t0_btjd: 1690.0,
            duration_days: 0.1,
            depth: 0.001,
            depth_err: 0.0001,
            snr: 9.0,
            snr_white: 9.0,
            noise_factor: 1.0,
            n_points: 70,
            shape_ratio: 1.0,
            near_gap: false,
            matches_periodic,
        }
    }

    fn run(status: SectorStatus, periodic: bool, dips: &[bool]) -> Result<CleanRun, String> {
        Ok(CleanRun {
            status,
            n_points: 15000,
            periodic: periodic.then(|| signal(vec![])),
            dips: dips.iter().map(|&m| dip(m)).collect(),
            seconds: 1.0,
        })
    }

    /// An analysed star: (periodic, dips' matches_periodic).
    fn analysed(tic: u64, periodic: bool, dips: &[bool]) -> FieldStar {
        let mut s = FieldStar::new(tic, 14, format!("k{tic}"));
        assert!(s.apply_screen(Screen::Pass(9.5)));
        s.apply_run(run(SectorStatus::Analysed, periodic, dips));
        s
    }

    fn rejected(tic: u64, screen: Screen) -> FieldStar {
        let mut s = FieldStar::new(tic, 14, format!("k{tic}"));
        assert!(!s.apply_screen(screen));
        s
    }

    fn not_counted(tic: u64, r: Result<CleanRun, String>) -> FieldStar {
        let mut s = FieldStar::new(tic, 14, format!("k{tic}"));
        assert!(s.apply_screen(Screen::Pass(8.0)));
        s.apply_run(r);
        s
    }

    #[test]
    fn screening_and_runs_set_the_status() {
        assert_eq!(rejected(1, Screen::HasToi).status, FieldStatus::HasToi);
        let faint = rejected(2, Screen::Faint(11.5));
        assert_eq!((faint.status, faint.tmag), (FieldStatus::Faint, Some(11.5)));
        assert_eq!(
            rejected(3, Screen::NoMagnitude).status,
            FieldStatus::NoMagnitude
        );
        let h = rejected(4, Screen::HeaderError("timeout".into()));
        assert_eq!(h.status, FieldStatus::Failed);
        assert_eq!(h.error.as_deref(), Some("timeout"));

        let a = analysed(5, true, &[true, false]);
        assert_eq!(a.status, FieldStatus::Analysed);
        assert_eq!(a.tmag, Some(9.5));
        assert_eq!(a.n_points, Some(15000));
        assert_eq!(a.dips.len(), 2);
        assert!(!a.is_quiet());
        assert!(analysed(6, false, &[]).is_quiet());
        assert!(!analysed(7, false, &[false]).is_quiet());

        let i = not_counted(8, run(SectorStatus::InsufficientData, false, &[]));
        assert_eq!(i.status, FieldStatus::InsufficientData);
        assert!(!i.is_quiet());
        let f = not_counted(9, Err("download failed".into()));
        assert_eq!(f.status, FieldStatus::Failed);
        assert_eq!(f.error.as_deref(), Some("download failed"));
    }

    #[test]
    fn signal_keeps_the_binary_verdict() {
        let mut s = FieldStar::new(1, 14, "k".into());
        s.apply_screen(Screen::Pass(9.0));
        s.apply_run(Ok(CleanRun {
            status: SectorStatus::Analysed,
            n_points: 100,
            periodic: Some(signal(vec![transit_core::Flag::SecondaryEclipse])),
            dips: vec![],
            seconds: 0.0,
        }));
        let p = s.periodic.unwrap();
        assert!(p.likely_eclipsing_binary);
        assert_eq!(p.signal.snr_white, 12.0);
    }

    fn mixed() -> Vec<FieldStar> {
        vec![
            rejected(1, Screen::HasToi),
            analysed(2, false, &[]),
            rejected(3, Screen::Faint(10.5)),
            not_counted(4, Err("x".into())),
            analysed(5, true, &[true, false]),
            not_counted(6, run(SectorStatus::InsufficientData, false, &[])),
            analysed(7, false, &[false]),
            rejected(8, Screen::NoMagnitude),
            analysed(9, false, &[]),
            rejected(10, Screen::HasToi),
        ]
    }

    #[test]
    fn quota_counts_analysed_stars_only() {
        let s = mixed();
        assert_eq!(nth_analysed(&s, 1), Some(1));
        assert_eq!(nth_analysed(&s, 2), Some(4));
        assert_eq!(nth_analysed(&s, 4), Some(8));
        assert_eq!(nth_analysed(&s, 5), None);
        assert_eq!(nth_analysed(&s, 0), None);
        let mut t = mixed();
        truncate_at_quota(&mut t, 3);
        assert_eq!(t.len(), 7);
        assert_eq!(t.last().map(|x| x.tic), Some(7));
        // Fewer analysed than asked: the record is kept whole.
        let mut t = mixed();
        truncate_at_quota(&mut t, 10);
        assert_eq!(t.len(), 10);
    }

    #[test]
    fn batches_shrink_near_the_quota() {
        let s = mixed();
        assert_eq!(batch_size(8, 100, &s), 8);
        assert_eq!(batch_size(8, 6, &s), 2);
        assert_eq!(batch_size(8, 4, &s), 1);
        assert_eq!(batch_size(0, 100, &s), 1);
        assert_eq!(batch_size(8, 3, &[]), 3);
    }

    #[test]
    fn quiet_stars_in_order() {
        let s = mixed();
        let q: Vec<u64> = quiet_stars(&s, 20).iter().map(|x| x.tic).collect();
        assert_eq!(q, vec![2, 9]);
        let q: Vec<u64> = quiet_stars(&s, 1).iter().map(|x| x.tic).collect();
        assert_eq!(q, vec![2]);
    }

    #[test]
    fn summary_counts() {
        let s = summarize_field(&mixed(), 4);
        assert!(s.complete);
        assert_eq!(s.candidates_examined, 10);
        assert_eq!(
            s.rejected,
            Rejections {
                in_toi_table: 2,
                tessmag_above_10: 1,
                no_tessmag: 1
            }
        );
        assert_eq!(
            s.not_counted,
            NotCounted {
                insufficient_data: 1,
                failed: 1
            }
        );
        assert_eq!(s.stars_analysed, 4);
        assert_eq!(s.stars_with_periodic, 1);
        assert_eq!(s.stars_with_periodic_likely_binary, 0);
        assert_eq!(s.dips, 3);
        assert_eq!(s.dips_not_matching_periodic, 2);
        assert_eq!(s.stars_with_dips, 2);
        assert_eq!(s.quiet_stars, 2);
        // 1 periodic in 4: 25 per 100, above 15. 3 dips in 4: 75 per 100.
        assert_eq!((s.criteria[0].numerator, s.criteria[0].denominator), (1, 4));
        assert!(!s.criteria[0].pass);
        assert_eq!((s.criteria[1].numerator, s.criteria[1].denominator), (3, 4));
        assert!(!s.criteria[1].pass);
        assert!(!summarize_field(&mixed(), 5).complete);
    }

    #[test]
    fn per_100_thresholds_are_inclusive() {
        let p = |k: usize, n: usize| per_100_criterion("x", k, n, PERIODIC_MAX_PER_100).pass;
        assert!(p(15, 100));
        assert!(!p(16, 100));
        assert!(p(0, 100));
        assert!(p(3, 20));
        assert!(!p(4, 20));
        assert!(!p(0, 0));
        let d = |k: usize, n: usize| per_100_criterion("x", k, n, DIPS_MAX_PER_100).pass;
        assert!(d(50, 100));
        assert!(!d(51, 100));
        assert!(d(49, 99));
        assert!(!d(50, 99));
        // Run-level: 15 periodic and 50 dips in 100 stars pass.
        let mut stars: Vec<FieldStar> = (0..100)
            .map(|i| analysed(i, i < 15, if i < 50 { &[false] } else { &[] }))
            .collect();
        let s = summarize_field(&stars, 100);
        assert!(s.criteria.iter().all(|c| c.pass), "{:?}", s.criteria);
        stars[99] = analysed(99, true, &[false]);
        let s = summarize_field(&stars, 100);
        assert!(s.criteria.iter().all(|c| !c.pass), "{:?}", s.criteria);
    }

    fn header() -> CsvHeader<'static> {
        CsvHeader {
            date: "2026-12-09",
            sector: 14,
            requested: 100,
            toi: (8175, 7835),
            record: "validation/results/field-s14.json",
        }
    }

    #[test]
    fn csv_files_round_trip_through_the_inject_parser() {
        let stars = mixed();
        let sum = summarize_field(&stars, 4);
        let t = targets_csv(&header(), &sum, &stars);
        assert!(t.lines().take_while(|l| l.starts_with('#')).count() >= 10);
        assert!(t.contains("sector 14"));
        assert!(t.contains("prefix=tess/public/tid/s0014/"));
        assert!(t.contains("validation/results/field-s14.json"));
        let rows = parse_quiet(&t).unwrap();
        let tics: Vec<u64> = rows.iter().map(|r| r.tic).collect();
        assert_eq!(tics, vec![2, 5, 7, 9]);
        assert!(rows.iter().all(|r| r.sector == 14 && r.tmag == 9.5));

        let q = quiet_csv(&header(), &sum, &stars);
        assert!(q.contains("(2 found)"));
        let rows = parse_quiet(&q).unwrap();
        let tics: Vec<u64> = rows.iter().map(|r| r.tic).collect();
        assert_eq!(tics, vec![2, 9]);
        assert_eq!(rows[0].sector, 14);
    }

    #[test]
    fn quiet_list_stops_at_twenty() {
        let stars: Vec<FieldStar> = (0..30).map(|i| analysed(100 + i, false, &[])).collect();
        let sum = summarize_field(&stars, 30);
        let rows = parse_quiet(&quiet_csv(&header(), &sum, &stars)).unwrap();
        assert_eq!(rows.len(), QUIET_OUT_STARS);
        assert_eq!(rows[19].tic, 119);
    }

    #[test]
    fn rule_names_sector_and_count() {
        let r = field_rule(14, 100);
        assert!(r.contains("sector 14"), "{r}");
        assert!(r.contains("stops once 100 stars are analysed"), "{r}");
        assert!(
            r.contains("TESSMAG of the primary header missing or > 10"),
            "{r}"
        );
        assert!(r.contains("No filter on the engine's result"), "{r}");
    }

    #[test]
    fn record_serialises_status_names() {
        let s = analysed(5, true, &[false]);
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"status\":\"analysed\""), "{json}");
        assert!(json.contains("\"likely_eclipsing_binary\":false"), "{json}");
        assert!(json.contains("\"period_days\":2.0"), "{json}");
        let json = serde_json::to_string(&rejected(1, Screen::HasToi)).unwrap();
        assert!(json.contains("\"status\":\"has_toi\""), "{json}");
    }
}
