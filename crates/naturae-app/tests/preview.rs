//! The light curve on screen and what the report adds to it (plan, Task 6):
//! the preview is the engine's own cleaning of the downloaded bytes, the
//! marks and the fold come only from a finished report, and the screen
//! says plainly when there is no curve.

use std::sync::Arc;
use std::time::Instant;

use naturae_app::fixtures::{self, Recording};
use naturae_app::model::{Curves, Model};
use naturae_app::preview::{self, SectorCurve};
use naturae_app::report_view::{self, Strongest};
use naturae_app::text;
use naturae_client::events::Event;
use naturae_client::record::Recorded;
use time::{Duration, OffsetDateTime, UtcOffset};
use transit_core::bls::period_grid;
use transit_core::{Flag, Params, PeriodicSignal, Report};

fn pi_men() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../transit-core/tests/fixtures/pimen_s0001_lc.fits"
    ))
    .unwrap()
}

fn recording() -> Recording {
    Recording::repository().unwrap()
}

/// The reports of the recorded run, in order.
fn reports(rec: &Recording) -> Vec<Report> {
    rec.records
        .iter()
        .filter_map(|r| match &r.event {
            Recorded::Analysed { report, .. } => serde_json::from_str(report).ok(),
            _ => None,
        })
        .collect()
}

#[test]
fn preview_counts_equal_the_report() {
    let preview = preview::preview_of(&pi_men()).unwrap().unwrap();
    let report = &reports(&recording())[0];
    let sector = &report.sectors[0];
    assert_eq!(preview.sector, sector.sector);
    assert_eq!(preview.n_points, sector.n_points);
    assert!((preview.span_days - sector.baseline_days).abs() < 1e-9);
    assert_eq!(preview.points.len(), preview.n_points);
    // 360 bins, less the empty ones of the mid-sector gap.
    assert!(preview.bins.len() > 300 && preview.bins.len() < preview::BINS);
}

#[test]
fn every_recorded_file_is_found_again_by_its_digest() {
    let rec = recording();
    let mut found = 0;
    for r in &rec.records {
        if let Recorded::Downloaded { files, .. } = &r.event {
            for f in files {
                let bytes = fixtures::known_curve(&f.sha256)
                    .unwrap_or_else(|| panic!("no bytes for sector {}", f.sector));
                assert_eq!(bytes.len() as u64, f.bytes);
                found += 1;
            }
        }
    }
    assert_eq!(found, 3);
}

#[test]
fn the_quiet_stars_read_as_their_reports_say() {
    let rec = recording();
    for (report, n) in reports(&rec)[1..].iter().zip([31u64, 32]) {
        let bytes = fixtures::quiet_star(990_000_000 + n, (n % 20) as u16 + 3, 1000 + n);
        let p = preview::preview_of(&bytes).unwrap().unwrap();
        assert_eq!(p.n_points, report.sectors[0].n_points);
        assert_eq!(p.sector, report.sectors[0].sector);
    }
}

fn at(rec: &Recording, n: usize) -> OffsetDateTime {
    rec.records[n].at
}

#[test]
fn no_marks_before_the_report() {
    let rec = recording();
    let events = rec.events();
    let mut model = Model::new(at(&rec, 0), UtcOffset::UTC, false);
    // Up to the first download only.
    let upto = events
        .iter()
        .position(|(_, e)| matches!(e, Event::Downloaded { .. }))
        .unwrap();
    fixtures::replay(&mut model, &events[..=upto]);
    // The curve is read and held with the star in hand...
    assert!(matches!(model.strip().unwrap().curves, Curves::Ready(_)));
    // ...but nothing is on screen to mark: no finished star.
    assert!(model.shown().is_none());
    assert!(model.next.is_none());
    assert_eq!(model.sector_shown(), None);
}

