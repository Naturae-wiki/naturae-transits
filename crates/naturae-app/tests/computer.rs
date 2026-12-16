//! "This computer": the settings file and its defaults, the share of the
//! computer the loop works under, the daily download limit, disconnecting,
//! and the priority of the analysis threads. The site is an HTTP stub on
//! `127.0.0.1`, the token store is in memory (never the OS keychain), and
//! every folder is a temporary one of the test.

#[path = "../../naturae-client/tests/support/http_stub.rs"]
mod http_stub;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use http_stub::{Reply, Stub};
use iced::futures::StreamExt;
use naturae_app::app::{App, Disconnect, Message, Options, RuleChange, Start};
use naturae_app::fixtures::Recording;
use naturae_app::history::History;
use naturae_app::model::{CapAction, Count, FirstRun, Model, Source, Status};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use naturae_app::platform::{self, Priority};
use naturae_app::rules::{Machine, PauseReason, Thermal};
use naturae_app::runner::{FromLoop, Outside, Setup, Share};
use naturae_app::settings::{self, Appearance, Layout, Rules, Settings};
use naturae_app::text;
use naturae_client::events::{Event, LoopError, ReceiptKind};
use naturae_client::token::{Slot, TokenStore};
use naturae_client::work::{AnalysisOverrun, Summary};
use time::macros::{datetime, offset};
use time::{OffsetDateTime, UtcOffset};

const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";
const CLAIM: &str = "POST /api/v1/compute/tasks/claim";
const UNLINK: &str = "DELETE /api/v1/compute/device";

/// A fresh folder of one test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "naturae-app-computer-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[derive(Default)]
struct MemoryStore(Mutex<Option<String>>);

