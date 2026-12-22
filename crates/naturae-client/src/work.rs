//! The `work` loop: takes stars from the coordinator, downloads their light
//! curves, runs the engine and sends the report back.
//!
//! What survives a crash, and where (all under the state directory, which
//! holds no token):
//!
//! * `state.json`: the assignments this computer holds, how far each got
//!   ([`Stage`]), how many analyses each started and how often the site
//!   answered 404 to its result, and a fingerprint of the token they were
//!   claimed with. Written whole to a fresh temporary file and renamed.
//! * `results/<assignment>.json`: a finished [`ResultSubmission`], written
//!   the same way *before* the stage moves to `Analysed`. An entry with a
//!   result file is never analysed again. Only a result whose assignment the
//!   state holds is sent; any other is kept aside as `.orphan`.
//! * `cache/<assignment>/`: the downloaded light curves of a task that is
//!   not yet analysed. Resuming re-reads them and checks their SHA-256 against
//!   the digests the state recorded; a file that differs is downloaded again.
//! * `claim.json`: written and flushed before a claim goes out, with the
//!   claim's key (a random UUID the site stores with the assignment), and
//!   removed once its answer is dealt with (a new assignment is in
//!   `state.json` first). A claim that got no answer (the network, a gateway
//!   error) keeps it, and the next claim is sent with the same key: the site
//!   answers the same key with the same assignment while it is live, so a
//!   lost answer costs nothing. One left at start, with no entry added
//!   since, means the program stopped around a claim: the next claim is sent
//!   with its key, so the star comes back here; then the stars the site
//!   lists as held by this computer (`me.live`) that the state does not hold
//!   are given back. See `NOTES.md` next to this file.
//!
//! When the site answers that computing is switched off (404 on a claim, or
//! on the computer's own counts), a run with `--once`, `--max-tasks` or
//! `--no-wait` ends (exit 0, work kept). Any other run waits: it says so once,
//! then asks only for the computer's counts after a long, jittered wait that
//! doubles up to an hour, never sending or claiming meanwhile, and goes on by
//! itself when the site answers again.
//!
//! An entry leaves the state *before* its result file is deleted, so a crash
//! between the two leaves a file without an entry, which is kept aside, never
//! sent twice. A 404 to a result (an unknown assignment, or computing switched
//! off: the site answers both alike) keeps it; it is dropped only after
//! repeated 404s while claims succeed. An analysis that panics, or that two
//! runs started without finishing, gives the star back after two attempts.
//!
//! Claims are spaced (a floor that grows while tasks end without a result
//! sent) and failures back off, so a coordinator that hands out useless tasks
//! cannot make the loop spin.
//!
//! Local files are never followed through links (`fetch::open_regular`); the
//! state directory must belong to this user and be closed to others' writes,
//! and its directories are made `0700` and its files `0600` (on Unix); it is
//! locked while a loop runs. A folder that holds other files and is not a
//! state directory is refused, and only names of the exact shapes this
//! program writes are ever deleted. Nothing from the server becomes a path:
//! directory names are assignment ids this program parsed, file names are
//! light-curve keys it validated for the task's own TIC and sector.
//!
//! What goes to the coordinator is only what the protocol defines: the report,
//! its digest, the file digests, the client info; a release carries a fixed
//! reason code. Local paths and error texts are printed on the volunteer's
//! screen and nowhere else.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use transit_protocol::{
    ClaimRequest, ErrorCode, FileDigest, ReceiptStatus, Refusal, ReleaseReason, ResultSubmission,
    Task, TaskSpec, check_submission, parse_envelope, sha256_hex, valid_light_curve_key,
};
use uuid::Uuid;

use crate::api::{ApiError, Coordinator, UpdateRequired, classify_stop, client_info, plain};
use crate::events::{
    DropCause, Event, GiveBackCause, LoopError, ReceiptKind, TaskBrief, WaitReason, minutes,
    plural, star,
};
use crate::fetch::{self, Bucket, Limits};
use crate::searches::{self, Input};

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
/// A result the site answers 404 is dropped only once it was refused that
/// way this many times, and the site said after the last of them that
/// computing is on (see `Worker::settle_unknown`).
const NOT_FOUND_DROP: u32 = 3;
/// Shortest time between two claims, in seconds, whatever their outcome. It
/// doubles with each task in a row that ends without a result sent, up to
/// [`MAX_CLAIM_GAP`].
const MIN_CLAIM_GAP: u64 = 5;
const MAX_CLAIM_GAP: u64 = 900;
/// Analyses started for one task (counting those a crash or a kill cut
/// short) before it is given back.
const MAX_ATTEMPTS: u32 = 2;
/// Downloads tried for one task before it is given back as a bad file.
const DOWNLOAD_ATTEMPTS: u32 = 2;
/// While computing is switched off on the site (a run without a limit), the
/// site is asked again after a wait that starts here and doubles up to the
/// cap, in seconds; the jitter takes off up to half of each wait.
const PAUSE_FIRST: u64 = 300;
const PAUSE_CAP: u64 = 3600;
/// The record of a claim on its way (see [`ClaimIntent`]).
const INTENT_FILE: &str = "claim.json";
/// Largest claim record read.
const MAX_INTENT_BYTES: u64 = 64 << 10;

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
    /// Times the site answered 404 to this result.
    #[serde(default)]
    pub not_found: u32,
    /// Analyses started for this task (recorded before each starts).
    #[serde(default)]
    pub attempts: u32,
}

/// `state.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub entries: Vec<Entry>,
    /// The fingerprint of the token the entries were claimed with (not the
    /// token: eight hex digits of its SHA-256).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

impl State {
    fn empty() -> Self {
        Self {
            version: STATE_VERSION,
            entries: Vec::new(),
            owner: None,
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
    /// End instead of waiting when the site has no star to give (or has
    /// computing switched off).
    pub no_wait: bool,
    /// The waits while computing is switched off on the site.
    pub pause: Pause,
    /// The directory holding `state.json`, `cache/`, `results/` and `lock`.
    pub state_dir: PathBuf,
    /// [`token_fingerprint`](crate::api::token_fingerprint) of the token in
    /// use: results made under another token are not sent with this one.
    pub owner: Option<String>,
}

/// How long a run without a limit waits, while computing is switched off on
/// the site, before asking again: `first` seconds, doubling up to `cap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pause {
    pub first: u64,
    pub cap: u64,
}

impl Default for Pause {
    fn default() -> Self {
        Self {
            first: PAUSE_FIRST,
            cap: PAUSE_CAP,
        }
    }
}

/// The wait before the `n`-th question while paused: the doubling wait,
/// less up to half of it (`jitter(d)` is in `0..=d`), at least a second.
fn pause_seconds(pause: Pause, n: u32, jitter: &dyn Fn(u64) -> u64) -> u64 {
    let shift = n.saturating_sub(1).min(20);
    let full = pause.first.saturating_mul(1 << shift).min(pause.cap);
    let half = full / 2;
    (full - half + jitter(half).min(half)).max(1)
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
        if self.pause.first == 0 || self.pause.cap < self.pause.first {
            bail!("the pause must be at least a second, its cap no shorter");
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
    // On Windows the roaming folder would copy the work between computers.
    let base = if cfg!(windows) {
        dirs.data_local_dir()
    } else {
        dirs.data_dir()
    };
    Ok(base.join(if verifier { "verify" } else { "work" }))
}

/// Why the loop ended without an error.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// `--once` or `--max-tasks` reached.
    #[default]
    Limit,
    /// Ctrl-C (or a termination signal).
    Interrupted,
    /// The site answered 404 to a claim (or, when no star may be asked for,
    /// to the computer's own counts): computing is switched off there. Only
    /// a run with a limit (`--once`, `--max-tasks`) or `--no-wait` ends so;
    /// any other waits until computing is back.
    ComputeOff,
    /// `--no-wait`, and the site had no star to give.
    NoWork,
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
    /// Stars analysed by this run (their results written to disk).
    pub analysed: u64,
    /// Results on disk still waiting to be sent when the run ended.
    pub waiting: usize,
    /// The previous run stopped while a claim was on its way, and nothing
    /// shows what it brought (see [`ClaimIntent`]).
    pub lost_claim: bool,
    pub stopped: Stopped,
}

/// `claim.json`: written (and flushed to disk) before a claim is sent, and
/// removed once its answer is dealt with. One found at start means the
/// program stopped around a claim. If no entry was added since (none that
/// is not in `held`), the site may have handed out a star this computer does
/// not know of: the claim is sent again with `key`, which brings it back;
/// a record without a key (an older version) cannot, and the stars the site
/// lists as held are given back instead. See `NOTES.md`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ClaimIntent {
    /// When the claim went out (Unix seconds).
    at: i64,
    /// The assignments held when it went out.
    held: Vec<Uuid>,
    /// The claim's key (absent in records of older versions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<Uuid>,
}

/// The line `work` ends with, for the volunteer: what this run did and
/// what is still waiting on this computer.
pub fn closing_line(summary: &Summary) -> String {
    let waiting = match summary.waiting {
        0 => "nothing is waiting to be sent".to_string(),
        n => format!(
            "{} waiting to be sent (at the next start of `naturae work`)",
            plural(n, "result is", "results are")
        ),
    };
    format!(
        "This run: {} analysed, {} sent; {waiting}.",
        plural(
            usize::try_from(summary.analysed).unwrap_or(usize::MAX),
            "star",
            "stars"
        ),
        plural(
            usize::try_from(summary.sent).unwrap_or(usize::MAX),
            "result",
            "results"
        ),
    )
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
    let Some(search) = searches::for_engine(&task.engine) else {
        return Err(Refused::Engine(plain(&task.engine)));
    };
    if task.params != (search.params)() {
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

/// A task is run only if it is valid, for the engine of one of this
/// build's searches, with that search's own default parameters (byte for
/// byte, decision D5) and a plausible deadline.
#[cfg_attr(not(test), allow(dead_code))]
pub fn accept_task(task: &Task) -> Result<(), String> {
    check_task(task, true).map_err(|r| match r {
        Refused::Engine(engine) => {
            format!(
                "it needs engine {engine}, this program has {}",
                searches::engines()
            )
        }
        Refused::Other(why) => why,
    })
}

// ---------------------------------------------------------------------------
// Local files

/// Writes `bytes` as `dir/name` through a fresh temporary file (never
/// through a link, private on Unix), flushed and renamed over the target.
pub fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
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

/// Opens `path` to write to in place (a lock, a file added to line by
/// line): made if missing, for this user only, never through a link at its
/// last component, never waiting on a FIFO; what is open must be a regular
/// file.
pub fn open_private(path: &Path, append: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create(true);
    if append {
        options.append(true);
    } else {
        options.write(true).truncate(false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(not(unix))]
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        bail!("{} is a symbolic link; refusing to use it", path.display());
    }
    let file = options
        .open(path)
        .with_context(|| format!("opening {} (links are not followed)", path.display()))?;
    let meta = file
        .metadata()
        .with_context(|| format!("reading {}", path.display()))?;
    if !meta.file_type().is_file() {
        bail!("{} is not a regular file", path.display());
    }
    Ok(file)
}

/// Whether a directory with `mode`, owned by `uid`, may hold the state of
/// a process running as `euid`: its own, and nobody else may write to it.
#[cfg(unix)]
fn dir_is_private(mode: u32, uid: u32, euid: u32) -> bool {
    uid == euid && mode & 0o022 == 0
}

/// Errors unless `path` is a real directory (not a link) that, on Unix,
/// belongs to this user and that nobody else can write to; then makes it
/// `0700`.
fn check_ours(path: &Path) -> Result<()> {
    check_ours_hinted(
        path,
        "Use a folder of your own (--state-dir), or run `chmod 700` on it",
    )
}

/// As the state folder is checked, for a folder of another program of
/// ours (the desktop app's own): a real directory, this user's, that nobody
/// else can write to; then made `0700`.
pub fn check_private_dir(path: &Path) -> Result<()> {
    check_ours_hinted(path, "Run `chmod 700` on it")
}

fn check_ours_hinted(path: &Path, hint: &str) -> Result<()> {
    let meta =
        std::fs::symlink_metadata(path).with_context(|| format!("reading {}", path.display()))?;
    if !meta.file_type().is_dir() {
        bail!(
            "{} is not a directory (a link?); refusing to use it",
            path.display()
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: geteuid has no preconditions and cannot fail.
        let euid = unsafe { libc::geteuid() };
        if !dir_is_private(meta.mode(), meta.uid(), euid) {
            bail!(
                "{} belongs to another user or can be changed by other users (mode {:o}); \
                 refusing to use it. {hint}",
                path.display(),
                meta.mode() & 0o777
            );
        }
        if meta.mode() & 0o777 != 0o700 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
                .with_context(|| format!("making {} private", path.display()))?;
        }
    }
    #[cfg(not(unix))]
    let _ = hint;
    Ok(())
}

/// Creates `path` (private on Unix) and refuses a link in its place, or a
/// directory that is not this user's alone.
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
    check_ours(path)
}

/// Names a state directory holds; any other name, with neither `state.json`
/// nor `lock`, means the folder is something else.
const OWN_NAMES: [&str; 6] = [
    "state.json",
    "lock",
    "cache",
    "results",
    "state.json.corrupt",
    INTENT_FILE,
];

/// Refuses an existing folder that holds files but is not a state directory:
/// its files would be read, and some removed, as if they were ours.
fn refuse_foreign(root: &Path) -> Result<()> {
    let names: Vec<String> = std::fs::read_dir(root)
        .with_context(|| format!("reading {}", root.display()))?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let marked = names.iter().any(|n| n == "state.json" || n == "lock");
    if marked || names.iter().all(|n| OWN_NAMES.contains(&n.as_str())) {
        return Ok(());
    }
    bail!(
        "{} is not a state directory of naturae: it holds other files and no \
         state.json. Choose a new or empty folder with --state-dir.",
        root.display()
    )
}

/// The files of one state directory.
struct Dirs {
    root: PathBuf,
    cache: PathBuf,
    results: PathBuf,
}

impl Dirs {
    fn prepare(root: &Path) -> Result<Self> {
        if std::fs::symlink_metadata(root).is_ok() {
            check_ours(root)?;
            refuse_foreign(root)?;
        }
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
            Err(std::fs::TryLockError::WouldBlock) => Err(LoopError::Busy.into_anyhow()),
            Err(std::fs::TryLockError::Error(e)) => {
                Err(e).with_context(|| format!("locking {}", path.display()))
            }
        }
    }
}

