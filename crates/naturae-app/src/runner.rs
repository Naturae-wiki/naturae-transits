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

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use iced::futures::channel::oneshot;
use naturae_client::api::{ApiError, Coordinator, HttpCoordinator};
use naturae_client::events::{Event, LoopError};
use naturae_client::fetch::{Bucket, Limits};
use naturae_client::token::{Slot, TokenStore};
use naturae_client::work::{self, Engine, Hooks, Pause, Settings, Summary};
use transit_protocol::MeResponse;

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

/// Stars searched at once by default (D13): one.
pub const DEFAULT_JOBS: usize = 1;

impl Setup {
    /// Reads this computer's volunteer token. Slow on some systems (the
    /// keychain may ask the person), so not on the window's thread.
    pub fn load_token(&self) -> Result<Option<String>, String> {
        self.store
            .load(Slot::Volunteer)
            .map_err(|e| format!("{e:#}"))
    }

    /// The parts of one run, for `token`.
    pub fn parts(&self, token: String) -> Result<Parts, LoopError> {
        let api = HttpCoordinator::new(&self.server, Some(token)).map_err(LoopError::Other)?;
        let settings = Settings {
            jobs: DEFAULT_JOBS,
            limits: Limits::default(),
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
            thread_start: None,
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
pub struct Control {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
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
    (Control { stop, thread }, rx)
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
    token: String,
) -> impl Future<Output = Result<MeResponse, MeFailure>> + Send + 'static {
    blocking(move || {
        let api = HttpCoordinator::new(&server, Some(token)).map_err(|_| MeFailure::Refused)?;
        api.me().map_err(|e| match e {
            ApiError::Network(_) => MeFailure::Offline,
            _ => MeFailure::Refused,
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
