//! The engine against an independent brute-force enumerator, and its split runs.

mod common;

use common::{brute, trim};
use lattice_core::{
    Error, Lattice, Table, count_animals, enumerate, prefix_cells, prefix_count, run_range,
};

fn rows(t: &Table) -> Vec<Vec<u64>> {
    (0..=t.n_max).map(|n| t.row(n).to_vec()).collect()
}

fn check_brute(lattice: Lattice, n_max: u32, b: Vec<Vec<u64>>) {
    let e = enumerate(lattice, n_max).unwrap();
    let mut want = trim(&b);
    want[0].clear();
    assert_eq!(trim(&rows(&e)), want, "{lattice:?} n_max = {n_max}");
}

#[test]
fn square_matches_brute_force_up_to_10() {
    let b = brute::<2>(10);
    // Every smaller n_max too: the last level is counted in bulk, so each n_max
    // exercises a different level of the bulk path.
    for n_max in 1..=10 {
        check_brute(Lattice::Sq, n_max, b[..=n_max as usize].to_vec());
    }
}

#[test]
fn cubic_matches_brute_force_up_to_8() {
    let b = brute::<3>(8);
    for n_max in 1..=8 {
        check_brute(Lattice::Sc, n_max, b[..=n_max as usize].to_vec());
    }
}

#[test]
fn hypercubic4_matches_brute_force_up_to_6() {
    let b = brute::<4>(6);
    for n_max in 1..=6 {
        check_brute(Lattice::Hc4, n_max, b[..=n_max as usize].to_vec());
    }
}

#[test]
fn small_known_values() {
    let e = enumerate(Lattice::Sc, 3).unwrap();
    assert_eq!(e.get(1, 6), 1); // one cube, six empty neighbours
    assert_eq!(e.get(2, 10), 3); // three dominoes
    // Hand count: 3 straight trominoes (4·3 + 2 = 14 neighbours), 12 bent ones (13).
    assert_eq!(e.get(3, 14), 3);
    assert_eq!(e.get(3, 13), 12);
    assert_eq!(e.total(3).unwrap(), 15);
}

#[test]
fn count_only_path_agrees_with_perimeter_path() {
    for (lat, n) in [(Lattice::Sq, 12), (Lattice::Sc, 9), (Lattice::Hc4, 6)] {
        let e = enumerate(lat, n).unwrap();
        let c = count_animals(lat, n).unwrap();
        for k in 1..=n {
            assert_eq!(c[k as usize], e.total(k).unwrap(), "{lat:?} n = {k}");
        }
    }
}

/// Sum of all tasks over a partition of the prefixes, plus the sizes below the split
/// from an unsplit run, equals the unsplit run exactly.
fn check_split(lattice: Lattice, n_max: u32, k: u32, chunk: u64) {
    let full = enumerate(lattice, n_max).unwrap();
    let prefixes = prefix_count(lattice, k).unwrap();
    assert_eq!(prefixes, full.total(k).unwrap());
    let mut sum = run_range(lattice, n_max, k, 0, chunk.min(prefixes), None)
        .unwrap()
        .table;
    let mut first = chunk;
    let mut per_prefix = 0usize;
    while first < prefixes {
        let count = chunk.min(prefixes - first);
        let r = run_range(lattice, n_max, k, first, count, None).unwrap();
        assert!(r.complete);
        assert_eq!(r.prefixes.len() as u64, count);
        per_prefix += r.prefixes.len();
        sum.add(&r.table).unwrap();
        first += count;
    }
    assert_eq!(per_prefix as u64 + chunk.min(prefixes), prefixes);
    // Sizes below the split, from an unsplit run.
    if k > 1 {
        let below = enumerate(lattice, k - 1).unwrap();
        for n in 1..k {
            assert!(sum.row(n).iter().all(|&x| x == 0));
            for (t, &x) in below.row(n).iter().enumerate() {
                assert_eq!(x, full.get(n, t as u32));
            }
        }
    }
    for n in k..=n_max {
        assert_eq!(
            sum.row(n),
            full.row(n),
            "{lattice:?} n_max {n_max} k {k} n {n}"
        );
    }
}

#[test]
fn split_runs_add_up_to_the_unsplit_run() {
    check_split(Lattice::Sq, 10, 1, 1);
    check_split(Lattice::Sq, 10, 4, 3);
    check_split(Lattice::Sq, 12, 6, 17);
    check_split(Lattice::Sq, 12, 11, 1000); // bulk level is the split level
    check_split(Lattice::Sq, 9, 9, 50); // split = n_max: no bulk, prefixes are leaves
    check_split(Lattice::Sc, 8, 3, 1);
    check_split(Lattice::Sc, 9, 5, 97);
    check_split(Lattice::Sc, 10, 6, 1000);
    check_split(Lattice::Hc4, 6, 3, 5);
}

