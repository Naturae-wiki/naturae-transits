//! The work loop on a thread of its own, inside the app (plan, D1), and
//! the account's counts asked of the site.
//!
//! [`spawn_loop`] runs `naturae_client::work::run_with` on a new thread.
//! Its observer turns each event into a [`FromLoop`] on an unbounded
//! channel, which the window reads as a stream; it never blocks the loop.
//! When the loop ends, the last item is [`FromLoop::Ended`]. Pausing sets
//! the stop flag: between turns the loop ends at once, during an analysis
//! it ends when the star is done (seconds), and that attempt does not
//! count. Resuming is a new run, which picks up the work in hand from the
//! state folder.
//!
//! [`spawn_link`] connects this computer on a thread of its own, with the
//! two steps of `naturae_client::link`: it asks the site for a code, tells
//! the window, opens the browser once, and then asks now and then whether
//! the owner confirmed, until the link is made, refused or out of time.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use iced::futures::channel::oneshot;
use naturae_client::api::{self, ApiError, Coordinator, HttpCoordinator};
use naturae_client::events::{Event, LoopError};
use naturae_client::fetch::{Bucket, Limits};
use naturae_client::link::{self, AlreadyLinked, PollOutcome};
use naturae_client::token::{Slot, TokenStore};
use naturae_client::work::{self, Engine, Hooks, Pause, Settings, Summary};
use transit_protocol::{
    AccountDevice, CampaignFile, ClaimRequest, ClaimResponse, LinkGranted, LinkRequest, LinkStart,
    MeResponse, ReleaseReason, ResultReceipt, ResultSubmission, Standing,
};
use uuid::Uuid;

use crate::model::LinkFailure;
use crate::rules::Machine;

/// What the loop thread tells the window.
#[derive(Debug, Clone)]
pub enum FromLoop {
    Event(Event),
    /// The loop ended: `Ok` after a stop asked for, `Err` when something
    /// needs the person. Always the last item.
    Ended(Result<Summary, Arc<LoopError>>),
}

/// Everything one run of the loop needs, made on the loop's own thread.
pub struct Parts {
    pub api: Box<dyn Coordinator + Send>,
    pub bucket: Bucket,
    pub settings: Settings,
    pub engine: Engine,
    /// Run at the start of each analysis thread (background priority comes
    /// with the settings of "This computer").
    pub thread_start: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Where the work goes: the site, the bucket, the token and the state
/// folder. The plain build has the real site and bucket only; the demo
/// build names loopback ones.
#[derive(Clone)]
pub struct Setup {
    pub server: String,
    /// The bucket's base address; `None` for the public TESS bucket.
    pub bucket: Option<String>,
    pub store: Arc<dyn TokenStore + Send + Sync>,
    pub state_dir: PathBuf,
}

impl std::fmt::Debug for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup")
            .field("server", &self.server)
            .field("bucket", &self.bucket)
            .field("state_dir", &self.state_dir)
            .finish_non_exhaustive()
    }
}

/// Opens a page in the default browser.
pub type Opener = dyn Fn(&str) -> anyhow::Result<()> + Send + Sync;
/// Waits this long, or until the flag is set.
pub type Pace = dyn Fn(Duration, &AtomicBool) + Send + Sync;

/// What the app reaches outside itself besides the site: the browser, the
/// wait between two polls of a link, and the clock that measures a code's
/// time. Tests hand in their own, so no browser opens and nothing sleeps.
#[derive(Clone)]
pub struct Outside {
    pub opener: Arc<Opener>,
    pub pace: Arc<Pace>,
    pub now: Arc<dyn Fn() -> Instant + Send + Sync>,
    /// The battery, the warmth and the idle time of this computer, for
    /// the rules of when to work.
    pub machine: Arc<dyn Fn() -> Machine + Send + Sync>,
}

impl Outside {
    /// The real browser and the real clock.
    pub fn real() -> Self {
        Self {
            opener: Arc::new(link::open_in_browser),
            pace: Arc::new(work::sleep_unless),
            now: Arc::new(Instant::now),
            machine: Arc::new(crate::platform::machine::read),
        }
    }
}

