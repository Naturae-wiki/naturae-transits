//! File lookup and download from the public bucket.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};

// The bucket address, the bounds and the key rules below are local copies
// of those in the `transit-protocol` crate; replace them with its
// re-exports once that crate is merged.

/// The public TESS bucket.
pub const BUCKET: &str = "https://stpubdata.s3.amazonaws.com/";

/// Largest TIC identifier a task may name.
pub const MAX_TIC: u64 = 9_999_999_999;
/// Largest sector number a task may name.
pub const MAX_SECTOR: u16 = 999;
/// Most sectors in one task.
pub const MAX_SECTORS: usize = 120;
/// Highest per-file byte cap a client may be configured with (four times
/// the default of 64 MiB; the plan names no value).
pub const FILE_BYTES_CEILING: u64 = 256 << 20;
/// Highest per-task byte cap a client may be configured with (four times
/// the default of 1 GiB; the plan names no value).
pub const TASK_BYTES_CEILING: u64 = 4 << 30;

/// Refuses a task outside the bounds above: TIC, sector numbers, count,
/// duplicates.
pub fn check_task(tic: u64, sectors: &[u16]) -> Result<()> {
    if !(1..=MAX_TIC).contains(&tic) {
        bail!("TIC {tic} is outside 1..={MAX_TIC}");
    }
    if sectors.len() > MAX_SECTORS {
        bail!("{} sectors, more than {MAX_SECTORS}", sectors.len());
    }
    let mut seen = std::collections::HashSet::new();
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

/// Bucket prefix holding the files of one star in one sector.
///
/// # Panics
///
/// If `tic` has more than 16 digits, which the bucket layout cannot hold;
/// callers check tasks with [`check_task`] first.
pub fn sector_prefix(tic: u64, sector: u16) -> String {
    assert!(
        tic <= 9_999_999_999_999_999,
        "TIC {tic} does not fit the bucket layout"
    );
    let t = format!("{tic:016}");
    format!(
        "tess/public/tid/s{sector:04}/{}/{}/{}/{}/",
        &t[0..4],
        &t[4..8],
        &t[8..12],
        &t[12..16]
    )
}

/// Whether `key` is the 2-minute light curve of `tic` in `sector`: the
/// star-sector prefix followed by exactly
/// `tess<13 digits>-s<sector:04>-<tic:016>-<4 digits>-s_lc.fits`.
/// No other character is allowed anywhere, so no `/`, `..`, `%` or `?`.
pub fn valid_light_curve_key(key: &str, tic: u64, sector: u16) -> bool {
    if !(1..=MAX_TIC).contains(&tic) || !(1..=MAX_SECTOR).contains(&sector) {
        return false;
    }
    let Some(name) = key.strip_prefix(&sector_prefix(tic, sector)) else {
        return false;
    };
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let Some(rest) = name.strip_prefix("tess") else {
        return false;
    };
    let Some((stamp, rest)) = rest.split_at_checked(13) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(&format!("-s{sector:04}-{tic:016}-")) else {
        return false;
    };
    let Some(camera) = rest.strip_suffix("-s_lc.fits") else {
        return false;
    };
    digits(stamp, 13) && digits(camera, 4)
}

/// TIC and sector of a valid light-curve key, read from its file name and
/// then checked with [`valid_light_curve_key`]; `None` for any other key.
pub fn parse_light_curve_key(key: &str) -> Option<(u64, u16)> {
    let name = key.rsplit('/').next()?;
    // tess<13 digits>-s<4 digits>-<16 digits>-<4 digits>-s_lc.fits
    let sector: u16 = name.get(19..23)?.parse().ok()?;
    let tic: u64 = name.get(24..40)?.parse().ok()?;
    if !(1..=MAX_TIC).contains(&tic) || !(1..=MAX_SECTOR).contains(&sector) {
        return None;
    }
    valid_light_curve_key(key, tic, sector).then_some((tic, sector))
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Longest wait for any single network read, and for response headers.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// Overall time allowed for a small request (listing, header, table).
/// Downloads have no overall ureq timeout: their deadline is enforced in
/// the read loop, which also sleeps for the rate cap.
const SMALL_REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

/// Largest bucket listing page read.
pub const MAX_LISTING_BYTES: u64 = 4 << 20;

/// Settings shared by every agent: no redirects, per-read timeouts, and
/// every status returned as a response so that callers check it explicitly
/// (with no redirects a 3xx is a normal response, never followed).
fn agent_config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(READ_TIMEOUT))
        .timeout_per_read(Some(READ_TIMEOUT))
}

