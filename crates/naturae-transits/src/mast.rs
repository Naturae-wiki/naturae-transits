//! File lookup and download from the public bucket.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use transit_core::fits;

const BUCKET: &str = "https://stpubdata.s3.amazonaws.com/";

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

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into()
}

/// Keys of the 2-minute light-curve products in a bucket listing.
fn light_curve_keys(listing: &str) -> Result<Vec<String>> {
    if listing.contains("<IsTruncated>true</IsTruncated>") {
        bail!("bucket listing is truncated");
    }
    let mut keys = Vec::new();
    let mut rest = listing;
    while let Some(start) = rest.find("<Key>") {
        let after = &rest[start + "<Key>".len()..];
        let Some(end) = after.find("</Key>") else {
            break;
        };
        let key = &after[..end];
        if key.ends_with("-s_lc.fits") && !key.contains("fast-lc") {
            keys.push(key.to_string());
        }
        rest = &after[end + "</Key>".len()..];
    }
    Ok(keys)
}

/// Key of the 2-minute light curve of a star in a sector, if there is one.
pub fn find_light_curve(tic: u64, sector: u16) -> Result<Option<String>> {
    let prefix = sector_prefix(tic, sector);
    let url = format!("{BUCKET}?list-type=2&prefix={prefix}");
    let listing = agent()
        .get(&url)
        .call()
        .map_err(|e| anyhow!("listing {url}: {e}"))?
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
    let bytes = agent()
        .get(&url)
        .call()
        .map_err(|e| anyhow!("downloading {key}: {e}"))?
        .body_mut()
        .with_config()
        .limit(1 << 30)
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
    #[ignore = "needs network"]
    fn finds_known_light_curve() {
        let key = find_light_curve(261136679, 1).unwrap().unwrap();
        assert!(key.ends_with("0000000261136679-0120-s_lc.fits"), "{key}");
    }
}