/// The choices of "This computer" one run of the loop works under.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Share {
    /// Stars searched at once.
    pub jobs: usize,
    /// The download rate cap, megabits per second; `None` for none.
    pub max_mbps: Option<f64>,
}

impl Default for Share {
    fn default() -> Self {
        let settings = crate::settings::Settings::default();
        Self {
            jobs: settings.jobs,
            max_mbps: settings.max_mbps,
        }
    }
}

impl Share {
    /// What `settings` ask for on a computer of `cores` cores: never more stars at a
    /// time than half its cores, or than four (D13).
    pub fn of(settings: &crate::settings::Settings, cores: usize) -> Self {
        Self {
            jobs: settings.jobs_on(cores),
            max_mbps: settings.max_mbps,
        }
    }
}

/// This computer's token, as the app carries it between its threads and
/// in its messages. It never prints: `{:?}` of it, and of anything that
/// holds it (a message in a log or a panic), shows no part of the token.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub fn new(token: String) -> Self {
        Self(token)
    }

    /// The token itself, for the one place that sends it to the site.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(hidden)")
    }
}

impl Setup {
    /// Reads this computer's volunteer token. Slow on some systems (the
    /// keychain may ask the person), so not on the window's thread.
    pub fn load_token(&self) -> Result<Option<Token>, String> {
        self.store
            .load(Slot::Volunteer)
            .map(|token| token.map(Token::new))
            .map_err(|e| format!("{e:#}"))
    }

    /// Deletes this computer's volunteer token here, without telling the
    /// site (the command line's `unlink --local`).
    pub fn forget_token(&self) -> Result<(), String> {
        self.store
            .delete(Slot::Volunteer)
            .map_err(|e| format!("{e:#}"))
    }

    /// The app's own folder (settings; later its history and log): beside
    /// the work folder, never inside it (plan, D9). With the usual work
    /// folder `<data>/naturae-transits/work` it is
    /// `<data>/naturae-transits/app`.
    pub fn app_dir(&self) -> Option<PathBuf> {
        self.state_dir.parent().map(|parent| parent.join("app"))
    }

    /// The site's page where the owner sees and removes their computers.
    /// Built from the site's address, never from an answer.
    pub fn account_page(&self) -> String {
        format!("{}account", self.server)
    }

    /// Disconnects this computer, as the command line's `unlink`: the
    /// site forgets it, then the token is deleted here (also when the site
    /// no longer knew it). Any other failure keeps the token. Slow (the
    /// network, the keychain): not on the window's thread. The loop must
    /// have ended before.
    pub fn disconnect(&self) -> Result<(), String> {
        let server = self.server.clone();
        let connect = move |token: String| -> anyhow::Result<Box<dyn Coordinator>> {
            Ok(Box::new(HttpCoordinator::new(&server, Some(token))?))
        };
        let options = link::UnlinkOptions {
            verifier: false,
            local: false,
            state_dir: None,
        };
        // The library's sentences are the command line's: not shown.
        let mut said = Vec::new();
        link::unlink(&connect, &*self.store, &options, &mut said).map_err(|e| format!("{e:#}"))
    }

    /// The finished results of the work folder that are not sent yet.
    pub fn results_waiting(&self) -> usize {
        link::unsent_results(&self.state_dir)
    }

    /// The parts of one run, for `token`, under `share`.
    pub fn parts(&self, token: Token, share: Share) -> Result<Parts, LoopError> {
        let api = HttpCoordinator::new(&self.server, Some(token.reveal().to_string()))
            .map_err(LoopError::Other)?;
        let settings = Settings {
            jobs: share.jobs,
            limits: Limits {
                max_mbps: share.max_mbps,
                ..Limits::default()
            },
            once: false,
            max_tasks: None,
            no_wait: false,
            pause: Pause::default(),
            state_dir: self.state_dir.clone(),
            owner: api.fingerprint(),
        };
        Ok(Parts {
            api: Box::new(api),
            bucket: self.bucket(),
            settings,
            engine: work::default_engine(),
            // Each analysis thread, and only those: the lowest priority.
            thread_start: Some(Arc::new(crate::platform::lower_priority)),
        })
    }