#[test]
fn prefix_totals_are_per_subtree() {
    // A range run's per-prefix totals equal single-prefix runs.
    let r = run_range(Lattice::Sc, 9, 5, 100, 20, None).unwrap();
    for (i, p) in r.prefixes.iter().enumerate() {
        let one = run_range(Lattice::Sc, 9, 5, 100 + i as u64, 1, None).unwrap();
        assert_eq!(one.prefixes, vec![*p]);
        assert_eq!(one.table.total(9).unwrap(), p.animals);
        let tsum: u64 = one
            .table
            .row(9)
            .iter()
            .enumerate()
            .map(|(t, &x)| t as u64 * x)
            .sum();
        assert_eq!(tsum, p.perimeter_sum);
        let nodes: u64 = (5..=9).map(|n| one.table.total(n).unwrap()).sum();
        assert_eq!(nodes, p.nodes);
    }
}

#[test]
fn range_beyond_the_last_prefix_is_an_error() {
    let a = prefix_count(Lattice::Sq, 5).unwrap();
    assert_eq!(a, 63);
    assert!(run_range(Lattice::Sq, 8, 5, 60, 3, None).is_ok());
    assert_eq!(
        run_range(Lattice::Sq, 8, 5, 60, 4, None),
        Err(Error::RangeBeyondPrefixes { available: 63 })
    );
}

#[test]
fn budget_stop_reports_only_whole_subtrees() {
    let (lat, n_max, k, first, count) = (Lattice::Sc, 9, 5, 10, 40);
    let full = run_range(lat, n_max, k, first, count, None).unwrap();
    // Exactly the total is allowed; one less is not.
    let ok = run_range(lat, n_max, k, first, count, Some(full.nodes)).unwrap();
    assert!(ok.complete);
    assert_eq!(ok, full);
    for budget in [0, 1, full.nodes / 3, full.nodes - 1] {
        let r = run_range(lat, n_max, k, first, count, Some(budget)).unwrap();
        assert!(!r.complete, "budget {budget}");
        let done = r.prefixes.len() as u64;
        assert!(done < count);
        assert!(r.nodes <= budget);
        // The partial table is exactly that of the completed prefixes.
        if done > 0 {
            let part = run_range(lat, n_max, k, first, done, None).unwrap();
            assert_eq!(r.table, part.table);
            assert_eq!(r.prefixes, part.prefixes);
            assert_eq!(r.nodes, part.nodes);
            // And the next prefix alone would have broken the budget.
            let more = run_range(lat, n_max, k, first, done + 1, None).unwrap();
            assert!(more.nodes > budget);
        } else {
            assert!(r.table.row(n_max).iter().all(|&x| x == 0));
        }
    }
}

#[test]
fn bad_sizes_are_rejected() {
    assert!(enumerate(Lattice::Sc, 0).is_err());
    assert!(enumerate(Lattice::Sc, 25).is_err());
    assert!(run_range(Lattice::Sc, 5, 6, 0, 1, None).is_err());
    assert!(run_range(Lattice::Sc, 5, 0, 0, 1, None).is_err());
    assert!(run_range(Lattice::Sc, 5, 2, 0, 0, None).is_err());
    assert!(run_range(Lattice::Sc, 5, 2, u64::MAX, 1, None).is_err());
}

/// The visit order that numbers the prefixes, pinned. Square lattice, sizes 2 and 3
/// (cells listed in the order they were added; (x, y)).
#[test]
fn prefix_order_is_pinned_square() {
    let p2 = prefix_cells(Lattice::Sq, 2).unwrap();
    assert_eq!(
        p2,
        vec![vec![vec![0, 0], vec![0, 1]], vec![vec![0, 0], vec![1, 0]]]
    );
    let p3 = prefix_cells(Lattice::Sq, 3).unwrap();
    let want: Vec<Vec<Vec<i32>>> = vec![
        vec![vec![0, 0], vec![0, 1], vec![0, 2]],
        vec![vec![0, 0], vec![0, 1], vec![1, 1]],
        vec![vec![0, 0], vec![0, 1], vec![-1, 1]],
        vec![vec![0, 0], vec![0, 1], vec![1, 0]],
        vec![vec![0, 0], vec![1, 0], vec![1, 1]],
        vec![vec![0, 0], vec![1, 0], vec![2, 0]],
    ];
    assert_eq!(p3, want);
}

