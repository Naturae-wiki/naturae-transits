//! Reading and computing in one window: which group the window opens on,
//! the history of the Read screens, and that the computing screens are
//! what they were. The app runs without a window, as in tests/first_run.rs:
//! its tasks are run here and their messages handed back to `update`.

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
use naturae_app::app::{App, Message, Options, Screen, Start};
use naturae_app::fixtures::{self, Recording};
use naturae_app::runner::{Outside, Setup};
use naturae_app::settings::{self, Settings};
use naturae_app::wiki::{Group, History, Msg, Place, opening_group};
use naturae_client::token::{Slot, TokenStore};
use time::UtcOffset;

const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";

// A token store in memory: no test touches the OS keychain.
#[derive(Default)]
struct MemoryStore(Mutex<HashMap<bool, String>>);

fn key(slot: Slot) -> bool {
    slot == Slot::Verifier
}

impl TokenStore for MemoryStore {
    fn load(&self, slot: Slot) -> anyhow::Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(&key(slot)).cloned())
    }
    fn save(&self, slot: Slot, token: &str) -> anyhow::Result<()> {
        self.0.lock().unwrap().insert(key(slot), token.to_string());
        Ok(())
    }
    fn delete(&self, slot: Slot) -> anyhow::Result<()> {
        self.0.lock().unwrap().remove(&key(slot));
        Ok(())
    }
}

/// The app, a stub site, and everything the app would touch outside.
struct Run {
    app: App,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    stub: Stub,
    dir: PathBuf,
}

fn temp_dir() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "naturae-app-wiki-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