    #[cfg(feature = "e2e")]
    fn bucket(&self) -> Bucket {
        match &self.bucket {
            Some(base) => Bucket::local(base),
            None => Bucket::public(),
        }
    }

    #[cfg(not(feature = "e2e"))]
    fn bucket(&self) -> Bucket {
        // Only the demo build may name another bucket.
        assert!(
            self.bucket.is_none(),
            "a bucket address needs the e2e build"
        );
        Bucket::public()
    }
}

/// The handle of one run of the loop.
#[derive(Clone)]
pub struct Control {
    stop: Arc<AtomicBool>,
    thread: Arc<JoinHandle<()>>,
}

impl Control {
    /// Asks the loop to stop after the star in hand.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Whether the loop's thread has ended.
    pub fn is_done(&self) -> bool {
        self.thread.is_finished()
    }

    /// Stops the loop and waits for it at most `limit`. True if it ended
    /// in time. An analysis still running is left to the process's end:
    /// its attempt was already uncounted when the loop saw the stop.
    pub fn quit(&self, limit: Duration) -> bool {
        self.stop();
        let end = Instant::now() + limit;
        while !self.is_done() {
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

/// Starts one run of the loop on a new thread. `make` builds its parts
/// there (a slow keychain or a bad address never holds the window).
pub fn spawn_loop<F>(make: F) -> (Control, UnboundedReceiver<FromLoop>)
where
    F: FnOnce() -> Result<Parts, LoopError> + Send + 'static,
{
    let (tx, rx) = unbounded();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("naturae-work".into())
        .spawn(move || {
            let ended = std::panic::catch_unwind(AssertUnwindSafe(|| run(make, &flag, &tx)))
                .unwrap_or_else(|_| {
                    Err(LoopError::Other(anyhow::anyhow!(
                        "the work stopped unexpectedly (an error inside the program)"
                    )))
                });
            let _ = tx.unbounded_send(FromLoop::Ended(ended.map_err(Arc::new)));
        })
        .expect("starting the work thread");
    let thread = Arc::new(thread);
    (Control { stop, thread }, rx)
}

/// Longest wait for the loop when quitting (plan, "Pause, quit, sleep").
pub const QUIT_WAIT: Duration = Duration::from_secs(2);
/// How long quitting waits for a write to the app's folder.
pub const WRITE_WAIT: Duration = Duration::from_secs(2);

/// What quitting does to the work, the same on every way out (the app's
/// Quit, the menu bar's, Cmd-Q, a signal, the end of the session): the
/// loop is asked to stop exactly as Pause asks it, and waited for a
/// moment; then the writes to the app's folder are waited for. The app
/// keeps the run it started here, so a way out that does not pass through
/// the window's messages finds it.
#[derive(Clone, Default)]
pub struct Shutdown {
    control: Arc<std::sync::Mutex<Option<Control>>>,
    writes: Writes,
    /// Say on the standard error what each run found (a rehearsal).
    told: Arc<AtomicBool>,
}

/// What [`Shutdown::run`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped {
    /// False if an analysis was still running when the wait ended: it is
    /// done again at the next start (its attempt was uncounted when the
    /// loop saw the stop).
    pub loop_ended: bool,
    /// False if a write to the app's folder was still under way.
    pub written: bool,
}

impl Shutdown {
    pub fn new(writes: Writes) -> Self {
        Self {
            control: Arc::default(),
            writes,
            told: Arc::default(),
        }
    }

    /// From now on, each run says what it found on the standard error.
    pub fn tell(&self) {
        self.told.store(true, Ordering::SeqCst);
    }

    /// The run of the loop under way, or none.
    pub fn watch(&self, control: Option<Control>) {
        *self.control.lock().unwrap_or_else(|e| e.into_inner()) = control;
    }

    /// Stops the loop and waits for it, then for the writes. Run again, it
    /// finds both done and returns at once.
    pub fn run(&self) -> Stopped {
        let control = self
            .control
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let had_loop = control.as_ref().is_some_and(|control| !control.is_done());
        let loop_ended = control.is_none_or(|control| control.quit(QUIT_WAIT));
        if !loop_ended {
            eprintln!("quitting while an analysis runs; it is done again at the next start");
        }
        // What is being written to the app's folder is written before the
        // app is gone (a small file: well under the wait).
        let written = self.writes.wait(WRITE_WAIT);
        if !written {
            eprintln!("quitting before the app's settings were written");
        }
        if self.told.load(Ordering::SeqCst) {
            eprintln!(
                "shutdown on {:?}: a loop was running {}, it ended in time {loop_ended}, \
                 writes done {written}",
                std::thread::current().name().unwrap_or("a thread"),
                had_loop,
            );
        }
        Stopped {
            loop_ended,
            written,
        }
    }
}

fn run<F>(make: F, stop: &AtomicBool, tx: &UnboundedSender<FromLoop>) -> Result<Summary, LoopError>
where
    F: FnOnce() -> Result<Parts, LoopError>,
{
    let parts = make()?;
    let sleeper = |d| work::sleep_unless(d, stop);
    let observer = |event: &Event| {
        // The window may be gone (quitting): nothing to tell then.
        let _ = tx.unbounded_send(FromLoop::Event(event.clone()));
    };
    let hooks = Hooks {
        sleeper: &sleeper,
        jitter: &jitter,
        now: &Instant::now,
        engine: parts.engine,
        analysis_limit: work::ANALYSIS_LIMIT,
        observer: &observer,
        thread_start: parts.thread_start,
    };
    work::run_with(&*parts.api, &parts.bucket, &parts.settings, stop, &hooks)
}

/// A random number of seconds in `0..=max`, as the command line's.
fn jitter(max: u64) -> u64 {
    use std::hash::{BuildHasher, Hasher, RandomState};
    if max == 0 {
        return 0;
    }
    RandomState::new().build_hasher().finish() % (max + 1)
}

/// Why the account's counts did not come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeFailure {
    /// The site cannot be reached.
    Offline,
    /// The site answered with an error; the loop reports what matters.
    Refused,
}

/// Asks the site for the account's counts (`GET /api/v1/compute/me`) on a
/// thread of its own, and gives the answer as a future.
pub fn fetch_me(
    server: String,
    token: Token,
) -> impl Future<Output = Result<MeResponse, MeFailure>> + Send + 'static {
    blocking(move || {
        let api = HttpCoordinator::new(&server, Some(token.reveal().to_string()))
            .map_err(|_| MeFailure::Refused)?;
        api.me().map_err(|e| match e {
            ApiError::Network(_) => MeFailure::Offline,
            _ => MeFailure::Refused,
        })
    })
}

