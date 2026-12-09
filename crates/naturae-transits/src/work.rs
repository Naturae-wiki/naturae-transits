//! The `work` loop: takes stars from the coordinator, downloads their light
//! curves, runs the engine and sends the report back.
//!
//! What survives a crash, and where (all under the state directory, which
//! holds no token):
//!
//! * `state.json`: the assignments this computer holds and how far each got
//!   ([`Stage`]). Written whole to a fresh temporary file and renamed.
//! * `results/<assignment>.json`: a finished [`ResultSubmission`], written
//!   the same way *before* the stage moves to `Analysed`. A result file is
//!   the truth: it is sent whatever the state says, and an entry with a
//!   result file is never analysed again.
//! * `cache/<assignment>/`: the downloaded light curves of a task that is
//!   not yet analysed. Resuming re-reads them and checks their SHA-256 against
//!   the digests the state recorded; a file that differs is downloaded again.
//!
//! An entry leaves the state *before* its result file is deleted, so a crash
//! between the two leaves a file that the server answers `duplicate` or
//! `gone`, never work that is lost or an entry that is forgotten.
//!
//! Local files are never followed through links (`fetch::open_regular`), the
//! state directory is private (mode 0700 on Unix) and locked while a loop
//! runs. Nothing from the server becomes a path: directory names are
//! assignment ids this program parsed, file names are light-curve keys it
//! validated for the task's own TIC and sector.
//!
//! What goes to the coordinator is only what the protocol defines: the report,
//! its digest, the file digests, the client info; a release carries a fixed
//! reason code. Local paths and error texts are printed on the volunteer's
//! screen and nowhere else.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use transit_core::Params;
use transit_core::analyze::analyze;
use transit_protocol::{
    ClaimRequest, ErrorCode, FileDigest, Refusal, ReleaseReason, ResultSubmission, Task, TaskSpec,
    check_submission, parse_envelope, sha256_hex, valid_light_curve_key,
};
use uuid::Uuid;

use crate::api::{ApiError, Coordinator, UpdateRequired, client_info, plain, user_error};
use crate::fetch::{self, Bucket, Limits};

/// Version of `state.json`.
pub const STATE_VERSION: u32 = 1;
/// Most assignments held at once (and most `--jobs`).
const MAX_JOBS: usize = 16;
/// Most entries a state file may hold; more means the file is not ours.
const MAX_ENTRIES: usize = 64;
/// No new claims while this many finished results wait to be sent.
const MAX_PENDING_RESULTS: usize = 16;
/// Largest `state.json` read.
const MAX_STATE_BYTES: u64 = 4 << 20;
/// Largest result file read (the report is at most 1 MiB, JSON-escaped).
const MAX_RESULT_BYTES: u64 = 4 << 20;
/// Most `.conflict` and `.refused` files kept; the oldest go first.
const MAX_KEPT: usize = 32;
/// Back-off after a failure: first wait and cap, in seconds.
const BACKOFF_START: u64 = 30;
const BACKOFF_CAP: u64 = 3600;
/// Bounds of a wait the server asks for, in seconds.
const RETRY_MIN: u64 = 30;
const RETRY_MAX: u64 = 6 * 3600;
/// Wait when the server says nothing to do and gives no time.
const IDLE_DEFAULT: u64 = 900;
/// Shortest wait of a back-off, whatever the jitter says: the loop never spins.
const MIN_WAIT: u64 = 5;
/// A new task's deadline may be at most this far ahead (campaigns allow
/// 336 hours) and at most a day behind (clocks differ).
const MAX_DEADLINE_AHEAD: i64 = 15 * 24 * 3600;
const MAX_DEADLINE_BEHIND: i64 = 24 * 3600;
/// Downloads tried for one task before it is given back as a bad file.
const DOWNLOAD_ATTEMPTS: u32 = 2;

/// How far a held assignment got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Claimed, nothing downloaded yet (or it must be downloaded again).
    Claimed,
    /// The light curves are in `cache/<assignment>/`; `files` and `missing` say which.
    Downloaded,
    /// `results/<assignment>.json` is written and waits to be sent.
    Analysed,
}

/// One assignment this computer holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub task: Task,
    pub stage: Stage,
    #[serde(default)]
    pub files: Vec<FileDigest>,
    #[serde(default)]
    pub missing: Vec<u16>,
}

/// `state.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub entries: Vec<Entry>,
}

impl State {
    fn empty() -> Self {
        Self {
            version: STATE_VERSION,
            entries: Vec::new(),
        }
    }
}

/// What the volunteer asked for.
#[derive(Debug, Clone)]
pub struct Settings {
    pub jobs: usize,
    pub limits: Limits,
    pub once: bool,
    pub max_tasks: Option<u64>,
    /// The directory holding `state.json`, `cache/`, `results/` and `lock`.
    pub state_dir: PathBuf,
}

/// Most `--jobs` a machine with `cores` cores may run: half of them, and
/// at least one.
pub fn max_jobs(cores: usize) -> usize {
    (cores / 2).clamp(1, MAX_JOBS)
}

impl Settings {
    /// Refuses settings that would load the machine too much or mean nothing.
    pub fn check(&self) -> Result<()> {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        check_jobs(self.jobs, cores)?;
        if self.max_tasks == Some(0) {
            bail!("--max-tasks must be at least 1");
        }
        self.limits.check()
    }

    /// The tasks to send before stopping, if the volunteer limited them.
    fn limit(&self) -> Option<u64> {
        match (self.once, self.max_tasks) {
            (true, Some(n)) => Some(n.min(1)),
            (true, None) => Some(1),
            (false, n) => n,
        }
    }
}

/// `jobs` is at least 1 and at most half of `cores` (and at most 16).
pub fn check_jobs(jobs: usize, cores: usize) -> Result<()> {
    let most = max_jobs(cores);
    if jobs == 0 {
        bail!("--jobs must be at least 1");
    }
    if jobs > most {
        bail!(
            "--jobs {jobs} is too many: this computer has {cores} cores and the program uses \
             at most half of them (up to {MAX_JOBS}), here {most}, so that your computer \
             stays usable"
        );
    }
    Ok(())
}

/// The default state directory: `work` for a volunteer, `verify` for a
/// verifier, under the user's data directory.
pub fn default_state_dir(verifier: bool) -> Result<PathBuf> {
    let dirs = directories::ProjectDirs::from("wiki", "Naturae", "naturae-transits")
        .ok_or_else(|| anyhow!("could not find a data directory; use --state-dir <dir>"))?;
    Ok(dirs
        .data_dir()
        .join(if verifier { "verify" } else { "work" }))
}

/// Why the loop ended without an error.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// `--once` or `--max-tasks` reached.
    #[default]
    Limit,
    /// Ctrl-C (or a termination signal).
    Interrupted,
    /// The site answered 404 to a claim: computing is switched off there.
    ComputeOff,
}

/// What a run did.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Summary {
    /// Results the server took (`accepted` or `duplicate`).
    pub sent: u64,
    /// Results dropped because the server no longer wanted them, or refused them.
    pub dropped: u64,
    /// Assignments given back.
    pub released: u64,
    /// Signals in the results sent.
    pub signals: u64,
    pub stopped: Stopped,
}

// ---------------------------------------------------------------------------
// Task acceptance

