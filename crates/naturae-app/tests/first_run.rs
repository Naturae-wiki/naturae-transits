//! The first run, as the window lives it: the app's own `update`, the real
//! link code of `naturae-client`, and a site that is an HTTP stub on
//! `127.0.0.1`. The token store is in memory (never the OS keychain), the
//! browser is a list of the pages asked for, and the wait between polls
//! moves a clock instead of sleeping.
//!
//! The tasks `update` returns are run here as iced would run them: what
//! they produce goes back into `update`.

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
use naturae_app::app::{App, Message, Options, Start};
use naturae_app::model::{FirstRun, LinkFailure, Status};
use naturae_app::runner::{Outside, Setup};
use naturae_app::text;
use naturae_client::token::{Slot, TokenStore};
use time::UtcOffset;

const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";
const DEVICE_CODE: &str = "dc_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOP";
const LINK: &str = "POST /api/v1/compute/link";
const POLL: &str = "POST /api/v1/compute/link/poll";
const CLAIM: &str = "POST /api/v1/compute/tasks/claim";

/// A token store in memory.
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

fn code(code: &str, expires_in: u32) -> Reply {
    Reply::ok(format!(
        r#"{{"device_code":"{DEVICE_CODE}","user_code":"{code}",
           "verification_uri":"{{base}}link",
           "verification_uri_complete":"{{base}}link?code={code}",
           "expires_in":{expires_in},"interval":5}}"#
    ))
}

