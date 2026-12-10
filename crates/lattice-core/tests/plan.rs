//! The task planner and the campaign sum over planned tasks.

use lattice_core::campaign::{check_coverage, sum_reports};
use lattice_core::plan::{Plan, PlanParams};
use lattice_core::task::max_count;
use lattice_core::{Lattice, Params, enumerate, prefix_count, run_range, run_task};

fn params(
    lattice: Lattice,
    n_max: u32,
    split: u32,
    n_probe: u32,
    target: u64,
    deep: u32,
) -> PlanParams {
    PlanParams {
        lattice,
        n_max,
        split,
        n_probe,
        target,
        deep,
    }
}

fn trim(rows: &[Vec<u128>]) -> Vec<Vec<u128>> {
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

/// A target a third of the heaviest prefix's probe estimate, so that some prefixes are heavy.
fn heavy_target(lattice: Lattice, n_max: u32, split: u32, n_probe: u32) -> u64 {
    let (_, info) =
        Plan::build_with_info(&params(lattice, n_max, split, n_probe, u64::MAX / 4, 0)).unwrap();
    info.heaviest_prefix.1 / 3
}

/// The descendants of prefix `i` of size `k` at size `k + d` are a contiguous block of the
/// size-`(k+d)` numbering, starting after the descendants of prefixes `0..i`.
#[test]
fn descendants_of_a_prefix_are_a_contiguous_block() {
    let (lat, k, d, n) = (Lattice::Sc, 6u32, 2u32, 10u32);
    let all = prefix_count(lat, k).unwrap();
    let desc = run_range(lat, k + d, k, 0, all, None).unwrap();
    let mut start = 0u64;
    for (i, p) in desc.prefixes.iter().enumerate().take(40) {
        let c = p.animals;
        if c > 0 {
            let whole = run_range(lat, n, k, i as u64, 1, None).unwrap();
            let deep = run_range(lat, n, k + d, start, c, None).unwrap();
            for m in k + d..=n {
                assert_eq!(whole.table.row(m), deep.table.row(m), "prefix {i} row {m}");
            }
        }
        start += c;
    }
}

#[test]
fn plan_is_deterministic_and_covers_every_prefix() {
    let pp = params(Lattice::Sc, 11, 6, 8, 2_000, 0);
    let a = Plan::build(&pp).unwrap();
    let b = Plan::build(&pp).unwrap();
    assert_eq!(a.canonical_json(), b.canonical_json());
    assert_eq!(a.digest(), b.digest());
    assert_eq!(Plan::from_json(&a.canonical_json()).unwrap(), a);
    // Consecutive, disjoint, complete.
    let mut next = 0;
    for t in &a.tasks {
        assert_eq!(t.split, 6);
        assert_eq!(t.first, next);
        assert!(t.count >= 1);
        next += t.count;
    }
    assert_eq!(next, prefix_count(Lattice::Sc, 6).unwrap());
    // Each task stays under the target unless it is one prefix.
    let cap = max_count(&Params {
        lattice: Lattice::Sc,
        n_max: 11,
        split: 6,
    });
    for t in &a.tasks {
        assert!(t.estimate <= 2_000 || t.count == 1, "{t:?}");
        assert!(t.count <= cap);
    }
    // A different target gives a different plan and digest.
    let c = Plan::build(&params(Lattice::Sc, 11, 6, 8, 3_000, 0)).unwrap();
    assert_ne!(c.digest(), a.digest());
}

/// A finished campaign at n_probe is a probe: its N_p give the same plan, bit for bit.
#[test]
fn reports_of_a_probe_campaign_give_the_same_plan() {
    let pp = params(Lattice::Sc, 12, 6, 9, 0, 0);
    let target = heavy_target(Lattice::Sc, 12, 6, 9) * 2;
    let pp = PlanParams { target, ..pp };
    let direct = Plan::build(&pp).unwrap();
    // The probe campaign: any task split of (sc, 9, 6), here the plan's own ranges.
    let probe_plan = Plan::build(&params(Lattice::Sc, 9, 6, 8, 1_500, 0)).unwrap();
    let mut weights = Vec::new();
    for t in probe_plan.tasks(u64::MAX).unwrap() {
        let r = run_task(&t).unwrap();
        r.check_internal(&t).unwrap();
        for [n_p, _] in &r.prefix_totals {
            weights.push(n_p.parse::<u64>().unwrap());
        }
    }
    let (from_reports, _) = Plan::build_from_probe(&pp, &weights).unwrap();
    assert_eq!(from_reports.canonical_json(), direct.canonical_json());
    assert_eq!(from_reports.digest(), direct.digest());
    weights.pop();
    assert!(Plan::build_from_probe(&pp, &weights).is_err());
}

#[test]
fn the_count_cap_closes_tasks() {
    // A target so large that only the report-size cap cuts the ranges.
    let pp = params(Lattice::Sc, 9, 6, 7, u64::MAX / 4, 0);
    let plan = Plan::build(&pp).unwrap();
    let cap = max_count(&Params {
        lattice: Lattice::Sc,
        n_max: 9,
        split: 6,
    });
    let p = prefix_count(Lattice::Sc, 6).unwrap();
    assert_eq!(plan.tasks.len() as u64, p.div_ceil(cap));
    assert!(plan.tasks.iter().all(|t| t.count <= cap));
}

#[test]
fn planned_campaign_sums_to_the_unsplit_run() {
    let sc = heavy_target(Lattice::Sc, 10, 6, 8);
    let sq = heavy_target(Lattice::Sq, 13, 6, 10);
    for pp in [
        params(Lattice::Sc, 10, 6, 8, sc, 0),
        params(Lattice::Sc, 10, 6, 8, sc, 1),
        params(Lattice::Sc, 10, 6, 8, sc / 2, 2),
        params(Lattice::Sq, 13, 6, 10, sq, 2),
    ] {
        let plan = Plan::build(&pp).unwrap();
        if pp.deep > 0 {
            assert!(
                plan.tasks.iter().any(|t| t.split == pp.split + pp.deep),
                "{pp:?}: some prefix is heavy"
            );
        }
        let reports: Vec<_> = plan
            .tasks(u64::MAX)
            .unwrap()
            .iter()
            .map(|t| run_task(t).unwrap())
            .collect();
        let sum = sum_reports(&reports).unwrap();
        let full = enumerate(pp.lattice, pp.n_max).unwrap().to_u128_rows();
        assert_eq!(trim(&sum.table), trim(&full), "{pp:?}");
    }
}

#[test]
fn coverage_errors_are_found() {
    let pp = params(Lattice::Sc, 9, 6, 8, heavy_target(Lattice::Sc, 9, 6, 8), 2);
    let plan = Plan::build(&pp).unwrap();
    let ranges: Vec<(u32, u64, u64)> = plan
        .tasks
        .iter()
        .map(|t| (t.split, t.first, t.count))
        .collect();
    check_coverage(Lattice::Sc, &ranges).unwrap();
    // Gap: drop one range of each level.
    for level in [6, 8] {
        let j = ranges.iter().position(|r| r.0 == level).unwrap();
        let mut g = ranges.clone();
        g.remove(j);
        assert!(
            check_coverage(Lattice::Sc, &g).is_err(),
            "gap at split {level}"
        );
    }
    // Overlap: one range starts one prefix early.
    let j = ranges.iter().rposition(|r| r.0 == 6 && r.1 > 0).unwrap();
    let mut o = ranges.clone();
    o[j].1 -= 1;
    o[j].2 += 1;
    assert!(check_coverage(Lattice::Sc, &o).is_err());
    // Duplicate.
    let mut d = ranges.clone();
    d.push(ranges[0]);
    assert!(check_coverage(Lattice::Sc, &d).is_err());
    // Three different splits.
    let mut t = ranges;
    t.push((7, 0, 1));
    assert!(check_coverage(Lattice::Sc, &t).is_err());
}

#[test]
fn bad_plan_params_are_refused() {
    for pp in [
        params(Lattice::Sc, 10, 5, 8, 10, 0),   // split < 6
        params(Lattice::Sc, 10, 6, 11, 10, 0),  // probe > n_max
        params(Lattice::Sc, 10, 6, 5, 10, 0),   // probe < split
        params(Lattice::Sc, 10, 6, 7, 10, 2),   // probe < split + deep
        params(Lattice::Sc, 10, 6, 8, 0, 0),    // target 0
        params(Lattice::Sc, 10, 6, 8, 10, 3),   // deep > 2
        params(Lattice::Sc, 16, 11, 14, 10, 2), // split + deep > 12
    ] {
        assert!(Plan::build(&pp).is_err(), "{pp:?}");
    }
}
