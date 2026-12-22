//! The volunteer work loop of `naturae-client`, for the phone app.
//!
//! The app (Expo / React Native, Kotlin and Swift for the background jobs)
//! gets one object, [`Compute`], through UniFFI. Every call returns at once:
//! linking and the work loop run on threads of their own, and the app reads
//! what they are doing with [`Compute::status`], [`Compute::link_state`] and
//! [`Compute::log_since`]. Only [`Compute::wait`] blocks, for a background
//! job that has to stay alive while the loop finishes.
//!
//! What differs from the desktop app:
//!
//! - The token is a private file in the app's own folder (`compute-token`),
//!   not a keychain item. Only this app can read its sandbox, and the phone
//!   keeps it encrypted at rest.
//! - The app names its folder ([`Config::app_dir`]); nothing here looks for
//!   the platform's folders.
//! - The link page is not opened here: [`LinkState::Code`] carries the
//!   address, and the app opens it in the phone's browser.
//! - A run can end by itself: after `max_seconds` (the window a phone's
//!   system gives a background job), after `max_stars`, or once the day's
//!   download budget is spent ([`Share::daily_bytes`], kept in `usage.json`
//!   so the screen and the background job share it).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use naturae_client::api::{self, ClientName, HttpCoordinator};
use naturae_client::events::{Event, LoopError};
use naturae_client::fetch::{Bucket, Limits};
use naturae_client::link::{self, AlreadyLinked, PollOutcome};
use naturae_client::token::{Slot, TokenFile, TokenStore};
use naturae_client::work::{self, Hooks, Pause, Settings, Stopped, Summary};
use serde::{Deserialize, Serialize};

mod background;
mod usage;

pub use background::{BackgroundOutcome, BackgroundPrefs, run_in_background, stop_background};

uniffi::setup_scaffolding!();

/// How this program names itself to the site, with its platform
/// (`android-aarch64`, `ios-aarch64`).
pub const CLIENT_NAME: ClientName = ClientName {
    name: "naturae-mobile",
    version: env!("CARGO_PKG_VERSION"),
};

/// Lines kept for [`Compute::log_since`].
const LOG_LINES: usize = 200;

/// The engine the phone runs, as the site names it (`transit-core 0.5.0`).
#[uniffi::export]
pub fn engine() -> String {
    transit_core::ALGORITHM.to_string()
}

/// Most stars a phone with `cores` cores may search at once: half of them,
/// at least one, as on a computer.
#[uniffi::export]
pub fn max_jobs(cores: u32) -> u32 {
    work::max_jobs(cores as usize) as u32
}

/// What the app tells the library once, at start.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Config {
    /// A folder of the app's own (Android `filesDir`, iOS Application
    /// Support), as a path. It holds the token, the work folder and the
    /// day's download count.
    pub app_dir: String,
    /// Another site, `http://127.0.0.1:<port>/`: only in the e2e build.
    pub server: Option<String>,
    /// Another light-curve bucket, `http://127.0.0.1:<port>/`: only in the
    /// e2e build.
    pub bucket: Option<String>,
}

/// What one run may use.
#[derive(Debug, Clone, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    /// Stars searched at once; brought within `1..=max_jobs(cores)`.
    pub jobs: u32,
    /// Download rate cap, megabits per second; `None` for none.
    pub max_mbps: Option<f64>,
    /// Stop asking for stars after this long; a star being searched is
    /// kept and done again at the next run.
    pub max_seconds: Option<u64>,
    /// Stop after this many stars.
    pub max_stars: Option<u64>,
    /// Most bytes downloaded per day (UTC), across runs. The star that
    /// passes the budget is still searched and sent.
    pub daily_bytes: Option<u64>,
    /// End when the site has no star to give, instead of waiting: for
    /// background jobs, whose time is short.
    pub no_wait: bool,
}

