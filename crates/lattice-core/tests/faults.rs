//! V8-style fault injection: a correct planned campaign, then one fault at a time in one
//! report (or in the task list), and which verifier stage notices it. Every stage runs on
//! every faulty campaign; none is skipped because an earlier one failed.
//!
//! Stages:
//! - `envelope`: the text's SHA-256 equals the submitted digest, and `Report::from_json`
//!   accepts it (size, canonical form, shape);
//! - `internal`: `check_internal` against the assigned task;
//! - `spot`: how many of the task's prefixes, if recomputed alone, show a wrong
//!   `[N_p, T_p]` (a spot check samples one or two of them: it catches the fault with
//!   probability about `k / count` per sample);
//! - `digest`: a second, honest copy of every task has a different digest;
//! - `coverage`: the ranges the reports claim to have done tile the prefixes exactly;
//! - `totals`: `Σ_t g(n, t) = A(n)` of A001931 for every `n ≤ n_max`;
//! - `identity`: identity (7) gives A(n+1) of A001931 for every `n ≤ n_max`, and `b(r)`
//!   equals A003211 for `r ≤ n_max` (both forms of (20)).
//!
//! The fast run (default) is `sc`, `n_max = 11`, split 7; the full run (ignored) is `sc`,
//! `n_max = 14`, split 8:
//! `cargo test --release -p lattice-core --test faults -- --ignored --nocapture`.

mod common;

use common::{at, fixture};
use lattice_core::bigint::BigInt;
use lattice_core::campaign::check_coverage;
use lattice_core::plan::{Plan, PlanParams};
use lattice_core::series::{
    mean_cluster_coefficient, mean_cluster_coefficient_with_count, next_count,
};
use lattice_core::task::max_count;
use lattice_core::{ALGORITHM, Lattice, Report, Row, Status, Task, enumerate, run_range, run_task};
use sha2::{Digest, Sha256};

#[derive(Clone)]
struct Sub {
    task: Task,
    text: String,
    digest: String,
}

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn sub_of(task: &Task, r: &Report) -> Sub {
    let text = r.canonical_json();
    Sub {
        task: task.clone(),
        digest: sha(&text),
        text,
    }
}