/// The agent for public hosts: HTTPS only, the system proxy if any.
pub fn public_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| agent_config().https_only(true).build().into())
}

/// The agent for a local test server: plain HTTP, never through a proxy.
#[cfg(any(test, feature = "e2e"))]
pub fn local_agent() -> ureq::Agent {
    agent_config().proxy(None).build().into()
}

/// GET `url` as a small request (overall timeout
/// [`SMALL_REQUEST_TIMEOUT`]) and refuse any status not in `ok`.
pub fn get(
    agent: &ureq::Agent,
    url: &str,
    headers: &[(&str, &str)],
    ok: &[u16],
) -> Result<ureq::http::Response<ureq::Body>> {
    send(agent, url, headers, ok, Some(SMALL_REQUEST_TIMEOUT))
}

/// GET `url` for a download: status 200 only, no overall timeout (the
/// caller enforces its deadline while reading).
pub fn get_stream(agent: &ureq::Agent, url: &str) -> Result<ureq::http::Response<ureq::Body>> {
    send(agent, url, &[], &[200], None)
}

fn send(
    agent: &ureq::Agent,
    url: &str,
    headers: &[(&str, &str)],
    ok: &[u16],
    overall: Option<Duration>,
) -> Result<ureq::http::Response<ureq::Body>> {
    let mut request = agent.get(url).config().timeout_global(overall).build();
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = request.call().map_err(|e| anyhow!("{url}: {e}"))?;
    let status = response.status().as_u16();
    if !ok.contains(&status) {
        bail!("{url}: unexpected HTTP status {status}");
    }
    Ok(response)
}

/// Body of a GET request as text.
pub fn get_text(url: &str) -> Result<String> {
    get(public_agent(), url, &[], &[200])?
        .body_mut()
        .with_config()
        .limit(64 << 20)
        .read_to_string()
        .with_context(|| format!("reading {url}"))
}

/// A listing page at `url`: status 200, at most [`MAX_LISTING_BYTES`],
/// and a `<ListBucketResult` document.
pub fn read_listing(agent: &ureq::Agent, url: &str) -> Result<String> {
    let listing = get(agent, url, &[], &[200])?
        .body_mut()
        .with_config()
        .limit(MAX_LISTING_BYTES)
        .read_to_string()
        .with_context(|| format!("reading listing {url} (limit {MAX_LISTING_BYTES} bytes)"))?;
    if !listing.contains("<ListBucketResult") {
        bail!("listing {url}: not a bucket listing");
    }
    Ok(listing)
}

/// Text between the first `<tag>` and the following `</tag>`.
fn xml_element<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let len = text.get(start..)?.find(&close)?;
    text.get(start..start + len)
}

/// Continuation token of a truncated listing page; `None` on the last page.
fn next_continuation_token(listing: &str) -> Option<String> {
    if !listing.contains("<IsTruncated>true</IsTruncated>") {
        return None;
    }
    xml_element(listing, "NextContinuationToken").map(str::to_string)
}

/// Percent-encodes everything except RFC 3986 unreserved characters.
pub fn query_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// One page of the bucket listing under `prefix`: the 2-minute light-curve
/// keys in key order, and the token of the next page if there is one.
pub fn list_page(prefix: &str, token: Option<&str>) -> Result<(Vec<String>, Option<String>)> {
    let mut url = format!("{BUCKET}?list-type=2&prefix={}", query_escape(prefix));
    if let Some(t) = token {
        url.push_str("&continuation-token=");
        url.push_str(&query_escape(t));
    }
    let listing = read_listing(public_agent(), &url)?;
    Ok((
        page_light_curve_keys(&listing),
        next_continuation_token(&listing),
    ))
}

/// Bytes read for a primary header: ten FITS blocks.
const HEADER_BYTES: usize = 28_800;

/// The first [`HEADER_BYTES`] of `key` (an HTTP range request).
pub fn header_bytes(key: &str) -> Result<Vec<u8>> {
    header_bytes_from(public_agent(), BUCKET, key)
}

