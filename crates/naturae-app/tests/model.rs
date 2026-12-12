//! The model, fed with the events of a real run (recorded by the
//! end-to-end scenario `e2e_library_drives_the_loop`) and with the states
//! a run of three stars does not reach. Each test checks one element of
//! the plan's "Honest content" table: what is shown, and what is shown
//! when its source has nothing.

use std::sync::Arc;
use std::time::Duration as StdDuration;

use naturae_app::fixtures::{self, Recording};
use naturae_app::model::{Count, HOLD, Link, Model, Source, Status, Step};
use naturae_app::text;
use naturae_client::events::{Event, LoopError, WaitReason};
use naturae_client::work::Summary;
use time::{Duration, OffsetDateTime, UtcOffset};
use transit_protocol::{CampaignProgress, MeResponse};
use uuid::Uuid;

fn recording() -> Recording {
    Recording::repository().expect("the recorded run")
}

fn fresh(events: &[(OffsetDateTime, Event)]) -> Model {
    Model::new(events[0].0, UtcOffset::UTC, false)
}

/// Replays everything but the run's last event (`--no-wait`'s ending).
fn worked(rec: &Recording) -> (Model, OffsetDateTime) {
    let events = rec.events();
    let whole = &events[..events.len() - 1];
    let mut model = fresh(&events);
    fixtures::replay(&mut model, whole);
    let end = whole.last().unwrap().0;
    (model, end)
}

#[test]
fn three_stars_replayed_event_by_event() {
    let rec = recording();
    let events = rec.events();
    let mut model = fresh(&events);
    let mut finished: Vec<u64> = Vec::new();
    let mut sent = 0;
    for (at, event) in &events {
        model.apply(event, *at);
        match event {
            Event::Recovered { .. } => assert_eq!(model.status, Status::Working),
            Event::Claimed { tic, .. } | Event::Downloading { tic, .. } => {
                let star = model.strip().expect("a star in hand");
                assert_eq!((star.tic, star.step), (*tic, Step::Download));
                assert!(!star.sectors.is_empty());
                assert_eq!(model.status, Status::Working);
            }
            Event::Downloaded { tic, .. } | Event::Searching { tic, .. } => {
                let star = model.strip().expect("a star in hand");
                assert_eq!((star.tic, star.step), (*tic, Step::Search));
                assert!(!star.resumed, "downloaded in this run");
                if let Event::Downloaded { bytes, .. } = event {
                    assert_eq!(star.bytes, Some(*bytes));
                }
            }
            Event::Analysed { tic, .. } => {
                finished.push(*tic);
                assert_eq!(model.strip().map(|s| s.step), Some(Step::Send));
            }
            Event::Sent { .. } => {
                sent += 1;
                assert!(model.strip().is_none(), "nothing left in hand");
                assert_eq!(
                    model.today(),
                    Count::Known {
                        value: sent,
                        source: Source::ThisComputer
                    }
                );
            }
            Event::NoStar { ending: true, .. } => {
                assert_eq!(model.status, Status::Working, "--no-wait just ends")
            }
            other => panic!("not in a run of three stars: {other:?}"),
        }
        // The heading is a finished star, never one only in hand (D3).
        match model.shown() {
            Some(star) => assert!(finished.contains(&star.tic)),
            None => assert!(finished.is_empty()),
        }
    }
    assert_eq!(finished.len(), 3);
    // The second report came seconds after the first: the first stays.
    assert_eq!(model.shown().unwrap().tic, finished[0]);
    // After the hold, the last finished star is shown.
    let end = events.last().unwrap().0;
    model.tick(end + HOLD);
    assert_eq!(model.shown().unwrap().tic, finished[2]);
    assert!(model.shown().unwrap().sent);
    assert_eq!(model.analysed_here, 3);
    // The first star is pi Mensae: its report has signals, read for display.
    let rec = recording();
    let events = rec.events();
    let mut first = fresh(&events);
    for (at, event) in &events {
        first.apply(event, *at);
        if let Event::Analysed { .. } = event {
            break;
        }
    }
    let star = first.shown().unwrap();
    assert_eq!(star.tic, 261136679);
    let report = star.report.as_ref().expect("the report reads");
    assert!(!report.periodic.is_empty());
    let strongest = naturae_app::report_view::Strongest::from_report(report).unwrap();
    assert!(report.periodic.iter().all(|s| s.snr <= strongest.snr));
}