/// Why an answer of the site's newer calls (standings, the account's
/// computers) did not come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallFailure {
    /// The site cannot be reached.
    Offline,
    /// The site does not have the call yet (404): not asked again.
    Unsupported,
    /// The site answered with another error.
    Refused,
}

/// Asks the site what became of the stars `ids` this account sent
/// (`POST /api/v1/compute/standings`), on a thread of its own.
pub fn fetch_standings(
    server: String,
    token: Token,
    ids: Vec<Uuid>,
) -> impl Future<Output = Result<Vec<Standing>, CallFailure>> + Send + 'static {
    blocking(move || {
        let api = HttpCoordinator::new(&server, Some(token.reveal().to_string()))
            .map_err(|_| CallFailure::Refused)?;
        api.standings(&ids).map_err(|e| match e {
            ApiError::Network(_) => CallFailure::Offline,
            ApiError::Http { status: 404, .. } => CallFailure::Unsupported,
            _ => CallFailure::Refused,
        })
    })
}

/// Asks the site for the computers of the account
/// (`GET /api/v1/compute/devices`), on a thread of its own.
pub fn fetch_devices(
    server: String,
    token: Token,
) -> impl Future<Output = Result<Vec<AccountDevice>, CallFailure>> + Send + 'static {
    blocking(move || {
        let api = HttpCoordinator::new(&server, Some(token.reveal().to_string()))
            .map_err(|_| CallFailure::Refused)?;
        api.devices().map_err(|e| match e {
            ApiError::Network(_) => CallFailure::Offline,
            ApiError::Http { status: 404, .. } => CallFailure::Unsupported,
            _ => CallFailure::Refused,
        })
    })
}

