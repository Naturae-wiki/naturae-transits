//! Exact enumeration of fixed lattice animals by size `n` and site perimeter `t`.
//!
//! The engine is Redelmeier's algorithm on the hypercubic lattices Z^2 (`sq`), Z^3 (`sc`,
//! the target of the project) and Z^4 (`hc4`, validation only). It counts `g(n, t)`, the
//! number of fixed animals (polyominoes, polycubes, ...) with `n` cells and `t` empty
//! neighbour sites, with integer arithmetic only.
//!
//! Rules (shared with `transit-core`): no `unsafe`, no I/O, no threads, no floating point,
//! no panicking `unwrap`/`expect`, checked `u64` arithmetic for every counter (an overflow
//! is an [`Error::Overflow`], never a wrapped number), and a visit order fixed by the
//! algorithm alone.
//!
//! Modules:
//! - [`engine`]: the enumerator (full runs, split runs over a range of prefixes);
//! - [`task`]: the volunteer task and its canonical JSON result with SHA-256 digest;
//! - [`series`]: the identities used to validate tables (Luther–Mertens (7) and (20));
//! - [`plan`]: the deterministic task planner (prefix ranges of equal estimated work);
//! - [`campaign`]: the verifier's coverage check and sum over reports;
//! - [`bigint`]: the verifier's arbitrary-precision integers.

#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::float_arithmetic,
    clippy::float_cmp
)]
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

pub mod bigint;
pub mod campaign;
pub mod engine;
pub mod lattice;
pub mod plan;
pub mod series;
pub mod task;

pub use engine::{
    PrefixTotal, RangeRun, Table, count_animals, enumerate, prefix_cells, prefix_count, run_range,
};
pub use lattice::Lattice;
pub use task::{Input, Params, Report, Row, Status, Task, run_task};

/// Identifies the engine version in every task and report.
pub const ALGORITHM: &str = "lattice-core 0.1.0";

/// Largest animal size the engine accepts (the proposal's limit `n_max ≤ 24`).
pub const MAX_N: u32 = 24;

/// Every failure the engine can report. None of them is ever turned into a number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A counter would exceed its integer type. The run is void.
    Overflow,
    /// The parameters are outside the engine's limits; the text says which.
    InvalidParams(String),
    /// The requested prefix range ends after the last prefix of that size.
    RangeBeyondPrefixes {
        /// Number of prefixes that exist at the split size.
        available: u64,
    },
    /// A JSON text could not be parsed, or is not in canonical form.
    Json(String),
    /// A report failed an internal consistency check; the text says which.
    Inconsistent(String),
    /// A bound the code relies on did not hold (a bug, reported instead of a panic).
    Internal(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Overflow => write!(f, "integer overflow in a counter"),
            Error::InvalidParams(s) => write!(f, "invalid parameters: {s}"),
            Error::RangeBeyondPrefixes { available } => {
                write!(
                    f,
                    "prefix range ends after the last prefix ({available} exist)"
                )
            }
            Error::Json(s) => write!(f, "json: {s}"),
            Error::Inconsistent(s) => write!(f, "inconsistent report: {s}"),
            Error::Internal(s) => write!(f, "internal bound violated: {s}"),
        }
    }
}

impl std::error::Error for Error {}
