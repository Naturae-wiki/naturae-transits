//! Light curves of one task from the bucket, at keys derived from the TIC
//! and sector only.
//!
//! Nothing a coordinator sends becomes part of a URL except the two
//! integers: the client lists the star-sector prefix itself, keeps only
//! keys that pass [`valid_light_curve_key`], never follows a redirect and
//! caps every byte it reads.

// Used by the `work` loop; until it lands only the tests call this module.
#![cfg_attr(not(test), allow(dead_code))]

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use transit_core::fits;

use crate::mast::{
    self, BUCKET, listing_keys, query_escape, sector_prefix, sha256_hex, valid_light_curve_key,
};

/// Largest bucket listing read for one star and sector.
const MAX_LISTING_BYTES: u64 = 4 << 20;

/// Bytes read between two rate-limit checks.
const CHUNK: usize = 64 << 10;

/// Caps on what one task may download.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// Largest single file.
    pub max_file_bytes: u64,
    /// Largest sum over the files of one task.
    pub max_task_bytes: u64,
    /// Download rate cap in megabits per second; `None` for no cap.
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
            .with_context(|| format!("reading listing {url}"))?;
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

    /// Downloads a validated `key` into `dir`, reading at most `cap` bytes.
    fn download(
        &self,
        key: &str,
        tic: u64,
        sector: u16,
        dir: &Path,
        cap: u64,
        max_mbps: Option<f64>,
    ) -> Result<Fetched> {
        // Checked again here so that no caller can pass an unchecked key.
        if !valid_light_curve_key(key, tic, sector) {
            bail!("refusing key {key:?} for TIC {tic} sector {sector}");
        }
        let name = key.rsplit('/').next().unwrap_or(key);
        let path = dir.join(name);
        let part = dir.join(format!("{name}.part"));
        let url = format!("{}{key}", self.base);
        let result = self
            .download_to(&url, &part, cap, max_mbps)
            .and_then(|bytes| {
                let data = fits::read_sector(&bytes)
                    .map_err(|e| anyhow::anyhow!("{key}: not a valid light curve: {e}"))?;
                if data.tic != tic || data.sector != sector {
                    bail!(
                        "{key}: file is for TIC {} sector {}, expected TIC {tic} sector {sector}",
                        data.tic,
                        data.sector
                    );
                }
                std::fs::rename(&part, &path)
                    .with_context(|| format!("renaming to {}", path.display()))?;
                Ok(Fetched {
                    sector,
                    key: key.to_string(),
                    path: path.clone(),
                    sha256: sha256_hex(&bytes),
                    bytes: bytes.len() as u64,
                })
            });
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        result
    }

    /// GETs `url` into `part`, failing past `cap` bytes; returns the bytes.
    fn download_to(
        &self,
        url: &str,
        part: &Path,
        cap: u64,
        max_mbps: Option<f64>,
    ) -> Result<Vec<u8>> {
        let mut response = mast::get(&self.agent, url, &[], &[200])?;
        if let Some(length) = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            && length > cap
        {
            bail!("{url}: {length} bytes, more than the limit of {cap}");
        }
        let mut file =
            File::create(part).with_context(|| format!("creating {}", part.display()))?;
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
                bail!("{url}: more than the limit of {cap} bytes");
            }
            bytes.extend_from_slice(&chunk[..n]);
            file.write_all(&chunk[..n])
                .with_context(|| format!("writing {}", part.display()))?;
            if let Some(mbps) = max_mbps.filter(|m| m.is_finite() && *m > 0.0) {
                let due = Duration::from_secs_f64(bytes.len() as f64 * 8.0 / (mbps * 1e6));
                if let Some(wait) = due.checked_sub(start.elapsed()) {
                    std::thread::sleep(wait);
                }
            }
        }
        file.sync_all()
            .with_context(|| format!("writing {}", part.display()))?;
        Ok(bytes)
    }
}

/// Downloads the light curves of `tic` in `sectors` into `dir`. A sector
/// with no light curve in the bucket is listed in `missing`; any other
/// failure, and a task past `limits.max_task_bytes`, is an error.
pub fn light_curves(
    bucket: &Bucket,
    tic: u64,
    sectors: &[u16],
    dir: &Path,
    limits: &Limits,
) -> Result<StarFiles> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut found = Vec::new();
    let mut missing = Vec::new();
    let mut total = 0u64;
    for &sector in sectors {
        let Some(key) = bucket.find(tic, sector)? else {
            missing.push(sector);
            continue;
        };
        let left = limits.max_task_bytes.saturating_sub(total);
        if left == 0 {
            bail!(
                "TIC {tic}: task is larger than the limit of {} bytes",
                limits.max_task_bytes
            );
        }
        let cap = limits.max_file_bytes.min(left);
        let fetched = bucket
            .download(&key, tic, sector, dir, cap, limits.max_mbps)
            .with_context(|| {
                format!(
                    "TIC {tic} sector {sector} (limits: {} bytes per file, {} per task)",
                    limits.max_file_bytes, limits.max_task_bytes
                )
            })?;
        total += fetched.bytes;
        found.push(fetched);
    }
    Ok(StarFiles { found, missing })
}