/// Why a task is not run.
enum Refused {
    /// Another engine than this build's: the program must be updated.
    Engine(String),
    Other(String),
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The rules a task must satisfy before anything is done for it. `fresh` is
/// a task just received: its deadline must be near. A task read from the
/// state file may be long past its deadline (the work is still taken, D10).
fn check_task(task: &Task, fresh: bool) -> Result<(), Refused> {
    task.validate()
        .map_err(|e| Refused::Other(format!("not a valid task: {e}")))?;
    if task.engine != transit_core::ALGORITHM {
        return Err(Refused::Engine(plain(&task.engine)));
    }
    let own = serde_json::to_string(&Params::default()).unwrap_or_default();
    if task.params != own {
        return Err(Refused::Other(
            "its parameters are not this program's own".into(),
        ));
    }
    let deadline = task.deadline.unix_timestamp();
    let now = unix_now();
    if deadline > now.saturating_add(MAX_DEADLINE_AHEAD)
        || (fresh && deadline < now.saturating_sub(MAX_DEADLINE_BEHIND))
    {
        return Err(Refused::Other("its deadline is not plausible".into()));
    }
    Ok(())
}

/// A task is run only if it is valid, for this build's engine, with this
/// build's own default parameters (byte for byte, decision D5) and a
/// plausible deadline.
#[cfg_attr(not(test), allow(dead_code))]
pub fn accept_task(task: &Task) -> Result<(), String> {
    check_task(task, true).map_err(|r| match r {
        Refused::Engine(engine) => {
            format!(
                "it needs engine {engine}, this program has {}",
                transit_core::ALGORITHM
            )
        }
        Refused::Other(why) => why,
    })
}

// ---------------------------------------------------------------------------
// Local files

fn say(line: &str) {
    eprintln!("{line}");
}

/// Writes `bytes` as `dir/name` through a fresh temporary file (never
/// through a link, private on Unix), flushed and renamed over the target.
fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let temp = dir.join(format!(".{name}.{}.tmp", fetch::part_token()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let written = (|| -> Result<()> {
        let mut file = options
            .open(&temp)
            .with_context(|| format!("creating {}", temp.display()))?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .with_context(|| format!("writing {}", temp.display()))?;
        std::fs::rename(&temp, dir.join(name))
            .with_context(|| format!("writing {}", dir.join(name).display()))
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
        return written;
    }
    // Make the rename durable where the platform allows it.
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Creates `path` (private on Unix) and refuses a link in its place.
fn private_dir(path: &Path) -> Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(path)
        .with_context(|| format!("creating {}", path.display()))?;
    fetch::real_dir(path)
}

/// The files of one state directory.
struct Dirs {
    root: PathBuf,
    cache: PathBuf,
    results: PathBuf,
}

impl Dirs {
    fn prepare(root: &Path) -> Result<Self> {
        private_dir(root)?;
        let dirs = Self {
            root: root.to_path_buf(),
            cache: root.join("cache"),
            results: root.join("results"),
        };
        private_dir(&dirs.cache)?;
        private_dir(&dirs.results)?;
        Ok(dirs)
    }

    fn state(&self) -> PathBuf {
        self.root.join("state.json")
    }

    fn result(&self, id: Uuid) -> PathBuf {
        self.results.join(format!("{id}.json"))
    }

    fn cache_of(&self, id: Uuid) -> PathBuf {
        self.cache.join(id.to_string())
    }
}

/// The exclusive lock of a state directory, released when dropped (or when
/// the process dies).
pub struct Lock(#[allow(dead_code)] File);

impl Lock {
    pub fn acquire(root: &Path) -> Result<Self> {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let path = root.join("lock");
        let file = options
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(std::fs::TryLockError::WouldBlock) => {
                bail!("another `naturae-transits work` is running with this state directory")
            }
            Err(std::fs::TryLockError::Error(e)) => {
                Err(e).with_context(|| format!("locking {}", path.display()))
            }
        }
    }
}

/// Removes leftovers of an interrupted atomic write (`.<name>.<hex>.tmp`) in `dir`.
fn remove_temps(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let ours = name.starts_with('.')
            && name.ends_with(".tmp")
            && entry.file_type().is_ok_and(|t| t.is_file());
        if ours {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Renames `path` to `path` + `.suffix` (replacing an older one) and keeps
/// at most [`MAX_KEPT`] such files in the directory.
fn keep_aside(path: &Path, suffix: &str) {
    let mut kept = path.as_os_str().to_os_string();
    kept.push(".");
    kept.push(suffix);
    let _ = std::fs::rename(path, PathBuf::from(kept));
    let Some(dir) = path.parent() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut aside: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            (name.ends_with(".conflict") || name.ends_with(".refused"))
                && e.file_type().is_ok_and(|t| t.is_file())
        })
        .map(|e| {
            let at = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH);
            (at, e.path())
        })
        .collect();
    aside.sort();
    while aside.len() > MAX_KEPT {
        let (_, old) = aside.remove(0);
        let _ = std::fs::remove_file(old);
    }
}

/// Removes a directory of ours, never following a link.
fn remove_dir(path: &Path) {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir()) {
        let _ = std::fs::remove_dir_all(path);
    } else if std::fs::symlink_metadata(path).is_ok() {
        let _ = std::fs::remove_file(path);
    }
}

// ---------------------------------------------------------------------------
// Entries

fn lower_hex_64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether what a `Downloaded` entry records fits its task: every file is
/// the light curve of the task's own star and sector, and files and missing
/// sectors together are exactly the task's sectors.
fn downloaded_consistent(e: &Entry) -> bool {
    let t = &e.task;
    let ascending = |v: &[u16]| v.windows(2).all(|w| w[0] < w[1]);
    let file_sectors: Vec<u16> = e.files.iter().map(|f| f.sector).collect();
    let files_ok = e.files.iter().all(|f| {
        valid_light_curve_key(&f.key, t.tic, f.sector)
            && lower_hex_64(&f.sha256)
            && f.bytes > 0
            && t.sectors.contains(&f.sector)
    });
    let mut union = file_sectors.clone();
    union.extend_from_slice(&e.missing);
    union.sort_unstable();
    !e.files.is_empty()
        && files_ok
        && ascending(&file_sectors)
        && ascending(&e.missing)
        && union == t.sectors
}

/// One downloaded light curve, in memory.
struct Loaded {
    digest: FileDigest,
    data: Vec<u8>,
}

/// Why an analysis produced nothing to send.
enum Failure {
    /// The engine refused the files.
    Engine(String),
    /// The submission failed the protocol's own check: a bug in this program.
    Check(&'static str, Box<ResultSubmission>),
}

/// The submission and its number of signals, or why there is none.
type Analysed = Result<(ResultSubmission, usize), Failure>;

/// Runs the engine on `loaded` and builds the submission, checked against
/// the task the way the server will check it.
fn analyse(task: &Task, missing: &[u16], loaded: &[Loaded]) -> Analysed {
    let slices: Vec<&[u8]> = loaded.iter().map(|l| l.data.as_slice()).collect();
    let started = Instant::now();
    let report =
        analyze(&slices, &Params::default()).map_err(|e| Failure::Engine(e.to_string()))?;
    let json = report.canonical_json();
    let sub = ResultSubmission {
        client: client_info(),
        report_sha256: sha256_hex(json.as_bytes()),
        report: json,
        missing_sectors: missing.to_vec(),
        files: loaded.iter().map(|l| l.digest.clone()).collect(),
        wall_seconds: started.elapsed().as_secs_f64(),
    };
    match self_check(task, &sub) {
        Ok(signals) => Ok((sub, signals)),
        Err(refusal) => Err(Failure::Check(refusal.code(), Box::new(sub))),
    }
}

/// The server's check of a submission, run here. The number of signals of
/// the report if it passes.
fn self_check(task: &Task, sub: &ResultSubmission) -> Result<usize, Refusal> {
    let spec = TaskSpec {
        tic: task.tic,
        sectors: &task.sectors,
        engine: &task.engine,
        params: &task.params,
    };
    check_submission(&spec, sub).map(|env| env.signals())
}

// ---------------------------------------------------------------------------
// Answers of the coordinator

/// What an error answer means for the loop.
enum Class {
    /// Stop and tell the volunteer (`user_error`).
    Stop,
    /// 404 or 410: the assignment (or, for a claim, the feature) is gone.
    Gone,
    /// 409 already submitted.
    Conflict,
    /// 413: too large.
    TooLarge,
    /// 422: the server refused the result; the reason it gave.
    Refused(String),
    /// Try again later; the server's `Retry-After`, if any.
    Retry(Option<u32>),
}

fn classify(error: &ApiError) -> Class {
    let ApiError::Http {
        status,
        body,
        retry_after,
    } = error
    else {
        return Class::Retry(None);
    };
    match (*status, body.error) {
        (401 | 403 | 426, _)
        | (409, ErrorCode::EngineMismatch | ErrorCode::TooManyDevices)
        | (400, ErrorCode::InvalidRequest) => Class::Stop,
        (404 | 410, _) => Class::Gone,
        (409, ErrorCode::AlreadySubmitted) => Class::Conflict,
        (413, _) => Class::TooLarge,
        (422, ErrorCode::InvalidResult) => Class::Refused(
            body.reason
                .as_deref()
                .map_or_else(|| "no reason given".into(), plain),
        ),
        _ => Class::Retry(*retry_after),
    }
}

// ---------------------------------------------------------------------------
// The loop

/// Seconds to wait after `failures` consecutive failures, before jitter.
fn backoff_seconds(failures: u32) -> u64 {
    let shift = failures.saturating_sub(1).min(20);
    BACKOFF_START.saturating_mul(1 << shift).min(BACKOFF_CAP)
}

/// A random number in `0..=max` (std only).
fn random_upto(max: u64) -> u64 {
    use std::hash::{BuildHasher, Hasher, RandomState};
    if max == 0 {
        return 0;
    }
    RandomState::new().build_hasher().finish() % (max + 1)
}

fn minutes(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{:.1} hours", seconds as f64 / 3600.0)
    } else if seconds >= 90 {
        format!("{} minutes", seconds.div_ceil(60))
    } else {
        format!("{seconds} seconds")
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Runs the loop until a limit is reached, the volunteer interrupts it, the
/// site switches computing off, or something that needs the volunteer
/// happens (an error). `sleeper` pauses between turns; it should return
/// early when `stop` is set.
pub fn run(
    api: &dyn Coordinator,
    bucket: &Bucket,
    s: &Settings,
    stop: &AtomicBool,
    sleeper: &dyn Fn(Duration),
) -> Result<Summary> {
    run_with(api, bucket, s, stop, sleeper, &random_upto)
}

/// [`run`] with the jitter of the back-off chosen by the caller: `jitter(d)`
/// is a number of seconds in `0..=d`.
pub fn run_with(
    api: &dyn Coordinator,
    bucket: &Bucket,
    s: &Settings,
    stop: &AtomicBool,
    sleeper: &dyn Fn(Duration),
    jitter: &dyn Fn(u64) -> u64,
) -> Result<Summary> {
    s.check()?;
    let dirs = Dirs::prepare(&s.state_dir)?;
    let _lock = Lock::acquire(&dirs.root)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(s.jobs)
        .build()
        .context("starting the analysis threads")?;
    let mut worker = Worker {
        api,
        bucket,
        s,
        stop,
        sleeper,
        jitter,
        dirs,
        pool,
        state: State::empty(),
        held: HashMap::new(),
        summary: Summary::default(),
    };
    worker.recover()?;
    let outcome = worker.turns();
    // Whatever happened, the state on disk is the state in memory.
    let saved = worker.save();
    match outcome {
        Err(e) => Err(e),
        Ok(()) => saved.map(|()| worker.summary.clone()),
    }
}

/// What one turn found out, to decide how long to wait.
#[derive(Default)]
struct Turn {
    /// Something was sent, claimed, downloaded, analysed or given back.
    progress: bool,
    /// A star was downloaded, analysed or given back this turn: there is
    /// something to send, so the next turn comes at once.
    worked: bool,
    /// Something failed in a way that calls for a back-off.
    failed: bool,
    /// The longest `Retry-After` an error carried.
    retry_after: Option<u32>,
    /// The server said there is nothing to do, and when to ask again.
    idle: Option<u64>,
}

impl Turn {
    fn worked(&mut self) {
        self.progress = true;
        self.worked = true;
    }

    fn fail(&mut self, retry_after: Option<u32>) {
        self.failed = true;
        self.retry_after = self.retry_after.max(retry_after);
    }
}

struct Worker<'a> {
    api: &'a dyn Coordinator,
    bucket: &'a Bucket,
    s: &'a Settings,
    stop: &'a AtomicBool,
    sleeper: &'a dyn Fn(Duration),
    jitter: &'a dyn Fn(u64) -> u64,
    dirs: Dirs,
    pool: rayon::ThreadPool,
    state: State,
    /// Downloaded bytes of this run, so the analysis uses the very bytes
    /// that were checked and hashed.
    held: HashMap<Uuid, Vec<Loaded>>,
    summary: Summary,
}

impl Worker<'_> {
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn save(&self) -> Result<()> {
        let json = serde_json::to_vec(&self.state).context("encoding the state")?;
        write_atomic(&self.dirs.root, "state.json", &json)
    }

    fn live(&self) -> usize {
        self.state
            .entries
            .iter()
            .filter(|e| e.stage != Stage::Analysed)
            .count()
    }

    fn entry_index(&self, id: Uuid) -> Option<usize> {
        self.state.entries.iter().position(|e| e.task.id == id)
    }

    fn limit_reached(&self) -> bool {
        self.s
            .limit()
            .is_some_and(|limit| self.summary.sent >= limit)
    }

    // -- start ------------------------------------------------------------

    /// Reads the state and makes it agree with the files: a result file
    /// means `Analysed`; `Analysed` without one means do it again; a task
    /// that fails the rules is given back; a cache nobody needs goes.
    fn recover(&mut self) -> Result<()> {
        remove_temps(&self.dirs.root);
        remove_temps(&self.dirs.results);
        let loaded = self.load_state()?;
        let mut seen = HashSet::new();
        let mut kept = Vec::new();
        for mut entry in loaded.entries {
            let id = entry.task.id;
            if !seen.insert(id) {
                continue;
            }
            if let Err(why) = check_task(&entry.task, false) {
                let why = match why {
                    Refused::Engine(e) => format!("it needs engine {e}"),
                    Refused::Other(w) => w,
                };
                say(&format!(
                    "dropping a saved task for TIC {}: {why}",
                    entry.task.tic
                ));
                // Best effort: a server that cannot be reached will take it back at its deadline.
                let _ = self.give_back(id, ReleaseReason::RefusedTask);
                continue;
            }
            if entry.stage != Stage::Claimed
                && entry.stage != Stage::Analysed
                && !downloaded_consistent(&entry)
            {
                entry.stage = Stage::Claimed;
            }
            if entry.stage == Stage::Claimed {
                entry.files.clear();
                entry.missing.clear();
            }
            let has_result = std::fs::symlink_metadata(self.dirs.result(id))
                .is_ok_and(|m| m.file_type().is_file());
            if has_result {
                entry.stage = Stage::Analysed;
            } else if entry.stage == Stage::Analysed {
                entry.stage = Stage::Claimed;
                entry.files.clear();
                entry.missing.clear();
            }
            kept.push(entry);
        }
        self.state.entries = kept;
        self.save()?;
        self.remove_orphan_caches();
        Ok(())
    }