/// Whether `name` is a temporary file of [`write_atomic`]:
/// `.<name>.<16 lowercase hex digits>.tmp`.
fn is_our_temp(name: &str) -> bool {
    name.strip_prefix('.')
        .and_then(|n| n.strip_suffix(".tmp"))
        .and_then(|n| n.rsplit_once('.'))
        .is_some_and(|(stem, token)| {
            !stem.is_empty()
                && token.len() == 16
                && token
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Removes leftovers of an interrupted atomic write in `dir`: regular files
/// named as [`is_our_temp`] says, and nothing else.
fn remove_temps(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if is_our_temp(name) && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Renames `path` to `path` + `.suffix` (replacing an older one) and keeps
/// at most [`MAX_KEPT`] files with that suffix in the directory.
fn keep_aside(path: &Path, suffix: &str) -> Result<()> {
    let mut kept = path.as_os_str().to_os_string();
    kept.push(".");
    kept.push(suffix);
    std::fs::rename(path, PathBuf::from(kept))
        .with_context(|| format!("setting {} aside as .{suffix}", path.display()))?;
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    let ending = format!(".{suffix}");
    let mut aside: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.ends_with(&ending) && e.file_type().is_ok_and(|t| t.is_file())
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
    Ok(())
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
    /// Shared with the `Downloaded` event: the front end gets the very bytes.
    data: Arc<[u8]>,
}

/// Why an analysis produced nothing to send.
enum Failure {
    /// The engine refused the files.
    Engine(String),
    /// The submission failed the protocol's own check: a bug in this program.
    Check(&'static str, Box<ResultSubmission>),
    /// The engine panicked.
    Panic,
}

/// The submission and its number of signals, or why there is none.
type Analysed = Result<(ResultSubmission, usize), Failure>;

/// An engine put in place of the searches' own ([`Hooks::engine`]): the
/// files of one task in, the canonical report out (or why there is none).
pub type Engine = Arc<dyn Fn(&[&[u8]]) -> Result<String, String> + Send + Sync>;

/// Runs the engine of the task's search (or `engine`, when one is given)
/// on `loaded` and builds the submission, checked against the task the way
/// the server will check it.
fn analyse(engine: Option<&Engine>, task: &Task, missing: &[u16], loaded: &[Loaded]) -> Analysed {
    let slices: Vec<&[u8]> = loaded.iter().map(|l| &*l.data).collect();
    let started = Instant::now();
    let json = match (engine, searches::for_engine(&task.engine)) {
        (Some(engine), _) => engine(&slices),
        (None, Some(search)) => (search.run)(&slices),
        // Tasks are checked when they are taken and when they are read
        // back, so this one was accepted by a search that is here.
        (None, None) => Err(format!("no engine {} here", plain(&task.engine))),
    }
    .map_err(Failure::Engine)?;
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
        // Every file read but no sector analysed: not a result, a bad file.
        Err(Refusal::NoSectors) => Err(Failure::Engine("no sector could be analysed".into())),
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
    /// 410: the assignment is over.
    Gone,
    /// 404: an unknown assignment, or computing switched off (the site
    /// answers both the same way).
    NotFound,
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
        (404, _) => Class::NotFound,
        (410, _) => Class::Gone,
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

/// A fresh claim key: a random UUID (version 4) from the standard library's
/// randomly keyed hasher, so no other source of randomness is needed. It only
/// has to differ from this computer's other keys.
fn new_claim_key() -> Uuid {
    use std::hash::{BuildHasher, Hash, Hasher, RandomState};
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut bytes = [0u8; 16];
    for half in bytes.chunks_mut(8) {
        let mut h = RandomState::new().build_hasher();
        SystemTime::now().hash(&mut h);
        std::process::id().hash(&mut h);
        NEXT.fetch_add(1, Ordering::Relaxed).hash(&mut h);
        half.copy_from_slice(&h.finish().to_le_bytes());
    }
    uuid::Builder::from_random_bytes(bytes).into_uuid()
}

/// A random number in `0..=max` (std only).
fn random_upto(max: u64) -> u64 {
    use std::hash::{BuildHasher, Hasher, RandomState};
    if max == 0 {
        return 0;
    }
    RandomState::new().build_hasher().finish() % (max + 1)
}

/// Longest one analysis may run before the program stops (the attempt is
/// recorded first, so the next start counts it).
pub const ANALYSIS_LIMIT: Duration = Duration::from_secs(2 * 3600);

/// The error of an analysis that ran past [`ANALYSIS_LIMIT`]: its own
/// type, so that a program around the loop can tell it from the others
/// (a clock that counted a sleep can cause it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisOverrun {
    /// The stars in hand, as "1, TIC 2".
    pub tics: String,
    pub limit: Duration,
}

impl std::fmt::Display for AnalysisOverrun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the analysis of TIC {} has run for more than {}: stopping the program. \
             The attempt is recorded; a star whose analysis does not finish twice is \
             given back at the next start.",
            self.tics,
            minutes(self.limit.as_secs())
        )
    }
}

impl std::error::Error for AnalysisOverrun {}

/// What the loop needs from the outside, so that tests choose the time.
pub struct Hooks<'a> {
    /// Pauses; should return early when `stop` is set.
    pub sleeper: &'a dyn Fn(Duration),
    /// `jitter(d)` is a number of seconds in `0..=d`.
    pub jitter: &'a dyn Fn(u64) -> u64,
    /// The time, as the sleeper moves it.
    pub now: &'a dyn Fn() -> Instant,
    /// An engine to run in place of the one of each task's search (tests);
    /// `None` in the programs.
    pub engine: Option<Engine>,
    /// See [`ANALYSIS_LIMIT`].
    pub analysis_limit: Duration,
    /// Told everything the loop does, on the loop's own thread, in order.
    /// It must not block: the loop waits for it.
    pub observer: &'a dyn Fn(&Event),
    /// Run at the start of each analysis thread (for example to lower its
    /// priority).
    pub thread_start: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// The observer of the command line: each event's line on standard error.
pub fn print_line(event: &Event) {
    if let Some(line) = event.line() {
        eprintln!("{line}");
    }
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
    let hooks = Hooks {
        sleeper,
        jitter: &random_upto,
        now: &Instant::now,
        engine: None,
        analysis_limit: ANALYSIS_LIMIT,
        observer: &print_line,
        thread_start: None,
    };
    run_with(api, bucket, s, stop, &hooks).map_err(LoopError::into_anyhow)
}

/// [`run`] with the time, the engine and the observer chosen by the caller,
/// and a typed error.
pub fn run_with(
    api: &dyn Coordinator,
    bucket: &Bucket,
    s: &Settings,
    stop: &AtomicBool,
    hooks: &Hooks<'_>,
) -> Result<Summary, LoopError> {
    run_inner(api, bucket, s, stop, hooks).map_err(LoopError::from_anyhow)
}

fn run_inner(
    api: &dyn Coordinator,
    bucket: &Bucket,
    s: &Settings,
    stop: &AtomicBool,
    hooks: &Hooks<'_>,
) -> Result<Summary> {
    s.check()?;
    let dirs = Dirs::prepare(&s.state_dir)?;
    let _lock = Lock::acquire(&dirs.root)?;
    let mut pool = rayon::ThreadPoolBuilder::new().num_threads(s.jobs);
    if let Some(start) = &hooks.thread_start {
        let start = Arc::clone(start);
        pool = pool.start_handler(move |_| start());
    }
    let pool = pool.build().context("starting the analysis threads")?;
    let mut worker = Worker {
        api,
        bucket,
        s,
        stop,
        hooks,
        dirs,
        pool,
        state: State::empty(),
        held: HashMap::new(),
        summary: Summary::default(),
        last_claim: None,
        barren: 0,
        pending_key: None,
        check_live: false,
    };
    worker.recover()?;
    worker.tell(Event::Recovered {
        held: worker.state.entries.len(),
        waiting: worker.pending_results().len(),
        lost_claim: worker.summary.lost_claim,
    });
    if worker.check_live {
        worker.give_back_unknown()?;
    }
    let outcome = worker.turns();
    // Whatever happened, the state on disk is the state in memory.
    let saved = worker.save();
    worker.summary.waiting = worker.pending_results().len();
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
    /// The result of this assignment was kept back (answered 404): back off
    /// after this turn, but first find out whether computing is on.
    held: Option<Uuid>,
    /// The site answered a claim this turn, so computing is on there now
    /// (results are sent before stars are asked for: the answer is newer
    /// than any 404 of this turn).
    answered: bool,
    /// The longest `Retry-After` an error carried.
    retry_after: Option<u32>,
    /// Why the first failure of this turn happened.
    why: Option<WaitReason>,
    /// The server said there is nothing to do, and when to ask again.
    idle: Option<u64>,
}

impl Turn {
    fn worked(&mut self) {
        self.progress = true;
        self.worked = true;
    }

    fn fail(&mut self, why: WaitReason, retry_after: Option<u32>) {
        self.failed = true;
        self.retry_after = self.retry_after.max(retry_after);
        self.why.get_or_insert(why);
    }
}

struct Worker<'a> {
    api: &'a dyn Coordinator,
    bucket: &'a Bucket,
    s: &'a Settings,
    stop: &'a AtomicBool,
    hooks: &'a Hooks<'a>,
    dirs: Dirs,
    pool: rayon::ThreadPool,
    state: State,
    /// Downloaded bytes of this run, so the analysis uses the very bytes
    /// that were checked and hashed.
    held: HashMap<Uuid, Vec<Loaded>>,
    summary: Summary,
    /// When the last claim went out.
    last_claim: Option<Instant>,
    /// Tasks in a row that ended without a result sent (given back or dropped).
    barren: u32,
    /// The key of a claim whose answer never came (the network, or a crash
    /// of an earlier run): the next claim is sent with it again, so a star
    /// the site handed out then comes back here instead of a new one.
    pending_key: Option<Uuid>,
    /// The previous run stopped around a claim whose record has no key (an
    /// older version): the stars the site counts as held by this computer
    /// are checked at start (see [`Worker::give_back_unknown`]).
    check_live: bool,
}

impl Worker<'_> {
    /// Tells the observer.
    fn tell(&self, event: Event) {
        (self.hooks.observer)(&event);
    }

    /// Tells the observer a line that has no event of its own.
    fn note(&self, line: &str) {
        self.tell(Event::Note(line.to_string()));
    }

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

    /// The shortest time from the last claim to the next.
    fn claim_gap(&self) -> Duration {
        let factor = 1u64 << self.barren.min(16);
        Duration::from_secs(MIN_CLAIM_GAP.saturating_mul(factor).min(MAX_CLAIM_GAP))
    }

    /// Waits until the next claim may go out. False if the loop is stopping.
    fn pace_claim(&mut self) -> bool {
        if let Some(last) = self.last_claim {
            let since = (self.hooks.now)().saturating_duration_since(last);
            let gap = self.claim_gap();
            if since < gap {
                (self.hooks.sleeper)(gap - since);
            }
        }
        if self.stopping() {
            return false;
        }
        self.last_claim = Some((self.hooks.now)());
        true
    }

    /// A result is dropped: it counts, and the next claim waits longer.
    fn dropped(&mut self) {
        self.summary.dropped += 1;
        self.barren = self.barren.saturating_add(1);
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
        let mut loaded = self.load_state()?;
        self.check_intent(&loaded);
        if let (Some(mine), Some(theirs)) = (&self.s.owner, &loaded.owner)
            && mine != theirs
        {
            self.note(&format!(
                "the work in {} was taken with another connection (another account or an \
                 earlier link of this computer); its results are kept aside as .foreign and \
                 not sent with this one",
                self.dirs.root.display()
            ));
            for (_, path) in self.pending_results() {
                keep_aside(&path, "foreign")?;
            }
            loaded.entries.clear();
        }
        self.state.owner = self.s.owner.clone().or(loaded.owner);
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
                self.tell(Event::GaveBack {
                    id,
                    tic: entry.task.tic,
                    reason: ReleaseReason::RefusedTask,
                    why: GiveBackCause::SavedTaskRefused(why),
                });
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

    /// Says so if the previous run stopped while a claim was on its way and
    /// nothing shows what it brought; then forgets the record.
    fn check_intent(&mut self, loaded: &State) {
        let path = self.dirs.root.join(INTENT_FILE);
        if std::fs::symlink_metadata(&path).is_err() {
            return;
        }
        let intent = fetch::read_regular_file(&path, MAX_INTENT_BYTES)
            .ok()
            .and_then(|b| serde_json::from_slice::<ClaimIntent>(&b).ok());
        let saved = intent.as_ref().is_some_and(|intent| {
            loaded
                .entries
                .iter()
                .any(|e| !intent.held.contains(&e.task.id))
        });
        if !saved {
            let when = intent.as_ref().map_or_else(String::new, |i| {
                format!(
                    " ({} ago)",
                    minutes(u64::try_from(unix_now().saturating_sub(i.at)).unwrap_or(0))
                )
            });
            if let Some(key) = intent.and_then(|i| i.key) {
                // The site keeps the claim under its key: asking again with
                // it brings back the star it handed out, if any. The record
                // stays until that answer comes.
                self.note(&format!(
                    "The last run stopped while it was asking naturae.wiki for a star{when}; \
                     asking again with the same request, so a star the site handed out then \
                     comes back to this computer."
                ));
                self.pending_key = Some(key);
                return;
            }
            // A record without a key (an older version): the star cannot be
            // asked for again, so the stars the site lists are checked.
            self.check_live = true;
            self.note(&format!(
                "The last run stopped while it was asking naturae.wiki for a star{when}. If \
                 the site handed one out and lists it, it is given back now; a site that does \
                 not list it keeps it reserved for this computer until its deadline (usually \
                 two days), and then it goes to another volunteer. Nothing is lost and there \
                 is nothing to do."
            ));
            self.summary.lost_claim = true;
        }
        let _ = std::fs::remove_file(&path);
    }

    /// Writes the record of a claim about to go out, flushed to disk.
    fn write_intent(&self, key: Uuid) -> Result<()> {
        let intent = ClaimIntent {
            at: unix_now(),
            held: self.state.entries.iter().map(|e| e.task.id).collect(),
            key: Some(key),
        };
        let json = serde_json::to_vec(&intent).context("encoding the claim record")?;
        write_atomic(&self.dirs.root, INTENT_FILE, &json)
            .context("the claim could not be recorded; nothing was asked of the site")
    }

    /// Removes the record of a claim whose answer is dealt with.
    fn clear_intent(&self) {
        let _ = std::fs::remove_file(self.dirs.root.join(INTENT_FILE));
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
                self.note(&format!(
                    "the state file {} is damaged; keeping it as state.json.corrupt and \
                     starting again (results waiting to be sent are not affected)",
                    path.display()
                ));
                keep_aside_state(&path)?;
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
            // Only directories named exactly as this program names them.
            let ours = Uuid::parse_str(&name).is_ok_and(|id| id.to_string() == name)
                && entry.file_type().is_ok_and(|t| t.is_dir());
            if ours && !wanted.contains(&name) {
                remove_dir(&entry.path());
            }
        }
    }

    // -- turns ------------------------------------------------------------

    fn turns(&mut self) -> Result<()> {
        let mut failures = 0u32;
        loop {
            if self.stopping() {
                self.tell(Event::Stopping {
                    after_current: false,
                });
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
            if !turn.failed
                && (self.claim_more(&mut turn)? == Claimed::Off
                    || self.settle_unknown(&mut turn)? == Claimed::Off)
            {
                self.not_counted(turn.held)?;
                if self.s.limit().is_some() || self.s.no_wait {
                    self.tell(Event::ComputeOff { ending: true });
                    self.summary.stopped = Stopped::ComputeOff;
                    return Ok(());
                }
                self.wait_while_paused()?;
                failures = 0;
                continue;
            }
            if !self.stopping() {
                self.work(&mut turn)?;
            }
            if self.stopping() {
                continue;
            }
            // Wait, if there is a reason to.
            let wait = if turn.failed || turn.held.is_some() {
                failures = failures.saturating_add(1);
                let base = (self.hooks.jitter)(backoff_seconds(failures)).max(MIN_WAIT);
                let asked = u64::from(turn.retry_after.unwrap_or(0)).min(RETRY_MAX);
                let seconds = base.max(asked);
                // A result kept back (404) with nothing else failing: the
                // site's answer is the reason.
                let why = turn.why.unwrap_or(WaitReason::Server(404));
                self.tell(Event::Waiting { why, seconds });
                Some(seconds)
            } else {
                failures = 0;
                match turn.idle {
                    Some(seconds)
                        if !turn.worked && self.s.no_wait && self.state.entries.is_empty() =>
                    {
                        self.tell(Event::NoStar {
                            retry_in: Duration::from_secs(seconds),
                            ending: true,
                        });
                        self.summary.stopped = Stopped::NoWork;
                        return Ok(());
                    }
                    Some(seconds) if !turn.worked => {
                        self.tell(Event::NoStar {
                            retry_in: Duration::from_secs(seconds),
                            ending: false,
                        });
                        Some(seconds)
                    }
                    // Something was done: the next turn sends it and asks again.
                    _ if turn.progress => None,
                    // Nothing done and nobody said why: never spin.
                    _ => Some(RETRY_MIN),
                }
            };
            if let Some(seconds) = wait {
                (self.hooks.sleeper)(Duration::from_secs(seconds));
            }
        }
    }

    /// The 404 a result got this turn came while computing is switched off,
    /// which explains it: it does not count towards dropping the result.
    fn not_counted(&mut self, held: Option<Uuid>) -> Result<()> {
        if let Some(i) = held.and_then(|id| self.entry_index(id)) {
            let e = &mut self.state.entries[i];
            e.not_found = e.not_found.saturating_sub(1);
            self.save()?;
        }
        Ok(())
    }

    /// Computing is switched off on the site and the run has no limit: waits,
    /// asking only for this computer's own counts now and then (nothing is
    /// sent, nothing taken, finished results stay as they are), until the
    /// site answers again or the volunteer stops the program.
    fn wait_while_paused(&mut self) -> Result<()> {
        self.tell(Event::ComputeOff { ending: false });
        let mut asked = 0u32;
        loop {
            asked = asked.saturating_add(1);
            let seconds = pause_seconds(self.s.pause, asked, self.hooks.jitter);
            (self.hooks.sleeper)(Duration::from_secs(seconds));
            if self.stopping() {
                return Ok(());
            }
            match self.api.me() {
                Ok(_) => {
                    self.tell(Event::ComputeBack);
                    return Ok(());
                }
                Err(error) => {
                    if let Class::Stop = classify(&error) {
                        return Err(stop_error(&error));
                    }
                    // Still off, or out of reach: keep waiting.
                }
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
                    self.tell(Event::Dropped {
                        id,
                        tic: self.entry_index(id).map(|i| self.state.entries[i].task.tic),
                        why: DropCause::Unreadable(plain(&format!("{e:#}"))),
                    });
                    keep_aside(&path, "refused")?;
                    self.forget(id)?;
                    self.dropped();
                    turn.progress = true;
                    continue;
                }
            };
            // Only a result of an assignment the state holds is sent: a file
            // without one is a leftover (or was put there by someone else).
            let Some(task) = self
                .entry_index(id)
                .map(|i| self.state.entries[i].task.clone())
            else {
                self.note(&format!(
                    "a saved result for assignment {id} has no entry in the state; keeping it \
                     as .orphan, not sending it"
                ));
                keep_aside(&path, "orphan")?;
                turn.progress = true;
                continue;
            };
            let tic = Some(task.tic);
            let dropped = |why| Event::Dropped { id, tic, why };
            // The file is checked once more against its task before it leaves.
            if let Err(refusal) = self_check(&task, &sub) {
                self.tell(dropped(DropCause::FailsChecks(refusal.code().to_string())));
                keep_aside(&path, "refused")?;
                self.give_back(id, ReleaseReason::Stopped)?;
                self.forget(id)?;
                self.dropped();
                turn.progress = true;
                continue;
            }
            match self.api.submit(id, &sub) {
                Ok(receipt) => {
                    let signals = parse_envelope(&sub.report).map_or(0, |e| e.signals());
                    self.forget(id)?;
                    remove_sent(&path)?;
                    self.summary.sent += 1;
                    self.summary.signals += signals as u64;
                    self.barren = 0;
                    turn.progress = true;
                    self.tell(Event::Sent {
                        id,
                        tic: task.tic,
                        status: match receipt.status {
                            ReceiptStatus::Accepted => ReceiptKind::Accepted,
                            ReceiptStatus::Duplicate => ReceiptKind::Duplicate,
                        },
                    });
                }
                Err(error) => match classify(&error) {
                    Class::Stop => return Err(stop_error(&error)),
                    Class::Gone => {
                        self.tell(dropped(DropCause::Gone));
                        self.forget(id)?;
                        remove_sent(&path)?;
                        self.dropped();
                        turn.progress = true;
                    }
                    Class::Conflict => {
                        self.tell(dropped(DropCause::Conflict));
                        self.forget(id)?;
                        keep_aside(&path, "conflict")?;
                        self.dropped();
                        turn.progress = true;
                    }
                    Class::NotFound => {
                        // Counted and kept: whether it may ever be dropped is
                        // decided after the site has said that computing is
                        // on (`settle_unknown`), never on this answer alone.
                        if let Some(i) = self.entry_index(id) {
                            let e = &mut self.state.entries[i];
                            e.not_found = e.not_found.saturating_add(1);
                            self.save()?;
                        }
                        self.note(&format!(
                            "the site does not know the result for {} just now (computing \
                             may be switched off there); keeping it for later",
                            star(tic, id)
                        ));
                        turn.held = Some(id);
                        break;
                    }
                    Class::TooLarge => {
                        self.tell(dropped(DropCause::TooLarge));
                        self.forget(id)?;
                        remove_sent(&path)?;
                        self.dropped();
                        turn.progress = true;
                    }
                    Class::Refused(reason) => {
                        self.tell(dropped(DropCause::Refused(reason)));
                        self.forget(id)?;
                        keep_aside(&path, "refused")?;
                        self.dropped();
                        turn.progress = true;
                    }
                    Class::Retry(after) => {
                        self.note(&format!(
                            "could not send the result for {}: {}",
                            star(tic, id),
                            plain(&error.to_string())
                        ));
                        turn.fail(wait_reason(&error), after);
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
                Class::Stop => return Err(stop_error(&error)),
                Class::Gone | Class::NotFound => {}
                _ => self.note("could not tell the site; it takes the star back at its deadline"),
            },
        }
        self.summary.released += 1;
        self.barren = self.barren.saturating_add(1);
        Ok(())
    }

    /// Gives back, as `stopped`, every star the site counts as held by this
    /// computer that the state does not hold: one handed out to a run that
    /// stopped before it could keep it. Asked once, at start, only when the
    /// previous run stopped around a claim and its record (`claim.json`) has
    /// no key (an older version). A keyed claim is asked again instead,
    /// which brings that star back, so the list is not needed. Not in any
    /// other case: a second `work` with the same connection and another
    /// `--state-dir` would lose its stars. An answer that does not come, and
    /// a site older than the list, change nothing.
    fn give_back_unknown(&mut self) -> Result<()> {
        self.check_live = false;
        let Ok(me) = self.api.me() else {
            return Ok(());
        };
        for live in me.live {
            if self.entry_index(live.id).is_some() {
                continue;
            }
            self.tell(Event::GaveBack {
                id: live.id,
                tic: live.tic,
                reason: ReleaseReason::Stopped,
                why: GiveBackCause::NotKept,
            });
            match self.api.release(live.id, ReleaseReason::Stopped) {
                Ok(()) => self.summary.released += 1,
                Err(error) => {
                    if matches!(classify(&error), Class::Stop) {
                        return Err(stop_error(&error));
                    }
                }
            }
        }
        Ok(())
    }

    /// A result was answered 404 this turn. The site gives that answer both
    /// when computing is switched off and when it does not know the
    /// assignment, and only the second is a reason to delete finished work.
    /// So the site must have said, after the 404, that computing is on: a
    /// claim answered this turn has; when no star could be asked for
    /// (`--once`, enough in hand), the computer's own counts are asked for
    /// instead, which takes nothing. An answered claim from earlier in the
    /// run says nothing about now.
    fn settle_unknown(&mut self, turn: &mut Turn) -> Result<Claimed> {
        let Some(id) = turn.held else {
            return Ok(Claimed::Some);
        };
        if !turn.answered {
            if turn.failed || self.stopping() {
                return Ok(Claimed::Some);
            }
            if let Err(error) = self.api.me() {
                match classify(&error) {
                    Class::Stop => return Err(stop_error(&error)),
                    Class::NotFound => return Ok(Claimed::Off),
                    Class::Retry(after) => {
                        self.note(&format!(
                            "could not ask the site: {}",
                            plain(&error.to_string())
                        ));
                        turn.fail(wait_reason(&error), after);
                    }
                    _ => {
                        self.note(&format!(
                            "unexpected answer from the site: {}",
                            plain(&error.to_string())
                        ));
                        turn.fail(wait_reason(&error), None);
                    }
                }
                return Ok(Claimed::Some);
            }
        }
        // Computing is on, and the site did not know the assignment.
        let Some(i) = self.entry_index(id) else {
            return Ok(Claimed::Some);
        };
        let refusals = self.state.entries[i].not_found;
        if refusals >= NOT_FOUND_DROP {
            self.tell(Event::Dropped {
                id,
                tic: Some(self.state.entries[i].task.tic),
                why: DropCause::NotKnown { times: refusals },
            });
            let path = self.dirs.result(id);
            self.forget(id)?;
            remove_sent(&path)?;
            self.dropped();
            // Nothing is held back any more: the next turn comes at once.
            turn.held = None;
            turn.progress = true;
        }
        Ok(Claimed::Some)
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
                || !self.pace_claim()
            {
                return Ok(Claimed::Some);
            }
            // On disk before the claim leaves, gone once its answer is dealt
            // with: a crash in between is known at the next start, and the
            // claim is sent again with the same key.
            let old_key = self.pending_key.is_some();
            let key = *self.pending_key.get_or_insert_with(new_claim_key);
            self.write_intent(key)?;
            let next = self.claim_one(turn, key, old_key);
            if self.pending_key.is_none() {
                self.clear_intent();
            }
            if let Some(claimed) = next? {
                return Ok(claimed);
            }
        }
    }

    /// Asks for one star and deals with the answer. `None`: one was taken,
    /// ask for another.
    ///
    /// `old_key`: `key` was made before this claim (kept from a claim cut
    /// short, in this run or an earlier one). The site answers such a key
    /// with no task when its assignment is over, with its usual idle wait,
    /// although it may have stars. So that answer is not a reason to wait:
    /// the key is dropped and a new claim, with a new key, goes out next.
    fn claim_one(&mut self, turn: &mut Turn, key: Uuid, old_key: bool) -> Result<Option<Claimed>> {
        let answer = self.api.claim(&ClaimRequest {
            client: client_info(),
            claim_key: Some(key),
        });
        if answer.is_ok() {
            turn.answered = true;
        }
        // An answer settles the key. No answer, or one that may hide a claim
        // the site made (a timeout, a gateway error), keeps it for the next
        // claim: the same key gets the same star back.
        let lost = matches!(&answer, Err(e) if matches!(classify(e), Class::Retry(_)));
        if !lost {
            self.pending_key = None;
        }
        let task = match answer {
            Ok(response) => match response.task {
                Some(task) => task,
                None if old_key => return Ok(None),
                None => {
                    let seconds = u64::from(response.retry_after.unwrap_or(0));
                    turn.idle = Some(if seconds == 0 {
                        IDLE_DEFAULT
                    } else {
                        seconds.clamp(RETRY_MIN, RETRY_MAX)
                    });
                    return Ok(Some(Claimed::Some));
                }
            },
            Err(error) => match classify(&error) {
                Class::Stop => return Err(stop_error(&error)),
                // An unknown path and "assignment not found" are the same
                // answer: for a claim it means computing is switched off.
                Class::NotFound => return Ok(Some(Claimed::Off)),
                Class::Retry(after) => {
                    self.note(&format!(
                        "could not ask for a star: {}",
                        plain(&error.to_string())
                    ));
                    turn.fail(wait_reason(&error), after);
                    return Ok(Some(Claimed::Some));
                }
                _ => {
                    self.note(&format!(
                        "unexpected answer when asking for a star: {}",
                        plain(&error.to_string())
                    ));
                    turn.fail(wait_reason(&error), None);
                    return Ok(Some(Claimed::Some));
                }
            },
        };
        turn.progress = true;
        if let Err(refused) = check_task(&task, true) {
            let id = task.id;
            let tic = task.tic;
            self.give_back(id, ReleaseReason::RefusedTask)?;
            return match refused {
                Refused::Engine(engine) => Err(anyhow::Error::new(UpdateRequired(format!(
                    "This server sent a star for engine {engine}; this program has {}. \
                     Update naturae.",
                    searches::engines()
                )))),
                Refused::Other(why) => {
                    self.tell(Event::GaveBack {
                        id,
                        tic,
                        reason: ReleaseReason::RefusedTask,
                        why: GiveBackCause::RefusedTask(why),
                    });
                    turn.fail(WaitReason::Unknown, None);
                    Ok(Some(Claimed::Some))
                }
            };
        }
        // The assignment goes to disk before anything else is done or said.
        let id = task.id;
        if self.entry_index(id).is_some() {
            // Asked again with a key whose first answer did arrive.
            return Ok(None);
        }
        self.state.entries.push(Entry {
            task,
            stage: Stage::Claimed,
            files: Vec::new(),
            missing: Vec::new(),
            not_found: 0,
            attempts: 0,
        });
        if let Err(error) = self.save() {
            // No room to keep it: give it back, and stop.
            self.state.entries.pop();
            let _ = self.give_back(id, ReleaseReason::NoSpace);
            return Err(error.context("the state could not be saved"));
        }
        let task = &self.state.entries[self.state.entries.len() - 1].task;
        self.tell(Event::Claimed {
            id,
            tic: task.tic,
            task: TaskBrief {
                engine: plain(&task.engine),
                campaign: plain(&task.campaign),
                sectors: task.sectors.clone(),
                deadline: task.deadline,
                experimental: task.experimental,
                role: task.role,
            },
        });
        Ok(None)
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
            if self.state.entries[i].attempts >= MAX_ATTEMPTS {
                self.tell(Event::GaveBack {
                    id,
                    tic: self.state.entries[i].task.tic,
                    reason: ReleaseReason::BadFile,
                    why: GiveBackCause::Unfinished {
                        times: MAX_ATTEMPTS,
                    },
                });
                self.give_back(id, ReleaseReason::BadFile)?;
                self.forget(id)?;
                turn.fail(WaitReason::Unknown, None);
                continue;
            }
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
                        self.note(&format!(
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
        // Each attempt is on disk before it starts: one that never ends (a
        // crash, a kill, the wall-clock limit) still counts at the next start.
        let ids: Vec<Uuid> = inputs.iter().map(|(id, ..)| *id).collect();
        self.count_attempts(&ids, true)?;
        for (id, task, ..) in &inputs {
            if let Some(i) = self.entry_index(*id) {
                self.tell(Event::Searching {
                    id: *id,
                    tic: task.tic,
                    attempt: self.state.entries[i].attempts,
                });
            }
        }
        let outcomes = self.analyse_all(inputs)?;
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
                    self.summary.analysed += 1;
                    remove_dir(&self.dirs.cache_of(id));
                    self.tell(Event::Analysed {
                        id,
                        tic: task.tic,
                        wall_seconds: sub.wall_seconds,
                        signals,
                        report: Arc::from(sub.report.as_str()),
                        experimental: task.experimental,
                    });
                }
                Err(Failure::Engine(why)) => {
                    self.tell(Event::GaveBack {
                        id,
                        tic: task.tic,
                        reason: ReleaseReason::BadFile,
                        why: GiveBackCause::EngineFailed(plain(&why)),
                    });
                    self.give_back(id, ReleaseReason::BadFile)?;
                    self.forget(id)?;
                    turn.fail(WaitReason::Unknown, None);
                }
                Err(Failure::Panic) => {
                    let attempts = self.state.entries[i].attempts;
                    if attempts >= MAX_ATTEMPTS {
                        self.tell(Event::GaveBack {
                            id,
                            tic: task.tic,
                            reason: ReleaseReason::BadFile,
                            why: GiveBackCause::AnalysisFailed { times: attempts },
                        });
                        self.give_back(id, ReleaseReason::BadFile)?;
                        self.forget(id)?;
                    } else {
                        self.note(&format!(
                            "the analysis of TIC {} failed (a bug in the engine); it is tried \
                             once more later",
                            task.tic
                        ));
                    }
                    turn.fail(WaitReason::Unknown, None);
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
                         a bug in naturae: please report it. The star was given back \
                         and the result kept as results/{id}.json.refused.",
                        task.tic
                    ));
                }
            }
        }
        Ok(())
    }

    /// Runs the analyses on the pool and waits for them, at most
    /// `analysis_limit` (wall-clock): past it the program must stop, since
    /// the engine cannot be interrupted. A panic is an outcome, not a crash.
    fn analyse_all(
        &mut self,
        inputs: Vec<(Uuid, Task, Vec<u16>, Vec<Loaded>)>,
    ) -> Result<Vec<(Uuid, Analysed)>> {
        let count = inputs.len();
        let ids: Vec<Uuid> = inputs.iter().map(|(id, ..)| *id).collect();
        let tics: Vec<String> = inputs.iter().map(|(_, t, ..)| t.tic.to_string()).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        for (id, task, missing, loaded) in inputs {
            let tx = tx.clone();
            let engine = self.hooks.engine.clone();
            self.pool.spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    analyse(engine.as_ref(), &task, &missing, &loaded)
                }))
                .unwrap_or(Err(Failure::Panic));
                let _ = tx.send((id, outcome));
            });
        }
        drop(tx);
        // The real clock: the analysis runs in real time whatever the hooks say.
        let deadline = Instant::now() + self.hooks.analysis_limit;
        let mut outcomes = Vec::with_capacity(count);
        let mut told = false;
        while outcomes.len() < count {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                if told {
                    self.count_attempts(&ids, true)?;
                }
                return Err(anyhow::Error::new(AnalysisOverrun {
                    tics: tics.join(", TIC "),
                    limit: self.hooks.analysis_limit,
                }));
            }
            match rx.recv_timeout(left.min(Duration::from_millis(500))) {
                Ok(outcome) => outcomes.push(outcome),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if self.stopping() && !told {
                        self.tell(Event::Stopping {
                            after_current: true,
                        });
                        told = true;
                        // A stop the volunteer asked for is not a failed
                        // attempt: if a second Ctrl-C ends the process now,
                        // the next start must not count it.
                        self.count_attempts(&ids, false)?;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if told {
            // The analysis ended by itself: its attempt counts after all.
            self.count_attempts(&ids, true)?;
        }
        Ok(outcomes)
    }

    /// Adds one attempt to each of `ids` (or takes it back) and saves.
    fn count_attempts(&mut self, ids: &[Uuid], add: bool) -> Result<()> {
        for id in ids {
            if let Some(i) = self.entry_index(*id) {
                let e = &mut self.state.entries[i];
                e.attempts = if add {
                    e.attempts.saturating_add(1)
                } else {
                    e.attempts.saturating_sub(1)
                };
            }
        }
        self.save()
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
                data: Arc::from(data),
            });
        }
        Ok(loaded)
    }

    /// Downloads the light curves of entry `id` and moves it to
    /// `Downloaded`. A file that is not a valid light curve is fetched once
    /// more, then the star is given back (`bad_file`); a bucket or network
    /// failure keeps the star for a later turn, until its deadline.
    fn download(&mut self, id: Uuid, turn: &mut Turn) -> Result<()> {
        let Some(i) = self.entry_index(id) else {
            return Ok(());
        };
        let task = self.state.entries[i].task.clone();
        let input = searches::for_engine(&task.engine)
            .ok_or_else(|| anyhow!("no engine {} here", plain(&task.engine)))?
            .input;
        let dir = self.dirs.cache_of(id);
        let mut last = String::new();
        for _ in 0..DOWNLOAD_ATTEMPTS {
            remove_dir(&dir);
            private_dir(&dir)?;
            self.tell(Event::Downloading {
                id,
                tic: task.tic,
                sectors: task.sectors.clone(),
            });
            // What each kind of search needs is fetched here.
            let fetched = match input {
                Input::TessLightCurves => {
                    fetch::light_curves(self.bucket, task.tic, &task.sectors, &dir, &self.s.limits)
                }
            };
            match fetched {
                Ok(found) if found.found.is_empty() => {
                    self.tell(Event::GaveBack {
                        id,
                        tic: task.tic,
                        reason: ReleaseReason::BadFile,
                        why: GiveBackCause::NoLightCurve,
                    });
                    self.give_back(id, ReleaseReason::BadFile)?;
                    self.forget(id)?;
                    // Not a reason to ask again at once: a coordinator that
                    // only hands out such stars would make the loop spin.
                    turn.fail(WaitReason::Unknown, None);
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
                    let loaded: Vec<Loaded> = found
                        .found
                        .into_iter()
                        .zip(&files)
                        .map(|(f, digest)| Loaded {
                            digest: digest.clone(),
                            data: Arc::from(f.data),
                        })
                        .collect();
                    self.tell(Event::Downloaded {
                        id,
                        tic: task.tic,
                        files: loaded
                            .iter()
                            .map(|l| (l.digest.sector, Arc::clone(&l.data)))
                            .collect(),
                        bytes: total,
                        missing: found.missing.clone(),
                    });
                    let e = &mut self.state.entries[i];
                    e.files = files;
                    e.missing = found.missing;
                    e.stage = Stage::Downloaded;
                    self.save()?;
                    self.held.insert(id, loaded);
                    turn.worked();
                    return Ok(());
                }
                Err(e) if fetch::classify(&e) == fetch::FetchFailure::Network => {
                    remove_dir(&dir);
                    let why = plain(&format!("{e:#}"));
                    if task.deadline.unix_timestamp() < unix_now() {
                        self.tell(Event::GaveBack {
                            id,
                            tic: task.tic,
                            reason: ReleaseReason::Stopped,
                            why: GiveBackCause::Deadline(why),
                        });
                        self.give_back(id, ReleaseReason::Stopped)?;
                        self.forget(id)?;
                    } else {
                        // The bucket or the network is down: keep the star
                        // and try again after the back-off.
                        self.note(&format!(
                            "could not download TIC {} just now ({why}); trying again later",
                            task.tic
                        ));
                    }
                    turn.fail(WaitReason::Network, None);
                    return Ok(());
                }
                Err(e) => last = plain(&format!("{e:#}")),
            }
        }
        self.tell(Event::GaveBack {
            id,
            tic: task.tic,
            reason: ReleaseReason::BadFile,
            why: GiveBackCause::BadFile(last),
        });
        self.give_back(id, ReleaseReason::BadFile)?;
        self.forget(id)?;
        // Not a reason to ask again at once.
        turn.fail(WaitReason::Unknown, None);
        Ok(())
    }
}

