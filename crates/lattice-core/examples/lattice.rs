//! Command line for running, benchmarking and rehearsing a campaign with `lattice-core`.
//! One thread per process; parallelism, if wanted, is several processes.
//!
//! ```text
//! cargo run --release -p lattice-core --example lattice -- <command> ...
//!   enumerate <sq|sc|hc4> <n_max> [--count-only]   table g(n,t) and timing
//!   task '<task json>'                              report JSON on stdout, digest on stderr
//!   tasks <lattice> <n_max> <split> <count> [max_nodes]   one task JSON per line, all prefixes
//!   sum                                             reports on stdin → totals, identity (7), b(r)
//!   bench <lattice> <n_lo> <n_hi> <reps> [--count-only]   seconds and animals/s, min/median/max
//!   skew <lattice> <n_max> <k>                      work per prefix subtree
//!   prefixes <lattice> <k>                          the prefixes of size k in visit order
//! ```
//!
//! No floating point here either: rates and ratios are printed from integer arithmetic.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::process::ExitCode;
use std::time::Instant;

use lattice_core::series::{
    mean_cluster_coefficient, mean_cluster_coefficient_with_count, next_count,
};
use lattice_core::{
    ALGORITHM, Lattice, Report, Status, Task, count_animals, enumerate, prefix_count, run_range,
    run_task,
};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type R = Result<(), Box<dyn std::error::Error>>;

fn lat(s: &str) -> Result<Lattice, String> {
    Lattice::from_name(s).ok_or_else(|| format!("unknown lattice {s:?}"))
}

fn num<T: std::str::FromStr>(s: Option<&String>, what: &str) -> Result<T, String> {
    s.and_then(|x| x.parse().ok())
        .ok_or_else(|| format!("missing or bad {what}"))
}

/// `x / y` with two decimals, from integers.
fn ratio(x: u128, y: u128) -> String {
    if y == 0 {
        return "inf".into();
    }
    let h = x * 100 / y;
    format!("{}.{:02}", h / 100, h % 100)
}

fn run(args: &[String]) -> R {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let count_only = args.iter().any(|a| a == "--count-only");
    match cmd {
        "enumerate" => {
            let l = lat(args.get(1).map(String::as_str).unwrap_or(""))?;
            let n: u32 = num(args.get(2), "n_max")?;
            let t0 = Instant::now();
            if count_only {
                let c = count_animals(l, n)?;
                let ms = t0.elapsed().as_millis();
                for (k, a) in c.iter().enumerate().skip(1) {
                    println!("A({k}) = {a}");
                }
                eprintln!("{} ms", ms);
            } else {
                let t = enumerate(l, n)?;
                let ms = t0.elapsed().as_millis();
                for k in 1..=n {
                    let row = t.row(k);
                    let lo = row.iter().position(|&x| x != 0).unwrap_or(0);
                    let hi = row.iter().rposition(|&x| x != 0).unwrap_or(0);
                    let cells: Vec<String> = row[lo..=hi].iter().map(u64::to_string).collect();
                    println!("n={k} A={} t_min={lo} g={}", t.total(k)?, cells.join(","));
                }
                eprintln!("{} ms", ms);
            }
        }
        "task" => {
            let text = args.get(1).ok_or("missing task json")?;
            let task = Task::from_json(text)?;
            let r = run_task(&task)?;
            println!("{}", r.canonical_json());
            eprintln!("sha256 {}", r.digest());
        }
        "tasks" => {
            let l = lat(args.get(1).map(String::as_str).unwrap_or(""))?;
            let n: u32 = num(args.get(2), "n_max")?;
            let k: u32 = num(args.get(3), "split")?;
            let c: u64 = num(args.get(4), "count")?;
            let budget = args.get(5).cloned().unwrap_or_else(|| u64::MAX.to_string());
            let p = prefix_count(l, k)?;
            let mut first = 0;
            while first < p {
                let count = c.min(p - first);
                println!(
                    r#"{{"engine":"{ALGORITHM}","params":{{"lattice":"{}","n_max":{n},"split":{k}}},"input":{{"first":{first},"count":{count},"max_nodes":"{budget}"}}}}"#,
                    l.name()
                );
                first += count;
            }
        }
        "sum" => sum_reports()?,
        "limits" => {
            let l = lat(args.get(1).map(String::as_str).unwrap_or(""))?;
            let n: u32 = num(args.get(2), "n_max")?;
            let k: u32 = num(args.get(3), "split")?;
            let params = lattice_core::Params {
                lattice: l,
                n_max: n,
                split: k,
            };
            let cap = lattice_core::task::max_count(&params);
            println!(
                "{} n_max={n} split={k} max_count={cap} worst_case_bytes(max_count)={} worst_case_bytes(1)={} limit={}",
                l.name(),
                lattice_core::task::worst_case_report_bytes(&params, cap),
                lattice_core::task::worst_case_report_bytes(&params, 1),
                lattice_core::task::MAX_REPORT_BYTES
            );
        }
        "prefixes" => {
            let l = lat(args.get(1).map(String::as_str).unwrap_or(""))?;
            let k: u32 = num(args.get(2), "k")?;
            print!(
                "{}",
                lattice_core::engine::prefix_text(&lattice_core::prefix_cells(l, k)?)
            );
        }
        "bench" => {
            let l = lat(args.get(1).map(String::as_str).unwrap_or(""))?;
            let lo: u32 = num(args.get(2), "n_lo")?;
            let hi: u32 = num(args.get(3), "n_hi")?;
            let reps: usize = num(args.get(4), "reps")?;
            println!(
                "lattice n mode reps animals min_ms median_ms max_ms animals_per_s(at median)"
            );
            for n in lo..=hi {
                let mut ms = Vec::new();
                let mut animals = 0u128;
                for _ in 0..reps {
                    let t0 = Instant::now();
                    animals = if count_only {
                        count_animals(l, n)?.iter().map(|&x| u128::from(x)).sum()
                    } else {
                        let t = enumerate(l, n)?;
                        (1..=n).map(|k| u128::from(t.total(k).unwrap_or(0))).sum()
                    };
                    ms.push(t0.elapsed().as_micros());
                }
                ms.sort_unstable();
                let med = ms[ms.len() / 2];
                println!(
                    "{} {n} {} {reps} {animals} {} {} {} {}",
                    l.name(),
                    if count_only { "count" } else { "perimeter" },
                    ms[0] / 1000,
                    med / 1000,
                    ms[ms.len() - 1] / 1000,
                    animals * 1_000_000 / med.max(1)
                );
            }
        }
        "skew" => {
            let l = lat(args.get(1).map(String::as_str).unwrap_or(""))?;
            let n: u32 = num(args.get(2), "n_max")?;
            let k: u32 = num(args.get(3), "k")?;
            let p = prefix_count(l, k)?;
            let t0 = Instant::now();
            let r = run_range(l, n, k, 0, p, None)?;
            let ms = t0.elapsed().as_millis();
            let mut w: Vec<u64> = r.prefixes.iter().map(|x| x.nodes).collect();
            w.sort_unstable();
            let total: u128 = w.iter().map(|&x| u128::from(x)).sum();
            let med = u128::from(w[w.len() / 2]);
            let max = u128::from(w[w.len() - 1]);
            let p99 = u128::from(w[w.len() * 99 / 100]);
            let top1: u128 = w[w.len() - w.len().div_ceil(100)..]
                .iter()
                .map(|&x| u128::from(x))
                .sum();
            let ones = w.iter().filter(|&&x| x == 1).count();
            println!(
                "{} n_max={n} k={k} prefixes={p} nodes={total} ms={ms} min={} median={med} mean={} p99={p99} max={max} max/median={} max/mean={} top1%share={}% leaf-only-prefixes={ones}",
                l.name(),
                w[0],
                total / w.len() as u128,
                ratio(max, med),
                ratio(max * w.len() as u128, total),
                ratio(top1 * 100, total),
            );
            // Tasks of 160 consecutive prefixes, as in the proposal's example.
            let mut chunks: Vec<u128> = r
                .prefixes
                .chunks(160)
                .map(|c| c.iter().map(|x| u128::from(x.nodes)).sum())
                .collect();
            chunks.sort_unstable();
            let cm = chunks[chunks.len() / 2];
            println!(
                "  tasks of 160 prefixes: {} tasks, min={} median={cm} max={} max/median={}",
                chunks.len(),
                chunks[0],
                chunks[chunks.len() - 1],
                ratio(chunks[chunks.len() - 1], cm)
            );
        }
        _ => {
            return Err("usage: enumerate | task | tasks | sum | bench | skew (see source)".into());
        }
    }
    Ok(())
}