#[test]
fn nothing_is_shown_before_a_report() {
    let rec = recording();
    let events = rec.events();
    let mut model = fresh(&events);
    for (at, event) in &events {
        if let Event::Analysed { .. } = event {
            break;
        }
        model.apply(event, *at);
    }
    assert!(model.shown().is_none());
    assert_eq!(model.strip().unwrap().step, Step::Search);
    assert_eq!(text::searched_ago(&model), "Now");
    // No invented numbers: nothing sent, nothing known of the account.
    assert_eq!(
        model.today(),
        Count::Known {
            value: 0,
            source: Source::ThisComputer
        }
    );
    assert_eq!(model.agreement(), Count::Unknown);
}

#[test]
fn waiting_for_a_star_keeps_the_last_star() {
    let rec = recording();
    let (mut model, end) = worked(&rec);
    model.tick(end + HOLD);
    let last = model.shown().unwrap().tic;
    model.apply(
        &Event::NoStar {
            retry_in: StdDuration::from_secs(900),
            ending: false,
        },
        end + HOLD,
    );
    assert_eq!(
        model.status,
        Status::WaitingForStar {
            next: end + HOLD + Duration::seconds(900)
        }
    );
    assert_eq!(model.shown().unwrap().tic, last);
    assert!(model.strip().is_none());
    assert!(model.status.is_running(), "a normal state, not an error");
    assert_eq!(text::action(&model.status), Some("Pause"));
    let line = text::status_line(&model);
    assert!(
        line.starts_with("No star for this computer right now. Asking again at "),
        "{line}"
    );
}

fn ended(error: LoopError) -> Model {
    let rec = recording();
    let (mut model, _) = worked(&rec);
    model.loop_ended(&Err(Arc::new(error)));
    model
}

#[test]
fn update_required_is_a_state() {
    let model = ended(LoopError::UpdateRequired(
        "This server needs engine transit-core 9.9.9; this program has transit-core 0.5.0. \
         Update naturae-transits."
            .into(),
    ));
    assert!(matches!(model.status, Status::UpdateNeeded(_)));
    assert_eq!(text::pill(&model.status), "Update needed");
    // The app's own words, not the command line's.
    let line = text::status_line(&model);
    assert!(line.contains("needs a newer version"), "{line}");
    assert!(!line.contains("naturae-transits"), "{line}");
    let detail = text::status_detail(&model).unwrap();
    assert!(detail.contains(transit_core::ALGORITHM), "{detail}");
    assert!(!detail.contains("naturae-transits"), "{detail}");
    // The last star stays.
    assert!(model.shown().is_some());
}

#[test]
fn disconnected_is_a_state() {
    let model = ended(LoopError::Disconnected);
    assert_eq!(model.status, Status::Disconnected);
    assert_eq!(model.link, Link::Disconnected);
    assert_eq!(
        text::status_line(&model),
        "This computer is no longer connected to your account."
    );
}

#[test]
fn busy_is_a_state() {
    let model = ended(LoopError::Busy);
    assert_eq!(model.status, Status::Busy);
    assert_eq!(text::action(&model.status), Some("Try again"));
    assert!(text::status_line(&model).contains("command-line program"));
}

#[test]
fn an_error_keeps_its_text() {
    let model = ended(LoopError::Other(anyhow::anyhow!("disk full")));
    assert_eq!(model.status, Status::Error("disk full".into()));
    assert_eq!(text::status_detail(&model).as_deref(), Some("disk full"));
}

