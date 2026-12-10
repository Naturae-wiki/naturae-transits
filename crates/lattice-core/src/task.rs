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
//!
//! Size: a task may cover at most [`max_count`] prefixes, chosen so that no report that
//! passes [`Report::from_json`] can exceed [`MAX_REPORT_BYTES`] (64 KiB); the exact worst
//! case is [`worst_case_report_bytes`].

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{ALGORITHM, Error, Lattice, MAX_N, engine};

/// Smallest split size a task may use.
pub const MIN_SPLIT: u32 = 6;
/// Largest split size a task may use.
pub const MAX_SPLIT: u32 = 12;
/// Largest report text, in bytes (the coordinator's limit). Every task the engine accepts
/// has a worst-case report no larger than this ([`worst_case_report_bytes`]).
pub const MAX_REPORT_BYTES: u64 = 65_536;

/// Digits of `u64::MAX`, the longest decimal string a count can have.
const U64_DIGITS: u64 = 20;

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

fn digits(x: u64) -> u64 {
    let mut d = 1;
    let mut y = x;
    while y >= 10 {
        y /= 10;
        d += 1;
    }
    d
}

/// The exact length in bytes of the longest report text that passes [`Report::from_json`]
/// for a task with these parameters and `count` prefixes.
///
/// The longest text has status `complete` (a `budget_exceeded` report is 7 bytes longer in
/// the status but has at least one `prefix_totals` entry, 10 to 47 bytes, fewer), every
/// count, `first`, `max_nodes`, `N_p`, `T_p` and `nodes` at 20 digits (`u64::MAX` has 20),
/// and every row full: `t_min = 0` and one entry per `t = 0..=max_perimeter(n)` (a row
/// starting at `t_min ≥ 10` gains one digit and loses at least ten entries). Layout:
///
/// ```text
/// {"algorithm":"<A>","params":<P>,"input":{"first":F,"count":C,"max_nodes":"M"},
/// "status":"complete","prefixes_done":C,"g":[R,...],"prefix_totals":[E,...],"nodes":"N"}
/// R = {"n":<n>,"t_min":0,"counts":["<20 digits>",...]}   (max_perimeter(n)+1 entries, 22 bytes each, commas between)
/// E = ["<20 digits>","<20 digits>"]                        (47 bytes, commas between)
/// ```
///
/// (no whitespace). Tested against a constructed maximal report in `tests/task.rs`.
pub fn worst_case_report_bytes(params: &Params, count: u64) -> u64 {
    let params_json = serde_json::to_string(params).unwrap_or_default().len() as u64;
    let quoted = U64_DIGITS + 2;
    let mut rows = 0u64;
    for n in params.split..=params.n_max {
        let entries = u64::from(params.lattice.max_perimeter(n)) + 1;
        // {"n":  digits  ,"t_min":0,"counts":[  entries  ]}
        rows += 5 + digits(u64::from(n)) + 21 + entries * quoted + (entries - 1) + 2;
    }
    let row_count = u64::from(params.n_max.saturating_sub(params.split)) + 1;
    rows += row_count - 1; // commas between rows
    let entry = 2 * quoted + 3; // ["…","…"]
    let totals = count * entry + count.saturating_sub(1);
    let fixed = r#"{"algorithm":"","params":,"input":{"first":,"count":,"max_nodes":""},"status":"complete","prefixes_done":,"g":[],"prefix_totals":[],"nodes":""}"#.len() as u64;
    fixed
        + ALGORITHM.len() as u64
        + params_json
        + U64_DIGITS // first
        + digits(count)
        + U64_DIGITS // max_nodes
        + digits(count) // prefixes_done
        + rows
        + totals
        + U64_DIGITS // nodes
}

