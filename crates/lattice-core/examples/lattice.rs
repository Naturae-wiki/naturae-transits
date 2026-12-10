//! Command line for running, benchmarking and rehearsing a campaign with `lattice-core`.
//! One thread per process; parallelism, if wanted, is several processes.
//!
//! ```text
//! cargo run --release -p lattice-core --example lattice -- <command> ...
//!   enumerate <sq|sc|hc4> <n_max> [--count-only]   table g(n,t) and timing
//!   task '<task json>'                              report JSON on stdout, digest on stderr
//!   tasks <lattice> <n_max> <split> <count> [max_nodes]   one task JSON per line, all prefixes
//!   sum                                             reports on stdin → totals, identity (7), b(r)
//!   plan <lattice> <n_max> <split> <n_probe> <target> [deep]   plan JSON on stdout, probe facts on stderr
//!   plan-tasks [max_nodes] < plan.json              one task JSON per line
//!   plan-from-reports <n_max> <target> < reports   plan whose probe is a verified campaign
//!   truth < reports                                  true work per unit: "split first N_p" per prefix
//!   simulate <truth> <fixed:COUNT | plan.json>       true work per task of a plan: distribution
//!   limits <lattice> <n_max> <split>                 report-size cap for these parameters
//!   bench <lattice> <n_lo> <n_hi> <reps> [--count-only] [--levels 1|2]   seconds and animals/s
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
    ALGORITHM, Lattice, Report, Task, count_animals, enumerate, prefix_count, run_range, run_task,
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
        "plan" => {
            let l = lat(args.get(1).map(String::as_str).unwrap_or(""))?;
            let pp = lattice_core::plan::PlanParams {
                lattice: l,
                n_max: num(args.get(2), "n_max")?,
                split: num(args.get(3), "split")?,
                n_probe: num(args.get(4), "n_probe")?,
                target: num(args.get(5), "target")?,
                deep: args.get(6).map_or(Ok(0), |_| num(args.get(6), "deep"))?,
            };
            let t0 = Instant::now();
            let (plan, info) = lattice_core::plan::Plan::build_with_info(&pp)?;
            let ms = t0.elapsed().as_millis();
            println!("{}", plan.canonical_json());
            let mut est: Vec<u64> = plan.tasks.iter().map(|t| t.estimate).collect();
            est.sort_unstable();
            let q = |p: usize| est[(est.len() - 1) * p / 100];
            eprintln!(
                "plan sha256 {} tasks={} probe_total={} prefixes={} heaviest_prefix=#{} est={} ({}x target) heavy_prefixes={} heaviest_unit={} ({}x target) est_per_task min={} median={} p95={} max={} build_ms={ms}",
                plan.digest(),
                plan.tasks.len(),
                info.total,
                info.prefixes,
                info.heaviest_prefix.0,
                info.heaviest_prefix.1,
                ratio(u128::from(info.heaviest_prefix.1), u128::from(pp.target)),
                info.heavy_prefixes,
                info.heaviest_unit,
                ratio(u128::from(info.heaviest_unit), u128::from(pp.target)),
                est[0],
                q(50),
                q(95),
                est[est.len() - 1],
            );
        }
        "plan-from-reports" => {
            let n_max: u32 = num(args.get(1), "n_max")?;
            let target: u64 = num(args.get(2), "target")?;
            let mut input = String::new();
            std::io::stdin().read_to_string(&mut input)?;
            let mut reports = Vec::new();
            for line in input.lines().filter(|l| !l.trim().is_empty()) {
                reports.push(Report::from_json(line)?);
            }
            // Full verification of the probe campaign first (shape, sums, coverage).
            let c = lattice_core::campaign::sum_reports(&reports)?;
            if c.split != c.deep_split {
                return Err("the probe campaign must have one split".into());
            }
            reports.sort_by_key(|r| r.input.first);
            let mut weights = Vec::new();
            for r in &reports {
                for [n_p, _] in &r.prefix_totals {
                    weights.push(lattice_core::task::parse_decimal(n_p)?);
                }
            }
            let pp = lattice_core::plan::PlanParams {
                lattice: c.lattice,
                n_max,
                split: c.split,
                n_probe: c.n_max,
                target,
                deep: 0,
            };
            let (plan, info) = lattice_core::plan::Plan::build_from_probe(&pp, &weights)?;
            println!("{}", plan.canonical_json());
            eprintln!(
                "plan sha256 {} tasks={} probe_total={} heaviest_prefix=#{} est={} ({}x target)",
                plan.digest(),
                plan.tasks.len(),
                info.total,
                info.heaviest_prefix.0,
                info.heaviest_prefix.1,
                ratio(u128::from(info.heaviest_prefix.1), u128::from(target)),
            );
        }
        "plan-tasks" => {
            let budget: u64 = args
                .get(1)
                .map_or(Ok(u64::MAX), |_| num(args.get(1), "max_nodes"))?;
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            let plan = lattice_core::plan::Plan::from_json(text.trim_end())?;
            for t in plan.tasks(budget)? {
                println!("{}", t.canonical_json());
            }
        }
        "truth" => {
            let mut input = String::new();
            std::io::stdin().read_to_string(&mut input)?;
            let mut reports = Vec::new();
            for line in input.lines().filter(|l| !l.trim().is_empty()) {
                reports.push(Report::from_json(line)?);
            }
            reports.sort_by_key(|r| (r.params.split, r.input.first));
            for r in &reports {
                for (i, [a, _]) in r.prefix_totals.iter().enumerate() {
                    println!("{} {} {a}", r.params.split, r.input.first + i as u64);
                }
            }
        }
        "simulate" => simulate(args)?,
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
            let levels: u32 = match args.iter().position(|a| a == "--levels") {
                Some(i) => num(args.get(i + 1), "levels")?,
                None => lattice_core::engine::BULK_LEVELS,
            };
            println!("levels {levels}");
            println!(
                "lattice n mode reps animals min_ms median_ms max_ms animals_per_s(at median)"
            );
            for n in lo..=hi {
                let mut ms = Vec::new();
                let mut animals = 0u128;
                for _ in 0..reps {
                    let t0 = Instant::now();
                    animals = if count_only {
                        lattice_core::engine::count_animals_levels(l, n, levels)?
                            .iter()
                            .map(|&x| u128::from(x))
                            .sum()
                    } else {
                        let t =
                            lattice_core::engine::run_range_levels(l, n, 1, 0, 1, None, levels)?
                                .table;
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

/// True work (`N_p`, animals of size `n_max`) per task of a plan, from a `truth` file.
/// For a plan with heavy prefixes the truth file must come from the same plan's reports;
/// `fixed:COUNT` plans use the base split only (the deep units are added up per prefix).
fn simulate(args: &[String]) -> R {
    let truth_text = std::fs::read_to_string(args.get(1).ok_or("missing truth file")?)?;
    let mut units: std::collections::BTreeMap<(u32, u64), u128> = Default::default();
    for line in truth_text.lines() {
        let mut it = line.split_whitespace();
        let s: u32 = num(it.next().map(str::to_string).as_ref(), "split")?;
        let f: u64 = num(it.next().map(str::to_string).as_ref(), "index")?;
        let w: u128 = num(it.next().map(str::to_string).as_ref(), "N_p")?;
        units.insert((s, f), w);
    }
    let base = units.keys().map(|k| k.0).min().ok_or("empty truth")?;
    let how = args.get(2).ok_or("missing plan")?;
    let mut work: Vec<u128> = Vec::new();
    if let Some(c) = how.strip_prefix("fixed:") {
        let c: u64 = c.parse()?;
        // Per base prefix: its own N_p, or the sum of its deep units (they follow in order).
        let base_units: Vec<u128> = if units.keys().any(|k| k.0 != base) {
            return Err("fixed: needs a truth file with one split".into());
        } else {
            units.values().copied().collect()
        };
        for ch in base_units.chunks(c as usize) {
            work.push(ch.iter().sum());
        }
    } else {
        let plan = lattice_core::plan::Plan::from_json(std::fs::read_to_string(how)?.trim_end())?;
        for t in &plan.tasks {
            let mut w = 0u128;
            for i in t.first..t.first + t.count {
                w += units.get(&(t.split, i)).ok_or("truth misses a unit")?;
            }
            work.push(w);
        }
    }
    let total: u128 = work.iter().sum();
    let mean = total / work.len() as u128;
    let mut s = work.clone();
    s.sort_unstable();
    let q = |p: usize| s[(s.len() - 1) * p / 100];
    println!(
        "tasks={} total_N={total} min={} median={} p95={} max={} max/median={} max/mean={} p95/median={}",
        s.len(),
        s[0],
        q(50),
        q(95),
        s[s.len() - 1],
        ratio(s[s.len() - 1], q(50)),
        ratio(s[s.len() - 1], mean),
        ratio(q(95), q(50)),
    );
    Ok(())
}

/// Sums reports (one canonical JSON per line on stdin) with the campaign verifier (shape,
/// internal sums, coverage, one or two split levels), and prints A(n), the table and its
/// digest, A(n_max+1) by identity (7) and b(r).
fn sum_reports() -> R {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let mut reports = Vec::new();
    for line in input.lines().filter(|l| !l.trim().is_empty()) {
        reports.push(Report::from_json(line)?);
    }
    let c = lattice_core::campaign::sum_reports(&reports)?;
    let sum = c.table;
    let p = lattice_core::Params {
        lattice: c.lattice,
        n_max: c.n_max,
        split: c.split,
    };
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
        mean_cluster_coefficient_with_count(&sum, n, &a_next)?
    );
    Ok(())
}