#[test]
fn pause_waits_for_the_star_in_hand() {
    let rec = recording();
    let events = rec.events();
    let mut model = fresh(&events);
    // Up to the first search.
    for (at, event) in &events {
        model.apply(event, *at);
        if let Event::Searching { .. } = event {
            break;
        }
    }
    model.pause_asked();
    assert_eq!(model.status, Status::Pausing);
    let at = model.now;
    model.apply(
        &Event::Stopping {
            after_current: true,
        },
        at,
    );
    assert_eq!(model.status, Status::Pausing);
    // Events of the star in hand do not turn it back to "working".
    model.apply(
        &Event::Waiting {
            why: WaitReason::Unknown,
            seconds: 30,
        },
        at,
    );
    assert_eq!(model.status, Status::Pausing);
    assert_eq!(text::action(&model.status), None);
    model.loop_ended(&Ok(Summary::default()));
    assert_eq!(model.status, Status::Paused);
    assert_eq!(text::action(&model.status), Some("Resume"));
    assert!(model.strip().is_none());
}

#[test]
fn a_star_picked_up_from_an_earlier_run_says_so() {
    let at = OffsetDateTime::UNIX_EPOCH;
    let mut model = Model::new(at, UtcOffset::UTC, false);
    let id = Uuid::from_u128(7);
    model.apply(
        &Event::Recovered {
            held: 1,
            waiting: 0,
            lost_claim: false,
        },
        at,
    );
    model.apply(
        &Event::Searching {
            id,
            tic: 42,
            attempt: 2,
        },
        at,
    );
    let star = model.strip().unwrap();
    assert!(star.resumed, "no download, so no light curve in the app");
    assert_eq!(star.bytes, None);
}

#[test]
fn a_slow_down_from_the_site_says_so() {
    let at = OffsetDateTime::UNIX_EPOCH;
    let mut model = Model::new(at, UtcOffset::UTC, false);
    model.apply(
        &Event::Waiting {
            why: WaitReason::RateLimited,
            seconds: 600,
        },
        at,
    );
    let next = at + time::Duration::seconds(600);
    assert_eq!(model.status, Status::SlowedDown { next });
    assert!(model.status.is_running());
    let line = text::status_line(&model);
    assert!(line.contains("slow down"), "{line}");
    assert!(line.contains("00:10"), "{line}");
    assert!(!line.contains("Could not go on"), "{line}");
    let detail = text::status_detail(&model).unwrap();
    assert!(detail.contains("stars an hour"), "{detail}");
    // Other waits keep the general sentence.
    model.apply(
        &Event::Waiting {
            why: WaitReason::Server(503),
            seconds: 30,
        },
        at,
    );
    assert_eq!(
        model.status,
        Status::Held {
            next: at + time::Duration::seconds(30)
        }
    );
    assert!(text::status_line(&model).contains("Could not go on"));
}

#[test]
fn all_time_falls_back_to_this_computer_when_offline() {
    let rec = recording();
    let (mut model, end) = worked(&rec);
    model.me_arrived(rec.me.clone());
    let all = model.all_time();
    assert_eq!(
        all,
        Count::Known {
            value: rec.me.stars_analysed,
            source: Source::Account
        }
    );
    let account = text::count_caption(all, "your account", "this computer");
    model.apply(
        &Event::Waiting {
            why: WaitReason::Network,
            seconds: 60,
        },
        end,
    );
    assert_eq!(model.link, Link::Offline);
    let all = model.all_time();
    assert_eq!(
        all,
        Count::Known {
            value: 3,
            source: Source::ThisComputer
        }
    );
    let here = text::count_caption(all, "your account", "this computer");
    assert_ne!(account, here);
}

