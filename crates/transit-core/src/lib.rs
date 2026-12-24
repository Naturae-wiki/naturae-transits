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

/// The engine string of a report made with `joint_consecutive` on
/// (design note `docs/superpowers/specs/2026-12-22-engine-0.6-consecutive-sectors-design.md`).
/// Not cleared for any campaign: releases and campaigns use [`ALGORITHM`].
pub const ALGORITHM_JOINT: &str = "transit-core 0.6.0";