    fn load_state(&self) -> Result<State> {
        let path = self.dirs.state();
        if std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Ok(State::empty());
        }
        let bytes = fetch::read_regular_file(&path, MAX_STATE_BYTES)
            .context("the state file cannot be used")?;
        match serde_json::from_slice::<State>(&bytes) {
            Ok(state) if state.version == STATE_VERSION && state.entries.len() <= MAX_ENTRIES => {
                Ok(state)
            }
            Ok(state) if state.version != STATE_VERSION => bail!(
                "{} is from another version of this program (state version {}); \
                 not touching it",
                path.display(),
                state.version
            ),
            _ => {
                say(&format!(
                    "the state file {} is damaged; keeping it as state.json.corrupt and \
                     starting again (results waiting to be sent are not affected)",
                    path.display()
                ));
                keep_aside_state(&path);
                Ok(State::empty())
            }
        }
    }

    fn remove_orphan_caches(&self) {
        let wanted: HashSet<String> = self
            .state
            .entries
            .iter()
            .filter(|e| e.stage != Stage::Analysed)
            .map(|e| e.task.id.to_string())
            .collect();
        let Ok(entries) = std::fs::read_dir(&self.dirs.cache) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !wanted.contains(&name) {
                remove_dir(&entry.path());
            }
        }
    }

    // -- turns ------------------------------------------------------------

    fn turns(&mut self) -> Result<()> {
        let mut failures = 0u32;
        loop {
            if self.stopping() {
                self.summary.stopped = Stopped::Interrupted;
                return Ok(());
            }
            let mut turn = Turn::default();
            self.send_ready(&mut turn)?;
            if self.limit_reached() {
                self.summary.stopped = Stopped::Limit;
                return Ok(());
            }
            if self.stopping() {
                continue;
            }
            if !turn.failed && self.claim_more(&mut turn)? == Claimed::Off {
                self.summary.stopped = Stopped::ComputeOff;
                return Ok(());
            }
            if !self.stopping() {
                self.work(&mut turn)?;
            }
            if self.stopping() {
                continue;
            }
            // Wait, if there is a reason to.
            let wait = if turn.failed {
                failures = failures.saturating_add(1);
                let base = (self.jitter)(backoff_seconds(failures)).max(MIN_WAIT);
                let asked = u64::from(turn.retry_after.unwrap_or(0)).min(RETRY_MAX);
                let seconds = base.max(asked);
                say(&format!(
                    "could not go on just now; trying again in {}",
                    minutes(seconds)
                ));
                Some(seconds)
            } else {
                failures = 0;
                match turn.idle {
                    Some(seconds) if !turn.worked => {
                        say(&format!(
                            "no star to search right now; asking again in {}",
                            minutes(seconds)
                        ));
                        Some(seconds)
                    }
                    // Something was done: the next turn sends it and asks again.
                    _ if turn.progress => None,
                    // Nothing done and nobody said why: never spin.
                    _ => Some(RETRY_MIN),
                }
            };
            if let Some(seconds) = wait {
                (self.sleeper)(Duration::from_secs(seconds));
            }
        }
    }

    // -- step 1: send what is ready -----------------------------------------

    /// The result files of this directory, oldest first.
    fn pending_results(&self) -> Vec<(Uuid, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(&self.dirs.results) else {
            return Vec::new();
        };
        let mut found: Vec<(SystemTime, Uuid, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let id = Uuid::parse_str(name.strip_suffix(".json")?).ok()?;
                if id.to_string() != name.strip_suffix(".json")? {
                    return None;
                }
                let meta = std::fs::symlink_metadata(e.path()).ok()?;
                meta.file_type()
                    .is_file()
                    .then(|| (meta.modified().unwrap_or(UNIX_EPOCH), id, e.path()))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, id, path)| (id, path)).collect()
    }

    fn send_ready(&mut self, turn: &mut Turn) -> Result<()> {
        for (id, path) in self.pending_results() {
            if self.stopping() || self.limit_reached() {
                break;
            }
            let sub = match fetch::read_regular_file(&path, MAX_RESULT_BYTES)
                .and_then(|b| serde_json::from_slice::<ResultSubmission>(&b).map_err(Into::into))
            {
                Ok(sub) => sub,
                Err(e) => {
                    say(&format!(
                        "a saved result cannot be read ({}); keeping it as .refused",
                        plain(&format!("{e:#}"))
                    ));
                    keep_aside(&path, "refused");
                    self.forget(id)?;
                    self.summary.dropped += 1;
                    turn.progress = true;
                    continue;
                }
            };
            // The file is checked once more before it leaves: against its
            // task if it is still held, else for the digest alone.
            let task = self
                .entry_index(id)
                .map(|i| self.state.entries[i].task.clone());
            let tic = task
                .as_ref()
                .map(|t| t.tic)
                .or_else(|| parse_envelope(&sub.report).ok().map(|e| e.tic));
            let unfit = match &task {
                Some(task) => self_check(task, &sub).err().map(|r| r.code()),
                None => (sha256_hex(sub.report.as_bytes()) != sub.report_sha256)
                    .then_some("digest_mismatch"),
            };
            if let Some(code) = unfit {
                say(&format!(
                    "a saved result for {} fails the checks ({code}); keeping it as .refused",
                    star(tic, id)
                ));
                keep_aside(&path, "refused");
                if task.is_some() {
                    self.give_back(id, ReleaseReason::Stopped)?;
                }
                self.forget(id)?;
                self.summary.dropped += 1;
                turn.progress = true;
                continue;
            }
            match self.api.submit(id, &sub) {
                Ok(_) => {
                    let signals = parse_envelope(&sub.report).map_or(0, |e| e.signals());
                    self.forget(id)?;
                    let _ = std::fs::remove_file(&path);
                    self.summary.sent += 1;
                    self.summary.signals += signals as u64;
                    turn.progress = true;
                    say(&format!("sent result for {}", star(tic, id)));
                }
                Err(error) => match classify(&error) {
                    Class::Stop => return Err(user_error(error)),
                    Class::Gone => {
                        say(&format!(
                            "the site no longer wants the result for {}; dropped it",
                            star(tic, id)
                        ));
                        self.forget(id)?;
                        let _ = std::fs::remove_file(&path);
                        self.summary.dropped += 1;
                        turn.progress = true;
                    }
                    Class::Conflict => {
                        say(&format!(
                            "the site already has a different result for {}; kept the file \
                             as .conflict",
                            star(tic, id)
                        ));
                        self.forget(id)?;
                        keep_aside(&path, "conflict");
                        self.summary.dropped += 1;
                        turn.progress = true;
                    }
                    Class::TooLarge => {
                        say(&format!(
                            "the site found the result for {} too large; dropped it",
                            star(tic, id)
                        ));
                        self.forget(id)?;
                        let _ = std::fs::remove_file(&path);
                        self.summary.dropped += 1;
                        turn.progress = true;
                    }
                    Class::Refused(reason) => {
                        say(&format!(
                            "the site refused the result for {} ({reason}); this is a bug in \
                             this program; kept the file as .refused",
                            star(tic, id)
                        ));
                        self.forget(id)?;
                        keep_aside(&path, "refused");
                        self.summary.dropped += 1;
                        turn.progress = true;
                    }
                    Class::Retry(after) => {
                        say(&format!(
                            "could not send the result for {}: {}",
                            star(tic, id),
                            plain(&error.to_string())
                        ));
                        turn.fail(after);
                        break;
                    }
                },
            }
        }
        Ok(())
    }

    /// Drops the entry of `id` from the state (saved at once) and its cache.
    /// Called before the result file goes, so a crash between the two leaves
    /// a file that the server answers, never an entry without its work.
    fn forget(&mut self, id: Uuid) -> Result<()> {
        self.held.remove(&id);
        if let Some(i) = self.entry_index(id) {
            self.state.entries.remove(i);
            self.save()?;
        }
        remove_dir(&self.dirs.cache_of(id));
        Ok(())
    }

    /// Tells the server an assignment is given back. Only a refusal that
    /// needs the volunteer is an error: anything else (the assignment is
    /// gone, the server unreachable) is the server's to sort out at the
    /// deadline.
    fn give_back(&mut self, id: Uuid, reason: ReleaseReason) -> Result<()> {
        match self.api.release(id, reason) {
            Ok(()) => {}
            Err(error) => match classify(&error) {
                Class::Stop => return Err(user_error(error)),
                Class::Gone => {}
                _ => say("could not tell the site; it takes the star back at its deadline"),
            },
        }
        self.summary.released += 1;
        Ok(())
    }

    // -- step 2: claim ----------------------------------------------------

    fn claim_more(&mut self, turn: &mut Turn) -> Result<Claimed> {
        loop {
            let held = self.state.entries.len() as u64;
            let blocked = self
                .s
                .limit()
                .is_some_and(|limit| self.summary.sent + held >= limit);
            if blocked
                || self.live() >= self.s.jobs
                || self.pending_results().len() >= MAX_PENDING_RESULTS
                || self.state.entries.len() >= MAX_ENTRIES
                || self.stopping()
            {
                return Ok(Claimed::Some);
            }
            let answer = self.api.claim(&ClaimRequest {
                client: client_info(),
            });
            let task = match answer {
                Ok(response) => match response.task {
                    Some(task) => task,
                    None => {
                        let seconds = u64::from(response.retry_after.unwrap_or(0));
                        turn.idle = Some(if seconds == 0 {
                            IDLE_DEFAULT
                        } else {
                            seconds.clamp(RETRY_MIN, RETRY_MAX)
                        });
                        return Ok(Claimed::Some);
                    }
                },
                Err(error) => match classify(&error) {
                    Class::Stop => return Err(user_error(error)),
                    // An unknown path and "assignment not found" are the same
                    // answer: for a claim it means computing is switched off.
                    Class::Gone if matches!(&error, ApiError::Http { status: 404, .. }) => {
                        say("computing is switched off on naturae.wiki at the moment; \
                             nothing was taken. Try again later.");
                        return Ok(Claimed::Off);
                    }
                    Class::Retry(after) => {
                        say(&format!(
                            "could not ask for a star: {}",
                            plain(&error.to_string())
                        ));
                        turn.fail(after);
                        return Ok(Claimed::Some);
                    }
                    _ => {
                        say(&format!(
                            "unexpected answer when asking for a star: {}",
                            plain(&error.to_string())
                        ));
                        turn.fail(None);
                        return Ok(Claimed::Some);
                    }
                },
            };
            turn.progress = true;
            let name = plain(&task.campaign);
            if let Err(refused) = check_task(&task, true) {
                let id = task.id;
                let tic = task.tic;
                self.give_back(id, ReleaseReason::RefusedTask)?;
                match refused {
                    Refused::Engine(engine) => {
                        return Err(anyhow::Error::new(UpdateRequired(format!(
                            "This server sent a star for engine {engine}; this program has {}. \
                             Update naturae-transits.",
                            transit_core::ALGORITHM
                        ))));
                    }
                    Refused::Other(why) => {
                        say(&format!("gave back TIC {tic}: {why}"));
                        turn.fail(None);
                        return Ok(Claimed::Some);
                    }
                }
            }
            say(&format!(
                "claimed TIC {} (sectors {}) for {name}",
                task.tic,
                task.sectors
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            let id = task.id;
            self.state.entries.push(Entry {
                task,
                stage: Stage::Claimed,
                files: Vec::new(),
                missing: Vec::new(),
            });
            if let Err(error) = self.save() {
                // No room to keep it: give it back, and stop.
                self.state.entries.pop();
                let _ = self.give_back(id, ReleaseReason::NoSpace);
                return Err(error.context("the state could not be saved"));
            }
        }
    }

    // -- step 3: work -----------------------------------------------------

    fn work(&mut self, turn: &mut Turn) -> Result<()> {
        // Downloads, one at a time (they are rate-capped anyway).
        let ids: Vec<Uuid> = self
            .state
            .entries
            .iter()
            .filter(|e| e.stage == Stage::Claimed)
            .map(|e| e.task.id)
            .collect();
        for id in ids {
            if self.stopping() {
                return Ok(());
            }
            self.download(id, turn)?;
        }
        if self.stopping() {
            return Ok(());
        }
        // Analyses, in parallel on the pool.
        let mut inputs: Vec<(Uuid, Task, Vec<u16>, Vec<Loaded>)> = Vec::new();
        let ids: Vec<Uuid> = self
            .state
            .entries
            .iter()
            .filter(|e| e.stage == Stage::Downloaded)
            .map(|e| e.task.id)
            .collect();
        for id in ids {
            let Some(i) = self.entry_index(id) else {
                continue;
            };
            match self.held.remove(&id) {
                Some(loaded) => {
                    let e = &self.state.entries[i];
                    inputs.push((id, e.task.clone(), e.missing.clone(), loaded));
                }
                None => match self.load_cached(i) {
                    Ok(loaded) => {
                        let e = &self.state.entries[i];
                        inputs.push((id, e.task.clone(), e.missing.clone(), loaded));
                    }
                    Err(why) => {
                        say(&format!(
                            "the saved download for TIC {} cannot be used ({why}); downloading \
                             it again",
                            self.state.entries[i].task.tic
                        ));
                        let e = &mut self.state.entries[i];
                        e.stage = Stage::Claimed;
                        e.files.clear();
                        e.missing.clear();
                        self.save()?;
                        turn.worked();
                    }
                },
            }
        }
        if inputs.is_empty() {
            return Ok(());
        }
        let outcomes: Vec<(Uuid, Analysed)> = self.pool.install(|| {
            inputs
                .par_iter()
                .map(|(id, task, missing, loaded)| (*id, analyse(task, missing, loaded)))
                .collect()
        });
        for (id, outcome) in outcomes {
            let Some(i) = self.entry_index(id) else {
                continue;
            };
            let task = self.state.entries[i].task.clone();
            turn.worked();
            match outcome {
                Ok((sub, signals)) => {
                    let json = serde_json::to_vec(&sub).context("encoding the result")?;
                    write_atomic(&self.dirs.results, &format!("{id}.json"), &json)?;
                    self.state.entries[i].stage = Stage::Analysed;
                    self.save()?;
                    remove_dir(&self.dirs.cache_of(id));
                    say(&format!(
                        "analysed TIC {} in {:.1} s: {}{}",
                        task.tic,
                        sub.wall_seconds,
                        match signals {
                            0 => "no signal".to_string(),
                            n => plural(n, "signal", "signals"),
                        },
                        if task.experimental {
                            " (experimental engine, not candidates)"
                        } else {
                            " (not reviewed yet)"
                        }
                    ));
                }
                Err(Failure::Engine(why)) => {
                    say(&format!(
                        "the engine could not read the files of TIC {}: {}",
                        task.tic,
                        plain(&why)
                    ));
                    self.give_back(id, ReleaseReason::BadFile)?;
                    self.forget(id)?;
                    turn.fail(None);
                }
                Err(Failure::Check(code, sub)) => {
                    // A bug: keep what was made, give the star back, stop loudly.
                    if let Ok(json) = serde_json::to_vec(&sub) {
                        let name = format!("{id}.json.refused");
                        let _ = write_atomic(&self.dirs.results, &name, &json);
                    }
                    let _ = self.give_back(id, ReleaseReason::Stopped);
                    self.forget(id)?;
                    return Err(anyhow!(
                        "the result for TIC {} fails this program's own check ({code}). This is \
                         a bug in naturae-transits: please report it. The star was given back \
                         and the result kept as results/{id}.json.refused.",
                        task.tic
                    ));
                }
            }
        }
        Ok(())
    }

    /// Reads the cached light curves of entry `i` and checks them against
    /// the digests recorded when they were downloaded.
    fn load_cached(&self, i: usize) -> Result<Vec<Loaded>, String> {
        let entry = &self.state.entries[i];
        let dir = self.dirs.cache_of(entry.task.id);
        let mut loaded = Vec::with_capacity(entry.files.len());
        for digest in &entry.files {
            // The key was checked for this star and sector when the state was
            // read, so its last component is a plain file name.
            let name = digest.key.rsplit('/').next().unwrap_or("");
            let data = fetch::read_regular_file(&dir.join(name), self.s.limits.max_file_bytes)
                .map_err(|e| plain(&format!("{e:#}")))?;
            if data.len() as u64 != digest.bytes || sha256_hex(&data) != digest.sha256 {
                return Err(format!("sector {} changed on disk", digest.sector));
            }
            loaded.push(Loaded {
                digest: digest.clone(),
                data,
            });
        }
        Ok(loaded)
    }

    /// Downloads the light curves of entry `id` (twice at most, each time
    /// from scratch) and moves it to `Downloaded`, or gives it back.
    fn download(&mut self, id: Uuid, turn: &mut Turn) -> Result<()> {
        let Some(i) = self.entry_index(id) else {
            return Ok(());
        };
        let task = self.state.entries[i].task.clone();
        let dir = self.dirs.cache_of(id);
        let mut last = String::new();
        for _ in 0..DOWNLOAD_ATTEMPTS {
            remove_dir(&dir);
            match fetch::light_curves(self.bucket, task.tic, &task.sectors, &dir, &self.s.limits) {
                Ok(found) if found.found.is_empty() => {
                    say(&format!(
                        "TIC {} has no 2-minute light curve in any of its sectors; giving it back",
                        task.tic
                    ));
                    self.give_back(id, ReleaseReason::BadFile)?;
                    self.forget(id)?;
                    turn.worked();
                    return Ok(());
                }
                Ok(found) => {
                    let files: Vec<FileDigest> = found
                        .found
                        .iter()
                        .map(|f| FileDigest {
                            sector: f.sector,
                            key: f.key.clone(),
                            sha256: f.sha256.clone(),
                            bytes: f.bytes,
                        })
                        .collect();
                    let total: u64 = files.iter().map(|f| f.bytes).sum();
                    say(&format!(
                        "downloaded {}, {:.1} MB",
                        plural(files.len(), "file", "files"),
                        total as f64 / 1e6
                    ));
                    let loaded = found
                        .found
                        .into_iter()
                        .zip(&files)
                        .map(|(f, digest)| Loaded {
                            digest: digest.clone(),
                            data: f.data,
                        })
                        .collect();
                    let e = &mut self.state.entries[i];
                    e.files = files;
                    e.missing = found.missing;
                    e.stage = Stage::Downloaded;
                    self.save()?;
                    self.held.insert(id, loaded);
                    turn.worked();
                    return Ok(());
                }
                Err(e) => last = plain(&format!("{e:#}")),
            }
        }
        say(&format!(
            "could not get a valid light curve for TIC {}: {last}; giving it back",
            task.tic
        ));
        self.give_back(id, ReleaseReason::BadFile)?;
        self.forget(id)?;
        // A bucket that is down looks like this too: do not claim again at once.
        turn.fail(None);
        turn.worked();
        Ok(())
    }
}

/// Whether claiming went on or the site said computing is off.
#[derive(PartialEq, Eq)]
enum Claimed {
    Some,
    Off,
}

/// `TIC 261136679`, or the assignment id when the star is unknown.
fn star(tic: Option<u64>, id: Uuid) -> String {
    match tic {
        Some(tic) => format!("TIC {tic}"),
        None => format!("assignment {id}"),
    }
}

/// Keeps a damaged `state.json` as `state.json.corrupt` (one only).
fn keep_aside_state(path: &Path) {
    let mut kept = path.as_os_str().to_os_string();
    kept.push(".corrupt");
    let _ = std::fs::rename(path, PathBuf::from(kept));
}

// ---------------------------------------------------------------------------
// Interruption

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_signal(signal: libc::c_int) {
    // Only async-signal-safe calls: an atomic, write(2), signal(2), raise(2).
    if INTERRUPTED.swap(true, Ordering::SeqCst) {
        // The second time, stop at once (the state is crash-safe).
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    } else {
        const MESSAGE: &[u8] = b"\nstopping after the current step (Ctrl-C again to stop now)\n";
        unsafe {
            libc::write(2, MESSAGE.as_ptr().cast(), MESSAGE.len());
        }
    }
}

/// A flag that Ctrl-C (and SIGTERM) sets. On Unix the first signal asks the
/// loop to stop after its current step and the second ends the process; on
/// other systems Ctrl-C ends the process at once, which the state survives.
pub fn interrupt_flag() -> &'static AtomicBool {
    #[cfg(unix)]
    {
        let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        for signal in [libc::SIGINT, libc::SIGTERM] {
            // SAFETY: `on_signal` only does async-signal-safe work.
            unsafe {
                libc::signal(signal, handler);
            }
        }
    }
    &INTERRUPTED
}