#[test]
fn marks_follow_the_report_of_the_sector_shown() {
    let rec = recording();
    let model = fixtures::model("signals", &rec).unwrap();
    let star = model.shown().unwrap();
    let Curves::Ready(curves) = &star.curves else {
        panic!("{:?}", star.curves)
    };
    let report = star.report.as_ref().unwrap();
    let p = curves.ready(1).unwrap();
    let marks = report_view::marks(report, p);
    let pattern = marks.pattern.unwrap();
    assert!((pattern.period_days - 6.2698).abs() < 1e-3);
    assert_eq!(pattern.days.len(), 5);
    // Each mark sits on a dip the report found (all four single dips of
    // pi Men are on the pattern, so they get no mark of their own).
    for dip in &report.dips {
        let day = dip.t0_btjd - p.t0;
        assert!(pattern.days.iter().any(|d| (d - day).abs() < 0.1), "{day}");
    }
    assert!(marks.single.is_empty());
}

#[test]
fn marks_only_for_the_sector_shown() {
    let rec = recording();
    let mut model = fixtures::model("sectors", &rec).unwrap();
    let star = model.shown().unwrap().clone();
    let Curves::Ready(curves) = &star.curves else {
        panic!("{:?}", star.curves)
    };
    assert_eq!(curves.sector_list(), vec![1, 14]);
    let report = star.report.as_ref().unwrap();
    // Opens on the sector of the strongest signal.
    assert_eq!(model.sector_shown(), Some(1));
    let quiet = curves.ready(14).unwrap();
    let marks = report_view::marks(report, quiet);
    assert_eq!(marks, report_view::Marks::default());
    // The person may switch; a sector the star does not have is ignored.
    model.show_sector(14);
    assert_eq!(model.sector_shown(), Some(14));
    model.show_sector(99);
    assert_eq!(model.sector_shown(), Some(1));
}

#[test]
fn a_new_star_opens_on_its_own_sector() {
    let rec = recording();
    let mut model = fixtures::model("signals", &rec).unwrap();
    model.show_sector(1);
    let events = rec.events();
    let whole = &events[..events.len() - 1];
    fixtures::replay(&mut model, whole);
    let end = model.now + Duration::minutes(5);
    model.tick(end);
    assert_eq!(model.shown().unwrap().tic, 990000032);
    assert_eq!(model.sector, None);
    assert_eq!(model.sector_shown(), Some(15));
}

#[test]
fn a_resumed_star_has_no_curve_and_says_so() {
    let rec = recording();
    let model = fixtures::model("resumed", &rec).unwrap();
    let star = model.shown().unwrap();
    assert!(star.resumed);
    assert_eq!(star.curves, Curves::Resumed);
    assert!(star.report.is_some());
    assert!(text::chart::RESUMED.contains("earlier run"));
}

fn signal(sector: u16, snr: f64, period: f64) -> PeriodicSignal {
    let mut report = reports(&recording()).remove(0);
    let mut s = report.periodic.remove(0);
    s.sector = sector;
    s.snr = snr;
    s.period_days = period;
    s
}

#[test]
fn strongest_is_highest_snr() {
    let mut report = reports(&recording()).remove(0);
    report.periodic = vec![
        signal(1, 9.0, 2.0),
        signal(2, 30.0, 5.0),
        signal(3, 12.0, 7.0),
    ];
    let s = Strongest::from_report(&report).unwrap();
    assert_eq!((s.sector, s.period_days), (2, 5.0));
    report.periodic.clear();
    assert!(Strongest::from_report(&report).is_none());
}

#[test]
fn no_periodic_says_so_with_dip_and_variable_counts() {
    assert_eq!(text::no_signal_detail(0, None), None);
    assert_eq!(
        text::no_signal_detail(2, None).as_deref(),
        Some("2 single dips")
    );
    assert_eq!(
        text::no_signal_detail(1, Some(3.12)).as_deref(),
        Some("1 single dip; its brightness varies by itself (every 3.1 days)")
    );
    assert_eq!(
        text::no_signal_detail(0, Some(3.12)).as_deref(),
        Some("its brightness varies by itself (every 3.1 days)")
    );
}

