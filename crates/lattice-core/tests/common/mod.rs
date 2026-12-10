//! Shared test helpers: a brute-force enumerator independent of the engine, and the
//! reference-data loader.
#![allow(dead_code)]

use std::collections::BTreeSet;

/// `g[n][t]` for `n = 0..=n_max` by naive growth: every animal of size `n + 1` is an
/// animal of size `n` plus one neighbouring cell; animals are identified up to translation
/// by shifting every coordinate's minimum to 0 and sorting the cells. The perimeter is
/// recomputed from scratch as the set of empty neighbours.
#[allow(clippy::needless_range_loop)]
pub fn brute<const D: usize>(n_max: usize) -> Vec<Vec<u64>> {
    let dirs: Vec<[i32; D]> = (0..2 * D)
        .map(|i| {
            let mut d = [0; D];
            d[i % D] = if i < D { -1 } else { 1 };
            d
        })
        .collect();
    let normalize = |mut cells: Vec<[i32; D]>| {
        for k in 0..D {
            let m = cells.iter().map(|c| c[k]).min().unwrap();
            for c in cells.iter_mut() {
                c[k] -= m;
            }
        }
        cells.sort();
        cells
    };
    let mut out = vec![Vec::new(); n_max + 1];
    let mut level: BTreeSet<Vec<[i32; D]>> = BTreeSet::new();
    level.insert(vec![[0; D]]);
    for n in 1..=n_max {
        let mut row = vec![0u64; 2 * D * n + 1];
        for a in &level {
            let mut per = BTreeSet::new();
            for c in a {
                for d in &dirs {
                    let mut u = *c;
                    for k in 0..D {
                        u[k] += d[k];
                    }
                    if a.binary_search(&u).is_err() {
                        per.insert(u);
                    }
                }
            }
            row[per.len()] += 1;
        }
        out[n] = row;
        if n == n_max {
            break;
        }
        let mut next = BTreeSet::new();
        for a in &level {
            for c in a {
                for d in &dirs {
                    let mut u = *c;
                    for k in 0..D {
                        u[k] += d[k];
                    }
                    if a.binary_search(&u).is_err() {
                        let mut b = a.clone();
                        b.push(u);
                        next.insert(normalize(b));
                    }
                }
            }
        }
        level = next;
    }
    out
}

/// Drops trailing zeros so tables of different widths compare.
pub fn trim(rows: &[Vec<u64>]) -> Vec<Vec<u64>> {
    rows.iter()
        .map(|r| {
            let mut r = r.clone();
            while r.last() == Some(&0) {
                r.pop();
            }
            r
        })
        .collect()
}

/// Reads a fixture: lines `index value`, `#` comments. Values are kept as decimal
/// strings (some exceed `i128`) and compared as text.
pub fn fixture(name: &str) -> Vec<(u64, String)> {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut it = l.split_whitespace();
            let i = it.next().unwrap().parse().unwrap();
            let v = it.next().unwrap().to_string();
            (i, v)
        })
        .collect()
}

/// Fixture value at index `i`.
pub fn at(data: &[(u64, String)], i: u64) -> Option<String> {
    data.iter().find(|(k, _)| *k == i).map(|(_, v)| v.clone())
}

/// The A338210 rows (fixed polyominoes by site perimeter): row 0 is `[1]`, row `n ≥ 1`
/// holds `T(n, k)` for `k = 0..=2n+2`.
pub fn a338210_rows() -> Vec<Vec<u64>> {
    let flat: Vec<u64> = fixture("a338210_sq_perimeter_polynomials_flat.txt")
        .into_iter()
        .map(|(_, v)| v.parse::<u64>().unwrap())
        .collect();
    let mut rows = vec![flat[..1].to_vec()];
    let mut pos = 1;
    let mut n = 1;
    while pos < flat.len() {
        let len = 2 * n + 3;
        rows.push(flat[pos..pos + len].to_vec());
        pos += len;
        n += 1;
    }
    assert_eq!(pos, flat.len(), "A338210 layout");
    rows
}
