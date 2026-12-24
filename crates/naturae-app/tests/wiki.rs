//! Reading and computing in one window: which group the window opens on,
//! the history of the Read screens, what they ask of the site, and that
//! the computing screens are what they were. The app runs without a
//! window, as in tests/first_run.rs: its tasks are run here and their
//! messages handed back to `update`. The site is an HTTP stub that answers
//! with the fixtures of `naturae-wiki`.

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
use naturae_app::wiki::search::DEBOUNCE;
use naturae_app::wiki::{self, Failure, Group, History, Msg, Place, opening_group};
use naturae_client::token::{Slot, TokenStore};
use naturae_wiki::types::{Page, Popular, SearchResults, Status};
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
    opened: Arc<Mutex<Vec<String>>>,
    passed: Arc<Mutex<Duration>>,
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
            machine: Arc::new(naturae_app::rules::Machine::default),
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
            background: naturae_app::app::Background::Off,
            rehearsal: Vec::new(),
            login: naturae_app::login::Login::none(),
            hidden: false,
        };
        let (tx, rx) = channel();
        let (app, task) = App::boot(options);
        let mut run = Run {
            app,
            tx,
            rx,
            stub,
            opened,
            passed,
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

    /// Handles what the tasks produce for a while.
    fn settle(&mut self, time: Duration) {
        let end = Instant::now() + time;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            if let Ok(message) = self.rx.recv_timeout(left) {
                self.send(message);
            }
        }
    }

    /// The requests the site saw that are not the work loop's.
    fn wiki_requests(&self) -> Vec<String> {
        self.stub
            .seen()
            .into_iter()
            .filter(|line| !line.contains("/api/v1/compute/"))
            .collect()
    }

    /// The window is there: from now on the Read screens may ask the site.
    fn window(&mut self) {
        self.send(Message::Opened(iced::window::Id::unique()));
    }

    /// Moves the app's clock.
    fn advance(&mut self, by: Duration) {
        *self.passed.lock().unwrap() += by;
    }

    /// The addresses handed to the browser.
    fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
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

/// A fixture of `naturae-wiki`: an answer of the demo world's site.
fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../naturae-wiki/tests/fixtures")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

const KEPLER: &str = "mechanics/gravitation-and-central-forces/keplers-laws";
const GAS: &str = "thermodynamics/first-law/ideal-gas-processes";
const FIGURE: &str = "/figures/thermodynamics/first-law/four-processes.svg";

/// The site's reading API, as the demo world answers it.
fn site() -> Vec<(&'static str, Vec<Reply>)> {
    vec![
        (
            "/api/v1/subjects",
            vec![Reply::ok(fixture("subjects.json"))],
        ),
        ("/api/v1/popular", vec![Reply::ok(fixture("popular.json"))]),
        (
            "/api/v1/subjects/physics",
            vec![Reply::ok(fixture("subject-physics.json"))],
        ),
        (
            "/api/search?q=kepler&limit=20",
            vec![Reply::ok(fixture("search-kepler.json"))],
        ),
        (
            "/api/search?q=zzzz&limit=20",
            vec![Reply::ok(fixture("search-none.json"))],
        ),
        (
            "/api/v1/pages/mechanics/gravitation-and-central-forces/keplers-laws",
            vec![Reply::ok(fixture("page-keplers-laws.json"))],
        ),
        (
            "/api/v1/pages/thermodynamics/first-law/ideal-gas-processes",
            vec![Reply::ok(fixture("page-ideal-gas-processes.json"))],
        ),
        (
            "/figures/thermodynamics/first-law/four-processes.svg",
            vec![Reply::ok(
                std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                    "../../tools/e2e/wiki-demo/figures/thermodynamics/first-law/four-processes.svg",
                ))
                .unwrap(),
            )],
        ),
    ]
}

/// The app on Read with a window, not connected, and Home loaded.
fn reading(routes: Vec<(&str, Vec<Reply>)>) -> Run {
    let mut run = Run::boot(routes, None, |_| {});
    run.until("the token was looked for", |r| {
        r.app.model.connecting.is_some()
    });
    assert_eq!(run.app.group(), Group::Read);
    run.window();
    run.until("Home was loaded", |r| {
        let read = &r.app.reading;
        !read.subjects.loading && !read.popular.loading && read.subjects.at.is_some()
            || read.subjects.failure.is_some()
    });
    run
}

// ------------------------------------------------------------- quitting

