//! Light curves of one task from the bucket, at keys derived from the TIC
//! and sector only.
//!
//! Nothing a coordinator sends becomes part of a URL except the two
//! integers: the client lists the star-sector prefix itself, keeps only
//! keys that pass [`valid_light_curve_key`], never follows a redirect and
//! caps every byte it reads. Files are written under a fresh temporary name
//! and renamed into place only once they are known to be the requested
//! star and sector, so the final name always holds a complete, checked file.
//!
//! # Errors
//!
//! Error messages of this module name local paths and URLs. They are meant
//! for the volunteer's own terminal and log; they must not be sent to the
//! coordinator as they are (a release reason is a fixed code, not a text).

// `light_curves` is for the `work` loop; until it lands only tests call it.
#![cfg_attr(not(test), allow(dead_code))]

use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, Hash, Hasher, RandomState};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, anyhow, bail};
use transit_core::fits;

use crate::mast::{
    self, BUCKET, FILE_BYTES_CEILING, MAX_FILE_BYTES, TASK_BYTES_CEILING, check_task, listing_keys,
    query_escape, sector_prefix, sha256_hex, valid_light_curve_key,
};

/// Bytes read between two rate-limit checks.
const CHUNK: usize = 64 << 10;

/// Slowest accepted rate cap, in megabits per second.
const MIN_MBPS: f64 = 0.1;

/// Longest single pause of the rate limiter.
const MAX_SLEEP: Duration = Duration::from_secs(5);

/// Added to every transfer deadline: listing, connection and slow starts.
const DEADLINE_MARGIN: Duration = Duration::from_secs(60);

/// Deadline of one file when no rate cap is set (the phase-1 commands).
const UNCAPPED_FILE_DEADLINE: Duration = Duration::from_secs(300);

/// Longest deadline accepted for one file; limits needing more are refused.
const MAX_FILE_DEADLINE: Duration = Duration::from_secs(6 * 3600);

/// Age past which a temporary file of ours is a leftover of a dead run.
/// Twice [`MAX_FILE_DEADLINE`]: a live download stops at its deadline
/// (plus at most one per-read timeout), so no running download's file is
/// this old. A machine that sleeps longer than this in the middle of a
/// download may find its temporary file removed by another run on the
/// same directory; that download then fails and is retried, an accepted
/// spurious failure.
const STALE_PART: Duration = Duration::from_secs(2 * 6 * 3600);

/// A file the bucket served that is not what was asked for (not a light
/// curve of the star and sector, or too large): its content is at fault,
/// not the network.
#[derive(Debug)]
pub struct BadContent(pub String);

impl std::fmt::Display for BadContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadContent {}

/// What a failed download means for the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchFailure {
    /// The bucket or the network failed (or the disk here): try again later.
    Network,
    /// The bucket served a file that is not a valid light curve of the task.
    BadContent,
}

/// Classifies an error of [`light_curves`].
pub fn classify(error: &anyhow::Error) -> FetchFailure {
    if error.chain().any(|e| e.is::<BadContent>()) {
        FetchFailure::BadContent
    } else {
        FetchFailure::Network
    }
}

/// Caps on what one task may download.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// Largest single file, `1..=FILE_BYTES_CEILING`.
    pub max_file_bytes: u64,
    /// Largest sum over the files of one task, `1..=TASK_BYTES_CEILING`.
    pub max_task_bytes: u64,
    /// Download rate cap in megabits per second, at least 0.1; `None` for
    /// no cap.
    pub max_mbps: Option<f64>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 64 << 20,
            max_task_bytes: 1 << 30,
            max_mbps: Some(20.0),
        }
    }
}

/// Time allowed to move `bytes` at `mbps`: twice the nominal time plus
/// [`DEADLINE_MARGIN`]; [`UNCAPPED_FILE_DEADLINE`] with no cap.
fn transfer_deadline(bytes: u64, mbps: Option<f64>) -> Duration {
    match mbps {
        Some(mbps) => Duration::try_from_secs_f64(bytes as f64 * 8.0 / (mbps * 1e6) * 2.0)
            .unwrap_or(Duration::MAX)
            .saturating_add(DEADLINE_MARGIN),
        None => UNCAPPED_FILE_DEADLINE,
    }
}

impl Limits {
    /// Refuses byte caps of 0 or above the ceilings, a rate cap that is not
    /// a finite number of at least 0.1, and a file cap that at that rate
    /// would need more than [`MAX_FILE_DEADLINE`] (a full-size file could
    /// never finish in time). The task deadline is derived from the task
    /// cap and the rate, so it is always reachable and needs no ceiling.
    pub fn check(&self) -> Result<()> {
        if !(1..=FILE_BYTES_CEILING).contains(&self.max_file_bytes) {
            bail!(
                "max_file_bytes must be 1..={FILE_BYTES_CEILING}, not {}",
                self.max_file_bytes
            );
        }
        if !(1..=TASK_BYTES_CEILING).contains(&self.max_task_bytes) {
            bail!(
                "max_task_bytes must be 1..={TASK_BYTES_CEILING}, not {}",
                self.max_task_bytes
            );
        }
        if let Some(mbps) = self.max_mbps
            && !(mbps.is_finite() && mbps >= MIN_MBPS)
        {
            bail!("max_mbps must be a finite number of at least {MIN_MBPS}, not {mbps}");
        }
        if self.file_deadline() > MAX_FILE_DEADLINE {
            bail!(
                "{} bytes per file at this rate would need more than {} s",
                self.max_file_bytes,
                MAX_FILE_DEADLINE.as_secs()
            );
        }
        Ok(())
    }

    /// Time allowed for one file.
    fn file_deadline(&self) -> Duration {
        transfer_deadline(self.max_file_bytes, self.max_mbps)
    }

    /// Time allowed for a task of `sectors` sectors: its bytes at the rate
    /// cap, plus a margin per sector for listings and connections.
    fn task_deadline(&self, sectors: usize) -> Duration {
        let n = u32::try_from(sectors.max(1)).unwrap_or(u32::MAX);
        match self.max_mbps {
            Some(_) => transfer_deadline(self.max_task_bytes, self.max_mbps)
                .saturating_add(DEADLINE_MARGIN.saturating_mul(n)),
            None => UNCAPPED_FILE_DEADLINE.saturating_mul(n),
        }
    }
}

/// One downloaded light curve.
#[derive(Clone, PartialEq)]
pub struct Fetched {
    pub sector: u16,
    pub key: String,
    /// Where the file was saved, for information only: analyse [`data`],
    /// whose digest is `sha256`, and never re-open the file by name (it can
    /// be replaced after the rename).
    ///
    /// [`data`]: Fetched::data
    pub path: PathBuf,
    /// Lowercase hex SHA-256 of `data`.
    pub sha256: String,
    pub bytes: u64,
    /// The file's bytes, as checked and hashed.
    pub data: Vec<u8>,
}

impl std::fmt::Debug for Fetched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fetched")
            .field("sector", &self.sector)
            .field("key", &self.key)
            .field("path", &self.path)
            .field("sha256", &self.sha256)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

/// The light curves of one star: those found, and the sectors with none.
#[derive(Debug, Clone, PartialEq)]
pub struct StarFiles {
    pub found: Vec<Fetched>,
    pub missing: Vec<u16>,
}

