//! Exact comparison with published numbers (fixtures in `tests/data`, each with its
//! source URL and fetch date). Every comparison is exact; a mismatch fails the test.
//!
//! The default run covers small sizes. The long validations are `#[ignore]`d:
//!
//! ```text
//! LATTICE_N_SC=15 cargo test --release -p lattice-core --test reference -- --ignored --nocapture
//! ```
//!
//! (`LATTICE_N_SC`, `LATTICE_N_SQ`, `LATTICE_N_HC4` set the largest size; defaults
//! 14, 20 and 10.)

mod common;

use std::time::Instant;

use common::{a338210_rows, at, fixture, trim};
use lattice_core::bigint::BigInt;
use lattice_core::series::{
    mean_cluster_coefficient, mean_cluster_coefficient_with_count, next_count,
};
use lattice_core::{Lattice, enumerate};

/// The checks for one lattice, up to `n`. Returns the number of comparisons made.
fn validate(lattice: Lattice, n: u32) -> usize {
    let (counts_file, series_file) = match lattice {
        Lattice::Sq => (
            "a001168_sq_fixed_polyominoes.txt",
            Some("a003203_sq_mean_cluster_size_series.txt"),
        ),
        Lattice::Sc => (
            "a001931_sc_fixed_polycubes.txt",
            Some("a003211_sc_mean_cluster_size_series.txt"),
        ),
        Lattice::Hc4 => ("a151830_hc4_fixed_polytesseracts.txt", None),
    };
    let counts = fixture(counts_file);
    let t0 = Instant::now();
    let table = enumerate(lattice, n).unwrap();
    let secs = t0.elapsed().as_millis();
    let g = table.to_u128_rows();
    let mut checks = 0;

    // V1 / V4: Σ_t g(n, t) against OEIS.
    for k in 1..=n {
        let want = at(&counts, u64::from(k)).expect("reference has this size");
        assert_eq!(
            table.total(k).unwrap().to_string(),
            want,
            "{lattice:?} A({k})"
        );
        checks += 1;
    }
    // V5: identity (7) rebuilds A(k+1) from the polynomials up to k.
    for k in 1..n {
        assert_eq!(
            next_count(&g, k as usize).unwrap(),
            BigInt::from(table.total(k + 1).unwrap()),
            "{lattice:?} identity (7) for A({})",
            k + 1
        );
        checks += 1;
    }
    let a_next = next_count(&g, n as usize).unwrap();
    if let Some(want) = at(&counts, u64::from(n) + 1) {
        assert_eq!(a_next.to_string(), want, "{lattice:?} A({}) via (7)", n + 1);
        checks += 1;
    }

    // V2: mean cluster size coefficients b(r), r = 0..n: first form for r ≤ n − 1,
    // second form with A(n+1) from identity (7) for r = n. Both forms must agree where
    // both apply.
    let mut b = Vec::new();
    for r in 0..n as usize {
        let x = mean_cluster_coefficient(&g, r).unwrap();
        if r >= 1 {
            let a = u128::from(table.total(r as u32 + 1).unwrap());
            assert_eq!(
                mean_cluster_coefficient_with_count(&g, r, &BigInt::from(a)).unwrap(),
                x
            );
        }
        b.push(x);
    }
    b.push(mean_cluster_coefficient_with_count(&g, n as usize, &a_next).unwrap());
    if let Some(file) = series_file {
        let series = fixture(file);
        for (r, x) in b.iter().enumerate() {
            if let Some(want) = at(&series, r as u64) {
                assert_eq!(x.to_string(), want, "{lattice:?} b({r}) vs {file}");
                checks += 1;
            }
        }
    }
    let lm_file = match lattice {
        Lattice::Sq => None,
        Lattice::Sc => Some("luther_mertens_table5_b3.txt"),
        Lattice::Hc4 => Some("luther_mertens_table5_b4.txt"),
    };
    if let Some(file) = lm_file {
        let lm = fixture(file);
        for (r, x) in b.iter().enumerate() {
            if let Some(want) = at(&lm, r as u64) {
                assert_eq!(
                    x.to_string(),
                    want,
                    "{lattice:?} b({r}) vs Luther–Mertens Table 5"
                );
                checks += 1;
            }
        }
    }

    // V3 (square lattice only: no 3D polynomials could be fetched): g(n, t) row by row.
    if lattice == Lattice::Sq {
        let rows = a338210_rows();
        for k in 1..=n.min(rows.len() as u32 - 1) {
            let mine = trim(&[table.row(k).to_vec()]);
            let theirs = trim(&[rows[k as usize].clone()]);
            assert_eq!(mine, theirs, "sq perimeter polynomial n = {k} vs A338210");
            checks += 1;
        }
    }
    eprintln!(
        "{lattice:?} n ≤ {n}: {checks} exact comparisons passed, enumeration {secs} ms, b = {b:?}"
    );
    checks
}

#[test]
fn square_lattice_small() {
    assert!(validate(Lattice::Sq, 14) > 40);
}

#[test]
fn simple_cubic_small() {
    assert!(validate(Lattice::Sc, 10) > 30);
}

#[test]
fn hypercubic4_small() {
    assert!(validate(Lattice::Hc4, 7) > 10);
}

fn env_n(var: &str, default: u32) -> u32 {
    std::env::var(var)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

#[test]
#[ignore = "long: LATTICE_N_SC (default 14)"]
fn simple_cubic_long() {
    validate(Lattice::Sc, env_n("LATTICE_N_SC", 14));
}

#[test]
#[ignore = "long: LATTICE_N_SQ (default 20)"]
fn square_lattice_long() {
    validate(Lattice::Sq, env_n("LATTICE_N_SQ", 20));
}

#[test]
#[ignore = "long: LATTICE_N_HC4 (default 10)"]
fn hypercubic4_long() {
    validate(Lattice::Hc4, env_n("LATTICE_N_HC4", 10));
}