/// The error that ends the loop for an answer that needs the volunteer,
/// typed (see [`LoopError::from_anyhow`]).
fn stop_error(error: &ApiError) -> anyhow::Error {
    classify_stop(error).into_anyhow()
}

/// Why the loop waits after a failed request.
fn wait_reason(error: &ApiError) -> WaitReason {
    match error {
        ApiError::Network(_) => WaitReason::Network,
        ApiError::Http { status: 429, .. } => WaitReason::RateLimited,
        ApiError::Http { status, .. } => WaitReason::Server(*status),
        ApiError::Protocol(_) => WaitReason::Unknown,
    }
}

/// Whether claiming went on or the site said computing is off.
#[derive(PartialEq, Eq)]
enum Claimed {
    Some,
    Off,
}

/// Deletes a result file the site took or no longer wants. A failure stops
/// the run: the result must not be counted again.
fn remove_sent(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| {
            format!(
                "could not delete {}, which the site already has; delete it before starting \
                 again",
                path.display()
            )
        }),
    }
}

/// Keeps a damaged `state.json` as `state.json.corrupt` (one only).
fn keep_aside_state(path: &Path) -> Result<()> {
    let mut kept = path.as_os_str().to_os_string();
    kept.push(".corrupt");
    std::fs::rename(path, PathBuf::from(kept))
        .with_context(|| format!("setting {} aside", path.display()))
}