fn pending() -> Reply {
    Reply::new(400, r#"{"error":"authorization_pending"}"#)
}

fn granted() -> Reply {
    Reply::ok(format!(
        r#"{{"token":"{TOKEN}","device_id":"{}","scope":"volunteer"}}"#,
        uuid::Uuid::nil()
    ))
}

/// The app, a stub site, and everything the app would touch outside.
struct Run {
    app: App,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    stub: Stub,
    store: Arc<MemoryStore>,
    /// The pages the app asked the browser for.
    opened: Arc<Mutex<Vec<String>>>,
    dir: PathBuf,
}

impl Run {
    /// Starts the app against a site answering the link's start with
    /// `starts` (in order) and its polls with `polls`; `token` is what the
    /// store holds as the app opens.
    fn boot(starts: Vec<Reply>, polls: Vec<Reply>, token: Option<&str>) -> Self {
        // Once working: no star to give, and the site knows the token.
        let claim = vec![Reply::ok(r#"{"task":null,"retry_after":900}"#)];
        Self::boot_with(starts, polls, token, claim, true)
    }

    /// As [`Run::boot`], with what the site answers when asked for a star,
    /// and whether this computer's browser can be opened.
    fn boot_with(
        starts: Vec<Reply>,
        polls: Vec<Reply>,
        token: Option<&str>,
        claim: Vec<Reply>,
        browser: bool,
    ) -> Self {
        let mut routes = HashMap::new();
        routes.insert("/api/v1/compute/link".to_string(), starts);
        routes.insert("/api/v1/compute/link/poll".to_string(), polls);
        routes.insert("/api/v1/compute/tasks/claim".to_string(), claim);
        let stub = Stub::start_sequences(routes);
        let store = Arc::new(MemoryStore::default());
        if let Some(token) = token {
            store.save(Slot::Volunteer, token).unwrap();
        }
        // A folder of this run only.
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "naturae-app-first-run-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let opened = Arc::new(Mutex::new(Vec::new()));
        let pages = Arc::clone(&opened);
        // The wait between polls moves this clock and returns at once.
        let start = Instant::now();
        let passed = Arc::new(Mutex::new(Duration::ZERO));
        let clock = Arc::clone(&passed);
        let outside = Outside {
            opener: Arc::new(move |url: &str| {
                pages.lock().unwrap().push(url.to_string());
                if browser {
                    Ok(())
                } else {
                    Err(anyhow::anyhow!("no browser on this computer"))
                }
            }),
            pace: Arc::new(move |wait: Duration, _: &AtomicBool| {
                *passed.lock().unwrap() += wait;
            }),
            now: Arc::new(move || start + *clock.lock().unwrap()),
            machine: Arc::new(naturae_app::rules::Machine::default),
        };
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
            launched: Instant::now(),
            offset: UtcOffset::UTC,
            demo: false,
            outside,
            computer_name: Some("Test laptop".into()),
            background: naturae_app::app::Background::Off,
            rehearsal: Vec::new(),
            // A home folder of this run: never this computer's own.
            login: naturae_app::login::Login::at(
                naturae_app::login::Kind::LaunchAgent,
                &dir.join("home"),
                std::path::Path::new("/Applications/Naturae.app/Contents/MacOS/naturae-app"),
            ),
            hidden: false,
        };
        let (tx, rx) = channel();
        let (app, task) = App::boot(options);
        let mut run = Run {
            app,
            tx,
            rx,
            stub,
            store,
            opened,
            dir,
        };
        run.spawn(task);
        run
    }

    /// Runs a task as iced would: its messages come back to `update`.
    /// What it asks of the windows or the system is dropped.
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

    /// A message, as from a click.
    fn send(&mut self, message: Message) {
        let task = self.app.update(message);
        self.spawn(task);
    }

    /// Handles what the tasks produce until `done`; fails after 20 s.
    #[track_caller]
    fn until(&mut self, what: &str, done: impl Fn(&Run) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            let left = end.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok(message) => self.send(message),
                Err(_) if left.is_zero() => {
                    panic!("never came: {what}; the window shows {:?}", self.stage())
                }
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

    fn stage(&self) -> Option<&FirstRun> {
        self.app.model.connecting.as_ref().map(|c| &c.stage)
    }

    fn at_welcome(&mut self) {
        self.until("the welcome", |r| r.stage() == Some(&FirstRun::Welcome));
    }

    fn seen(&self, line: &str) -> usize {
        self.stub.seen().iter().filter(|l| *l == line).count()
    }

    fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }

    fn token(&self) -> Option<String> {
        self.store.load(Slot::Volunteer).unwrap()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // Closing the window stops the work; then nothing writes the folder.
        let _ = self.app.update(Message::Quit);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn code_then_linked_then_start() {
    let mut run = Run::boot(
        vec![code("WDJB-MJHT", 600)],
        vec![pending(), pending(), granted()],
        None,
    );
    run.at_welcome();
    assert_eq!(run.app.model.status, Status::NotConnected);
    // The name offered is this computer's; nothing was asked of the site.
    assert_eq!(
        run.app.model.connecting.as_ref().unwrap().name,
        "Test laptop"
    );
    assert!(run.stub.seen().is_empty());

    run.send(Message::NameChanged("Kitchen computer".into()));
    run.send(Message::Connect);
    run.until("the code", |r| matches!(r.stage(), Some(FirstRun::Code(_))));
    let base = run.stub.base();
    let Some(FirstRun::Code(shown)) = run.stage() else {
        unreachable!()
    };
    assert_eq!(shown.user_code, "WDJB-MJHT");
    assert_eq!(shown.page, format!("{base}link"));
    // The countdown starts from the site's ten minutes.
    let left = run.app.model.code_time_left().unwrap();
    assert!(left <= time::Duration::seconds(600) && left > time::Duration::seconds(590));
    assert_eq!(run.token(), None);

    run.until("connected", |r| {
        matches!(r.stage(), Some(FirstRun::Done { .. }))
    });
    assert_eq!(
        run.stage(),
        Some(&FirstRun::Done {
            label: Some("Kitchen computer".into())
        })
    );
    assert_eq!(
        text::first_run::connected(Some("Kitchen computer")),
        "Connected as Kitchen computer."
    );
    // The browser was opened once, on the site's own page with the code.
    assert_eq!(run.opened(), vec![format!("{base}link?code=WDJB-MJHT")]);
    // The name went to the site; the polls waited their turn.
    let requests = run.stub.requests();
    assert!(String::from_utf8_lossy(&requests[0].body).contains("\"Kitchen computer\""));
    assert_eq!((run.seen(LINK), run.seen(POLL)), (1, 3));
    assert_eq!(run.token().as_deref(), Some(TOKEN));
    assert!(!run.app.is_working());

    run.send(Message::StartWorking);
    run.until("the work", |r| r.app.is_working() && r.seen(CLAIM) > 0);
    assert!(run.app.model.connecting.is_none());
    assert_eq!(run.seen(LINK), 1);
}

#[test]
fn expired_offers_a_new_code() {
    let mut run = Run::boot(
        vec![code("WDJB-MJHT", 20), code("QRST-2345", 600)],
        vec![pending()],
        None,
    );
    run.at_welcome();
    run.send(Message::Connect);
    run.until("the code expired", |r| {
        r.stage() == Some(&FirstRun::Failed(LinkFailure::Expired))
    });
    assert_eq!(
        text::first_run::failure(&LinkFailure::Expired, false),
        "The code expired."
    );
    assert_eq!(
        text::first_run::failure_action(&LinkFailure::Expired),
        "Get a new code"
    );
    // Twenty seconds at one poll every five: no poll once the time is over.
    assert!(run.seen(POLL) <= 4, "{:?}", run.stub.seen());
    assert_eq!(run.token(), None);

    run.send(Message::Connect);
    run.until(
        "a new code",
        |r| matches!(r.stage(), Some(FirstRun::Code(c)) if c.user_code == "QRST-2345"),
    );
    assert_eq!(run.seen(LINK), 2);
    let base = run.stub.base();
    assert_eq!(
        run.opened(),
        vec![
            format!("{base}link?code=WDJB-MJHT"),
            format!("{base}link?code=QRST-2345")
        ]
    );
    assert!(!run.app.is_working());
}

#[test]
fn denied_says_refused() {
    let mut run = Run::boot(
        vec![code("WDJB-MJHT", 600)],
        vec![pending(), Reply::new(400, r#"{"error":"access_denied"}"#)],
        None,
    );
    run.at_welcome();
    run.send(Message::Connect);
    run.until("refused", |r| {
        r.stage() == Some(&FirstRun::Failed(LinkFailure::Refused))
    });
    assert_eq!(
        text::first_run::failure(&LinkFailure::Refused, false),
        "The link was refused on naturae.wiki."
    );
    assert_eq!(
        text::first_run::failure_action(&LinkFailure::Refused),
        "Try again"
    );
    assert_eq!(run.token(), None);
    // Nothing more is asked once it is refused.
    let polls = run.seen(POLL);
    run.settle(Duration::from_millis(200));
    assert_eq!(run.seen(POLL), polls);
    assert!(!run.app.is_working());
    assert_eq!(run.seen(CLAIM), 0);
}

#[test]
fn too_many_devices_points_to_account_page() {
    let mut run = Run::boot(
        vec![code("WDJB-MJHT", 600)],
        vec![
            pending(),
            Reply::new(
                409,
                r#"{"error":"too_many_devices","reason":"ten at most"}"#,
            ),
        ],
        None,
    );
    run.at_welcome();
    run.send(Message::Connect);
    run.until("too many computers", |r| {
        r.stage() == Some(&FirstRun::Failed(LinkFailure::TooManyDevices))
    });
    let words = format!(
        "{} {}",
        text::first_run::failure(&LinkFailure::TooManyDevices, false),
        text::first_run::failure_detail(&LinkFailure::TooManyDevices, false).unwrap()
    );
    assert_eq!(
        words,
        "Your account has as many computers as it can have. Remove one on your account page."
    );
    assert_eq!(
        text::first_run::failure_action(&LinkFailure::TooManyDevices),
        "Open account page"
    );
    assert_eq!(run.token(), None);

    let before = run.opened().len();
    run.send(Message::OpenAccountPage);
    run.until("the account page", |r| r.opened().len() > before);
    // A page of the site the app works with, built from its address.
    assert_eq!(
        run.opened().last().unwrap(),
        &format!("{}account", run.stub.base())
    );
    assert!(!run.app.is_working());
}

#[test]
fn already_linked_skips_to_done() {
    let mut run = Run::boot(vec![code("WDJB-MJHT", 600)], vec![pending()], None);
    run.at_welcome();
    // The command line connects this computer while the window is open.
    run.store.save(Slot::Volunteer, TOKEN).unwrap();
    run.send(Message::Connect);
    run.until("connected", |r| {
        matches!(r.stage(), Some(FirstRun::Done { .. }))
    });
    assert_eq!(run.stage(), Some(&FirstRun::Done { label: None }));
    assert_eq!(
        text::first_run::connected(None),
        "This computer is already connected."
    );
    // No code was asked for, no page opened, and the token is the same.
    assert!(run.stub.seen().is_empty(), "{:?}", run.stub.seen());
    assert!(run.opened().is_empty());
    assert_eq!(run.token().as_deref(), Some(TOKEN));
    assert!(!run.app.is_working());

    run.send(Message::StartWorking);
    run.until("the work", |r| r.app.is_working() && r.seen(CLAIM) > 0);
    assert_eq!(run.seen(LINK), 0);
}

#[test]
fn work_does_not_start_before_the_click() {
    let mut run = Run::boot(vec![code("WDJB-MJHT", 600)], vec![granted()], None);
    run.at_welcome();
    run.send(Message::Connect);
    run.until("connected", |r| {
        matches!(r.stage(), Some(FirstRun::Done { .. }))
    });
    assert_eq!(run.token().as_deref(), Some(TOKEN));

    // Connected, and waiting for the person: the clock ticks, the box is
    // looked at, and still no star is asked for.
    let connecting = run.app.model.connecting.as_ref().unwrap();
    assert!(!connecting.start_at_login, "the box starts unticked");
    run.send(Message::Tick);
    run.send(Message::StartAtLogin(true));
    run.send(Message::StartAtLogin(false));
    run.settle(Duration::from_millis(400));
    assert!(!run.app.is_working());
    assert_eq!(run.seen(CLAIM), 0, "{:?}", run.stub.seen());
    assert!(
        !run.dir.join("work").exists(),
        "the state folder is untouched"
    );
    assert!(matches!(run.stage(), Some(FirstRun::Done { .. })));

    run.send(Message::StartWorking);
    run.until("the work", |r| r.app.is_working() && r.seen(CLAIM) > 0);
    // The box was left unticked (D14): nothing starts at login.
    assert!(!run.app.starts_at_login());
    assert!(!run.dir.join("home").exists());
}

/// The box of the last step is only a wish until "Start working"; then
/// the system is asked.
#[test]
fn the_ticked_box_starts_the_app_at_login_from_the_click_on() {
    let mut run = Run::boot(vec![code("WDJB-MJHT", 600)], vec![granted()], None);
    run.at_welcome();
    run.send(Message::Connect);
    run.until("connected", |r| {
        matches!(r.stage(), Some(FirstRun::Done { .. }))
    });
    let agent = run
        .dir
        .join("home/Library/LaunchAgents/wiki.naturae.desktop.plist");
    run.send(Message::StartAtLogin(true));
    assert!(run.app.model.connecting.as_ref().unwrap().start_at_login);
    assert!(!agent.exists() && !run.app.starts_at_login());

    run.send(Message::StartWorking);
    assert!(agent.is_file() && run.app.starts_at_login());
    assert!(
        std::fs::read_to_string(&agent)
            .unwrap()
            .contains("--background")
    );
}

/// A computer the site no longer knows: "Connect again" deletes its token
/// here first (as `unlink --local`), then asks for a code.
#[test]
fn connect_again_forgets_the_old_token_first() {
    let mut run = Run::boot(vec![code("WDJB-MJHT", 600)], vec![pending()], None);
    run.at_welcome();
    // As after a 401 from the site: a token is here, and it is dead.
    run.store.save(Slot::Volunteer, TOKEN).unwrap();
    run.app.model.loop_ended(&Err(Arc::new(
        naturae_client::events::LoopError::Disconnected,
    )));
    run.app.model.connecting = None;
    assert_eq!(run.app.model.status, Status::Disconnected);
    assert_eq!(text::action(&Status::Disconnected), Some("Connect again"));

    run.send(Message::ConnectAgain);
    run.until("the code", |r| matches!(r.stage(), Some(FirstRun::Code(_))));
    // The old token was gone before the site was asked: with it still
    // there, the link would have stopped at "already connected".
    assert_eq!(run.token(), None);
    assert_eq!(run.seen(LINK), 1);
    assert!(!run.app.is_working());
}

#[test]
fn an_account_that_may_not_compute_points_to_the_account_page() {
    for (error, status, words) in [
        (
            "not_in_test",
            Status::NotInTest,
            "This account is not in the closed test of volunteer computing.",
        ),
        (
            "blocked",
            Status::Blocked,
            "This account is blocked from volunteer computing.",
        ),
    ] {
        let refusal = Reply::new(403, format!(r#"{{"error":"{error}"}}"#));
        let mut run = Run::boot_with(vec![], vec![], Some(TOKEN), vec![refusal], true);
        run.until(error, |r| r.app.model.status == status);
        assert!(!run.app.is_working(), "{error}");
        assert_eq!(text::status_line(&run.app.model), words);
        // One action that helps: the page of the account, on the site the
        // app works with. Trying again is beside it.
        assert_eq!(text::action(&status), Some("Open account page"));
        assert!(text::opens_account_page(&status));
        assert_eq!(text::status_detail(&run.app.model), None);

        assert_eq!(run.opened(), Vec::<String>::new());
        run.send(Message::OpenAccountPage);
        run.until("the account page", |r| r.opened().len() == 1);
        assert_eq!(run.opened(), [format!("{}account", run.stub.base())]);
        run.settle(Duration::from_millis(100));
        assert_eq!(text::status_detail(&run.app.model), None, "it opened");
        // Nothing else was asked of the site, and the token is kept.
        assert_eq!(run.seen(CLAIM), 1, "{error}");
        assert_eq!(run.token().as_deref(), Some(TOKEN));

        // "Try again" asks the site once more.
        run.send(Message::TogglePause);
        run.until("asked again", |r| r.seen(CLAIM) == 2);
        run.until(error, |r| r.app.model.status == status);
    }

    // A computer whose browser cannot be opened: the address is said.
    let refusal = Reply::new(403, r#"{"error":"not_in_test"}"#);
    let mut run = Run::boot_with(vec![], vec![], Some(TOKEN), vec![refusal], false);
    run.until("not in test", |r| r.app.model.status == Status::NotInTest);
    run.send(Message::OpenAccountPage);
    let page = format!("{}account", run.stub.base());
    run.until("the address is said", |r| {
        text::status_detail(&r.app.model).is_some()
    });
    assert_eq!(
        text::status_detail(&run.app.model),
        Some(format!(
            "The browser could not be opened. Your account page is {page}"
        ))
    );

    // The other states keep their own action.
    assert_eq!(text::action(&Status::Disconnected), Some("Connect again"));
    assert_eq!(text::action(&Status::Paused), Some("Resume"));
    assert_eq!(text::action(&Status::Working), Some("Pause"));
    assert_eq!(
        text::action(&Status::Error(String::new())),
        Some("Try again")
    );
    assert_eq!(
        text::action(&Status::TooManyDevices),
        Some("Open account page")
    );
    assert!(!text::opens_account_page(&Status::Error(String::new())));
}