/// The first [`HEADER_BYTES`] of `base` + `key`. A server that ignores the
/// range and answers 200 with the whole file is read only that far.
fn header_bytes_from(agent: &ureq::Agent, base: &str, key: &str) -> Result<Vec<u8>> {
    use std::io::Read;
    let url = format!("{base}{key}");
    let range = format!("bytes=0-{}", HEADER_BYTES - 1);
    let mut response = get(agent, &url, &[("Range", &range)], &[200, 206])
        .with_context(|| format!("reading header of {key}"))?;
    let mut out = Vec::with_capacity(HEADER_BYTES);
    response
        .body_mut()
        .as_reader()
        .take(HEADER_BYTES as u64)
        .read_to_end(&mut out)
        .with_context(|| format!("reading header of {key}"))?;
    Ok(out)
}

/// The first [`HEADER_BYTES`] of a local file (fewer if it is shorter).
/// The file is opened as [`crate::fetch::open_regular`] opens it.
pub fn local_header_bytes(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let (file, _) = crate::fetch::open_regular(path, MAX_FILE_BYTES)?;
    let mut out = Vec::with_capacity(HEADER_BYTES);
    file.take(HEADER_BYTES as u64)
        .read_to_end(&mut out)
        .with_context(|| format!("reading {}", path.display()))?;
    Ok(out)
}

/// Value of `keyword` in the first FITS header of `bytes`: the text after
/// `= ` up to a `/` comment, trimmed, with quotes of a string removed.
/// Scanning stops at the `END` card. `None` if the keyword is absent.
pub fn header_value(bytes: &[u8], keyword: &str) -> Option<String> {
    for card in bytes.as_chunks::<80>().0 {
        let name = std::str::from_utf8(card.get(..8)?).ok()?.trim_end();
        if name == "END" {
            return None;
        }
        if name != keyword || card.get(8..10) != Some(b"= ".as_slice()) {
            continue;
        }
        let value = std::str::from_utf8(card.get(10..)?).ok()?.trim_start();
        if let Some(quoted) = value.strip_prefix('\'') {
            return quoted.split('\'').next().map(|s| s.trim_end().to_string());
        }
        return Some(value.split('/').next().unwrap_or("").trim().to_string());
    }
    None
}

/// The 2-minute light-curve keys of one listing page, truncated or not.
fn page_light_curve_keys(listing: &str) -> Vec<String> {
    listing_keys(listing)
        .into_iter()
        .filter(|key| key.ends_with("-s_lc.fits") && !key.contains("fast-lc"))
        .collect()
}

/// Every `<Key>` of a listing page, in order, as written.
pub fn listing_keys(listing: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = listing;
    while let Some(start) = rest.find("<Key>") {
        let after = &rest[start + "<Key>".len()..];
        let Some(end) = after.find("</Key>") else {
            break;
        };
        keys.push(after[..end].to_string());
        rest = &after[end + "</Key>".len()..];
    }
    keys
}

/// Largest light-curve file read by the phase-1 commands.
pub const MAX_FILE_BYTES: u64 = 64 << 20;

/// Key of the 2-minute light curve of a star in a sector, if there is one.
pub fn find_light_curve(tic: u64, sector: u16) -> Result<Option<String>> {
    check_task(tic, &[sector])?;
    crate::fetch::Bucket::public().find(tic, sector)
}

/// Downloads `key`, the light curve of `tic` in `sector`, into `dir`,
/// unless a valid copy of that star and sector is already there.
pub fn download(key: &str, tic: u64, sector: u16, dir: &Path) -> Result<PathBuf> {
    crate::fetch::download_one(&crate::fetch::Bucket::public(), key, tic, sector, dir)
}