#[test]
fn agreement_is_dash_without_comparisons() {
    let rec = recording();
    let (mut model, _) = worked(&rec);
    assert_eq!(model.agreement(), Count::Unknown, "no answer from the site");
    let mut me = rec.me.clone();
    me.results_agreed = 0;
    me.results_outvoted = 0;
    model.me_arrived(me.clone());
    assert_eq!(model.agreement(), Count::Unknown, "nothing compared");
    me.results_agreed = 3;
    me.results_outvoted = 1;
    model.me_arrived(me);
    assert_eq!(
        model.agreement(),
        Count::Known {
            value: 75,
            source: Source::Account
        }
    );
}

#[test]
fn the_campaign_comes_from_the_task_then_the_site() {
    let rec = recording();
    let (mut model, _) = worked(&rec);
    let (name, progress) = model.campaign().unwrap();
    assert_eq!((name.as_str(), progress), ("e2e-library", None));
    model.me_arrived(rec.me.clone());
    let (_, progress) = model.campaign().unwrap();
    assert_eq!(progress.unwrap().title, "Known planets, end-to-end test");
    // Before any task: the first campaign the site lists, or none.
    let mut empty = Model::new(OffsetDateTime::UNIX_EPOCH, UtcOffset::UTC, false);
    assert!(empty.campaign().is_none());
    assert_eq!(empty.experimental(), None, "not known before the site says");
    assert_eq!(text::not_a_planet(None), "A signal is not a planet.");
    empty.me_arrived(rec.me.clone());
    assert_eq!(empty.campaign().unwrap().0, "e2e-library");
}

#[test]
fn after_a_restart_the_campaign_with_work_left_is_shown() {
    let rec = recording();
    let mut me = rec.me.clone();
    let mut done = me.campaigns[0].clone();
    done.name = "first-test".into();
    done.title = "Test: known planets".into();
    done.done = done.tasks;
    let mut open = me.campaigns[0].clone();
    open.name = "second-test".into();
    open.done = 0;
    open.tasks = 100;
    me.campaigns = vec![done.clone(), open];
    let mut model = Model::new(OffsetDateTime::UNIX_EPOCH, UtcOffset::UTC, false);
    model.me_arrived(me.clone());
    assert_eq!(model.campaign().unwrap().0, "second-test");
    // Every campaign finished: the last one the site lists.
    me.campaigns = vec![
        done.clone(),
        CampaignProgress {
            name: "also-done".into(),
            ..done
        },
    ];
    let mut model = Model::new(OffsetDateTime::UNIX_EPOCH, UtcOffset::UTC, false);
    model.me_arrived(me);
    assert_eq!(model.campaign().unwrap().0, "also-done");
}

#[test]
fn today_starts_again_at_midnight() {
    let rec = recording();
    let (mut model, end) = worked(&rec);
    assert_eq!(model.sent_today, 3);
    let midnight = (end + Duration::days(1)).replace_time(time::Time::MIDNIGHT);
    model.tick(midnight);
    assert_eq!(model.sent_today, 0);
}

#[test]
fn every_screenshot_state_builds_and_says_what_a_signal_is() {
    let rec = recording();
    for (name, _) in fixtures::STATES {
        let model = fixtures::model(name, &rec).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            text::not_a_planet(model.experimental()).contains("A signal is not a planet"),
            "{name}"
        );
        // Every status has a word, never a colour alone.
        assert!(!text::pill(&model.status).is_empty(), "{name}");
    }
    assert!(fixtures::model("nonsense", &rec).is_err());
}

#[test]
fn all_time_adds_what_was_sent_since_the_site_answered() {
    let rec = recording();
    let events = rec.events();
    let mut model = Model::new(events[0].0, UtcOffset::UTC, false);
    let mut before = rec.me.clone();
    before.stars_analysed = 7;
    model.me_arrived(before);
    fixtures::replay(&mut model, &events[..events.len() - 1]);
    assert_eq!(
        model.all_time(),
        Count::Known {
            value: 7 + 3,
            source: Source::Account
        },
        "three stars were sent after the site gave its count"
    );
    model.me_arrived(rec.me.clone());
    assert_eq!(
        model.all_time(),
        Count::Known {
            value: rec.me.stars_analysed,
            source: Source::Account
        }
    );
}

