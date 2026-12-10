//! Deterministic task planner: consecutive prefix ranges of roughly equal work.
//!
//! The work below a prefix grows with the depth `n_max − split` at very different rates
//! from prefix to prefix, so tasks of a fixed number of prefixes have very different
//! lengths. The planner estimates each prefix's work from a cheaper **probe** run (same
//! split `k`, smaller `n_probe`): the estimate is the prefix's `N_p` there, the number of
//! animals of size `n_probe` below it (the same number a report's `prefix_totals` gives,
//! so a finished campaign at `n_probe` can serve as the probe of a later one:
//! [`Plan::build_from_probe`]). It then cuts the ordered prefix list greedily: a range
//! is closed before the prefix that would take its estimate over `target`, or when it
//! holds [`max_count`] prefixes (the report-size cap). A prefix heavier than `target`
//! alone becomes its own task.
//!
//! With `deep = d > 0`, a prefix heavier than `target` is not a task: it is replaced by its
//! descendants of size `k + d`, which are a contiguous block of the size-`(k+d)` numbering
//! (the search finishes one subtree before starting the next), cut the same way with their
//! own probe estimates. Those tasks are ordinary tasks with `split = k + d`: the task and
//! report format need no new field, but a campaign then has two split values (see
//! [`crate::campaign`]).
//!
//! The plan is a pure function of `(lattice, n_max, split, n_probe, target, deep)`: the
//! probe is a deterministic enumeration (or the equal `N_p` of verified reports) and the
//! cut has no other input. It carries its
//! parameters and its SHA-256 digest is over its canonical JSON.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::task::{MAX_SPLIT, MIN_SPLIT, max_count, parse_decimal};
use crate::{ALGORITHM, Error, Input, Lattice, MAX_N, Params, Task, prefix_count, run_range};

/// What a plan is a function of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanParams {
    /// The lattice.
    pub lattice: Lattice,
    /// Largest size the campaign counts.
    pub n_max: u32,
    /// Split size `k` of the ordinary tasks.
    pub split: u32,
    /// Largest size of the probe run (`split + deep ≤ n_probe ≤ n_max`).
    pub n_probe: u32,
    /// Work per task, in probe animals (size `n_probe`).
    pub target: u64,
    /// `0`, or `1`/`2`: heavy prefixes are split again at size `split + deep`.
    pub deep: u32,
}

/// One planned task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedTask {
    /// Split size of this task (`split`, or `split + deep` for parts of a heavy prefix).
    pub split: u32,
    /// First prefix (0-based visit order at size `split`).
    pub first: u64,
    /// Number of prefixes.
    pub count: u64,
    /// Estimated work: probe animals (size `n_probe`) below the task's prefixes.
    #[serde(with = "decimal")]
    pub estimate: u64,
}

/// A plan: the parameters it was built from and the tasks, in visit order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// [`ALGORITHM`] of the engine that built it (it fixes the visit order).
    pub plan: String,
    /// Lattice.
    pub lattice: Lattice,
    /// Largest size counted.
    pub n_max: u32,
    /// Ordinary split.
    pub split: u32,
    /// Probe size.
    pub n_probe: u32,
    /// Target work per task, probe animals.
    #[serde(with = "decimal")]
    pub target: u64,
    /// Second split level for heavy prefixes (0 = none).
    pub deep: u32,
    /// The tasks in visit order.
    pub tasks: Vec<PlannedTask>,
}

/// What the probe showed, for choosing `target` and `deep` (not part of the plan).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanInfo {
    /// Probe animals below all prefixes (`A(n_probe)`).
    pub total: u128,
    /// Number of prefixes of size `split`.
    pub prefixes: u64,
    /// Index and estimate of the heaviest prefix of size `split`.
    pub heaviest_prefix: (u64, u64),
    /// Prefixes heavier than `target`.
    pub heavy_prefixes: u64,
    /// Largest estimate of a single unit that cannot be split further in this plan
    /// (a prefix at `split`, or at `split + deep` inside a heavy prefix).
    pub heaviest_unit: u64,
}