struct Ctx {
    lattice: Lattice,
    n_max: u32,
    split: u32,
    tasks: Vec<Task>,
    reports: Vec<Report>,
    /// The faulty task's index (a middle one) and its honest per-prefix totals.
    j: usize,
    honest_totals: Vec<[String; 2]>,
    counts: Vec<(u64, String)>,
    series: Vec<(u64, String)>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Caught {
    envelope: bool,
    internal: bool,
    spot: (u64, u64),
    digest: bool,
    coverage: bool,
    totals: bool,
    identity: bool,
}

impl Caught {
    fn any_single_copy(&self) -> bool {
        self.envelope || self.internal || self.coverage || self.totals || self.identity
    }
}

fn row_vec(r: &Report, n: u32) -> Vec<u128> {
    r.table().unwrap()[n as usize].clone()
}

fn set_row(r: &mut Report, n: u32, mut v: Vec<u128>) {
    while v.last() == Some(&0) {
        v.pop();
    }
    let lo = v.iter().position(|&x| x != 0).unwrap_or(0);
    let row = Row {
        n,
        t_min: if v.is_empty() { 0 } else { lo as u32 },
        counts: v
            .get(lo..)
            .unwrap_or(&[])
            .iter()
            .map(u128::to_string)
            .collect(),
    };
    let i = r.g.iter().position(|x| x.n == n).unwrap();
    r.g[i] = row;
}

fn add_dec(s: &str, d: i128) -> String {
    (s.parse::<i128>().unwrap() + d).to_string()
}

/// Index of the largest count of a row (its mode).
fn mode(v: &[u128]) -> usize {
    (0..v.len())
        .max_by_key(|&t| (v[t], usize::MAX - t))
        .unwrap()
}

/// The table of one prefix's subtree (rows indexed by n).
fn prefix_rows(c: &Ctx, task: &Task, i: u64) -> Vec<Vec<u128>> {
    let r = run_range(
        c.lattice,
        c.n_max,
        task.params.split,
        task.input.first + i,
        1,
        None,
    )
    .unwrap();
    r.table.to_u128_rows()
}

/// `report` with the subtree table `rows` added (`sign = 1`) or removed (`-1`).
fn add_rows(r: &mut Report, rows: &[Vec<u128>], sign: i128) {
    let mut delta: i128 = 0;
    for n in r.params.split..=r.params.n_max {
        let mut v = row_vec(r, n);
        let w = &rows[n as usize];
        if v.len() < w.len() {
            v.resize(w.len(), 0);
        }
        for (t, &x) in w.iter().enumerate() {
            v[t] = (v[t] as i128 + sign * x as i128) as u128;
            delta += sign * x as i128;
        }
        set_row(r, n, v);
    }
    r.nodes = add_dec(&r.nodes, delta);
}

fn verdict(c: &Ctx, subs: &[Sub]) -> Caught {
    let mut k = Caught::default();
    let parsed: Vec<Option<Report>> = subs
        .iter()
        .map(|s| serde_json::from_str::<Report>(&s.text).ok())
        .collect();
    for (s, p) in subs.iter().zip(&parsed) {
        if sha(&s.text) != s.digest || Report::from_json(&s.text).is_err() {
            k.envelope = true;
        }
        match p {
            Some(r) if r.check_internal(&s.task).is_ok() => {}
            _ => k.internal = true,
        }
        // Second copy: the honest report of the assigned task.
        let honest = match c.tasks.iter().position(|t| *t == s.task) {
            Some(i) => Some(c.reports[i].digest()),
            None => run_task(&s.task).map(|h| h.digest()).ok(),
        };
        if honest != Some(s.digest.clone()) {
            k.digest = true;
        }
    }
    // Spot checks on the faulty task (index j of the assigned list, if still there).
    let jt = &c.tasks[c.j];
    if let Some(pos) = subs.iter().position(|s| s.task == *jt) {
        let count = jt.input.count;
        let hits = match &parsed[pos] {
            Some(r) => (0..count as usize)
                .filter(|&i| r.prefix_totals.get(i) != c.honest_totals.get(i))
                .count() as u64,
            None => count,
        };
        k.spot = (hits, count);
    }
    // Campaign stages, on whatever parsed.
    let reports: Vec<&Report> = parsed.iter().flatten().collect();
    let ranges: Vec<(u32, u64, u64)> = reports
        .iter()
        .filter(|r| r.prefixes_done > 0)
        .map(|r| (r.params.split, r.input.first, r.prefixes_done))
        .collect();
    if reports.len() != subs.len() || check_coverage(c.lattice, &ranges).is_err() {
        k.coverage = true;
    }
    let mut g = enumerate(c.lattice, c.split - 1).unwrap().to_u128_rows();
    g.resize(c.n_max as usize + 1, Vec::new());
    for r in &reports {
        let Ok(t) = r.table() else { continue };
        for (n, row) in t.iter().enumerate() {
            if n < c.split as usize || n > c.n_max as usize {
                continue;
            }
            if g[n].len() < row.len() {
                g[n].resize(row.len(), 0);
            }
            for (a, &x) in g[n].iter_mut().zip(row) {
                *a += x;
            }
        }
    }
    for n in 1..=c.n_max {
        let total: u128 = g[n as usize].iter().sum();
        if Some(total.to_string()) != at(&c.counts, u64::from(n)) {
            k.totals = true;
        }
    }
    for n in 1..=c.n_max as usize {
        let want = at(&c.counts, n as u64 + 1).unwrap();
        if next_count(&g, n).map(|x| x.to_string()).ok() != Some(want) {
            k.identity = true;
        }
    }
    for r in 0..=c.n_max as usize {
        let Some(want) = at(&c.series, r as u64) else {
            continue;
        };
        let got = if r < c.n_max as usize {
            mean_cluster_coefficient(&g, r)
        } else {
            let a = BigInt::parse(&at(&c.counts, r as u64 + 1).unwrap()).unwrap();
            mean_cluster_coefficient_with_count(&g, r, &a)
        };
        if got.map(|x| x.to_string()).ok() != Some(want) {
            k.identity = true;
        }
    }
    k
}

fn honest_subs(c: &Ctx) -> Vec<Sub> {
    c.tasks
        .iter()
        .zip(&c.reports)
        .map(|(t, r)| sub_of(t, r))
        .collect()
}

/// Replaces report j by `f(report j)`.
fn with_report(c: &Ctx, f: impl Fn(&mut Report)) -> Vec<Sub> {
    let mut subs = honest_subs(c);
    let mut r = c.reports[c.j].clone();
    f(&mut r);
    subs[c.j] = sub_of(&c.tasks[c.j], &r);
    subs
}

type Fault = (&'static str, Box<dyn Fn(&Ctx) -> Vec<Sub>>);

fn faults() -> Vec<Fault> {
    let mid = |c: &Ctx| (c.split + c.n_max) / 2;
    vec![
        (
            "middle row: one count moved t -> t+1",
            Box::new(move |c: &Ctx| {
                with_report(c, |r| {
                    let n = mid(c);
                    let mut v = row_vec(r, n);
                    let t = mode(&v);
                    v[t] -= 1;
                    v[t + 1] += 1;
                    set_row(r, n, v);
                })
            }),
        ),
        (
            "middle row: whole row shifted by one t",
            Box::new(move |c: &Ctx| {
                with_report(c, |r| {
                    let n = mid(c);
                    let mut v = row_vec(r, n);
                    v.insert(0, 0);
                    set_row(r, n, v);
                })
            }),
        ),
        (
            "middle row: +1 (nodes unchanged)",
            Box::new(move |c: &Ctx| {
                with_report(c, |r| {
                    let n = mid(c);
                    let mut v = row_vec(r, n);
                    let t = mode(&v);
                    v[t] += 1;
                    set_row(r, n, v);
                })
            }),
        ),
        (
            "middle row: +1 and nodes +1 (consistent)",
            Box::new(move |c: &Ctx| {
                with_report(c, |r| {
                    let n = mid(c);
                    let mut v = row_vec(r, n);
                    let t = mode(&v);
                    v[t] += 1;
                    set_row(r, n, v);
                    r.nodes = add_dec(&r.nodes, 1);
                })
            }),
        ),
        (
            "middle row: change preserving moments 0..n_max+1-n",
            Box::new(move |c: &Ctx| {
                with_report(c, |r| {
                    // The finite difference of order n_max+2-n: (-1)^i C(order, i).
                    let n = mid(c);
                    let order = (c.n_max + 2 - n) as usize;
                    let mut v = row_vec(r, n);
                    let t = mode(&v) - order / 2;
                    for i in 0..=order {
                        let b = lattice_core::series::binomial(order as u128, i as u128).unwrap();
                        v[t + i] = if i % 2 == 0 {
                            v[t + i] + b
                        } else {
                            v[t + i] - b
                        };
                    }
                    set_row(r, n, v);
                })
            }),
        ),
        (
            "row n_max-1: change preserving moments 0, 1, 2",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let n = c.n_max - 1;
                    let mut v = row_vec(r, n);
                    let t = mode(&v) - 1;
                    for (i, d) in [1i128, -3, 3, -1].iter().enumerate() {
                        v[t + i] = (v[t + i] as i128 + d) as u128;
                    }
                    set_row(r, n, v);
                })
            }),
        ),
        (
            "top row: one count moved t -> t+1",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut v = row_vec(r, c.n_max);
                    let t = mode(&v);
                    v[t] -= 1;
                    v[t + 1] += 1;
                    set_row(r, c.n_max, v);
                })
            }),
        ),
        (
            "top row: moved t -> t+1, one T_p +1 (consistent)",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut v = row_vec(r, c.n_max);
                    let t = mode(&v);
                    v[t] -= 1;
                    v[t + 1] += 1;
                    set_row(r, c.n_max, v);
                    r.prefix_totals[0][1] = add_dec(&r.prefix_totals[0][1], 1);
                })
            }),
        ),
        (
            "top row: +1",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut v = row_vec(r, c.n_max);
                    let t = mode(&v);
                    v[t] += 1;
                    set_row(r, c.n_max, v);
                })
            }),
        ),
        (
            "top row: +1 with nodes, N_p, T_p adjusted (consistent)",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut v = row_vec(r, c.n_max);
                    let t = mode(&v);
                    v[t] += 1;
                    set_row(r, c.n_max, v);
                    r.nodes = add_dec(&r.nodes, 1);
                    r.prefix_totals[0][0] = add_dec(&r.prefix_totals[0][0], 1);
                    r.prefix_totals[0][1] = add_dec(&r.prefix_totals[0][1], t as i128);
                })
            }),
        ),
        (
            "top row: +1, -2, +1 (count and mean kept)",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut v = row_vec(r, c.n_max);
                    let t = mode(&v);
                    v[t - 1] += 1;
                    v[t] -= 2;
                    v[t + 1] += 1;
                    set_row(r, c.n_max, v);
                })
            }),
        ),
        (
            "split row: one count moved t -> t+1",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut v = row_vec(r, c.split);
                    let t = mode(&v);
                    v[t] -= 1;
                    v[t + 1] += 1;
                    set_row(r, c.split, v);
                })
            }),
        ),
        (
            "prefix dropped (subtree and its entry missing)",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let rows = prefix_rows(c, &c.tasks[c.j], 1);
                    add_rows(r, &rows, -1);
                    r.prefix_totals.remove(1);
                })
            }),
        ),
        (
            "prefix dropped, report made consistent (N_p = T_p = 0)",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut rows = prefix_rows(c, &c.tasks[c.j], 1);
                    rows[c.split as usize] = vec![0; rows[c.split as usize].len()];
                    add_rows(r, &rows, -1);
                    r.prefix_totals[1] = ["0".into(), "0".into()];
                })
            }),
        ),
        (
            "prefix duplicated (prefix 1 counted in place of prefix 2)",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let a = prefix_rows(c, &c.tasks[c.j], 1);
                    let b = prefix_rows(c, &c.tasks[c.j], 2);
                    add_rows(r, &b, -1);
                    add_rows(r, &a, 1);
                    r.prefix_totals[2] = r.prefix_totals[1].clone();
                })
            }),
        ),
        (
            "prefix_totals: two entries swapped",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let i = (0..r.prefix_totals.len() - 1)
                        .find(|&i| r.prefix_totals[i] != r.prefix_totals[i + 1])
                        .unwrap();
                    r.prefix_totals.swap(i, i + 1);
                })
            }),
        ),
        (
            "prefix_totals: one N_p moved to another prefix",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let i = r.prefix_totals.iter().position(|p| p[0] != "0").unwrap();
                    let k = if i == 0 { 1 } else { 0 };
                    r.prefix_totals[i][0] = add_dec(&r.prefix_totals[i][0], -1);
                    r.prefix_totals[k][0] = add_dec(&r.prefix_totals[k][0], 1);
                })
            }),
        ),
        (
            "two tasks' reports swapped (echoes intact)",
            Box::new(|c: &Ctx| {
                let mut subs = honest_subs(c);
                let (a, b) = (
                    sub_of(&c.tasks[c.j], &c.reports[c.j + 1]),
                    sub_of(&c.tasks[c.j + 1], &c.reports[c.j]),
                );
                subs[c.j] = a;
                subs[c.j + 1] = b;
                subs
            }),
        ),
        (
            "another task's report, echo forged to this task",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut other = c.reports[c.j + 1].clone();
                    other.input = r.input.clone();
                    *r = other;
                })
            }),
        ),
        (
            "report for another n_max",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut t = c.tasks[c.j].clone();
                    t.params.n_max -= 1;
                    *r = run_task(&t).unwrap();
                })
            }),
        ),
        (
            "report for another split",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut t = c.tasks[c.j].clone();
                    t.params.split += 1;
                    *r = run_task(&t).unwrap();
                })
            }),
        ),
        (
            "report for another lattice",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut t = c.tasks[c.j].clone();
                    t.params.lattice = Lattice::Sq;
                    t.input.first = 0;
                    t.input.count = t
                        .input
                        .count
                        .min(lattice_core::prefix_count(Lattice::Sq, t.params.split).unwrap());
                    *r = run_task(&t).unwrap();
                })
            }),
        ),
        (
            "truncated (budget) report marked complete",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut t = c.tasks[c.j].clone();
                    t.input.max_nodes = (r.nodes.parse::<u64>().unwrap() / 2).to_string();
                    let mut b = run_task(&t).unwrap();
                    b.input = r.input.clone();
                    b.status = Status::Complete;
                    *r = b;
                })
            }),
        ),
        (
            "truncated, prefixes_done and entries padded",
            Box::new(|c: &Ctx| {
                with_report(c, |r| {
                    let mut t = c.tasks[c.j].clone();
                    t.input.max_nodes = (r.nodes.parse::<u64>().unwrap() / 2).to_string();
                    let mut b = run_task(&t).unwrap();
                    b.input = r.input.clone();
                    b.status = Status::Complete;
                    b.prefixes_done = b.input.count;
                    b.prefix_totals
                        .resize(b.input.count as usize, ["0".into(), "0".into()]);
                    *r = b;
                })
            }),
        ),
        (
            "honest budget_exceeded report kept as final",
            Box::new(|c: &Ctx| {
                let mut subs = honest_subs(c);
                let mut t = c.tasks[c.j].clone();
                t.input.max_nodes = (c.reports[c.j].nodes.parse::<u64>().unwrap() / 2).to_string();
                subs[c.j] = sub_of(&t, &run_task(&t).unwrap());
                subs
            }),
        ),
        (
            "nodes total altered",
            Box::new(|c: &Ctx| with_report(c, |r| r.nodes = add_dec(&r.nodes, 1))),
        ),
        (
            "echo: max_nodes altered",
            Box::new(|c: &Ctx| {
                with_report(c, |r| r.input.max_nodes = add_dec(&r.input.max_nodes, -1))
            }),
        ),
        (
            "algorithm string altered",
            Box::new(|c: &Ctx| with_report(c, |r| r.algorithm = "lattice-core 0.0.9".into())),
        ),
        (
            "digest altered (text honest)",
            Box::new(|c: &Ctx| {
                let mut subs = honest_subs(c);
                let mut d = subs[c.j].digest.clone().into_bytes();
                d[0] = if d[0] == b'0' { b'1' } else { b'0' };
                subs[c.j].digest = String::from_utf8(d).unwrap();
                subs
            }),
        ),
        (
            "non-canonical JSON (one space)",
            Box::new(|c: &Ctx| {
                let mut subs = honest_subs(c);
                subs[c.j].text = subs[c.j].text.replacen(r#""status":"#, r#""status": "#, 1);
                subs[c.j].digest = sha(&subs[c.j].text);
                subs
            }),
        ),
        (
            "task list: overlapping ranges (honest reports)",
            Box::new(|c: &Ctx| {
                let mut subs = honest_subs(c);
                // One prefix earlier; one longer if the report-size cap allows, else the
                // same length (then the range also leaves its last prefix uncovered).
                let mut t = c.tasks[c.j].clone();
                t.input.first -= 1;
                if t.input.count < max_count(&t.params) {
                    t.input.count += 1;
                }
                subs[c.j] = sub_of(&t, &run_task(&t).unwrap());
                subs
            }),
        ),
        (
            "task list: gap between ranges (honest reports)",
            Box::new(|c: &Ctx| {
                let mut subs = honest_subs(c);
                let mut t = c.tasks[c.j].clone();
                t.input.count -= 1;
                subs[c.j] = sub_of(&t, &run_task(&t).unwrap());
                subs
            }),
        ),
        (
            "task list: one task missing",
            Box::new(|c: &Ctx| {
                let mut subs = honest_subs(c);
                subs.remove(c.j);
                subs
            }),
        ),
        (
            "task list: one task submitted twice",
            Box::new(|c: &Ctx| {
                let mut subs = honest_subs(c);
                subs.push(subs[c.j].clone());
                subs
            }),
        ),
    ]
}