// ---------------------------------------------------------------------------
// Interruption

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_signal(signal: libc::c_int) {
    // Only async-signal-safe calls: an atomic, signal(2), raise(2). The loop
    // tells the volunteer when it sees the flag.
    if INTERRUPTED.swap(true, Ordering::SeqCst) {
        // The second time, stop at once (the state is crash-safe).
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
}

/// A flag that Ctrl-C (and SIGTERM) sets. On Unix the first signal asks the
/// loop to stop after its current step and the second ends the process; a
/// signal the program was started with ignored stays ignored. On other
/// systems Ctrl-C ends the process at once, which the state survives.
pub fn interrupt_flag() -> &'static AtomicBool {
    #[cfg(unix)]
    {
        let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        for signal in [libc::SIGINT, libc::SIGTERM] {
            // SAFETY: `on_signal` only does async-signal-safe work.
            unsafe {
                if libc::signal(signal, handler) == libc::SIG_IGN {
                    libc::signal(signal, libc::SIG_IGN);
                }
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
    use transit_core::Params;
    use transit_core::analyze::analyze;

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
            no_wait: false,
            pause: Pause::default(),
            state_dir: dir.state(),
            owner: None,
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
            not_found: 0,
            attempts: 0,
        }
    }

    /// Writes a state directory as a crashed run could have left it.
    fn put_state(root: &Path, entries: &[Entry]) -> Dirs {
        let dirs = Dirs::prepare(root).unwrap();
        let state = State {
            version: STATE_VERSION,
            entries: entries.to_vec(),
            owner: None,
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
        Me,
    }

    /// An in-memory coordinator with scripted answers that records its calls.
    /// Anything not scripted gets the plain answer: nothing to claim, result
    /// accepted, release done.
    #[derive(Default)]
    struct Fake {
        claims: RefCell<VecDeque<Result<ClaimResponse, ApiError>>>,
        submits: RefCell<VecDeque<Result<ResultReceipt, ApiError>>>,
        releases: RefCell<VecDeque<Result<(), ApiError>>>,
        /// Answers to "what do you know of me"; unscripted, the counts come.
        mes: RefCell<VecDeque<Result<(), ApiError>>>,
        calls: RefCell<Vec<Call>>,
        /// A file whose presence each claim records in `seen_intent`.
        watch: RefCell<Option<PathBuf>>,
        seen_intent: RefCell<Vec<bool>>,
        /// The key each claim carried.
        claim_keys: RefCell<Vec<Option<Uuid>>>,
        /// What the site answered each key with: the same key again gets the
        /// same answer, as on the real site while the assignment is live.
        keyed: RefCell<HashMap<Uuid, ClaimResponse>>,
        /// The next answered claim is lost on the way back (the site keeps
        /// it under its key; the program sees a network error).
        lose_next_answer: std::cell::Cell<bool>,
        /// The next answered claim kills the program before it can keep it
        /// (a panic, after the site kept it under its key).
        crash_on_next_answer: std::cell::Cell<bool>,
        /// The assignments the site counts as held by this computer (`me`).
        live: RefCell<Vec<transit_protocol::LiveAssignment>>,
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

        fn me_count(&self) -> usize {
            self.calls().iter().filter(|c| **c == Call::Me).count()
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
        fn claim(&self, req: &ClaimRequest) -> Result<ClaimResponse, ApiError> {
            self.calls.borrow_mut().push(Call::Claim);
            self.claim_keys.borrow_mut().push(req.claim_key);
            if let Some(path) = &*self.watch.borrow() {
                self.seen_intent.borrow_mut().push(path.exists());
            }
            if let Some(key) = req.claim_key
                && let Some(again) = self.keyed.borrow().get(&key)
            {
                return Ok(again.clone());
            }
            let answer = self
                .claims
                .borrow_mut()
                .pop_front()
                .unwrap_or(Ok(ClaimResponse {
                    task: None,
                    retry_after: Some(900),
                }));
            if let (Some(key), Ok(response)) = (req.claim_key, &answer)
                && response.task.is_some()
            {
                self.keyed.borrow_mut().insert(key, response.clone());
            }
            if answer.is_ok() && self.lose_next_answer.replace(false) {
                return Err(ApiError::Network("connection reset".into()));
            }
            if answer.is_ok() && self.crash_on_next_answer.replace(false) {
                panic!("the program dies before it keeps the answer");
            }
            answer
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
            self.calls.borrow_mut().push(Call::Me);
            self.mes.borrow_mut().pop_front().unwrap_or(Ok(()))?;
            Ok(transit_protocol::MeResponse {
                device: transit_protocol::MeDevice {
                    id: fresh_id(),
                    label: "a computer".into(),
                    scope: transit_protocol::Scope::Volunteer,
                },
                account: transit_protocol::MeAccount {
                    name: "a reader".into(),
                },
                stars_analysed: 0,
                results_pending: 0,
                results_agreed: 0,
                results_outvoted: 0,
                signals: 0,
                experimental: true,
                campaigns: Vec::new(),
                live: self.live.borrow().clone(),
            })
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

    /// A clock that only the sleeper moves.
    struct Clock {
        start: Instant,
        elapsed: std::cell::Cell<Duration>,
    }

    impl Clock {
        fn new() -> Self {
            Self {
                start: Instant::now(),
                elapsed: std::cell::Cell::new(Duration::ZERO),
            }
        }
        fn now(&self) -> Instant {
            self.start + self.elapsed.get()
        }
        fn advance(&self, d: Duration) {
            self.elapsed.set(self.elapsed.get() + d);
        }
    }

    /// Runs the loop with `engine`, the largest back-off jitter (so waits are
    /// exact), a clock that only the sleeper moves and a sleeper that records
    /// each wait and stops the loop at the `stop_after`-th. `during` sees each
    /// wait too.
    fn run_engine(
        api: &dyn Coordinator,
        bucket: &Stub,
        s: &Settings,
        stop_after: usize,
        during: &dyn Fn(),
        engine: impl Into<Option<Engine>>,
    ) -> (Result<Summary>, Vec<Duration>) {
        run_limited(api, bucket, s, stop_after, during, engine, ANALYSIS_LIMIT)
    }

    fn run_limited(
        api: &dyn Coordinator,
        bucket: &Stub,
        s: &Settings,
        stop_after: usize,
        during: &dyn Fn(),
        engine: impl Into<Option<Engine>>,
        analysis_limit: Duration,
    ) -> (Result<Summary>, Vec<Duration>) {
        let stop = AtomicBool::new(false);
        let waits = RefCell::new(Vec::new());
        let clock = Clock::new();
        let sleeper = |d: Duration| {
            during();
            clock.advance(d);
            waits.borrow_mut().push(d);
            if waits.borrow().len() >= stop_after {
                stop.store(true, Ordering::SeqCst);
            }
        };
        let now = || clock.now();
        let hooks = Hooks {
            sleeper: &sleeper,
            jitter: &|d| d,
            now: &now,
            engine: engine.into(),
            analysis_limit,
            observer: &print_line,
            thread_start: None,
        };
        let result = run_with(api, &Bucket::local(&bucket.base()), s, &stop, &hooks)
            .map_err(LoopError::into_anyhow);
        (result, waits.into_inner())
    }

    fn run_loop(
        api: &dyn Coordinator,
        bucket: &Stub,
        s: &Settings,
        stop_after: usize,
        during: &dyn Fn(),
    ) -> (Result<Summary>, Vec<Duration>) {
        run_engine(api, bucket, s, stop_after, during, None)
    }

    /// Hooks with the real clock and engine and `sleeper`.
    fn plain_hooks<'a>(sleeper: &'a dyn Fn(Duration), jitter: &'a dyn Fn(u64) -> u64) -> Hooks<'a> {
        Hooks {
            sleeper,
            jitter,
            now: &Instant::now,
            engine: None,
            analysis_limit: ANALYSIS_LIMIT,
            observer: &print_line,
            thread_start: None,
        }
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
            &plain_hooks(&sleeper, &|_| 0),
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
        assert!(update.to_string().contains("Update naturae"));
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
        // 410 is the server's word that the assignment is over; 413 that the
        // result can never be taken. Both drop it at once.
        for answer in [
            (410, r#"{"error":"gone"}"#),
            (413, r#"{"error":"too_large"}"#),
        ] {
            let (dir, stub, _, _) = saved_result("gone");
            let fake = Fake::default();
            fake.submits
                .borrow_mut()
                .push_back(Err(http(answer.0, answer.1)));
            let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
            let summary = result.unwrap();
            assert_eq!((summary.sent, summary.dropped), (0, 1), "{answer:?}");
            assert!(dir.names("results").is_empty(), "{answer:?}");
            assert_eq!(state_entries(&dir), 0, "{answer:?}");
            // And the loop goes on: it asked for a new star.
            assert_eq!(fake.claim_count(), 1, "{answer:?}");
        }
    }

    #[test]
    fn a_first_404_on_submit_keeps_the_result_and_backs_off() {
        // The site answers 404 both for an unknown assignment and when
        // computing is switched off: never a reason to delete finished work.
        for body in [r#"{"error":"not_found"}"#, "{}"] {
            let (dir, stub, t, _) = saved_result("404-first");
            let fake = Fake::default();
            fake.submits.borrow_mut().push_back(Err(http(404, body)));
            let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
            let summary = result.unwrap();
            assert_eq!((summary.sent, summary.dropped), (0, 0), "{body}");
            assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
            assert_eq!(state_entries(&dir), 1);
            assert_eq!(waits, vec![secs(BACKOFF_START)], "{body}");
        }
    }

    #[test]
    fn a_result_refused_with_404_is_dropped_only_after_repeated_refusals() {
        let (dir, stub, t, _) = saved_result("404-again");
        let fake = Fake::default();
        for _ in 0..NOT_FOUND_DROP {
            fake.submits
                .borrow_mut()
                .push_back(Err(http(404, r#"{"error":"not_found"}"#)));
        }
        let mut s = settings(&dir);
        s.once = false;
        let (result, _) = run_loop(&fake, &stub, &s, 10, &|| {});
        let summary = result.unwrap();
        assert_eq!((summary.sent, summary.dropped), (0, 1));
        assert_eq!(fake.submissions().len(), NOT_FOUND_DROP as usize);
        assert!(fake.submissions().iter().all(|(id, _)| *id == t.id));
        assert!(dir.names("results").is_empty());
        assert_eq!(state_entries(&dir), 0);
    }

    #[test]
    fn a_result_refused_with_404_is_kept_while_no_claim_succeeds() {
        let (dir, stub, t, _) = saved_result("404-noclaim");
        let fake = Fake::default();
        for _ in 0..20 {
            fake.submits
                .borrow_mut()
                .push_back(Err(http(404, r#"{"error":"not_found"}"#)));
            fake.claims
                .borrow_mut()
                .push_back(Err(ApiError::Network("down".into())));
        }
        let mut s = settings(&dir);
        s.once = false;
        let (result, _) = run_loop(&fake, &stub, &s, 8, &|| {});
        assert_eq!(result.unwrap().dropped, 0);
        assert!(fake.submissions().len() > NOT_FOUND_DROP as usize);
        assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
        // The count survives a restart.
        let bytes = std::fs::read(dir.state().join("state.json")).unwrap();
        let state: State = serde_json::from_slice(&bytes).unwrap();
        assert!(state.entries[0].not_found > NOT_FOUND_DROP);
    }

    #[test]
    fn a_result_is_kept_when_computing_goes_off_after_its_claim_under_once() {
        // The star was claimed in this very run, then computing was switched
        // off. With `--once` no other star may be asked for, so an earlier
        // answered claim is all the loop has: it is no evidence that
        // computing is on now, and finished work is not deleted on it.
        let dir = TempDir::new("404-once-off");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        for _ in 0..20 {
            fake.submits.borrow_mut().push_back(Err(http(404, "{}")));
            fake.mes.borrow_mut().push_back(Err(http(404, "{}")));
        }
        let (result, waits) = run_engine(&fake, &stub, &settings(&dir), 10, &|| {}, quick_engine());
        let summary = result.unwrap();
        assert_eq!((summary.sent, summary.dropped), (0, 0));
        // The site was asked, said computing is off, and the run ended there.
        assert_eq!(summary.stopped, Stopped::ComputeOff);
        assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
        assert_eq!(state_entries(&dir), 1);
        assert_eq!(
            (
                fake.claim_count(),
                fake.submissions().len(),
                fake.me_count()
            ),
            (1, 1, 1)
        );
        assert!(waits.is_empty(), "{waits:?}");
    }

    #[test]
    fn a_result_is_kept_under_once_when_computing_is_off_from_the_start() {
        let (dir, stub, t, _) = saved_result("404-once-start");
        let fake = Fake::default();
        fake.submits.borrow_mut().push_back(Err(http(404, "{}")));
        fake.mes.borrow_mut().push_back(Err(http(404, "{}")));
        let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 10, &|| {});
        let summary = result.unwrap();
        assert_eq!((summary.dropped, summary.stopped), (0, Stopped::ComputeOff));
        assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
        // It ends instead of asking again for ever, and takes no star.
        assert!(waits.is_empty(), "{waits:?}");
        assert_eq!(fake.claim_count(), 0);
        // The 404 is explained by the switch-off and is not counted.
        assert_eq!(saved_state(&dir).entries[0].not_found, 0);
    }

    #[test]
    fn a_result_the_site_does_not_know_is_dropped_under_once_while_computing_is_on() {
        // No star may be asked for, but the site says computing is on (it
        // answers the computer's own counts) after each 404.
        let (dir, stub, t, _) = saved_result("404-once-on");
        let fake = Fake::default();
        for _ in 0..NOT_FOUND_DROP {
            fake.submits
                .borrow_mut()
                .push_back(Err(http(404, r#"{"error":"not_found"}"#)));
        }
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 10, &|| {});
        let summary = result.unwrap();
        assert_eq!((summary.sent, summary.dropped), (0, 1));
        assert_eq!(fake.submissions().len(), NOT_FOUND_DROP as usize);
        assert!(fake.submissions().iter().all(|(id, _)| *id == t.id));
        assert_eq!(fake.me_count(), NOT_FOUND_DROP as usize);
        assert!(dir.names("results").is_empty());
        assert_eq!(state_entries(&dir), 0);
    }

    #[test]
    fn a_result_refused_with_404_is_kept_under_once_while_the_site_cannot_be_asked() {
        let (dir, stub, t, _) = saved_result("404-once-down");
        let fake = Fake::default();
        for _ in 0..20 {
            fake.submits
                .borrow_mut()
                .push_back(Err(http(404, r#"{"error":"not_found"}"#)));
            fake.mes
                .borrow_mut()
                .push_back(Err(ApiError::Network("down".into())));
        }
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 8, &|| {});
        assert_eq!(result.unwrap().dropped, 0);
        assert!(fake.submissions().len() > NOT_FOUND_DROP as usize);
        assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
        assert_eq!(fake.claim_count(), 0);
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
        assert!(message.contains("naturae link"), "{message}");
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
    fn a_result_without_its_entry_is_set_aside_not_sent() {
        // A crash after acceptance, before cleanup, leaves the file without
        // its entry; so does a file planted by someone else. Neither is sent.
        let dir = TempDir::new("crash-sent");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let dirs = put_state(&dir.state(), &[]);
        put_result(&dirs, t.id, &finished(&t));
        let fake = Fake::default();
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().sent, 0);
        assert!(fake.submissions().is_empty());
        assert_eq!(dir.names("results"), vec![format!("{}.json.orphan", t.id)]);
    }

    #[test]
    fn orphan_results_kept_aside_are_bounded() {
        let dir = TempDir::new("orphan-cap");
        let stub = bucket_stub(Reply::ok(fixture()));
        let dirs = put_state(&dir.state(), &[]);
        for _ in 0..MAX_KEPT + 5 {
            let t = task(&[1]);
            put_result(&dirs, t.id, &finished(&t));
        }
        let fake = Fake::default();
        run_loop(&fake, &stub, &settings(&dir), 1, &|| {})
            .0
            .unwrap();
        assert!(fake.submissions().is_empty());
        let names = dir.names("results");
        assert_eq!(names.len(), MAX_KEPT, "{names:?}");
        assert!(names.iter().all(|n| n.ends_with(".json.orphan")));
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
    fn damaged_state_is_set_aside_and_its_results_too() {
        // Without the state no result can be matched to the assignment it
        // answers: they are kept aside, not sent.
        let dir = TempDir::new("corrupt");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let dirs = put_state(&dir.state(), &[]);
        std::fs::write(dirs.state(), b"{not json").unwrap();
        put_result(&dirs, t.id, &finished(&t));
        let fake = Fake::default();
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().sent, 0);
        assert!(dir.state().join("state.json.corrupt").exists());
        assert_eq!(dir.names("results"), vec![format!("{}.json.orphan", t.id)]);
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
    fn leftover_temporary_files_are_removed_and_nothing_else() {
        let dir = TempDir::new("temps");
        let stub = bucket_stub(Reply::ok(fixture()));
        let dirs = put_state(&dir.state(), &[]);
        std::fs::write(dirs.root.join(".state.json.0123456789abcdef.tmp"), b"half").unwrap();
        std::fs::write(dirs.results.join(".x.json.0123456789abcdef.tmp"), b"half").unwrap();
        // Names that only look like ours stay.
        let kept = [
            ".notes.tmp",
            ".x.json.0123456789ABCDEF.tmp",
            ".x.json.0123456789abcde.tmp",
            "..0123456789abcdef.tmp",
            "x.json.0123456789abcdef.tmp",
        ];
        for name in kept {
            std::fs::write(dirs.root.join(name), b"mine").unwrap();
        }
        run_loop(&Fake::default(), &stub, &settings(&dir), 1, &|| {})
            .0
            .unwrap();
        assert!(!dirs.root.join(".state.json.0123456789abcdef.tmp").exists());
        assert!(dir.names("results").is_empty());
        for name in kept {
            assert!(dirs.root.join(name).exists(), "{name} was removed");
        }
    }

    #[test]
    fn orphan_caches_are_removed_and_other_names_left_alone() {
        let dir = TempDir::new("orphans");
        let stub = bucket_stub(Reply::ok(fixture()));
        let dirs = put_state(&dir.state(), &[]);
        let orphan = fresh_id();
        put_cache(&dirs, orphan, &fixture());
        // Not ours: a non-UUID directory, a file, a UUID in capitals, and a
        // file named like an assignment.
        std::fs::create_dir_all(dirs.cache.join("notes")).unwrap();
        std::fs::write(dirs.cache.join("notes").join("a.txt"), b"mine").unwrap();
        std::fs::write(dirs.cache.join("keep.txt"), b"mine").unwrap();
        let upper = fresh_id().to_string().to_uppercase();
        std::fs::create_dir_all(dirs.cache.join(&upper)).unwrap();
        let file_named_like_one = fresh_id().to_string();
        std::fs::write(dirs.cache.join(&file_named_like_one), b"mine").unwrap();
        run_loop(&Fake::default(), &stub, &settings(&dir), 1, &|| {})
            .0
            .unwrap();
        let mut expected = vec![
            "keep.txt".to_string(),
            "notes".to_string(),
            upper,
            file_named_like_one,
        ];
        expected.sort();
        assert_eq!(dir.names("cache"), expected);
        assert!(dirs.cache.join("notes").join("a.txt").exists());
        assert!(!dirs.cache_of(orphan).exists());
    }

    #[test]
    fn a_folder_that_is_not_a_state_directory_is_refused() {
        let dir = TempDir::new("foreign-dir");
        let stub = bucket_stub(Reply::ok(fixture()));
        let root = dir.state();
        std::fs::create_dir_all(root.join("cache")).unwrap();
        std::fs::write(root.join("thesis.tex"), b"mine").unwrap();
        std::fs::write(root.join(".draft.tmp"), b"mine").unwrap();
        std::fs::write(root.join("cache").join("notes"), b"mine").unwrap();
        let fake = Fake::default();
        let message = text(run_once(&fake, &stub, &settings(&dir)));
        assert!(message.contains("not a state directory"), "{message}");
        assert!(fake.calls().is_empty());
        assert!(root.join("thesis.tex").exists());
        assert!(root.join(".draft.tmp").exists());
        assert!(root.join("cache").join("notes").exists());
        assert!(!root.join("state.json").exists());
        // An empty folder is fine.
        let empty = TempDir::new("empty-dir");
        std::fs::create_dir_all(empty.state()).unwrap();
        run_loop(&Fake::default(), &stub, &settings(&empty), 1, &|| {})
            .0
            .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn state_directories_open_to_others_are_refused() {
        use std::os::unix::fs::PermissionsExt;
        let stub = bucket_stub(Reply::ok(fixture()));
        for (sub, mode) in [
            ("", 0o777),
            ("", 0o775),
            ("cache", 0o757),
            ("results", 0o770),
        ] {
            let dir = TempDir::new("open-dir");
            let dirs = put_state(&dir.state(), &[]);
            let path = dirs.root.join(sub);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            let fake = Fake::default();
            let message = text(run_once(&fake, &stub, &settings(&dir)));
            assert!(message.contains("other users"), "{sub} {mode:o}: {message}");
            assert!(fake.calls().is_empty());
        }
        // Another owner: judged on the numbers (tests cannot chown).
        assert!(dir_is_private(0o40755, 501, 501));
        assert!(dir_is_private(0o40700, 501, 501));
        assert!(!dir_is_private(0o40700, 0, 501));
        assert!(!dir_is_private(0o40720, 501, 501));
        assert!(!dir_is_private(0o40702, 501, 501));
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
    fn a_bucket_outage_is_waited_out_not_given_back() {
        let dir = TempDir::new("outage");
        // The listing fails twice (the bucket is down), then works.
        let stub = Stub::start_sequences(HashMap::from([
            (
                listing_path(TIC, 1),
                vec![
                    Reply::new(503, "<Error>SlowDown</Error>"),
                    Reply::new(503, "<Error>SlowDown</Error>"),
                    listing(&[pimen_key()]),
                ],
            ),
            (format!("/{}", pimen_key()), vec![Reply::ok(fixture())]),
        ]));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let mut s = settings(&dir);
        s.once = true;
        let (result, waits) = run_loop(&fake, &stub, &s, 10, &|| {});
        assert_eq!(result.unwrap().sent, 1);
        assert!(fake.releases().is_empty(), "{:?}", fake.releases());
        assert_eq!(fake.claim_count(), 1);
        assert_eq!(waits, vec![secs(30), secs(60)]);
    }

    #[test]
    fn a_bucket_outage_past_the_deadline_gives_the_star_back() {
        let dir = TempDir::new("outage-late");
        let stub = Stub::start(HashMap::from([(
            listing_path(TIC, 1),
            Reply::new(503, "<Error>SlowDown</Error>"),
        )]));
        let late = with_deadline(task(&[1]), -3600);
        put_state(&dir.state(), &[entry(&late, Stage::Claimed)]);
        let fake = Fake::default();
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().released, 1);
        assert_eq!(fake.releases(), vec![(late.id, ReleaseReason::Stopped)]);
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

    /// A coordinator that hands out a new task for `sectors` at every claim
    /// (forever, or until `cap` claims: then it answers 401 so the loop stops).
    struct Endless {
        sectors: Vec<u16>,
        cap: usize,
        fake: Fake,
    }

    impl Coordinator for Endless {
        fn link_start(
            &self,
            r: &transit_protocol::LinkRequest,
        ) -> Result<transit_protocol::LinkStart, ApiError> {
            self.fake.link_start(r)
        }
        fn link_poll(&self, c: &str) -> Result<transit_protocol::LinkGranted, ApiError> {
            self.fake.link_poll(c)
        }
        fn claim(&self, r: &ClaimRequest) -> Result<ClaimResponse, ApiError> {
            if self.fake.claim_count() >= self.cap {
                return Err(http(401, r#"{"error":"invalid_token"}"#));
            }
            self.fake.give(&task(&self.sectors));
            self.fake.claim(r)
        }
        fn submit(&self, id: Uuid, s: &ResultSubmission) -> Result<ResultReceipt, ApiError> {
            self.fake.submit(id, s)
        }
        fn release(&self, id: Uuid, r: ReleaseReason) -> Result<(), ApiError> {
            self.fake.release(id, r)
        }
        fn me(&self) -> Result<transit_protocol::MeResponse, ApiError> {
            self.fake.me()
        }
        fn unlink(&self) -> Result<(), ApiError> {
            self.fake.unlink()
        }
        fn upload_campaign(&self, c: &transit_protocol::CampaignFile) -> Result<(), ApiError> {
            self.fake.upload_campaign(c)
        }
        fn campaign_state(&self, n: &str, s: &str) -> Result<(), ApiError> {
            self.fake.campaign_state(n, s)
        }
    }

    /// An engine that answers the fixture's report at once.
    fn quick_engine() -> Engine {
        Arc::new(|_: &[&[u8]]| Ok(expected().0.clone()))
    }

    /// Runs the loop until `seconds` of simulated time have passed.
    fn run_for(
        api: &dyn Coordinator,
        bucket: &Stub,
        s: &Settings,
        seconds: u64,
        engine: impl Into<Option<Engine>>,
    ) -> (Result<Summary>, Vec<Duration>) {
        let stop = AtomicBool::new(false);
        let waits = RefCell::new(Vec::new());
        let clock = Clock::new();
        let sleeper = |d: Duration| {
            clock.advance(d);
            waits.borrow_mut().push(d);
            if clock.elapsed.get() >= secs(seconds) {
                stop.store(true, Ordering::SeqCst);
            }
        };
        let now = || clock.now();
        let hooks = Hooks {
            sleeper: &sleeper,
            jitter: &|d| d,
            now: &now,
            engine: engine.into(),
            analysis_limit: ANALYSIS_LIMIT,
            observer: &print_line,
            thread_start: None,
        };
        let result = run_with(api, &Bucket::local(&bucket.base()), s, &stop, &hooks)
            .map_err(LoopError::into_anyhow);
        (result, waits.into_inner())
    }

    #[test]
    fn tasks_with_no_file_anywhere_do_not_make_the_loop_spin() {
        // A hostile or broken coordinator: every task names only sector 2,
        // which the bucket does not have.
        let dir = TempDir::new("spin");
        let stub = bucket_stub(Reply::ok(fixture()));
        let api = Endless {
            sectors: vec![2],
            cap: 200,
            fake: Fake::default(),
        };
        let mut s = settings(&dir);
        s.once = false;
        let (result, waits) = run_for(&api, &stub, &s, 3600, None);
        let claims = api.fake.claim_count();
        assert!(result.is_ok(), "{claims} claims in an hour: {result:?}");
        // Back-off and the floor between claims: a handful per simulated hour.
        assert!(claims <= 12, "{claims} claims in an hour; waits {waits:?}");
        assert!(
            api.fake
                .releases()
                .iter()
                .all(|(_, r)| *r == ReleaseReason::BadFile)
        );
        assert!(api.fake.submissions().is_empty());
    }

    #[test]
    fn claims_are_spaced_whatever_the_outcome() {
        // Every task is answered at once, so no back-off: the floor alone.
        let dir = TempDir::new("floor");
        let stub = bucket_stub(Reply::ok(fixture()));
        let api = Endless {
            sectors: vec![1],
            cap: 50,
            fake: Fake::default(),
        };
        let mut s = settings(&dir);
        s.once = false;
        let (result, waits) = run_for(&api, &stub, &s, 60, quick_engine());
        assert!(result.is_ok(), "{result:?}");
        let claims = api.fake.claim_count();
        assert!(
            (2..=13).contains(&claims),
            "{claims} claims in a minute: {waits:?}"
        );
        assert!(waits.iter().all(|w| *w >= secs(MIN_CLAIM_GAP)), "{waits:?}");
        assert_eq!(api.fake.submissions().len(), claims);
    }

    fn saved_state(dir: &TempDir) -> State {
        serde_json::from_slice(&std::fs::read(dir.state().join("state.json")).unwrap()).unwrap()
    }

    #[test]
    fn a_panicking_analysis_is_tried_twice_then_given_back() {
        let dir = TempDir::new("panic");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let engine: Engine = {
            let calls = Arc::clone(&calls);
            Arc::new(move |_: &[&[u8]]| {
                calls.fetch_add(1, Ordering::SeqCst);
                panic!("engine bug")
            })
        };
        let mut s = settings(&dir);
        s.once = false;
        let (result, _) = run_engine(&fake, &stub, &s, 4, &|| {}, engine);
        // The loop went on after each panic.
        let summary = result.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), MAX_ATTEMPTS as usize);
        assert_eq!(fake.releases(), vec![(t.id, ReleaseReason::BadFile)]);
        assert_eq!(summary.released, 1);
        assert!(fake.submissions().is_empty());
        assert_eq!(state_entries(&dir), 0);
        assert!(dir.names("cache").is_empty());
    }

    #[test]
    fn the_attempt_is_recorded_before_the_analysis_starts() {
        let dir = TempDir::new("attempt");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let engine: Engine = {
            let seen = Arc::clone(&seen);
            let path = dir.state().join("state.json");
            Arc::new(move |files: &[&[u8]]| {
                let state: State = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                seen.lock().unwrap().push(state.entries[0].attempts);
                (searches::TESS.run)(files)
            })
        };
        let (result, _) = run_engine(&fake, &stub, &settings(&dir), 1, &|| {}, engine);
        assert_eq!(result.unwrap().sent, 1);
        assert_eq!(*seen.lock().unwrap(), vec![1]);
    }

    #[test]
    fn an_analysis_the_volunteer_stops_is_not_counted_as_an_attempt() {
        // Ctrl-C during the analysis: from then on the attempt is not on
        // disk, so a second Ctrl-C (which ends the process at once) on two
        // runs does not give the star back as a bad file.
        let dir = TempDir::new("stop-uncounted");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let mut e = entry(&t, Stage::Downloaded);
        e.attempts = MAX_ATTEMPTS - 1;
        let dirs = put_state(&dir.state(), &[e]);
        put_cache(&dirs, t.id, &fixture());
        let fake = Fake::default();
        let stop: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let engine: Engine = {
            let seen = Arc::clone(&seen);
            let path = dir.state().join("state.json");
            Arc::new(move |files: &[&[u8]]| {
                let on_disk = || {
                    let state: State =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    state.entries[0].attempts
                };
                seen.lock().unwrap().push(on_disk());
                stop.store(true, Ordering::SeqCst);
                // The program looks at the flag every half second.
                let end = Instant::now() + Duration::from_secs(3);
                while on_disk() != MAX_ATTEMPTS - 1 && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(50));
                }
                seen.lock().unwrap().push(on_disk());
                (searches::TESS.run)(files)
            })
        };
        let hooks = Hooks {
            engine: Some(engine),
            ..plain_hooks(&|_| {}, &|d| d)
        };
        let summary = run_with(
            &fake,
            &Bucket::local(&stub.base()),
            &settings(&dir),
            stop,
            &hooks,
        )
        .unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![MAX_ATTEMPTS, MAX_ATTEMPTS - 1]);
        // The analysis that did finish is kept as usual.
        assert_eq!(summary.analysed, 1);
        assert!(fake.releases().is_empty(), "{:?}", fake.releases());
    }

    #[test]
    fn a_task_whose_analysis_was_interrupted_twice_is_given_back_at_start() {
        // Two earlier runs died during the analysis (killed, out of memory).
        let dir = TempDir::new("interrupted-twice");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let mut e = entry(&t, Stage::Downloaded);
        e.attempts = MAX_ATTEMPTS;
        let dirs = put_state(&dir.state(), &[e]);
        put_cache(&dirs, t.id, &fixture());
        let fake = Fake::default();
        let engine: Engine = Arc::new(|_: &[&[u8]]| panic!("must not run"));
        let (result, _) = run_engine(&fake, &stub, &settings(&dir), 1, &|| {}, engine);
        assert_eq!(result.unwrap().released, 1);
        assert_eq!(fake.releases(), vec![(t.id, ReleaseReason::BadFile)]);
        assert_eq!(state_entries(&dir), 0);
        // Once only: the next attempt still runs.
        let dir = TempDir::new("interrupted-once");
        let t = task(&[1]);
        let mut e = entry(&t, Stage::Downloaded);
        e.attempts = MAX_ATTEMPTS - 1;
        let dirs = put_state(&dir.state(), &[e]);
        put_cache(&dirs, t.id, &fixture());
        let fake = Fake::default();
        assert_eq!(run_once(&fake, &stub, &settings(&dir)).unwrap().sent, 1);
    }

    #[test]
    fn an_analysis_past_the_wall_clock_limit_stops_the_program() {
        let dir = TempDir::new("wallclock");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let engine: Engine = Arc::new(|_: &[&[u8]]| {
            std::thread::sleep(Duration::from_secs(3));
            Err("too late".into())
        });
        let started = Instant::now();
        let (result, _) = run_limited(
            &fake,
            &stub,
            &settings(&dir),
            1,
            &|| {},
            engine,
            Duration::from_millis(200),
        );
        let message = text(result);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "it waited for the engine"
        );
        assert!(message.contains("TIC 261136679"), "{message}");
        assert!(message.contains("more than"), "{message}");
        // The attempt is on disk for the next start; nothing was given back.
        let state = saved_state(&dir);
        assert_eq!(state.entries[0].attempts, 1);
        assert_eq!(state.entries[0].stage, Stage::Downloaded);
        assert!(fake.releases().is_empty());
    }

    #[test]
    fn a_report_with_no_sector_is_given_back_not_sent() {
        let dir = TempDir::new("nosector");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let engine: Engine = Arc::new(|files: &[&[u8]]| {
            // Every field kept as written (the parameters byte for byte),
            // with no sector and no signal.
            use serde_json::value::RawValue;
            let json = (searches::TESS.run)(files)?;
            let mut fields: std::collections::BTreeMap<String, Box<RawValue>> =
                serde_json::from_str(&json).unwrap();
            for name in ["sectors", "periodic", "dips"] {
                fields.insert(name.into(), RawValue::from_string("[]".into()).unwrap());
            }
            Ok(serde_json::to_string(&fields).unwrap())
        });
        let (result, _) = run_engine(&fake, &stub, &settings(&dir), 1, &|| {}, engine);
        assert_eq!(result.unwrap().released, 1);
        assert_eq!(fake.releases(), vec![(t.id, ReleaseReason::BadFile)]);
        assert!(fake.submissions().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_sent_result_that_cannot_be_removed_stops_the_run() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, stub, t, dirs) = saved_result("unremovable");
        // The site takes the result, then the folder cannot be changed.
        struct Locking<'a>(Fake, &'a Path);
        impl Coordinator for Locking<'_> {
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
                self.0.claim(r)
            }
            fn submit(&self, id: Uuid, s: &ResultSubmission) -> Result<ResultReceipt, ApiError> {
                std::fs::set_permissions(self.1, std::fs::Permissions::from_mode(0o500)).unwrap();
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
        let api = Locking(Fake::default(), &dirs.results);
        let mut s = settings(&dir);
        s.once = false;
        let (result, _) = run_loop(&api, &stub, &s, 3, &|| {});
        std::fs::set_permissions(&dirs.results, std::fs::Permissions::from_mode(0o700)).unwrap();
        let message = text(result);
        assert!(message.contains("could not delete"), "{message}");
        // Sent once, and never again.
        assert_eq!(api.0.submissions().len(), 1);
        assert_eq!(api.0.claim_count(), 0);
        assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
    }

    #[test]
    fn results_made_under_another_token_are_set_aside() {
        let (dir, stub, t, _) = saved_result("owner");
        let mut state = saved_state(&dir);
        state.owner = Some("aaaaaaaa".into());
        std::fs::write(
            dir.state().join("state.json"),
            serde_json::to_vec(&state).unwrap(),
        )
        .unwrap();
        let fake = Fake::default();
        let mut s = settings(&dir);
        s.owner = Some("bbbbbbbb".into());
        let (result, _) = run_loop(&fake, &stub, &s, 1, &|| {});
        assert_eq!(result.unwrap().sent, 0);
        assert!(fake.submissions().is_empty());
        // The old assignments are not this token's to give back either.
        assert!(fake.releases().is_empty());
        assert_eq!(dir.names("results"), vec![format!("{}.json.foreign", t.id)]);
        let state = saved_state(&dir);
        assert!(state.entries.is_empty());
        assert_eq!(state.owner.as_deref(), Some("bbbbbbbb"));
        // The same token sends as usual, and a state of no token is adopted.
        for recorded in [Some("bbbbbbbb"), None] {
            let (dir, stub, _, _) = saved_result("owner-same");
            let mut state = saved_state(&dir);
            state.owner = recorded.map(str::to_string);
            std::fs::write(
                dir.state().join("state.json"),
                serde_json::to_vec(&state).unwrap(),
            )
            .unwrap();
            let fake = Fake::default();
            let mut s = settings(&dir);
            s.owner = Some("bbbbbbbb".into());
            assert_eq!(run_once(&fake, &stub, &s).unwrap().sent, 1, "{recorded:?}");
            assert_eq!(saved_state(&dir).owner.as_deref(), Some("bbbbbbbb"));
        }
    }

    // -- limits and interruption ----------------------------------------------

    #[cfg(unix)]
    #[test]
    fn an_ignored_signal_stays_ignored() {
        // Started with SIGINT ignored (as `nohup` and some service managers
        // do): Ctrl-C must not start to stop the loop.
        // SAFETY: only this test changes these dispositions; both are put
        // back to the default before it ends.
        let (int_after, term_after) = unsafe {
            libc::signal(libc::SIGINT, libc::SIG_IGN);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            interrupt_flag();
            (
                libc::signal(libc::SIGINT, libc::SIG_DFL),
                libc::signal(libc::SIGTERM, libc::SIG_DFL),
            )
        };
        assert_eq!(int_after, libc::SIG_IGN);
        let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        assert_eq!(term_after, handler);
    }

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
            &plain_hooks(&|_| panic!("no waiting"), &|d| d),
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
            &plain_hooks(&|_| panic!("no waiting"), &|d| d),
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
    fn compute_switched_off_ends_a_run_with_max_tasks_too() {
        let dir = TempDir::new("off-max");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Err(http(404, "{}")));
        let mut s = settings(&dir);
        s.once = false;
        s.max_tasks = Some(3);
        let (result, waits) = run_loop(&fake, &stub, &s, 5, &|| {});
        assert_eq!(result.unwrap().stopped, Stopped::ComputeOff);
        assert!(waits.is_empty(), "{waits:?}");
        assert_eq!(fake.me_count(), 0);
    }

    #[test]
    fn no_wait_ends_with_the_limit_too_when_computing_is_off() {
        let dir = TempDir::new("off-nowait");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Err(http(404, "{}")));
        let mut s = settings(&dir);
        s.once = false;
        s.no_wait = true;
        let (result, waits) = run_loop(&fake, &stub, &s, 5, &|| {});
        assert_eq!(result.unwrap().stopped, Stopped::ComputeOff);
        assert!(waits.is_empty(), "{waits:?}");
    }

    #[test]
    fn without_a_limit_a_switch_off_is_waited_out_and_the_work_goes_on() {
        let dir = TempDir::new("pause");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Err(http(404, "{}")));
        // The probes while paused: off, off, out of reach, off, then on.
        for answer in [
            Err(http(404, "{}")),
            Err(http(404, r#"{"error":"not_found"}"#)),
            Err(ApiError::Network("down".into())),
            Err(http(404, "{}")),
        ] {
            fake.mes.borrow_mut().push_back(answer);
        }
        fake.give(&t);
        let mut s = settings(&dir);
        s.once = false;
        let (result, waits) = run_loop(&fake, &stub, &s, 7, &|| {});
        let summary = result.unwrap();
        // Long waits that double up to the cap, then the next turn at once.
        assert_eq!(
            waits[..5],
            [secs(300), secs(600), secs(1200), secs(2400), secs(3600)]
        );
        assert_eq!((summary.sent, summary.analysed), (1, 1));
        assert_eq!(summary.stopped, Stopped::Interrupted);
        // While paused only the computer's own counts are asked for.
        assert_eq!(fake.me_count(), 5);
        assert_eq!(fake.claim_count(), 3, "{:?}", fake.calls());
        assert_eq!(fake.submissions().len(), 1);
    }

    #[test]
    fn a_finished_result_is_left_untouched_while_computing_is_paused() {
        let (dir, stub, t, _) = saved_result("pause-result");
        let fake = Fake::default();
        fake.submits.borrow_mut().push_back(Err(http(404, "{}")));
        fake.claims.borrow_mut().push_back(Err(http(404, "{}")));
        fake.mes.borrow_mut().push_back(Err(http(404, "{}")));
        let mut s = settings(&dir);
        s.once = false;
        let results = dir.state().join("results");
        let state = dir.state();
        let paused = std::cell::Cell::new(0);
        let kept = || {
            // The two waits of the pause; the third is the idle one after.
            paused.set(paused.get() + 1);
            if paused.get() > 2 {
                return;
            }
            assert_eq!(std::fs::read_dir(&results).unwrap().count(), 1);
            // The 404 is explained by the switch-off: it does not count
            // towards dropping the result.
            let saved: State =
                serde_json::from_slice(&std::fs::read(state.join("state.json")).unwrap()).unwrap();
            assert!(saved.entries.iter().all(|e| e.not_found == 0), "{saved:?}");
        };
        let (result, waits) = run_loop(&fake, &stub, &s, 3, &kept);
        let summary = result.unwrap();
        assert_eq!(waits[..2], [secs(300), secs(600)]);
        assert_eq!((summary.sent, summary.dropped), (1, 0));
        // Once before the switch-off was noticed, once after it ended.
        let subs = fake.submissions();
        assert_eq!(subs.len(), 2);
        assert!(subs.iter().all(|(id, _)| *id == t.id));
        assert!(dir.names("results").is_empty());
    }

    #[test]
    fn a_pause_is_long_jittered_capped_and_never_spins() {
        let pause = Pause::default();
        let longest: Vec<u64> = (1..=8).map(|n| pause_seconds(pause, n, &|d| d)).collect();
        assert_eq!(longest, vec![300, 600, 1200, 2400, 3600, 3600, 3600, 3600]);
        assert_eq!(pause_seconds(pause, u32::MAX, &|d| d), 3600);
        // The jitter takes off at most half.
        let shortest: Vec<u64> = (1..=6).map(|n| pause_seconds(pause, n, &|_| 0)).collect();
        assert_eq!(shortest, vec![150, 300, 600, 1200, 1800, 1800]);
        for n in 1..=10 {
            for _ in 0..50 {
                let w = pause_seconds(pause, n, &random_upto);
                assert!((150..=3600).contains(&w), "{w}");
            }
        }
        // A short pause (the end-to-end harness) still never spins.
        let short = Pause { first: 1, cap: 2 };
        assert!((1..=2).all(|n| pause_seconds(short, n, &|_| 0) >= 1));
    }

    #[test]
    fn a_stop_while_paused_ends_the_run_and_keeps_everything() {
        let (dir, stub, _, _) = saved_result("pause-stop");
        let fake = Fake::default();
        for _ in 0..5 {
            fake.submits.borrow_mut().push_back(Err(http(404, "{}")));
            fake.claims.borrow_mut().push_back(Err(http(404, "{}")));
            fake.mes.borrow_mut().push_back(Err(http(404, "{}")));
        }
        let mut s = settings(&dir);
        s.once = false;
        let (result, waits) = run_loop(&fake, &stub, &s, 1, &|| {});
        let summary = result.unwrap();
        assert_eq!(summary.stopped, Stopped::Interrupted);
        assert_eq!(waits, vec![secs(300)]);
        assert_eq!(summary.waiting, 1);
        assert_eq!(dir.names("results").len(), 1);
        assert_eq!(fake.me_count(), 0);
    }

    #[test]
    fn no_wait_ends_when_the_site_has_no_star() {
        let dir = TempDir::new("nowait");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        let mut s = settings(&dir);
        s.no_wait = true;
        let (result, waits) = run_loop(&fake, &stub, &s, 5, &|| {});
        let summary = result.unwrap();
        assert_eq!((summary.sent, summary.stopped), (0, Stopped::NoWork));
        assert!(waits.is_empty(), "{waits:?}");
        assert_eq!(fake.claim_count(), 1);
    }

    #[test]
    fn no_wait_sends_what_it_holds_before_it_ends() {
        let dir = TempDir::new("nowait-held");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::with_task(&task(&[1]));
        let mut s = settings(&dir);
        s.once = false;
        s.no_wait = true;
        let (result, waits) = run_loop(&fake, &stub, &s, 5, &|| {});
        let summary = result.unwrap();
        assert_eq!((summary.sent, summary.stopped), (1, Stopped::NoWork));
        assert_eq!(waits, vec![secs(MIN_CLAIM_GAP)]);
        assert_eq!(fake.claim_count(), 2);
    }

    #[test]
    fn once_without_no_wait_still_waits_for_a_star() {
        let dir = TempDir::new("once-waits");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(result.unwrap().stopped, Stopped::Interrupted);
        assert_eq!(waits, vec![secs(900)]);
    }

    // -- a claim cut short ----------------------------------------------------

    fn intent_path(dir: &TempDir) -> PathBuf {
        dir.state().join(INTENT_FILE)
    }

    fn put_intent(dir: &TempDir, held: &[Uuid]) {
        put_keyed_intent(dir, held, None);
    }

    fn put_keyed_intent(dir: &TempDir, held: &[Uuid], key: Option<Uuid>) {
        let intent = ClaimIntent {
            at: unix_now() - 600,
            held: held.to_vec(),
            key,
        };
        write_atomic(
            &dir.state(),
            INTENT_FILE,
            &serde_json::to_vec(&intent).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn the_claim_intent_is_on_disk_while_the_claim_is_out_and_gone_after() {
        let dir = TempDir::new("intent");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        *fake.watch.borrow_mut() = Some(intent_path(&dir));
        let summary = run_once(&fake, &stub, &settings(&dir)).unwrap();
        assert_eq!(summary.sent, 1);
        assert_eq!(*fake.seen_intent.borrow(), vec![true]);
        assert!(!intent_path(&dir).exists());
        assert!(!summary.lost_claim);
    }

    fn intent_key(dir: &TempDir) -> Option<Uuid> {
        let bytes = std::fs::read(intent_path(dir)).ok()?;
        serde_json::from_slice::<ClaimIntent>(&bytes).ok()?.key
    }

    #[test]
    fn the_claim_intent_goes_whatever_the_answer() {
        // Any answer the site gave: the claim is settled.
        for answer in [
            Err(http(404, "{}")),
            Err(http(409, r#"{"error":"engine_mismatch"}"#)),
        ] {
            let dir = TempDir::new("intent-answers");
            let stub = bucket_stub(Reply::ok(fixture()));
            let fake = Fake::default();
            fake.claims.borrow_mut().push_back(answer);
            let _ = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
            assert!(!intent_path(&dir).exists());
        }
        // A task refused here, and given back.
        let dir = TempDir::new("intent-refused");
        let stub = bucket_stub(Reply::ok(fixture()));
        let mut t = task(&[1]);
        t.params = "{}".into();
        let fake = Fake::with_task(&t);
        let _ = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert_eq!(fake.releases().len(), 1);
        assert!(!intent_path(&dir).exists());
    }

    #[test]
    fn a_claim_whose_answer_may_be_lost_keeps_its_key() {
        // No answer, or one that may hide a claim the site made: the record
        // stays, with its key, for the next claim or the next start.
        for answer in [Err(ApiError::Network("down".into())), Err(http(503, "{}"))] {
            let dir = TempDir::new("intent-kept");
            let stub = bucket_stub(Reply::ok(fixture()));
            let fake = Fake::default();
            fake.claims.borrow_mut().push_back(answer);
            let _ = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
            let sent = fake.claim_keys.borrow()[0];
            assert!(sent.is_some());
            assert_eq!(intent_key(&dir), sent);
        }
    }

    #[test]
    fn each_claim_carries_a_new_key_written_down_before_it_goes_out() {
        let dir = TempDir::new("intent-keys");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        fake.give(&task(&[1]));
        fake.give(&task(&[1]));
        let mut s = settings(&dir);
        s.once = false;
        s.max_tasks = Some(2);
        let (result, _) = run_loop(&fake, &stub, &s, 10, &|| {});
        assert_eq!(result.unwrap().sent, 2);
        let keys = fake.claim_keys.borrow().clone();
        assert!(keys.len() >= 2, "{keys:?}");
        assert!(keys.iter().all(Option::is_some), "{keys:?}");
        assert_ne!(keys[0], keys[1]);
        assert!(!intent_path(&dir).exists());
    }

    #[test]
    fn a_lost_claim_answer_is_asked_again_with_the_same_key() {
        let dir = TempDir::new("intent-lost-answer");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        // The site hands out `t`, and its answer never arrives.
        fake.lose_next_answer.set(true);
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 5, &|| {});
        let summary = result.unwrap();
        assert_eq!(summary.sent, 1);
        let keys = fake.claim_keys.borrow().clone();
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert_eq!(keys[0], keys[1]);
        // The very assignment the site made is the one done and sent.
        assert_eq!(fake.submissions()[0].0, t.id);
        assert!(fake.releases().is_empty());
        assert!(!intent_path(&dir).exists());
    }

    #[test]
    fn a_crash_between_the_answer_and_the_state_write_is_picked_up_at_the_next_start() {
        let dir = TempDir::new("intent-crash");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        fake.crash_on_next_answer.set(true);
        let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_loop(&fake, &stub, &settings(&dir), 5, &|| {})
        }));
        assert!(died.is_err());
        // The site holds `t` for this computer; the program kept nothing of it.
        let key = fake.claim_keys.borrow()[0];
        assert!(key.is_some());
        assert_eq!(intent_key(&dir), key);
        let saved: State =
            serde_json::from_slice(&std::fs::read(dir.state().join("state.json")).unwrap())
                .unwrap();
        assert!(saved.entries.is_empty());
        fake.live
            .borrow_mut()
            .push(transit_protocol::LiveAssignment {
                id: t.id,
                tic: t.tic,
                campaign: t.campaign.clone(),
                deadline: t.deadline,
            });

        // The next start asks again with the same key and does that star.
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 5, &|| {});
        let summary = result.unwrap();
        assert_eq!(summary.sent, 1);
        assert!(!summary.lost_claim);
        let keys = fake.claim_keys.borrow().clone();
        assert_eq!(keys, vec![key, key]);
        assert_eq!(fake.submissions()[0].0, t.id);
        // Not given back: it is the star the program now works on.
        assert!(fake.releases().is_empty(), "{:?}", fake.releases());
        assert!(!intent_path(&dir).exists());
    }

    #[test]
    fn a_key_the_site_answers_with_no_task_is_forgotten() {
        let dir = TempDir::new("intent-key-over");
        let stub = bucket_stub(Reply::ok(fixture()));
        put_state(&dir.state(), &[]);
        let key = Uuid::from_u128(0x6f1c_2a4e);
        put_keyed_intent(&dir, &[], Some(key));
        let fake = Fake::default();
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert!(!result.unwrap().lost_claim);
        assert_eq!(fake.claim_keys.borrow()[0], Some(key));
        assert!(!intent_path(&dir).exists());
    }

    /// A start after a claim cut short: the record holds `key`, and the
    /// site answers that key with no task (its assignment is over), then
    /// hands out `t` to the next claim.
    fn old_key_then_a_star(dir: &TempDir, key: Uuid, t: &Task) -> Fake {
        put_state(&dir.state(), &[]);
        put_keyed_intent(dir, &[], Some(key));
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Ok(ClaimResponse {
            task: None,
            retry_after: Some(900),
        }));
        fake.give(t);
        fake
    }

    #[test]
    fn an_old_key_answered_with_no_task_is_followed_at_once_by_a_new_claim() {
        let dir = TempDir::new("old-key-again");
        let stub = bucket_stub(Reply::ok(fixture()));
        let key = Uuid::from_u128(0x01d_6e7);
        let t = task(&[1]);
        let fake = old_key_then_a_star(&dir, key, &t);
        let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 5, &|| {});
        assert_eq!(result.unwrap().sent, 1);
        let keys = fake.claim_keys.borrow().clone();
        assert_eq!(keys[0], Some(key));
        assert!(keys[1].is_some() && keys[1] != Some(key), "{keys:?}");
        // Between the two claims only the usual gap between claims, not
        // the site's idle wait.
        assert_eq!(waits, vec![secs(MIN_CLAIM_GAP)]);
        assert_eq!(fake.submissions()[0].0, t.id);
    }

    #[test]
    fn an_old_key_answered_with_no_task_does_not_end_a_no_wait_run() {
        let dir = TempDir::new("old-key-no-wait");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = old_key_then_a_star(&dir, Uuid::from_u128(0x01d_6e8), &t);
        let mut s = settings(&dir);
        s.once = false;
        s.no_wait = true;
        let (result, _) = run_loop(&fake, &stub, &s, 5, &|| {});
        let summary = result.unwrap();
        assert_eq!(summary.sent, 1);
        assert_eq!(summary.stopped, Stopped::NoWork);
        assert_eq!(fake.submissions()[0].0, t.id);
    }

    #[test]
    fn a_new_key_answered_with_no_task_is_not_asked_again_at_once() {
        let dir = TempDir::new("new-key-empty");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        let (result, waits) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        result.unwrap();
        assert_eq!(fake.claim_count(), 1);
        assert_eq!(waits, vec![secs(900)]);
    }

    #[test]
    fn a_live_assignment_this_computer_does_not_hold_is_given_back_at_start() {
        let dir = TempDir::new("live-unknown");
        let stub = bucket_stub(Reply::ok(fixture()));
        let held = task(&[1]);
        let lost = task(&[1]);
        put_state(&dir.state(), &[entry(&held, Stage::Claimed)]);
        // The last run stopped around a claim (a record of an older version,
        // without a key: nothing to ask again).
        put_intent(&dir, &[held.id]);
        let fake = Fake::default();
        for t in [&held, &lost] {
            fake.live
                .borrow_mut()
                .push(transit_protocol::LiveAssignment {
                    id: t.id,
                    tic: t.tic,
                    campaign: t.campaign.clone(),
                    deadline: t.deadline,
                });
        }
        let summary = run_once(&fake, &stub, &settings(&dir)).unwrap();
        assert_eq!(fake.releases(), vec![(lost.id, ReleaseReason::Stopped)]);
        assert_eq!(summary.released, 1);
        // The star it holds is done as usual.
        assert_eq!(summary.sent, 1);
        assert_eq!(fake.submissions()[0].0, held.id);
        // Without a record of a claim cut short, the list is not even asked for.
        let dir = TempDir::new("live-unasked");
        put_state(&dir.state(), &[entry(&held, Stage::Claimed)]);
        let fake = Fake::default();
        fake.live
            .borrow_mut()
            .push(transit_protocol::LiveAssignment {
                id: lost.id,
                tic: lost.tic,
                campaign: lost.campaign.clone(),
                deadline: lost.deadline,
            });
        run_once(&fake, &stub, &settings(&dir)).unwrap();
        assert_eq!(fake.me_count(), 0);
        assert!(fake.releases().is_empty());
    }

    #[test]
    fn a_keyed_claim_record_never_gives_back_stars_this_computer_does_not_hold() {
        // Another `work` with the same connection and another `--state-dir`
        // holds `other`. The keyed claim brings back what this run lost, so
        // nothing listed as live is given back, whatever the claim answers.
        let other = task(&[1]);
        let lost = task(&[1]);
        for brings_back in [false, true] {
            let dir = TempDir::new("keyed-no-give-back");
            let stub = bucket_stub(Reply::ok(fixture()));
            put_state(&dir.state(), &[]);
            put_keyed_intent(&dir, &[], Some(Uuid::from_u128(0x5eed)));
            let fake = if brings_back {
                Fake::with_task(&lost)
            } else {
                Fake::default()
            };
            fake.live
                .borrow_mut()
                .push(transit_protocol::LiveAssignment {
                    id: other.id,
                    tic: other.tic,
                    campaign: other.campaign.clone(),
                    deadline: other.deadline,
                });
            let (result, _) = run_loop(&fake, &stub, &settings(&dir), 2, &|| {});
            result.unwrap();
            assert!(fake.releases().is_empty(), "{:?}", fake.releases());
            assert_eq!(fake.me_count(), 0);
            assert!(!intent_path(&dir).exists());
        }
    }

    #[test]
    fn a_site_without_the_live_list_or_without_an_answer_changes_nothing_at_start() {
        // `me` failing at start (computing off, the network) is no reason to stop.
        for answer in [Err(http(404, "{}")), Err(ApiError::Network("down".into()))] {
            let dir = TempDir::new("live-none");
            let stub = bucket_stub(Reply::ok(fixture()));
            put_state(&dir.state(), &[]);
            put_intent(&dir, &[]);
            let t = task(&[1]);
            let fake = Fake::with_task(&t);
            fake.mes.borrow_mut().push_back(answer);
            let summary = run_once(&fake, &stub, &settings(&dir)).unwrap();
            assert_eq!(fake.me_count(), 1);
            assert_eq!(summary.sent, 1);
            assert!(fake.releases().is_empty());
        }
        // An old site: no `live` at all.
        let dir = TempDir::new("live-old");
        let stub = bucket_stub(Reply::ok(fixture()));
        put_state(&dir.state(), &[]);
        put_intent(&dir, &[]);
        let fake = Fake::with_task(&task(&[1]));
        assert_eq!(run_once(&fake, &stub, &settings(&dir)).unwrap().sent, 1);
        assert_eq!(fake.me_count(), 1);
        assert!(fake.releases().is_empty());
    }

    #[test]
    fn an_interrupted_claim_is_reported_at_the_next_start() {
        let dir = TempDir::new("intent-lost");
        let stub = bucket_stub(Reply::ok(fixture()));
        put_state(&dir.state(), &[]);
        put_intent(&dir, &[]);
        let fake = Fake::default();
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        assert!(result.unwrap().lost_claim);
        assert!(!intent_path(&dir).exists());
    }

    #[test]
    fn a_claim_saved_before_the_crash_is_not_reported() {
        let dir = TempDir::new("intent-saved");
        let stub = bucket_stub(Reply::ok(fixture()));
        let old = task(&[1]);
        let new = task(&[1]);
        put_state(
            &dir.state(),
            &[entry(&old, Stage::Claimed), entry(&new, Stage::Claimed)],
        );
        // `old` was held when the claim went out; `new` is what it brought.
        put_intent(&dir, &[old.id]);
        let fake = Fake::default();
        let mut s = settings(&dir);
        s.once = false;
        s.max_tasks = Some(2);
        let (result, _) = run_loop(&fake, &stub, &s, 1, &|| {});
        assert!(!result.unwrap().lost_claim);
        assert!(!intent_path(&dir).exists());
        // An intent whose claim brought nothing new is reported.
        let dir = TempDir::new("intent-unmatched");
        put_state(&dir.state(), &[entry(&old, Stage::Claimed)]);
        put_intent(&dir, &[old.id]);
        let (result, _) = run_loop(&Fake::default(), &stub, &settings(&dir), 1, &|| {});
        assert!(result.unwrap().lost_claim);
    }

    #[test]
    fn a_damaged_claim_intent_is_reported_and_removed() {
        let dir = TempDir::new("intent-damaged");
        let stub = bucket_stub(Reply::ok(fixture()));
        put_state(&dir.state(), &[]);
        std::fs::write(intent_path(&dir), b"not json").unwrap();
        let (result, _) = run_loop(&Fake::default(), &stub, &settings(&dir), 1, &|| {});
        assert!(result.unwrap().lost_claim);
        assert!(!intent_path(&dir).exists());
    }

    #[test]
    fn a_state_directory_with_a_claim_intent_is_ours() {
        let dir = TempDir::new("intent-own");
        std::fs::create_dir_all(dir.state()).unwrap();
        std::fs::write(intent_path(&dir), b"{}").unwrap();
        assert!(refuse_foreign(&dir.state()).is_ok());
    }

    #[test]
    fn the_summary_counts_stars_analysed_and_results_waiting() {
        let dir = TempDir::new("summary");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::with_task(&task(&[1]));
        let summary = run_once(&fake, &stub, &settings(&dir)).unwrap();
        assert_eq!((summary.analysed, summary.sent, summary.waiting), (1, 1, 0));
        // A result that cannot be sent is counted as waiting.
        let dir = TempDir::new("summary-waiting");
        let fake = Fake::with_task(&task(&[1]));
        for _ in 0..3 {
            fake.submits
                .borrow_mut()
                .push_back(Err(ApiError::Network("down".into())));
        }
        let (result, _) = run_loop(&fake, &stub, &settings(&dir), 1, &|| {});
        let summary = result.unwrap();
        assert_eq!((summary.analysed, summary.sent, summary.waiting), (1, 0, 1));
    }

    #[test]
    fn the_closing_line_is_plain() {
        let mut summary = Summary {
            analysed: 1,
            sent: 1,
            ..Summary::default()
        };
        assert_eq!(
            closing_line(&summary),
            "This run: 1 star analysed, 1 result sent; nothing is waiting to be sent."
        );
        summary.analysed = 3;
        summary.sent = 2;
        summary.waiting = 2;
        assert_eq!(
            closing_line(&summary),
            "This run: 3 stars analysed, 2 results sent; 2 results are waiting to be sent \
             (at the next start of `naturae work`)."
        );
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
        let (result, waits) = run_loop(&fake, &stub, &s, 5, &|| {});
        let summary = result.unwrap();
        assert_eq!((summary.sent, summary.stopped), (2, Stopped::Limit));
        assert_eq!(fake.claim_count(), 2);
        // The second claim waits for the floor between claims.
        assert_eq!(waits, vec![secs(MIN_CLAIM_GAP)]);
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

    /// Every file and directory under `root`, with what the scan found.
    /// Asserts that none holds a token and, on Unix, that each is private:
    /// files `0600`, directories `0700`.
    fn scan_private(root: &Path, seen: &std::sync::Mutex<Vec<String>>) {
        let mut stack = vec![root.to_path_buf()];
        while let Some(path) = stack.pop() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&path).unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o700, "{} mode {mode:o}", path.display());
            }
            for e in std::fs::read_dir(&path).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                // Windows lets nobody read a file while it is locked.
                if cfg!(windows) && p.ends_with("lock") {
                    seen.lock().unwrap().push(p.display().to_string());
                    continue;
                }
                let bytes = std::fs::read(&p).unwrap();
                let body = String::from_utf8_lossy(&bytes).into_owned();
                assert!(!body.contains("nct_"), "{}", p.display());
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = std::fs::metadata(&p).unwrap().permissions().mode();
                    assert_eq!(mode & 0o777, 0o600, "{} mode {mode:o}", p.display());
                }
                seen.lock().unwrap().push(p.display().to_string());
            }
        }
    }

    #[test]
    fn state_files_are_private_and_hold_no_token() {
        for existing in [false, true] {
            let dir = TempDir::new("private");
            if existing {
                // A folder the volunteer made with the usual, wider modes.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
                    for sub in ["", "cache", "results"] {
                        std::fs::DirBuilder::new()
                            .mode(0o755)
                            .create(dir.state().join(sub))
                            .unwrap();
                    }
                    std::fs::set_permissions(dir.state(), std::fs::Permissions::from_mode(0o755))
                        .unwrap();
                }
                #[cfg(not(unix))]
                std::fs::create_dir_all(dir.state()).unwrap();
            }
            let stub = bucket_stub(Reply::ok(fixture()));
            let t = task(&[1]);
            let fake = Fake::with_task(&t);
            fake.submits
                .borrow_mut()
                .push_back(Err(ApiError::Network("down".into())));
            let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
            let root = dir.state();
            // During the analysis the downloaded files are in the cache.
            let engine: Engine = {
                let seen = Arc::clone(&seen);
                let root = root.clone();
                Arc::new(move |files: &[&[u8]]| {
                    scan_private(&root, &seen);
                    (searches::TESS.run)(files)
                })
            };
            // While a result waits, everything on disk is scanned again.
            let look = || scan_private(&root, &seen);
            let (result, _) = run_engine(&fake, &stub, &settings(&dir), 5, &look, engine);
            assert_eq!(result.unwrap().sent, 1, "existing {existing}");
            let seen = seen.lock().unwrap().clone();
            assert!(seen.iter().any(|p| p.ends_with("state.json")), "{seen:?}");
            assert!(
                seen.iter()
                    .any(|p| p.ends_with(NAME) && p.contains("cache")),
                "{seen:?}"
            );
            assert!(
                seen.iter()
                    .any(|p| p.ends_with(".json") && p.contains("results")),
                "{seen:?}"
            );
            assert!(seen.iter().any(|p| p.ends_with("lock")), "{seen:?}");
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
        // same body. A 404 on the result keeps that result and the loop goes
        // on; a 404 on the claim means computing is off: a run with a limit
        // stops, one without waits.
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
        s.max_tasks = Some(5);
        let (result, waits) = run_loop(&api, &bucket, &s, 5, &|| {});
        let summary = result.unwrap();
        // The result is kept for later; the claim's 404 stops the loop.
        assert_eq!((summary.dropped, summary.sent), (0, 0));
        assert_eq!(summary.stopped, Stopped::ComputeOff);
        assert!(waits.is_empty());
        assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
        assert_eq!(site.seen().len(), 2, "{:?}", site.seen());
        // Without a limit the same answers make it wait.
        s.max_tasks = None;
        let (result, waits) = run_loop(&api, &bucket, &s, 1, &|| {});
        assert_eq!(result.unwrap().stopped, Stopped::Interrupted);
        assert_eq!(waits, vec![secs(PAUSE_FIRST)]);
        assert_eq!(dir.names("results"), vec![format!("{}.json", t.id)]);
        assert_eq!(site.seen().len(), 4, "{:?}", site.seen());
    }

    // -- events ---------------------------------------------------------------

    /// Runs the loop as `run_loop` does, with an observer that records every
    /// event, and gives the typed result.
    fn record(
        api: &dyn Coordinator,
        bucket: &Stub,
        s: &Settings,
        stop_after: usize,
    ) -> (Result<Summary, LoopError>, Vec<Event>, Vec<Duration>) {
        let stop = AtomicBool::new(false);
        let waits = RefCell::new(Vec::new());
        let events = RefCell::new(Vec::new());
        let clock = Clock::new();
        let sleeper = |d: Duration| {
            clock.advance(d);
            waits.borrow_mut().push(d);
            if waits.borrow().len() >= stop_after {
                stop.store(true, Ordering::SeqCst);
            }
        };
        let now = || clock.now();
        let observer = |e: &Event| events.borrow_mut().push(e.clone());
        let hooks = Hooks {
            now: &now,
            observer: &observer,
            ..plain_hooks(&sleeper, &|d| d)
        };
        let result = run_with(api, &Bucket::local(&bucket.base()), s, &stop, &hooks);
        (result, events.into_inner(), waits.into_inner())
    }

    /// The name of each event, to compare orders.
    fn kinds(events: &[Event]) -> Vec<&'static str> {
        events
            .iter()
            .map(|e| match e {
                Event::Recovered { .. } => "recovered",
                Event::Claimed { .. } => "claimed",
                Event::NoStar { .. } => "no star",
                Event::Downloading { .. } => "downloading",
                Event::Downloaded { .. } => "downloaded",
                Event::Searching { .. } => "searching",
                Event::Analysed { .. } => "analysed",
                Event::Sent { .. } => "sent",
                Event::GaveBack { .. } => "gave back",
                Event::Dropped { .. } => "dropped",
                Event::Waiting { .. } => "waiting",
                Event::ComputeOff { .. } => "compute off",
                Event::ComputeBack => "compute back",
                Event::Stopping { .. } => "stopping",
                Event::Note(_) => "note",
            })
            .collect()
    }

    #[test]
    fn events_of_one_star_in_order() {
        let dir = TempDir::new("events-order");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let (result, events, _) = record(&fake, &stub, &settings(&dir), 1);
        assert_eq!(result.unwrap().sent, 1);
        assert_eq!(
            kinds(&events),
            [
                "recovered",
                "claimed",
                "downloading",
                "downloaded",
                "searching",
                "analysed",
                "sent"
            ]
        );
        assert_eq!(
            events[0],
            Event::Recovered {
                held: 0,
                waiting: 0,
                lost_claim: false
            }
        );
        assert_eq!(
            events[1],
            Event::Claimed {
                id: t.id,
                tic: TIC,
                task: TaskBrief {
                    engine: t.engine.clone(),
                    campaign: t.campaign.clone(),
                    sectors: vec![1],
                    deadline: t.deadline,
                    experimental: t.experimental,
                    role: t.role,
                },
            }
        );
        assert_eq!(
            events[2],
            Event::Downloading {
                id: t.id,
                tic: TIC,
                sectors: vec![1]
            }
        );
        assert_eq!(
            events[4],
            Event::Searching {
                id: t.id,
                tic: TIC,
                attempt: 1
            }
        );
        let Event::Analysed {
            id,
            tic,
            signals,
            experimental,
            ..
        } = &events[5]
        else {
            panic!("{:?}", events[5]);
        };
        assert_eq!((*id, *tic, *experimental), (t.id, TIC, t.experimental));
        let sub = &fake.submissions()[0].1;
        assert_eq!(*signals, parse_envelope(&sub.report).unwrap().signals());
        assert_eq!(
            events[6],
            Event::Sent {
                id: t.id,
                tic: TIC,
                status: ReceiptKind::Accepted
            }
        );
    }

    #[test]
    fn downloaded_event_holds_the_hashed_bytes() {
        let dir = TempDir::new("events-bytes");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let fake = Fake::with_task(&t);
        let (result, events, _) = record(&fake, &stub, &settings(&dir), 1);
        assert_eq!(result.unwrap().sent, 1);
        let sub = &fake.submissions()[0].1;
        let Some(Event::Downloaded {
            files,
            bytes,
            missing,
            ..
        }) = events
            .iter()
            .find(|e| matches!(e, Event::Downloaded { .. }))
        else {
            panic!("{events:?}");
        };
        assert!(missing.is_empty());
        assert_eq!(files.len(), 1);
        let (sector, data) = &files[0];
        // The very bytes the engine read and the result names.
        assert_eq!(*sector, sub.files[0].sector);
        assert_eq!(sha256_hex(data), sub.files[0].sha256);
        assert_eq!(data.len() as u64, *bytes);
        assert_eq!(*bytes, sub.files[0].bytes);
        // The report is the one that was sent, byte for byte.
        let Some(Event::Analysed { report, .. }) =
            events.iter().find(|e| matches!(e, Event::Analysed { .. }))
        else {
            panic!("{events:?}");
        };
        assert_eq!(&**report, sub.report);
        assert_eq!(sha256_hex(report.as_bytes()), sub.report_sha256);
    }

    #[test]
    fn stop_during_analysis_says_stopping_and_uncounts() {
        let dir = TempDir::new("events-stop");
        let stub = bucket_stub(Reply::ok(fixture()));
        let t = task(&[1]);
        let dirs = put_state(&dir.state(), &[entry(&t, Stage::Downloaded)]);
        put_cache(&dirs, t.id, &fixture());
        let fake = Fake::default();
        let stop: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let engine: Engine = {
            let seen = Arc::clone(&seen);
            let path = dir.state().join("state.json");
            Arc::new(move |files: &[&[u8]]| {
                let on_disk = || {
                    let state: State =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    state.entries[0].attempts
                };
                seen.lock().unwrap().push(on_disk());
                stop.store(true, Ordering::SeqCst);
                // The loop looks at the flag every half second.
                let end = Instant::now() + Duration::from_secs(3);
                while on_disk() != 0 && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(50));
                }
                seen.lock().unwrap().push(on_disk());
                (searches::TESS.run)(files)
            })
        };
        let events = RefCell::new(Vec::new());
        let observer = |e: &Event| events.borrow_mut().push(e.clone());
        let hooks = Hooks {
            engine: Some(engine),
            observer: &observer,
            ..plain_hooks(&|_| {}, &|d| d)
        };
        let summary = run_with(
            &fake,
            &Bucket::local(&stub.base()),
            &settings(&dir),
            stop,
            &hooks,
        )
        .unwrap();
        // Counted before it started, uncounted once the stop was seen.
        assert_eq!(*seen.lock().unwrap(), vec![1, 0]);
        let events = events.into_inner();
        assert_eq!(
            kinds(&events),
            ["recovered", "searching", "stopping", "analysed", "stopping"]
        );
        assert_eq!(
            events[2],
            Event::Stopping {
                after_current: true
            }
        );
        assert_eq!(
            events[4],
            Event::Stopping {
                after_current: false
            }
        );
        // The analysis that did finish is kept, to be sent at the next start.
        assert_eq!((summary.analysed, summary.waiting), (1, 1));
        assert_eq!(summary.stopped, Stopped::Interrupted);
    }

    #[test]
    fn no_star_event_carries_the_wait() {
        let dir = TempDir::new("events-nostar");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Ok(ClaimResponse {
            task: None,
            retry_after: Some(1200),
        }));
        let (result, events, waits) = record(&fake, &stub, &settings(&dir), 1);
        assert_eq!(result.unwrap().stopped, Stopped::Interrupted);
        assert_eq!(waits, vec![secs(1200)]);
        assert_eq!(kinds(&events), ["recovered", "no star", "stopping"]);
        assert_eq!(
            events[1],
            Event::NoStar {
                retry_in: secs(1200),
                ending: false
            }
        );
        // With --no-wait the run ends instead.
        let dir = TempDir::new("events-nostar-end");
        let mut s = settings(&dir);
        s.no_wait = true;
        let (result, events, waits) = record(&Fake::default(), &stub, &s, 1);
        assert_eq!(result.unwrap().stopped, Stopped::NoWork);
        assert!(waits.is_empty());
        assert_eq!(
            events[1..],
            [Event::NoStar {
                retry_in: secs(900),
                ending: true
            }]
        );
    }

    #[test]
    fn compute_off_and_back() {
        let dir = TempDir::new("events-off");
        let stub = bucket_stub(Reply::ok(fixture()));
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Err(http(404, "{}")));
        fake.mes.borrow_mut().push_back(Err(http(404, "{}")));
        let mut s = settings(&dir);
        s.once = false;
        let (result, events, waits) = record(&fake, &stub, &s, 3);
        assert_eq!(result.unwrap().stopped, Stopped::Interrupted);
        assert_eq!(waits, vec![secs(300), secs(600), secs(900)]);
        assert_eq!(
            kinds(&events),
            [
                "recovered",
                "compute off",
                "compute back",
                "no star",
                "stopping"
            ]
        );
        assert_eq!(events[1], Event::ComputeOff { ending: false });
        // A run with a limit ends instead of waiting.
        let dir = TempDir::new("events-off-end");
        let fake = Fake::default();
        fake.claims.borrow_mut().push_back(Err(http(404, "{}")));
        let (result, events, _) = record(&fake, &stub, &settings(&dir), 1);
        assert_eq!(result.unwrap().stopped, Stopped::ComputeOff);
        assert_eq!(events[1..], [Event::ComputeOff { ending: true }]);
    }

    #[test]
    fn network_failure_is_waiting_network() {
        let stub = bucket_stub(Reply::ok(fixture()));
        let cases = [
            (ApiError::Network("down".into()), WaitReason::Network),
            (
                http(503, r#"{"error":"unavailable"}"#),
                WaitReason::Server(503),
            ),
            (
                http(429, r#"{"error":"rate_limited"}"#),
                WaitReason::RateLimited,
            ),
            (ApiError::Protocol("not JSON".into()), WaitReason::Unknown),
        ];
        for (error, why) in cases {
            let dir = TempDir::new("events-wait");
            let fake = Fake::default();
            fake.claims.borrow_mut().push_back(Err(error));
            let (result, events, waits) = record(&fake, &stub, &settings(&dir), 1);
            assert_eq!(result.unwrap().stopped, Stopped::Interrupted);
            assert_eq!(waits, vec![secs(30)]);
            assert_eq!(kinds(&events), ["recovered", "note", "waiting", "stopping"]);
            assert_eq!(events[2], Event::Waiting { why, seconds: 30 }, "{why:?}");
        }
        // The bucket out of reach is the network too.
        let dir = TempDir::new("events-wait-bucket");
        let bucket = bucket_stub(Reply::new(503, ""));
        let fake = Fake::with_task(&task(&[1]));
        let (_, events, _) = record(&fake, &bucket, &settings(&dir), 1);
        assert!(
            events.contains(&Event::Waiting {
                why: WaitReason::Network,
                seconds: 30
            }),
            "{events:?}"
        );
    }

    #[test]
    fn thread_start_runs_on_each_pool_thread() {
        let dir = TempDir::new("events-threads");
        let stub = bucket_stub(Reply::ok(fixture()));
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut s = settings(&dir);
        s.jobs = max_jobs(cores).min(2);
        let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let on_start: Arc<dyn Fn() + Send + Sync> = {
            let started = Arc::clone(&started);
            Arc::new(move || {
                started.fetch_add(1, Ordering::SeqCst);
            })
        };
        let fake = Fake::with_task(&task(&[1]));
        let stop = AtomicBool::new(false);
        let hooks = Hooks {
            thread_start: Some(on_start),
            ..plain_hooks(&|_| {}, &|d| d)
        };
        let summary = run_with(&fake, &Bucket::local(&stub.base()), &s, &stop, &hooks).unwrap();
        assert_eq!(summary.sent, 1);
        // Threads start on their own; give the last one a moment.
        let end = Instant::now() + Duration::from_secs(5);
        while started.load(Ordering::SeqCst) < s.jobs && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(started.load(Ordering::SeqCst), s.jobs);
    }

    #[test]
    fn loop_errors_are_typed() {
        let (dir, stub, _, _) = saved_result("typed-401");
        let fake = Fake::default();
        fake.submits
            .borrow_mut()
            .push_back(Err(http(401, r#"{"error":"invalid_token"}"#)));
        let (result, ..) = record(&fake, &stub, &settings(&dir), 1);
        assert!(matches!(result, Err(LoopError::Disconnected)));
        drop(dir);
        for (status, body, kind) in [
            (403, r#"{"error":"not_in_test"}"#, "not in test"),
            (403, r#"{"error":"blocked"}"#, "blocked"),
            (409, r#"{"error":"too_many_devices"}"#, "too many devices"),
            (426, r#"{"error":"upgrade_required"}"#, "update"),
            (403, r#"{"error":"forbidden"}"#, "other"),
        ] {
            let dir = TempDir::new("typed");
            let fake = Fake::default();
            fake.claims.borrow_mut().push_back(Err(http(status, body)));
            let (result, ..) = record(&fake, &stub, &settings(&dir), 1);
            let got = match result {
                Err(LoopError::NotInTest) => "not in test",
                Err(LoopError::Blocked) => "blocked",
                Err(LoopError::TooManyDevices(_)) => "too many devices",
                Err(LoopError::UpdateRequired(_)) => "update",
                Err(LoopError::Other(_)) => "other",
                other => panic!("{other:?}"),
            };
            assert_eq!(got, kind, "{status} {body}");
        }
        // A task for another engine.
        let dir = TempDir::new("typed-engine");
        let mut t = task(&[1]);
        t.engine = "transit-core 9.9.9".into();
        let (result, ..) = record(&Fake::with_task(&t), &stub, &settings(&dir), 1);
        let Err(LoopError::UpdateRequired(text)) = result else {
            panic!("{result:?}");
        };
        assert!(text.contains("Update naturae"), "{text}");
        // Another loop holds the folder.
        let dir = TempDir::new("typed-busy");
        let dirs = Dirs::prepare(&dir.state()).unwrap();
        let _held = Lock::acquire(&dirs.root).unwrap();
        let (result, ..) = record(&Fake::default(), &stub, &settings(&dir), 1);
        assert!(matches!(result, Err(LoopError::Busy)), "{result:?}");
    }
}