mod decimal {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(x: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&x.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        let s = String::deserialize(d)?;
        super::parse_decimal(&s).map_err(serde::de::Error::custom)
    }
}

fn invalid(s: String) -> Error {
    Error::InvalidParams(s)
}

/// Greedy cut of `weights` (prefixes `base..`) into ranges of estimate `≤ target`, at most
/// `cap` prefixes each; a single prefix over `target` is a range alone.
fn cut(
    weights: &[u64],
    base: u64,
    split: u32,
    target: u64,
    cap: u64,
    out: &mut Vec<PlannedTask>,
) -> Result<(), Error> {
    let mut cur: Option<PlannedTask> = None;
    for (j, &w) in weights.iter().enumerate() {
        let idx = base.checked_add(j as u64).ok_or(Error::Overflow)?;
        if let Some(t) = cur.take() {
            let over = t.estimate.checked_add(w).is_none_or(|s| s > target);
            if over || t.count >= cap {
                out.push(t);
            } else {
                cur = Some(t);
            }
        }
        let t = cur.get_or_insert(PlannedTask {
            split,
            first: idx,
            count: 0,
            estimate: 0,
        });
        t.count += 1;
        t.estimate = t.estimate.checked_add(w).ok_or(Error::Overflow)?;
    }
    if let Some(t) = cur {
        out.push(t);
    }
    Ok(())
}

impl PlanParams {
    fn validate(&self) -> Result<(), Error> {
        let (k, d) = (self.split, self.deep);
        if self.n_max > MAX_N {
            return Err(invalid(format!("n_max {} > {MAX_N}", self.n_max)));
        }
        if !(MIN_SPLIT..=MAX_SPLIT).contains(&k) {
            return Err(invalid(format!(
                "split {k} outside {MIN_SPLIT}..={MAX_SPLIT}"
            )));
        }
        if d > 2 {
            return Err(invalid(format!("deep {d} > 2")));
        }
        if k + d > MAX_SPLIT {
            return Err(invalid(format!("split + deep {} > {MAX_SPLIT}", k + d)));
        }
        if self.n_probe < k + d || self.n_probe > self.n_max {
            return Err(invalid(format!(
                "n_probe {} outside {}..={}",
                self.n_probe,
                k + d,
                self.n_max
            )));
        }
        if self.target == 0 {
            return Err(invalid("target must be at least 1".into()));
        }
        Ok(())
    }
}

impl Plan {
    /// Builds the plan (runs the probe: cost of enumerating to `n_probe`).
    pub fn build(p: &PlanParams) -> Result<Plan, Error> {
        Plan::build_with_info(p).map(|(plan, _)| plan)
    }

    /// [`Plan::build`], also returning what the probe showed.
    pub fn build_with_info(p: &PlanParams) -> Result<(Plan, PlanInfo), Error> {
        p.validate()?;
        let all = prefix_count(p.lattice, p.split)?;
        let weights: Vec<u64> = run_range(p.lattice, p.n_probe, p.split, 0, all, None)?
            .prefixes
            .iter()
            .map(|x| x.animals)
            .collect();
        Plan::from_weights(p, &weights)
    }

    /// The plan from given probe weights: `weights[i]` must be `N_p` of prefix `i` at
    /// `n_probe`, as in the verified reports of a complete campaign `(lattice, n_probe,
    /// split)` taken in prefix order. Gives the same plan as [`Plan::build`]. Only for
    /// `deep = 0` (the deep level needs estimates at `split + deep`, which such reports do
    /// not hold).
    pub fn build_from_probe(p: &PlanParams, weights: &[u64]) -> Result<(Plan, PlanInfo), Error> {
        p.validate()?;
        if p.deep != 0 {
            return Err(invalid("a plan from probe weights needs deep = 0".into()));
        }
        let all = prefix_count(p.lattice, p.split)?;
        if weights.len() as u64 != all {
            return Err(invalid(format!(
                "{} probe weights, {all} prefixes of size {}",
                weights.len(),
                p.split
            )));
        }
        Plan::from_weights(p, weights)
    }

