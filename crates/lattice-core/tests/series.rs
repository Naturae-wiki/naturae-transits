//! The series formulas in big integers, on synthetic tables: realistic `sc` magnitudes up
//! to `n = 22` (row totals from A001931, a smooth spread in `t`), and extreme tables whose
//! sums are far beyond 128 bits. Each value is compared with an independent evaluation
//! modulo several primes (binomials from Pascal's triangle mod p, no big integers).

mod common;

use common::fixture;
use lattice_core::Lattice;
use lattice_core::bigint::BigInt;
use lattice_core::series::{
    identity7_sum, mean_cluster_coefficient, mean_cluster_coefficient_with_count, moment,
    next_count,
};

const PRIMES: [u32; 5] = [
    4_294_967_291,
    4_294_967_279,
    2_147_483_647,
    1_000_000_007,
    999_999_937,
];

fn residue(x: &BigInt, p: u32) -> u64 {
    let (_, r) = x.div_rem_small(p).unwrap();
    let r = u64::from(r);
    if x.is_negative() && r != 0 {
        u64::from(p) - r
    } else {
        r
    }
}

/// `Σ_{m=lo..=hi} w(m) (−1)^{top−m} Σ_t g(m,t) C(t, top−m)  mod p`, independently.
#[allow(clippy::needless_range_loop)]
fn alternating_mod(
    g: &[Vec<u128>],
    lo: usize,
    hi: usize,
    top: usize,
    w: impl Fn(usize) -> u64,
    p: u32,
) -> u64 {
    let p = u64::from(p);
    let width = g.iter().map(Vec::len).max().unwrap_or(0) + 1;
    let mut pascal = vec![vec![0u64; width + 1]; width + 1];
    for n in 0..=width {
        pascal[n][0] = 1;
        for k in 1..=n {
            pascal[n][k] = (pascal[n - 1][k - 1] + pascal[n - 1][k]) % p;
        }
    }
    let mut s = 0u64;
    for m in lo..=hi {
        let j = top - m;
        let mut mom = 0u64;
        for (t, &x) in g[m].iter().enumerate() {
            let c = if j <= t { pascal[t][j] } else { 0 };
            mom = (mom + (x % u128::from(p)) as u64 * c) % p;
        }
        let term = mom * (w(m) % p) % p;
        s = if (top - m) % 2 == 1 {
            (s + p - term) % p
        } else {
            (s + term) % p
        };
    }
    s
}

/// splitmix64.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Rows 1..=22 for `sc` with the true totals A(n) spread smoothly (binomial weights) over
/// `t = 3n..=4n+2` (`t = 6` for n = 1).
fn realistic_sc() -> Vec<Vec<u128>> {
    let a = fixture("a001931_sc_fixed_polycubes.txt");
    let mut g = vec![Vec::new()];
    for (n, v) in a.iter().take(22) {
        let n = *n as usize;
        let total: u128 = v.parse().unwrap();
        let hi = Lattice::Sc.max_perimeter(n as u32) as usize;
        let lo = (3 * n).min(hi);
        let width = hi - lo;
        let weights: Vec<u128> = (0..=width)
            .map(|i| lattice_core::series::binomial(width as u128, i as u128).unwrap())
            .collect();
        let wsum: u128 = weights.iter().sum();
        let mut row = vec![0u128; hi + 1];
        let mut placed = 0u128;
        for (i, w) in weights.iter().enumerate() {
            let x = total / wsum * w + (total % wsum) * w / wsum;
            row[lo + i] = x;
            placed += x;
        }
        row[lo + width / 2] += total - placed;
        g.push(row);
    }
    g
}

/// Rows 1..=24 for `hc4`-sized rows (t up to 146) with cells near 2^100: what a sum of
/// many reports could hold in the worst case the format allows.
fn extreme() -> Vec<Vec<u128>> {
    let mut g = vec![Vec::new()];
    let mut seed = 1u64;
    for n in 1..=24u32 {
        let hi = Lattice::Hc4.max_perimeter(n) as usize;
        let row = (0..=hi)
            .map(|_| {
                seed = mix(seed);
                (u128::from(seed) << 36) | u128::from(mix(seed) >> 28)
            })
            .collect();
        g.push(row);
    }
    g
}

fn check_all(g: &[Vec<u128>], n_hi: usize) -> BigInt {
    let mut largest = BigInt::zero();
    for n in 1..n_hi {
        let s = identity7_sum(g, n).unwrap();
        let b = mean_cluster_coefficient(g, n).unwrap();
        let a = BigInt::from(g[n + 1].iter().sum::<u128>());
        let b2 = mean_cluster_coefficient_with_count(g, n, &a).unwrap();
        for &p in &PRIMES {
            assert_eq!(
                residue(&s, p),
                alternating_mod(g, 1, n, n + 1, |m| m as u64, p) * (u64::from(p) - 1)
                    % u64::from(p),
                "(7) n = {n} mod {p}"
            );
            assert_eq!(
                residue(&b, p),
                alternating_mod(g, 1, n + 1, n + 1, |m| (m * m) as u64, p),
                "b({n}) mod {p}"
            );
            let tail = alternating_mod(g, 1, n, n + 1, |m| (m * m) as u64, p);
            let pm = u64::from(p);
            let head = ((n + 1) * (n + 1)) as u64 % pm * residue(&a, p) % pm;
            assert_eq!(
                residue(&b2, p),
                (head + tail) % pm,
                "b({n}) second form mod {p}"
            );
        }
        // The two forms of (20) agree whenever A(n+1) is the row total.
        assert_eq!(b, b2, "b({n}) both forms");
        // The terms before cancellation: what an i128 accumulator would have held.
        let mut terms = Vec::new();
        for m in 1..=n + 1 {
            terms.push(
                moment(g, m, (n + 1 - m) as u128)
                    .unwrap()
                    .mul(&BigInt::from((m * m) as u64)),
            );
        }
        for x in terms.iter().chain([&s, &b]) {
            let m = if x.is_negative() { x.neg() } else { x.clone() };
            if m > largest {
                largest = m;
            }
        }
    }
    largest
}

#[test]
fn realistic_sc_magnitudes_to_22() {
    let g = realistic_sc();
    let largest = check_all(&g, 22);
    // These sums stay far inside i128 (about 10^2x): the verifier's old i128 path would not
    // have overflowed at these sizes either; the big integers are insurance for arbitrary
    // tables.
    eprintln!(
        "realistic sc to n = 22: largest |term or sum| = {largest} ({} digits)",
        largest.to_string().len()
    );
    assert!(largest < BigInt::from_i128(i128::MAX));
}

#[test]
fn extreme_tables_beyond_128_bits() {
    let g = extreme();
    let largest = check_all(&g, 24);
    eprintln!(
        "extreme tables: largest |term or sum| has {} digits",
        largest.to_string().len()
    );
    assert!(
        largest > BigInt::from_u128(u128::MAX),
        "the test must leave 128 bits"
    );
    // next_count refuses a non-multiple, never returns a wrong number.
    let s = identity7_sum(&g, 10).unwrap();
    match next_count(&g, 10) {
        Ok(q) => assert_eq!(q.mul(&BigInt::from(11u64)), s),
        Err(e) => assert!(format!("{e}").contains("identity (7)")),
    }
}
