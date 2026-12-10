//! Rules for tasks and campaigns, and the bucket key layout.

use std::collections::HashSet;

use crate::{
    CampaignFile, CampaignTask, MAX_CAMPAIGN_TASKS, MAX_PARAMS_BYTES, MAX_SECTOR, MAX_SECTORS,
    MAX_TIC, ProtocolError, Task,
};

/// Largest TIC the bucket layout (16 digits) can hold.
const MAX_LAYOUT_TIC: u64 = 9_999_999_999_999_999;

/// Bucket prefix holding the files of one star in one sector, or `None`
/// if `tic` has more than 16 digits and the layout cannot hold it.
pub fn sector_prefix(tic: u64, sector: u16) -> Option<String> {
    if tic > MAX_LAYOUT_TIC {
        return None;
    }
    let group = |shift: u32| tic / 10u64.pow(shift) % 10_000;
    Some(format!(
        "tess/public/tid/s{sector:04}/{:04}/{:04}/{:04}/{:04}/",
        group(12),
        group(8),
        group(4),
        group(0)
    ))
}

/// Whether `key` is the 2-minute light curve of `tic` in `sector`: the
/// star-sector prefix followed by exactly
/// `tess<13 digits>-s<sector:04>-<tic:016>-<4 digits>-s_lc.fits`.
/// No other character is allowed anywhere, so no `/`, `..`, `%` or `?`.
pub fn valid_light_curve_key(key: &str, tic: u64, sector: u16) -> bool {
    if !(1..=MAX_TIC).contains(&tic) || !(1..=MAX_SECTOR).contains(&sector) {
        return false;
    }
    let Some(prefix) = sector_prefix(tic, sector) else {
        return false;
    };
    let Some(name) = key.strip_prefix(&prefix) else {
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

fn invalid<T>(why: &'static str) -> Result<T, ProtocolError> {
    Err(ProtocolError::Invalid(why))
}

/// `^[a-z0-9][a-z0-9-]{0,63}$`.
fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let first_ok = bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    first_ok
        && name.len() <= 64
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn check_name(name: &str) -> Result<(), ProtocolError> {
    if valid_name(name) {
        Ok(())
    } else {
        invalid("name must match ^[a-z0-9][a-z0-9-]{0,63}$")
    }
}

/// 1 to 64 printable ASCII characters: the rule of the engine string, and of
/// the program and platform strings of a result.
pub(crate) fn printable_ascii_64(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| (0x20..=0x7e).contains(&b))
}

fn check_engine(engine: &str) -> Result<(), ProtocolError> {
    if printable_ascii_64(engine) {
        Ok(())
    } else {
        invalid("engine must be 1 to 64 printable ASCII characters")
    }
}

fn check_params(params: &str) -> Result<(), ProtocolError> {
    if params.len() > MAX_PARAMS_BYTES {
        return invalid("params too long");
    }
    match serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(params) {
        Ok(_) => Ok(()),
        Err(_) => invalid("params must be a JSON object"),
    }
}

fn strictly_ascending(v: &[u16]) -> bool {
    v.iter().zip(v.iter().skip(1)).all(|(a, b)| a < b)
}

fn check_star(tic: u64, sectors: &[u16]) -> Result<(), ProtocolError> {
    if !(1..=MAX_TIC).contains(&tic) {
        return invalid("tic out of range");
    }
    if sectors.is_empty() || sectors.len() > MAX_SECTORS {
        return invalid("a task needs 1 to 120 sectors");
    }
    if !sectors.iter().all(|s| (1..=MAX_SECTOR).contains(s)) {
        return invalid("sector out of range");
    }
    if !strictly_ascending(sectors) {
        return invalid("sectors must be strictly ascending");
    }
    Ok(())
}

impl Task {
    /// Checks every field a client acts on.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        check_star(self.tic, &self.sectors)?;
        check_name(&self.campaign)?;
        check_engine(&self.engine)?;
        check_params(&self.params)
    }
}

impl CampaignFile {
    /// Checks the campaign and each of its tasks.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        check_name(&self.name)?;
        let title_len = self.title.chars().count();
        if !(1..=120).contains(&title_len) || crate::label::has_hidden(&self.title) {
            return invalid(
                "title must be 1 to 120 characters without control, invisible or \
                 bidirectional characters and at most 3 combining marks in a row",
            );
        }
        check_engine(&self.engine)?;
        check_params(&self.params)?;
        if !(1..=3).contains(&self.copies) {
            return invalid("copies must be 1 to 3");
        }
        if self.verify_permille > 1000 {
            return invalid("verify_permille must be at most 1000");
        }
        if !(1..=336).contains(&self.deadline_hours) {
            return invalid("deadline_hours must be 1 to 336");
        }
        if self.tasks.is_empty() || self.tasks.len() > MAX_CAMPAIGN_TASKS {
            return invalid("a campaign needs 1 to 100000 tasks");
        }
        let mut seen = HashSet::with_capacity(self.tasks.len());
        for CampaignTask { tic, sectors, .. } in &self.tasks {
            check_star(*tic, sectors)?;
            if !seen.insert(*tic) {
                return invalid("a TIC is listed twice");
            }
        }
        Ok(())
    }
}
