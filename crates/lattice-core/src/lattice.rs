//! The lattices the engine knows: a closed list.

use serde::{Deserialize, Serialize};

/// A hypercubic lattice Z^d with nearest-neighbour adjacency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Lattice {
    /// Square lattice Z^2 (fixed polyominoes), for validation.
    #[serde(rename = "sq")]
    Sq,
    /// Simple cubic lattice Z^3 (fixed polycubes), the project's target.
    #[serde(rename = "sc")]
    Sc,
    /// Hypercubic lattice Z^4, for validation.
    #[serde(rename = "hc4")]
    Hc4,
}

impl Lattice {
    /// Dimension `d`.
    pub fn dim(self) -> u32 {
        match self {
            Lattice::Sq => 2,
            Lattice::Sc => 3,
            Lattice::Hc4 => 4,
        }
    }

    /// The short name used in tasks and reports.
    pub fn name(self) -> &'static str {
        match self {
            Lattice::Sq => "sq",
            Lattice::Sc => "sc",
            Lattice::Hc4 => "hc4",
        }
    }

    /// Parses a short name (`sq`, `sc`, `hc4`).
    pub fn from_name(s: &str) -> Option<Lattice> {
        match s {
            "sq" => Some(Lattice::Sq),
            "sc" => Some(Lattice::Sc),
            "hc4" => Some(Lattice::Hc4),
            _ => None,
        }
    }

    /// Largest site perimeter of an animal of `n` cells: `(2d − 2)·n + 2`.
    ///
    /// Proof: the cells of a connected animal share at least `n − 1` faces, so at most
    /// `2d·n − 2(n − 1)` face slots point outside the animal, and the perimeter (a set of
    /// sites reached through those slots) cannot be larger.
    pub fn max_perimeter(self, n: u32) -> u32 {
        (2 * self.dim() - 2) * n + 2
    }
}
