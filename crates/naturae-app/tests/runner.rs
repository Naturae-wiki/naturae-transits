//! The loop on its own thread, as the window runs it: a coordinator in
//! memory, pi Mensae from a bucket on `127.0.0.1`, the real engine. Nothing
//! reaches another host, and no token store is used at all.

#[path = "../../naturae-client/tests/support/http_stub.rs"]
mod http_stub;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use http_stub::{Reply, Stub};
use iced::futures::channel::mpsc::{TryRecvError, UnboundedReceiver};
use naturae_app::runner::{self, FromLoop, Parts};
use naturae_client::api::{ApiError, Coordinator};
use naturae_client::events::Event;
use naturae_client::fetch::{Bucket, Limits};
use naturae_client::mast::query_escape;
use naturae_client::work::{self, Engine, Pause, Settings};
use transit_core::Params;
use transit_protocol::{
    CampaignFile, ClaimRequest, ClaimResponse, LinkGranted, LinkRequest, LinkStart, MeResponse,
    ReceiptStatus, ReleaseReason, ResultReceipt, ResultSubmission, Role, Task, sector_prefix,
};
use uuid::Uuid;

const TIC: u64 = 261136679;
const NAME: &str = "tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";

fn fixture() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../transit-core/tests/fixtures/pimen_s0001_lc.fits"
    ))
    .unwrap()
}

fn key() -> String {
    format!("{}{NAME}", sector_prefix(TIC, 1).unwrap())
}

/// A bucket with pi Mensae in sector 1.
fn bucket() -> Stub {
    let listing = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult><Name>stpubdata</Name>\
         <IsTruncated>false</IsTruncated><Contents><Key>{}</Key><Size>1</Size></Contents>\
         </ListBucketResult>",
        key()
    );
    Stub::start(HashMap::from([
        (
            format!(
                "/?list-type=2&prefix={}",
                query_escape(&sector_prefix(TIC, 1).unwrap())
            ),
            Reply::ok(listing),
        ),
        (format!("/{}", key()), Reply::ok(fixture())),
    ]))
}

fn task() -> Task {
    let deadline = time::OffsetDateTime::now_utc() + time::Duration::hours(48);
    Task {
        id: Uuid::from_u128(0x5a1e),
        role: Role::Copy,
        campaign: "known-planets-test-1".into(),
        tic: TIC,
        sectors: vec![1],
        engine: transit_core::ALGORITHM.to_string(),
        params: serde_json::to_string(&Params::default()).unwrap(),
        deadline: time::OffsetDateTime::from_unix_timestamp(deadline.unix_timestamp()).unwrap(),
        experimental: true,
    }
}

/// A coordinator in memory: one task to give, then none; results taken.
#[derive(Default)]
struct Site {
    tasks: Mutex<Vec<Task>>,
    claims: Mutex<u32>,
    submits: Mutex<Vec<ResultSubmission>>,
}

/// The site, shared between runs.
struct Shared(Arc<Site>);