/// Runs `f` on a new thread and gives its result as a future, so slow
/// calls (the keychain, the network) never hold the window.
pub fn blocking<T, F>(f: F) -> impl Future<Output = T> + Send + 'static
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    async move { rx.await.expect("the helper thread always answers") }
}

/// As [`blocking`], for work that reads what the site sent: should it
/// panic, the answer is `None` (a failure to show), never a future that
/// does not end.
pub fn guarded<T, F>(f: F) -> impl Future<Output = Option<T>> + Send + 'static
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (tx, rx) = oneshot::channel();
    let spawned = std::thread::Builder::new().spawn(move || {
        // A panic drops `tx`: the future below then ends with `None`.
        let _ = tx.send(f());
    });
    async move {
        spawned.ok()?;
        rx.await.ok()
    }
}

type Job = Box<dyn FnOnce() + Send>;

/// A few helper threads for many small pieces of work (the figures of a
/// page): at most `most` run at once, whatever is asked; the rest wait
/// their turn. The threads end when nothing waits.
pub struct Pool {
    most: usize,
    /// What waits, and the threads that run.
    state: std::sync::Mutex<(std::collections::VecDeque<Job>, usize)>,
}

/// The figures of the pages read: fetched and checked three at a time.
pub static FIGURES: Pool = Pool::new(3);

impl Pool {
    pub const fn new(most: usize) -> Self {
        Self {
            most,
            state: std::sync::Mutex::new((std::collections::VecDeque::new(), 0)),
        }
    }

    /// Runs `f` on one of the pool's threads when one is free, and gives
    /// its result as a future: `None` if it panicked or could not be run.
    pub fn run<T, F>(&'static self, f: F) -> impl Future<Output = Option<T>> + Send + 'static
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0.push_back(Box::new(move || {
            let _ = tx.send(f());
        }));
        if state.1 < self.most {
            state.1 += 1;
            let made = std::thread::Builder::new()
                .name("naturae-figures".into())
                .spawn(move || self.work());
            if made.is_err() {
                state.1 -= 1;
                if state.1 == 0 {
                    // Nobody would ever take them: each ends as `None`.
                    state.0.clear();
                }
            }
        }
        drop(state);
        async move { rx.await.ok() }
    }

    fn work(&self) {
        loop {
            let job = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                match state.0.pop_front() {
                    Some(job) => job,
                    None => {
                        state.1 -= 1;
                        return;
                    }
                }
            };
            // A panic ends that one piece of work (its sender is dropped,
            // its future says `None`), not the thread's turn at the rest.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        }
    }
}

/// The writes to the app's folder that are under way, so that quitting
/// can wait for them: a write that lands after the window is gone could
/// leave a half-made folder behind, or lose the last choice.
#[derive(Debug, Clone, Default)]
pub struct Writes(Arc<(std::sync::Mutex<usize>, std::sync::Condvar)>);

/// One write under way; it is over when this is dropped.
pub struct Writing(Writes);

impl Writes {
    fn begin(&self) -> Writing {
        *self.0.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        Writing(self.clone())
    }

    /// Runs the write `f` on a new thread, as [`blocking`] does. It counts
    /// as under way from this call, not from when the thread starts.
    pub fn run<T, F>(&self, f: F) -> impl Future<Output = T> + Send + 'static
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let writing = self.begin();
        blocking(move || {
            let result = f();
            drop(writing);
            result
        })
    }

    /// Waits until no write is under way, `at_most` so long. `false` when
    /// one still is.
    pub fn wait(&self, at_most: Duration) -> bool {
        let (count, done) = &*self.0;
        let guard = count.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = done
            .wait_timeout_while(guard, at_most, |under_way| *under_way > 0)
            .unwrap_or_else(|e| e.into_inner());
        *guard == 0
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        let (count, done) = &*self.0.0;
        let mut under_way = count.lock().unwrap_or_else(|e| e.into_inner());
        *under_way = under_way.saturating_sub(1);
        done.notify_all();
    }
}