impl TokenStore for MemoryStore {
    fn load(&self, slot: Slot) -> anyhow::Result<Option<String>> {
        assert_eq!(slot, Slot::Volunteer);
        Ok(self.0.lock().unwrap().clone())
    }
    fn save(&self, _: Slot, token: &str) -> anyhow::Result<()> {
        *self.0.lock().unwrap() = Some(token.to_string());
        Ok(())
    }
    fn delete(&self, _: Slot) -> anyhow::Result<()> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

// ------------------------------------------------------------- the settings

#[test]
fn defaults_match_d13_d17_d18() {
    let settings = Settings::default();
    // D13: one star at a time.
    assert_eq!(settings.jobs, 1);
    // D17: pause on battery and when warm; not only when idle, any hour.
    assert_eq!(
        settings.rules,
        Rules {
            pause_on_battery: true,
            pause_when_warm: true,
            only_when_idle_minutes: None,
            only_between: None,
        }
    );
    // D18: 500 MB a day, and the command line's rate cap.
    assert_eq!(settings.daily_cap_mb, Some(500));
    assert_eq!(settings.daily_cap_bytes(), Some(500_000_000));
    assert_eq!(settings.max_mbps, Some(20.0));
    assert_eq!(settings.appearance, Appearance::System);
    assert_eq!(settings.layout, Layout::Observatory);
    // No file is the defaults, and nothing to say.
    let dir = folder("defaults");
    assert_eq!(
        settings::load_noted(&dir),
        (Settings::default(), Vec::new())
    );
    // The loop's share of a computer of eight cores, by default.
    let share = Share::of(&settings, 8);
    assert_eq!((share.jobs, share.max_mbps), (1, Some(20.0)));
    assert_eq!(share, Share::default());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn jobs_clamped_to_half_cores_and_four() {
    for (cores, most) in [
        (1, 1),
        (2, 1),
        (3, 1),
        (4, 2),
        (6, 3),
        (8, 4),
        (10, 4),
        (64, 4),
    ] {
        assert_eq!(settings::max_jobs(cores), most, "{cores} cores");
    }
    let mut greedy = Settings::default();
    greedy.jobs = 4;
    // A file from a larger computer: never more than this one allows.
    assert_eq!(greedy.jobs_on(4), 2);
    assert_eq!(greedy.jobs_on(2), 1);
    assert_eq!(greedy.jobs_on(16), 4);
    assert_eq!(Share::of(&greedy, 4).jobs, 2);
    // More than four is no setting at all.
    let dir = folder("jobs");
    for bad in ["5", "0", "-1", "2.5", "\"two\""] {
        std::fs::write(dir.join("settings.json"), format!(r#"{{"jobs":{bad}}}"#)).unwrap();
        let (settings, notes) = settings::load_noted(&dir);
        assert_eq!(settings.jobs, 1, "{bad}");
        assert_eq!(notes.len(), 1, "{bad}: {notes:?}");
        assert!(notes[0].contains("jobs"), "{notes:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_file_keeps_every_choice_and_what_it_does_not_know() {
    let dir = folder("round-trip");
    let mut chosen = Settings::default();
    chosen.jobs = 3;
    chosen.max_mbps = Some(5.0);
    chosen.daily_cap_mb = None;
    chosen.appearance = Appearance::Day;
    chosen.layout = Layout::Simple;
    chosen.rules = Rules {
        pause_on_battery: false,
        pause_when_warm: true,
        only_when_idle_minutes: Some(10),
        only_between: Some((22 * 60 + 30, 7 * 60)),
    };
    settings::save(&dir, &chosen).unwrap();
    let (kept, notes) = settings::load_noted(&dir);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(
        (kept.jobs, kept.max_mbps, kept.daily_cap_mb),
        (3, Some(5.0), None)
    );
    assert_eq!(
        (kept.appearance, kept.layout, kept.rules),
        (Appearance::Day, Layout::Simple, chosen.rules)
    );
    // Written again, the file is the same, byte for byte.
    let first = std::fs::read(dir.join("settings.json")).unwrap();
    settings::save(&dir, &kept).unwrap();
    assert_eq!(std::fs::read(dir.join("settings.json")).unwrap(), first);

    // A later version's fields, also inside the rules, survive a save.
    std::fs::write(
        dir.join("settings.json"),
        r#"{"version":7,"jobs":2,"later":{"a":1},"rules":{"pause_on_battery":false,"moon":"full"}}"#,
    )
    .unwrap();
    let (mut settings, notes) = settings::load_noted(&dir);
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!((settings.jobs, settings.rules.pause_on_battery), (2, false));
    assert!(
        settings.rules.pause_when_warm,
        "not in the file: the default"
    );
    settings.jobs = 1;
    settings::save(&dir, &settings).unwrap();
    let kept: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(kept["later"]["a"], 1);
    assert_eq!(kept["rules"]["moon"], "full");
    assert_eq!(kept["rules"]["only_between"], serde_json::Value::Null);
    assert_eq!(kept["jobs"], 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn values_that_make_no_sense_become_defaults_and_are_noted() {
    let dir = folder("invalid");
    std::fs::write(
        dir.join("settings.json"),
        r#"{"max_mbps":0,"daily_cap_mb":-3,"appearance":"sepia","layout":7,
            "rules":{"pause_on_battery":"yes","only_when_idle_minutes":0,
                     "only_between":["25:00","07:00"]}}"#,
    )
    .unwrap();
    let (settings, notes) = settings::load_noted(&dir);
    assert_eq!(settings, {
        // What the file held is kept for a later version; the values in
        // use are the defaults.
        let mut defaults = settings.clone();
        defaults.max_mbps = Some(20.0);
        defaults.daily_cap_mb = Some(500);
        defaults.appearance = Appearance::System;
        defaults.layout = Layout::Observatory;
        defaults.rules = Rules::default();
        defaults
    });
    assert_eq!(notes.len(), 7, "{notes:?}");
    for name in [
        "max_mbps",
        "daily_cap_mb",
        "appearance",
        "layout",
        "only_between",
    ] {
        assert!(notes.iter().any(|n| n.contains(name)), "{name}: {notes:?}");
    }
    // `null` is a choice: no cap.
    std::fs::write(
        dir.join("settings.json"),
        r#"{"max_mbps":null,"daily_cap_mb":null}"#,
    )
    .unwrap();
    let (settings, notes) = settings::load_noted(&dir);
    assert_eq!((settings.max_mbps, settings.daily_cap_mb), (None, None));
    assert_eq!(notes, Vec::<String>::new());
    let _ = std::fs::remove_dir_all(dir);
}

// ------------------------------------------------------- the daily limit

fn recorded() -> Vec<(OffsetDateTime, Event)> {
    Recording::repository().unwrap().events()
}

#[test]
fn daily_cap_pauses_and_resumes_after_midnight() {
    let events = recorded();
    let sizes: Vec<u64> = events
        .iter()
        .filter_map(|(_, e)| match e {
            Event::Downloaded { bytes, .. } => Some(*bytes),
            _ => None,
        })
        .collect();
    assert!(sizes.len() >= 2, "the recorded run downloads several stars");
    // A limit the second download passes.
    let cap = Some(sizes[0] + 1);
    let dir = folder("daily");
    let mut history = History::open(&dir.join("app"), &dir.join("work")).unwrap();
    let start = events[0].0;
    let mut model = Model::new(start, UtcOffset::UTC, false);
    model.started(start);
    let used = |history: &History, model: &Model| history.downloaded_on(model.today, model.offset);

    let mut downloads = 0;
    let mut stopped_at = None;
    for (at, event) in &events[..events.len() - 1] {
        history.note(event, *at);
        model.apply(event, *at);
        downloads += usize::from(matches!(event, Event::Downloaded { .. }));
        let action = model.cap_action(used(&history, &model), cap);
        if stopped_at.is_none() && action == CapAction::Stop {
            stopped_at = Some(downloads);
            // The app asks the loop to stop: no new star is claimed, the
            // one in hand is finished.
            model.limit_asked(1);
            assert_eq!(model.status, Status::Pausing);
        } else {
            assert_eq!(action, CapAction::None, "after {downloads} downloads");
        }
    }
    assert_eq!(
        stopped_at,
        Some(2),
        "at the download that reached the limit"
    );
    let total: u64 = sizes.iter().sum();
    assert_eq!(used(&history, &model), total);

    model.loop_ended(&Ok(Summary::default()));
    assert_eq!(model.status, Status::DailyLimit { cap_mb: 1 });
    assert!(!model.status.is_running());
    assert_eq!(text::pill(&model.status), "Paused");
    assert!(text::status_line(&model).contains("download limit is reached (1 MB)"));
    // The way out is in This computer: the button goes there.
    assert_eq!(text::action(&model.status), Some("Open This computer"));
    // It needs the window: the icon's menu has nothing to resume.
    assert_eq!(naturae_app::tray::lines(&model).toggle, None);

    // Later the same day: still paused.
    let end = events.last().unwrap().0;
    model.tick(end + time::Duration::minutes(5));
    assert_eq!(
        model.cap_action(used(&history, &model), cap),
        CapAction::None
    );
    // What was downloaded is in the file: a restart does not forget it.
    drop(history);
    let history = History::open(&dir.join("app"), &dir.join("work")).unwrap();
    assert_eq!(used(&history, &model), total);
    assert_eq!(
        model.cap_action(used(&history, &model), cap),
        CapAction::None
    );

    // A higher limit, or none, lets the work go on at once.
    assert_eq!(model.cap_action(total, Some(total + 1)), CapAction::Start);
    assert_eq!(model.cap_action(total, None), CapAction::Start);

    // After midnight, local time, nothing was downloaded today.
    let midnight = (end + time::Duration::days(1)).replace_time(time::Time::MIDNIGHT);
    model.tick(midnight);
    assert_eq!(used(&history, &model), 0);
    assert_eq!(
        model.cap_action(used(&history, &model), cap),
        CapAction::Start
    );
    model.started(midnight);
    assert_eq!(model.status, Status::Starting);
    assert_eq!(model.cap_action(0, cap), CapAction::None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pause_of_the_person_is_not_undone_by_midnight() {
    let start = datetime!(2026-03-01 21:00 UTC);
    let mut model = Model::new(start, UtcOffset::UTC, false);
    model.started(start);
    model.limit_asked(500);
    model.pause_asked();
    model.loop_ended(&Ok(Summary::default()));
    assert_eq!(model.status, Status::Paused);
    assert_eq!(model.cap_action(0, Some(1)), CapAction::None);
    // Paused by the person while at the limit: nothing starts either.
    assert_eq!(model.cap_action(0, None), CapAction::None);
}

#[test]
fn today_and_the_daily_limit_count_the_local_day() {
    // 23:30 on the first of March, then twice after midnight, at +02:00.
    let offset = offset!(+2);
    let times = [
        datetime!(2026-03-01 21:30 UTC),
        datetime!(2026-03-01 22:30 UTC),
        datetime!(2026-03-01 23:00 UTC),
    ];
    let mut history = History::memory();
    for (n, at) in times.into_iter().enumerate() {
        let id = uuid::Uuid::from_u128(n as u128 + 1);
        let tic = 100 + n as u64;
        history.note(
            &Event::Downloaded {
                id,
                tic,
                files: Vec::new(),
                bytes: 1_000,
                missing: Vec::new(),
            },
            at,
        );
        // Another star's report, taken by the site at the same time.
        history.note(
            &Event::Sent {
                id: uuid::Uuid::from_u128(n as u128 + 11),
                tic: tic + 10,
                status: ReceiptKind::Accepted,
            },
            at,
        );
    }
    let (first, second) = (
        datetime!(2026-03-01 12:00 UTC).date(),
        datetime!(2026-03-02 12:00 UTC).date(),
    );
    assert_eq!(history.sent_on(first, offset), 1);
    assert_eq!(history.sent_on(second, offset), 2);
    assert_eq!(history.sent_on(first, UtcOffset::UTC), 3);
    // Downloads of stars still in hand count too.
    assert_eq!(history.downloaded_on(first, offset), 1_000);
    assert_eq!(history.downloaded_on(second, offset), 2_000);
}

// ---------------------------------------------------------------- the app

/// The app against a stub site, with its tasks run as iced would.
struct Run {
    app: App,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    stub: Stub,
    store: Arc<MemoryStore>,
    opened: Arc<Mutex<Vec<String>>>,
    /// What the app reads of the computer: made up, and changed by the test.
    machine: Arc<Mutex<Machine>>,
    dir: PathBuf,
}

impl Run {
    /// A connected computer; the site has no star to give, and answers
    /// `unlink` to a disconnect.
    fn boot(name: &str, unlink: Reply) -> Self {
        Self::boot_in(folder(name), unlink)
    }

    fn boot_in(dir: PathBuf, unlink: Reply) -> Self {
        Self::boot_with_login(dir, unlink, naturae_app::login::Login::none())
    }

    /// As [`Run::boot_in`], with this "start at login" (of a home folder
    /// of the test).
    fn boot_with_login(dir: PathBuf, unlink: Reply, login: naturae_app::login::Login) -> Self {
        let mut routes = HashMap::new();
        routes.insert(
            "/api/v1/compute/tasks/claim".to_string(),
            vec![Reply::ok(r#"{"task":null,"retry_after":900}"#)],
        );
        routes.insert("/api/v1/compute/device".to_string(), vec![unlink]);
        let stub = Stub::start_sequences(routes);
        let store = Arc::new(MemoryStore::default());
        store.save(Slot::Volunteer, TOKEN).unwrap();
        let opened = Arc::new(Mutex::new(Vec::new()));
        let pages = Arc::clone(&opened);
        let start = Instant::now();
        let machine = Arc::new(Mutex::new(Machine::default()));
        let reads = Arc::clone(&machine);
        let options = Options {
            start: Start::Live(Setup {
                server: stub.base(),
                bucket: None,
                store: Arc::clone(&store) as Arc<dyn TokenStore + Send + Sync>,
                state_dir: dir.join("work"),
            }),
            mode: None,
            at: None,
            size: None,
            launched: start,
            offset: UtcOffset::UTC,
            demo: false,
            outside: Outside {
                opener: Arc::new(move |url: &str| {
                    pages.lock().unwrap().push(url.to_string());
                    Ok(())
                }),
                pace: Arc::new(|_: Duration, _: &AtomicBool| {}),
                now: Arc::new(move || start),
                machine: Arc::new(move || *reads.lock().unwrap()),
            },
            computer_name: Some("Test laptop".into()),
            background: naturae_app::app::Background::Off,
            rehearsal: Vec::new(),
            login,
            hidden: false,
        };
        let (tx, rx) = channel();
        let (mut app, task) = App::boot(options);
        // Whatever this machine has: the screen and the limit of a
        // computer of eight cores.
        app.cores = 8;
        let mut run = Run {
            app,
            tx,
            rx,
            stub,
            store,
            opened,
            machine,
            dir,
        };
        run.spawn(task);
        run
    }

    fn spawn(&mut self, task: iced::Task<Message>) {
        let Some(stream) = iced_runtime::task::into_stream(task) else {
            return;
        };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            iced::futures::executor::block_on(stream.for_each(|action| {
                if let iced_runtime::Action::Output(message) = action {
                    let _ = tx.send(message);
                }
                std::future::ready(())
            }));
        });
    }

    fn send(&mut self, message: Message) {
        let task = self.app.update(message);
        self.spawn(task);
    }

    #[track_caller]
    fn until(&mut self, what: &str, done: impl Fn(&Run) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            let left = end.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok(message) => self.send(message),
                Err(_) if left.is_zero() => {
                    panic!(
                        "never came: {what}; the status is {:?}",
                        self.app.model.status
                    )
                }
                Err(_) => {}
            }
        }
    }

    fn seen(&self, line: &str) -> usize {
        self.stub.seen().iter().filter(|l| *l == line).count()
    }

    /// The loop asked the site for a star `n` times, and waits for one.
    #[track_caller]
    fn waiting_after(&mut self, n: usize) {
        self.until("the loop waiting for a star", |r| {
            r.seen(CLAIM) == n
                && r.app.is_working()
                && matches!(r.app.model.status, Status::WaitingForStar { .. })
        });
    }

    fn kept(&self) -> Settings {
        settings::load(&self.dir.join("app"))
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.app.update(Message::Quit);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn changing_jobs_restarts_the_loop() {
    // The app is told of a larger computer, but the loop counts the real
    // cores and refuses more jobs than half of them: four jobs need eight.
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if cores < 8 {
        eprintln!("skipped: this computer has {cores} cores, and the test needs 8");
        return;
    }
    let mut run = Run::boot("jobs-restart", Reply::new(204, ""));
    run.waiting_after(1);
    assert_eq!(run.app.settings().jobs, 1);

    run.send(Message::SetJobs(3));
    assert_eq!(run.app.settings().jobs, 3);
    // The loop works under the settings it started with: it ends, and a
    // new run asks the site again.
    run.waiting_after(2);
    run.until("the choice kept", |r| r.kept().jobs == 3);

    // The same choice again changes nothing.
    run.send(Message::SetJobs(3));
    // More than half the cores, or than four, is never taken.
    run.send(Message::SetJobs(9));
    assert_eq!(run.app.settings().jobs, 4);
    run.waiting_after(3);

    // So does the download speed; the daily limit needs no new run.
    run.send(Message::SetRate(5.0));
    run.waiting_after(4);
    run.send(Message::SetDailyCap(Some(250)));
    run.until("the limit kept", |r| r.kept().daily_cap_mb == Some(250));
    assert_eq!(run.kept().max_mbps, Some(5.0));
    assert_eq!(run.seen(CLAIM), 4);

    // A pause asked for in between is a pause, not a restart.
    run.send(Message::SetJobs(1));
    run.send(Message::TogglePause);
    run.until("paused", |r| r.app.model.status == Status::Paused);
    assert!(!run.app.is_working());
    assert_eq!(run.seen(CLAIM), 4);
}

#[test]
fn the_app_takes_no_star_at_the_daily_limit() {
    let mut run = Run::boot("limit", Reply::new(204, ""));
    run.waiting_after(1);
    run.send(Message::SetDailyCap(Some(1)));
    // A download of about 2 MB, as the loop of this run would tell it.
    let download = recorded()
        .into_iter()
        .map(|(_, event)| event)
        .find(|event| matches!(event, Event::Downloaded { .. }))
        .unwrap();
    run.send(Message::Loop(1, FromLoop::Event(download)));
    run.until("paused at the limit", |r| {
        r.app.model.status == Status::DailyLimit { cap_mb: 1 }
    });
    assert!(!run.app.is_working());
    assert!(run.app.downloaded_today() > 1_000_000);
    // Resume has nothing to resume into; another limit has.
    run.send(Message::TogglePause);
    assert_eq!(run.app.model.status, Status::DailyLimit { cap_mb: 1 });
    assert!(!run.app.is_working());
    run.send(Message::SetDailyCap(Some(2)));
    assert_eq!(run.app.model.status, Status::DailyLimit { cap_mb: 2 });
    assert_eq!(run.seen(CLAIM), 1);
    run.send(Message::SetDailyCap(None));
    run.waiting_after(2);
}

#[test]
fn today_counts_what_the_history_holds_for_today() {
    let dir = folder("today");
    let now = OffsetDateTime::now_utc();
    let mut history = History::open(&dir.join("app"), &dir.join("work")).unwrap();
    let sent = |n: u128, at| {
        (
            Event::Sent {
                id: uuid::Uuid::from_u128(n),
                tic: n as u64,
                status: ReceiptKind::Accepted,
            },
            at,
        )
    };
    for (event, at) in [
        sent(1, now - time::Duration::days(2)),
        sent(2, now),
        sent(3, now),
    ] {
        history.note(&event, at);
    }
    drop(history);
    // A new start of the app: "Today" is not "since the app opened".
    let run = Run::boot_in(dir, Reply::new(204, ""));
    assert_eq!(
        run.app.model.today(),
        Count::Known {
            value: 2,
            source: Source::ThisComputer
        }
    );
}

#[test]
fn disconnect_stops_then_unlinks_and_reports_waiting_results() {
    let mut run = Run::boot("disconnect", Reply::new(204, ""));
    run.waiting_after(1);
    // Two finished results the loop has not sent (it sleeps until the
    // site may have a star).
    let results = run.dir.join("work").join("results");
    std::fs::create_dir_all(&results).unwrap();
    for name in ["a.json", "b.json", "c.part"] {
        std::fs::write(results.join(name), b"{}").unwrap();
    }

    run.send(Message::Disconnect);
    assert_eq!(
        run.app.disconnect(),
        Some(&Disconnect::Asking { waiting: 2 })
    );
    let asked = text::computer::disconnect_ask(2, "naturae.wiki");
    assert!(
        asked.contains("2 finished results are not sent yet"),
        "{asked}"
    );
    // Asking changes nothing; nor does saying no.
    assert!(run.app.is_working());
    run.send(Message::DisconnectCancel);
    assert_eq!(run.app.disconnect(), None);
    assert_eq!(run.seen(UNLINK), 0);

    run.send(Message::Disconnect);
    run.send(Message::DisconnectConfirm);
    // The loop first: the site is told only once it has ended.
    assert_eq!(run.app.disconnect(), Some(&Disconnect::Stopping));
    assert_eq!(run.seen(UNLINK), 0);
    run.until("the site told", |r| r.seen(UNLINK) == 1);
    assert!(!run.app.is_working());
    run.until("disconnected", |r| r.app.disconnect().is_none());
    assert_eq!(run.store.load(Slot::Volunteer).unwrap(), None);
    assert!(!run.app.is_working());
    assert_eq!(run.app.model.status, Status::NotConnected);
    assert_eq!(
        run.app.model.connecting.as_ref().map(|c| &c.stage),
        Some(&FirstRun::Welcome)
    );
    assert_eq!(run.seen(UNLINK), 1);
    assert_eq!(run.seen(CLAIM), 1);
    assert!(run.opened.lock().unwrap().is_empty(), "no page was opened");
}

#[test]
fn a_site_that_does_not_confirm_keeps_this_computer_connected() {
    let mut run = Run::boot("disconnect-refused", Reply::new(500, "{}"));
    run.waiting_after(1);
    run.send(Message::Disconnect);
    assert_eq!(
        run.app.disconnect(),
        Some(&Disconnect::Asking { waiting: 0 })
    );
    assert!(
        text::computer::disconnect_ask(0, "naturae.wiki").contains("No finished result is waiting")
    );
    run.send(Message::DisconnectConfirm);
    run.until("the site's refusal", |r| {
        r.app.disconnect() == Some(&Disconnect::Failed)
    });
    assert_eq!(
        run.store.load(Slot::Volunteer).unwrap().as_deref(),
        Some(TOKEN)
    );
    assert_eq!(run.app.model.status, Status::Paused);
    // The window's own words, not the command line's.
    let said = text::computer::disconnect_failed("naturae.wiki");
    assert!(said.contains("still connected") && !said.contains("naturae-transits"));
    // Work can go on.
    run.send(Message::DisconnectCancel);
    run.send(Message::TogglePause);
    run.waiting_after(2);
}

/// The site cannot be reached: the token can still be deleted from this
/// computer alone, on the person's word, and the words say that the
/// computer stays listed on the account. Only the store in memory is
/// touched.
#[test]
fn a_site_out_of_reach_leaves_forget_on_this_computer() {
    let mut run = Run::boot("forget-here", Reply::new(500, "{}"));
    run.waiting_after(1);
    // Not offered before the site was asked: nothing happens.
    run.send(Message::ForgetHere);
    run.send(Message::Disconnect);
    run.send(Message::ForgetHere);
    assert!(matches!(
        run.app.disconnect(),
        Some(Disconnect::Asking { .. })
    ));
    assert_eq!(
        run.store.load(Slot::Volunteer).unwrap().as_deref(),
        Some(TOKEN)
    );

    run.send(Message::DisconnectConfirm);
    run.until("the site's refusal", |r| {
        r.app.disconnect() == Some(&Disconnect::Failed)
    });
    let said = text::computer::disconnect_failed("naturae.wiki");
    assert!(said.contains(text::computer::FORGET_HERE), "{said}");
    assert!(said.contains("from this computer only"), "{said}");
    assert!(
        said.contains("stays listed on your account until you remove it there"),
        "{said}"
    );
    assert!(!said.contains("naturae-transits"));

    let told = run.seen(UNLINK);
    run.send(Message::ForgetHere);
    run.until("forgotten here", |r| r.app.disconnect().is_none());
    assert_eq!(run.store.load(Slot::Volunteer).unwrap(), None);
    assert_eq!(run.seen(UNLINK), told, "the site was not asked again");
    assert!(!run.app.is_working());
    assert_eq!(run.app.model.status, Status::NotConnected);
    assert_eq!(
        run.app.model.connecting.as_ref().map(|c| &c.stage),
        Some(&FirstRun::Welcome)
    );
}

/// A computer that is disconnected no longer starts the app at login:
/// both ways out take the entry away (a home folder of the test).
#[test]
fn disconnecting_switches_the_start_at_login_off() {
    use naturae_app::login::{Kind, Login};
    for (name, unlink) in [
        ("login-off-unlink", Reply::new(204, "")),
        ("login-off-forget", Reply::new(500, "{}")),
    ] {
        let dir = folder(name);
        let program = std::path::Path::new("/Applications/Naturae.app/Contents/MacOS/naturae-app");
        let login = Login::at(Kind::LaunchAgent, &dir.join("home"), program);
        let file = login.file().unwrap();
        let confirms = unlink.status == 204;
        let mut run = Run::boot_with_login(dir, unlink, login);
        run.waiting_after(1);
        run.send(Message::LoginItem(true));
        assert!(run.app.starts_at_login() && file.is_file());

        run.send(Message::Disconnect);
        run.send(Message::DisconnectConfirm);
        if !confirms {
            run.until("the site's refusal", |r| {
                r.app.disconnect() == Some(&Disconnect::Failed)
            });
            // Still connected: still starting at login.
            assert!(run.app.starts_at_login() && file.is_file());
            run.send(Message::ForgetHere);
        }
        run.until("disconnected", |r| {
            r.app.disconnect().is_none() && r.app.model.status == Status::NotConnected
        });
        assert!(!run.app.starts_at_login());
        assert!(!file.exists(), "the entry was taken away");
        assert!(run.app.login_failure().is_none());
    }
}

// ------------------------------------------------------------- the rules

impl Run {
    fn machine(&self, change: impl FnOnce(&mut Machine)) {
        change(&mut self.machine.lock().unwrap());
    }

    #[track_caller]
    fn paused_by(&mut self, reason: PauseReason) {
        self.until("paused by the rule", |r| {
            r.app.model.status == Status::Rule(reason)
        });
        assert!(!self.app.is_working());
    }
}

#[test]
fn on_battery_the_app_pauses_and_goes_on_when_plugged_in() {
    let mut run = Run::boot("battery", Reply::new(204, ""));
    run.waiting_after(1);
    // Nothing known of the computer: no rule pauses.
    run.send(Message::Tick);
    assert!(run.app.is_working());

    // The charger is pulled: at the next check the loop is stopped as
    // Pause stops it, and no star is asked for.
    run.machine(|m| m.on_battery = Some(true));
    run.send(Message::Tick);
    run.paused_by(PauseReason::OnBattery);
    run.send(Message::Tick);
    assert_eq!(run.seen(CLAIM), 1);
    assert_eq!(text::pill(&run.app.model.status), "Paused: on battery");

    // Warm as well: battery is still the reason said. Plugged in, warm
    // is; cooled, the work goes on by itself.
    run.machine(|m| m.thermal = Some(Thermal::Serious));
    run.send(Message::Tick);
    assert_eq!(run.app.model.status, Status::Rule(PauseReason::OnBattery));
    run.machine(|m| m.on_battery = Some(false));
    run.send(Message::Tick);
    assert_eq!(run.app.model.status, Status::Rule(PauseReason::TooWarm));
    assert_eq!(run.seen(CLAIM), 1);
    run.machine(|m| m.thermal = Some(Thermal::Nominal));
    run.send(Message::Tick);
    run.waiting_after(2);
}

#[test]
fn resume_sets_a_rule_aside_until_its_state_changes() {
    let mut run = Run::boot("battery-resume", Reply::new(204, ""));
    run.waiting_after(1);
    run.machine(|m| m.on_battery = Some(true));
    run.send(Message::Tick);
    run.paused_by(PauseReason::OnBattery);

    // Resume: the work goes on, on battery, check after check.
    run.send(Message::TogglePause);
    run.waiting_after(2);
    run.send(Message::Tick);
    run.send(Message::Tick);
    assert!(run.app.is_working());

    // Plugged in and pulled again: the rule counts again.
    run.machine(|m| m.on_battery = Some(false));
    run.send(Message::Tick);
    assert!(run.app.is_working());
    run.machine(|m| m.on_battery = Some(true));
    run.send(Message::Tick);
    run.paused_by(PauseReason::OnBattery);

    // Switching the rule off lets the work go on too, and is kept.
    run.send(Message::SetRule(RuleChange::Battery(false)));
    run.waiting_after(3);
    run.until("the rule kept", |r| !r.kept().rules.pause_on_battery);

    // The person's own pause is not undone by a rule that ends.
    run.send(Message::SetRule(RuleChange::Battery(true)));
    run.paused_by(PauseReason::OnBattery);
    run.send(Message::TogglePause);
    run.waiting_after(4);
    run.send(Message::TogglePause);
    run.until("paused", |r| r.app.model.status == Status::Paused);
    run.machine(|m| m.on_battery = Some(false));
    run.send(Message::Tick);
    assert_eq!(run.app.model.status, Status::Paused);
    assert_eq!(run.seen(CLAIM), 4);
}

#[test]
fn resume_sets_aside_only_the_rules_that_hold_then() {
    let mut run = Run::boot("battery-idle", Reply::new(204, ""));
    run.waiting_after(1);
    run.send(Message::TogglePause);
    run.until("paused", |r| r.app.model.status == Status::Paused);
    run.machine(|m| m.on_battery = Some(true));
    // Resume on battery: the start checks the rules before any claim,
    // and battery is set aside. A rule that starts to hold later is not.
    run.send(Message::TogglePause);
    run.waiting_after(2);
    run.send(Message::SetRule(RuleChange::Idle(Some(5))));
    assert!(run.app.is_working(), "the idle time is not known here");
    run.machine(|m| m.idle_seconds = Some(0));
    run.send(Message::Tick);
    run.paused_by(PauseReason::NotIdle);
    run.machine(|m| m.idle_seconds = Some(300));
    run.send(Message::Tick);
    run.waiting_after(3);
    // The choices are kept as chosen.
    run.send(Message::SetRule(RuleChange::Between(Some((
        22 * 60,
        7 * 60,
    )))));
    run.until("the hours kept", |r| {
        r.kept().rules.only_between == Some((22 * 60, 7 * 60))
    });
    assert_eq!(run.kept().rules.only_when_idle_minutes, Some(5));
}

#[test]
fn analysis_limit_after_sleep_restarts_once() {
    let overrun = || {
        let error = anyhow::Error::new(AnalysisOverrun {
            tics: "261136679".into(),
            limit: Duration::from_secs(2 * 3600),
        });
        Message::Loop(0, FromLoop::Ended(Err(Arc::new(LoopError::Other(error)))))
    };
    let with_run = |message: Message, n: u64| match message {
        Message::Loop(_, item) => Message::Loop(n, item),
        other => other,
    };
    let mut run = Run::boot("overrun", Reply::new(204, ""));
    run.waiting_after(1);
    // The loop of this test is stopped first, so that the end told below
    // is the only one of its run.
    run.send(Message::TogglePause);
    run.until("paused", |r| r.app.model.status == Status::Paused);

    // An analysis past its limit ended the run (a clock that counted a
    // sleep can do that): the loop is started again, by itself.
    run.send(with_run(overrun(), 1));
    run.waiting_after(2);

    // A second time, with no star through in between: said, not retried.
    run.send(Message::TogglePause);
    run.until("paused", |r| r.app.model.status == Status::Paused);
    run.send(with_run(overrun(), 2));
    assert!(
        matches!(&run.app.model.status, Status::Error(text) if text.contains("more than")),
        "{:?}",
        run.app.model.status
    );
    assert!(!run.app.is_working());
    assert_eq!(run.seen(CLAIM), 2);
}

// ------------------------------------------------------------- the words

#[test]
fn the_welcome_says_what_this_version_does() {
    let uses = text::first_run::WHAT_IT_USES.join(" ");
    assert!(uses.contains("lowest priority"));
    assert!(uses.contains("500 MB a day"));
    // On by default (D17), so it is said.
    assert!(Settings::default().rules.pause_on_battery);
    assert!(uses.contains("pauses while this computer is on battery"));
    assert_eq!(text::megabytes(0), "0 MB");
    assert_eq!(text::megabytes(38_400_000), "38 MB");
    assert_eq!(text::megabytes(500_000_000), "500 MB");
    assert_eq!(text::megabytes(1_000_000_000), "1 GB");
    assert_eq!(text::megabytes(1_240_000_000), "1.2 GB");
}

// ----------------------------------------------------------- the priority

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn background_priority_is_set() {
    // What the loop runs at the start of each analysis thread.
    let setup = Setup {
        server: "http://127.0.0.1:9/".into(),
        bucket: None,
        store: Arc::new(MemoryStore::default()),
        state_dir: folder("priority").join("work"),
    };
    let parts = setup
        .parts(
            naturae_app::runner::Token::new(TOKEN.into()),
            Share::default(),
        )
        .unwrap_or_else(|e| panic!("{e:?}"));
    let start = parts
        .thread_start
        .expect("the analysis threads are lowered");
    let (before, after) = std::thread::spawn(move || {
        let before = platform::priority();
        start();
        (before, platform::priority())
    })
    .join()
    .unwrap();
    // Read back from the system: the thread's QoS class on macOS, its
    // nice value on Linux.
    assert!(matches!(before, Some(Priority::Other(_))), "{before:?}");
    assert_eq!(after, Some(Priority::Background));
    // Only that thread: this one is as it was.
    assert!(matches!(platform::priority(), Some(Priority::Other(_))));
    eprintln!("analysis thread priority: {before:?} -> {after:?}");
}

/// The token travels in the app's messages, which print with `{:?}` (a
/// log, a panic): no part of it may show there.
#[test]
fn a_message_never_prints_the_token() {
    let store = Arc::new(MemoryStore::default());
    store.save(Slot::Volunteer, TOKEN).unwrap();
    let setup = Setup {
        server: "http://127.0.0.1:9/".into(),
        bucket: None,
        store: store as Arc<dyn TokenStore + Send + Sync>,
        state_dir: std::env::temp_dir().join("naturae-app-never-made"),
    };
    let read = setup.load_token();
    assert_eq!(read.as_ref().unwrap().as_ref().unwrap().reveal(), TOKEN);
    let message = Message::Token(read);
    for printed in [format!("{message:?}"), format!("{message:#?}")] {
        assert!(!printed.contains(TOKEN), "{printed}");
        assert!(!printed.contains(&TOKEN[..8]), "{printed}");
        assert!(!printed.contains("nct_"), "{printed}");
        assert!(printed.contains("hidden"), "{printed}");
    }
}

/// A key pressed in the main window, as iced hands it over.
fn press(run: &mut Run, key: iced::keyboard::Key, modifiers: iced::keyboard::Modifiers) {
    let window = run.app.main_window().expect("a main window");
    run.send(Message::Key(window, key, modifiers));
}

#[test]
fn shortcuts_switch_screens_and_pause() {
    use iced::keyboard::{Key, Modifiers, key::Named};
    use naturae_app::app::Screen;
    let mut run = Run::boot("shortcuts", Reply::new(204, ""));
    run.waiting_after(1);
    let cmd = Modifiers::COMMAND;
    for (key, screen) in [
        ("2", Screen::Stars),
        ("3", Screen::Signals),
        ("4", Screen::Computer),
        ("1", Screen::Now),
        (",", Screen::Computer),
    ] {
        press(&mut run, Key::Character(key.into()), cmd);
        assert_eq!(run.app.screen, screen, "Cmd-{key}");
        assert_eq!(run.app.group(), naturae_app::wiki::Group::Compute);
    }
    // The digit alone is nothing.
    press(&mut run, Key::Character("1".into()), Modifiers::empty());
    assert_eq!(run.app.screen, Screen::Computer);

    // Space pauses, and resumes.
    press(&mut run, Key::Named(Named::Space), Modifiers::empty());
    run.until("paused by Space", |r| r.app.model.status == Status::Paused);
    assert!(!run.app.is_working());
    press(&mut run, Key::Named(Named::Space), Modifiers::empty());
    run.waiting_after(2);

    // Not over a page being read: there Space is not the work's.
    run.send(Message::Read(naturae_app::wiki::Msg::Go(
        naturae_app::wiki::Place::Home,
    )));
    press(&mut run, Key::Named(Named::Space), Modifiers::empty());
    assert!(run.app.is_working());
    assert!(matches!(
        run.app.model.status,
        Status::WaitingForStar { .. }
    ));
    // A shortcut of a screen comes back to computing.
    press(&mut run, Key::Character("1".into()), cmd);
    assert_eq!(run.app.screen, Screen::Now);
    assert_eq!(run.app.group(), naturae_app::wiki::Group::Compute);
}

#[test]
fn the_ring_walks_the_actions_and_enter_presses() {
    use iced::keyboard::{Key, Modifiers, key::Named};
    use naturae_app::app::Screen;
    use naturae_app::keys;
    let mut run = Run::boot("ring", Reply::new(204, ""));
    run.waiting_after(1);
    let window = run.app.main_window().unwrap();
    // The list is the one of the last drawing.
    let draw = |run: &Run| drop(naturae_app::view::view(&run.app, window));
    draw(&run);
    let count = keys::count(false);
    // The side bar's seven entries and the palette button; and the
    // state's button, in the states that have one.
    assert!(count >= 8, "{count} actions on Now");
    assert_eq!(run.app.ring, None);
    let tab = |run: &mut Run, modifiers| {
        press(run, Key::Named(Named::Tab), modifiers);
        drop(naturae_app::view::view(&run.app, window));
    };
    // Shift-Tab from nowhere is the last action; Tab goes round.
    tab(&mut run, Modifiers::SHIFT);
    assert_eq!(run.app.ring, Some(count - 1));
    tab(&mut run, Modifiers::empty());
    assert_eq!(run.app.ring, Some(0));
    // The entries of the side bar come first, in their order: three of
    // reading, then the four screens.
    for _ in 0..4 {
        tab(&mut run, Modifiers::empty());
    }
    assert!(matches!(
        keys::action(false, 4),
        Some(Message::Nav(Screen::Stars))
    ));
    press(&mut run, Key::Named(Named::Enter), Modifiers::empty());
    assert_eq!(run.app.screen, Screen::Stars);
    // Esc takes the ring away; Enter then does nothing.
    press(&mut run, Key::Named(Named::Escape), Modifiers::empty());
    assert_eq!(run.app.ring, None);
    run.send(Message::Nav(Screen::Now));
    press(&mut run, Key::Named(Named::Enter), Modifiers::empty());
    assert_eq!(run.app.screen, Screen::Now);
}

#[test]
fn larger_text_and_reduced_motion_are_kept() {
    let mut run = Run::boot("larger", Reply::new(204, ""));
    run.waiting_after(1);
    let window = run.app.main_window().unwrap();
    assert_eq!(run.app.scale_factor(window), 1.0);
    run.send(Message::SetLargerText(true));
    assert_eq!(run.app.scale_factor(window), 1.25);
    run.send(Message::SetReduceMotion(true));
    assert!(run.app.calm());
    run.until("the choices kept", |r| {
        r.kept().larger_text && r.kept().reduce_motion
    });
}