impl Coordinator for Shared {
    fn link_start(&self, _: &LinkRequest) -> Result<LinkStart, ApiError> {
        unimplemented!()
    }
    fn link_poll(&self, _: &str) -> Result<LinkGranted, ApiError> {
        unimplemented!()
    }
    fn claim(&self, _: &ClaimRequest) -> Result<ClaimResponse, ApiError> {
        *self.0.claims.lock().unwrap() += 1;
        Ok(ClaimResponse {
            task: self.0.tasks.lock().unwrap().pop(),
            retry_after: Some(900),
        })
    }
    fn submit(&self, _: Uuid, sub: &ResultSubmission) -> Result<ResultReceipt, ApiError> {
        self.0.submits.lock().unwrap().push(sub.clone());
        Ok(ResultReceipt {
            status: ReceiptStatus::Accepted,
        })
    }
    fn release(&self, _: Uuid, _: ReleaseReason) -> Result<(), ApiError> {
        Ok(())
    }
    fn me(&self) -> Result<MeResponse, ApiError> {
        unimplemented!()
    }
    fn unlink(&self) -> Result<(), ApiError> {
        unimplemented!()
    }
    fn upload_campaign(&self, _: &CampaignFile) -> Result<(), ApiError> {
        unimplemented!()
    }
    fn campaign_state(&self, _: &str, _: &str) -> Result<(), ApiError> {
        unimplemented!()
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("naturae-app-runner-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make(
    site: &Arc<Site>,
    bucket: &Stub,
    state: &TempDir,
    engine: Engine,
) -> impl FnOnce() -> Result<Parts, naturae_client::events::LoopError> + Send + 'static {
    let (site, base, dir) = (Arc::clone(site), bucket.base(), state.0.clone());
    move || {
        Ok(Parts {
            api: Box::new(Shared(site)),
            bucket: Bucket::local(&base),
            settings: Settings {
                jobs: 1,
                limits: Limits {
                    max_mbps: None,
                    ..Limits::default()
                },
                once: false,
                max_tasks: None,
                no_wait: false,
                pause: Pause::default(),
                state_dir: dir,
                owner: None,
            },
            engine,
            thread_start: None,
        })
    }
}

/// The next item of the loop, waiting for it; `None` once the loop is gone.
fn next(rx: &mut UnboundedReceiver<FromLoop>) -> Option<FromLoop> {
    loop {
        match rx.try_recv() {
            Ok(item) => return Some(item),
            Err(TryRecvError::Closed) => return None,
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// Reads the loop's items until it ends, calling `each` on every event;
/// gives the events and the end, if it came.
fn read(
    rx: &mut UnboundedReceiver<FromLoop>,
    mut each: impl FnMut(&Event),
) -> (Vec<Event>, Option<FromLoop>) {
    let mut events = Vec::new();
    while let Some(item) = next(rx) {
        match item {
            FromLoop::Event(event) => {
                each(&event);
                events.push(event);
            }
            ended @ FromLoop::Ended(_) => return (events, Some(ended)),
        }
    }
    (events, None)
}

fn kinds(events: &[Event]) -> Vec<&'static str> {
    events
        .iter()
        .map(|e| match e {
            Event::Recovered { .. } => "recovered",
            Event::Claimed { .. } => "claimed",
            Event::Downloading { .. } => "downloading",
            Event::Downloaded { .. } => "downloaded",
            Event::Searching { .. } => "searching",
            Event::Analysed { .. } => "analysed",
            Event::Sent { .. } => "sent",
            Event::NoStar { .. } => "no_star",
            Event::Stopping { .. } => "stopping",
            _ => "other",
        })
        .collect()
}

/// Pause in the middle of a star, resume: the second run picks the star up
/// from the state folder. One claim gives it, one result is sent, the
/// light curve is downloaded once.
#[test]
fn pause_then_resume_runs_twice_and_keeps_the_work() {
    let site = Arc::new(Site::default());
    site.tasks.lock().unwrap().push(task());
    let stub = bucket();
    let state = TempDir::new("pause");

    let (control, mut rx) = runner::spawn_loop(make(&site, &stub, &state, work::default_engine()));
    let (first, end) = read(&mut rx, |event| {
        if let Event::Downloaded { .. } = event {
            control.stop();
        }
    });
    assert!(
        matches!(end, Some(FromLoop::Ended(Ok(_)))),
        "{end:?} after {:?}",
        kinds(&first)
    );
    assert!(control.is_done() || control.quit(Duration::from_secs(5)));
    assert!(kinds(&first).contains(&"downloaded"), "{:?}", kinds(&first));

    // Resume: a new run on the same folder.
    let (control, mut rx) = runner::spawn_loop(make(&site, &stub, &state, work::default_engine()));
    let (second, end) = read(&mut rx, |event| {
        if let Event::NoStar { .. } = event {
            control.stop();
        }
    });
    assert!(matches!(end, Some(FromLoop::Ended(Ok(_)))), "{end:?}");
    let second_kinds = kinds(&second);
    assert!(
        matches!(second.first(), Some(Event::Recovered { held: 1, .. })),
        "{second_kinds:?}"
    );
    assert!(second_kinds.contains(&"sent"), "{second_kinds:?}");
    assert!(!second_kinds.contains(&"downloaded"), "{second_kinds:?}");

    let submits = site.submits.lock().unwrap();
    assert_eq!(submits.len(), 1);
    // The first claim gave the star; the second run asked once more.
    assert_eq!(*site.claims.lock().unwrap(), 2);
    let gets = stub
        .seen()
        .iter()
        .filter(|l| **l == format!("GET /{}", key()))
        .count();
    assert_eq!(gets, 1, "{:?}", stub.seen());
}

/// Every file under `dir`, by its path from there.
fn files(dir: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, from: &std::path::Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, from, out);
            } else {
                let name = path.strip_prefix(from).unwrap().display().to_string();
                out.push(name.replace(std::path::MAIN_SEPARATOR, "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Quit, by whatever way out (the window, the icon's menu, a signal,
/// macOS terminating the app: all of them run `Shutdown`), does to a star
/// under analysis exactly what Pause does: the same events, the same
/// files left in the state folder, nothing given back; and the next start
/// finds the same thing to pick up and sends it, without a second
/// download.
#[test]
fn quit_leaves_the_star_in_hand_as_pause_does() {
    let stopped_by = |tag: &str, quit: bool| {
        let site = Arc::new(Site::default());
        site.tasks.lock().unwrap().push(task());
        let stub = bucket();
        let state = TempDir::new(tag);
        // An analysis long enough for the stop to come in the middle.
        let engine = || -> Engine {
            let search = work::default_engine();
            Arc::new(move |files: &[&[u8]]| {
                std::thread::sleep(Duration::from_millis(400));
                search(files)
            })
        };
        let (control, mut rx) = runner::spawn_loop(make(&site, &stub, &state, engine()));
        let shutdown = runner::Shutdown::new(runner::Writes::default());
        shutdown.watch(Some(control.clone()));
        let (first, end) = read(&mut rx, |event| {
            if let Event::Searching { .. } = event {
                if quit {
                    // Asks the loop to stop and waits for it a moment,
                    // as every way out. A search longer than the wait is
                    // ended by the end of the program; here there is no
                    // such end, and it is let finish as after a pause.
                    let stopped = shutdown.run();
                    assert!(stopped.written, "{stopped:?}");
                    assert_eq!(stopped.loop_ended, control.is_done());
                } else {
                    control.stop();
                }
            }
        });
        assert!(matches!(end, Some(FromLoop::Ended(Ok(_)))), "{end:?}");
        assert!(control.is_done() || control.quit(Duration::from_secs(30)));
        let left = files(&state.0);

        // The next start, on the same folder.
        let (control, mut rx) = runner::spawn_loop(make(&site, &stub, &state, engine()));
        let (second, end) = read(&mut rx, |event| {
            if let Event::NoStar { .. } = event {
                control.stop();
            }
        });
        assert!(matches!(end, Some(FromLoop::Ended(Ok(_)))), "{end:?}");
        let found = format!("{:?}", second.first());
        let gave_back = first
            .iter()
            .chain(&second)
            .any(|e| matches!(e, Event::GaveBack { .. } | Event::Dropped { .. }));
        let downloads = stub
            .seen()
            .iter()
            .filter(|l| **l == format!("GET /{}", key()))
            .count();
        let sent = site.submits.lock().unwrap().len();
        let first: Vec<String> = kinds(&first).iter().map(|k| k.to_string()).collect();
        (first, left, found, gave_back, downloads, sent)
    };
    let paused = stopped_by("as-pause", false);
    let quit = stopped_by("as-quit", true);
    assert_eq!(quit, paused);
    let (first, left, found, gave_back, downloads, sent) = quit;
    // The stop was seen during the analysis, which was let finish.
    assert!(
        first.ends_with(&[
            "searching".into(),
            "stopping".into(),
            "analysed".into(),
            "stopping".into()
        ]) || first.ends_with(&["searching".into(), "stopping".into(), "analysed".into()]),
        "{first:?}"
    );
    assert!(left.iter().any(|f| f.starts_with("results/")), "{left:?}");
    assert!(found.contains("Recovered"), "{found}");
    assert!(!gave_back);
    assert_eq!((downloads, sent), (1, 1));
}

/// Quitting during a long analysis waits at most the time given, then
/// leaves the analysis to the end of the process.
#[test]
fn quit_waits_at_most_two_seconds() {
    let site = Arc::new(Site::default());
    site.tasks.lock().unwrap().push(task());
    let stub = bucket();
    let state = TempDir::new("quit");
    let slow: Engine = Arc::new(|_files: &[&[u8]]| {
        std::thread::sleep(Duration::from_secs(8));
        Err("never finished".to_string())
    });
    let (control, mut rx) = runner::spawn_loop(make(&site, &stub, &state, slow));
    let mut searching = false;
    while let Some(item) = next(&mut rx) {
        if let FromLoop::Event(Event::Searching { .. }) = item {
            searching = true;
            break;
        }
    }
    assert!(searching);
    let started = Instant::now();
    let ended = control.quit(Duration::from_secs(2));
    let waited = started.elapsed();
    assert!(!ended, "the analysis takes 8 s");
    assert!(waited >= Duration::from_secs(2), "{waited:?}");
    assert!(waited < Duration::from_millis(2500), "{waited:?}");
    // The loop saw the stop and said it would end after this star.
    // What is already there, without waiting for the end.
    let mut rest = Vec::new();
    while let Ok(FromLoop::Event(event)) = rx.try_recv() {
        rest.push(event);
    }
    assert!(
        rest.contains(&Event::Stopping {
            after_current: true
        }),
        "{:?}",
        kinds(&rest)
    );
}

/// Quitting with nothing in hand ends at once.
#[test]
fn quit_while_waiting_is_quick() {
    let site = Arc::new(Site::default());
    let stub = bucket();
    let state = TempDir::new("idle");
    let (control, mut rx) = runner::spawn_loop(make(&site, &stub, &state, work::default_engine()));
    while let Some(item) = next(&mut rx) {
        if let FromLoop::Event(Event::NoStar { .. }) = item {
            break;
        }
    }
    let started = Instant::now();
    assert!(control.quit(Duration::from_secs(2)));
    assert!(started.elapsed() < Duration::from_secs(1));
}

/// A run whose parts cannot be made ends with that error, as its only item.
#[test]
fn a_failed_start_is_the_end() {
    let (_control, mut rx) = runner::spawn_loop(|| {
        Err(naturae_client::events::LoopError::Other(anyhow::anyhow!(
            "no such server"
        )))
    });
    let (events, end) = read(&mut rx, |_| {});
    assert!(events.is_empty());
    match end {
        Some(FromLoop::Ended(Err(error))) => assert_eq!(error.to_string(), "no such server"),
        other => panic!("{other:?}"),
    }
}

/// The pool runs no more than its number at once, runs everything it was
/// given, and a piece of work that panics ends as `None` without stopping
/// the rest.
#[test]
fn the_pool_is_bounded_and_outlives_a_panic() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use naturae_app::runner::Pool;
    static POOL: Pool = Pool::new(3);
    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    static MOST: AtomicUsize = AtomicUsize::new(0);
    let asked: Vec<_> = (0..24usize)
        .map(|n| {
            POOL.run(move || {
                let now = RUNNING.fetch_add(1, Ordering::SeqCst) + 1;
                MOST.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(5));
                RUNNING.fetch_sub(1, Ordering::SeqCst);
                assert!(n % 5 != 0, "a helper that panics (expected in this test)");
                n
            })
        })
        .collect();
    let answers: Vec<Option<usize>> = asked
        .into_iter()
        .map(iced::futures::executor::block_on)
        .collect();
    for (n, answer) in answers.iter().enumerate() {
        assert_eq!(*answer, (n % 5 != 0).then_some(n), "piece {n}");
    }
    let most = MOST.load(Ordering::SeqCst);
    assert!((1..=3).contains(&most), "{most} at once");
    // And it works again after its threads ended.
    assert_eq!(iced::futures::executor::block_on(POOL.run(|| 7)), Some(7));
}

/// Work that reads what the site sent, on a thread of its own: a panic
/// there is an answer (`None`), not a wait without end.
#[test]
fn guarded_work_that_panics_answers_none() {
    use naturae_app::runner::guarded;
    assert_eq!(iced::futures::executor::block_on(guarded(|| 3)), Some(3));
    let panicked = iced::futures::executor::block_on(guarded(|| -> u8 {
        panic!("a helper that panics (expected in this test)")
    }));
    assert_eq!(panicked, None);
}
