//! Light curves of one task from the bucket, at keys derived from the TIC
//! and sector only.
//!
//! Nothing a coordinator sends becomes part of a URL except the two
//! integers: the client lists the star-sector prefix itself, keeps only
//! keys that pass [`valid_light_curve_key`], never follows a redirect and
//! caps every byte it reads. Files are written under a fresh temporary name
//! and renamed into place only once they are known to be the requested
//! star and sector, so the final name always holds a complete, checked file.

// `light_curves` is for the `work` loop; until it lands only tests call it.
#![cfg_attr(not(test), allow(dead_code))]

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use transit_core::fits;

use crate::mast::{
    self, BUCKET, MAX_FILE_BYTES, MAX_SECTOR, MAX_SECTORS, MAX_TIC, listing_keys, query_escape,
    sector_prefix, sha256_hex, valid_light_curve_key,
};

/// Largest bucket listing read for one star and sector.
const MAX_LISTING_BYTES: u64 = 4 << 20;

/// Bytes read between two rate-limit checks.
const CHUNK: usize = 64 << 10;

/// Slowest accepted rate cap, in megabits per second.
const MIN_MBPS: f64 = 0.1;

/// Longest single pause of the rate limiter.
const MAX_SLEEP: Duration = Duration::from_secs(5);

/// Age past which a temporary file of ours is a leftover of a dead run.
const STALE_PART: Duration = Duration::from_secs(3600);

/// Caps on what one task may download.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// Largest single file.
    pub max_file_bytes: u64,
    /// Largest sum over the files of one task.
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

impl Limits {
    /// Refuses a rate cap that is not a finite number of at least 0.1.
    pub fn check(&self) -> Result<()> {
        if let Some(mbps) = self.max_mbps
            && !(mbps.is_finite() && mbps >= MIN_MBPS)
        {
            bail!("max_mbps must be a finite number of at least {MIN_MBPS}, not {mbps}");
        }
        Ok(())
    }
}

/// Refuses a task outside the protocol's bounds.
fn check_task(tic: u64, sectors: &[u16]) -> Result<()> {
    if !(1..=MAX_TIC).contains(&tic) {
        bail!("TIC {tic} is outside 1..={MAX_TIC}");
    }
    if sectors.len() > MAX_SECTORS {
        bail!("{} sectors, more than {MAX_SECTORS}", sectors.len());
    }
    let mut seen = HashSet::new();
    for &sector in sectors {
        if !(1..=MAX_SECTOR).contains(&sector) {
            bail!("sector {sector} is outside 1..={MAX_SECTOR}");
        }
        if !seen.insert(sector) {
            bail!("sector {sector} is listed twice");
        }
    }
    Ok(())
}

