//! The app behind its icon: closing the window keeps the work going, every
//! way out stops it the same way and waits for what is being written, the
//! icon and the panel say no more than the model knows, and the panel
//! goes under the icon. The site is an HTTP stub on `127.0.0.1`, the token
//! store is in memory (never the OS keychain), every folder is a
//! temporary one of the test, and nothing is asked of the system: no icon
//! is made, no signal is caught, no window is shown.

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
use iced::{Point, Size};
use naturae_app::app::{App, Background, Message, Options, Start};
use naturae_app::fixtures::{self, Recording};
use naturae_app::login::{Kind, Login};
use naturae_app::model::Status;
use naturae_app::platform::background::Wake;
use naturae_app::runner::{Outside, Setup, Stopped};
use naturae_app::screens::panel;
use naturae_app::settings;
use naturae_app::tray::{self, Click, Look, Spot};
use naturae_client::token::{Slot, TokenStore};
use time::UtcOffset;

const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";
const CLAIM: &str = "POST /api/v1/compute/tasks/claim";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "naturae-app-background-{}-{name}",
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

/// The app against a stub site that has no star to give, with its tasks
/// run as iced would.
struct Run {
    app: App,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    stub: Stub,
    dir: PathBuf,
}

impl Run {
    fn boot(name: &str, background: Background) -> Self {
        Self::boot_with(name, background, Login::none(), false, false)
    }

