//! The campaign verifier: coverage of the prefix ranges and the sum of the reports.
//!
//! A campaign has one split `k`, or two: `k` for ordinary tasks and `k + d` for the parts
//! of heavy prefixes ([`crate::plan`]). The prefixes of size `k` not covered by a
//! split-`k` task are the heavy ones; their descendants of size `k + d` (a contiguous
//! block per prefix) must be covered exactly by the split-`(k+d)` tasks. Every animal of
//! size `≥ k + d` then lies below exactly one task, so the rows `n ≥ k + d` of the sum are
//! the campaign's; the rows below the largest split are enumerated by the verifier itself
//! (cheap: sizes `≤ 11`).

use crate::{Error, Lattice, Report, Status, Task, enumerate, prefix_count, run_range};

/// The summed table of a campaign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignSum {
    /// Lattice.
    pub lattice: Lattice,
    /// Largest size counted.
    pub n_max: u32,
    /// The smallest split of the campaign.
    pub split: u32,
    /// The largest split (equal to `split` if there is one level).
    pub deep_split: u32,
    /// Rows `g[n][t]`, `n = 0..=n_max`: rows `< deep_split` from the verifier's own
    /// enumeration, the others summed over the reports.
    pub table: Vec<Vec<u128>>,
}

fn bad(s: String) -> Error {
    Error::Inconsistent(s)
}

/// Sorted, disjoint half-open intervals; consecutive ones merged.
fn merge(mut v: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    v.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::new();
    for (a, b) in v {
        if a == b {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 == a => last.1 = b,
            _ => out.push((a, b)),
        }
    }
    out
}

/// Sorts the ranges and checks they are disjoint; returns them as merged intervals.
fn disjoint(ranges: &[(u64, u64)], what: &str) -> Result<Vec<(u64, u64)>, Error> {
    let mut iv: Vec<(u64, u64)> = ranges
        .iter()
        .map(|&(f, c)| f.checked_add(c).map(|e| (f, e)).ok_or(Error::Overflow))
        .collect::<Result<_, _>>()?;
    iv.sort_unstable();
    for w in iv.windows(2) {
        if let [a, b] = w
            && b.0 < a.1
        {
            return Err(bad(format!(
                "{what}: ranges [{}, {}) and [{}, {}) overlap",
                a.0, a.1, b.0, b.1
            )));
        }
    }
    Ok(merge(iv))
}

/// Checks that the task ranges `(split, first, count)` cover every animal of the campaign
/// exactly once: see the module documentation.
pub fn check_coverage(lattice: Lattice, ranges: &[(u32, u64, u64)]) -> Result<(), Error> {
    let mut splits: Vec<u32> = ranges.iter().map(|r| r.0).collect();
    splits.sort_unstable();
    splits.dedup();
    let (k, kd) = match splits[..] {
        [k] => (k, k),
        [k, kd] => (k, kd),
        _ => {
            return Err(bad(format!(
                "campaign splits {splits:?}: one or two expected"
            )));
        }
    };
    let all = prefix_count(lattice, k)?;
    let base: Vec<(u64, u64)> = ranges
        .iter()
        .filter(|r| r.0 == k)
        .map(|r| (r.1, r.2))
        .collect();
    let covered = disjoint(&base, &format!("split {k}"))?;
    if covered.last().is_some_and(|l| l.1 > all) {
        return Err(bad(format!("split {k}: ranges beyond the {all} prefixes")));
    }
    // The uncovered prefixes of size k.
    let mut holes = Vec::new();
    let mut at = 0u64;
    for &(a, b) in &covered {
        if a > at {
            holes.push((at, a));
        }
        at = b;
    }
    if at < all {
        holes.push((at, all));
    }
    if kd == k {
        if let Some(h) = holes.first() {
            return Err(bad(format!(
                "split {k}: prefixes [{}, {}) not covered",
                h.0, h.1
            )));
        }
        return Ok(());
    }
    // Descendants of size kd of each prefix of size k, as consecutive blocks.
    let desc = run_range(lattice, kd, k, 0, all, None)?;
    let mut start = Vec::with_capacity(desc.prefixes.len() + 1);
    let mut s = 0u64;
    for p in &desc.prefixes {
        start.push(s);
        s = s.checked_add(p.animals).ok_or(Error::Overflow)?;
    }
    start.push(s);
    let mut want = Vec::new();
    for &(a, b) in &holes {
        let lo = start
            .get(a as usize)
            .copied()
            .ok_or(Error::Internal("coverage"))?;
        let hi = start
            .get(b as usize)
            .copied()
            .ok_or(Error::Internal("coverage"))?;
        want.push((lo, hi));
    }
    let want = merge(want);
    let deep: Vec<(u64, u64)> = ranges
        .iter()
        .filter(|r| r.0 == kd)
        .map(|r| (r.1, r.2))
        .collect();
    let got = disjoint(&deep, &format!("split {kd}"))?;
    if got != want {
        return Err(bad(format!(
            "split {kd}: ranges do not cover exactly the descendants of the {} uncovered prefixes of size {k}",
            holes.iter().map(|h| h.1 - h.0).sum::<u64>()
        )));
    }
    Ok(())
}

/// Checks every report (shape, internal sums, status `complete`, one lattice and `n_max`),
/// checks the coverage, and sums the tables.
pub fn sum_reports(reports: &[Report]) -> Result<CampaignSum, Error> {
    let first = reports.first().ok_or_else(|| bad("no reports".into()))?;
    let (lattice, n_max) = (first.params.lattice, first.params.n_max);
    let mut ranges = Vec::with_capacity(reports.len());
    for r in reports {
        let echo = Task {
            engine: r.algorithm.clone(),
            params: r.params.clone(),
            input: r.input.clone(),
        };
        r.check_internal(&echo)?;
        if r.status != Status::Complete {
            return Err(bad(format!(
                "report for split {} first {} is not complete",
                r.params.split, r.input.first
            )));
        }
        if r.params.lattice != lattice || r.params.n_max != n_max {
            return Err(bad("reports from different campaigns".into()));
        }
        ranges.push((r.params.split, r.input.first, r.input.count));
    }
    check_coverage(lattice, &ranges)?;
    let split = ranges.iter().map(|r| r.0).min().unwrap_or(0);
    let deep_split = ranges.iter().map(|r| r.0).max().unwrap_or(0);
    let mut table = vec![Vec::new(); n_max as usize + 1];
    let below = enumerate(lattice, deep_split.saturating_sub(1).max(1))?.to_u128_rows();
    for (slot, row) in table.iter_mut().zip(below) {
        *slot = row;
    }
    for r in reports {
        for (n, row) in r.table()?.iter().enumerate() {
            if (n as u32) < deep_split {
                continue;
            }
            let slot = table.get_mut(n).ok_or(Error::Internal("sum row"))?;
            if slot.len() < row.len() {
                slot.resize(row.len(), 0);
            }
            for (a, &x) in slot.iter_mut().zip(row) {
                // Each cell is a u64 and there are fewer than 2^64 reports: no overflow,
                // checked anyway.
                *a = a.checked_add(x).ok_or(Error::Overflow)?;
            }
        }
    }
    Ok(CampaignSum {
        lattice,
        n_max,
        split,
        deep_split,
        table,
    })
}