    fn from_weights(p: &PlanParams, weights: &[u64]) -> Result<(Plan, PlanInfo), Error> {
        let (lat, k, d) = (p.lattice, p.split, p.deep);
        let all = weights.len() as u64;
        let cap = max_count(&Params {
            lattice: lat,
            n_max: p.n_max,
            split: k,
        });
        let mut info = PlanInfo {
            prefixes: all,
            ..PlanInfo::default()
        };
        for (i, &w) in weights.iter().enumerate() {
            info.total = info
                .total
                .checked_add(u128::from(w))
                .ok_or(Error::Overflow)?;
            if w > info.heaviest_prefix.1 {
                info.heaviest_prefix = (i as u64, w);
            }
            if w > p.target {
                info.heavy_prefixes += 1;
            }
        }
        let mut tasks = Vec::new();
        if d == 0 {
            cut(weights, 0, k, p.target, cap, &mut tasks)?;
            info.heaviest_unit = info.heaviest_prefix.1;
        } else {
            // Number of descendants of size k + d of each prefix: their blocks are
            // consecutive in that numbering.
            let desc = run_range(lat, k + d, k, 0, all, None)?;
            let deep_cap = max_count(&Params {
                lattice: lat,
                n_max: p.n_max,
                split: k + d,
            });
            let mut start = 0u64; // first descendant of prefix i at size k + d
            let mut light_from = 0usize;
            for (i, (&w, dp)) in weights.iter().zip(&desc.prefixes).enumerate() {
                let c = dp.animals;
                if w > p.target && c > 0 {
                    let light = weights.get(light_from..i).ok_or(Error::Internal("plan"))?;
                    cut(light, light_from as u64, k, p.target, cap, &mut tasks)?;
                    light_from = i + 1;
                    let sub: Vec<u64> = run_range(lat, p.n_probe, k + d, start, c, None)?
                        .prefixes
                        .iter()
                        .map(|x| x.animals)
                        .collect();
                    if let Some(&m) = sub.iter().max() {
                        info.heaviest_unit = info.heaviest_unit.max(m);
                    }
                    cut(&sub, start, k + d, p.target, deep_cap, &mut tasks)?;
                } else {
                    info.heaviest_unit = info.heaviest_unit.max(w);
                }
                start = start.checked_add(c).ok_or(Error::Overflow)?;
            }
            let light = weights.get(light_from..).ok_or(Error::Internal("plan"))?;
            cut(light, light_from as u64, k, p.target, cap, &mut tasks)?;
        }
        Ok((
            Plan {
                plan: ALGORITHM.to_string(),
                lattice: lat,
                n_max: p.n_max,
                split: k,
                n_probe: p.n_probe,
                target: p.target,
                deep: d,
                tasks,
            },
            info,
        ))
    }

    /// The canonical JSON text (fixed field order, no whitespace).
    pub fn canonical_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Lowercase hex SHA-256 of [`Plan::canonical_json`].
    pub fn digest(&self) -> String {
        Sha256::digest(self.canonical_json().as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Parses a plan, requiring its canonical form.
    pub fn from_json(text: &str) -> Result<Plan, Error> {
        let p: Plan = serde_json::from_str(text).map_err(|e| Error::Json(e.to_string()))?;
        if p.canonical_json() != text {
            return Err(Error::Json("plan is not in canonical form".into()));
        }
        Ok(p)
    }

    /// The tasks, each with node budget `max_nodes`, validated.
    pub fn tasks(&self, max_nodes: u64) -> Result<Vec<Task>, Error> {
        self.tasks
            .iter()
            .map(|t| {
                let task = Task {
                    engine: ALGORITHM.to_string(),
                    params: Params {
                        lattice: self.lattice,
                        n_max: self.n_max,
                        split: t.split,
                    },
                    input: Input {
                        first: t.first,
                        count: t.count,
                        max_nodes: max_nodes.to_string(),
                    },
                };
                task.validate()?;
                Ok(task)
            })
            .collect()
    }
}