#[test]
fn flags_are_said_in_words_in_order() {
    let words = report_view::describe_flags(&[Flag::NearGaps, Flag::OddEvenMismatch]);
    assert_eq!(words[0], text::flag(Flag::NearGaps));
    assert_eq!(words[1], text::flag(Flag::OddEvenMismatch));
}

#[test]
fn grid_line_matches_bls_period_grid_or_shows_range_only() {
    let p = preview::preview_of(&pi_men()).unwrap().unwrap();
    let grid = period_grid(p.span_days, &Params::default());
    let (lo, hi) = report_view::period_range([&p]).unwrap();
    assert_eq!(lo, grid[0]);
    assert_eq!(hi, *grid.last().unwrap());
    // The engine runs the grid once per box duration and per noise model,
    // so the line gives the range, never a count of trials.
    let line = text::trying_periods(lo, hi);
    assert_eq!(line, "trying periods from 0.5 to 13.9 days");
    assert!(!line.contains(&grid.len().to_string()));
    assert_eq!(report_view::period_range([]), None);
}

#[test]
fn the_fold_of_pi_men_dips_at_its_depth() {
    let p = preview::preview_of(&pi_men()).unwrap().unwrap();
    let report = &reports(&recording())[0];
    let s = Strongest::from_report(report).unwrap();
    let half = preview::fold_half_hours(s.duration_days);
    let folded = preview::fold(&p, s.period_days, s.t0_btjd, half);
    assert_eq!(folded.len(), preview::FOLD_BINS);
    let centre: Vec<f32> = folded
        .iter()
        .filter(|(h, _)| f64::from(h.abs()) < s.duration_days * 24.0 / 4.0)
        .map(|b| b.1)
        .collect();
    let outside: Vec<f32> = folded
        .iter()
        .filter(|(h, _)| f64::from(h.abs()) > s.duration_days * 24.0)
        .map(|b| b.1)
        .collect();
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let depth = -(s.depth * 1e6) as f32;
    // In the middle: near the report's depth; away from it: near zero.
    assert!(
        (mean(&centre) - depth).abs() < 0.35 * depth.abs(),
        "{}",
        mean(&centre)
    );
    assert!(
        mean(&outside).abs() < 0.2 * depth.abs(),
        "{}",
        mean(&outside)
    );
}

#[test]
fn each_file_is_read_on_its_own() {
    let bytes = fixtures::quiet_star(990_000_099, 5, 7);
    let full = preview::preview_of(&bytes).unwrap().unwrap();
    assert!(full.n_points > 500);
    let curves = preview::star_curves(&[(5, Arc::from(&b"SIMPLE"[..])), (6, Arc::from(bytes))]);
    assert!(matches!(curves.sectors[0].1, SectorCurve::Unreadable(_)));
    assert!(matches!(curves.sectors[1].1, SectorCurve::Ready(_)));
}

/// How long reading and binning one sector takes (run with `--release
/// --ignored --nocapture`); the window does it on a thread of its own.
#[test]
#[ignore]
fn reading_and_binning_time() {
    let bytes: Arc<[u8]> = Arc::from(pi_men());
    let files = vec![(1u16, Arc::clone(&bytes))];
    let _ = preview::star_curves(&files);
    let runs = 20;
    let start = Instant::now();
    for _ in 0..runs {
        let _ = preview::star_curves(&files);
    }
    let each = start.elapsed() / runs;
    let p = preview::preview_of(&bytes).unwrap().unwrap();
    let report = &reports(&recording())[0];
    let s = Strongest::from_report(report).unwrap();
    let start = Instant::now();
    for _ in 0..runs {
        let _ = preview::fold(&p, s.period_days, s.t0_btjd, 9.0);
    }
    let fold = start.elapsed() / runs;
    println!("read, clean and bin one sector: {each:?}; fold: {fold:?}");
}
