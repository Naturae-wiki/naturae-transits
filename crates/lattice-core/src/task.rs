//! The volunteer task and its result, as canonical JSON.
//!
//! A task (proposal, "Che cos'è un compito"):
//!
//! ```json
//! {"engine":"lattice-core 0.1.0",
//!  "params":{"lattice":"sc","n_max":20,"split":10},
//!  "input":{"first":4812331,"count":160,"max_nodes":"900000000000"}}
//! ```
//!
//! means: count, by size and perimeter, every animal of size `split..=n_max` descending
//! from the prefixes `first..first+count−1` (0-based, in visit order) of size `split`.
//!
//! The report is canonical JSON (fixed field order, no whitespace, every count as a
//! decimal string) and its digest is the SHA-256 of that text:
//!
//! ```json
//! {"algorithm":"lattice-core 0.1.0","params":{...},"input":{...},"status":"complete",
//!  "prefixes_done":160,"g":[{"n":10,"t_min":24,"counts":["160","0",...]},...],
//!  "prefix_totals":[["N_p","T_p"],...],"nodes":"812345678901"}
//! ```
//!
//! `g` has one row per size `split..=n_max`; `counts[i]` is `g(n, t_min + i)`, from the
//! smallest to the largest perimeter with a nonzero count (a row with no animals is
//! `{"n":n,"t_min":0,"counts":[]}`). `prefix_totals[i]` is `[N_p, T_p]` for the `i`-th
//! prefix: the number of animals of size `n_max` in its subtree and the sum of their
//! perimeters. `nodes` is the number of animals counted, `Σ_{n,t} g(n,t)`.
//!
//! `status` is `complete` or `budget_exceeded`. A run that would count more than
//! `max_nodes` animals stops; its report then covers exactly the first `prefixes_done`
//! prefixes (whole subtrees only), so it is never a wrong table, only a shorter one, and
//! the coordinator can reissue the rest.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{ALGORITHM, Error, Lattice, MAX_N, engine};

/// Smallest split size a task may use.
pub const MIN_SPLIT: u32 = 6;
/// Largest split size a task may use.
pub const MAX_SPLIT: u32 = 12;
/// Largest number of prefixes in one task.
pub const MAX_COUNT: u64 = 1_000_000;

/// Run parameters, shared by every task of a campaign.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// The lattice.
    pub lattice: Lattice,
    /// Largest animal size counted.
    pub n_max: u32,
    /// Size of the prefixes the work is split on.
    pub split: u32,
}

/// What one task covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// First prefix (0-based visit order).
    pub first: u64,
    /// Number of prefixes.
    pub count: u64,
    /// Node budget, as a decimal string.
    pub max_nodes: String,
}

/// A task as the coordinator sends it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    /// Must equal [`ALGORITHM`].
    pub engine: String,
    /// Campaign parameters.
    pub params: Params,
    /// This task's range.
    pub input: Input,
}

/// Whether the run finished its whole range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    /// Every prefix of the range was enumerated.
    #[serde(rename = "complete")]
    Complete,
    /// The node budget stopped the run after `prefixes_done` prefixes.
    #[serde(rename = "budget_exceeded")]
    BudgetExceeded,
}

/// One row of the table: `g(n, t_min + i) = counts[i]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// Animal size.
    pub n: u32,
    /// Perimeter of `counts[0]`.
    pub t_min: u32,
    /// Counts as decimal strings.
    pub counts: Vec<String>,
}

/// The result of a task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// [`ALGORITHM`].
    pub algorithm: String,
    /// Echo of the task's parameters.
    pub params: Params,
    /// Echo of the task's input.
    pub input: Input,
    /// Complete or stopped by the budget.
    pub status: Status,
    /// Prefixes whose subtrees are in `g` (equals `count` when complete).
    pub prefixes_done: u64,
    /// `g(n, t)` for `n = split..=n_max`.
    pub g: Vec<Row>,
    /// `[N_p, T_p]` per completed prefix.
    pub prefix_totals: Vec<[String; 2]>,
    /// Animals counted, `Σ g`.
    pub nodes: String,
}

