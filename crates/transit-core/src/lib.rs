//! Deterministic transit search engine for TESS light curves.

pub mod analyze;
pub mod anywhere;
pub mod bls;
pub mod dips;
pub mod edges;
pub mod events;
pub mod fits;
pub mod joint;
pub mod noise;
pub mod phase_locked;
pub mod prepare;
pub mod synth;
pub mod types;
pub mod variable;
pub mod vet;

pub use types::*;

/// Identifies the algorithm version in every report.
pub const ALGORITHM: &str = "transit-core 0.5.0";