    /// As [`Run::boot`], with this "start at login", started at login or
    /// not, as the demo build or not.
    fn boot_with(
        name: &str,
        background: Background,
        login: Login,
        hidden: bool,
        demo: bool,
    ) -> Self {
        let dir = folder(name);
        let stub = Stub::start_sequences(HashMap::from([(
            "/api/v1/compute/tasks/claim".to_string(),
            vec![Reply::ok(r#"{"task":null,"retry_after":900}"#)],
        )]));
        let store = Arc::new(MemoryStore::default());
        store.save(Slot::Volunteer, TOKEN).unwrap();
        let start = Instant::now();
        let options = Options {
            start: Start::Live(Setup {
                server: stub.base(),
                bucket: None,
                store: store as Arc<dyn TokenStore + Send + Sync>,
                state_dir: dir.join("work"),
            }),
            mode: None,
            at: None,
            size: None,
            launched: start,
            offset: UtcOffset::UTC,
            demo,
            outside: Outside {
                opener: Arc::new(|_: &str| Ok(())),
                pace: Arc::new(|_: Duration, _: &AtomicBool| {}),
                now: Arc::new(move || start),
                machine: Arc::new(naturae_app::rules::Machine::default),
            },
            computer_name: Some("Test laptop".into()),
            background,
            rehearsal: Vec::new(),
            login,
            hidden,
        };
        let (tx, rx) = channel();
        let (app, task) = App::boot(options);
        let mut run = Run {
            app,
            tx,
            rx,
            stub,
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

    fn claims(&self) -> usize {
        self.stub.seen().iter().filter(|l| *l == CLAIM).count()
    }

    /// The loop asked the site for a star `n` times, and waits for one.
    #[track_caller]
    fn waiting_after(&mut self, n: usize) {
        self.until("the loop waiting for a star", |r| {
            r.claims() == n
                && r.app.is_working()
                && matches!(r.app.model.status, Status::WaitingForStar { .. })
        });
    }

    fn kept(&self) -> settings::Settings {
        settings::load(&self.dir.join("app"))
    }

    fn tray(&mut self, event: tray::Event) {
        self.send(Message::Wake(Wake::Tray(event)));
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.app.update(Message::Quit);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn click() -> tray::Event {
    tray::Event::Click(Click {
        x: 1808.0,
        y: 0.0,
        width: 76.0,
        height: 66.0,
        cursor: (1840.0, 30.0),
    })
}

// ------------------------------------------------------- start at login

/// A home folder of the test, and the program a bundle would name.
fn login_in(name: &str) -> (PathBuf, Login) {
    let home = folder(name).join("home");
    let program = std::path::Path::new("/Applications/Naturae.app/Contents/MacOS/naturae-app");
    let login = Login::at(Kind::LaunchAgent, &home, program);
    (login.file().unwrap(), login)
}

#[test]
fn started_at_login_there_is_no_window_until_it_is_asked_for() {
    let mut run = Run::boot_with("hidden", Background::Assumed, Login::none(), true, false);
    assert!(run.app.main_window().is_none());
    // The work starts all the same.
    run.waiting_after(1);
    assert!(run.app.is_working() && run.app.main_window().is_none());
    run.tray(tray::Event::Open);
    assert!(run.app.main_window().is_some());

    // Without an icon there would be no way to the window: it opens.
    let run = Run::boot_with(
        "hidden-no-icon",
        Background::NoTray,
        Login::none(),
        true,
        false,
    );
    assert!(run.app.main_window().is_some());
}

#[test]
fn the_switch_asks_the_system_and_shows_what_it_says() {
    let (file, login) = login_in("login-switch");
    let mut run = Run::boot_with("login-switch-app", Background::Assumed, login, false, false);
    // Off by default (D14): nothing was written.
    assert!(!run.app.starts_at_login() && !file.exists());

    run.send(Message::LoginItem(true));
    assert!(run.app.starts_at_login() && file.is_file());
    assert!(run.app.login_failure().is_none());
    run.send(Message::LoginItem(false));
    assert!(!run.app.starts_at_login() && !file.exists());

    // A folder that cannot be written: the switch stays off and says so.
    std::fs::remove_dir_all(file.parent().unwrap().parent().unwrap()).unwrap();
    std::fs::write(file.parent().unwrap().parent().unwrap(), "in the way").unwrap();
    run.send(Message::LoginItem(true));
    assert!(!run.app.starts_at_login());
    assert!(run.app.login_failure().is_some());
}

/// An entry that names another place is never rewritten at start: it is
/// shown on "This computer", and changed when the person turns the switch.
#[test]
fn an_app_that_was_moved_is_shown_and_renamed_only_when_asked() {
    let (file, login) = login_in("login-moved");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let old = naturae_app::login::launch_agent(std::path::Path::new(
        "/Applications/Old place.app/Contents/MacOS/naturae-app",
    ));
    std::fs::write(&file, &old).unwrap();
    let mut run = Run::boot_with("login-moved-app", Background::Assumed, login, false, false);
    assert!(run.app.starts_at_login());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        old,
        "left as it was"
    );
    assert_eq!(
        run.app.login_names_other(),
        Some("/Applications/Old place.app/Contents/MacOS/naturae-app")
    );

    run.send(Message::LoginItem(true));
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.contains("/Applications/Naturae.app/"), "{written}");
    assert!(run.app.login_names_other().is_none());
}

/// A test build must never install itself at login, whatever it is handed.
#[test]
fn the_demo_build_never_installs_itself() {
    let (file, login) = login_in("login-demo");
    let mut run = Run::boot_with("login-demo-app", Background::Assumed, login, false, true);
    assert!(!run.app.login().can_change());
    assert!(run.app.login().note().unwrap().contains("demo"));
    run.send(Message::LoginItem(true));
    assert!(!run.app.starts_at_login());
    assert!(!file.exists() && !file.parent().unwrap().exists());
}

#[test]
fn closing_the_window_keeps_working() {
    let mut run = Run::boot("close", Background::Assumed);
    run.waiting_after(1);
    let window = run.app.main_window().expect("the app opens its window");

    run.send(Message::CloseRequested(window));
    assert!(run.app.main_window().is_none());
    // The same run of the loop goes on: not stopped, not started again.
    assert!(run.app.is_working() && !run.app.loop_done());
    assert!(matches!(
        run.app.model.status,
        Status::WaitingForStar { .. }
    ));
    assert_eq!(run.claims(), 1);
    // The first time, the panel says where the app went; and that it was
    // said is kept.
    assert!(run.app.panel_window().is_some() && run.app.panel_notice());
    run.until("told once", |r| r.kept().background_told);

    // The work is paused and resumed from the icon's menu with no window:
    // the loop ends, and a new run asks the site again.
    assert_eq!(run.app.tray_look().1.toggle, Some("Pause"));
    run.tray(tray::Event::Toggle);
    run.until("paused", |r| r.app.model.status == Status::Paused);
    assert_eq!(run.app.tray_look().1.toggle, Some("Resume"));
    run.tray(tray::Event::Toggle);
    run.waiting_after(2);
    assert!(run.app.main_window().is_none());

    // A second launch (or "Open window") brings the window back and puts
    // the panel away.
    run.send(Message::Wake(Wake::Show));
    let again = run.app.main_window().expect("the window is open again");
    assert!(run.app.panel_window().is_none());
    // Shown while it is open, it stays the same window.
    run.tray(tray::Event::Open);
    assert_eq!(run.app.main_window(), Some(again));

    // Closed a second time, nothing is said again.
    run.send(Message::CloseRequested(again));
    assert!(run.app.main_window().is_none() && run.app.panel_window().is_none());
    assert!(run.app.is_working());
    assert_eq!(run.claims(), 2);
}

#[test]
fn the_panel_opens_on_a_click_and_closes_when_left() {
    let mut run = Run::boot("panel", Background::Assumed);
    run.waiting_after(1);
    assert!(run.app.panel_window().is_none());

    run.tray(click());
    let panel = run.app.panel_window().expect("a click opens the panel");
    assert!(!run.app.panel_notice());
    assert!(run.app.is_panel(panel));
    assert!(!run.app.is_panel(run.app.main_window().unwrap()));
    // A second click puts it away.
    run.tray(click());
    assert!(run.app.panel_window().is_none());

    // It closes when the keyboard leaves it, once it has had it: what
    // comes before it first has the keyboard does not count.
    run.tray(click());
    let panel = run.app.panel_window().unwrap();
    run.send(Message::Focus(panel, false));
    assert_eq!(run.app.panel_window(), Some(panel));
    run.send(Message::Focus(panel, true));
    // The main window losing the keyboard is not the panel losing it.
    run.send(Message::Focus(run.app.main_window().unwrap(), false));
    assert_eq!(run.app.panel_window(), Some(panel));
    run.send(Message::Focus(panel, false));
    assert!(run.app.panel_window().is_none());

    // Closing the panel is not closing the app, nor its window.
    run.tray(click());
    let panel = run.app.panel_window().unwrap();
    run.send(Message::CloseRequested(panel));
    assert!(run.app.panel_window().is_none() && run.app.main_window().is_some());
    assert!(run.app.is_working());
    // "Open window" in the panel.
    run.tray(click());
    run.send(Message::Show);
    assert!(run.app.panel_window().is_none() && run.app.main_window().is_some());
    assert_eq!(run.claims(), 1);
}

#[test]
fn closing_without_an_icon_asks_first() {
    let mut run = Run::boot("no-tray", Background::NoTray);
    run.waiting_after(1);
    let window = run.app.main_window().unwrap();

    // The window stays and asks; the work goes on meanwhile.
    run.send(Message::CloseRequested(window));
    assert!(run.app.leaving() && run.app.main_window() == Some(window));
    assert!(run.app.is_working());
    run.send(Message::StayOpen);
    assert!(!run.app.leaving() && run.app.main_window() == Some(window));

    // "Keep working": no window, no icon, the same run of the loop; a
    // panel that could not be placed anywhere is not opened.
    run.send(Message::CloseRequested(window));
    run.send(Message::KeepWorking);
    assert!(run.app.main_window().is_none() && run.app.panel_window().is_none());
    assert!(run.app.is_working() && !run.app.loop_done());
    assert_eq!(run.claims(), 1);
    // The way back is a second launch.
    run.send(Message::Wake(Wake::Show));
    assert!(run.app.main_window().is_some() && !run.app.leaving());

    // Where the app does not live behind an icon at all (a picture, the
    // tour), closing the window is quitting, as before.
    let mut plain = Run::boot("no-background", Background::Off);
    plain.waiting_after(1);
    let window = plain.app.main_window().unwrap();
    plain.send(Message::CloseRequested(window));
    assert!(plain.app.loop_done());
}

/// Whether `task` ends the program.
fn exits(task: iced::Task<Message>) -> bool {
    let Some(mut stream) = iced_runtime::task::into_stream(task) else {
        return false;
    };
    matches!(
        iced::futures::executor::block_on(stream.next()),
        Some(iced_runtime::Action::Exit)
    )
}

#[test]
fn quit_from_tray_saves_and_exits() {
    // Quit in the icon's menu; Quit in the panel or the window; a signal.
    let ways = [
        ("menu", Message::Wake(Wake::Tray(tray::Event::Quit))),
        ("panel", Message::Quit),
        ("signal", Message::Wake(Wake::Quit)),
    ];
    for (name, way) in ways {
        let mut run = Run::boot(&format!("quit-{name}"), Background::Assumed);
        run.waiting_after(1);
        let window = run.app.main_window().unwrap();
        run.send(Message::CloseRequested(window));
        assert!(!run.app.loop_done());

        // A choice made a moment before: its write is under way.
        run.send(Message::SetDailyCap(Some(250)));
        let started = Instant::now();
        let task = run.app.update(way);
        let took = started.elapsed();

        // When Quit returns, the loop has ended, the choice is in the
        // file, and what is left is the end of the program.
        assert!(run.app.loop_done(), "{name}");
        assert_eq!(run.kept().daily_cap_mb, Some(250), "{name}");
        assert!(exits(task), "{name}");
        // Nothing in hand: no waiting for an analysis.
        assert!(took < Duration::from_millis(1500), "{name}: {took:?}");
        // The same again finds everything done (what macOS asks before
        // it terminates the app, after a Quit that already ran).
        assert_eq!(
            run.app.shutdown().run(),
            Stopped {
                loop_ended: true,
                written: true
            }
        );
        assert_eq!(run.claims(), 1, "{name}");
    }
}

#[test]
fn the_shutdown_outside_the_window_stops_the_same_loop() {
    // What a signal does when the window's thread does not answer, and
    // what macOS's "terminate" does: no message, the shutdown alone.
    let mut run = Run::boot("outside", Background::Assumed);
    run.waiting_after(1);
    run.send(Message::SetDailyCap(Some(300)));
    let outside = run.app.shutdown().clone();
    assert!(!run.app.loop_done());
    let stopped = std::thread::spawn(move || outside.run()).join().unwrap();
    assert_eq!(
        stopped,
        Stopped {
            loop_ended: true,
            written: true
        }
    );
    assert!(run.app.loop_done());
    assert_eq!(run.kept().daily_cap_mb, Some(300));
}

#[test]
fn the_icon_says_no_more_than_the_model_knows() {
    let at = time::OffsetDateTime::UNIX_EPOCH;
    let every = [
        Status::Starting,
        Status::Working,
        Status::Pausing,
        Status::Paused,
        Status::DailyLimit { cap_mb: 500 },
        Status::WaitingForStar { next: at },
        Status::Offline { next: at },
        Status::Held { next: at },
        Status::ComputeOff,
        Status::UpdateNeeded("newer".into()),
        Status::Disconnected,
        Status::NotInTest,
        Status::Blocked,
        Status::TooManyDevices,
        Status::Busy,
        Status::NotConnected,
        Status::Error("no".into()),
    ];
    for status in &every {
        let look = tray::look(status);
        // The pulse: only while a star may be under search here.
        assert_eq!(
            look == Look::Working,
            matches!(status, Status::Working | Status::Pausing),
            "{status:?}"
        );
        // The dot: only the two states the plan names.
        assert_eq!(
            look == Look::Attention,
            matches!(status, Status::UpdateNeeded(_) | Status::Disconnected),
            "{status:?}"
        );
        // The menu offers to pause only what runs, to resume only what
        // the window's own button would resume.
        let toggle = tray::toggles(status)
            .then(|| naturae_app::text::action(status))
            .flatten();
        match toggle {
            Some("Pause") => assert!(status.is_running(), "{status:?}"),
            Some("Resume") => assert_eq!(*status, Status::Paused),
            Some("Try again") => assert!(!status.is_running(), "{status:?}"),
            None => {}
            other => panic!("{status:?}: {other:?}"),
        }
        assert!(
            !matches!(status, Status::Pausing | Status::NotConnected) || toggle.is_none(),
            "{status:?}"
        );
    }

    // The states of the recorded run, as the whole model has them.
    let recording = Recording::repository().unwrap();
    let state = |name: &str| fixtures::model(name, &recording).unwrap();
    for (name, look, toggle) in [
        ("searching", Look::Working, Some("Pause")),
        ("first-star", Look::Working, Some("Pause")),
        ("waiting", Look::Still, Some("Pause")),
        ("paused", Look::Still, Some("Resume")),
        ("daily-limit", Look::Still, None),
        ("offline", Look::Still, Some("Pause")),
        ("compute-off", Look::Still, Some("Pause")),
        ("update-needed", Look::Attention, None),
        ("disconnected", Look::Attention, None),
        ("blocked", Look::Still, None),
        ("error", Look::Still, Some("Try again")),
    ] {
        let model = state(name);
        assert_eq!(tray::look(&model.status), look, "{name}");
        let lines = tray::lines(&model);
        assert_eq!(lines.toggle, toggle, "{name}");
        assert_eq!(
            lines.status,
            naturae_app::text::pill(&model.status),
            "{name}"
        );
    }

    // The pictures. Still is the mark as it is in the file.
    let template = tray::template();
    assert_eq!((template.width, template.height), (36, 36));
    let alpha = |p: &tray::Picture| {
        p.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| c[3])
            .collect::<Vec<u8>>()
    };
    let colour = |p: &tray::Picture| {
        p.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|c| c[..3].to_vec())
            .collect::<Vec<u8>>()
    };
    let still = tray::picture(Look::Still, 3);
    assert_eq!(alpha(&still), alpha(&template));
    assert_eq!(still, tray::picture(Look::Still, 0), "still does not move");
    // Working: the same mark, only fainter, never gone, and the first
    // frame is the mark itself (that there are at most four frames a
    // second is checked where the number is written).
    assert_eq!(alpha(&tray::picture(Look::Working, 0)), alpha(&template));
    let mut faintest = 1.0_f32;
    for step in 0..tray::PULSE_FRAMES {
        let frame = tray::picture(Look::Working, step);
        assert_eq!(
            colour(&frame),
            colour(&still),
            "nothing moves or changes colour"
        );
        assert!(
            alpha(&frame)
                .iter()
                .zip(alpha(&template))
                .all(|(a, b)| *a <= b)
        );
        assert!(
            alpha(&frame)
                .iter()
                .zip(alpha(&template))
                .all(|(a, b)| (*a == 0) == (b == 0))
        );
        faintest = faintest.min(tray::pulse(step));
    }
    assert!((0.3..0.5).contains(&faintest), "{faintest}");
    assert_eq!(
        tray::picture(Look::Working, tray::PULSE_FRAMES),
        tray::picture(Look::Working, 0)
    );
    // Attention: the mark with a dot in the lower right corner, and
    // nothing else changed.
    let dotted = tray::picture(Look::Attention, 0);
    let mut changed = 0;
    for (i, (a, b)) in alpha(&dotted).iter().zip(alpha(&template)).enumerate() {
        let (x, y) = (i as u32 % 36, i as u32 / 36);
        if *a != b {
            changed += 1;
            assert!(x >= 18 && y >= 18, "({x}, {y})");
        }
    }
    assert!(changed > 40, "{changed}");
    assert_eq!(alpha(&dotted)[36 * 30 + 30], 255, "the middle of the dot");
}

#[test]
fn the_panel_names_the_star_it_knows() {
    let recording = Recording::repository().unwrap();
    let state = |name: &str| fixtures::model(name, &recording).unwrap();
    let heading = |name: &str| panel::heading(&state(name)).0;

    // A star in hand, by the step it is at; never "searching" before the
    // search.
    assert_eq!(heading("first-star"), "Now downloading");
    assert_eq!(heading("downloading"), "Now downloading");
    assert_eq!(heading("searching"), "Now searching");
    // Nothing in hand: the last star searched, as such.
    for name in ["paused", "waiting", "offline", "disconnected", "no-signal"] {
        assert_eq!(heading(name), "Last searched", "{name}");
    }
    // No star yet: neither a name nor a chart of one.
    let first = state("first-star");
    assert!(first.shown().is_none());
    assert_eq!(panel::chart_caption(&first), None);
    // The chart is of the last finished star: said, when the heading is
    // of another one.
    let searching = state("searching");
    let shown = searching.shown().expect("a star was finished before");
    let in_hand = searching.strip().expect("a star is in hand");
    assert_ne!(shown.tic, in_hand.tic);
    assert_eq!(panel::heading(&searching).1, format!("TIC {}", in_hand.tic));
    assert_eq!(
        panel::chart_caption(&searching),
        Some(format!("Last searched: TIC {}", shown.tic))
    );
    assert_eq!(panel::chart_caption(&state("paused")), None);
    assert!(panel::NOTICE.contains("keeps working in the menu bar"));
}

#[test]
fn the_panel_goes_under_the_icon() {
    let panel = tray::PANEL;
    // The numbers macOS gave on a dense screen: physical pixels.
    let tray::Event::Click(seen) = click() else {
        unreachable!()
    };
    let spot = seen.spot(2.0, Some((0.0, 1512.0)));
    assert_eq!(
        spot,
        Spot {
            x: 904.0,
            y: 0.0,
            width: 38.0,
            height: 33.0,
            screen: Some((0.0, 1512.0))
        }
    );
    // Centred under the icon.
    assert_eq!(tray::place(spot, panel), Point::new(923.0 - 190.0, 39.0));
    // Near the right side of the screen, and the left: inside it.
    let right = Spot { x: 1460.0, ..spot };
    assert_eq!(tray::place(right, panel).x, 1512.0 - panel.width - 8.0);
    let left = Spot { x: 20.0, ..spot };
    assert_eq!(tray::place(left, panel).x, 8.0);
    // On a second screen to the right, inside that one.
    let second = Spot {
        x: 1530.0,
        screen: Some((1512.0, 3432.0)),
        ..spot
    };
    assert_eq!(tray::place(second, panel).x, 1520.0);
    // A tray at the bottom of the screen: above the icon.
    let taskbar = Spot {
        x: 1700.0,
        y: 1040.0,
        width: 24.0,
        height: 40.0,
        screen: None,
    };
    let at = tray::place(taskbar, Size::new(380.0, 430.0));
    assert_eq!(at, Point::new(1712.0 - 190.0, 1040.0 - 430.0 - 6.0));
    // No rectangle from the system: the cursor stands in for the icon.
    let blind = Click {
        cursor: (800.0, 20.0),
        ..Click::default()
    };
    assert_eq!(
        blind.spot(0.0, None),
        Spot {
            x: 800.0,
            y: 20.0,
            width: 0.0,
            height: 0.0,
            screen: None
        }
    );
}
