//! The part of the engine's report that the protocol reads.

use serde::Deserialize;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

use crate::ProtocolError;

/// Lowercase hex SHA-256 of `bytes`. The digest of a result is
/// `sha256_hex(report.as_bytes())`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        for nibble in [b >> 4, b & 15] {
            out.extend(char::from_digit(u32::from(nibble), 16));
        }
    }
    out
}

/// The envelope of a report. Every other field is ignored, so the engine
/// may change them without touching the protocol. A field repeated in the
/// report is refused.
#[derive(Debug, Deserialize)]
pub struct ReportEnvelope<'a> {
    pub algorithm: String,
    /// The report's parameters exactly as written.
    #[serde(borrow)]
    pub params: &'a RawValue,
    pub tic: u64,
    pub sectors: Vec<EnvelopeSector>,
    pub periodic: Vec<SignalRef>,
    pub dips: Vec<SignalRef>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct EnvelopeSector {
    pub sector: u16,
    /// SHA-256 of the sector's file.
    pub sha256: String,
    pub status: String,
}

/// One periodic signal or dip, by its sector.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SignalRef {
    pub sector: u16,
}

impl ReportEnvelope<'_> {
    /// Periodic signals plus dips; variables are not signals.
    pub fn signals(&self) -> usize {
        self.periodic.len() + self.dips.len()
    }
}

/// Reads the envelope of `report`.
pub fn parse_envelope(report: &str) -> Result<ReportEnvelope<'_>, ProtocolError> {
    serde_json::from_str(report).map_err(|_| ProtocolError::Invalid("not a report"))
}