/// The faults no single-copy check catches (spot checks aside): the table's rows are
/// constrained by the global identities only up to moment `n_max + 1 − n`, and the
/// per-prefix totals only in their sums.
const UNCAUGHT_WITH_ONE_COPY: [&str; 5] = [
    "middle row: change preserving moments 0..n_max+1-n",
    "row n_max-1: change preserving moments 0, 1, 2",
    "top row: +1, -2, +1 (count and mean kept)",
    "prefix_totals: two entries swapped",
    "prefix_totals: one N_p moved to another prefix",
];

fn run(lattice: Lattice, n_max: u32, split: u32, n_probe: u32, tasks_wanted: u64) {
    let probe = Plan::build_with_info(&PlanParams {
        lattice,
        n_max,
        split,
        n_probe,
        target: u64::MAX / 4,
        deep: 0,
    })
    .unwrap()
    .1;
    let target = u64::try_from(probe.total / u128::from(tasks_wanted)).unwrap();
    let plan = Plan::build(&PlanParams {
        lattice,
        n_max,
        split,
        n_probe,
        target,
        deep: 0,
    })
    .unwrap();
    let tasks = plan.tasks(u64::MAX).unwrap();
    let reports: Vec<Report> = tasks.iter().map(|t| run_task(t).unwrap()).collect();
    let j = tasks.len() / 2;
    assert!(tasks[j].input.count >= 3);
    let c = Ctx {
        lattice,
        n_max,
        split,
        honest_totals: reports[j].prefix_totals.clone(),
        tasks,
        reports,
        j,
        counts: fixture("a001931_sc_fixed_polycubes.txt"),
        series: fixture("a003211_sc_mean_cluster_size_series.txt"),
    };
    // The honest campaign passes everything.
    let ok = verdict(&c, &honest_subs(&c));
    assert_eq!(
        ok,
        Caught {
            spot: (0, c.tasks[j].input.count),
            ..Caught::default()
        },
        "honest campaign"
    );
    let yes = |b: bool| if b { "X" } else { "." };
    eprintln!(
        "sc n_max={n_max} split={split}: {} tasks, faulty task {j} ({} prefixes), engine {ALGORITHM}",
        c.tasks.len(),
        c.tasks[j].input.count
    );
    eprintln!(
        "| fault | envelope | internal | spot (prefixes) | 2nd copy digest | coverage | totals A(n) | identity (7), b(r) |"
    );
    eprintln!("| --- | --- | --- | --- | --- | --- | --- | --- |");
    let mut uncaught = Vec::new();
    let list = faults();
    for (name, f) in &list {
        let subs = f(&c);
        let k = verdict(&c, &subs);
        eprintln!(
            "| {name} | {} | {} | {}/{} | {} | {} | {} | {} |",
            yes(k.envelope),
            yes(k.internal),
            k.spot.0,
            k.spot.1,
            yes(k.digest),
            yes(k.coverage),
            yes(k.totals),
            yes(k.identity)
        );
        assert!(
            k.any_single_copy() || k.digest || k.spot.0 > 0,
            "{name}: nothing catches it"
        );
        if !k.any_single_copy() {
            uncaught.push(*name);
        }
    }
    assert!(list.len() >= 20);
    assert_eq!(
        uncaught, UNCAUGHT_WITH_ONE_COPY,
        "faults no single-copy check catches"
    );
}

#[test]
fn faults_fast() {
    run(Lattice::Sc, 11, 7, 9, 25);
}

#[test]
#[ignore = "long: sc n_max 14, split 8 (about 3 CPU minutes)"]
fn faults_full() {
    run(Lattice::Sc, 14, 8, 11, 150);
}