/// Where light curves come from.
pub struct Bucket {
    base: String,
    agent: ureq::Agent,
}

/// Counter mixed into the temporary names of this process.
static NEXT_PART: AtomicU64 = AtomicU64::new(0);

/// A fresh random token of 16 lowercase hex digits (std only: a randomly
/// keyed hash of the time, the process id and a counter).
pub fn part_token() -> String {
    let mut h = RandomState::new().build_hasher();
    SystemTime::now().hash(&mut h);
    std::process::id().hash(&mut h);
    NEXT_PART.fetch_add(1, Ordering::Relaxed).hash(&mut h);
    format!("{:016x}", h.finish())
}

/// A temporary file `<name>.<16 hex digits>.part` beside its final name,
/// created fresh (never through an existing file or link) and removed when
/// dropped unless it was renamed into place.
struct PartFile {
    path: PathBuf,
    file: File,
    kept: bool,
}

impl PartFile {
    fn create(dir: &Path, name: &str) -> Result<Self> {
        Self::create_from(dir, name, std::iter::repeat_with(part_token).take(64))
    }

    /// The first of `tokens` whose name is free; an error if none is.
    fn create_from(
        dir: &Path,
        name: &str,
        tokens: impl IntoIterator<Item = String>,
    ) -> Result<Self> {
        for token in tokens {
            let path = dir.join(format!("{name}.{token}.part"));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            // Private from its creation: the light curves are public, but the
            // folder they land in may not be meant for others to read.
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(file) => {
                    return Ok(Self {
                        path,
                        file,
                        kept: false,
                    });
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).with_context(|| format!("creating {}", path.display())),
            }
        }
        bail!("no free temporary name for {name} in {}", dir.display())
    }

    /// Flushes the file and renames it onto `dest`, which must not be a
    /// symbolic link.
    fn persist(mut self, dest: &Path) -> Result<()> {
        self.file
            .sync_all()
            .with_context(|| format!("writing {}", self.path.display()))?;
        refuse_symlink(dest)?;
        std::fs::rename(&self.path, dest)
            .with_context(|| format!("renaming to {}", dest.display()))?;
        self.kept = true;
        Ok(())
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if !self.kept {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Errors if `path` is a symbolic link.
fn refuse_symlink(path: &Path) -> Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        bail!("{} is a symbolic link; refusing to use it", path.display());
    }
    Ok(())
}

/// Creates `dir` if needed and errors unless it is a real directory, not a
/// link to one.
///
/// Not race-free: a local attacker who can write to the parent directory
/// can swap `dir` for a link between this check and later opens. The
/// race-free version (opening the directory once and working relative to
/// its handle, `openat`-style) is deferred; volunteers' data directories
/// are their own.
pub(crate) fn real_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let meta =
        std::fs::symlink_metadata(dir).with_context(|| format!("reading {}", dir.display()))?;
    if !meta.file_type().is_dir() {
        bail!(
            "{} is not a directory (a link?); refusing to use it",
            dir.display()
        );
    }
    Ok(())
}

/// Opens `path` for reading without following a link at its last component
/// and without blocking on a FIFO; the open handle must be a regular file
/// of at most `limit` bytes. Returns the file and its size.
pub fn open_regular(path: &Path, limit: u64) -> Result<(File, u64)> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(not(unix))]
    refuse_symlink(path)?;
    let file = options
        .open(path)
        .with_context(|| format!("opening {} (links are not followed)", path.display()))?;
    let meta = file
        .metadata()
        .with_context(|| format!("reading {}", path.display()))?;
    if !meta.file_type().is_file() {
        bail!("{} is not a regular file", path.display());
    }
    if meta.len() > limit {
        bail!(
            "{}: {} bytes, more than the limit of {limit}",
            path.display(),
            meta.len()
        );
    }
    Ok((file, meta.len()))
}

/// The bytes of a regular file of at most `limit` bytes, read as
/// [`open_regular`] opens it; the size is checked again while reading.
pub fn read_regular_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let (file, len) = open_regular(path, limit)?;
    let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    file.take(limit.saturating_add(1))
        .read_to_end(&mut out)
        .with_context(|| format!("reading {}", path.display()))?;
    if out.len() as u64 > limit {
        bail!("{}: more than the limit of {limit} bytes", path.display());
    }
    Ok(out)
}

/// Whether `file_name` is a temporary file this module writes for `tic`:
/// a valid light-curve name of that star, then `.<16 hex digits>.part`.
fn is_our_part(file_name: &str, tic: u64) -> bool {
    let Some((name, token)) = file_name
        .strip_suffix(".part")
        .and_then(|stem| stem.rsplit_once('.'))
    else {
        return false;
    };
    let hex = token.len() == 16
        && token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let sector = name.get(19..23).and_then(|s| s.parse::<u16>().ok());
    hex && sector.is_some_and(|s| {
        sector_prefix(tic, s)
            .is_some_and(|prefix| valid_light_curve_key(&format!("{prefix}{name}"), tic, s))
    })
}

/// Whether a directory entry of ours should be removed as stale: a regular
/// file (judged without following links) older than [`STALE_PART`].
fn is_stale(file_type: std::fs::FileType, age: Option<Duration>) -> bool {
    file_type.is_file() && age.is_some_and(|age| age > STALE_PART)
}

