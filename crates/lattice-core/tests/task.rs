//! Tasks and reports: parsing limits, canonical JSON, digests, sums, budget, tampering.

use lattice_core::bigint::BigInt;
use lattice_core::series::next_count;
use lattice_core::task::{MAX_REPORT_BYTES, max_count, worst_case_report_bytes};
use lattice_core::{
    ALGORITHM, Error, Lattice, Params, Report, Row, Status, Task, enumerate, prefix_count, run_task,
};

fn task(lattice: &str, n_max: u32, split: u32, first: u64, count: u64, max_nodes: &str) -> Task {
    let text = format!(
        r#"{{"engine":"{ALGORITHM}","params":{{"lattice":"{lattice}","n_max":{n_max},"split":{split}}},"input":{{"first":{first},"count":{count},"max_nodes":"{max_nodes}"}}}}"#
    );
    Task::from_json(&text).unwrap()
}

#[test]
fn the_proposal_example_parses() {
    let text = r#"{"engine":"lattice-core 0.1.0",
 "params":{"lattice":"sc","n_max":20,"split":10},
 "input":{"first":4812331,"count":160,"max_nodes":"900000000000"}}"#;
    let t = Task::from_json(text).unwrap();
    assert_eq!(t.params.lattice, Lattice::Sc);
    assert_eq!(t.input.first, 4812331);
    assert_eq!(
        t.canonical_json(),
        r#"{"engine":"lattice-core 0.1.0","params":{"lattice":"sc","n_max":20,"split":10},"input":{"first":4812331,"count":160,"max_nodes":"900000000000"}}"#
    );
}