impl Run {
    /// Starts the app against a stub site with `routes`; `token` is what
    /// the store holds as the app opens, and `before` prepares the run's
    /// folder (the settings of an earlier run).
    fn boot(
        routes: Vec<(&str, Vec<Reply>)>,
        token: Option<&str>,
        before: impl FnOnce(&std::path::Path),
    ) -> Self {
        let mut routes: HashMap<String, Vec<Reply>> = routes
            .into_iter()
            .map(|(path, replies)| (path.to_string(), replies))
            .collect();
        // Once working: no star to give.
        routes.insert(
            "/api/v1/compute/tasks/claim".to_string(),
            vec![Reply::ok(r#"{"task":null,"retry_after":900}"#)],
        );
        let stub = Stub::start_sequences(routes);
        let store = Arc::new(MemoryStore::default());
        if let Some(token) = token {
            store.save(Slot::Volunteer, token).unwrap();
        }
        let dir = temp_dir();
        std::fs::create_dir_all(&dir).unwrap();
        before(&dir);
        let opened = Arc::new(Mutex::new(Vec::new()));
        let pages = Arc::clone(&opened);
        // A clock that moves only when the test says so.
        let start = Instant::now();
        let passed = Arc::new(Mutex::new(Duration::ZERO));
        let (clock, waited) = (Arc::clone(&passed), Arc::clone(&passed));
        let outside = Outside {
            opener: Arc::new(move |url: &str| {
                pages.lock().unwrap().push(url.to_string());
                Ok(())
            }),
            pace: Arc::new(move |wait: Duration, _: &AtomicBool| {
                *waited.lock().unwrap() += wait;
            }),
            now: Arc::new(move || start + *clock.lock().unwrap()),
        };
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
            launched: Instant::now(),
            offset: UtcOffset::UTC,
            demo: false,
            outside,
            computer_name: Some("Test laptop".into()),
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

    /// Runs a task as iced would: its messages come back to `update`.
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

    /// A message, as from a click or a key.
    fn send(&mut self, message: Message) {
        let task = self.app.update(message);
        self.spawn(task);
    }

    fn read(&mut self, msg: Msg) {
        self.send(Message::Read(msg));
    }

    /// Handles what the tasks produce until `done`; fails after 20 s.
    #[track_caller]
    fn until(&mut self, what: &str, done: impl Fn(&Run) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            let left = end.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok(message) => self.send(message),
                Err(_) if left.is_zero() => panic!("never came: {what}"),
                Err(_) => {}
            }
        }
    }

    fn app_dir(&self) -> PathBuf {
        self.dir.join("app")
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.app.update(Message::Quit);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// --------------------------------------------------------- where it opens

#[test]
fn first_run_opens_read_when_not_linked() {
    assert_eq!(opening_group(None, false), Group::Read);
    let mut run = Run::boot(vec![], None, |_| {});
    run.until("the token was looked for", |r| {
        r.app.model.connecting.is_some()
    });
    assert_eq!(run.app.group(), Group::Read);
    assert_eq!(run.app.reading.history.current(), &Place::Home);
    // The way to connect is one click away, under Compute, and it is the
    // same first run as before.
    run.send(Message::Nav(Screen::Now));
    assert_eq!(run.app.group(), Group::Compute);
    assert!(run.app.model.connecting.is_some());
    // Nothing was asked of the site: no window shows the Read screen here.
    assert!(run.stub.seen().is_empty(), "{:?}", run.stub.seen());
}

#[test]
fn first_run_opens_now_when_linked() {
    assert_eq!(opening_group(None, true), Group::Compute);
    let mut run = Run::boot(vec![], Some(TOKEN), |_| {});
    run.until("the work started", |r| r.app.is_working());
    assert_eq!(run.app.group(), Group::Compute);
    assert_eq!(run.app.screen, Screen::Now);
}

#[test]
fn the_last_group_is_remembered() {
    // What was used last wins over whether the computer is linked.
    assert_eq!(opening_group(Some(Group::Read), true), Group::Read);
    assert_eq!(opening_group(Some(Group::Compute), false), Group::Compute);

    // Linked, and the person goes to read: the choice is written to the
    // app's own folder, beside the work folder and never inside it.
    let mut run = Run::boot(vec![], Some(TOKEN), |_| {});
    run.until("the work started", |r| r.app.is_working());
    run.read(Msg::Go(Place::Search));
    assert_eq!(run.app.group(), Group::Read);
    let file = run.app_dir().join("settings.json");
    run.until("the settings were written", |_| file.exists());
    assert_eq!(settings::load(&run.app_dir()).last_group, Some(Group::Read));
    assert!(!run.dir.join("work").join("settings.json").exists());
    drop(run);

    // The next start opens on Read although the computer is linked.
    let mut run = Run::boot(vec![], Some(TOKEN), |dir| {
        settings::save(&dir.join("app"), &Settings::default().on(Group::Read)).unwrap();
    });
    run.until("the work started", |r| r.app.is_working());
    assert_eq!(run.app.group(), Group::Read);

    // And on Compute although it is not, when that was used last.
    let mut run = Run::boot(vec![], None, |dir| {
        settings::save(&dir.join("app"), &Settings::default().on(Group::Compute)).unwrap();
    });
    run.until("the token was looked for", |r| {
        r.app.model.connecting.is_some()
    });
    assert_eq!(run.app.group(), Group::Compute);
}

#[test]
fn settings_keep_what_they_do_not_know() {
    let dir = temp_dir();
    // No file, or a broken one: the defaults.
    assert_eq!(settings::load(&dir).last_group, None);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), b"{ not json").unwrap();
    assert_eq!(settings::load(&dir).last_group, None);
    // A file of a later version: its other fields survive a save.
    std::fs::write(
        dir.join("settings.json"),
        br#"{"version":1,"last_group":"compute","jobs":2,"rules":{"battery":true}}"#,
    )
    .unwrap();
    let mut settings = settings::load(&dir);
    assert_eq!(settings.last_group, Some(Group::Compute));
    settings.last_group = Some(Group::Read);
    settings::save(&dir, &settings).unwrap();
    let text = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["version"], 1);
    assert_eq!(json["last_group"], "read");
    assert_eq!(json["jobs"], 2);
    assert_eq!(json["rules"]["battery"], true);
    // A group this version does not know is no group.
    std::fs::write(dir.join("settings.json"), br#"{"last_group":"play"}"#).unwrap();
    assert_eq!(settings::load(&dir).last_group, None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        settings::save(&dir.join("new"), &Settings::default()).unwrap();
        assert_eq!(mode(&dir.join("new")), 0o700);
        assert_eq!(mode(&dir.join("new").join("settings.json")), 0o600);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------- history

#[test]
fn history_back_and_forward() {
    let mut history = History::default();
    assert_eq!(history.current(), &Place::Home);
    assert!(!history.can_back() && !history.can_forward());
    assert!(!history.back() && !history.forward());

    let physics = Place::Subject("physics".into());
    history.go(physics.clone());
    history.go(Place::Search);
    assert_eq!(history.current(), &Place::Search);
    assert!(history.back());
    assert_eq!(history.current(), &physics);
    assert!(history.back());
    assert_eq!(history.current(), &Place::Home);
    assert!(!history.back());
    assert!(history.forward());
    assert_eq!(history.current(), &physics);
    assert!(history.can_back() && history.can_forward());

    // Going somewhere new forgets what was ahead.
    history.go(Place::Saved);
    assert!(!history.can_forward());
    assert!(history.back());
    assert_eq!(history.current(), &physics);
    // Going where one already is adds nothing.
    history.go(physics.clone());
    assert!(history.back());
    assert_eq!(history.current(), &Place::Home);

    // A long session keeps a bounded history, and the newest places.
    let mut history = History::default();
    for n in 0..500 {
        history.go(Place::Subject(format!("s{n}")));
    }
    assert_eq!(history.current(), &Place::Subject("s499".into()));
    let mut steps = 0;
    while history.back() {
        steps += 1;
    }
    assert!(steps < 200, "{steps}");

    // The same through the app, by the messages of the buttons and keys.
    let mut run = Run::boot(vec![], None, |_| {});
    run.until("the token was looked for", |r| {
        r.app.model.connecting.is_some()
    });
    run.read(Msg::Go(physics.clone()));
    run.read(Msg::Go(Place::Search));
    run.read(Msg::Back);
    assert_eq!(run.app.reading.history.current(), &physics);
    run.read(Msg::Back);
    run.read(Msg::Back);
    assert_eq!(run.app.reading.history.current(), &Place::Home);
    run.read(Msg::Forward);
    assert_eq!(run.app.reading.history.current(), &physics);
    // Computing in between does not lose the place.
    run.send(Message::Nav(Screen::Stars));
    run.read(Msg::Forward);
    assert_eq!(run.app.group(), Group::Read);
    assert_eq!(run.app.reading.history.current(), &Place::Search);
}

// ------------------------------------------------- computing is untouched

#[test]
fn computing_screens_unchanged() {
    // The four screens of computing, by the names they had.
    let names: Vec<&str> = Screen::ALL.iter().map(|s| s.name()).collect();
    assert_eq!(names, ["Now", "My stars", "Signals", "This computer"]);

    // Every recorded state of the computing screens: going to read and
    // back changes nothing of what they are drawn from.
    let recording = Recording::repository().unwrap();
    for (state, _) in fixtures::STATES {
        let model = fixtures::model(state, &recording).unwrap();
        let before = format!("{model:?}");
        let (mut app, _) = App::boot(Options {
            start: Start::Screenshot {
                model: Box::new(model),
                path: PathBuf::from("unused.png"),
                read: None,
            },
            mode: None,
            at: None,
            size: None,
            launched: Instant::now(),
            offset: UtcOffset::UTC,
            demo: false,
            outside: Outside::real(),
            computer_name: None,
        });
        assert_eq!(app.group(), Group::Compute, "{state}");
        assert_eq!(app.screen, Screen::Now, "{state}");
        let title = app.title(iced::window::Id::unique());
        let _ = app.update(Message::Read(Msg::Go(Place::Home)));
        assert_eq!(app.group(), Group::Read, "{state}");
        let _ = app.update(Message::Read(Msg::Go(Place::Search)));
        let _ = app.update(Message::Read(Msg::Back));
        let _ = app.update(Message::Nav(Screen::Now));
        assert_eq!(app.group(), Group::Compute, "{state}");
        assert_eq!(format!("{:?}", app.model), before, "{state}");
        // The window's title still carries the work's status.
        assert_eq!(app.title(iced::window::Id::unique()), title, "{state}");
    }
}