/// Removes our temporary files for `tic` in `dir` older than
/// [`STALE_PART`]: regular files only, never a link, never any other name.
fn remove_stale_parts(dir: &Path, tic: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !is_our_part(&name, tic) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let age = meta.modified().ok().and_then(|t| t.elapsed().ok());
        if is_stale(meta.file_type(), age) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Errors ([`BadContent`]) unless `bytes` is a light curve of `tic` in `sector`.
fn check_light_curve(bytes: &[u8], what: &str, tic: u64, sector: u16) -> Result<()> {
    let data = fits::read_sector(bytes)
        .map_err(|e| BadContent(format!("{what}: not a valid light curve: {e}")))?;
    if data.tic != tic || data.sector != sector {
        return Err(BadContent(format!(
            "{what}: file is for TIC {} sector {}, expected TIC {tic} sector {sector}",
            data.tic, data.sector
        ))
        .into());
    }
    Ok(())
}

/// For a file found on disk (read as [`read_regular_file`] reads it):
/// errors if it cannot be read that way, or if it parses as a light curve
/// of another star or sector. A file that does not parse is left to the
/// caller, which reads it anyway.
pub fn check_local_file(path: &Path, tic: u64, sector: u16) -> Result<()> {
    let bytes = read_regular_file(path, MAX_FILE_BYTES)?;
    match fits::read_sector(&bytes) {
        Ok(_) => check_light_curve(&bytes, &path.display().to_string(), tic, sector),
        Err(_) => Ok(()),
    }
}

impl Bucket {
    /// The public TESS bucket, over HTTPS only.
    pub fn public() -> Self {
        Self {
            base: BUCKET.to_string(),
            agent: mast::public_agent().clone(),
        }
    }

    /// A local test server. `base` must be `http://127.0.0.1:<port>/`.
    #[cfg(any(test, feature = "e2e", feature = "local-bucket"))]
    pub fn local(base: &str) -> Self {
        let port = base
            .strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.strip_suffix('/'))
            .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|&p| p != 0);
        assert!(
            port.is_some(),
            "local bucket must be http://127.0.0.1:<port>/"
        );
        Self {
            base: base.to_string(),
            agent: mast::local_agent(),
        }
    }

    /// The light-curve key of `tic` in `sector`, if the bucket has one.
    /// The task must already have passed [`check_task`].
    pub fn find(&self, tic: u64, sector: u16) -> Result<Option<String>> {
        let prefix = sector_prefix(tic, sector)
            .ok_or_else(|| anyhow!("TIC {tic} does not fit the bucket layout"))?;
        let url = format!("{}?list-type=2&prefix={}", self.base, query_escape(&prefix));
        let listing = mast::read_listing(&self.agent, &url)
            .with_context(|| format!("listing TIC {tic} sector {sector}"))?;
        if listing.contains("<IsTruncated>true</IsTruncated>") {
            bail!("listing {url}: truncated");
        }
        let mut keys: Vec<String> = listing_keys(&listing)
            .into_iter()
            .filter(|key| valid_light_curve_key(key, tic, sector))
            .collect();
        keys.sort();
        Ok(keys.into_iter().next())
    }

    /// Downloads `key`, the light curve of `tic` in `sector`, into `dir`
    /// through a temporary file: `cap` bytes at most (`limit` describes it
    /// in errors), `max_mbps` already checked, finished by `deadline`.
    #[allow(clippy::too_many_arguments)]
    fn fetch_into(
        &self,
        key: &str,
        tic: u64,
        sector: u16,
        dir: &Path,
        cap: u64,
        limit: &str,
        max_mbps: Option<f64>,
        deadline: Instant,
    ) -> Result<Fetched> {
        // Checked again here so that no caller can pass an unchecked key;
        // the file name comes only from a key that passed.
        if !valid_light_curve_key(key, tic, sector) {
            bail!("refusing key {key:?} for TIC {tic} sector {sector}");
        }
        let name = key.rsplit('/').next().unwrap_or(key);
        let dest = dir.join(name);
        refuse_symlink(&dest)?;
        let url = format!("{}{key}", self.base);
        let mut response = mast::get_stream(&self.agent, &url)?;
        if let Some(length) = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            && length > cap
        {
            return Err(BadContent(format!("{url}: {length} bytes, more than {limit}")).into());
        }
        let mut part = PartFile::create(dir, name)?;
        let mut reader = response.body_mut().as_reader();
        let mut bytes = Vec::new();
        let mut chunk = vec![0u8; CHUNK];
        let start = Instant::now();
        let past_deadline = || anyhow!("{url}: not finished by its deadline");
        loop {
            if Instant::now() >= deadline {
                return Err(past_deadline());
            }
            let n = reader
                .read(&mut chunk)
                .with_context(|| format!("downloading {url}"))?;
            if n == 0 {
                break;
            }
            if bytes.len() as u64 + n as u64 > cap {
                return Err(BadContent(format!("{url}: more than {limit}")).into());
            }
            bytes.extend_from_slice(&chunk[..n]);
            part.file
                .write_all(&chunk[..n])
                .with_context(|| format!("writing {}", part.path.display()))?;
            if let Some(mbps) = max_mbps
                && let Ok(due) =
                    Duration::try_from_secs_f64(bytes.len() as f64 * 8.0 / (mbps * 1e6))
            {
                let wait = due
                    .saturating_sub(start.elapsed())
                    .min(MAX_SLEEP)
                    .min(deadline.saturating_duration_since(Instant::now()));
                if !wait.is_zero() {
                    std::thread::sleep(wait);
                }
            }
        }
        if Instant::now() >= deadline {
            return Err(past_deadline());
        }
        check_light_curve(&bytes, key, tic, sector)?;
        part.persist(&dest)?;
        Ok(Fetched {
            sector,
            key: key.to_string(),
            path: dest,
            sha256: sha256_hex(&bytes),
            bytes: bytes.len() as u64,
            data: bytes,
        })
    }
}

/// Downloads the light curves of `tic` in `sectors` into `dir`. A sector
/// with no light curve in the bucket is listed in `missing`; any other
/// failure, a task past `limits.max_task_bytes` and a file or task past its
/// deadline are errors. A task or limits outside their bounds, and a `dir`
/// that is a link, are refused before any request.
///
/// Error messages name local paths and URLs: see the module documentation.
pub fn light_curves(
    bucket: &Bucket,
    tic: u64,
    sectors: &[u16],
    dir: &Path,
    limits: &Limits,
) -> Result<StarFiles> {
    check_task(tic, sectors)?;
    limits.check()?;
    let task_deadline = Instant::now() + limits.task_deadline(sectors.len());
    real_dir(dir)?;
    remove_stale_parts(dir, tic);
    let mut found = Vec::new();
    let mut missing = Vec::new();
    let mut total = 0u64;
    for &sector in sectors {
        if Instant::now() >= task_deadline {
            bail!("TIC {tic}: task not finished by its deadline");
        }
        let Some(key) = bucket.find(tic, sector)? else {
            missing.push(sector);
            continue;
        };
        let left = limits.max_task_bytes.saturating_sub(total);
        let (cap, limit) = if left < limits.max_file_bytes {
            (
                left,
                format!(
                    "the task's remaining {left} of {} bytes",
                    limits.max_task_bytes
                ),
            )
        } else {
            (
                limits.max_file_bytes,
                format!("the per-file limit of {} bytes", limits.max_file_bytes),
            )
        };
        let deadline = task_deadline.min(Instant::now() + limits.file_deadline());
        let fetched = bucket
            .fetch_into(
                &key,
                tic,
                sector,
                dir,
                cap,
                &limit,
                limits.max_mbps,
                deadline,
            )
            .with_context(|| format!("TIC {tic} sector {sector}"))?;
        total += fetched.bytes;
        found.push(fetched);
    }
    Ok(StarFiles { found, missing })
}

/// The phase-1 download of one file: `key` must be the light curve of `tic`
/// in `sector`. A valid copy of that star and sector already in `dir` is
/// kept; a copy of another star or sector, a link, or anything but a
/// regular file is an error; an unreadable copy is replaced.
///
/// Error messages name local paths and URLs: see the module documentation.
pub fn download_one(
    bucket: &Bucket,
    key: &str,
    tic: u64,
    sector: u16,
    dir: &Path,
) -> Result<PathBuf> {
    check_task(tic, &[sector])?;
    if !valid_light_curve_key(key, tic, sector) {
        bail!("refusing key {key:?} for TIC {tic} sector {sector}");
    }
    real_dir(dir)?;
    let name = key.rsplit('/').next().unwrap_or(key);
    let path = dir.join(name);
    if std::fs::symlink_metadata(&path).is_ok() {
        let bytes = read_regular_file(&path, MAX_FILE_BYTES)?;
        if fits::read_sector(&bytes).is_ok() {
            check_light_curve(&bytes, &path.display().to_string(), tic, sector)?;
            return Ok(path);
        }
    }
    remove_stale_parts(dir, tic);
    let limit = format!("the limit of {MAX_FILE_BYTES} bytes");
    let deadline = Instant::now() + transfer_deadline(MAX_FILE_BYTES, None);
    let fetched = bucket
        .fetch_into(
            key,
            tic,
            sector,
            dir,
            MAX_FILE_BYTES,
            &limit,
            None,
            deadline,
        )
        .with_context(|| format!("downloading {key}"))?;
    Ok(fetched.path)
}