#[test]
fn the_demo_never_names_the_real_site() {
    let rec = recording();
    for (name, _) in fixtures::STATES {
        let mut model = fixtures::model(name, &rec).unwrap();
        model.demo = true;
        let line = text::status_line(&model);
        assert!(!line.contains("naturae.wiki"), "{name}: {line}");
        assert!(!text::pill(&model.status).contains("naturae.wiki"));
    }
    assert_eq!(text::site(true), "the test site");
    assert_eq!(text::site(false), "naturae.wiki");
}

// ------------------------------------------------- no star for this computer

fn me_with(searched: u64, waiting: u64, agreed: u64, done: &[(u64, u64)]) -> MeResponse {
    let mut me = recording().me;
    me.stars_analysed = searched;
    me.results_pending = waiting;
    me.results_agreed = agreed;
    me.results_outvoted = 0;
    let template = me.campaigns[0].clone();
    me.campaigns = done
        .iter()
        .enumerate()
        .map(|(i, (done, tasks))| CampaignProgress {
            name: format!("c{i}"),
            done: *done,
            tasks: *tasks,
            ..template.clone()
        })
        .collect();
    me
}

#[test]
fn waiting_says_what_the_account_sent_and_what_waits() {
    let me = me_with(46, 40, 6, &[(3, 46)]);
    assert_eq!(
        text::waiting_detail(Some(&me), false).as_deref(),
        Some(
            "Your account has sent results for 46 stars; 40 of them wait for another \
             volunteer's copy before they count. Each star goes to an account only once, \
             so the rest may be with other volunteers."
        )
    );
}

#[test]
fn waiting_with_every_result_compared() {
    let me = me_with(1, 0, 1, &[(1, 46)]);
    assert_eq!(
        text::waiting_detail(Some(&me), false).as_deref(),
        Some(
            "Your account has sent results for 1 star, and it has been compared with \
             another volunteer's copy. Each star goes to an account only once, so the rest \
             may be with other volunteers."
        )
    );
}

#[test]
fn waiting_before_the_account_sent_anything() {
    let me = me_with(0, 0, 0, &[(0, 46)]);
    assert_eq!(
        text::waiting_detail(Some(&me), false).as_deref(),
        Some("The stars still open may be with other volunteers for now.")
    );
}

#[test]
fn all_confirmed_only_when_every_campaign_is_done() {
    let done = me_with(46, 0, 46, &[(46, 46), (10, 10)]);
    assert_eq!(
        text::waiting_detail(Some(&done), false).as_deref(),
        Some("Every star of the open campaigns is confirmed. Nothing is left to search.")
    );
    // One campaign with stars left: not "all finished".
    let not_yet = me_with(46, 0, 46, &[(46, 46), (9, 10)]);
    let line = text::waiting_detail(Some(&not_yet), false).unwrap();
    assert!(!line.contains("confirmed. Nothing"), "{line}");
}

#[test]
fn waiting_without_a_campaign_or_an_answer() {
    let none = me_with(5, 0, 5, &[]);
    assert_eq!(
        text::waiting_detail(Some(&none), true).as_deref(),
        Some("No campaign is open on the test site.")
    );
    assert_eq!(text::waiting_detail(None, false), None);
}

#[test]
fn the_waiting_screen_puts_the_counts_under_the_line() {
    let rec = recording();
    let model = fixtures::model("waiting", &rec).unwrap();
    assert!(
        text::status_line(&model)
            .starts_with("No star for this computer right now. Asking again at ")
    );
    let detail = text::status_detail(&model).unwrap();
    assert!(
        detail.starts_with("Your account has sent results for 3 stars; 3 of them wait"),
        "{detail}"
    );
}