/// The largest `count` whose worst-case report fits [`MAX_REPORT_BYTES`] (0 if none does).
/// For `sc`: 1,167 at `n_max = 15, split = 8`; 1,099 at `n_max = 18, split = 10`; 1,020 at
/// `n_max = 20, split = 10`; the smallest cap of any valid task is 501 (`hc4`, 24, 6).
pub fn max_count(params: &Params) -> u64 {
    // worst_case_report_bytes is increasing in count: binary search on 0..=2^20.
    let (mut lo, mut hi) = (0u64, 1u64 << 20);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if worst_case_report_bytes(params, mid) <= MAX_REPORT_BYTES {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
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

    /// Checks the limits: known engine, `n_max ≤ 24`, `6 ≤ split ≤ 12`, `split ≤ n_max`,
    /// `1 ≤ count ≤ max_count(params)` (so the report always fits [`MAX_REPORT_BYTES`]),
    /// `max_nodes` a decimal string. Returns `max_nodes`.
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
        let cap = max_count(p);
        if i.count == 0 || i.count > cap {
            return Err(Error::InvalidParams(format!(
                "count {} outside 1..={cap} (report size limit)",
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

    /// Parses a report: at most [`MAX_REPORT_BYTES`] bytes, exactly its canonical form,
    /// and the right shape for its own parameters ([`Report::check_shape`]). A text that
    /// passes is never longer than [`worst_case_report_bytes`] of its task.
    pub fn from_json(text: &str) -> Result<Report, Error> {
        if text.len() as u64 > MAX_REPORT_BYTES {
            return Err(Error::Json(format!(
                "report of {} bytes, limit {MAX_REPORT_BYTES}",
                text.len()
            )));
        }
        let r: Report = serde_json::from_str(text).map_err(|e| Error::Json(e.to_string()))?;
        if r.canonical_json() != text {
            return Err(Error::Json("report is not in canonical form".into()));
        }
        r.check_shape()?;
        Ok(r)
    }

    /// What a report must satisfy whatever its numbers: known algorithm, a valid task echo
    /// (so `count ≤ max_count`), status agreeing with `prefixes_done`, one `prefix_totals`
    /// entry per prefix done, rows exactly `split..=n_max`, trimmed, within
    /// `0..=max_perimeter(n)`, and every number a canonical `u64` decimal string.
    pub fn check_shape(&self) -> Result<(), Error> {
        if self.algorithm != ALGORITHM {
            return Err(bad(format!("algorithm {:?}", self.algorithm)));
        }
        let echo = Task {
            engine: self.algorithm.clone(),
            params: self.params.clone(),
            input: self.input.clone(),
        };
        echo.validate()?;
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
        let (split, n_max) = (self.params.split, self.params.n_max);
        let ns: Vec<u32> = self.g.iter().map(|r| r.n).collect();
        let want: Vec<u32> = (split..=n_max).collect();
        if ns != want {
            return Err(bad(format!("rows {ns:?}, expected {split}..={n_max}")));
        }
        for r in &self.g {
            let first = r.counts.first().map(String::as_str);
            let last = r.counts.last().map(String::as_str);
            if first == Some("0") || last == Some("0") {
                return Err(bad(format!("row {} not trimmed", r.n)));
            }
            if r.counts.is_empty() && r.t_min != 0 {
                return Err(bad(format!("empty row {} with t_min", r.n)));
            }
            let max_t = u64::from(self.params.lattice.max_perimeter(r.n));
            let end = u64::from(r.t_min) + r.counts.len() as u64;
            if !r.counts.is_empty() && end - 1 > max_t {
                return Err(bad(format!(
                    "perimeter {} too large at n = {}",
                    end - 1,
                    r.n
                )));
            }
            for c in &r.counts {
                parse_decimal(c)?;
            }
        }
        for [a, b] in &self.prefix_totals {
            parse_decimal(a)?;
            parse_decimal(b)?;
        }
        parse_decimal(&self.nodes)?;
        Ok(())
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

    /// The checks a verifier can make without enumerating anything: the shape
    /// ([`Report::check_shape`]), echo of the task, `Σ_t g(split, t) = prefixes_done`,
    /// `Σ g = nodes`, `Σ N_p = Σ_t g(n_max, t)`, `Σ T_p = Σ_t t·g(n_max, t)`.
    pub fn check_internal(&self, task: &Task) -> Result<(), Error> {
        if self.params != task.params || self.input != task.input {
            return Err(bad("params or input differ from the task".into()));
        }
        task.validate()?;
        self.check_shape()?;
        let (split, n_max) = (self.params.split, self.params.n_max);
        let mut nodes: u128 = 0;
        let mut top_count: u128 = 0;
        let mut top_tsum: u128 = 0;
        for r in &self.g {
            let mut row_total: u128 = 0;
            for (i, c) in r.counts.iter().enumerate() {
                let x = parse_decimal_u128(c)?;
                let t = u128::from(r.t_min) + i as u128;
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
            // N_p = 0 is legitimate: a prefix whose untried set is empty has no
            // descendants in Redelmeier's tree.
            let a = parse_decimal_u128(a)?;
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