/// Simple cubic sizes 1–3 in full, (x, y, z).
#[test]
fn prefix_order_is_pinned_cubic() {
    let p2 = prefix_cells(Lattice::Sc, 2).unwrap();
    assert_eq!(
        p2,
        vec![
            vec![vec![0, 0, 0], vec![0, 0, 1]],
            vec![vec![0, 0, 0], vec![0, 1, 0]],
            vec![vec![0, 0, 0], vec![1, 0, 0]],
        ]
    );
    let p3 = prefix_cells(Lattice::Sc, 3).unwrap();
    assert_eq!(p3.len(), 15);
    // Derived by hand from the rule (pop the top; push −x, −y, −z, +x, +y, +z):
    // {0, z} first with its five fresh neighbours popped last-pushed first, then y and x;
    // then {0, y} and {0, x}.
    let third: Vec<Vec<i32>> = p3.iter().map(|a| a[2].clone()).collect();
    let want: Vec<Vec<i32>> = vec![
        vec![0, 0, 2],
        vec![0, 1, 1],
        vec![1, 0, 1],
        vec![0, -1, 1],
        vec![-1, 0, 1],
        vec![0, 1, 0],
        vec![1, 0, 0],
        vec![0, 1, 1],
        vec![0, 2, 0],
        vec![1, 1, 0],
        vec![-1, 1, 0],
        vec![1, 0, 0],
        vec![1, 0, 1],
        vec![1, 1, 0],
        vec![2, 0, 0],
    ];
    assert_eq!(third, want);
    let second: Vec<Vec<i32>> = p3.iter().map(|a| a[1].clone()).collect();
    assert_eq!(second[..7], vec![vec![0, 0, 1]; 7][..]);
    assert_eq!(second[7..12], vec![vec![0, 1, 0]; 5][..]);
    assert_eq!(second[12..], vec![vec![1, 0, 0]; 3][..]);
}

/// The full visit order up to size 4 on both lattices, pinned by digest. The text is
/// one prefix per line, cells as `x,y[,z]` separated by spaces, in the order added.
/// `cargo run --release -p lattice-core --example lattice -- prefixes sc 4` prints it.
#[test]
fn prefix_order_up_to_4_is_pinned() {
    use sha2::{Digest, Sha256};
    for (lat, want_len, want) in [
        (
            Lattice::Sq,
            19,
            "5a6897eb81e532c1f21cf68551aa26713be42c25e7ab524de688ddf4e8de017f",
        ),
        (
            Lattice::Sc,
            86,
            "309138db1f0f4775e3c1c53224d0be1004b605efce103a1ead42976b4bd115f3",
        ),
    ] {
        let p = prefix_cells(lat, 4).unwrap();
        assert_eq!(p.len(), want_len);
        let text = lattice_core::engine::prefix_text(&p);
        let d: String = Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(d, want, "{lat:?}\n{text}");
    }
}

/// One and two levels in bulk give the same run: table, per-prefix totals, node count, and
/// the same stopping prefix under a budget (the budget is checked after every bulk count,
/// so the stop is always in the first prefix whose cumulative count exceeds it).
#[test]
fn one_and_two_bulk_levels_agree() {
    use lattice_core::engine::{count_animals_levels, run_range_levels};
    for (lat, n_max, split) in [
        (Lattice::Sq, 12, 1),
        (Lattice::Sq, 12, 6),
        (Lattice::Sq, 12, 10),
        (Lattice::Sq, 12, 11),
        (Lattice::Sq, 12, 12),
        (Lattice::Sc, 9, 1),
        (Lattice::Sc, 9, 6),
        (Lattice::Sc, 9, 7),
        (Lattice::Sc, 9, 8),
        (Lattice::Hc4, 7, 1),
        (Lattice::Hc4, 7, 5),
        (Lattice::Sq, 3, 1),
        (Lattice::Sc, 2, 1),
    ] {
        let p = prefix_count(lat, split).unwrap();
        let (first, count) = if split == 1 {
            (0, 1)
        } else {
            (p / 3, (p / 3).min(200))
        };
        let one = run_range_levels(lat, n_max, split, first, count, None, 1).unwrap();
        let two = run_range_levels(lat, n_max, split, first, count, None, 2).unwrap();
        assert_eq!(one, two, "{lat:?} n_max {n_max} split {split}");
        for b in [0, 1, one.nodes / 3, one.nodes / 2, one.nodes - 1] {
            let a = run_range_levels(lat, n_max, split, first, count, Some(b), 1).unwrap();
            let c = run_range_levels(lat, n_max, split, first, count, Some(b), 2).unwrap();
            assert_eq!(a, c, "{lat:?} n_max {n_max} split {split} budget {b}");
        }
        assert_eq!(
            count_animals_levels(lat, n_max, 1).unwrap(),
            count_animals_levels(lat, n_max, 2).unwrap()
        );
    }
    assert!(run_range_levels(Lattice::Sq, 5, 1, 0, 1, None, 3).is_err());
}