#[test]
fn limits_are_enforced() {
    let base = |lat: &str, n: &str, k: &str, c: &str, m: &str| {
        format!(
            r#"{{"engine":"{ALGORITHM}","params":{{"lattice":{lat},"n_max":{n},"split":{k}}},"input":{{"first":0,"count":{c},"max_nodes":{m}}}}}"#
        )
    };
    assert!(Task::from_json(&base(r#""sc""#, "20", "10", "160", r#""9""#)).is_ok());
    for bad in [
        base(r#""fcc""#, "20", "10", "160", r#""9""#), // unknown lattice
        base(r#""sc""#, "25", "10", "160", r#""9""#),  // n_max > 24
        base(r#""sc""#, "20", "5", "160", r#""9""#),   // split < 6
        base(r#""sc""#, "20", "13", "160", r#""9""#),  // split > 12
        base(r#""sc""#, "8", "10", "160", r#""9""#),   // split > n_max
        base(r#""sc""#, "20", "10", "0", r#""9""#),    // count 0
        base(r#""sc""#, "20", "10", "1000001", r#""9""#), // count > 10^6
        base(r#""sc""#, "20", "10", "160", "9"),       // budget not a string
        base(r#""sc""#, "20", "10", "160", r#""09""#), // leading zero
        base(r#""sc""#, "20", "10", "160", r#""-9""#), // sign
        base(r#""sc""#, "20", "10", "160", r#""1e9""#), // not decimal
        base(r#""sc""#, "20", "10", "160", r#""18446744073709551616""#), // > u64
        base(r#""sc""#, "20", "10", "-1", r#""9""#),   // negative count
    ] {
        assert!(Task::from_json(&bad).is_err(), "{bad}");
    }
    let other_engine =
        base(r#""sc""#, "20", "10", "160", r#""9""#).replace(ALGORITHM, "lattice-core 0.0.9");
    assert!(Task::from_json(&other_engine).is_err());
    let extra =
        base(r#""sc""#, "20", "10", "160", r#""9""#).replace(r#""first":0"#, r#""first":0,"x":1"#);
    assert!(Task::from_json(&extra).is_err());
}

/// The largest report a task can produce that still passes `Report::from_json`: every
/// number at 20 digits (`u64::MAX`), every row full from `t = 0` to its largest perimeter,
/// status complete, one `prefix_totals` entry per prefix.
fn maximal_report(t: &Task) -> Report {
    let big = u64::MAX.to_string();
    let p = &t.params;
    let mut input = t.input.clone();
    input.first = u64::MAX - input.count;
    input.max_nodes = big.clone();
    Report {
        algorithm: ALGORITHM.to_string(),
        params: p.clone(),
        input: input.clone(),
        status: Status::Complete,
        prefixes_done: input.count,
        g: (p.split..=p.n_max)
            .map(|n| Row {
                n,
                t_min: 0,
                counts: vec![big.clone(); p.lattice.max_perimeter(n) as usize + 1],
            })
            .collect(),
        prefix_totals: vec![[big.clone(), big.clone()]; input.count as usize],
        nodes: big,
    }
}

#[test]
fn worst_case_report_size_is_exact_and_bounded() {
    for (lat, n_max, split) in [
        (Lattice::Sc, 20, 10),
        (Lattice::Sc, 16, 8),
        (Lattice::Sc, 24, 6),
        (Lattice::Sq, 20, 6),
        (Lattice::Hc4, 24, 6),
        (Lattice::Hc4, 12, 12),
    ] {
        let params = Params {
            lattice: lat,
            n_max,
            split,
        };
        let cap = max_count(&params);
        assert!(cap >= 1, "{params:?}");
        for count in [1, 9, 10, 99, 100, cap - 1, cap] {
            if count == 0 || count > cap {
                continue;
            }
            let t = task(lat.name(), n_max, split, 0, count, "1");
            let m = maximal_report(&t);
            let text = m.canonical_json();
            assert_eq!(
                text.len() as u64,
                worst_case_report_bytes(&params, count),
                "{params:?} count {count}"
            );
            assert!(text.len() as u64 <= MAX_REPORT_BYTES);
            // The maximal text passes the size and shape checks (its sums are nonsense,
            // which only `check_internal` sees).
            Report::from_json(&text).unwrap();
        }
        // One more prefix would make the worst case too large: refused.
        assert!(worst_case_report_bytes(&params, cap + 1) > MAX_REPORT_BYTES);
        let over = format!(
            r#"{{"engine":"{ALGORITHM}","params":{{"lattice":"{}","n_max":{n_max},"split":{split}}},"input":{{"first":0,"count":{},"max_nodes":"1"}}}}"#,
            lat.name(),
            cap + 1
        );
        assert!(Task::from_json(&over).is_err(), "{over}");
    }
}

#[test]
fn oversized_or_misshapen_reports_are_refused() {
    let t = task("sq", 9, 6, 0, 3, "1000000");
    let r = run_task(&t).unwrap();
    let text = r.canonical_json();
    Report::from_json(&text).unwrap();
    // A text over the limit is refused before parsing.
    let long = format!("{text}{}", " ".repeat(MAX_REPORT_BYTES as usize));
    assert!(Report::from_json(&long).is_err());
    // More prefix totals than the task's count.
    let mut extra = r.clone();
    extra.prefix_totals.push(["0".into(), "0".into()]);
    assert!(Report::from_json(&extra.canonical_json()).is_err());
    // A row longer than the largest perimeter of its size.
    let mut wide = r.clone();
    wide.g[0].counts = vec!["1".into(); Lattice::Sq.max_perimeter(6) as usize + 2];
    assert!(Report::from_json(&wide.canonical_json()).is_err());
    // A count beyond u64.
    let mut huge = r.clone();
    huge.nodes = "18446744073709551616".into();
    assert!(Report::from_json(&huge.canonical_json()).is_err());
    // A row missing.
    let mut short = r.clone();
    short.g.pop();
    assert!(Report::from_json(&short.canonical_json()).is_err());
    // An invalid task echo (count above the cap).
    let mut cnt = r;
    cnt.input.count = max_count(&cnt.params) + 1;
    assert!(Report::from_json(&cnt.canonical_json()).is_err());
}

#[test]
fn report_is_canonical_and_self_consistent() {
    let t = task("sq", 10, 6, 5, 40, "100000000");
    let r = run_task(&t).unwrap();
    assert_eq!(r.status, Status::Complete);
    assert_eq!(r.prefixes_done, 40);
    r.check_internal(&t).unwrap();
    let text = r.canonical_json();
    assert!(!text.contains(": ") && !text.contains(", ") && !text.contains('\n'));
    assert_eq!(Report::from_json(&text).unwrap(), r);
    // Any other spelling of the same report is refused.
    let spaced = text.replacen(r#""status":"#, r#""status": "#, 1);
    assert!(Report::from_json(&spaced).is_err());
    let d = r.digest();
    assert_eq!(d.len(), 64);
    assert_eq!(run_task(&t).unwrap().digest(), d, "deterministic");
    // The row of the split size holds the prefixes themselves.
    assert_eq!(r.g[0].n, 6);
    let split_total: u64 = r.g[0]
        .counts
        .iter()
        .map(|c| c.parse::<u64>().unwrap())
        .sum();
    assert_eq!(split_total, 40);
}

/// A pinned digest: the same task must give this exact text on every platform (V7).
/// Changing it means the report format or the visit order changed: bump ALGORITHM.
#[test]
fn pinned_digest() {
    let t = task("sc", 10, 6, 1000, 25, "1000000000");
    let r = run_task(&t).unwrap();
    assert_eq!(
        r.digest(),
        "cba283a54035d6f69def1df963d670c65c783c35749e9b0de27fcad1c38157f6",
        "{}",
        r.canonical_json()
    );
}

#[test]
fn tasks_sum_to_the_unsplit_run() {
    for (lat, name, n_max, k, chunk) in [
        (Lattice::Sq, "sq", 11, 6, 50u64),
        (Lattice::Sc, "sc", 9, 6, 700),
        (Lattice::Sc, "sc", 9, 7, 1000),
    ] {
        let full = enumerate(lat, n_max).unwrap().to_u128_rows();
        let below = enumerate(lat, k - 1).unwrap().to_u128_rows();
        let p = prefix_count(lat, k).unwrap();
        let mut sum: Vec<Vec<u128>> = vec![Vec::new(); n_max as usize + 1];
        for (n, row) in below.iter().enumerate() {
            sum[n] = row.clone();
        }
        let mut first = 0;
        while first < p {
            let count = chunk.min(p - first);
            let t = task(name, n_max, k, first, count, "18446744073709551615");
            let r = run_task(&t).unwrap();
            r.check_internal(&t).unwrap();
            for (n, row) in r.table().unwrap().iter().enumerate() {
                if sum[n].len() < row.len() {
                    sum[n].resize(row.len(), 0);
                }
                for (t, &x) in row.iter().enumerate() {
                    sum[n][t] += x;
                }
            }
            first += count;
        }
        let trim = |v: &Vec<Vec<u128>>| -> Vec<Vec<u128>> {
            v.iter()
                .map(|r| {
                    let mut r = r.clone();
                    while r.last() == Some(&0) {
                        r.pop();
                    }
                    r
                })
                .collect()
        };
        assert_eq!(trim(&sum), trim(&full), "{name} n_max {n_max} split {k}");
    }
}

#[test]
fn budget_exceeded_report_covers_whole_prefixes_only() {
    let full_t = task("sc", 9, 6, 200, 30, "18446744073709551615");
    let full = run_task(&full_t).unwrap();
    let nodes: u64 = full.nodes.parse().unwrap();
    let t = task("sc", 9, 6, 200, 30, &(nodes / 2).to_string());
    let r = run_task(&t).unwrap();
    assert_eq!(r.status, Status::BudgetExceeded);
    assert!(r.prefixes_done < 30 && r.prefixes_done > 0);
    r.check_internal(&t).unwrap();
    // Same g as the shorter complete task.
    let short_t = task("sc", 9, 6, 200, r.prefixes_done, "18446744073709551615");
    let short = run_task(&short_t).unwrap();
    assert_eq!(r.g, short.g);
    assert_eq!(r.prefix_totals, short.prefix_totals);
    assert_eq!(r.nodes, short.nodes);
    assert_eq!(
        r.prefix_totals[..],
        full.prefix_totals[..r.prefixes_done as usize]
    );
    // Exactly the total passes.
    let exact = run_task(&task("sc", 9, 6, 200, 30, &nodes.to_string())).unwrap();
    assert_eq!(exact.status, Status::Complete);
    assert_eq!(exact.g, full.g);
    // Zero budget: nothing done, still a valid report.
    let zero_t = task("sc", 9, 6, 200, 30, "0");
    let zero = run_task(&zero_t).unwrap();
    assert_eq!(zero.status, Status::BudgetExceeded);
    assert_eq!(zero.prefixes_done, 0);
    zero.check_internal(&zero_t).unwrap();
}

#[test]
fn range_after_the_last_prefix_is_an_error() {
    let p = prefix_count(Lattice::Sq, 6).unwrap();
    let t = task("sq", 8, 6, p - 1, 2, "1000000");
    assert_eq!(
        run_task(&t),
        Err(Error::RangeBeyondPrefixes { available: p })
    );
}

/// A small version of V8: tampered reports. A changed count or a moved perimeter in
/// the last row is caught by the report alone; a moved perimeter in a middle row is not
/// (no internal check sees it) but the campaign identity (7) is.
#[test]
fn tampering_is_detected() {
    let p = prefix_count(Lattice::Sq, 6).unwrap();
    let t = task("sq", 9, 6, 0, p, "18446744073709551615");
    let r = run_task(&t).unwrap();
    r.check_internal(&t).unwrap();

    let bump = |s: &str, d: i64| (s.parse::<i64>().unwrap() + d).to_string();

    // +1 on a count in a middle row.
    let mut a = r.clone();
    a.g[1].counts[1] = bump(&a.g[1].counts[1], 1);
    assert!(a.check_internal(&t).is_err());

    // A count moved from t to t+1 in the last row.
    let mut b = r.clone();
    let last = b.g.len() - 1;
    b.g[last].counts[2] = bump(&b.g[last].counts[2], -1);
    b.g[last].counts[3] = bump(&b.g[last].counts[3], 1);
    assert!(b.check_internal(&t).is_err());

    // A count moved from t to t+1 in a middle row: internally consistent...
    let mut c = r.clone();
    c.g[1].counts[2] = bump(&c.g[1].counts[2], -1);
    c.g[1].counts[3] = bump(&c.g[1].counts[3], 1);
    c.check_internal(&t).unwrap();
    // ...but the campaign sum then breaks identity (7).
    let below = enumerate(Lattice::Sq, 5).unwrap().to_u128_rows();
    let sum = |rep: &Report| {
        let mut g = rep.table().unwrap();
        g[1..=5].clone_from_slice(&below[1..=5]);
        g
    };
    let good = sum(&r);
    let bad = sum(&c);
    let full = enumerate(Lattice::Sq, 9).unwrap();
    assert_eq!(
        next_count(&good, 8).unwrap(),
        BigInt::from(full.total(9).unwrap())
    );
    assert_ne!(
        next_count(&bad, 8).ok(),
        Some(BigInt::from(full.total(9).unwrap()))
    );
}