/// What the loop is doing now.
#[derive(Debug, Clone, PartialEq, Serialize, uniffi::Enum)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Phase {
    Idle,
    /// Reading the work folder, asking the site for a star.
    Asking,
    Downloading,
    Searching,
    /// Sending a result.
    Sending,
    /// Something failed, or the site has no star: asking again after
    /// `seconds`.
    Waiting {
        seconds: u64,
    },
    /// Computing is switched off on the site.
    ComputeOff,
    /// Stop was asked; a search in progress is finishing.
    Stopping,
}

/// Why the last run ended.
#[derive(Debug, Clone, PartialEq, Serialize, uniffi::Enum)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Ended {
    /// Stopped by the app, or its time or star limit was reached.
    Stopped,
    /// The day's download budget is spent.
    BudgetSpent,
    /// The site had no star to give (`no_wait`).
    NoWork,
    /// Computing is switched off on the site.
    ComputeOff,
    /// The site needs another version of the app; the text says which.
    UpdateRequired {
        message: String,
    },
    /// The site no longer knows this phone: the token is forgotten, link
    /// again.
    Disconnected,
    /// The account is not in the closed test.
    NotInTest,
    /// The account is blocked from volunteer computing.
    Blocked,
    /// The account has too many computers.
    TooManyDevices {
        message: String,
    },
    /// Another loop holds this work folder.
    Busy,
    Failed {
        message: String,
    },
}

/// A snapshot of the work, for the screen.
#[derive(Debug, Clone, PartialEq, Serialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub running: bool,
    pub phase: Phase,
    /// The star in hand, or the last one.
    pub tic: Option<u64>,
    /// Stars searched by this run.
    pub analysed: u64,
    /// Results the site took during this run.
    pub sent: u64,
    /// Signals in the stars searched by this run (experimental: not
    /// planets).
    pub signals: u64,
    /// Seconds the last search took.
    pub last_seconds: Option<f64>,
    /// Bytes downloaded by this run.
    pub run_bytes: u64,
    /// Bytes downloaded today (UTC), all runs.
    pub today_bytes: u64,
    /// Why the last run ended; `None` while one runs, or before the first.
    pub ended: Option<Ended>,
}

/// One line of what the loop did, in the command line's words.
#[derive(Debug, Clone, PartialEq, Serialize, uniffi::Record)]
pub struct LogLine {
    pub seq: u64,
    /// Unix seconds.
    pub at: i64,
    pub text: String,
}

/// Where linking this phone stands.
#[derive(Debug, Clone, PartialEq, Serialize, uniffi::Enum)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LinkState {
    Idle,
    /// Asking the site for a code.
    Asking,
    /// Show `user_code` and open `page_with_code` in the browser; the owner
    /// confirms there. Polling goes on by itself.
    Code {
        user_code: String,
        page: String,
        page_with_code: String,
        expires_in_seconds: u64,
    },
    /// Linked: `label` is the phone's name on the account.
    Linked {
        label: String,
    },
    /// This phone already had a token.
    AlreadyLinked,
    Refused,
    Expired,
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, uniffi::Error)]
pub enum MobileError {
    /// This phone has no token: link it first.
    NotLinked,
    /// A run is already going.
    AlreadyRunning,
    /// The day's download budget is already spent.
    BudgetSpent,
    // Not `message`: Kotlin's exceptions have one of their own.
    Failed {
        reason: String,
    },
}