// ---------------------------------------------------------------- linking

/// What the link thread tells the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FromLink {
    /// The site gave a code; the browser is being opened on
    /// `page_with_code`.
    Code {
        user_code: String,
        page: String,
        page_with_code: String,
        expires_in: Duration,
    },
    /// The browser could not be opened.
    BrowserFailed,
    /// The owner confirmed and the token is saved. Last item.
    Linked { label: String },
    /// This computer has a token already (the command line connected it):
    /// nothing was asked of the site. Last item.
    AlreadyLinked,
    /// The site needs a newer version of the program. Last item.
    UpdateNeeded(String),
    /// Last item.
    Failed(LinkFailure),
}

/// The handle of a link in progress.
pub struct LinkControl {
    cancel: Arc<AtomicBool>,
}

impl LinkControl {
    /// Stops asking the site. The code on the site runs out by itself.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

impl Drop for LinkControl {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Connects this computer as `label`, on a new thread: see the module's
/// text. Nothing is sent after the handle is cancelled or dropped.
pub fn spawn_link(
    setup: Setup,
    label: String,
    outside: Outside,
) -> (LinkControl, UnboundedReceiver<FromLink>) {
    let (tx, rx) = unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    std::thread::Builder::new()
        .name("naturae-link".into())
        .spawn(move || {
            let last = std::panic::catch_unwind(AssertUnwindSafe(|| {
                link_run(&setup, &label, &outside, &flag, &tx)
            }))
            .unwrap_or_else(|_| {
                Some(FromLink::Failed(LinkFailure::Other(
                    "an error inside the program".into(),
                )))
            });
            if let Some(last) = last
                && !flag.load(Ordering::SeqCst)
            {
                let _ = tx.unbounded_send(last);
            }
        })
        .expect("starting the link thread");
    (LinkControl { cancel }, rx)
}

/// One link, from the code to its end. Gives the last thing to tell the
/// window, or nothing when it was cancelled.
fn link_run(
    setup: &Setup,
    label: &str,
    outside: &Outside,
    cancel: &AtomicBool,
    tx: &UnboundedSender<FromLink>,
) -> Option<FromLink> {
    let other = |e: anyhow::Error| FromLink::Failed(LinkFailure::Other(format!("{e:#}")));
    let http = match HttpCoordinator::new(&setup.server, None) {
        Ok(http) => http,
        Err(e) => return Some(other(e)),
    };
    let api = Watched::new(&http);
    let store = &*setup.store;
    let now = || (outside.now)();
    let mut pending = match link::start(&api, http.base(), store, Slot::Volunteer, label, now()) {
        Ok(pending) => pending,
        Err(e) if e.downcast_ref::<AlreadyLinked>().is_some() => {
            return Some(FromLink::AlreadyLinked);
        }
        Err(e) => return Some(api.failure(e)),
    };
    if cancel.load(Ordering::SeqCst) {
        return None;
    }
    let _ = tx.unbounded_send(FromLink::Code {
        user_code: pending.user_code.clone(),
        page: pending.page.clone(),
        page_with_code: pending.page_with_code.clone(),
        expires_in: pending.expires_in(now()),
    });
    if (outside.opener)(&pending.page_with_code).is_err() {
        let _ = tx.unbounded_send(FromLink::BrowserFailed);
    }
    let mut wait = pending.interval();
    loop {
        // Never past the code's end: then the next poll says "expired"
        // without asking the site.
        (outside.pace)(wait.min(pending.expires_in(now())), cancel);
        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        api.forget();
        match pending.poll_once(&api, store, now()) {
            Ok(PollOutcome::Waiting { next_in }) => wait = next_in,
            Ok(PollOutcome::Linked { label }) => return Some(FromLink::Linked { label }),
            Ok(PollOutcome::Refused) => return Some(FromLink::Failed(LinkFailure::Refused)),
            Ok(PollOutcome::Expired) => return Some(FromLink::Failed(LinkFailure::Expired)),
            Err(e) => return Some(api.failure(e)),
        }
    }
}

/// An error's text for the window: the library's sentences that tell
/// people to run a command of the command-line program are left out (the
/// window then says only that connecting did not work).
fn own_words(text: &str) -> String {
    // The command-line program is `naturae` (it was `naturae-transits`).
    if text.contains("`naturae ") || text.contains("naturae-transits") {
        String::new()
    } else {
        text.to_string()
    }
}

/// The coordinator, remembering how the last link request ended. The link
/// code gives its errors as the command line's sentences; the window needs
/// to know which error it was, and reads it here.
struct Watched<'a> {
    inner: &'a HttpCoordinator,
    last: std::sync::Mutex<Option<Result<(), ApiError>>>,
}

impl<'a> Watched<'a> {
    fn new(inner: &'a HttpCoordinator) -> Self {
        Self {
            inner,
            last: std::sync::Mutex::new(None),
        }
    }

