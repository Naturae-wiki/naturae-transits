//! File lookup and download from the public bucket.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};
use transit_core::fits;

// The bucket address and the key rules below are local copies of those in
// the `transit-protocol` crate; replace them with its re-exports once that
// crate is merged.

/// The public TESS bucket.
pub const BUCKET: &str = "https://stpubdata.s3.amazonaws.com/";

/// Bucket prefix holding the files of one star in one sector.
pub fn sector_prefix(tic: u64, sector: u16) -> String {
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

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Settings shared by every agent: no redirects, fixed timeouts, and every
/// status returned as a response so that callers check it explicitly (with
/// no redirects a 3xx is a normal response, never followed).
fn agent_config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(300)))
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

/// GET `url` and refuse any status not in `ok`.
pub fn get(
    agent: &ureq::Agent,
    url: &str,
    headers: &[(&str, &str)],
    ok: &[u16],
) -> Result<ureq::http::Response<ureq::Body>> {
    let mut request = agent.get(url);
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

/// Keys of the 2-minute light-curve products in a bucket listing.
fn light_curve_keys(listing: &str) -> Result<Vec<String>> {
    if listing.contains("<IsTruncated>true</IsTruncated>") {
        bail!("bucket listing is truncated");
    }
    Ok(page_light_curve_keys(listing))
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
    let listing = get(public_agent(), &url, &[], &[200])
        .with_context(|| format!("listing {url}"))?
        .body_mut()
        .read_to_string()
        .with_context(|| format!("reading listing {url}"))?;
    if !listing.contains("<ListBucketResult") {
        bail!("listing {url}: not a bucket listing");
    }
    Ok((
        page_light_curve_keys(&listing),
        next_continuation_token(&listing),
    ))
}

/// Bytes read for a primary header: ten FITS blocks.
const HEADER_BYTES: usize = 28_800;

/// The first [`HEADER_BYTES`] of `key` (an HTTP range request).
pub fn header_bytes(key: &str) -> Result<Vec<u8>> {
    let url = format!("{BUCKET}{key}");
    let range = format!("bytes=0-{}", HEADER_BYTES - 1);
    get(public_agent(), &url, &[("Range", &range)], &[200, 206])
        .with_context(|| format!("reading header of {key}"))?
        .body_mut()
        .with_config()
        .limit(HEADER_BYTES as u64 * 2)
        .read_to_vec()
        .with_context(|| format!("reading header of {key}"))
}

/// The first [`HEADER_BYTES`] of a local file (fewer if it is shorter).
pub fn local_header_bytes(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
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
const MAX_FILE_BYTES: u64 = 64 << 20;

/// Key of the 2-minute light curve of a star in a sector, if there is one.
pub fn find_light_curve(tic: u64, sector: u16) -> Result<Option<String>> {
    let prefix = sector_prefix(tic, sector);
    let url = format!("{BUCKET}?list-type=2&prefix={prefix}");
    let listing = get(public_agent(), &url, &[], &[200])
        .with_context(|| format!("listing {url}"))?
        .body_mut()
        .read_to_string()
        .with_context(|| format!("reading listing {url}"))?;
    let mut keys = light_curve_keys(&listing).with_context(|| format!("listing {url}"))?;
    keys.sort();
    Ok(keys.into_iter().next())
}

/// Downloads `key` into `dir`, unless a readable copy is already there.
pub fn download(key: &str, dir: &Path) -> Result<PathBuf> {
    let name = key.rsplit('/').next().unwrap_or(key);
    let path = dir.join(name);
    if let Ok(bytes) = std::fs::read(&path)
        && fits::read_sector(&bytes).is_ok()
    {
        return Ok(path);
    }
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let url = format!("{BUCKET}{key}");
    let bytes = get(public_agent(), &url, &[], &[200])
        .with_context(|| format!("downloading {key}"))?
        .body_mut()
        .with_config()
        .limit(MAX_FILE_BYTES)
        .read_to_vec()
        .with_context(|| format!("downloading {key}"))?;
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, &bytes).with_context(|| format!("writing {}", part.display()))?;
    if let Err(e) = fits::read_sector(&bytes) {
        let _ = std::fs::remove_file(&part);
        bail!("{key}: downloaded file is not a valid light curve: {e}");
    }
    std::fs::rename(&part, &path).with_context(|| format!("renaming to {}", path.display()))?;
    Ok(path)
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
            light_curve_keys(&listing).unwrap(),
            vec![format!(
                "{p}tess2018206045859-s0001-0000000261136679-0120-s_lc.fits"
            )]
        );
    }

    #[test]
    fn truncated_listing_is_an_error() {
        assert!(light_curve_keys("<IsTruncated>true</IsTruncated>").is_err());
    }

    #[test]
    fn empty_listing_has_no_keys() {
        let l = "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>";
        assert!(light_curve_keys(l).unwrap().is_empty());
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
    fn finds_known_light_curve() {
        let key = find_light_curve(261136679, 1).unwrap().unwrap();
        assert!(key.ends_with("0000000261136679-0120-s_lc.fits"), "{key}");
    }
}