/// Sleeps `total`, in short slices, and returns early when `stop` is set.
pub fn sleep_unless(total: Duration, stop: &AtomicBool) {
    let end = Instant::now() + total;
    while !stop.load(Ordering::SeqCst) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(Duration::from_millis(500)));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::sync::OnceLock;

    use transit_protocol::{ClaimResponse, ErrorBody, ReceiptStatus, ResultReceipt, Role};

    use super::*;
    use crate::http_stub::{Reply, Stub};

    const TIC: u64 = 261136679;
    const NAME: &str = "tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";
    const TOKEN: &str = "nct_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnop0";

    fn fresh_id() -> Uuid {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Uuid::from_u128(u128::from(NEXT.fetch_add(1, Ordering::SeqCst)) << 64 | 0xabc)
    }

    fn fixture() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../transit-core/tests/fixtures/pimen_s0001_lc.fits"
        ))
        .unwrap()
    }

    /// The engine's canonical report of the fixture and its digest, made once.
    fn expected() -> &'static (String, String) {
        static CELL: OnceLock<(String, String)> = OnceLock::new();
        CELL.get_or_init(|| {
            let bytes = fixture();
            let report = analyze(&[bytes.as_slice()], &Params::default()).unwrap();
            (report.canonical_json(), report.digest())
        })
    }

    fn pimen_key() -> String {
        format!("{}{NAME}", crate::mast::sector_prefix(TIC, 1).unwrap())
    }

    fn listing_path(tic: u64, sector: u16) -> String {
        let prefix = crate::mast::sector_prefix(tic, sector).unwrap();
        format!(
            "/?list-type=2&prefix={}",
            crate::mast::query_escape(&prefix)
        )
    }

    fn listing(keys: &[String]) -> Reply {
        let contents: String = keys
            .iter()
            .map(|k| format!("<Contents><Key>{k}</Key><Size>1</Size></Contents>"))
            .collect();
        Reply::ok(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult><Name>stpubdata</Name>\
             <IsTruncated>false</IsTruncated>{contents}</ListBucketResult>"
        ))
    }

    /// A bucket with pi Men sector 1 (the file is `file`) and nothing in sector 2.
    fn bucket_stub(file: Reply) -> Stub {
        Stub::start(HashMap::from([
            (listing_path(TIC, 1), listing(&[pimen_key()])),
            (listing_path(TIC, 2), listing(&[])),
            (format!("/{}", pimen_key()), file),
        ]))
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "naturae-transits-work-{tag}-{}-{}",
                std::process::id(),
                fetch::part_token()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// The state directory (it does not exist until a run makes it).
        fn state(&self) -> PathBuf {
            self.0.join("work")
        }

        fn names(&self, sub: &str) -> Vec<String> {
            let mut names: Vec<String> = match std::fs::read_dir(self.state().join(sub)) {
                Ok(entries) => entries
                    .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect(),
                Err(_) => Vec::new(),
            };
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn settings(dir: &TempDir) -> Settings {
        Settings {
            jobs: 1,
            limits: Limits {
                max_mbps: None,
                ..Limits::default()
            },
            once: true,
            max_tasks: None,
            state_dir: dir.state(),
        }
    }

    fn task(sectors: &[u16]) -> Task {
        Task {
            id: fresh_id(),
            role: Role::Copy,
            campaign: "known-planets-test-1".into(),
            tic: TIC,
            sectors: sectors.to_vec(),
            engine: transit_core::ALGORITHM.to_string(),
            params: serde_json::to_string(&Params::default()).unwrap(),
            deadline: time::OffsetDateTime::from_unix_timestamp(unix_now() + 48 * 3600).unwrap(),
            experimental: true,
        }
    }

    fn with_deadline(mut task: Task, seconds_from_now: i64) -> Task {
        task.deadline =
            time::OffsetDateTime::from_unix_timestamp(unix_now() + seconds_from_now).unwrap();
        task
    }

    fn pimen_digest() -> FileDigest {
        let data = fixture();
        FileDigest {
            sector: 1,
            key: pimen_key(),
            sha256: sha256_hex(&data),
            bytes: data.len() as u64,
        }
    }

    /// The submission an earlier run would have written for `task` (sector 1 only).
    fn finished(task: &Task) -> ResultSubmission {
        let (json, digest) = expected();
        let sub = ResultSubmission {
            client: client_info(),
            report: json.clone(),
            report_sha256: digest.clone(),
            missing_sectors: Vec::new(),
            files: vec![pimen_digest()],
            wall_seconds: 123.0,
        };
        assert!(self_check(task, &sub).is_ok());
        sub
    }

    fn entry(task: &Task, stage: Stage) -> Entry {
        let downloaded = stage != Stage::Claimed;
        Entry {
            task: task.clone(),
            stage,
            files: if downloaded {
                vec![pimen_digest()]
            } else {
                Vec::new()
            },
            missing: Vec::new(),
        }
    }

    /// Writes a state directory as a crashed run could have left it.
    fn put_state(root: &Path, entries: &[Entry]) -> Dirs {
        let dirs = Dirs::prepare(root).unwrap();
        let state = State {
            version: STATE_VERSION,
            entries: entries.to_vec(),
        };
        write_atomic(
            &dirs.root,
            "state.json",
            &serde_json::to_vec(&state).unwrap(),
        )
        .unwrap();
        dirs
    }

    fn put_result(dirs: &Dirs, id: Uuid, sub: &ResultSubmission) {
        write_atomic(
            &dirs.results,
            &format!("{id}.json"),
            &serde_json::to_vec(sub).unwrap(),
        )
        .unwrap();
    }

    fn put_cache(dirs: &Dirs, id: Uuid, data: &[u8]) {
        let dir = dirs.cache_of(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(NAME), data).unwrap();
    }

    fn http(status: u16, body: &str) -> ApiError {
        ApiError::Http {
            status,
            // An empty or foreign body reads as an unknown error, as in `api`.
            body: serde_json::from_str::<ErrorBody>(body).unwrap_or(ErrorBody {
                error: ErrorCode::Unknown,
                reason: None,
                min_protocol: None,
                max_protocol: None,
                engines: Vec::new(),
            }),
            retry_after: None,
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    enum Call {
        Claim,
        Submit(Uuid, Box<ResultSubmission>),
        Release(Uuid, ReleaseReason),
    }

    /// An in-memory coordinator with scripted answers that records its calls.
    /// Anything not scripted gets the plain answer: nothing to claim, result
    /// accepted, release done.
    #[derive(Default)]
    struct Fake {
        claims: RefCell<VecDeque<Result<ClaimResponse, ApiError>>>,
        submits: RefCell<VecDeque<Result<ResultReceipt, ApiError>>>,
        releases: RefCell<VecDeque<Result<(), ApiError>>>,
        calls: RefCell<Vec<Call>>,
    }

    impl Fake {
        fn with_task(task: &Task) -> Self {
            let fake = Self::default();
            fake.give(task);
            fake
        }

        fn give(&self, task: &Task) {
            self.claims.borrow_mut().push_back(Ok(ClaimResponse {
                task: Some(task.clone()),
                retry_after: None,
            }));
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.borrow().clone()
        }

        fn submissions(&self) -> Vec<(Uuid, ResultSubmission)> {
            self.calls()
                .into_iter()
                .filter_map(|c| match c {
                    Call::Submit(id, sub) => Some((id, *sub)),
                    _ => None,
                })
                .collect()
        }

        fn releases(&self) -> Vec<(Uuid, ReleaseReason)> {
            self.calls()
                .into_iter()
                .filter_map(|c| match c {
                    Call::Release(id, why) => Some((id, why)),
                    _ => None,
                })
                .collect()
        }

        fn claim_count(&self) -> usize {
            self.calls().iter().filter(|c| **c == Call::Claim).count()
        }
    }

    impl Coordinator for Fake {
        fn link_start(
            &self,
            _: &transit_protocol::LinkRequest,
        ) -> Result<transit_protocol::LinkStart, ApiError> {
            unimplemented!()
        }
        fn link_poll(&self, _: &str) -> Result<transit_protocol::LinkGranted, ApiError> {
            unimplemented!()
        }
        fn claim(&self, _: &ClaimRequest) -> Result<ClaimResponse, ApiError> {
            self.calls.borrow_mut().push(Call::Claim);
            self.claims
                .borrow_mut()
                .pop_front()
                .unwrap_or(Ok(ClaimResponse {
                    task: None,
                    retry_after: Some(900),
                }))
        }
        fn submit(&self, id: Uuid, sub: &ResultSubmission) -> Result<ResultReceipt, ApiError> {
            self.calls
                .borrow_mut()
                .push(Call::Submit(id, Box::new(sub.clone())));
            self.submits
                .borrow_mut()
                .pop_front()
                .unwrap_or(Ok(ResultReceipt {
                    status: ReceiptStatus::Accepted,
                }))
        }
        fn release(&self, id: Uuid, reason: ReleaseReason) -> Result<(), ApiError> {
            self.calls.borrow_mut().push(Call::Release(id, reason));
            self.releases.borrow_mut().pop_front().unwrap_or(Ok(()))
        }
        fn me(&self) -> Result<transit_protocol::MeResponse, ApiError> {
            unimplemented!()
        }
        fn unlink(&self) -> Result<(), ApiError> {
            unimplemented!()
        }
        fn upload_campaign(&self, _: &transit_protocol::CampaignFile) -> Result<(), ApiError> {
            unimplemented!()
        }
        fn campaign_state(&self, _: &str, _: &str) -> Result<(), ApiError> {
            unimplemented!()
        }
    }

    /// Runs the loop with the largest back-off jitter (so waits are exact) and
    /// a sleeper that records each wait and stops the loop at the `stop_after`-th.
    /// `during` sees each wait too.
    fn run_loop(
        api: &dyn Coordinator,
        bucket: &Stub,
        s: &Settings,
        stop_after: usize,
        during: &dyn Fn(),
    ) -> (Result<Summary>, Vec<Duration>) {
        let stop = AtomicBool::new(false);
        let waits = RefCell::new(Vec::new());
        let sleeper = |d: Duration| {
            during();
            waits.borrow_mut().push(d);
            if waits.borrow().len() >= stop_after {
                stop.store(true, Ordering::SeqCst);
            }
        };
        let result = run_with(
            api,
            &Bucket::local(&bucket.base()),
            s,
            &stop,
            &sleeper,
            &|d| d,
        );
        (result, waits.into_inner())
    }

    fn run_once(api: &dyn Coordinator, bucket: &Stub, s: &Settings) -> Result<Summary> {
        run_loop(api, bucket, s, 1, &|| {}).0
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn text<T: std::fmt::Debug>(r: Result<T>) -> String {
        format!("{:#}", r.unwrap_err())
    }

    // -- the plan's tests ---------------------------------------------------

    #[test]
    fn once_claims_downloads_analyses_submits() {
        let dir = TempDir::new("once");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let summary = run_once(&fake, &stub, &settings(&dir)).unwrap();
        assert_eq!((summary.sent, summary.stopped), (1, Stopped::Limit));
        let calls = fake.calls();
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert_eq!(calls[0], Call::Claim);
        let subs = fake.submissions();
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].0, t.id);
        // Exactly the engine's canonical report of the fetched bytes.
        let (json, digest) = expected();
        assert_eq!(&subs[0].1.report, json);
        assert_eq!(&subs[0].1.report_sha256, digest);
        assert_eq!(subs[0].1.files, vec![pimen_digest()]);
        assert!(subs[0].1.missing_sectors.is_empty());
        assert!(self_check(&t, &subs[0].1).is_ok());
        // Nothing is left behind.
        assert!(dir.names("cache").is_empty());
        assert!(dir.names("results").is_empty());
        let state: State =
            serde_json::from_slice(&std::fs::read(dir.state().join("state.json")).unwrap())
                .unwrap();
        assert!(state.entries.is_empty());
    }

    #[test]
    fn resume_after_crash_at_each_stage() {
        let (json, digest) = expected();
        for stage in [Stage::Claimed, Stage::Downloaded, Stage::Analysed] {
            let dir = TempDir::new("stages");
            let stub = bucket_stub(Reply::ok(fixture()));
            let t = task(&[1]);
            let dirs = put_state(&dir.state(), &[entry(&t, stage)]);
            match stage {
                Stage::Claimed => {}
                Stage::Downloaded => put_cache(&dirs, t.id, &fixture()),
                Stage::Analysed => put_result(&dirs, t.id, &finished(&t)),
            }
            let fake = Fake::default();
            let summary = run_once(&fake, &stub, &settings(&dir)).unwrap();
            assert_eq!(summary.sent, 1, "{stage:?}");
            let subs = fake.submissions();
            assert_eq!(subs.len(), 1, "{stage:?}: {:?}", fake.calls());
            assert_eq!(subs[0].0, t.id);
            assert_eq!(&subs[0].1.report_sha256, digest, "{stage:?}");
            assert_eq!(&subs[0].1.report, json, "{stage:?}");
            // The held assignment is resumed, never a new one taken.
            assert_eq!(fake.claim_count(), 0, "{stage:?}");
            // Only the first stage goes back to the bucket.
            let bucket_requests = stub.seen().len();
            assert_eq!(bucket_requests > 0, stage == Stage::Claimed, "{stage:?}");
            assert!(dir.names("cache").is_empty(), "{stage:?}");
            assert!(dir.names("results").is_empty(), "{stage:?}");
        }
    }

    #[test]
    fn pending_results_sent_before_new_claims() {
        let dir = TempDir::new("pending");
        let stub = bucket_stub(Reply::ok(fixture()));
        let old = task(&[1]);
        let new = task(&[1]);
        let dirs = put_state(&dir.state(), &[entry(&old, Stage::Analysed)]);
        put_result(&dirs, old.id, &finished(&old));
        let fake = Fake::with_task(&new);
        let mut s = settings(&dir);
        s.once = false;
        s.max_tasks = Some(2);
        let summary = run_once(&fake, &stub, &s).unwrap();
        assert_eq!(summary.sent, 2);
        let calls = fake.calls();
        assert_eq!(calls[0], Call::Submit(old.id, Box::new(finished(&old))));
        assert_eq!(calls[1], Call::Claim);
        assert_eq!(fake.submissions().len(), 2);
        assert_eq!(fake.submissions()[1].0, new.id);
    }

    #[test]
    fn offline_keeps_results_and_backs_off() {
        let dir = TempDir::new("offline");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        for _ in 0..3 {
            fake.submits
                .borrow_mut()
                .push_back(Err(ApiError::Network("down".into())));
        }
        let results = dir.state().join("results");
        let kept = || {
            // The finished result stays on disk through every failure.
            assert_eq!(std::fs::read_dir(&results).unwrap().count(), 1);
        };
        let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 10, &kept);
        assert_eq!(result.unwrap().sent, 1);
        assert_eq!(waits, vec![secs(30), secs(60), secs(120)]);
        assert!(waits.iter().all(|w| *w <= secs(3600)));
        assert_eq!(fake.submissions().len(), 4);
        // One claim only: nothing new is taken while results cannot be sent.
        assert_eq!(fake.claim_count(), 1);
        assert!(dir.names("results").is_empty());
    }

    #[test]
    fn backoff_doubles_to_an_hour_with_jitter_inside() {
        let waits: Vec<u64> = (1..=9).map(backoff_seconds).collect();
        assert_eq!(waits, vec![30, 60, 120, 240, 480, 960, 1920, 3600, 3600]);
        assert_eq!(backoff_seconds(u32::MAX), 3600);
        for failures in 1..=9 {
            for _ in 0..50 {
                assert!(random_upto(backoff_seconds(failures)) <= backoff_seconds(failures));
            }
        }
        assert_eq!(random_upto(0), 0);
    }

    #[test]
    fn a_wait_is_never_shorter_than_the_minimum() {
        let dir = TempDir::new("minwait");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        fake.claims
            .borrow_mut()
            .push_back(Err(ApiError::Network("down".into())));
        let stop = AtomicBool::new(false);
        let waits = RefCell::new(Vec::new());
        let sleeper = |d: Duration| {
            waits.borrow_mut().push(d);
            stop.store(true, Ordering::SeqCst);
        };
        // Full jitter drew zero.
        run_with(
            &fake,
            &Bucket::local(&stub.base()),
            &settings(&dir),
            &stop,
            &sleeper,
            &|_| 0,
        )
        .unwrap();
        assert_eq!(waits.into_inner(), vec![secs(MIN_WAIT)]);
    }

    #[test]
    fn retry_after_is_clamped() {
        for (asked, waited) in [
            (Some(10), 30),
            (Some(86_400), 21_600),
            (Some(900), 900),
            (None, 900),
        ] {
            let dir = TempDir::new("clamp");
            let stub = bucket_stub(Reply::ok(fixture()));
            let fake = Fake::default();
            fake.claims.borrow_mut().push_back(Ok(ClaimResponse {
                task: None,
                retry_after: asked,
            }));
            let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
            assert_eq!(result.unwrap().stopped, Stopped::Interrupted);
            assert_eq!(waits, vec![secs(waited)], "{asked:?}");
        }
    }

    #[test]
    fn retry_after_of_an_error_is_honoured_and_clamped() {
        for (asked, waited) in [(Some(100), 100), (Some(1), 30), (Some(999_999), 21_600)] {
            let dir = TempDir::new("errretry");
            let stub = bucket_stub(Reply::ok(fixture()));
            let fake = Fake::default();
            fake.claims.borrow_mut().push_back(Err(ApiError::Http {
                status: 503,
                body: serde_json::from_str(r#"{"error":"unavailable"}"#).unwrap(),
                retry_after: asked,
            }));
            let (_, waits) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
            assert_eq!(waits, vec![secs(waited)], "{asked:?}");
        }
    }

    fn assert_refused_before_download(t: &Task, stub: &Stub, fake: &Fake) {
        assert_eq!(fake.releases(), vec![(t.id, ReleaseReason::RefusedTask)]);
        assert!(fake.submissions().is_empty());
        assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    }

    #[test]
    fn refuses_task_with_custom_params() {
        let dir = TempDir::new("params");
        let stub = bucket_stub(Reply::ok(fixture()));
        let mut t = task(&[1]);
        t.params = serde_json::to_string(&Params {
            edge_days: 0.1,
            ..Params::default()
        })
        .unwrap();
        let fake = Fake::with_task(&t);
        let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().stopped, Stopped::Interrupted);
        assert_refused_before_download(&t, &stub, &fake);
        // No more claims this turn, and a pause before the next.
        assert_eq!(fake.claim_count(), 1);
        assert_eq!(waits, vec![secs(30)]);
        assert!(dir.names("cache").is_empty());
    }

    #[test]
    fn params_must_match_byte_for_byte() {
        // The same numbers written differently are not the client's own.
        let mut t = task(&[1]);
        t.params = format!(" {}", t.params);
        assert!(accept_task(&t).unwrap_err().contains("parameters"));
        t.params = serde_json::to_string(&Params::default()).unwrap();
        assert!(accept_task(&t).is_ok());
    }

    #[test]
    fn refuses_task_for_other_engine() {
        let dir = TempDir::new("engine");
        let stub = bucket_stub(Reply::ok(fixture()));
        let mut t = task(&[1]);
        t.engine = "transit-core 9.9.9".into();
        let fake = Fake::with_task(&t);
        let error = run_once(&fake, &stub, &settings(&dir)).unwrap_err();
        // "Update required": exit code 3.
        let update = error.downcast_ref::<UpdateRequired>().expect("update");
        assert!(update.to_string().contains("Update naturae-transits"));
        assert_refused_before_download(&t, &stub, &fake);
        assert!(accept_task(&t).unwrap_err().contains("transit-core 9.9.9"));
    }

    #[test]
    fn refuses_invalid_task() {
        let dir = TempDir::new("invalid");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1000]);
        let fake = Fake::with_task(&t);
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert!(result.is_ok());
        assert_refused_before_download(&t, &stub, &fake);
    }

    #[test]
    fn refuses_implausible_deadlines_but_keeps_late_saved_work() {
        let far = with_deadline(task(&[1]), 30 * 24 * 3600);
        assert!(accept_task(&far).unwrap_err().contains("deadline"));
        let old = with_deadline(task(&[1]), -3 * 24 * 3600);
        assert!(accept_task(&old).unwrap_err().contains("deadline"));
        assert!(accept_task(&with_deadline(task(&[1]), -3600)).is_ok());
        // Work saved before a long sleep is taken even past its deadline (D10).
        let dir = TempDir::new("late");
        let stub = bucket_stub(Reply::ok(fixture()));
        let late = with_deadline(task(&[1]), -5 * 24 * 3600);
        put_state(&dir.state(), &[entry(&late, Stage::Claimed)]);
        let fake = Fake::default();
        let summary = run_once(&fake, &stub, &settings(&dir)).unwrap();
        assert_eq!(summary.sent, 1);
        assert!(fake.releases().is_empty());
    }

    fn saved_result(tag: &str) -> (TempDir, Stub, Task, Dirs) {
        let dir = TempDir::new(tag);
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let dirs = put_state(&dir.state(), &[entry(&t, Stage::Analysed)]);
        put_result(&dirs, t.id, &finished(&t));
        (dir, stub, t, dirs)
    }

    fn state_entries(dir: &TempDir) -> usize {
        let bytes = std::fs::read(dir.state().join("state.json")).unwrap();
        serde_json::from_slice::<State>(&bytes)
            .unwrap()
            .entries
            .len()
    }

    #[test]
    fn gone_drops_result() {
        for answer in [
            (410, r#"{"error":"gone"}"#),
            (404, r#"{"error":"not_found"}"#),
            (404, ""),
            (413, r#"{"error":"too_large"}"#),
        ] {
            let (dir, stub, _, _) = saved_result("gone");
            let fake = Fake::default();
            fake.submits.borrow_mut().push_back(Err(http(
                answer.0,
                if answer.1.is_empty() { "{}" } else { answer.1 },
            )));
            let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
            let summary = result.unwrap();
            assert_eq!((summary.sent, summary.dropped), (0, 1), "{answer:?}");
            assert!(dir.names("results").is_empty(), "{answer:?}");
            assert_eq!(state_entries(&dir), 0, "{answer:?}");
            // And the loop goes on: it asked for a new star.
            assert_eq!(fake.claim_count(), 1, "{answer:?}");
            assert_eq!(state_entries(&dir), 0, "{answer:?}");
        }
    }

    #[test]
    fn conflict_keeps_conflict_file() {
        let (dir, stub, t, _) = saved_result("conflict");
        let fake = Fake::default();
        fake.submits
            .borrow_mut()
            .push_back(Err(http(409, r#"{"error":"already_submitted"}"#)));
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().dropped, 1);
        assert_eq!(
            dir.names("results"),
            vec![format!("{}.json.conflict", t.id)]
        );
        assert_eq!(state_entries(&dir), 0);
    }

    #[test]
    fn refused_result_is_kept_as_refused() {
        let (dir, stub, t, _) = saved_result("refused");
        let fake = Fake::default();
        fake.submits.borrow_mut().push_back(Err(http(
            422,
            r#"{"error":"invalid_result","reason":"wrong_params\u001b[2J"}"#,
        )));
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().dropped, 1);
        assert_eq!(dir.names("results"), vec![format!("{}.json.refused", t.id)]);
    }

    #[test]
    fn unauthorized_stops_with_message() {
        let (dir, stub, t, _) = saved_result("unauthorized");
        let fake = Fake::default();
        fake.submits
            .borrow_mut()
            .push_back(Err(http(401, r#"{"error":"invalid_token"}"#)));
        let message = text(run_once(&fake, &stub, &settings(&dir)));
        assert!(message.contains("naturae-transits link"), "{message}");
        // Nothing is lost: the result and its entry stay for after the link.
        assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
        assert_eq!(state_entries(&dir), 1);
        assert_eq!(fake.claim_count(), 0);
    }

    #[test]
    fn engine_mismatch_exits_with_code_3() {
        let dir = TempDir::new("mismatch");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Err(http(
            409,
            r#"{"error":"engine_mismatch","engines":["transit-core 9.9.9"]}"#,
        )));
        let error = run_once(&fake, &stub, &settings(&dir)).unwrap_err();
        assert!(error.downcast_ref::<UpdateRequired>().is_some());
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Err(http(
            426,
            r#"{"error":"upgrade_required","min_protocol":2,"max_protocol":3}"#,
        )));
        let error = run_once(&fake, &stub, &settings(&dir)).unwrap_err();
        assert!(error.downcast_ref::<UpdateRequired>().is_some());
    }

    #[test]
    fn second_work_process_is_refused() {
        let dir = TempDir::new("lock");
        let dirs = Dirs::prepare(&dir.state()).unwrap();
        let _first = Lock::acquire(&dirs.root).unwrap();
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        let message = text(run_once(&fake, &stub, &settings(&dir)));
        assert!(message.contains("another"), "{message}");
        assert!(fake.calls().is_empty());
        drop(_first);
        assert!(Lock::acquire(&dirs.root).is_ok());
    }

    #[test]
    fn jobs_above_half_cores_refused() {
        assert!(check_jobs(1, 1).is_ok());
        assert!(check_jobs(1, 2).is_ok());
        assert!(check_jobs(2, 4).is_ok());
        assert!(check_jobs(8, 16).is_ok());
        let message = check_jobs(3, 4).unwrap_err().to_string();
        assert!(
            message.contains("4 cores") && message.contains("half"),
            "{message}"
        );
        assert!(check_jobs(2, 2).is_err());
        assert!(check_jobs(0, 8).is_err());
        assert!(check_jobs(17, 128).is_err());
        // The loop itself refuses too, before touching anything.
        let dir = TempDir::new("jobs");
        let mut s = settings(&dir);
        s.jobs = 10_000;
        let fake = Fake::default();
        let stub = bucket_stub(Reply::ok(fixture()));
        assert!(run_once(&fake, &stub, &s).is_err());
        assert!(fake.calls().is_empty());
        assert!(!dir.state().exists());
        s.jobs = 1;
        s.max_tasks = Some(0);
        assert!(s.check().is_err());
    }

    #[test]
    fn missing_sector_is_reported_in_submission() {
        let dir = TempDir::new("missing");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1, 2]);
        let fake = Fake::with_task(&t);
        let summary = run_once(&fake, &stub, &settings(&dir)).unwrap();
        assert_eq!(summary.sent, 1);
        let sub = &fake.submissions()[0].1;
        assert_eq!(sub.missing_sectors, vec![2]);
        assert_eq!(sub.files.len(), 1);
        assert_eq!(sub.files[0].sector, 1);
        assert_eq!(sub.report_sha256, expected().1);
    }

    // -- crash points beyond the three stages --------------------------------

    #[test]
    fn crash_after_result_written_before_stage_moved_does_not_recompute() {
        let dir = TempDir::new("crash-written");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let dirs = put_state(&dir.state(), &[entry(&t, Stage::Downloaded)]);
        put_cache(&dirs, t.id, &fixture());
        put_result(&dirs, t.id, &finished(&t));
        let fake = Fake::default();
        assert_eq!(run_once(&fake, &stub, &settings(&dir)).unwrap().sent, 1);
        // The file was sent as it was (its wall time is the marker), not remade.
        assert_eq!(fake.submissions()[0].1.wall_seconds, 123.0);
        assert!(stub.seen().is_empty());
        assert!(dir.names("cache").is_empty());
    }

    #[test]
    fn crash_after_acceptance_before_cleanup_sends_again_harmlessly() {
        // The entry is gone from the state but the file is still there.
        let dir = TempDir::new("crash-sent");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let dirs = put_state(&dir.state(), &[]);
        put_result(&dirs, t.id, &finished(&t));
        let fake = Fake::default();
        fake.submits.borrow_mut().push_back(Ok(ResultReceipt {
            status: ReceiptStatus::Duplicate,
        }));
        assert_eq!(run_once(&fake, &stub, &settings(&dir)).unwrap().sent, 1);
        assert!(dir.names("results").is_empty());
        assert_eq!(fake.claim_count(), 0);
    }

    #[test]
    fn entry_analysed_without_its_result_is_redone() {
        let dir = TempDir::new("crash-lost");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        put_state(&dir.state(), &[entry(&t, Stage::Analysed)]);
        let fake = Fake::default();
        assert_eq!(run_once(&fake, &stub, &settings(&dir)).unwrap().sent, 1);
        assert_eq!(fake.submissions()[0].1.report_sha256, expected().1);
        assert!(!stub.seen().is_empty());
    }

    #[test]
    fn changed_cache_is_downloaded_again() {
        let dir = TempDir::new("crash-tampered");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let dirs = put_state(&dir.state(), &[entry(&t, Stage::Downloaded)]);
        let mut changed = fixture();
        let mid = changed.len() / 2;
        changed[mid] ^= 0xff;
        put_cache(&dirs, t.id, &changed);
        let fake = Fake::default();
        assert_eq!(run_once(&fake, &stub, &settings(&dir)).unwrap().sent, 1);
        // The digest is that of the bucket's file, never of the changed copy.
        assert_eq!(fake.submissions()[0].1.report_sha256, expected().1);
        assert!(!stub.seen().is_empty());
    }

    #[test]
    fn damaged_state_is_set_aside_and_results_still_go() {
        let dir = TempDir::new("corrupt");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let dirs = put_state(&dir.state(), &[]);
        std::fs::write(dirs.state(), b"{not json").unwrap();
        put_result(&dirs, t.id, &finished(&t));
        let fake = Fake::default();
        assert_eq!(run_once(&fake, &stub, &settings(&dir)).unwrap().sent, 1);
        assert!(dir.state().join("state.json.corrupt").exists());
        assert_eq!(state_entries(&dir), 0);
    }

    #[test]
    fn state_of_another_version_is_not_touched() {
        let dir = TempDir::new("newer");
        let stub = bucket_stub(Reply::ok(fixture()));
        let dirs = put_state(&dir.state(), &[]);
        let newer = br#"{"version":99,"entries":[]}"#;
        std::fs::write(dirs.state(), newer).unwrap();
        let message = text(run_once(&Fake::default(), &stub, &settings(&dir)));
        assert!(message.contains("another version"), "{message}");
        assert_eq!(std::fs::read(dirs.state()).unwrap(), newer);
    }

    #[test]
    fn leftover_temporary_files_are_removed() {
        let dir = TempDir::new("temps");
        let stub = bucket_stub(Reply::ok(fixture()));
        let dirs = put_state(&dir.state(), &[]);
        std::fs::write(dirs.root.join(".state.json.0123456789abcdef.tmp"), b"half").unwrap();
        std::fs::write(dirs.results.join(".x.json.0123456789abcdef.tmp"), b"half").unwrap();
        run_loop(&Fake::default(), &stub, &settings(&dir), 1, &|| {})
            .0
            .unwrap();
        assert!(!dirs.root.join(".state.json.0123456789abcdef.tmp").exists());
        assert!(dir.names("results").is_empty());
    }

    #[test]
    fn orphan_caches_are_removed_and_other_names_left_alone() {
        let dir = TempDir::new("orphans");
        let stub = bucket_stub(Reply::ok(fixture()));
        let dirs = put_state(&dir.state(), &[]);
        put_cache(&dirs, fresh_id(), &fixture());
        run_loop(&Fake::default(), &stub, &settings(&dir), 1, &|| {})
            .0
            .unwrap();
        assert!(dir.names("cache").is_empty());
    }

    #[test]
    fn a_state_entry_that_fails_the_rules_is_given_back() {
        let dir = TempDir::new("badsaved");
        let stub = bucket_stub(Reply::ok(fixture()));
        let mut t = task(&[1]);
        t.params = "{}".into();
        put_state(&dir.state(), &[entry(&t, Stage::Claimed)]);
        let fake = Fake::default();
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert!(result.is_ok());
        assert_eq!(fake.releases(), vec![(t.id, ReleaseReason::RefusedTask)]);
        assert!(stub.seen().is_empty());
        assert_eq!(state_entries(&dir), 0);
    }

    // -- downloads that go wrong ---------------------------------------------

    #[test]
    fn bad_file_is_retried_once_then_given_back_with_a_fixed_reason() {
        let dir = TempDir::new("badfile");
        let stub = bucket_stub(Reply::ok(b"not a fits file".to_vec()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().released, 1);
        assert_eq!(fake.releases(), vec![(t.id, ReleaseReason::BadFile)]);
        assert!(fake.submissions().is_empty());
        let file_requests = stub.seen().iter().filter(|r| r.contains(NAME)).count();
        assert_eq!(file_requests, 2, "{:?}", stub.seen());
        // Not claimed again at once: a bucket that is down looks like this.
        assert_eq!(waits, vec![secs(30)]);
        assert!(dir.names("cache").is_empty());
        assert_eq!(state_entries(&dir), 0);
    }

    #[test]
    fn all_sectors_missing_releases_with_bad_file() {
        let dir = TempDir::new("allmissing");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[2]);
        let fake = Fake::with_task(&t);
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().sent, 0);
        assert_eq!(fake.releases(), vec![(t.id, ReleaseReason::BadFile)]);
        assert!(fake.submissions().is_empty());
    }

    // -- limits and interruption ----------------------------------------------

    #[test]
    fn interrupt_before_start_does_nothing() {
        let dir = TempDir::new("interrupt");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::with_task(&task(&[1]));
        let stop = AtomicBool::new(true);
        let summary = run_with(
            &fake,
            &Bucket::local(&stub.base()),
            &settings(&dir),
            &stop,
            &|_| panic!("no waiting"),
            &|d| d,
        )
        .unwrap();
        assert_eq!(summary.stopped, Stopped::Interrupted);
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn interrupt_between_steps_keeps_the_state() {
        let dir = TempDir::new("interrupt-mid");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        // The signal arrives while the star is being fetched from the bucket:
        // the sleeper never runs, so set it from the first bucket request's
        // aftermath by stopping right after the claim.
        let stop = AtomicBool::new(false);
        struct StopAfterClaim<'a>(&'a Fake, &'a AtomicBool);
        impl Coordinator for StopAfterClaim<'_> {
            fn link_start(
                &self,
                r: &transit_protocol::LinkRequest,
            ) -> Result<transit_protocol::LinkStart, ApiError> {
                self.0.link_start(r)
            }
            fn link_poll(&self, c: &str) -> Result<transit_protocol::LinkGranted, ApiError> {
                self.0.link_poll(c)
            }
            fn claim(&self, r: &ClaimRequest) -> Result<ClaimResponse, ApiError> {
                let answer = self.0.claim(r);
                self.1.store(true, Ordering::SeqCst);
                answer
            }
            fn submit(&self, id: Uuid, s: &ResultSubmission) -> Result<ResultReceipt, ApiError> {
                self.0.submit(id, s)
            }
            fn release(&self, id: Uuid, r: ReleaseReason) -> Result<(), ApiError> {
                self.0.release(id, r)
            }
            fn me(&self) -> Result<transit_protocol::MeResponse, ApiError> {
                self.0.me()
            }
            fn unlink(&self) -> Result<(), ApiError> {
                self.0.unlink()
            }
            fn upload_campaign(&self, c: &transit_protocol::CampaignFile) -> Result<(), ApiError> {
                self.0.upload_campaign(c)
            }
            fn campaign_state(&self, n: &str, s: &str) -> Result<(), ApiError> {
                self.0.campaign_state(n, s)
            }
        }
        let api = StopAfterClaim(&fake, &stop);
        let summary = run_with(
            &api,
            &Bucket::local(&stub.base()),
            &settings(&dir),
            &stop,
            &|_| panic!("no waiting"),
            &|d| d,
        )
        .unwrap();
        assert_eq!(summary.stopped, Stopped::Interrupted);
        // The claimed star is saved for the next start, untouched.
        let bytes = std::fs::read(dir.state().join("state.json")).unwrap();
        let state: State = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(state.entries.len(), 1);
        assert_eq!(state.entries[0].task.id, t.id);
        assert_eq!(state.entries[0].stage, Stage::Claimed);
        assert!(stub.seen().is_empty());
        // And the next start finishes it.
        let fake = Fake::default();
        assert_eq!(run_once(&fake, &stub, &settings(&dir)).unwrap().sent, 1);
    }

    #[test]
    fn compute_switched_off_stops_the_loop_plainly() {
        // An unknown path and an unknown assignment look the same: 404.
        for body in [r#"{"error":"not_found"}"#, "{}"] {
            let dir = TempDir::new("off");
            let stub = bucket_stub(Reply::ok(fixture()));
            let fake = Fake::default();
            fake.claims.borrow_mut().push_back(Err(http(404, body)));
            let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 5, &|| {});
            let summary = result.unwrap();
            assert_eq!(summary.stopped, Stopped::ComputeOff);
            assert!(waits.is_empty());
            assert!(fake.releases().is_empty());
        }
    }

    #[test]
    fn max_tasks_stops_after_that_many() {
        let dir = TempDir::new("max");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        for _ in 0..3 {
            fake.give(&task(&[1]));
        }
        let mut s = settings(&dir);
        s.once = false;
        s.max_tasks = Some(2);
        let summary = run_once(&fake, &stub, &s).unwrap();
        assert_eq!((summary.sent, summary.stopped), (2, Stopped::Limit));
        assert_eq!(fake.claim_count(), 2);
    }

    #[test]
    fn once_beats_a_larger_max_tasks() {
        let dir = TempDir::new("once-max");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        for _ in 0..3 {
            fake.give(&task(&[1]));
        }
        let mut s = settings(&dir);
        s.max_tasks = Some(5);
        assert_eq!(run_once(&fake, &stub, &s).unwrap().sent, 1);
        assert_eq!(fake.claim_count(), 1);
    }

    #[test]
    fn idle_loop_waits_instead_of_spinning() {
        let dir = TempDir::new("idle");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        let mut s = settings(&dir);
        s.once = false;
        let (_, waits) = run_loop(&fake, &stub, &s, 3, &|| {});
        assert_eq!(waits.len(), 3);
        assert!(waits.iter().all(|w| *w >= secs(30)));
        // One claim per wait, nothing more.
        assert_eq!(fake.claim_count(), 3);
    }

    // -- what is stored and what is sent -------------------------------------

    #[test]
    fn state_files_are_private_and_hold_no_token() {
        let dir = TempDir::new("private");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        fake.submits
            .borrow_mut()
            .push_back(Err(ApiError::Network("down".into())));
        let seen = RefCell::new(Vec::<String>::new());
        let root = dir.state();
        let look = || {
            // While a result waits, everything on disk is scanned.
            let mut stack = vec![root.clone()];
            while let Some(path) = stack.pop() {
                for e in std::fs::read_dir(&path).unwrap().flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.file_name().is_some_and(|n| n != "lock") {
                        let bytes = std::fs::read(&p).unwrap();
                        let body = String::from_utf8_lossy(&bytes).into_owned();
                        assert!(!body.contains("nct_"), "{}", p.display());
                        seen.borrow_mut().push(p.display().to_string());
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let mode = std::fs::metadata(&p).unwrap().permissions().mode();
                            assert_eq!(mode & 0o077, 0, "{} mode {mode:o}", p.display());
                        }
                    }
                }
            }
        };
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 5, &look);
        assert_eq!(result.unwrap().sent, 1);
        let seen = seen.into_inner();
        assert!(seen.iter().any(|p| p.ends_with("state.json")), "{seen:?}");
        assert!(
            seen.iter()
                .any(|p| p.ends_with(".json") && p.contains("results"))
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&root).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "state dir mode {mode:o}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        use std::os::unix::fs::symlink;
        let stub = bucket_stub(Reply::ok(fixture()));
        // The state directory itself.
        let dir = TempDir::new("link-dir");
        let victim = dir.0.join("victim");
        std::fs::create_dir_all(&victim).unwrap();
        symlink(&victim, dir.state()).unwrap();
        assert!(run_once(&Fake::default(), &stub, &settings(&dir)).is_err());
        assert_eq!(std::fs::read_dir(&victim).unwrap().count(), 0);
        // state.json.
        let dir = TempDir::new("link-state");
        let dirs = put_state(&dir.state(), &[]);
        let target = dir.0.join("elsewhere.json");
        std::fs::write(&target, br#"{"version":1,"entries":[]}"#).unwrap();
        std::fs::remove_file(dirs.state()).unwrap();
        symlink(&target, dirs.state()).unwrap();
        assert!(run_once(&Fake::default(), &stub, &settings(&dir)).is_err());
        assert_eq!(
            std::fs::read(&target).unwrap(),
            br#"{"version":1,"entries":[]}"#
        );
        // A result file that is a link is never sent.
        let dir = TempDir::new("link-result");
        let dirs = put_state(&dir.state(), &[]);
        let t = task(&[1]);
        let real = dir.0.join("real.json");
        std::fs::write(&real, serde_json::to_vec(&finished(&t)).unwrap()).unwrap();
        symlink(&real, dirs.result(t.id)).unwrap();
        let fake = Fake::default();
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert!(result.is_ok());
        assert!(fake.submissions().is_empty());
        assert!(real.exists());
    }

    // -- over the wire, against a local coordinator ---------------------------

    fn coordinator_stub(task: &Task, extra: Vec<(String, Reply)>) -> Stub {
        let claim = serde_json::to_string(&ClaimResponse {
            task: Some(task.clone()),
            retry_after: None,
        })
        .unwrap();
        let mut routes: HashMap<String, Vec<Reply>> = HashMap::from([
            (
                "/api/v1/compute/tasks/claim".to_string(),
                vec![
                    Reply::ok(claim),
                    Reply::ok(r#"{"task":null,"retry_after":900}"#),
                ],
            ),
            (
                format!("/api/v1/compute/tasks/{}/result", task.id),
                vec![Reply::ok(r#"{"status":"accepted"}"#)],
            ),
        ]);
        for (path, reply) in extra {
            routes.insert(path, vec![reply]);
        }
        Stub::start_sequences(routes)
    }

    #[test]
    fn submission_holds_only_protocol_fields_over_http() {
        let dir = TempDir::new("http");
        let bucket = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let site = coordinator_stub(&t, Vec::new());
        let api = crate::api::HttpCoordinator::new(&site.base(), Some(TOKEN.to_string())).unwrap();
        let summary = run_once(&api, &bucket, &settings(&dir)).unwrap();
        assert_eq!(summary.sent, 1);
        let seen = site.requests();
        assert_eq!(seen.len(), 2, "{:?}", site.seen());
        for request in &seen {
            assert_eq!(
                request.header("authorization"),
                Some(format!("Bearer {TOKEN}").as_str())
            );
            assert_eq!(request.header(transit_protocol::PROTOCOL_HEADER), Some("1"));
        }
        let body: serde_json::Value = serde_json::from_slice(&seen[1].body).unwrap();
        let mut keys: Vec<&str> = body
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "client",
                "files",
                "missing_sectors",
                "report",
                "report_sha256",
                "wall_seconds"
            ]
        );
        let raw = String::from_utf8_lossy(&seen[1].body);
        assert!(!raw.contains(&dir.0.display().to_string()));
        assert!(!raw.contains("nct_"));
        let file = &body["files"][0];
        let mut file_keys: Vec<&str> = file
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        file_keys.sort_unstable();
        assert_eq!(file_keys, vec!["bytes", "key", "sector", "sha256"]);
        assert_eq!(body["report_sha256"], expected().1.as_str());
    }

    #[test]
    fn release_over_http_is_a_fixed_code_without_paths() {
        let dir = TempDir::new("http-release");
        let bucket = bucket_stub(Reply::ok(b"garbage".to_vec()));
        let t = task(&[1]);
        let site = coordinator_stub(
            &t,
            vec![(
                format!("/api/v1/compute/tasks/{}/release", t.id),
                Reply::ok("{}"),
            )],
        );
        let api = crate::api::HttpCoordinator::new(&site.base(), Some(TOKEN.to_string())).unwrap();
        let (result, _) = run_loop(&api, &bucket, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().released, 1);
        let release = site
            .requests()
            .into_iter()
            .find(|r| r.target.ends_with("/release"))
            .expect("a release");
        assert_eq!(
            String::from_utf8_lossy(&release.body),
            r#"{"reason":"bad_file"}"#
        );
        for request in site.requests() {
            let body = String::from_utf8_lossy(&request.body).into_owned();
            assert!(!body.contains(&dir.0.display().to_string()), "{body}");
            assert!(!body.contains("127.0.0.1"), "{body}");
        }
    }

    #[test]
    fn real_404_body_is_told_apart_by_where_it_comes_from() {
        // The site answers an unknown path and an unknown assignment with the
        // same body. A 404 on the result drops that result and the loop goes
        // on; a 404 on the claim means computing is off, and the loop stops.
        let (dir, bucket, t, _) = saved_result("http-404");
        let not_found = || Reply::new(404, r#"{"error":"not_found"}"#);
        let site = Stub::start(HashMap::from([
            (
                format!("/api/v1/compute/tasks/{}/result", t.id),
                not_found(),
            ),
            ("/api/v1/compute/tasks/claim".to_string(), not_found()),
        ]));
        let api = crate::api::HttpCoordinator::new(&site.base(), Some(TOKEN.to_string())).unwrap();
        let mut s = settings(&dir);
        s.once = false;
        let (result, waits) = run_loop(&api, &bucket, &s, 5, &|| {});
        let summary = result.unwrap();
        assert_eq!((summary.dropped, summary.sent), (1, 0));
        assert_eq!(summary.stopped, Stopped::ComputeOff);
        assert!(waits.is_empty());
        assert!(dir.names("results").is_empty());
        assert_eq!(site.seen().len(), 2, "{:?}", site.seen());
    }
}
