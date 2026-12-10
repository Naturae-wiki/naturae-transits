//! Identities that turn perimeter polynomials into checkable numbers
//! (Luther & Mertens 2011, arXiv:1106.1078, equations (7) and (20)).
//!
//! The sums are evaluated in [`BigInt`], so no table can make them overflow; the
//! binomials `C(t, j)` are checked `u128` (`t ≤ max_perimeter(24) = 146` on `hc4`,
//! `j ≤ 25`, far inside 128 bits; an overflow would be an error, never a wrong number).
//! The only division is the exact division by `n + 1` in (7), checked to leave no
//! remainder.
//!
//! Tables are passed as rows `g[n][t]` (index 0 unused).

use crate::Error;
use crate::bigint::BigInt;

/// Binomial coefficient `C(n, k)`, zero if `k > n`.
pub fn binomial(n: u128, k: u128) -> Result<u128, Error> {
    if k > n {
        return Ok(0);
    }
    let k = k.min(n - k);
    let mut c: u128 = 1;
    for i in 0..k {
        // C(n, i+1) = C(n, i)·(n − i)/(i + 1), exact at every step.
        c = c.checked_mul(n - i).ok_or(Error::Overflow)? / (i + 1);
    }
    Ok(c)
}

fn row(g: &[Vec<u128>], n: usize) -> Result<&[u128], Error> {
    g.get(n)
        .map(Vec::as_slice)
        .ok_or_else(|| Error::InvalidParams(format!("table has no row n = {n}")))
}

/// `Σ_t g(m, t)·C(t, j)`.
pub fn moment(g: &[Vec<u128>], m: usize, j: u128) -> Result<BigInt, Error> {
    let mut s = BigInt::zero();
    for (t, &x) in row(g, m)?.iter().enumerate() {
        if x == 0 {
            continue;
        }
        let c = binomial(t as u128, j)?;
        s = s.add(&BigInt::from(x).mul(&BigInt::from(c)));
    }
    Ok(s)
}

/// `Σ_{m=lo..=hi} w(m)·(−1)^{e(m)}·moment(m, top − m)`, the shape of (7) and (20).
fn alternating(
    g: &[Vec<u128>],
    lo: usize,
    hi: usize,
    top: usize,
    weight: impl Fn(usize) -> u128,
) -> Result<BigInt, Error> {
    let mut s = BigInt::zero();
    for m in lo..=hi {
        let j = top - m;
        let term = moment(g, m, j as u128)?.mul(&BigInt::from(weight(m)));
        s = if j % 2 == 1 {
            s.sub(&term)
        } else {
            s.add(&term)
        };
    }
    Ok(s)
}

/// The sum of (7) before the division, `Σ_{m≤n} m Σ_t g(m,t) C(t, n+1−m) (−1)^{n−m}`,
/// which equals `(n+1)·A(n+1)` for a correct table.
pub fn identity7_sum(g: &[Vec<u128>], n: usize) -> Result<BigInt, Error> {
    // (−1)^{n−m} = −(−1)^{n+1−m}.
    Ok(alternating(g, 1, n, n + 1, |m| m as u128)?.neg())
}

/// Equation (7): `A(n+1) = (1/(n+1)) Σ_{m≤n} m Σ_t g(m,t) C(t, n+1−m) (−1)^{n−m}`,
/// from the perimeter polynomials of sizes `1..=n`. The division must be exact and the
/// result non-negative.
pub fn next_count(g: &[Vec<u128>], n: usize) -> Result<BigInt, Error> {
    let s = identity7_sum(g, n)?;
    let d = u32::try_from(n + 1).map_err(|_| Error::Overflow)?;
    let (q, r) = s.div_rem_small(d)?;
    if s.is_negative() || r != 0 {
        return Err(Error::Inconsistent(format!(
            "identity (7) for A({}) is not a non-negative multiple of {d}: {s}",
            n + 1
        )));
    }
    Ok(q)
}

/// Equation (20), first form: `b(r) = Σ_{n=1}^{r+1} n² Σ_t g(n,t) C(t, r+1−n) (−1)^{r+1−n}`,
/// the coefficient of `p^r` in the mean cluster size. Needs rows `1..=r+1`.
pub fn mean_cluster_coefficient(g: &[Vec<u128>], r: usize) -> Result<BigInt, Error> {
    alternating(g, 1, r + 1, r + 1, |n| (n * n) as u128)
}

/// Equation (20), second form: `b(r) = (r+1)² A(r+1) + Σ_{n=1}^{r} n² Σ_t g(n,t)
/// C(t, r+1−n) (−1)^{r+1−n}`. Needs rows `1..=r` and `A(r+1)` (e.g. from [`next_count`]).
pub fn mean_cluster_coefficient_with_count(
    g: &[Vec<u128>],
    r: usize,
    a_next: &BigInt,
) -> Result<BigInt, Error> {
    let r1 = BigInt::from(((r + 1) * (r + 1)) as u128);
    Ok(r1
        .mul(a_next)
        .add(&alternating(g, 1, r, r + 1, |n| (n * n) as u128)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binomials() {
        assert_eq!(binomial(5, 2), Ok(10));
        assert_eq!(binomial(5, 7), Ok(0));
        assert_eq!(binomial(74, 18).map(|x| x > 0), Ok(true));
        assert_eq!(binomial(0, 0), Ok(1));
    }
}