/// One downloaded light curve.
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched {
    pub sector: u16,
    pub key: String,
    pub path: PathBuf,
    /// Lowercase hex SHA-256 of the file.
    pub sha256: String,
    pub bytes: u64,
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

/// Counter of the temporary names of this process.
static NEXT_PART: AtomicU64 = AtomicU64::new(0);

/// A temporary file `<name>.<pid>.<n>.part` beside its final name, created
/// fresh (never through an existing file or link) and removed when dropped
/// unless it was renamed into place.
struct PartFile {
    path: PathBuf,
    file: File,
    kept: bool,
}

impl PartFile {
    fn create(dir: &Path, name: &str) -> Result<Self> {
        let pid = std::process::id();
        for _ in 0..64 {
            let n = NEXT_PART.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!("{name}.{pid}.{n}.part"));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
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

/// Whether `file_name` is a temporary file this module writes for `tic`:
/// a valid light-curve name of that star, then `.<digits>.<digits>.part`.
fn is_our_part(file_name: &str, tic: u64) -> bool {
    let Some(stem) = file_name.strip_suffix(".part") else {
        return false;
    };
    let mut parts = stem.rsplitn(3, '.');
    let (Some(n), Some(pid), Some(name)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let sector = name.get(19..23).and_then(|s| s.parse::<u16>().ok());
    digits(n)
        && digits(pid)
        && sector.is_some_and(|s| {
            (1..=MAX_SECTOR).contains(&s)
                && valid_light_curve_key(&format!("{}{name}", sector_prefix(tic, s)), tic, s)
        })
}

/// Removes our temporary files for `tic` in `dir` older than an hour:
/// regular files only, never a link, never any other name.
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
        let old = meta
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > STALE_PART);
        if meta.file_type().is_file() && old {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Errors unless `bytes` is a light curve of `tic` in `sector`.
fn check_light_curve(bytes: &[u8], what: &str, tic: u64, sector: u16) -> Result<()> {
    let data =
        fits::read_sector(bytes).map_err(|e| anyhow!("{what}: not a valid light curve: {e}"))?;
    if data.tic != tic || data.sector != sector {
        bail!(
            "{what}: file is for TIC {} sector {}, expected TIC {tic} sector {sector}",
            data.tic,
            data.sector
        );
    }
    Ok(())
}

/// For a file found on disk: errors only if it parses as a light curve of
/// another star or sector. A file that does not parse is left to the
/// caller, which reads it anyway.
pub fn check_local_file(path: &Path, tic: u64, sector: u16) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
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
    #[cfg(any(test, feature = "e2e"))]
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
    fn find(&self, tic: u64, sector: u16) -> Result<Option<String>> {
        let url = format!(
            "{}?list-type=2&prefix={}",
            self.base,
            query_escape(&sector_prefix(tic, sector))
        );
        let listing = mast::get(&self.agent, &url, &[], &[200])
            .with_context(|| format!("listing TIC {tic} sector {sector}"))?
            .body_mut()
            .with_config()
            .limit(MAX_LISTING_BYTES)
            .read_to_string()
            .with_context(|| format!("reading listing {url} (limit {MAX_LISTING_BYTES} bytes)"))?;
        if !listing.contains("<ListBucketResult") {
            bail!("listing {url}: not a bucket listing");
        }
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
    /// through a temporary file. `cap` bytes at most, `limit` describing it
    /// in errors; `max_mbps` already checked.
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
        let mut response = mast::get(&self.agent, &url, &[], &[200])?;
        if let Some(length) = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            && length > cap
        {
            bail!("{url}: {length} bytes, more than {limit}");
        }
        let mut part = PartFile::create(dir, name)?;
        let mut reader = response.body_mut().as_reader();
        let mut bytes = Vec::new();
        let mut chunk = vec![0u8; CHUNK];
        let start = Instant::now();
        loop {
            let n = reader
                .read(&mut chunk)
                .with_context(|| format!("downloading {url}"))?;
            if n == 0 {
                break;
            }
            if bytes.len() as u64 + n as u64 > cap {
                bail!("{url}: more than {limit}");
            }
            bytes.extend_from_slice(&chunk[..n]);
            part.file
                .write_all(&chunk[..n])
                .with_context(|| format!("writing {}", part.path.display()))?;
            if let Some(mbps) = max_mbps
                && let Ok(due) =
                    Duration::try_from_secs_f64(bytes.len() as f64 * 8.0 / (mbps * 1e6))
            {
                let wait = due.saturating_sub(start.elapsed()).min(MAX_SLEEP);
                if !wait.is_zero() {
                    std::thread::sleep(wait);
                }
            }
        }
        check_light_curve(&bytes, key, tic, sector)?;
        part.persist(&dest)?;
        Ok(Fetched {
            sector,
            key: key.to_string(),
            path: dest,
            sha256: sha256_hex(&bytes),
            bytes: bytes.len() as u64,
        })
    }
}

/// Downloads the light curves of `tic` in `sectors` into `dir`. A sector
/// with no light curve in the bucket is listed in `missing`; any other
/// failure, and a task past `limits.max_task_bytes`, is an error. A task
/// or limits outside their bounds are refused before any request.
pub fn light_curves(
    bucket: &Bucket,
    tic: u64,
    sectors: &[u16],
    dir: &Path,
    limits: &Limits,
) -> Result<StarFiles> {
    check_task(tic, sectors)?;
    limits.check()?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    remove_stale_parts(dir, tic);
    let mut found = Vec::new();
    let mut missing = Vec::new();
    let mut total = 0u64;
    for &sector in sectors {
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
        let fetched = bucket
            .fetch_into(&key, tic, sector, dir, cap, &limit, limits.max_mbps)
            .with_context(|| format!("TIC {tic} sector {sector}"))?;
        total += fetched.bytes;
        found.push(fetched);
    }
    Ok(StarFiles { found, missing })
}

/// The phase-1 download of one file: `key` must be the light curve of `tic`
/// in `sector`. A valid copy of that star and sector already in `dir` is
/// kept; a copy of another star or sector, or a link, is an error; an
/// unreadable copy is replaced.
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
    let name = key.rsplit('/').next().unwrap_or(key);
    let path = dir.join(name);
    refuse_symlink(&path)?;
    if let Ok(bytes) = std::fs::read(&path)
        && fits::read_sector(&bytes).is_ok()
    {
        check_light_curve(&bytes, &path.display().to_string(), tic, sector)?;
        return Ok(path);
    }
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    remove_stale_parts(dir, tic);
    let limit = format!("the limit of {MAX_FILE_BYTES} bytes");
    let fetched = bucket
        .fetch_into(key, tic, sector, dir, MAX_FILE_BYTES, &limit, None)
        .with_context(|| format!("downloading {key}"))?;
    Ok(fetched.path)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::SystemTime;

    use super::*;
    use crate::http_stub::{Reply, Stub};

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
            query_escape(&sector_prefix(tic, sector))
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
        format!("{}{NAME}", sector_prefix(TIC, 1))
    }

    fn other_star_key() -> String {
        format!(
            "{}tess2018206045859-s0001-0000000000000001-0120-s_lc.fits",
            sector_prefix(1, 1)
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

    fn err_text<T: std::fmt::Debug>(r: Result<T>) -> String {
        format!("{:#}", r.unwrap_err())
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
                format!("{}{NAME}", sector_prefix(1, 1)),
                format!("{}../{NAME}", sector_prefix(TIC, 1)),
            ],
        );
    }

    #[test]
    fn keys_with_odd_characters_are_ignored() {
        let p = sector_prefix(TIC, 1);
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
        let key_2 = format!("{}{NAME_2}", sector_prefix(TIC, 2));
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

    #[cfg(unix)]
    #[test]
    fn planted_part_links_are_not_followed() {
        use std::os::unix::fs::symlink;
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("part-link");
        let victim_dir = TempDir::new("part-link-victim");
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::create_dir_all(&victim_dir.0).unwrap();
        let victim = victim_dir.0.join("victim");
        std::fs::write(&victim, b"victim").unwrap();
        // The old fixed name, and the next names this process would use.
        symlink(&victim, dir.0.join(format!("{NAME}.part"))).unwrap();
        let next = NEXT_PART.load(Ordering::Relaxed);
        for n in next..next + 8 {
            let link = dir
                .0
                .join(format!("{NAME}.{}.{n}.part", std::process::id()));
            let _ = symlink(&victim, link);
        }
        let got = fetch_pimen(&stub, &dir, &no_rate_limit()).unwrap();
        assert_eq!(got.found[0].sha256, sha256_hex(&fixture()));
        assert_eq!(std::fs::read(&victim).unwrap(), b"victim");
        assert_eq!(std::fs::read(dir.0.join(NAME)).unwrap(), fixture());
    }

    #[cfg(unix)]
    #[test]
    fn final_name_link_is_refused() {
        use std::os::unix::fs::symlink;
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("final-link");
        let victim_dir = TempDir::new("final-link-victim");
        std::fs::create_dir_all(&dir.0).unwrap();
        std::fs::create_dir_all(&victim_dir.0).unwrap();
        let victim = victim_dir.0.join("victim");
        std::fs::write(&victim, b"victim").unwrap();
        symlink(&victim, dir.0.join(NAME)).unwrap();
        let err = err_text(fetch_pimen(&stub, &dir, &no_rate_limit()));
        assert!(err.contains("is a symbolic link"), "{err}");
        assert_eq!(std::fs::read(&victim).unwrap(), b"victim");
        assert!(
            std::fs::symlink_metadata(dir.0.join(NAME))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(dir.entries(), vec![NAME.to_string()]);
    }

    fn age(path: &Path, by: Duration) {
        let file = OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - by).unwrap();
    }

    #[test]
    fn stale_parts_are_removed() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("stale");
        std::fs::create_dir_all(&dir.0).unwrap();
        let two_hours = Duration::from_secs(7200);
        let old = format!("{NAME}.999999.7.part");
        let fresh = format!("{NAME}.999999.8.part");
        let old_other_star =
            "tess2018206045859-s0001-0000000000000001-0120-s_lc.fits.999999.7.part".to_string();
        let old_foreign = [
            "notes.part".to_string(),
            format!("{NAME}.part"),
            format!("{NAME}.x.7.part"),
        ];
        for name in [&old, &fresh, &old_other_star]
            .into_iter()
            .chain(&old_foreign)
        {
            std::fs::write(dir.0.join(name), b"partial").unwrap();
        }
        for name in [&old, &old_other_star].into_iter().chain(&old_foreign) {
            age(&dir.0.join(name), two_hours);
        }
        #[cfg(unix)]
        let victim_dir = TempDir::new("stale-victim");
        #[cfg(unix)]
        {
            std::fs::create_dir_all(&victim_dir.0).unwrap();
            let victim = victim_dir.0.join("victim");
            std::fs::write(&victim, b"victim").unwrap();
            age(&victim, two_hours);
            std::os::unix::fs::symlink(&victim, dir.0.join(format!("{NAME}.999999.9.part")))
                .unwrap();
        }
        fetch_pimen(&stub, &dir, &no_rate_limit()).unwrap();
        let entries = dir.entries();
        assert!(!entries.contains(&old), "{entries:?}");
        for kept in [&fresh, &old_other_star, &NAME.to_string()] {
            assert!(entries.contains(kept), "{kept}: {entries:?}");
        }
        for kept in &old_foreign {
            assert!(entries.contains(kept), "{kept}: {entries:?}");
        }
        #[cfg(unix)]
        {
            assert!(entries.contains(&format!("{NAME}.999999.9.part")));
            assert_eq!(
                std::fs::read(victim_dir.0.join("victim")).unwrap(),
                b"victim"
            );
        }
    }

    #[test]
    fn part_names_are_recognised() {
        assert!(is_our_part(&format!("{NAME}.12.0.part"), TIC));
        assert!(is_our_part(&format!("{NAME_2}.1.99.part"), TIC));
        for name in [
            format!("{NAME}.part"),
            format!("{NAME}.12.part"),
            format!("{NAME}.12.0"),
            format!("{NAME}.a.0.part"),
            format!("{NAME}.12..part"),
            format!("x{NAME}.12.0.part"),
            "notes.12.0.part".to_string(),
        ] {
            assert!(!is_our_part(&name, TIC), "{name}");
        }
        assert!(!is_our_part(&format!("{NAME}.12.0.part"), 1));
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
            (format!("{}../{NAME}", sector_prefix(TIC, 1)), TIC, 1),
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