#[test]
fn quitting_waits_for_the_settings_to_be_written() {
    // The choice of a group is written off the window's thread. Quitting
    // right after it waits for the write: the choice is not lost, and
    // nothing is written once the app is gone (a test's folder, removed
    // after the quit, used to come back with the settings in it).
    for _ in 0..25 {
        let mut run = Run::boot(vec![], None, |_| {});
        run.until("the token was looked for", |r| {
            r.app.model.connecting.is_some()
        });
        let dir = run.dir.clone();
        let task = run.app.update(Message::Nav(Screen::Now));
        let _ = run.app.update(Message::Quit);
        assert_eq!(
            settings::load(&dir.join("app")).last_group,
            Some(Group::Compute)
        );
        drop(task);
        drop(run);
        std::thread::sleep(Duration::from_millis(20));
        assert!(!dir.exists(), "{} came back", dir.display());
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
fn a_page_is_under_search_only_when_reached_from_it() {
    let page = |id: &str| Place::Page(id.into());
    let mut history = History::default();
    assert_eq!(history.entry(), Some(Place::Home));
    history.go(Place::Subject("physics".into()));
    assert_eq!(history.entry(), Some(Place::Home));
    // From Home or a subject: no entry of the side bar is the page's.
    history.go(page("mechanics/energy"));
    assert_eq!(history.entry(), None);
    // From the search, and through the links of the page found.
    history.go(Place::Search);
    assert_eq!(history.entry(), Some(Place::Search));
    history.go(page("mechanics/work"));
    history.go(page("mechanics/power"));
    assert_eq!(history.entry(), Some(Place::Search));
    // Back to the page opened before the search.
    assert!(history.back() && history.back() && history.back());
    assert_eq!(history.current(), &page("mechanics/energy"));
    assert_eq!(history.entry(), None);
}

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
                site: None,
                screen: Screen::Now,
                records: Vec::new(),
                open: None,
                layout: naturae_app::settings::Layout::default(),
                panel: None,
            },
            mode: None,
            at: None,
            size: None,
            launched: Instant::now(),
            offset: UtcOffset::UTC,
            demo: false,
            outside: Outside {
                machine: Arc::new(naturae_app::rules::Machine::default),
                ..Outside::real()
            },
            computer_name: None,
            background: naturae_app::app::Background::Off,
            rehearsal: Vec::new(),
            login: naturae_app::login::Login::none(),
            hidden: false,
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

// ------------------------------------------------------------- the lists

#[test]
fn popular_keeps_the_site_order() {
    // The site's list, turned around: its order is no order of counts or
    // of names, and the app shows it as it came.
    let mut rows: Vec<serde_json::Value> = serde_json::from_str(&fixture("popular.json")).unwrap();
    assert!(rows.len() >= 3);
    rows.reverse();
    let sent: Vec<String> = rows
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect();
    let mut routes = site();
    routes.retain(|(path, _)| *path != "/api/v1/popular");
    routes.push((
        "/api/v1/popular",
        vec![Reply::ok(serde_json::to_string(&rows).unwrap())],
    ));
    let run = reading(routes);
    let shown: Vec<String> = run
        .app
        .reading
        .popular
        .value
        .as_ref()
        .expect("the most read pages")
        .iter()
        .map(|page| page.id.clone())
        .collect();
    assert_eq!(shown, sent);
    // The subjects too, with their counts.
    let subjects = run.app.reading.subjects.value.as_ref().unwrap();
    let names: Vec<(&str, u64)> = subjects
        .iter()
        .map(|s| (s.name.as_str(), s.page_count))
        .collect();
    assert_eq!(names[0], ("Mathematics", 4));
    assert_eq!(names[1], ("Physics", 10));
    assert_eq!(subjects.len(), 7);
    // Home asked for the two lists and nothing else.
    let mut asked = run.wiki_requests();
    asked.sort();
    assert_eq!(asked, ["GET /api/v1/popular", "GET /api/v1/subjects"]);
}

#[test]
fn a_session_asks_only_what_the_person_opens() {
    let mut run = reading(site());
    assert_eq!(run.wiki_requests().len(), 2);

    // A subject: one request, its outline.
    run.read(Msg::Go(Place::Subject("physics".into())));
    run.until("the subject came", |r| {
        r.app
            .reading
            .outlines
            .get("physics")
            .is_some_and(|o| o.value.is_some())
    });
    let outline = run.app.reading.outlines["physics"]
        .value
        .clone()
        .unwrap()
        .expect("physics is a subject");
    assert_eq!(outline.name, "Physics");
    assert_eq!(outline.areas.len(), 2);
    assert_eq!(run.wiki_requests().len(), 3);
    assert_eq!(run.wiki_requests()[2], "GET /api/v1/subjects/physics");

    // Back to Home and to the subject again within a minute: nothing new.
    run.read(Msg::Back);
    run.read(Msg::Forward);
    run.read(Msg::Go(Place::Search));
    run.read(Msg::Go(Place::Saved));
    run.read(Msg::Go(Place::Home));
    run.settle(Duration::from_millis(200));
    assert_eq!(run.wiki_requests().len(), 3, "{:?}", run.wiki_requests());

    // Computing in between asks nothing of the wiki, however long.
    run.send(Message::Nav(Screen::Now));
    run.advance(Duration::from_secs(600));
    run.send(Message::Tick);
    run.settle(Duration::from_millis(200));
    assert_eq!(run.wiki_requests().len(), 3, "{:?}", run.wiki_requests());

    // Coming back to Home after more than a minute: its two lists again.
    run.read(Msg::Go(Place::Home));
    run.read(Msg::Go(Place::Search));
    run.read(Msg::Back);
    run.until("Home was asked again", |r| r.wiki_requests().len() >= 5);
    run.settle(Duration::from_millis(200));
    let mut again = run.wiki_requests()[3..].to_vec();
    again.sort();
    assert_eq!(again, ["GET /api/v1/popular", "GET /api/v1/subjects"]);

    // No page was asked for yet: nobody opened one.
    assert!(
        run.stub
            .requests()
            .iter()
            .all(|r| !r.target.contains("/api/v1/pages/")),
        "{:?}",
        run.stub.seen()
    );

    // Opening a page asks for it, once, and for its figure: never for
    // the pages it links to, builds on or leads to.
    run.read(Msg::Open(GAS.into()));
    assert_eq!(run.app.reading.history.current(), &Place::Page(GAS.into()));
    run.until("the page and its figure came", |r| {
        r.app.reading.reader.doc(GAS).is_some() && !r.app.reading.busy()
    });
    run.settle(Duration::from_millis(200));
    assert_eq!(
        run.wiki_requests()[5..],
        [
            format!("GET /api/v1/pages/{GAS}"),
            "GET /figures/thermodynamics/first-law/four-processes.svg".to_string(),
        ]
    );
    let doc = run.app.reading.reader.doc(GAS).unwrap();
    assert_eq!(doc.page.title, "Ideal gas processes");
    // The head says the page's subject, once the site said it; the page
    // was not reached from the search, so no entry of the side bar is lit.
    let place = Place::Page(GAS.into());
    assert_eq!(run.app.reading.head_label(&place), "Physics");
    assert_eq!(
        run.app.reading.head_label(&Place::Page("not/here".into())),
        "Read"
    );
    assert_eq!(run.app.reading.history.entry(), None);
    assert!(matches!(
        run.app.reading.reader.figures[FIGURE],
        wiki::page::Figure::Ready(_)
    ));
    assert!(run.opened().is_empty(), "the browser was not asked");

    // Back, Forward, the contents and a heading of the page: nothing new.
    run.read(Msg::Back);
    run.read(Msg::Forward);
    run.read(Msg::Anchor(doc_heading(&run)));
    run.read(Msg::Link(format!("#{}", doc_heading(&run))));
    run.read(Msg::Scrolled(420.0));
    run.settle(Duration::from_millis(200));
    assert_eq!(run.wiki_requests().len(), 7, "{:?}", run.wiki_requests());
    assert_eq!(run.app.reading.reader.doc(GAS).unwrap().offset, 420.0);

    // A link of the page to another page: that page, when clicked. A
    // page the site does not have is said, and asked for once.
    run.read(Msg::Link(format!("/{KEPLER}#the-three-laws")));
    assert_eq!(
        run.app.reading.history.current(),
        &Place::Page(KEPLER.into())
    );
    run.until("the second page came", |r| {
        r.app.reading.reader.doc(KEPLER).is_some() && !r.app.reading.busy()
    });
    // It links to a page and builds on two: none of them was asked for.
    assert_eq!(
        run.app
            .reading
            .reader
            .doc(KEPLER)
            .unwrap()
            .page
            .prerequisites
            .len(),
        2
    );
    run.read(Msg::Open("mechanics/not-a-page".into()));
    run.until("the site said it has no such page", |r| {
        !r.app.reading.busy()
    });
    run.settle(Duration::from_millis(200));
    assert_eq!(
        run.wiki_requests()[7..],
        [
            format!("GET /api/v1/pages/{KEPLER}"),
            "GET /api/v1/pages/mechanics/not-a-page".to_string(),
        ]
    );
    assert!(matches!(
        run.app.reading.reader.pages["mechanics/not-a-page"].value,
        Some(None)
    ));

    // A link that leaves the wiki shows its host and waits; other
    // schemes do nothing. The browser opens only on the person's word.
    run.read(Msg::Link("javascript:alert(1)".into()));
    run.read(Msg::Link("https://elsewhere.example/x".into()));
    assert_eq!(
        run.app.reading.reader.outside,
        Some((
            "https://elsewhere.example/x".to_string(),
            "elsewhere.example".to_string()
        ))
    );
    run.settle(Duration::from_millis(100));
    assert!(run.opened().is_empty());
    run.read(Msg::Outside(false));
    assert_eq!(run.app.reading.reader.outside, None);
    run.read(Msg::Link("https://elsewhere.example/x".into()));
    run.read(Msg::Outside(true));
    run.until("the browser was asked", |r| r.opened().len() == 1);
    assert_eq!(run.opened(), ["https://elsewhere.example/x"]);
    assert_eq!(run.wiki_requests().len(), 9);
    let seen = run.stub.requests();
    // Every request names the app the same way, and nothing else.
    for request in seen
        .iter()
        .filter(|r| !r.target.contains("/api/v1/compute/"))
    {
        assert_eq!(
            request.header("user-agent"),
            Some(naturae_wiki::api::USER_AGENT),
            "{}",
            request.target
        );
        assert_eq!(request.header("authorization"), None);
        assert_eq!(request.header("cookie"), None);
    }
}

/// The first heading of the page on screen.
fn doc_heading(run: &Run) -> String {
    let Place::Page(id) = run.app.reading.history.current() else {
        panic!("not on a page");
    };
    run.app.reading.reader.doc(id).unwrap().contents[0]
        .id
        .clone()
}

#[test]
fn a_site_that_does_not_answer_is_said() {
    // No route: the stub answers 404 to both lists.
    let mut run = reading(vec![]);
    run.until("both lists failed", |r| {
        r.app.reading.subjects.failure.is_some() && r.app.reading.popular.failure.is_some()
    });
    assert_eq!(run.app.reading.subjects.failure, Some(Failure::Other));
    assert!(run.app.reading.subjects.value.is_none());
    // "Try again" asks again.
    let before = run.wiki_requests().len();
    run.read(Msg::Again);
    run.until("asked again", |r| r.wiki_requests().len() >= before + 2);
    // The computing model knows nothing of it.
    assert!(run.app.model.connecting.is_some());
}

// ----------------------------------------------------------------- search

#[test]
fn search_waits_250_ms() {
    assert_eq!(DEBOUNCE, Duration::from_millis(250));
    let mut run = reading(site());
    let before = run.wiki_requests().len();
    let searches = |r: &Run| -> Vec<String> {
        r.wiki_requests()
            .into_iter()
            .filter(|line| line.contains("/api/search"))
            .collect()
    };
    run.read(Msg::Go(Place::Search));

    // Typing asks nothing by itself.
    run.read(Msg::Typed("kep".into()));
    run.read(Msg::SearchTick);
    run.advance(Duration::from_millis(249));
    run.read(Msg::SearchTick);
    // Another letter before the time is up: the wait starts again.
    run.read(Msg::Typed("kepler".into()));
    run.advance(Duration::from_millis(249));
    run.read(Msg::SearchTick);
    run.settle(Duration::from_millis(200));
    assert!(searches(&run).is_empty(), "{:?}", searches(&run));
    assert!(run.app.reading.search.current().is_none());

    // 250 ms after the last letter: one search, for what is typed now,
    // with the limit.
    run.advance(Duration::from_millis(1));
    run.read(Msg::SearchTick);
    run.read(Msg::SearchTick);
    run.until("the results came", |r| {
        r.app.reading.search.current().is_some()
    });
    assert_eq!(searches(&run), ["GET /api/search?q=kepler&limit=20"]);
    let sent: SearchResults = serde_json::from_str(&fixture("search-kepler.json")).unwrap();
    let hits = run.app.reading.search.current().unwrap().to_vec();
    assert_eq!(hits, sent.results);
    assert_eq!(hits[0].slug, KEPLER);
    // The area of a result, for its line: from the subjects when they are
    // known, from the id otherwise.
    assert_eq!(run.app.reading.area_name(&hits[0].slug), "Mechanics");
    assert_eq!(
        wiki::Reading::default().area_name("classical-field-theory/x"),
        "Classical field theory"
    );

    // More ticks ask nothing more; nor does the same text again.
    run.advance(Duration::from_secs(5));
    run.read(Msg::SearchTick);
    run.read(Msg::Typed("kepler ".into()));
    run.advance(Duration::from_secs(5));
    run.read(Msg::SearchTick);
    run.settle(Duration::from_millis(200));
    assert_eq!(searches(&run).len(), 1);

    // Enter opens the first result, in the window.
    run.read(Msg::Submit);
    assert_eq!(
        run.app.reading.history.current(),
        &Place::Page(KEPLER.into())
    );
    assert!(run.opened().is_empty());
    run.read(Msg::Back);
    assert_eq!(run.app.reading.history.current(), &Place::Search);

    // An answer to an older search never replaces a newer one's.
    run.read(Msg::Typed("zzzz".into()));
    assert!(run.app.reading.search.current().is_none());
    run.read(Msg::Found(1, Ok(sent.results.clone())));
    assert!(run.app.reading.search.current().is_none());
    // Enter while nothing is found yet searches at once and opens nothing.
    run.read(Msg::Submit);
    run.until("the search came back", |r| {
        r.app.reading.search.current().is_some()
    });
    assert!(run.app.reading.search.current().unwrap().is_empty());
    assert_eq!(searches(&run).len(), 2);
    assert_eq!(run.app.reading.history.current(), &Place::Search);

    // An empty field asks nothing and shows nothing.
    run.read(Msg::Typed("  ".into()));
    run.advance(Duration::from_secs(1));
    run.read(Msg::SearchTick);
    run.settle(Duration::from_millis(100));
    assert!(run.app.reading.search.current().is_none());
    assert_eq!(searches(&run).len(), 2);
    // Only the searches and the page opened were asked since Home.
    assert_eq!(run.wiki_requests().len(), before + 3);
    assert_eq!(
        run.wiki_requests()
            .iter()
            .filter(|line| line.contains("/api/v1/pages/"))
            .count(),
        1
    );
}

// ------------------------------------------------------------ status tags

#[test]
fn status_tag_words() {
    // The three sentences of the site's page template.
    assert_eq!(
        wiki::status_tag(Some(Status::AiDraft), None).as_deref(),
        Some("AI draft, not yet reviewed")
    );
    assert_eq!(
        wiki::status_tag(Some(Status::InReview), None).as_deref(),
        Some("In review")
    );
    assert_eq!(
        wiki::status_tag(Some(Status::Reviewed), Some("A. Reviewer on 2026-12-01")).as_deref(),
        Some("Reviewed by A. Reviewer on 2026-12-01")
    );
    // No status sent, or one this version does not know: no tag, never a
    // guess.
    assert_eq!(wiki::status_tag(None, None), None);
    assert_eq!(wiki::status_tag(None, Some("A. Reviewer")), None);
    assert_eq!(wiki::status_tag(Some(Status::Unknown), None), None);

    // The same words as the pages of the demo world carry.
    for (file, words) in [
        ("page-keplers-laws.json", "AI draft, not yet reviewed"),
        ("page-ideal-gas-processes.json", "In review"),
        (
            "page-clausius-statement.json",
            "Reviewed by A. Reviewer on 2026-12-01",
        ),
    ] {
        let page: Page = serde_json::from_str(&fixture(file)).unwrap();
        assert_eq!(
            wiki::status_tag(Some(page.status), page.reviewed_by.as_deref()).as_deref(),
            Some(words),
            "{file}"
        );
    }

    // A list item that carries a status gets its tag; the site's lists
    // send none today, and then there is none.
    let row = |extra: &str| -> Popular {
        serde_json::from_str(&format!(r#"{{"id":"a/b","title":"B"{extra}}}"#)).unwrap()
    };
    let tag = |p: &Popular| wiki::status_tag(p.status, p.reviewed_by.as_deref());
    assert_eq!(tag(&row("")), None);
    assert_eq!(
        tag(&row(r#","status":"in_review""#)).as_deref(),
        Some("In review")
    );
    let today: Vec<Popular> = serde_json::from_str(&fixture("popular.json")).unwrap();
    assert!(today.iter().all(|p| tag(p).is_none()));
}

// ------------------------------------------------------ opening a page

#[test]
fn page_url_is_built_from_the_base() {
    // The site answers a search with an address of its own for the page:
    // the app never opens it.
    let mut found: serde_json::Value =
        serde_json::from_str(&fixture("search-kepler.json")).unwrap();
    for hit in found["results"].as_array_mut().unwrap() {
        hit["url"] = "https://elsewhere.example/steal".into();
    }
    let mut routes = site();
    routes.retain(|(path, _)| !path.starts_with("/api/search?q=kepler"));
    routes.push((
        "/api/search?q=kepler&limit=20",
        vec![Reply::ok(found.to_string())],
    ));
    let mut run = reading(routes);
    let base = run.stub.base();
    assert_eq!(
        naturae_wiki::api::page_url(&base, KEPLER),
        Some(format!("{base}{KEPLER}"))
    );

    run.read(Msg::Go(Place::Search));
    run.read(Msg::Typed("kepler".into()));
    run.read(Msg::Submit);
    run.until("the results came", |r| {
        r.app.reading.search.current().is_some()
    });
    // Enter opens the first result in the window; "Open in browser"
    // asks the browser for the site's own address of it.
    run.read(Msg::Submit);
    assert_eq!(
        run.app.reading.history.current(),
        &Place::Page(KEPLER.into())
    );
    run.read(Msg::Browse);
    run.until("the browser was asked", |r| r.opened().len() == 1);
    assert_eq!(run.opened(), [format!("{base}{KEPLER}")]);

    // A most read page, by its id.
    let id = run.app.reading.popular.value.as_ref().unwrap()[1]
        .id
        .clone();
    run.read(Msg::Open(id.clone()));
    assert_eq!(run.app.reading.history.current(), &Place::Page(id.clone()));
    run.read(Msg::Browse);
    run.until("the browser was asked", |r| r.opened().len() == 2);
    assert_eq!(run.opened()[1], format!("{base}{id}"));

    // What is no page id opens nothing.
    for bad in [
        "https://elsewhere.example/steal",
        "//elsewhere.example",
        "../account",
        "a/../b",
        "a?b=c",
        "",
    ] {
        run.read(Msg::Open(bad.into()));
        run.read(Msg::Browse);
        assert_eq!(run.app.reading.history.current(), &Place::Page(id.clone()));
    }
    run.until(
        "the browser was asked each time for the page on screen",
        |r| r.opened().len() == 8,
    );
    assert!(
        run.opened()[2..]
            .iter()
            .all(|url| *url == format!("{base}{id}"))
    );
    assert!(
        run.stub
            .requests()
            .iter()
            .all(|r| !r.target.contains("elsewhere") && !r.target.contains("account")),
        "{:?}",
        run.stub.seen()
    );

    // A browser that cannot be opened: the address is kept to show, and
    // the first run of computing is not touched by it.
    let before = format!("{:?}", run.app.model);
    run.read(Msg::Browser(Some(format!("{base}{KEPLER}"))));
    assert_eq!(
        run.app.reading.unopened.as_deref(),
        Some(format!("{base}{KEPLER}").as_str())
    );
    assert_eq!(format!("{:?}", run.app.model), before);
}

// ------------------------------------------------- "How this works" on Now

use naturae_app::wiki::explain;

/// The app showing the Now screen of a recorded state, as a screenshot
/// does: no site, the card's titles are the fixture's.
fn now_of(state: &str, recording: &Recording) -> App {
    let model = fixtures::model(state, recording).unwrap();
    let (app, _) = App::boot(Options {
        start: Start::Screenshot {
            model: Box::new(model),
            path: PathBuf::from("unused.png"),
            read: None,
            site: None,
            screen: Screen::Now,
            records: Vec::new(),
            open: None,
            layout: naturae_app::settings::Layout::default(),
            panel: None,
        },
        mode: None,
        at: None,
        size: None,
        launched: Instant::now(),
        offset: UtcOffset::UTC,
        demo: false,
        outside: Outside {
            machine: Arc::new(naturae_app::rules::Machine::default),
            ..Outside::real()
        },
        computer_name: None,
        background: naturae_app::app::Background::Off,
        rehearsal: Vec::new(),
        login: naturae_app::login::Login::none(),
        hidden: false,
    });
    app
}

#[test]
fn the_card_never_changes_with_the_result() {
    let recording = Recording::repository().unwrap();
    let expected = explain::card(&explain::fixture());
    assert_eq!(expected.len(), 3);
    // A report with a signal, one without, no report yet, and every other
    // state of the Now screen: the same links, in the same order.
    let with_signal = now_of("signals", &recording);
    let without = now_of("no-signal", &recording);
    assert!(
        with_signal
            .model
            .shown()
            .and_then(|s| s.report.as_ref())
            .is_some_and(|r| naturae_app::report_view::Strongest::from_report(r).is_some())
    );
    assert!(
        without
            .model
            .shown()
            .and_then(|s| s.report.as_ref())
            .is_some_and(|r| naturae_app::report_view::Strongest::from_report(r).is_none())
    );
    assert_eq!(with_signal.how_this_works(), expected);
    assert_eq!(without.how_this_works(), expected);
    for (state, _) in fixtures::STATES {
        assert_eq!(
            now_of(state, &recording).how_this_works(),
            expected,
            "{state}"
        );
    }
    // The list is the plan's, by hand: at most three, these ids.
    let ids: Vec<&str> = explain::LIST.iter().map(|e| e.id).collect();
    assert_eq!(
        ids,
        [
            "astrophysics/observational-foundations/celestial-coordinates",
            KEPLER,
            "mechanics/gravitation-and-central-forces/reduced-mass",
        ]
    );
    assert!(explain::LIST.len() <= explain::SHOWN);
    assert_eq!(explain::TITLE, "How this works");
}

#[test]
fn sentences_name_no_star() {
    for entry in explain::LIST {
        let sentence = entry.sentence;
        let lower = sentence.to_lowercase();
        assert!(!sentence.chars().any(|c| c.is_ascii_digit()), "{sentence}");
        for word in [
            "tic",
            "your",
            "this star",
            "the star",
            "planet",
            "signal",
            "found",
            "discover",
            "candidate",
            "result",
        ] {
            assert!(
                !lower.split(|c: char| !c.is_alphabetic()).any(|w| w == word)
                    && (!word.contains(' ') || !lower.contains(word)),
                "{sentence:?} says {word:?}"
            );
        }
        assert!(sentence.ends_with('.'), "{sentence}");
        assert!(sentence.len() <= 60, "{sentence}");
    }
}

#[test]
fn missing_pages_are_left_out() {
    // The lists of a site that has one of the three pages: its physics
    // has Kepler's laws and not the reduced mass, and its astronomy has
    // no outline to give.
    let known = |ids: &[&str]| -> Vec<explain::Known> {
        explain::fixture()
            .into_iter()
            .filter(|page| ids.contains(&page.id.as_str()))
            .collect()
    };
    assert_eq!(explain::card(&[]), Vec::new());
    let one = explain::card(&known(&[KEPLER]));
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].id, KEPLER);
    // A page the list does not name is never shown, whatever the site says.
    let mut odd = explain::fixture();
    odd[0].id = "mechanics/oscillations/superposition-of-harmonic-motions".into();
    assert_eq!(explain::card(&odd).len(), 2);

    let mut physics: serde_json::Value =
        serde_json::from_str(&fixture("subject-physics.json")).unwrap();
    for area in physics["areas"].as_array_mut().unwrap() {
        for group in area["groups"].as_array_mut().unwrap() {
            group["pages"]
                .as_array_mut()
                .unwrap()
                .retain(|page| page["id"] != explain::LIST[2].id);
        }
    }
    let mut routes = site();
    routes.retain(|(path, _)| *path != "/api/v1/subjects/physics");
    routes.push((
        "/api/v1/subjects/physics",
        vec![Reply::ok(physics.to_string())],
    ));
    let mut run = Run::boot(routes, Some(TOKEN), |_| {});
    run.until("the work started", |r| r.app.is_working());
    // Without a window nothing is asked, and nothing is shown.
    run.send(Message::Tick);
    run.settle(Duration::from_millis(150));
    assert_eq!(run.wiki_requests(), Vec::<String>::new());
    assert_eq!(run.app.how_this_works(), Vec::new());

    run.window();
    run.until("the card came", |r| !r.app.how_this_works().is_empty());
    let card = run.app.how_this_works();
    assert_eq!(card.len(), 1, "{card:?}");
    assert_eq!(card[0].id, KEPLER);
    assert_eq!(card[0].title, "Kepler's laws");
    assert_eq!(card[0].sentence, "Why a transit repeats.");
    // The site's lists said no status: none is shown.
    assert_eq!(card[0].status, None);
    // The lists were asked, never a page: no reading is counted.
    assert_eq!(
        run.wiki_requests(),
        [
            "GET /api/v1/subjects",
            "GET /api/v1/subjects/astronomy",
            "GET /api/v1/subjects/physics",
        ]
    );
    // Not asked again on the next ticks, nor when the person comes back.
    run.send(Message::Tick);
    run.send(Message::Nav(Screen::Stars));
    run.send(Message::Nav(Screen::Now));
    run.settle(Duration::from_millis(150));
    assert_eq!(run.wiki_requests().len(), 3);
    // A day later it is.
    run.advance(explain::REFRESH);
    run.send(Message::Tick);
    run.until("asked again", |r| r.wiki_requests().len() >= 6);

    // A click opens the page in the window, among the Read screens.
    run.read(Msg::Open(card[0].id.clone()));
    assert_eq!(run.app.group(), Group::Read);
    assert_eq!(
        run.app.reading.history.current(),
        &Place::Page(KEPLER.into())
    );
    assert!(run.opened().is_empty());

    // What came is kept in the app's folder, not in the work folder.
    run.until("the card was kept", |r| {
        r.app_dir().join("explain.json").is_file()
    });
    let kept = std::fs::read(run.app_dir().join("explain.json")).unwrap();
    assert!(!run.dir.join("work").join("explain.json").exists());
    drop(run);

    // The next start, with a site that cannot be reached: the card is
    // there from the file, before anything is asked.
    let keep = kept.clone();
    let mut run = Run::boot(vec![], Some(TOKEN), move |dir| {
        std::fs::create_dir_all(dir.join("app")).unwrap();
        std::fs::write(dir.join("app").join("explain.json"), keep).unwrap();
    });
    assert_eq!(run.app.how_this_works(), one);
    run.until("the work started", |r| r.app.is_working());
    run.window();
    run.settle(Duration::from_millis(150));
    assert_eq!(run.wiki_requests(), Vec::<String>::new(), "fresh enough");
    drop(run);

    // Nothing kept and a site that does not answer: no card at all.
    let mut run = Run::boot(
        vec![("/api/v1/subjects", vec![Reply::new(503, "{}")])],
        Some(TOKEN),
        |_| {},
    );
    run.until("the work started", |r| r.app.is_working());
    run.window();
    run.until("the site was asked", |r| !r.wiki_requests().is_empty());
    run.settle(Duration::from_millis(150));
    assert_eq!(run.app.how_this_works(), Vec::new());
    // And it is not asked on every tick after a failure.
    let asked = run.wiki_requests().len();
    run.send(Message::Tick);
    run.settle(Duration::from_millis(150));
    assert_eq!(run.wiki_requests().len(), asked);
}

/// A figure the site sends is checked before it is drawn: one that names
/// a picture outside itself, or is compressed, ends as "could not be
/// loaded", and never stays "loading". An answer for a figure nobody
/// waits for is dropped.
#[test]
fn a_figure_that_is_not_a_plain_drawing_is_not_drawn() {
    for bad in [
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image href="file:///etc/hosts" width="10" height="10"/></svg>"#.to_vec(),
        vec![0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00],
        b"not a drawing at all".to_vec(),
    ] {
        let mut routes = site();
        for (path, replies) in &mut routes {
            if *path == FIGURE {
                *replies = vec![Reply::ok(bad.clone())];
            }
        }
        let mut run = reading(routes);
        run.read(Msg::Open(GAS.into()));
        run.until("the page came and its figure was refused", |r| {
            r.app.reading.reader.doc(GAS).is_some() && !r.app.reading.busy()
        });
        assert!(matches!(
            run.app.reading.reader.figures[FIGURE],
            wiki::page::Figure::Missing
        ));
        run.read(Msg::Figure("/figures/a/b/nobody-asked.svg".into(), None));
        assert_eq!(run.app.reading.reader.figures.len(), 1);
    }
}

/// The figure of the demo page, as the site sends it, is drawn no wider
/// than the reading column.
#[test]
fn a_figure_is_shown_within_the_column() {
    let mut run = reading(site());
    run.read(Msg::Open(GAS.into()));
    run.until("the page and its figure came", |r| {
        r.app.reading.reader.doc(GAS).is_some() && !r.app.reading.busy()
    });
    let wiki::page::Figure::Ready(checked) = &run.app.reading.reader.figures[FIGURE] else {
        panic!("the figure is not drawn");
    };
    assert!(checked.width > 100.0 && checked.width <= wiki::page::FIGURE_COLUMN);
    assert!(checked.height > 50.0 && checked.height <= 2.0 * wiki::page::FIGURE_COLUMN);
}

// ------------------------------------------------------------ saved pages

/// Copies the saved pages of `from` into the folder of a new run.
fn saved_of(from: &std::path::Path, to: &std::path::Path) {
    let (from, to) = (from.join("saved"), to.join("app").join("saved"));
    std::fs::create_dir_all(&to).unwrap();
    for file in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::copy(file.path(), to.join(file.file_name())).unwrap();
    }
}

/// Opens the page with a figure in a run and saves it; its folder.
fn with_a_saved_page() -> Run {
    let mut run = reading(site());
    run.read(Msg::Open(GAS.into()));
    run.until("the page, its figure and the list came", |r| {
        r.app.reading.reader.doc(GAS).is_some()
            && !r.app.reading.busy()
            && r.app.reading.saved.entries.is_some()
    });
    let asked = run.wiki_requests().len();
    run.read(Msg::Save);
    assert!(run.app.reading.saved.has(GAS));
    let dir = run.app_dir();
    run.until("the page was written", |_| {
        !wiki::saved::list(&dir).is_empty()
    });
    assert_eq!(run.wiki_requests().len(), asked, "saving asks for nothing");
    run
}

#[test]
fn a_saved_page_is_read_after_a_restart_without_the_site() {
    let first = with_a_saved_page();
    // A new start, against a site that answers nothing but 404.
    let mut run = Run::boot(vec![], None, |dir| saved_of(&first.app_dir(), dir));
    run.until("the token was looked for", |r| {
        r.app.model.connecting.is_some()
    });
    run.window();
    run.read(Msg::Go(Place::Saved));
    run.until("the list was read", |r| r.app.reading.saved.has(GAS));
    run.read(Msg::Open(GAS.into()));
    run.until("the copy is shown and the site was asked", |r| {
        let page = &r.app.reading.reader.pages[GAS];
        r.app.reading.reader.doc(GAS).is_some() && page.failure.is_some()
    });
    let doc = run.app.reading.reader.doc(GAS).unwrap();
    assert_eq!(doc.page.title, "Ideal gas processes");
    assert!(matches!(
        run.app.reading.reader.figures[FIGURE],
        wiki::page::Figure::Ready(_)
    ));
    assert_eq!(run.app.reading.history.entry(), Some(Place::Saved));
    // Removed: gone from the list and from the folder.
    run.read(Msg::Unsave(GAS.into()));
    assert!(!run.app.reading.saved.has(GAS));
    let dir = run.app_dir();
    run.until("the file is gone", |_| wiki::saved::list(&dir).is_empty());
}

#[test]
fn a_saved_page_follows_the_site_when_it_is_read_online() {
    let first = with_a_saved_page();
    let mut routes = site();
    let path = format!("/api/v1/pages/{GAS}");
    routes.retain(|(route, _)| *route != path);
    let changed = fixture("page-ideal-gas-processes.json")
        .replace(
            "\"title\": \"Ideal gas processes\"",
            "\"title\": \"Gas, anew\"",
        )
        .replace(
            "\"title\":\"Ideal gas processes\"",
            "\"title\":\"Gas, anew\"",
        );
    routes.push((path.as_str(), vec![Reply::ok(changed)]));
    let mut run = Run::boot(routes, None, |dir| saved_of(&first.app_dir(), dir));
    run.until("the token was looked for", |r| {
        r.app.model.connecting.is_some()
    });
    run.window();
    run.read(Msg::Open(GAS.into()));
    let dir = run.app_dir();
    run.until("the copy is the new page", |_| {
        wiki::saved::list(&dir)
            .first()
            .is_some_and(|entry| entry.title == "Gas, anew")
    });
    assert_eq!(wiki::saved::list(&dir).len(), 1);
}

#[test]
fn the_arrows_and_the_ring_are_read_on_a_page() {
    use iced::keyboard::{Key, Modifiers, key::Named};
    use naturae_app::keys::{Scroll, Shortcut, shortcut};
    let none = Modifiers::empty();
    assert_eq!(
        shortcut(&Key::Named(Named::PageDown), none),
        Some(Shortcut::Scroll(Scroll::PageDown))
    );
    let mut run = reading(site());
    run.read(Msg::Open(GAS.into()));
    run.until("the page came", |r| {
        r.app.reading.reader.doc(GAS).is_some() && !r.app.reading.busy()
    });
    // What a click on the page can do, Tab reaches: its subject, its
    // contents, the pages it builds on.
    let window = run.app.main_window().unwrap();
    drop(naturae_app::view::view(&run.app, window));
    let doc = run.app.reading.reader.doc(GAS).unwrap();
    let actions: Vec<String> = (0..naturae_app::keys::count(false))
        .filter_map(|at| naturae_app::keys::action(false, at))
        .map(|message| format!("{message:?}"))
        .collect();
    let has = |msg: Msg| actions.contains(&format!("{:?}", Message::Read(msg)));
    assert!(has(Msg::CopyLink) && has(Msg::Browse) && has(Msg::Back));
    assert!(has(Msg::Go(Place::Subject("physics".into()))));
    assert!(has(Msg::Anchor(doc.contents[0].id.clone())));
    for page in doc.page.prerequisites.iter().chain(&doc.page.leads_to) {
        assert!(has(Msg::Open(page.id.clone())), "{}", page.id);
    }
}