/// [`download`] for a caller that has only the key: the TIC and sector are
/// read from the validated key, and the TIC must equal `tic`.
pub fn download_key(key: &str, tic: u64, dir: &Path) -> Result<PathBuf> {
    match parse_light_curve_key(key) {
        Some((t, sector)) if t == tic => download(key, tic, sector, dir),
        _ => bail!("{key:?} is not a light-curve key of TIC {tic}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_layout() {
        assert_eq!(
            sector_prefix(261136679, 1),
            "tess/public/tid/s0001/0000/0002/6113/6679/"
        );
        assert_eq!(
            sector_prefix(25155310, 12),
            "tess/public/tid/s0012/0000/0000/2515/5310/"
        );
    }

    #[test]
    fn light_curve_key_rules() {
        let p = "tess/public/tid/s0001/0000/0002/6113/6679/";
        let name = "tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";
        let key = format!("{p}{name}");
        assert!(valid_light_curve_key(&key, 261136679, 1));
        let refused = [
            key.replace("-s0001-", "-s0002-"),
            key.replace("0000000261136679", "0000000261136670"),
            key.replace("-s_lc.fits", "-s_dvt.fits"),
            key.replace("-s_lc.fits", "-a_fast-lc.fits"),
            format!("{p}../{name}"),
            format!("{p}%2F{name}"),
            format!("{key}?x=1"),
            format!("/{key}"),
            format!("tess/public/tid/s0002/0000/0002/6113/6679/{name}"),
            format!("{p}tess201820604585-s0001-0000000261136679-0120-s_lc.fits"),
            format!("{p}tess2018206045859-s0001-0000000261136679-012a-s_lc.fits"),
        ];
        for bad in &refused {
            assert!(!valid_light_curve_key(bad, 261136679, 1), "{bad}");
        }
        assert!(!valid_light_curve_key(&key, 261136679, 2));
        assert!(!valid_light_curve_key(&key, 1, 1));
    }

    #[test]
    fn light_curve_keys_are_parsed() {
        let key = "tess/public/tid/s0001/0000/0002/6113/6679/\
                   tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";
        assert_eq!(parse_light_curve_key(key), Some((261136679, 1)));
        // The name must agree with the prefix it sits under.
        let moved = "tess/public/tid/s0002/0000/0002/6113/6679/\
                     tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";
        assert_eq!(parse_light_curve_key(moved), None);
        let zero = "tess/public/tid/s0001/0000/0000/0000/0000/\
                    tess2018206045859-s0001-0000000000000000-0120-s_lc.fits";
        assert_eq!(parse_light_curve_key(zero), None);
        for bad in ["", "x", "tess-s_lc.fits", "../../etc/passwd"] {
            assert_eq!(parse_light_curve_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn header_read_takes_206_or_a_whole_200() {
        use crate::http_stub::{Reply, Stub};
        let file = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../transit-core/tests/fixtures/pimen_s0001_lc.fits"
        ))
        .unwrap();
        let stub = Stub::start(std::collections::HashMap::from([
            (
                "/ranged".to_string(),
                Reply::new(206, file[..HEADER_BYTES].to_vec()),
            ),
            // A server that ignores Range sends the whole file.
            ("/whole".to_string(), Reply::ok(file.clone())),
            (
                "/moved".to_string(),
                Reply::redirect("http://127.0.0.1:1/x"),
            ),
            ("/gone".to_string(), Reply::new(404, Vec::new())),
        ]));
        let agent = local_agent();
        let base = stub.base();
        let ranged = header_bytes_from(&agent, &base, "ranged").unwrap();
        let whole = header_bytes_from(&agent, &base, "whole").unwrap();
        assert_eq!(ranged, &file[..HEADER_BYTES]);
        assert_eq!(whole, &file[..HEADER_BYTES]);
        assert_eq!(header_value(&whole, "TICID").as_deref(), Some("261136679"));
        for (path, status) in [("moved", "302"), ("gone", "404")] {
            let err = format!("{:#}", header_bytes_from(&agent, &base, path).unwrap_err());
            assert!(
                err.contains(&format!("unexpected HTTP status {status}")),
                "{err}"
            );
        }
    }

    #[test]
    fn sha256_is_lowercase_hex() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn picks_only_two_minute_light_curve() {
        let p = "tess/public/tid/s0001/0000/0002/6113/6679/";
        let listing = format!(
            "<?xml version=\"1.0\"?><ListBucketResult><IsTruncated>false</IsTruncated>\
             <Contents><Key>{p}tess2018206045859-s0001-0000000261136679-0120-s_lc.fits</Key></Contents>\
             <Contents><Key>{p}tess2018206045859-s0001-0000000261136679-0120-s_dvt.fits</Key></Contents>\
             <Contents><Key>{p}tess2018206045859-s0001-0000000261136679-0120-s_tp.fits</Key></Contents>\
             <Contents><Key>{p}tess2018206045859-s0001-0000000261136679-0120-a_fast-lc.fits</Key></Contents>\
             </ListBucketResult>"
        );
        assert_eq!(
            page_light_curve_keys(&listing),
            vec![format!(
                "{p}tess2018206045859-s0001-0000000261136679-0120-s_lc.fits"
            )]
        );
    }

    #[test]
    fn phase_one_lookups_check_the_task_first() {
        // No network is touched: these fail on the bounds.
        for (tic, sector) in [(0, 1), (MAX_TIC + 1, 1), (1, 0), (1, MAX_SECTOR + 1)] {
            let err = format!("{:#}", find_light_curve(tic, sector).unwrap_err());
            assert!(err.contains("is outside"), "{err}");
        }
    }

    #[test]
    #[should_panic(expected = "does not fit the bucket layout")]
    fn sector_prefix_refuses_long_tics() {
        sector_prefix(10_000_000_000_000_000, 1);
    }

    #[test]
    fn key_rules_refuse_out_of_bounds_numbers() {
        let key = "tess/public/tid/s0001/0000/0002/6113/6679/\
                   tess2018206045859-s0001-0000000261136679-0120-s_lc.fits";
        assert!(!valid_light_curve_key(key, u64::MAX, 1));
        assert!(!valid_light_curve_key(key, 261136679, u16::MAX));
        assert!(check_task(MAX_TIC, &[MAX_SECTOR]).is_ok());
    }

    #[test]
    fn empty_listing_has_no_keys() {
        let l = "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
        assert!(page_light_curve_keys(l).is_empty());
    }

    #[test]
    fn continuation_token_only_on_truncated_pages() {
        let page = "<ListBucketResult><NextContinuationToken>a+b/c=</NextContinuationToken>\
                    <IsTruncated>true</IsTruncated><Contents><Key>x/y-s_lc.fits</Key></Contents>\
                    </ListBucketResult>";
        assert_eq!(next_continuation_token(page).as_deref(), Some("a+b/c="));
        assert_eq!(
            page_light_curve_keys(page),
            vec!["x/y-s_lc.fits".to_string()]
        );
        let last = "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
        assert_eq!(next_continuation_token(last), None);
    }

    #[test]
    fn escapes_query_values() {
        assert_eq!(query_escape("a+b/c=d_e.f~g-h"), "a%2Bb%2Fc%3Dd_e.f~g-h");
    }

    fn card(text: &str) -> String {
        format!("{text:<80}")
    }

    #[test]
    fn reads_header_values_up_to_end() {
        let header = [
            card("SIMPLE  =                    T / conforms to FITS standard"),
            card("TICID   =            261136679 / unique tess target identifier"),
            card("OBJECT  = 'TIC 261136679'      / string version of target id"),
            card("TESSMAG =           5.10540009 / [mag] TESS magnitude"),
            card("END"),
            card("RADIUS  =                  1.1 / after END"),
        ]
        .concat();
        let b = header.as_bytes();
        assert_eq!(header_value(b, "TESSMAG").as_deref(), Some("5.10540009"));
        assert_eq!(header_value(b, "OBJECT").as_deref(), Some("TIC 261136679"));
        assert_eq!(header_value(b, "TICID").as_deref(), Some("261136679"));
        assert_eq!(header_value(b, "RADIUS"), None);
        assert_eq!(header_value(b, "TESS"), None);
    }

    #[test]
    #[ignore = "needs network"]
    fn reads_a_header_from_the_bucket() {
        let key = find_light_curve(261136679, 1).unwrap().unwrap();
        let bytes = header_bytes(&key).unwrap();
        assert_eq!(bytes.len(), HEADER_BYTES);
        assert_eq!(header_value(&bytes, "TICID").as_deref(), Some("261136679"));
    }

    #[test]
    #[ignore = "needs network"]
    fn finds_known_light_curve() {
        let key = find_light_curve(261136679, 1).unwrap().unwrap();
        assert!(key.ends_with("0000000261136679-0120-s_lc.fits"), "{key}");
    }
}