/// Sums reports (one canonical JSON per line on stdin), adds the sizes below the split
/// from an unsplit run, and prints A(n), A(n_max+1) by identity (7) and b(r).
fn sum_reports() -> R {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let mut sum: Vec<Vec<u128>> = Vec::new();
    let mut params = None;
    let mut done = 0u64;
    for line in input.lines().filter(|l| !l.trim().is_empty()) {
        let r = Report::from_json(line)?;
        let task = Task {
            engine: r.algorithm.clone(),
            params: r.params.clone(),
            input: r.input.clone(),
        };
        r.check_internal(&task)?;
        if r.status != Status::Complete {
            return Err(format!("incomplete report for first={}", r.input.first).into());
        }
        if params.get_or_insert_with(|| r.params.clone()) != &r.params {
            return Err("reports from different campaigns".into());
        }
        done += r.prefixes_done;
        for (n, row) in r.table()?.iter().enumerate() {
            if sum.len() <= n {
                sum.resize(n + 1, Vec::new());
            }
            if sum[n].len() < row.len() {
                sum[n].resize(row.len(), 0);
            }
            for (t, &x) in row.iter().enumerate() {
                sum[n][t] = sum[n][t].checked_add(x).ok_or("overflow")?;
            }
        }
    }
    let p = params.ok_or("no reports")?;
    let expected = prefix_count(p.lattice, p.split)?;
    if done != expected {
        return Err(format!("reports cover {done} prefixes, {expected} exist").into());
    }
    let below = enumerate(p.lattice, p.split - 1)?.to_u128_rows();
    for (n, row) in below.iter().enumerate() {
        sum[n] = row.clone();
    }
    let mut text = String::new();
    for (n, row) in sum.iter().enumerate().skip(1) {
        let a: u128 = row.iter().sum();
        println!("A({n}) = {a}");
        let lo = row.iter().position(|&x| x != 0).unwrap_or(0);
        let hi = row.iter().rposition(|&x| x != 0).unwrap_or(0);
        let cells: Vec<String> = row[lo..=hi].iter().map(u128::to_string).collect();
        text.push_str(&format!("n={n} t_min={lo} g={}\n", cells.join(",")));
    }
    print!("{text}");
    let d: String = Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    println!("table_sha256 {d}");
    let n = p.n_max as usize;
    let a_next = next_count(&sum, n)?;
    println!("A({}) by identity (7) = {a_next}", n + 1);
    for r in 0..n {
        println!("b({r}) = {}", mean_cluster_coefficient(&sum, r)?);
    }
    println!(
        "b({n}) = {}",
        mean_cluster_coefficient_with_count(&sum, n, a_next)?
    );
    Ok(())
}
