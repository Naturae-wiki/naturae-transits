//! The checks a server (and the client, before sending) applies to a
//! result.

use crate::task::printable_ascii_64;
use crate::{
    FILE_BYTES_CEILING, MAX_REPORT_BYTES, MAX_SIGNALS_PER_SECTOR, ReportEnvelope, ResultSubmission,
    parse_envelope, sha256_hex, valid_light_curve_key,
};

/// What the assignment asked for.
#[derive(Debug, Clone, Copy)]
pub struct TaskSpec<'a> {
    pub tic: u64,
    /// Strictly ascending.
    pub sectors: &'a [u16],
    pub engine: &'a str,
    /// The campaign's canonical parameters, compared byte for byte.
    pub params: &'a str,
}

/// Why a result is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The report is longer than [`MAX_REPORT_BYTES`].
    TooLarge,
    /// `report_sha256` is not the lowercase hex SHA-256 of the report.
    DigestMismatch,
    /// The report is not one JSON object with the envelope's fields, nested
    /// at most 128 deep, without whitespace before or after it.
    BadReport,
    /// `client.client` or `client.platform` is not 1 to 64 printable ASCII
    /// characters.
    BadClient,
    WrongEngine,
    WrongParams,
    WrongStar,
    /// The report analysed no sector: a task with every sector missing is
    /// given back, never answered.
    NoSectors,
    WrongSectors,
    /// More than [`MAX_SIGNALS_PER_SECTOR`] signals per analysed sector.
    TooManySignals,
    /// A periodic signal or dip names a sector the report did not analyse.
    StraySignal,
    /// The file list does not match the report, or a digest is not 64
    /// lowercase hex digits, or a size is outside `1..=FILE_BYTES_CEILING`.
    WrongFiles,
    BadTiming,
}

impl Refusal {
    /// The `reason` sent with a 422 `invalid_result`.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::TooLarge => "too_large",
            Refusal::DigestMismatch => "digest_mismatch",
            Refusal::BadReport => "bad_report",
            Refusal::BadClient => "bad_client",
            Refusal::WrongEngine => "wrong_engine",
            Refusal::WrongParams => "wrong_params",
            Refusal::WrongStar => "wrong_star",
            Refusal::NoSectors => "no_sectors",
            Refusal::WrongSectors => "wrong_sectors",
            Refusal::TooManySignals => "too_many_signals",
            Refusal::StraySignal => "stray_signal",
            Refusal::WrongFiles => "wrong_files",
            Refusal::BadTiming => "bad_timing",
        }
    }
}

fn strictly_ascending(v: &[u16]) -> bool {
    v.iter().zip(v.iter().skip(1)).all(|(a, b)| a < b)
}

fn lower_hex_64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The whole report is JSON within serde_json's nesting limit (128), and
/// nothing surrounds it. The envelope alone would skip the fields it ignores
/// without that limit.
fn well_formed(report: &str) -> bool {
    let padded = |b: Option<&u8>| b.is_some_and(u8::is_ascii_whitespace);
    !padded(report.as_bytes().first())
        && !padded(report.as_bytes().last())
        && serde_json::from_str::<serde_json::Value>(report).is_ok()
}

/// Checks `sub` against `spec`; the first failure wins, in the order of
/// the [`Refusal`] variants. On success, the report's envelope.
///
/// The signal cap: the engine reports at most one periodic signal and
/// `max_single_dips` dips (5 with its default parameters) per sector, so
/// [`MAX_SIGNALS_PER_SECTOR`] (16) leaves a wide margin.
pub fn check_submission<'r>(
    spec: &TaskSpec<'_>,
    sub: &'r ResultSubmission,
) -> Result<ReportEnvelope<'r>, Refusal> {
    if sub.report.len() > MAX_REPORT_BYTES {
        return Err(Refusal::TooLarge);
    }
    if !lower_hex_64(&sub.report_sha256) || sub.report_sha256 != sha256_hex(sub.report.as_bytes()) {
        return Err(Refusal::DigestMismatch);
    }
    if !well_formed(&sub.report) {
        return Err(Refusal::BadReport);
    }
    let env = parse_envelope(&sub.report).map_err(|_| Refusal::BadReport)?;
    if !printable_ascii_64(&sub.client.client) || !printable_ascii_64(&sub.client.platform) {
        return Err(Refusal::BadClient);
    }
    if env.algorithm != spec.engine || sub.client.engine != spec.engine {
        return Err(Refusal::WrongEngine);
    }
    if env.params.get() != spec.params {
        return Err(Refusal::WrongParams);
    }
    if env.tic != spec.tic {
        return Err(Refusal::WrongStar);
    }
    if env.sectors.is_empty() {
        return Err(Refusal::NoSectors);
    }

    let analysed: Vec<u16> = env.sectors.iter().map(|s| s.sector).collect();
    if !strictly_ascending(&analysed) || !strictly_ascending(&sub.missing_sectors) {
        return Err(Refusal::WrongSectors);
    }
    // Disjoint, and together exactly the task's sectors. `spec.sectors` is
    // strictly ascending, so an overlap (a repeated value) cannot match.
    let mut union = analysed.clone();
    union.extend_from_slice(&sub.missing_sectors);
    union.sort_unstable();
    if union != spec.sectors {
        return Err(Refusal::WrongSectors);
    }

    if env.signals() > MAX_SIGNALS_PER_SECTOR.saturating_mul(analysed.len()) {
        return Err(Refusal::TooManySignals);
    }
    let stray = env
        .periodic
        .iter()
        .chain(&env.dips)
        .any(|s| analysed.binary_search(&s.sector).is_err());
    if stray {
        return Err(Refusal::StraySignal);
    }

    if sub.files.len() != env.sectors.len() {
        return Err(Refusal::WrongFiles);
    }
    for (file, sector) in sub.files.iter().zip(&env.sectors) {
        if file.sector != sector.sector
            || file.sha256 != sector.sha256
            || !lower_hex_64(&file.sha256)
            || !(1..=FILE_BYTES_CEILING).contains(&file.bytes)
            || !valid_light_curve_key(&file.key, spec.tic, file.sector)
        {
            return Err(Refusal::WrongFiles);
        }
    }

    if !sub.wall_seconds.is_finite() || !(0.0..=2_592_000.0).contains(&sub.wall_seconds) {
        return Err(Refusal::BadTiming);
    }
    Ok(env)
}