#[cfg(test)]
mod tests {
    /// The bucket prefix of a TIC the tests know fits the layout.
    fn prefix(tic: u64, sector: u16) -> String {
        sector_prefix(tic, sector).unwrap()
    }

    use std::collections::HashMap;
    use std::time::SystemTime;

    use super::*;
    use crate::http_stub::{Reply, Stub};
    use crate::mast::{MAX_LISTING_BYTES, MAX_SECTOR, MAX_TIC};

    const TIC: u64 = 261136679;
    const NAME: &str = "tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";
    const NAME_2: &str = "tess2018234235059-s0002-0000000261136679-0121-s_lc.fits";
    const FIXTURE_BYTES: usize = 2_039_040;

    fn fixture() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../transit-core/tests/fixtures/pimen_s0001_lc.fits"
        ))
        .unwrap()
    }

    fn listing_path(tic: u64, sector: u16) -> String {
        format!(
            "/?list-type=2&prefix={}",
            query_escape(&prefix(tic, sector))
        )
    }

    fn listing(keys: &[String], truncated: bool) -> Reply {
        let contents: String = keys
            .iter()
            .map(|k| format!("<Contents><Key>{k}</Key><Size>1</Size></Contents>"))
            .collect();
        Reply::ok(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <ListBucketResult><Name>stpubdata</Name>\
             <IsTruncated>{truncated}</IsTruncated>{contents}</ListBucketResult>"
        ))
    }

    fn pimen_key() -> String {
        format!("{}{NAME}", prefix(TIC, 1))
    }

    fn other_star_key() -> String {
        format!(
            "{}tess2018206045859-s0001-0000000000000001-0120-s_lc.fits",
            prefix(1, 1)
        )
    }

    /// A fresh, empty directory removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "naturae-transits-fetch-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            Self(dir)
        }

        fn entries(&self) -> Vec<String> {
            let mut names: Vec<String> = match std::fs::read_dir(&self.0) {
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

    fn no_rate_limit() -> Limits {
        Limits {
            max_mbps: None,
            ..Limits::default()
        }
    }

    /// A stub serving the pi Men listing and the fixture at `file`.
    fn pimen_stub(file: Reply) -> Stub {
        let key = pimen_key();
        Stub::start(HashMap::from([
            (
                listing_path(TIC, 1),
                listing(std::slice::from_ref(&key), false),
            ),
            (format!("/{key}"), file),
        ]))
    }

    /// `light_curves` of pi Men sector 1 with `limits`; the error as text.
    fn fetch_pimen(stub: &Stub, dir: &TempDir, limits: &Limits) -> Result<StarFiles> {
        light_curves(&Bucket::local(&stub.base()), TIC, &[1], &dir.0, limits)
    }

    fn err_text<T>(r: Result<T>) -> String {
        match r {
            Ok(_) => panic!("expected an error"),
            Err(e) => format!("{e:#}"),
        }
    }

    #[test]
    fn fetches_fixture_and_reports_digest() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("digest");
        let got = fetch_pimen(&stub, &dir, &no_rate_limit()).unwrap();
        assert!(got.missing.is_empty());
        assert_eq!(got.found.len(), 1);
        let f = &got.found[0];
        assert_eq!(f.sector, 1);
        assert_eq!(f.key, pimen_key());
        assert_eq!(f.sha256, sha256_hex(&fixture()));
        assert_eq!(f.bytes, FIXTURE_BYTES as u64);
        assert_eq!(f.path, dir.0.join(NAME));
        assert_eq!(std::fs::read(&f.path).unwrap(), fixture());
        assert_eq!(dir.entries(), vec![NAME.to_string()]);
    }

    #[test]
    fn missing_sector_is_reported() {
        let key = pimen_key();
        let stub = Stub::start(HashMap::from([
            (
                listing_path(TIC, 1),
                listing(std::slice::from_ref(&key), false),
            ),
            (format!("/{key}"), Reply::ok(fixture())),
            (listing_path(TIC, 2), listing(&[], false)),
        ]));
        let dir = TempDir::new("missing");
        let got = light_curves(
            &Bucket::local(&stub.base()),
            TIC,
            &[1, 2],
            &dir.0,
            &no_rate_limit(),
        )
        .unwrap();
        assert_eq!(got.found.len(), 1);
        assert_eq!(got.missing, vec![2]);
    }

    #[test]
    fn redirect_is_refused() {
        let elsewhere = Stub::start(HashMap::from([("/x".to_string(), Reply::ok(fixture()))]));
        let stub = pimen_stub(Reply::redirect(&format!("{}x", elsewhere.base())));
        let dir = TempDir::new("redirect");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("unexpected HTTP status 302"), "{err}");
        assert!(elsewhere.seen().is_empty(), "{:?}", elsewhere.seen());
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn redirected_listing_is_refused() {
        let elsewhere = Stub::start(HashMap::new());
        let stub = Stub::start(HashMap::from([(
            listing_path(TIC, 1),
            Reply::redirect(&format!("{}x", elsewhere.base())),
        )]));
        let dir = TempDir::new("redirect-listing");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("listing TIC 261136679 sector 1"), "{err}");
        assert!(err.contains("unexpected HTTP status 302"), "{err}");
        assert!(elsewhere.seen().is_empty());
    }

    /// Serves `keys` in the pi Men listing, each with the fixture behind
    /// it, and checks that none is fetched.
    fn assert_keys_ignored(name: &str, keys: &[String]) {
        let mut routes = HashMap::from([(listing_path(TIC, 1), listing(keys, false))]);
        for key in keys {
            routes.insert(format!("/{key}"), Reply::ok(fixture()));
        }
        let stub = Stub::start(routes);
        let dir = TempDir::new(name);
        let got = fetch_pimen(&stub, &dir, &no_rate_limit()).unwrap();
        assert!(got.found.is_empty());
        assert_eq!(got.missing, vec![1]);
        assert_eq!(stub.seen(), vec![format!("GET {}", listing_path(TIC, 1))]);
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn foreign_keys_are_ignored() {
        assert_keys_ignored(
            "foreign",
            &[
                "../../etc/passwd".to_string(),
                other_star_key(),
                format!("{}{NAME}", prefix(1, 1)),
                format!("{}../{NAME}", prefix(TIC, 1)),
            ],
        );
    }

    #[test]
    fn keys_with_odd_characters_are_ignored() {
        let p = prefix(TIC, 1);
        assert_keys_ignored(
            "odd",
            &[
                format!("{p}tess2018206045859-s0001-0000000261136679-0120@-s_lc.fits"),
                format!("{p}tess2018206045859-s0001-0000000261136679-0120-s_lc.fits#x"),
                format!("{p}%2e%2e/{NAME}"),
                format!("{p}tess2018206045859-s0001-0000000261136679-0120-s_lc.fits%2e"),
                format!("{p}tess2018206045859-s0001-0000000261136679-0120-s_lc\u{1}.fits"),
                format!("{p}tess2018206045859-s0001-0000000261136679-0120-s_lc.fitsé"),
                format!("{p}tess201820604585\u{0660}-s0001-0000000261136679-0120-s_lc.fits"),
            ],
        );
    }

    #[test]
    fn oversized_file_is_aborted() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("oversized");
        let limits = Limits {
            max_file_bytes: 1000,
            ..no_rate_limit()
        };
        let err = err_text(fetch_pimen(&stub, &dir, &limits));
        assert!(
            err.contains("2039040 bytes, more than the per-file limit of 1000 bytes"),
            "{err}"
        );
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn oversized_file_without_length_is_aborted() {
        // No Content-Length: the cap must hold while reading.
        let stub = pimen_stub(Reply::ok(fixture()).without_length());
        let dir = TempDir::new("oversized-read");
        let limits = Limits {
            max_file_bytes: 100_000,
            ..no_rate_limit()
        };
        let err = err_text(fetch_pimen(&stub, &dir, &limits));
        assert!(
            err.contains("s_lc.fits: more than the per-file limit of 100000 bytes"),
            "{err}"
        );
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn task_size_is_capped() {
        // Each file is under the per-file cap; together they exceed the task cap.
        let key_1 = pimen_key();
        let key_2 = format!("{}{NAME_2}", prefix(TIC, 2));
        let stub = Stub::start(HashMap::from([
            (
                listing_path(TIC, 1),
                listing(std::slice::from_ref(&key_1), false),
            ),
            (format!("/{key_1}"), Reply::ok(fixture())),
            (
                listing_path(TIC, 2),
                listing(std::slice::from_ref(&key_2), false),
            ),
            (format!("/{key_2}"), Reply::ok(fixture())),
        ]));
        let dir = TempDir::new("task-cap");
        let limits = Limits {
            max_file_bytes: 2_500_000,
            max_task_bytes: 3_000_000,
            max_mbps: None,
        };
        let got = light_curves(&Bucket::local(&stub.base()), TIC, &[1, 2], &dir.0, &limits);
        let err = err_text(got);
        assert!(err.contains("TIC 261136679 sector 2"), "{err}");
        assert!(
            err.contains("2039040 bytes, more than the task's remaining 960960 of 3000000 bytes"),
            "{err}"
        );
        assert_eq!(dir.entries(), vec![NAME.to_string()]);
    }

    #[test]
    fn file_for_other_star_is_refused() {
        let key = other_star_key();
        let stub = Stub::start(HashMap::from([
            (
                listing_path(1, 1),
                listing(std::slice::from_ref(&key), false),
            ),
            (format!("/{key}"), Reply::ok(fixture())),
        ]));
        let dir = TempDir::new("other-star");
        let got = light_curves(
            &Bucket::local(&stub.base()),
            1,
            &[1],
            &dir.0,
            &no_rate_limit(),
        );
        let err = err_text(got);
        assert!(
            err.contains("file is for TIC 261136679 sector 1, expected TIC 1 sector 1"),
            "{err}"
        );
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn invalid_file_is_refused() {
        let stub = pimen_stub(Reply::ok(b"SIMPLE  = not really".to_vec()));
        let dir = TempDir::new("invalid");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("s_lc.fits: not a valid light curve"), "{err}");
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn error_status_is_refused() {
        let stub = Stub::start(HashMap::from([(
            listing_path(TIC, 1),
            Reply::new(403, b"<Error/>".to_vec()),
        )]));
        let dir = TempDir::new("status");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("unexpected HTTP status 403"), "{err}");
    }

    #[test]
    fn other_success_status_is_refused() {
        let stub = pimen_stub(Reply::new(206, fixture()));
        let dir = TempDir::new("status-206");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("unexpected HTTP status 206"), "{err}");
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn truncated_listing_is_error() {
        let stub = Stub::start(HashMap::from([(
            listing_path(TIC, 1),
            listing(&[pimen_key()], true),
        )]));
        let dir = TempDir::new("truncated");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains(": truncated"), "{err}");
        assert_eq!(stub.seen().len(), 1);
    }

    #[test]
    fn oversized_listing_is_refused() {
        let mut body = b"<ListBucketResult>".to_vec();
        body.resize(MAX_LISTING_BYTES as usize + 1, b' ');
        let stub = Stub::start(HashMap::from([(listing_path(TIC, 1), Reply::ok(body))]));
        let dir = TempDir::new("big-listing");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(
            err.contains("(limit 4194304 bytes): the response body is larger than request limit"),
            "{err}"
        );
        assert_eq!(stub.seen().len(), 1);
    }

    #[test]
    fn non_listing_body_is_refused() {
        let stub = Stub::start(HashMap::from([(
            listing_path(TIC, 1),
            Reply::ok(format!("<html><Key>{}</Key></html>", pimen_key())),
        )]));
        let dir = TempDir::new("not-listing");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("not a bucket listing"), "{err}");
        assert_eq!(stub.seen().len(), 1);
    }

    #[test]
    fn short_body_is_refused() {
        // Content-Length promises more bytes than arrive before the close.
        let mut reply = Reply::ok(fixture()).without_length();
        reply
            .headers
            .push(("Content-Length".into(), (FIXTURE_BYTES + 1000).to_string()));
        let stub = pimen_stub(reply);
        let dir = TempDir::new("short");
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("s_lc.fits: Peer disconnected"), "{err}");
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn rate_limit_slows_download() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("rate");
        let limits = Limits {
            max_mbps: Some(8.0),
            ..Limits::default()
        };
        let start = Instant::now();
        fetch_pimen(&stub, &dir, &limits).unwrap();
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(1500), "{elapsed:?}");
    }

    #[test]
    fn bad_rate_caps_are_refused_before_any_request() {
        let stub = pimen_stub(Reply::ok(fixture()));
        for mbps in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e-9, 0.099] {
            let dir = TempDir::new("bad-rate");
            let limits = Limits {
                max_mbps: Some(mbps),
                ..Limits::default()
            };
            let err = err_text(fetch_pimen(&stub, &dir, &limits));
            assert!(err.contains("max_mbps must be"), "{mbps}: {err}");
            assert!(!dir.0.exists());
        }
        assert!(stub.seen().is_empty(), "{:?}", stub.seen());
        for ok in [None, Some(0.1), Some(20.0)] {
            let limits = Limits {
                max_mbps: ok,
                ..Limits::default()
            };
            limits.check().unwrap();
        }
    }

    #[test]
    fn bad_tasks_are_refused_before_any_request() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let many: Vec<u16> = (1..=121).collect();
        let cases: [(u64, &[u16], &str); 6] = [
            (0, &[1], "TIC 0 is outside"),
            (MAX_TIC + 1, &[1], "TIC 10000000000 is outside"),
            (TIC, &[0], "sector 0 is outside"),
            (TIC, &[1000], "sector 1000 is outside"),
            (TIC, &[1, 2, 1], "sector 1 is listed twice"),
            (TIC, &many, "121 sectors, more than 120"),
        ];
        for (tic, sectors, want) in cases {
            let dir = TempDir::new("bad-task");
            let got = light_curves(
                &Bucket::local(&stub.base()),
                tic,
                sectors,
                &dir.0,
                &no_rate_limit(),
            );
            let err = err_text(got);
            assert!(err.contains(want), "{want}: {err}");
            assert!(!dir.0.exists());
        }
        assert!(stub.seen().is_empty(), "{:?}", stub.seen());
        assert!(check_task(MAX_TIC, &(1..=120).collect::<Vec<_>>()).is_ok());
        assert!(check_task(1, &[MAX_SECTOR]).is_ok());
    }

    #[test]
    fn concurrent_downloads_share_a_directory() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("concurrent");
        let limits = Limits {
            max_mbps: Some(40.0),
            ..Limits::default()
        };
        std::thread::scope(|s| {
            let runs: Vec<_> = (0..2)
                .map(|_| s.spawn(|| fetch_pimen(&stub, &dir, &limits)))
                .collect();
            for run in runs {
                let got = run.join().unwrap().unwrap();
                assert_eq!(got.found[0].sha256, sha256_hex(&fixture()));
            }
        });
        assert_eq!(stub.seen().len(), 4, "{:?}", stub.seen());
        assert_eq!(dir.entries(), vec![NAME.to_string()]);
        assert_eq!(std::fs::read(dir.0.join(NAME)).unwrap(), fixture());
    }

    /// Fresh directory with a victim file outside it; returns both.
    fn dir_and_victim(name: &str) -> (TempDir, TempDir, PathBuf) {
        let dir = TempDir::new(name);
        let victim_dir = TempDir::new(&format!("{name}-victim"));
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::create_dir_all(&victim_dir.0).unwrap();
        let victim = victim_dir.0.join("victim");
        std::fs::write(&victim, b"victim").unwrap();
        (dir, victim_dir, victim)
    }

    #[cfg(unix)]
    fn is_link(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
    }

    #[cfg(unix)]
    #[test]
    fn planted_part_links_are_not_followed() {
        use std::os::unix::fs::symlink;
        let (dir, _victim_dir, victim) = dir_and_victim("part-link");
        let tokens: Vec<String> = (0..64).map(|n| format!("{n:016x}")).collect();
        for token in &tokens[..63] {
            symlink(&victim, dir.0.join(format!("{NAME}.{token}.part"))).unwrap();
        }
        // The first 63 names are taken by links: the 64th is used.
        let mut part = PartFile::create_from(&dir.0, NAME, tokens.clone()).unwrap();
        assert_eq!(part.path, dir.0.join(format!("{NAME}.{}.part", tokens[63])));
        part.file.write_all(b"new").unwrap();
        drop(part);
        // All 64 taken: no file is created and nothing is written.
        symlink(&victim, dir.0.join(format!("{NAME}.{}.part", tokens[63]))).unwrap();
        let err = err_text(PartFile::create_from(&dir.0, NAME, tokens.clone()));
        assert!(err.contains("no free temporary name"), "{err}");
        for token in &tokens {
            assert!(
                is_link(&dir.0.join(format!("{NAME}.{token}.part"))),
                "{token}"
            );
        }
        assert_eq!(std::fs::read(&victim).unwrap(), b"victim");
        assert_eq!(dir.entries().len(), 64);
    }

    #[cfg(unix)]
    #[test]
    fn old_fixed_part_link_is_not_followed() {
        use std::os::unix::fs::symlink;
        let stub = pimen_stub(Reply::ok(fixture()));
        let (dir, _victim_dir, victim) = dir_and_victim("old-part-link");
        symlink(&victim, dir.0.join(format!("{NAME}.part"))).unwrap();
        let got = fetch_pimen(&stub, &dir, &no_rate_limit()).unwrap();
        assert_eq!(got.found[0].sha256, sha256_hex(&fixture()));
        assert!(is_link(&dir.0.join(format!("{NAME}.part"))));
        assert_eq!(std::fs::read(&victim).unwrap(), b"victim");
        assert_eq!(std::fs::read(dir.0.join(NAME)).unwrap(), fixture());
    }

    #[test]
    fn part_names_are_fresh() {
        let a = part_token();
        let b = part_token();
        assert_ne!(a, b);
        assert!(is_our_part(&format!("{NAME}.{a}.part"), TIC));
    }

    #[cfg(unix)]
    #[test]
    fn final_name_link_is_refused() {
        use std::os::unix::fs::symlink;
        let stub = pimen_stub(Reply::ok(fixture()));
        let (dir, _victim_dir, victim) = dir_and_victim("final-link");
        symlink(&victim, dir.0.join(NAME)).unwrap();
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("is a symbolic link"), "{err}");
        assert_eq!(stub.seen(), vec![format!("GET {}", listing_path(TIC, 1))]);
        assert_eq!(std::fs::read(&victim).unwrap(), b"victim");
        assert!(is_link(&dir.0.join(NAME)));
        assert_eq!(dir.entries(), vec![NAME.to_string()]);
    }

    #[cfg(unix)]
    #[test]
    fn star_directory_link_is_refused() {
        use std::os::unix::fs::symlink;
        let stub = pimen_stub(Reply::ok(fixture()));
        let target = TempDir::new("dir-link-target");
        std::fs::create_dir_all(&target.0).unwrap();
        let link = TempDir::new("dir-link");
        symlink(&target.0, &link.0).unwrap();
        let err = err_text(fetch_pimen(&stub, &link, &no_rate_limit()));
        assert!(err.contains("is not a directory"), "{err}");
        let err = err_text(download_one(
            &Bucket::local(&stub.base()),
            &pimen_key(),
            TIC,
            1,
            &link.0,
        ));
        assert!(err.contains("is not a directory"), "{err}");
        assert!(stub.seen().is_empty(), "{:?}", stub.seen());
        assert!(target.entries().is_empty());
        std::fs::remove_file(&link.0).unwrap();
    }

    const STALE: Duration = Duration::from_secs(13 * 3600);

    fn age(path: &Path, by: Duration) {
        let file = OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - by).unwrap();
    }

    /// Sets the times of a link itself, not of its target.
    #[cfg(unix)]
    fn age_link(path: &Path, by: Duration) {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        let when = SystemTime::now() - by;
        let secs = when
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let t = libc::timespec {
            tv_sec: secs as libc::time_t,
            tv_nsec: 0,
        };
        let times = [t, t];
        // SAFETY: `c` is a valid NUL-terminated path and `times` holds the two
        // timestamps utimensat reads.
        let rc = unsafe {
            libc::utimensat(
                libc::AT_FDCWD,
                c.as_ptr(),
                times.as_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        assert_eq!(rc, 0, "utimensat: {}", std::io::Error::last_os_error());
    }

    #[test]
    fn stale_parts_are_removed() {
        let stub = pimen_stub(Reply::ok(fixture()));
        #[cfg_attr(not(unix), expect(unused_variables))]
        let (dir, _victim_dir, victim) = dir_and_victim("stale");
        let token = |n: u64| format!("{n:016x}");
        let old = format!("{NAME}.{}.part", token(7));
        let fresh = format!("{NAME}.{}.part", token(8));
        let old_other_star = format!(
            "tess2018206045859-s0001-0000000000000001-0120-s_lc.fits.{}.part",
            token(7)
        );
        let old_foreign = [
            "notes.part".to_string(),
            format!("{NAME}.part"),
            format!("{NAME}.{}.part", "x".repeat(16)),
            format!("{NAME}.{}.part", "A".repeat(16)),
        ];
        for name in [&old, &fresh, &old_other_star]
            .into_iter()
            .chain(&old_foreign)
        {
            std::fs::write(dir.0.join(name), b"partial").unwrap();
        }
        for name in [&old, &old_other_star].into_iter().chain(&old_foreign) {
            age(&dir.0.join(name), STALE);
        }
        #[cfg(unix)]
        let link = format!("{NAME}.{}.part", token(9));
        #[cfg(unix)]
        {
            age(&victim, STALE);
            std::os::unix::fs::symlink(&victim, dir.0.join(&link)).unwrap();
            age_link(&dir.0.join(&link), STALE);
            let link_age = std::fs::symlink_metadata(dir.0.join(&link))
                .unwrap()
                .modified()
                .unwrap()
                .elapsed()
                .unwrap();
            assert!(link_age > STALE_PART, "{link_age:?}");
        }
        fetch_pimen(&stub, &dir, &no_rate_limit()).unwrap();
        let entries = dir.entries();
        assert!(!entries.contains(&old), "{entries:?}");
        for kept in [&fresh, &old_other_star, &NAME.to_string()]
            .into_iter()
            .chain(&old_foreign)
        {
            assert!(entries.contains(kept), "{kept}: {entries:?}");
        }
        #[cfg(unix)]
        {
            assert!(is_link(&dir.0.join(&link)), "{entries:?}");
            assert_eq!(std::fs::read(&victim).unwrap(), b"victim");
        }
    }

    #[test]
    fn staleness_needs_a_regular_file_past_the_age() {
        let dir = TempDir::new("stale-kinds");
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::write(dir.0.join("f"), b"x").unwrap();
        let file = std::fs::symlink_metadata(dir.0.join("f"))
            .unwrap()
            .file_type();
        let directory = std::fs::symlink_metadata(&dir.0).unwrap().file_type();
        let old = Some(STALE_PART + Duration::from_secs(1));
        assert!(is_stale(file, old));
        assert!(!is_stale(file, Some(STALE_PART)));
        assert!(!is_stale(file, None));
        assert!(!is_stale(directory, old));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.0.join("f"), dir.0.join("l")).unwrap();
            let link = std::fs::symlink_metadata(dir.0.join("l"))
                .unwrap()
                .file_type();
            assert!(!is_stale(link, old));
        }
    }

    #[test]
    fn stale_age_exceeds_every_file_deadline() {
        assert!(STALE_PART > MAX_FILE_DEADLINE + Duration::from_secs(3600));
    }

    #[test]
    fn part_names_are_recognised() {
        let t = "0123456789abcdef";
        assert!(is_our_part(&format!("{NAME}.{t}.part"), TIC));
        assert!(is_our_part(&format!("{NAME_2}.{t}.part"), TIC));
        for name in [
            format!("{NAME}.part"),
            format!("{NAME}.{t}"),
            format!("{NAME}.0123456789abcde.part"),
            format!("{NAME}.0123456789abcdef0.part"),
            format!("{NAME}.0123456789ABCDEF.part"),
            format!("{NAME}.0123456789abcdeg.part"),
            format!("{NAME}.12.0.part"),
            format!("x{NAME}.{t}.part"),
            format!("notes.{t}.part"),
        ] {
            assert!(!is_our_part(&name, TIC), "{name}");
        }
        assert!(!is_our_part(&format!("{NAME}.{t}.part"), 1));
    }

    #[test]
    fn slow_drip_hits_the_file_deadline() {
        let stub = pimen_stub(Reply::ok(fixture()).dripping(4096, Duration::from_millis(50)));
        let dir = TempDir::new("drip");
        std::fs::create_dir_all(&dir.0).unwrap();
        let start = Instant::now();
        let got = Bucket::local(&stub.base()).fetch_into(
            &pimen_key(),
            TIC,
            1,
            &dir.0,
            u64::MAX,
            "no limit",
            None,
            start + Duration::from_millis(800),
        );
        let elapsed = start.elapsed();
        let err = err_text(got);
        assert!(err.contains("not finished by its deadline"), "{err}");
        assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn deadlines_follow_the_limits() {
        let d = Limits::default();
        // 64 MiB at 20 Mbps: 26.8 s nominal, doubled, plus a minute.
        let file = d.file_deadline().as_secs_f64();
        assert!(
            (file - (2.0 * 67_108_864.0 * 8.0 / 20e6 + 60.0)).abs() < 1e-6,
            "{file}"
        );
        let task = d.task_deadline(2).as_secs_f64();
        assert!(
            (task - (2.0 * 1_073_741_824.0 * 8.0 / 20e6 + 180.0)).abs() < 1e-6,
            "{task}"
        );
        let uncapped = Limits {
            max_mbps: None,
            ..d.clone()
        };
        assert_eq!(uncapped.file_deadline(), UNCAPPED_FILE_DEADLINE);
        assert_eq!(uncapped.task_deadline(3), UNCAPPED_FILE_DEADLINE * 3);
        // The slowest accepted rate on a small file can finish in time.
        let slow = Limits {
            max_file_bytes: 64 << 20,
            max_task_bytes: 64 << 20,
            max_mbps: Some(MIN_MBPS),
        };
        slow.check().unwrap();
        assert!(slow.file_deadline() <= MAX_FILE_DEADLINE);
    }

    #[test]
    fn bad_byte_limits_are_refused() {
        let cases = [
            (0, 1 << 30, None, "max_file_bytes must be"),
            (
                FILE_BYTES_CEILING + 1,
                1 << 30,
                None,
                "max_file_bytes must be",
            ),
            (64 << 20, 0, None, "max_task_bytes must be"),
            (
                64 << 20,
                TASK_BYTES_CEILING + 1,
                None,
                "max_task_bytes must be",
            ),
            // A full-size file at the slowest rate could never finish.
            (
                FILE_BYTES_CEILING,
                1 << 30,
                Some(MIN_MBPS),
                "per file at this rate",
            ),
        ];
        let stub = pimen_stub(Reply::ok(fixture()));
        for (file, task, mbps, want) in cases {
            let limits = Limits {
                max_file_bytes: file,
                max_task_bytes: task,
                max_mbps: mbps,
            };
            let dir = TempDir::new("bad-bytes");
            let err = err_text(fetch_pimen(&stub, &dir, &limits));
            assert!(err.contains(want), "{want}: {err}");
            assert!(!dir.0.exists());
        }
        assert!(stub.seen().is_empty());
        Limits {
            max_file_bytes: FILE_BYTES_CEILING,
            max_task_bytes: TASK_BYTES_CEILING,
            max_mbps: Some(20.0),
        }
        .check()
        .unwrap();
    }

    #[test]
    fn regular_files_are_read_within_the_limit() {
        let dir = TempDir::new("read");
        std::fs::create_dir_all(&dir.0).unwrap();
        let path = dir.0.join("f");
        std::fs::write(&path, b"12345").unwrap();
        assert_eq!(read_regular_file(&path, 5).unwrap(), b"12345");
        let err = err_text(read_regular_file(&path, 4));
        assert!(err.contains("5 bytes, more than the limit of 4"), "{err}");
        // A file over the limit is refused from its size alone. Windows
        // reserves the whole size on the disk, so it is only just over.
        let big = dir.0.join("big");
        let size = if cfg!(windows) {
            MAX_FILE_BYTES + 1
        } else {
            1 << 40
        };
        File::create(&big).unwrap().set_len(size).unwrap();
        let err = err_text(read_regular_file(&big, MAX_FILE_BYTES));
        assert!(err.contains("more than the limit"), "{err}");
        let err = err_text(read_regular_file(&dir.0, MAX_FILE_BYTES));
        // Windows does not even open a folder as a file.
        let refused = if cfg!(windows) {
            "opening"
        } else {
            "not a regular file"
        };
        assert!(err.contains(refused), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn links_and_special_files_are_not_read() {
        use std::os::unix::ffi::OsStrExt;
        let dir = TempDir::new("read-special");
        std::fs::create_dir_all(&dir.0).unwrap();
        let link = dir.0.join("zero");
        std::os::unix::fs::symlink("/dev/zero", &link).unwrap();
        let err = err_text(read_regular_file(&link, MAX_FILE_BYTES));
        assert!(err.contains("links are not followed"), "{err}");
        let err = err_text(read_regular_file(Path::new("/dev/zero"), MAX_FILE_BYTES));
        assert!(err.contains("not a regular file"), "{err}");
        // A FIFO with no writer would block a plain open for ever.
        let fifo = dir.0.join(NAME);
        let c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: `c` is a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let start = Instant::now();
        let err = err_text(read_regular_file(&fifo, MAX_FILE_BYTES));
        assert!(err.contains("not a regular file"), "{err}");
        let stub = Stub::start(HashMap::new());
        let err = err_text(download_one(
            &Bucket::local(&stub.base()),
            &pimen_key(),
            TIC,
            1,
            &dir.0,
        ));
        assert!(err.contains("not a regular file"), "{err}");
        let err = err_text(check_local_file(&fifo, TIC, 1));
        assert!(err.contains("not a regular file"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(stub.seen().is_empty());
    }

    #[test]
    fn fetched_carries_the_checked_bytes() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("carry");
        let got = fetch_pimen(&stub, &dir, &no_rate_limit()).unwrap();
        let f = &got.found[0];
        // Replacing the file afterwards does not change what was fetched.
        std::fs::write(&f.path, b"swapped").unwrap();
        assert_eq!(f.data, fixture());
        assert_eq!(sha256_hex(&f.data), f.sha256);
        assert!(!format!("{f:?}").contains("data"));
    }

    #[test]
    fn public_bucket_is_https_only() {
        let bucket = Bucket::public();
        assert!(
            bucket
                .base
                .starts_with("https://stpubdata.s3.amazonaws.com/")
        );
        assert!(bucket.agent.config().https_only());
        assert_eq!(bucket.agent.config().max_redirects(), 0);
    }

    #[test]
    #[ignore = "needs network"]
    fn public_bucket_gives_the_fixture() {
        let dir = TempDir::new("public");
        let got =
            light_curves(&Bucket::public(), TIC, &[1, 2], &dir.0, &Limits::default()).unwrap();
        assert_eq!(got.missing, vec![2]);
        assert_eq!(got.found[0].key, pimen_key());
        assert_eq!(got.found[0].sha256, sha256_hex(&fixture()));
    }

    #[test]
    #[should_panic(expected = "local bucket")]
    fn local_bucket_must_be_loopback() {
        Bucket::local("http://example.com:80/");
    }

    // The phase-1 download (`fetch` and `validate` commands).

    #[test]
    fn download_one_fetches_and_reuses() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("one");
        let bucket = Bucket::local(&stub.base());
        let path = download_one(&bucket, &pimen_key(), TIC, 1, &dir.0).unwrap();
        assert_eq!(path, dir.0.join(NAME));
        assert_eq!(std::fs::read(&path).unwrap(), fixture());
        let again = download_one(&bucket, &pimen_key(), TIC, 1, &dir.0).unwrap();
        assert_eq!(again, path);
        // One listing-free GET: the second call reused the file.
        assert_eq!(stub.seen().len(), 1, "{:?}", stub.seen());
        assert_eq!(dir.entries(), vec![NAME.to_string()]);
    }

    #[test]
    fn download_one_replaces_an_unreadable_copy() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("one-unreadable");
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::write(dir.0.join(NAME), b"half a file").unwrap();
        let path =
            download_one(&Bucket::local(&stub.base()), &pimen_key(), TIC, 1, &dir.0).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), fixture());
    }

    #[test]
    fn download_one_refuses_a_file_of_another_star() {
        let key = other_star_key();
        let stub = Stub::start(HashMap::from([(format!("/{key}"), Reply::ok(fixture()))]));
        let dir = TempDir::new("one-other");
        let err = err_text(download_one(
            &Bucket::local(&stub.base()),
            &key,
            1,
            1,
            &dir.0,
        ));
        assert!(
            err.contains("file is for TIC 261136679 sector 1, expected TIC 1 sector 1"),
            "{err}"
        );
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn download_one_refuses_a_kept_file_of_another_star() {
        let key = other_star_key();
        let stub = Stub::start(HashMap::new());
        let dir = TempDir::new("one-kept-other");
        std::fs::create_dir_all(&dir.0).unwrap();
        let name = key.rsplit('/').next().unwrap();
        std::fs::write(dir.0.join(name), fixture()).unwrap();
        let err = err_text(download_one(
            &Bucket::local(&stub.base()),
            &key,
            1,
            1,
            &dir.0,
        ));
        assert!(err.contains("file is for TIC 261136679"), "{err}");
        assert!(stub.seen().is_empty());
    }

    #[test]
    fn download_one_refuses_unchecked_keys() {
        let stub = Stub::start(HashMap::new());
        let dir = TempDir::new("one-keys");
        let bucket = Bucket::local(&stub.base());
        for (key, tic, sector) in [
            (pimen_key(), TIC, 2),
            (pimen_key(), 1, 1),
            (format!("{}../{NAME}", prefix(TIC, 1)), TIC, 1),
            ("../../etc/passwd".to_string(), TIC, 1),
        ] {
            let err = err_text(download_one(&bucket, &key, tic, sector, &dir.0));
            assert!(err.contains("refusing key"), "{err}");
        }
        assert!(stub.seen().is_empty());
        assert!(!dir.0.exists());
    }

    #[test]
    fn local_file_check_flags_only_other_stars() {
        let dir = TempDir::new("local-check");
        std::fs::create_dir_all(&dir.0).unwrap();
        let path = dir.0.join(NAME);
        std::fs::write(&path, fixture()).unwrap();
        check_local_file(&path, TIC, 1).unwrap();
        let err = err_text(check_local_file(&path, TIC, 2));
        assert!(err.contains("expected TIC 261136679 sector 2"), "{err}");
        assert!(check_local_file(&path, 1, 1).is_err());
        std::fs::write(&path, b"garbage").unwrap();
        check_local_file(&path, 1, 1).unwrap();
    }
}