#[cfg(test)]
#[path = "../tests/support/http_stub.rs"]
mod http_stub;

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    use super::http_stub::{Reply, Stub};

    const TIC: u64 = 261136679;
    const NAME: &str = "tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";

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
            match std::fs::read_dir(&self.0) {
                Ok(entries) => entries
                    .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect(),
                Err(_) => Vec::new(),
            }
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

    #[test]
    fn fetches_fixture_and_reports_digest() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("digest");
        let got = light_curves(
            &Bucket::local(&stub.base()),
            TIC,
            &[1],
            &dir.0,
            &no_rate_limit(),
        )
        .unwrap();
        assert!(got.missing.is_empty());
        assert_eq!(got.found.len(), 1);
        let f = &got.found[0];
        assert_eq!(f.sector, 1);
        assert_eq!(f.key, pimen_key());
        assert_eq!(f.sha256, sha256_hex(&fixture()));
        assert_eq!(f.bytes, fixture().len() as u64);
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
        let got = light_curves(
            &Bucket::local(&stub.base()),
            TIC,
            &[1],
            &dir.0,
            &no_rate_limit(),
        );
        let err = format!("{:#}", got.unwrap_err());
        assert!(err.contains("302"), "{err}");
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
        let got = light_curves(
            &Bucket::local(&stub.base()),
            TIC,
            &[1],
            &dir.0,
            &no_rate_limit(),
        );
        assert!(got.is_err());
        assert!(elsewhere.seen().is_empty());
    }

    #[test]
    fn foreign_keys_are_ignored() {
        let keys = [
            "../../etc/passwd".to_string(),
            format!(
                "{}tess2018206045859-s0001-0000000000000001-0120-s_lc.fits",
                sector_prefix(TIC, 1)
            ),
            format!("{}{NAME}", sector_prefix(1, 1)),
            format!("{}../{NAME}", sector_prefix(TIC, 1)),
        ];
        let mut routes = HashMap::from([(listing_path(TIC, 1), listing(&keys, false))]);
        for key in &keys {
            routes.insert(format!("/{key}"), Reply::ok(fixture()));
        }
        let stub = Stub::start(routes);
        let dir = TempDir::new("foreign");
        let got = light_curves(
            &Bucket::local(&stub.base()),
            TIC,
            &[1],
            &dir.0,
            &no_rate_limit(),
        )
        .unwrap();
        assert!(got.found.is_empty());
        assert_eq!(got.missing, vec![1]);
        assert_eq!(stub.seen(), vec![format!("GET {}", listing_path(TIC, 1))]);
    }

    #[test]
    fn oversized_file_is_aborted() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("oversized");
        let limits = Limits {
            max_file_bytes: 1000,
            ..no_rate_limit()
        };
        let got = light_curves(&Bucket::local(&stub.base()), TIC, &[1], &dir.0, &limits);
        assert!(got.is_err());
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
        let got = light_curves(&Bucket::local(&stub.base()), TIC, &[1], &dir.0, &limits);
        let err = format!("{:#}", got.unwrap_err());
        assert!(err.contains("more than the limit of 100000 bytes"), "{err}");
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn task_size_is_capped() {
        let stub = pimen_stub(Reply::ok(fixture()));
        let dir = TempDir::new("task-cap");
        let limits = Limits {
            max_task_bytes: 1000,
            ..no_rate_limit()
        };
        let got = light_curves(&Bucket::local(&stub.base()), TIC, &[1], &dir.0, &limits);
        assert!(got.is_err());
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn file_for_other_star_is_refused() {
        let key = format!(
            "{}tess2018206045859-s0001-0000000000000001-0120-s_lc.fits",
            sector_prefix(1, 1)
        );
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
        let err = format!("{:#}", got.unwrap_err());
        assert!(
            err.contains("TIC 261136679") && err.contains("TIC 1 "),
            "{err}"
        );
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn invalid_file_is_refused() {
        let stub = pimen_stub(Reply::ok(b"SIMPLE  = not really".to_vec()));
        let dir = TempDir::new("invalid");
        let got = light_curves(
            &Bucket::local(&stub.base()),
            TIC,
            &[1],
            &dir.0,
            &no_rate_limit(),
        );
        assert!(got.is_err());
        assert!(dir.entries().is_empty(), "{:?}", dir.entries());
    }

    #[test]
    fn error_status_is_refused() {
        let stub = Stub::start(HashMap::from([(
            listing_path(TIC, 1),
            Reply::new(403, b"<Error/>".to_vec()),
        )]));
        let dir = TempDir::new("status");
        let got = light_curves(
            &Bucket::local(&stub.base()),
            TIC,
            &[1],
            &dir.0,
            &no_rate_limit(),
        );
        assert!(format!("{:#}", got.unwrap_err()).contains("403"));
    }

    #[test]
    fn truncated_listing_is_error() {
        let stub = Stub::start(HashMap::from([(
            listing_path(TIC, 1),
            listing(&[pimen_key()], true),
        )]));
        let dir = TempDir::new("truncated");
        let got = light_curves(
            &Bucket::local(&stub.base()),
            TIC,
            &[1],
            &dir.0,
            &no_rate_limit(),
        );
        assert!(format!("{:#}", got.unwrap_err()).contains("truncated"));
        assert_eq!(stub.seen().len(), 1);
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
        light_curves(&Bucket::local(&stub.base()), TIC, &[1], &dir.0, &limits).unwrap();
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(1500), "{elapsed:?}");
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
}