/// Parses a non-negative decimal string strictly: digits only, no sign, no leading zero.
pub fn parse_decimal(s: &str) -> Result<u64, Error> {
    let ok =
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'));
    if !ok {
        return Err(Error::Json(format!(
            "not a canonical decimal string: {s:?}"
        )));
    }
    s.parse::<u64>()
        .map_err(|_| Error::Json(format!("decimal string out of range: {s:?}")))
}

fn parse_decimal_u128(s: &str) -> Result<u128, Error> {
    parse_decimal(s).map(u128::from)
}

impl Task {
    /// Parses a task and checks every limit.
    pub fn from_json(text: &str) -> Result<Task, Error> {
        let task: Task = serde_json::from_str(text).map_err(|e| Error::Json(e.to_string()))?;
        task.validate()?;
        Ok(task)
    }

    /// The task as canonical JSON.
    pub fn canonical_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Checks the limits of the proposal: known engine, `n_max ≤ 24`,
    /// `6 ≤ split ≤ 12`, `split ≤ n_max`, `1 ≤ count ≤ 10^6`, `max_nodes` a decimal string.
    pub fn validate(&self) -> Result<u64, Error> {
        if self.engine != ALGORITHM {
            return Err(Error::InvalidParams(format!(
                "engine {:?}, this is {ALGORITHM:?}",
                self.engine
            )));
        }
        let p = &self.params;
        if p.n_max > MAX_N {
            return Err(Error::InvalidParams(format!("n_max {} > {MAX_N}", p.n_max)));
        }
        if !(MIN_SPLIT..=MAX_SPLIT).contains(&p.split) {
            return Err(Error::InvalidParams(format!(
                "split {} outside {MIN_SPLIT}..={MAX_SPLIT}",
                p.split
            )));
        }
        if p.split > p.n_max {
            return Err(Error::InvalidParams(format!(
                "split {} > n_max {}",
                p.split, p.n_max
            )));
        }
        let i = &self.input;
        if i.count == 0 || i.count > MAX_COUNT {
            return Err(Error::InvalidParams(format!(
                "count {} outside 1..={MAX_COUNT}",
                i.count
            )));
        }
        i.first.checked_add(i.count).ok_or(Error::Overflow)?;
        parse_decimal(&i.max_nodes)
    }
}

/// Runs a task and builds its report.
pub fn run_task(task: &Task) -> Result<Report, Error> {
    let max_nodes = task.validate()?;
    let p = &task.params;
    let run = engine::run_range(
        p.lattice,
        p.n_max,
        p.split,
        task.input.first,
        task.input.count,
        Some(max_nodes),
    )?;
    let mut g = Vec::new();
    for n in p.split..=p.n_max {
        let row = run.table.row(n);
        let lo = row.iter().position(|&x| x != 0);
        let hi = row.iter().rposition(|&x| x != 0);
        g.push(match (lo, hi) {
            (Some(lo), Some(hi)) => Row {
                n,
                t_min: u32::try_from(lo).map_err(|_| Error::Overflow)?,
                counts: row
                    .get(lo..=hi)
                    .unwrap_or(&[])
                    .iter()
                    .map(u64::to_string)
                    .collect(),
            },
            _ => Row {
                n,
                t_min: 0,
                counts: Vec::new(),
            },
        });
    }
    Ok(Report {
        algorithm: ALGORITHM.to_string(),
        params: p.clone(),
        input: task.input.clone(),
        status: if run.complete {
            Status::Complete
        } else {
            Status::BudgetExceeded
        },
        prefixes_done: run.prefixes.len() as u64,
        g,
        prefix_totals: run
            .prefixes
            .iter()
            .map(|x| [x.animals.to_string(), x.perimeter_sum.to_string()])
            .collect(),
        nodes: run.nodes.to_string(),
    })
}

fn bad(s: String) -> Error {
    Error::Inconsistent(s)
}

