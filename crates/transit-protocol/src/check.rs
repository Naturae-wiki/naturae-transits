//! The checks a server (and the client, before sending) applies to a
//! result.

use crate::{
    MAX_REPORT_BYTES, ReportEnvelope, ResultSubmission, parse_envelope, sha256_hex,
    valid_light_curve_key,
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
    TooLarge,
    DigestMismatch,
    BadReport,
    WrongEngine,
    WrongParams,
    WrongStar,
    WrongSectors,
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
            Refusal::WrongEngine => "wrong_engine",
            Refusal::WrongParams => "wrong_params",
            Refusal::WrongStar => "wrong_star",
            Refusal::WrongSectors => "wrong_sectors",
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

/// Checks `sub` against `spec`; the first failure wins, in the order of
/// the [`Refusal`] variants. On success, the report's envelope.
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
    let env = parse_envelope(&sub.report).map_err(|_| Refusal::BadReport)?;
    if env.algorithm != spec.engine || sub.client.engine != spec.engine {
        return Err(Refusal::WrongEngine);
    }
    if env.params.get() != spec.params {
        return Err(Refusal::WrongParams);
    }
    if env.tic != spec.tic {
        return Err(Refusal::WrongStar);
    }

    let analysed: Vec<u16> = env.sectors.iter().map(|s| s.sector).collect();
    if !strictly_ascending(&analysed) || !strictly_ascending(&sub.missing_sectors) {
        return Err(Refusal::WrongSectors);
    }
    // Disjoint, and together exactly the task's sectors. `spec.sectors` is
    // strictly ascending, so an overlap (a repeated value) cannot match.
    let mut union = analysed;
    union.extend_from_slice(&sub.missing_sectors);
    union.sort_unstable();
    if union != spec.sectors {
        return Err(Refusal::WrongSectors);
    }

    if sub.files.len() != env.sectors.len() {
        return Err(Refusal::WrongFiles);
    }
    for (file, sector) in sub.files.iter().zip(&env.sectors) {
        if file.sector != sector.sector
            || file.sha256 != sector.sha256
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
