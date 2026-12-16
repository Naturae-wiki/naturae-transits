//! Wire types and result checks of the Naturae volunteer-computing
//! protocol.
//!
//! This crate is shared by the command-line client and the site (which
//! vendors a copy, see `tools/sync-protocol.sh`). It does no I/O, is not
//! async and does not depend on the engine: a result carries the engine's
//! canonical report as an opaque string, its SHA-256, and the few fields of
//! the report that the protocol reads through [`ReportEnvelope`].

#![forbid(unsafe_code)]

mod check;
mod label;
mod report;
mod task;
mod wire;

pub use check::{Refusal, TaskSpec, check_submission};
pub use label::{clean_label, visible_text};
pub use report::{EnvelopeSector, ReportEnvelope, SignalRef, parse_envelope, sha256_hex};
pub use task::{sector_prefix, valid_light_curve_key};
pub use wire::*;

/// The protocol version this crate speaks.
pub const PROTOCOL_VERSION: u32 = 1;
/// The oldest protocol version a server still answers.
pub const MIN_PROTOCOL: u32 = 1;
/// Request header that carries the protocol version.
pub const PROTOCOL_HEADER: &str = "Naturae-Compute-Protocol";
/// Prefix of every compute token.
pub const TOKEN_PREFIX: &str = "nct_";
/// The public TESS bucket; the only host a client downloads from.
pub const BUCKET: &str = "https://stpubdata.s3.amazonaws.com/";
/// Largest TIC identifier a task may name.
pub const MAX_TIC: u64 = 9_999_999_999;
/// Largest sector number a task may name.
pub const MAX_SECTOR: u16 = 999;
/// Most sectors in one task.
pub const MAX_SECTORS: usize = 120;
/// Longest report a result may carry, in bytes.
pub const MAX_REPORT_BYTES: usize = 1 << 20;
/// Longest computer name, in characters.
pub const MAX_LABEL_CHARS: usize = 60;
/// Most tasks in one campaign file.
pub const MAX_CAMPAIGN_TASKS: usize = 100_000;
/// Largest light-curve file a result may name, in bytes.
pub const FILE_BYTES_CEILING: u64 = 256 << 20;
/// Most signals (periodic plus dips) a report may hold per analysed sector.
pub const MAX_SIGNALS_PER_SECTOR: usize = 16;
/// Longest parameter string, in bytes.
pub const MAX_PARAMS_BYTES: usize = 16 * 1024;

/// Whether this build understands protocol `version`
/// (`MIN_PROTOCOL..=PROTOCOL_VERSION`).
pub fn protocol_supported(version: u32) -> bool {
    (MIN_PROTOCOL..=PROTOCOL_VERSION).contains(&version)
}

/// A message or a task refused by a rule of this crate.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ProtocolError {
    /// The text says which rule failed.
    #[error("{0}")]
    Invalid(&'static str),
}