impl std::fmt::Display for MobileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MobileError::NotLinked => f.write_str("this phone is not linked"),
            MobileError::AlreadyRunning => f.write_str("the search is already running"),
            MobileError::BudgetSpent => f.write_str("today's download budget is spent"),
            MobileError::Failed { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for MobileError {}

fn failed(e: impl std::fmt::Display) -> MobileError {
    MobileError::Failed {
        reason: e.to_string(),
    }
}

/// The volunteer computer on this phone. One per process: the app makes
/// it once and shares it between the screen and the background job.
#[derive(uniffi::Object)]
pub struct Compute {
    app_dir: PathBuf,
    inner: Arc<Inner>,
}

/// See [`Compute::shared`].
static SHARED: Mutex<Option<Arc<Compute>>> = Mutex::new(None);

struct Inner {
    server: String,
    bucket: Option<String>,
    state_dir: PathBuf,
    token: TokenFile,
    usage: PathBuf,
    shared: Mutex<Shared>,
    /// Signalled when a run ends.
    ended: Condvar,
    run_stop: Mutex<Option<Arc<AtomicBool>>>,
    link_cancel: Mutex<Option<Arc<AtomicBool>>>,
}

struct Shared {
    status: Status,
    log: VecDeque<LogLine>,
    next_seq: u64,
    link: LinkState,
}

#[uniffi::export]
impl Compute {
    #[uniffi::constructor]
    pub fn new(config: Config) -> Result<Arc<Self>, MobileError> {
        let app_dir = PathBuf::from(&config.app_dir);
        if !app_dir.is_absolute() {
            return Err(failed("the app folder must be an absolute path"));
        }
        std::fs::create_dir_all(&app_dir)
            .map_err(|e| failed(format!("{}: {e}", app_dir.display())))?;
        let (server, bucket) = sources(config.server, config.bucket)?;
        // Already set by an earlier `Compute` of this process: same name.
        let _ = api::set_client_name(CLIENT_NAME);
        let usage = app_dir.join("usage.json");
        let today_bytes = usage::today(&usage).bytes;
        Ok(Arc::new(Self {
            app_dir: app_dir.clone(),
            inner: Arc::new(Inner {
                server,
                bucket,
                state_dir: app_dir.join("work"),
                token: TokenFile(app_dir.join("compute-token")),
                usage,
                shared: Mutex::new(Shared {
                    status: Status {
                        running: false,
                        phase: Phase::Idle,
                        tic: None,
                        analysed: 0,
                        sent: 0,
                        signals: 0,
                        last_seconds: None,
                        run_bytes: 0,
                        today_bytes,
                        ended: None,
                    },
                    log: VecDeque::new(),
                    next_seq: 1,
                    link: LinkState::Idle,
                }),
                ended: Condvar::new(),
                run_stop: Mutex::new(None),
                link_cancel: Mutex::new(None),
            }),
        }))
    }

    /// The one `Compute` of this process for `config.app_dir`: the screen
    /// and the background job get the same object, so they never run two
    /// loops on one work folder. A `config` naming another folder replaces
    /// it (only tests do that).
    #[uniffi::constructor]
    pub fn shared(config: Config) -> Result<Arc<Self>, MobileError> {
        let mut shared = lock(&SHARED);
        if let Some(compute) = shared.as_ref()
            && compute.app_dir.as_os_str() == config.app_dir.as_str()
        {
            return Ok(Arc::clone(compute));
        }
        let compute = Self::new(config)?;
        *shared = Some(Arc::clone(&compute));
        Ok(compute)
    }

    /// What the background job may use; it reads them at each start.
    pub fn background(&self) -> BackgroundPrefs {
        background::read_prefs(&self.app_dir)
    }

    /// Saves what the background job may use.
    pub fn set_background(&self, prefs: BackgroundPrefs) -> Result<(), MobileError> {
        background::write_prefs(&self.app_dir, &prefs).map_err(failed)
    }

    /// Whether this phone holds a token.
    pub fn is_linked(&self) -> Result<bool, MobileError> {
        Ok(self
            .inner
            .token
            .load(Slot::Volunteer)
            .map_err(failed)?
            .is_some())
    }

    /// Forgets this phone's token here. The phone stays listed on the
    /// account until it is removed there.
    pub fn forget(&self) -> Result<(), MobileError> {
        if self.status().running {
            return Err(MobileError::AlreadyRunning);
        }
        self.inner.token.delete(Slot::Volunteer).map_err(failed)
    }

    /// Starts linking this phone as `label`; follow it with
    /// [`Compute::link_state`]. A link already in progress is cancelled.
    pub fn link_begin(&self, label: String) {
        self.link_cancel();
        let cancel = Arc::new(AtomicBool::new(false));
        *lock(&self.inner.link_cancel) = Some(Arc::clone(&cancel));
        self.inner.set_link(LinkState::Asking);
        let inner = Arc::clone(&self.inner);
        std::thread::Builder::new()
            .name("naturae-link".into())
            .spawn(move || {
                let last = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    link_run(&inner, &label, &cancel)
                }))
                .unwrap_or_else(|_| LinkState::Failed {
                    message: "an error inside the program".into(),
                });
                if !cancel.load(Ordering::SeqCst) {
                    inner.set_link(last);
                }
            })
            .expect("starting the link thread");
    }

    pub fn link_state(&self) -> LinkState {
        lock(&self.inner.shared).link.clone()
    }

    /// Stops a link in progress (the code stays valid on the site until it
    /// expires, but nothing here waits for it).
    pub fn link_cancel(&self) {
        if let Some(cancel) = lock(&self.inner.link_cancel).take() {
            cancel.store(true, Ordering::SeqCst);
        }
        let mut shared = lock(&self.inner.shared);
        if matches!(shared.link, LinkState::Asking | LinkState::Code { .. }) {
            shared.link = LinkState::Idle;
        }
    }

    /// Starts the work loop under `share`.
    pub fn start(&self, share: Share) -> Result<(), MobileError> {
        let inner = &self.inner;
        let mut run_stop = lock(&inner.run_stop);
        if run_stop.is_some() {
            return Err(MobileError::AlreadyRunning);
        }
        let token = inner
            .token
            .load(Slot::Volunteer)
            .map_err(failed)?
            .ok_or(MobileError::NotLinked)?;
        let today = usage::today(&inner.usage);
        if share.daily_bytes.is_some_and(|cap| today.bytes >= cap) {
            return Err(MobileError::BudgetSpent);
        }
        let api = HttpCoordinator::new(&inner.server, Some(token)).map_err(failed)?;
        let bucket = inner.bucket()?;
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let settings = Settings {
            jobs: (share.jobs as usize).clamp(1, work::max_jobs(cores)),
            limits: Limits {
                max_mbps: share.max_mbps,
                ..Limits::default()
            },
            once: false,
            max_tasks: share.max_stars,
            no_wait: share.no_wait,
            pause: Pause::default(),
            state_dir: inner.state_dir.clone(),
            owner: api.fingerprint(),
        };
        let stop = Arc::new(AtomicBool::new(false));
        *run_stop = Some(Arc::clone(&stop));
        {
            let mut shared = lock(&inner.shared);
            shared.status = Status {
                running: true,
                phase: Phase::Asking,
                analysed: 0,
                sent: 0,
                signals: 0,
                run_bytes: 0,
                today_bytes: today.bytes,
                ended: None,
                ..shared.status.clone()
            };
        }
        drop(run_stop);
        if let Some(seconds) = share.max_seconds {
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("naturae-timer".into())
                .spawn(move || {
                    // Ends early once the run is over: the run sets `stop`.
                    work::sleep_unless(Duration::from_secs(seconds), &stop);
                    stop.store(true, Ordering::SeqCst);
                })
                .map_err(failed)?;
        }
        let inner = Arc::clone(inner);
        std::thread::Builder::new()
            .name("naturae-work".into())
            .spawn(move || {
                let budget = Arc::new(AtomicBool::new(false));
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run(
                        &inner,
                        &api,
                        &bucket,
                        &settings,
                        &stop,
                        &budget,
                        share.daily_bytes,
                    )
                }))
                .unwrap_or_else(|_| {
                    Err(LoopError::Other(anyhow::anyhow!(
                        "an error inside the program"
                    )))
                });
                stop.store(true, Ordering::SeqCst);
                if matches!(result, Err(LoopError::Disconnected)) {
                    let _ = inner.token.delete(Slot::Volunteer);
                }
                let ended = ended_of(&result, budget.load(Ordering::SeqCst));
                inner.log(closing_line(&result));
                *lock(&inner.run_stop) = None;
                let mut shared = lock(&inner.shared);
                shared.status.running = false;
                shared.status.phase = Phase::Idle;
                shared.status.ended = Some(ended);
                drop(shared);
                inner.ended.notify_all();
            })
            .map_err(failed)?;
        Ok(())
    }

    /// Asks the loop to stop. A star being downloaded is given up and asked
    /// for again later; one being searched is finished first when it can be
    /// within a few seconds, otherwise kept for the next run.
    pub fn stop(&self) {
        if let Some(stop) = lock(&self.inner.run_stop).as_ref() {
            stop.store(true, Ordering::SeqCst);
        }
    }

    /// Waits up to `timeout_ms` for the run to end; whether it has. Blocks:
    /// for background jobs only, never on the app's main thread.
    pub fn wait(&self, timeout_ms: u64) -> bool {
        let end = Instant::now() + Duration::from_millis(timeout_ms);
        let mut shared = lock(&self.inner.shared);
        while shared.status.running {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            shared = self
                .inner
                .ended
                .wait_timeout(shared, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        true
    }

    pub fn status(&self) -> Status {
        let mut status = lock(&self.inner.shared).status.clone();
        if !status.running {
            // Another process (the background job) may have downloaded since.
            status.today_bytes = usage::today(&self.inner.usage).bytes;
        }
        status
    }

    /// The lines after `seq` (0 for all that are kept), oldest first.
    pub fn log_since(&self, seq: u64) -> Vec<LogLine> {
        lock(&self.inner.shared)
            .log
            .iter()
            .filter(|line| line.seq > seq)
            .cloned()
            .collect()
    }

    /// Finished results on this phone not yet sent to the site.
    pub fn results_waiting(&self) -> u32 {
        link::unsent_results(&self.inner.state_dir) as u32
    }
}

/// The same calls with JSON in and out, for the React Native module: the
/// Swift and Kotlin halves pass strings through and TypeScript holds the
/// types (`modules/naturae-compute/src/types.ts` in the app), so the shape
/// is written once, here. Keys are camelCase; enums carry a `kind`.
#[uniffi::export]
impl Compute {
    pub fn status_json(&self) -> String {
        to_json(&self.status())
    }

    pub fn link_state_json(&self) -> String {
        to_json(&self.link_state())
    }

    pub fn log_since_json(&self, seq: u64) -> String {
        to_json(&self.log_since(seq))
    }

    pub fn background_json(&self) -> String {
        to_json(&self.background())
    }

    pub fn set_background_json(&self, prefs: String) -> Result<(), MobileError> {
        self.set_background(serde_json::from_str(&prefs).map_err(failed)?)
    }

    pub fn start_json(&self, share: String) -> Result<(), MobileError> {
        self.start(serde_json::from_str(&share).map_err(failed)?)
    }
}

fn to_json(value: &impl Serialize) -> String {
    // These types always serialise.
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

impl Inner {
    fn set_link(&self, state: LinkState) {
        lock(&self.shared).link = state;
    }

    fn log(&self, text: String) {
        let mut shared = lock(&self.shared);
        let seq = shared.next_seq;
        shared.next_seq += 1;
        if shared.log.len() == LOG_LINES {
            shared.log.pop_front();
        }
        shared.log.push_back(LogLine {
            seq,
            at: unix_now(),
            text,
        });
    }

    #[cfg(any(test, feature = "e2e"))]
    fn bucket(&self) -> Result<Bucket, MobileError> {
        Ok(match &self.bucket {
            Some(base) => Bucket::local(base),
            None => Bucket::public(),
        })
    }

    #[cfg(not(any(test, feature = "e2e")))]
    fn bucket(&self) -> Result<Bucket, MobileError> {
        // `sources` refuses a bucket outside the e2e build.
        debug_assert!(self.bucket.is_none());
        Ok(Bucket::public())
    }
}

/// The site and the bucket to use: naturae.wiki and the public bucket,
/// unless the e2e build is given loopback ones.
fn sources(
    server: Option<String>,
    bucket: Option<String>,
) -> Result<(String, Option<String>), MobileError> {
    if !cfg!(any(test, feature = "e2e")) && (server.is_some() || bucket.is_some()) {
        return Err(failed("another site or bucket needs the e2e build"));
    }
    Ok((
        server.unwrap_or_else(|| api::COORDINATOR.to_string()),
        bucket,
    ))
}

/// One link, from the code to its end; the state to show last.
fn link_run(inner: &Inner, label: &str, cancel: &AtomicBool) -> LinkState {
    let fail = |e: anyhow::Error| LinkState::Failed {
        message: format!("{e:#}"),
    };
    let http = match HttpCoordinator::new(&inner.server, None) {
        Ok(http) => http,
        Err(e) => return fail(e),
    };
    let mut pending = match link::start(
        &http,
        http.base(),
        &inner.token,
        Slot::Volunteer,
        label,
        Instant::now(),
    ) {
        Ok(pending) => pending,
        Err(e) if e.downcast_ref::<AlreadyLinked>().is_some() => return LinkState::AlreadyLinked,
        Err(e) => return fail(e),
    };
    if cancel.load(Ordering::SeqCst) {
        return LinkState::Idle;
    }
    inner.set_link(LinkState::Code {
        user_code: pending.user_code.clone(),
        page: pending.page.clone(),
        page_with_code: pending.page_with_code.clone(),
        expires_in_seconds: pending.expires_in(Instant::now()).as_secs(),
    });
    let mut wait = pending.interval();
    loop {
        work::sleep_unless(wait.min(pending.expires_in(Instant::now())), cancel);
        if cancel.load(Ordering::SeqCst) {
            return LinkState::Idle;
        }
        match pending.poll_once(&http, &inner.token, Instant::now()) {
            Ok(PollOutcome::Waiting { next_in }) => wait = next_in,
            Ok(PollOutcome::Linked { label }) => return LinkState::Linked { label },
            Ok(PollOutcome::Refused) => return LinkState::Refused,
            Ok(PollOutcome::Expired) => return LinkState::Expired,
            Err(e) => return fail(e),
        }
    }
}

fn run(
    inner: &Inner,
    api: &HttpCoordinator,
    bucket: &Bucket,
    settings: &Settings,
    stop: &AtomicBool,
    budget_spent: &AtomicBool,
    daily_bytes: Option<u64>,
) -> Result<Summary, LoopError> {
    let sleeper = |d| work::sleep_unless(d, stop);
    let observer = |event: &Event| {
        if let Event::Downloaded { bytes, .. } = event {
            let today = usage::add(&inner.usage, *bytes);
            if daily_bytes.is_some_and(|cap| today >= cap) {
                budget_spent.store(true, Ordering::SeqCst);
                stop.store(true, Ordering::SeqCst);
            }
            lock(&inner.shared).status.today_bytes = today;
        }
        observe(&mut lock(&inner.shared).status, event);
        if let Some(line) = log_line(event) {
            inner.log(line);
        }
    };
    let hooks = Hooks {
        sleeper: &sleeper,
        jitter: &jitter,
        now: &Instant::now,
        engine: work::default_engine(),
        analysis_limit: work::ANALYSIS_LIMIT,
        observer: &observer,
        thread_start: Some(Arc::new(lower_priority)),
    };
    work::run_with(api, bucket, settings, stop, &hooks)
}

/// What an event changes on the screen.
fn observe(status: &mut Status, event: &Event) {
    match event {
        Event::Recovered { .. } | Event::ComputeBack => status.phase = Phase::Asking,
        Event::Claimed { tic, .. } => {
            status.tic = Some(*tic);
            status.phase = Phase::Downloading;
        }
        Event::NoStar { retry_in, ending } => {
            if !ending {
                status.phase = Phase::Waiting {
                    seconds: retry_in.as_secs(),
                };
            }
        }
        Event::Downloading { tic, .. } => {
            status.tic = Some(*tic);
            status.phase = Phase::Downloading;
        }
        Event::Downloaded { bytes, .. } => status.run_bytes += bytes,
        Event::Searching { tic, .. } => {
            status.tic = Some(*tic);
            status.phase = Phase::Searching;
        }
        Event::Analysed {
            wall_seconds,
            signals,
            ..
        } => {
            status.analysed += 1;
            status.signals += *signals as u64;
            status.last_seconds = Some(*wall_seconds);
            status.phase = Phase::Sending;
        }
        Event::Sent { .. } => {
            status.sent += 1;
            status.phase = Phase::Asking;
        }
        Event::GaveBack { .. } | Event::Dropped { .. } => status.phase = Phase::Asking,
        Event::Waiting { seconds, .. } => status.phase = Phase::Waiting { seconds: *seconds },
        Event::ComputeOff { .. } => status.phase = Phase::ComputeOff,
        Event::Stopping { .. } => status.phase = Phase::Stopping,
        Event::Note(_) => {}
    }
}

fn ended_of(result: &Result<Summary, LoopError>, budget_spent: bool) -> Ended {
    match result {
        Ok(_) if budget_spent => Ended::BudgetSpent,
        Ok(summary) => match summary.stopped {
            Stopped::Limit | Stopped::Interrupted => Ended::Stopped,
            Stopped::ComputeOff => Ended::ComputeOff,
            Stopped::NoWork => Ended::NoWork,
        },
        Err(LoopError::UpdateRequired(message)) => Ended::UpdateRequired {
            message: message.clone(),
        },
        Err(LoopError::Disconnected) => Ended::Disconnected,
        Err(LoopError::NotInTest) => Ended::NotInTest,
        Err(LoopError::Blocked) => Ended::Blocked,
        Err(LoopError::TooManyDevices(message)) => Ended::TooManyDevices {
            message: message.clone(),
        },
        Err(LoopError::Busy) => Ended::Busy,
        Err(LoopError::Other(error)) => Ended::Failed {
            message: format!("{error:#}"),
        },
    }
}

/// The line the phone's log shows for an event: the command line's own,
/// except where that names its keys and options.
fn log_line(event: &Event) -> Option<String> {
    match event {
        Event::Stopping {
            after_current: true,
        } => Some("stopping after the current star".to_string()),
        Event::NoStar { ending: true, .. } => Some("no star to search right now".to_string()),
        _ => event.line(),
    }
}

/// The last line of a run in the phone's log.
fn closing_line(result: &Result<Summary, LoopError>) -> String {
    let count = |n: u64, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    match result {
        Ok(summary) => {
            let waiting = match summary.waiting {
                0 => String::new(),
                1 => "; 1 waits for the next search".to_string(),
                n => format!("; {n} wait for the next search"),
            };
            format!(
                "this run: {} searched, {} sent{waiting}",
                count(summary.analysed, "star"),
                count(summary.sent, "result")
            )
        }
        Err(LoopError::Disconnected) => {
            "stopped: naturae.wiki no longer knows this phone".to_string()
        }
        Err(LoopError::Busy) => "stopped: the search is already running".to_string(),
        Err(LoopError::Other(error)) => format!("stopped: {error:#}"),
        Err(error) => format!("stopped: {error}"),
    }
}

/// A random number of seconds in `0..=max`.
fn jitter(max: u64) -> u64 {
    use std::hash::{BuildHasher, Hasher, RandomState};
    if max == 0 {
        return 0;
    }
    RandomState::new().build_hasher().finish() % (max + 1)
}

/// The lowest priority for an analysis thread: background QoS on iOS,
/// nice 19 on Android.
fn lower_priority() {
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    {
        const QOS_CLASS_BACKGROUND: u32 = 0x09;
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        }
        // SAFETY: changes only the calling thread's class; no preconditions.
        unsafe {
            pthread_set_qos_class_self_np(QOS_CLASS_BACKGROUND, 0);
        }
    }
    #[cfg(any(target_os = "android", target_os = "linux"))]
    {
        // SAFETY: gettid and setpriority on the calling thread have no preconditions.
        unsafe {
            let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
            libc::setpriority(libc::PRIO_PROCESS as _, tid, 19);
        }
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests;