    fn forget(&self) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn note<T>(&self, result: Result<T, ApiError>) -> Result<T, ApiError> {
        let kept = result.as_ref().map(|_| ()).map_err(ApiError::clone);
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(kept);
        result
    }

    /// What to tell the window when the link code failed with `error`.
    fn failure(&self, error: anyhow::Error) -> FromLink {
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner()).take();
        let failure = match last {
            // The site said yes, and then something here did not hold:
            // the token's kind or form, or saving it.
            Some(Ok(())) => LinkFailure::NotSaved,
            Some(Err(ApiError::Network(_))) => LinkFailure::Offline,
            Some(Err(api_error)) => match api::classify_stop(&api_error) {
                LoopError::UpdateRequired(text) => return FromLink::UpdateNeeded(text),
                LoopError::TooManyDevices(_) => LinkFailure::TooManyDevices,
                LoopError::NotInTest => LinkFailure::NotInTest,
                LoopError::Blocked => LinkFailure::Blocked,
                // A busy site that stayed busy: as out of reach.
                _ if matches!(
                    api_error,
                    ApiError::Http {
                        status: 429 | 503,
                        ..
                    }
                ) =>
                {
                    LinkFailure::Offline
                }
                other => LinkFailure::Other(own_words(&other.to_string())),
            },
            // Nothing was asked: the token store, or an answer refused
            // before it was used.
            None => LinkFailure::Other(own_words(&format!("{error:#}"))),
        };
        FromLink::Failed(failure)
    }
}

impl Coordinator for Watched<'_> {
    fn link_start(&self, req: &LinkRequest) -> Result<LinkStart, ApiError> {
        // A code that the site gave and this program refuses (a page
        // elsewhere, a code in another form) is not "the token was not
        // kept": only a granted poll is remembered as a yes.
        let result = self.inner.link_start(req);
        if let Err(error) = &result {
            *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(error.clone()));
        }
        result
    }
    fn link_poll(&self, device_code: &str) -> Result<LinkGranted, ApiError> {
        self.note(self.inner.link_poll(device_code))
    }
    fn claim(&self, req: &ClaimRequest) -> Result<ClaimResponse, ApiError> {
        self.inner.claim(req)
    }
    fn submit(&self, id: Uuid, sub: &ResultSubmission) -> Result<ResultReceipt, ApiError> {
        self.inner.submit(id, sub)
    }
    fn release(&self, id: Uuid, reason: ReleaseReason) -> Result<(), ApiError> {
        self.inner.release(id, reason)
    }
    fn me(&self) -> Result<MeResponse, ApiError> {
        self.inner.me()
    }
    fn unlink(&self) -> Result<(), ApiError> {
        self.inner.unlink()
    }
    fn upload_campaign(&self, c: &CampaignFile) -> Result<(), ApiError> {
        self.inner.upload_campaign(c)
    }
    fn campaign_state(&self, name: &str, state: &str) -> Result<(), ApiError> {
        self.inner.campaign_state(name, state)
    }
}