impl Report {
    /// The canonical JSON text (what is digested and sent).
    pub fn canonical_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Lowercase hex SHA-256 of [`Report::canonical_json`].
    pub fn digest(&self) -> String {
        Sha256::digest(self.canonical_json().as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Parses a report and requires the text to be exactly its canonical form.
    pub fn from_json(text: &str) -> Result<Report, Error> {
        let r: Report = serde_json::from_str(text).map_err(|e| Error::Json(e.to_string()))?;
        if r.canonical_json() != text {
            return Err(Error::Json("report is not in canonical form".into()));
        }
        Ok(r)
    }

    /// The table as rows `[n][t]` (`n = 0..=n_max`, rows below `split` empty), checked.
    pub fn table(&self) -> Result<Vec<Vec<u128>>, Error> {
        let mut rows = vec![Vec::new(); self.params.n_max as usize + 1];
        for r in &self.g {
            let slot = rows
                .get_mut(r.n as usize)
                .ok_or_else(|| bad(format!("row n = {} outside the table", r.n)))?;
            let mut v = vec![0u128; r.t_min as usize];
            for c in &r.counts {
                v.push(parse_decimal_u128(c)?);
            }
            *slot = v;
        }
        Ok(rows)
    }

    /// The checks a verifier can make without enumerating anything: echo of the
    /// parameters, row layout, `Σ_t g(split, t) = prefixes_done`, `Σ g = nodes`,
    /// `Σ N_p = Σ_t g(n_max, t)`, `Σ T_p = Σ_t t·g(n_max, t)`, status versus count.
    pub fn check_internal(&self, task: &Task) -> Result<(), Error> {
        if self.algorithm != ALGORITHM {
            return Err(bad(format!("algorithm {:?}", self.algorithm)));
        }
        if self.params != task.params || self.input != task.input {
            return Err(bad("params or input differ from the task".into()));
        }
        task.validate()?;
        let (split, n_max) = (self.params.split, self.params.n_max);
        match self.status {
            Status::Complete if self.prefixes_done != self.input.count => {
                return Err(bad("complete but prefixes_done != count".into()));
            }
            Status::BudgetExceeded if self.prefixes_done >= self.input.count => {
                return Err(bad("budget_exceeded but every prefix done".into()));
            }
            _ => {}
        }
        if self.prefix_totals.len() as u64 != self.prefixes_done {
            return Err(bad("prefix_totals length != prefixes_done".into()));
        }
        let ns: Vec<u32> = self.g.iter().map(|r| r.n).collect();
        let want: Vec<u32> = (split..=n_max).collect();
        if ns != want {
            return Err(bad(format!("rows {ns:?}, expected {split}..={n_max}")));
        }
        let max_t = self.params.lattice.max_perimeter(n_max);
        let mut nodes: u128 = 0;
        let mut top_count: u128 = 0;
        let mut top_tsum: u128 = 0;
        for r in &self.g {
            let first = r.counts.first().map(String::as_str);
            let last = r.counts.last().map(String::as_str);
            if first == Some("0") || last == Some("0") {
                return Err(bad(format!("row {} not trimmed", r.n)));
            }
            if r.counts.is_empty() && r.t_min != 0 {
                return Err(bad(format!("empty row {} with t_min", r.n)));
            }
            let mut row_total: u128 = 0;
            for (i, c) in r.counts.iter().enumerate() {
                let x = parse_decimal_u128(c)?;
                let t = u128::from(r.t_min) + i as u128;
                if t > u128::from(max_t) {
                    return Err(bad(format!("perimeter {t} too large at n = {}", r.n)));
                }
                row_total = row_total.checked_add(x).ok_or(Error::Overflow)?;
                if r.n == n_max {
                    top_tsum = x
                        .checked_mul(t)
                        .and_then(|y| y.checked_add(top_tsum))
                        .ok_or(Error::Overflow)?;
                }
            }
            if r.n == split && row_total != u128::from(self.prefixes_done) {
                return Err(bad("Σ g(split, t) != prefixes_done".into()));
            }
            if r.n == n_max {
                top_count = row_total;
            }
            nodes = nodes.checked_add(row_total).ok_or(Error::Overflow)?;
        }
        if nodes != parse_decimal_u128(&self.nodes)? {
            return Err(bad("Σ g != nodes".into()));
        }
        let (mut sn, mut st) = (0u128, 0u128);
        for [a, b] in &self.prefix_totals {
            let a = parse_decimal_u128(a)?;
            if a == 0 && n_max > split {
                return Err(bad("a prefix with no animal of size n_max".into()));
            }
            sn = sn.checked_add(a).ok_or(Error::Overflow)?;
            st = st
                .checked_add(parse_decimal_u128(b)?)
                .ok_or(Error::Overflow)?;
        }
        if sn != top_count || st != top_tsum {
            return Err(bad("prefix_totals do not add up to the n_max row".into()));
        }
        Ok(())
    }
}