#[test]
fn campaign_progress_says_what_done_means() {
    let me = me_with(0, 0, 0, &[(3, 46)]);
    let (line, about) = text::campaign_progress(&me.campaigns[0]);
    assert_eq!(line, "3 of 46 stars confirmed");
    assert_eq!(
        about,
        "Confirmed: the copies of different volunteers matched. Counts everyone's work."
    );
    let one = me_with(0, 0, 0, &[(0, 1)]);
    assert_eq!(
        text::campaign_progress(&one.campaigns[0]).0,
        "0 of 1 star confirmed"
    );
}

// ------------------------------------------------------------ the first run

fn at_welcome() -> (Model, OffsetDateTime) {
    let start = recording().records[0].at;
    let mut model = Model::new(start, UtcOffset::UTC, false);
    model.not_connected();
    (model, start)
}

fn stage(model: &Model) -> &naturae_app::model::FirstRun {
    &model.connecting.as_ref().expect("the first run").stage
}

#[test]
fn the_first_run_opens_at_the_welcome_with_the_box_unticked() {
    use naturae_app::model::FirstRun;
    let (mut model, _) = at_welcome();
    assert_eq!(model.status, Status::NotConnected);
    assert_eq!(model.link, Link::NotConnected);
    assert_eq!(stage(&model), &FirstRun::Welcome);
    assert!(!model.connecting.as_ref().unwrap().start_at_login);
    // The name is kept as typed, no longer than the site keeps, and sent
    // as the site would clean it; nothing typed gives the site's default.
    assert_eq!(model.name_to_send(), "Computer");
    model.set_name("  Kitchen\tcomputer  ");
    assert_eq!(
        model.connecting.as_ref().unwrap().name,
        "  Kitchencomputer  "
    );
    assert_eq!(model.name_to_send(), "Kitchencomputer");
    model.set_name(&"x".repeat(200));
    assert_eq!(
        model.connecting.as_ref().unwrap().name.chars().count(),
        transit_protocol::MAX_LABEL_CHARS
    );
    assert_eq!(
        text::status_line(&model),
        "This computer is not connected to a naturae.wiki account."
    );
}

#[test]
fn the_code_counts_down_and_stops_at_zero() {
    use naturae_app::model::FirstRun;
    let (mut model, start) = at_welcome();
    assert_eq!(model.code_time_left(), None);
    model.code_asked();
    assert_eq!(stage(&model), &FirstRun::Asking);
    assert_eq!(model.code_time_left(), None);
    model.code_arrived(
        "WDJB-MJHT".into(),
        "https://naturae.wiki/link".into(),
        "https://naturae.wiki/link?code=WDJB-MJHT".into(),
        StdDuration::from_secs(600),
        start,
    );
    assert_eq!(model.code_time_left(), Some(Duration::seconds(600)));
    assert_eq!(
        text::first_run::code_works_for(model.code_time_left().unwrap()),
        "The code works for 10:00 more."
    );
    model.tick(start + Duration::seconds(18));
    assert_eq!(
        text::first_run::code_works_for(model.code_time_left().unwrap()),
        "The code works for 9:42 more."
    );
    // Past its end the time is zero, never negative; the link's own thread
    // says "expired".
    model.tick(start + Duration::seconds(700));
    assert_eq!(model.code_time_left(), Some(Duration::ZERO));
    let FirstRun::Code(code) = stage(&model) else {
        panic!("the code stays until the link says it expired")
    };
    assert!(!code.browser_failed);
    model.browser_failed();
    let FirstRun::Code(code) = stage(&model) else {
        panic!()
    };
    assert!(code.browser_failed);
    assert!(text::first_run::browser(true, &code.page).contains("https://naturae.wiki/link"));
}

#[test]
fn the_first_run_ends_when_the_work_starts() {
    use naturae_app::model::FirstRun;
    let (mut model, start) = at_welcome();
    model.connected(Some("Kitchen computer".into()));
    assert_eq!(
        stage(&model),
        &FirstRun::Done {
            label: Some("Kitchen computer".into())
        }
    );
    // Connected is not working: the status is still "not connected" until
    // the loop starts.
    assert_eq!(model.status, Status::NotConnected);
    assert!(!model.status.is_running());
    model.started(start);
    assert!(model.connecting.is_none());
    assert_eq!(model.status, Status::Starting);
    assert_eq!(model.link, Link::Unknown);
}

#[test]
fn a_site_that_needs_a_newer_version_is_the_update_state() {
    let (mut model, _) = at_welcome();
    model.code_asked();
    model.link_needs_update("This server needs a newer naturae-transits.".into());
    assert!(model.connecting.is_none());
    assert!(matches!(model.status, Status::UpdateNeeded(_)));
    // The app's own words, not the library's.
    assert!(!text::status_line(&model).contains("naturae-transits"));
    assert!(
        !text::status_detail(&model)
            .unwrap()
            .contains("naturae-transits")
    );
}

#[test]
fn connect_again_asks_for_a_code_under_the_same_name() {
    use naturae_app::model::FirstRun;
    let rec = recording();
    let (mut model, _) = worked(&rec);
    model.me_arrived(rec.me.clone());
    model.loop_ended(&Err(Arc::new(LoopError::Disconnected)));
    assert_eq!(model.status, Status::Disconnected);
    assert_eq!(text::action(&model.status), Some("Connect again"));
    model.connect_again();
    assert_eq!(stage(&model), &FirstRun::Asking);
    assert_eq!(model.connecting.as_ref().unwrap().name, rec.me.device.label);
    // The counts of the account this computer was on are gone: the new
    // link may be to another account.
    assert!(model.me.is_none());
    assert_eq!(model.link, Link::NotConnected);
}

#[test]
fn status_never_by_colour_alone() {
    use naturae_app::rules::PauseReason;
    let next = time::OffsetDateTime::UNIX_EPOCH;
    let all = [
        Status::Starting,
        Status::Working,
        Status::Pausing,
        Status::Paused,
        Status::DailyLimit { cap_mb: 500 },
        Status::Rule(PauseReason::OnBattery),
        Status::Rule(PauseReason::TooWarm),
        Status::Rule(PauseReason::NotIdle),
        Status::Rule(PauseReason::OutsideHours),
        Status::WaitingForStar { next },
        Status::Offline { next },
        Status::SlowedDown { next },
        Status::Held { next },
        Status::ComputeOff,
        Status::UpdateNeeded("0.2.0".into()),
        Status::Disconnected,
        Status::NotInTest,
        Status::Blocked,
        Status::TooManyDevices,
        Status::Busy,
        Status::NotConnected,
        Status::Error("a failure".into()),
    ];
    // The dot of the pill has three colours and the icon three looks;
    // the word beside the dot says the state. Every state has a word, and
    // two states of one colour that mean different things for the person
    // (working or not, paused or waiting) never share it.
    for status in &all {
        let word = naturae_app::text::pill(status);
        assert!(!word.trim().is_empty(), "{status:?} has no word");
        // The icon's menu starts with the same word.
        let mut model = Model::new(next, time::UtcOffset::UTC, false);
        model.status = status.clone();
        assert_eq!(naturae_app::tray::lines(&model).status, word);
        assert!(!naturae_app::text::status_line(&model).is_empty());
    }
    let word = |s: &Status| naturae_app::text::pill(s);
    assert_ne!(word(&Status::Working), word(&Status::Paused));
    assert_ne!(word(&Status::Paused), word(&all[9]));
    assert_ne!(word(&all[9]), word(&all[10]));
    assert_ne!(word(&Status::Starting), word(&Status::Pausing));
}
