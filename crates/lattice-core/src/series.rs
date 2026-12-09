//! Identities that turn perimeter polynomials into checkable numbers
//! (Luther & Mertens 2011, arXiv:1106.1078, equations (7) and (20)).
//!
//! All arithmetic is checked `i128`/`u128`; an overflow is an error, never a wrapped
//! number. That is enough for the sizes one machine reaches (it was checked up to the
//! orders reported in the README); a campaign verifier summing `n = 20` tables needs
//! arbitrary precision.
//!
//! Tables are passed as rows `g[n][t]` (index 0 unused).

use crate::Error;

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

/// `Σ_t g(m, t)·C(t, j)` as `i128`.
fn moment(g: &[Vec<u128>], m: usize, j: u128) -> Result<i128, Error> {
    let mut s: i128 = 0;
    for (t, &x) in row(g, m)?.iter().enumerate() {
        if x == 0 {
            continue;
        }
        let term = x
            .checked_mul(binomial(t as u128, j)?)
            .ok_or(Error::Overflow)?;
        s = s
            .checked_add(i128::try_from(term).map_err(|_| Error::Overflow)?)
            .ok_or(Error::Overflow)?;
    }
    Ok(s)
}

fn signed(x: i128, negative: bool) -> Result<i128, Error> {
    if negative {
        x.checked_neg().ok_or(Error::Overflow)
    } else {
        Ok(x)
    }
}

/// Equation (7): `A(n+1) = (1/(n+1)) Σ_{m≤n} m Σ_t g(m,t) C(t, n+1−m) (−1)^{n−m}`,
/// from the perimeter polynomials of sizes `1..=n`. The division must be exact.
pub fn next_count(g: &[Vec<u128>], n: usize) -> Result<u128, Error> {
    let mut s: i128 = 0;
    for m in 1..=n {
        let term = moment(g, m, (n + 1 - m) as u128)?
            .checked_mul(m as i128)
            .ok_or(Error::Overflow)?;
        s = s
            .checked_add(signed(term, (n - m) % 2 == 1)?)
            .ok_or(Error::Overflow)?;
    }
    let d = (n + 1) as i128;
    if s < 0 || s % d != 0 {
        return Err(Error::Inconsistent(format!(
            "identity (7) for A({}) is not a non-negative multiple of {d}: {s}",
            n + 1
        )));
    }
    u128::try_from(s / d).map_err(|_| Error::Overflow)
}

/// Equation (20), first form: `b(r) = Σ_{n=1}^{r+1} n² Σ_t g(n,t) C(t, r+1−n) (−1)^{r+1−n}`,
/// the coefficient of `p^r` in the mean cluster size. Needs rows `1..=r+1`.
pub fn mean_cluster_coefficient(g: &[Vec<u128>], r: usize) -> Result<i128, Error> {
    let mut s: i128 = 0;
    for n in 1..=r + 1 {
        let n2 = (n * n) as i128;
        let term = moment(g, n, (r + 1 - n) as u128)?
            .checked_mul(n2)
            .ok_or(Error::Overflow)?;
        s = s
            .checked_add(signed(term, (r + 1 - n) % 2 == 1)?)
            .ok_or(Error::Overflow)?;
    }
    Ok(s)
}

/// Equation (20), second form: `b(r) = (r+1)² A(r+1) + Σ_{n=1}^{r} n² Σ_t g(n,t)
/// C(t, r+1−n) (−1)^{r+1−n}`. Needs rows `1..=r` and `A(r+1)` (e.g. from [`next_count`]).
pub fn mean_cluster_coefficient_with_count(
    g: &[Vec<u128>],
    r: usize,
    a_next: u128,
) -> Result<i128, Error> {
    let r1 = (r + 1) as i128;
    let mut s = r1
        .checked_mul(r1)
        .and_then(|x| x.checked_mul(i128::try_from(a_next).ok()?))
        .ok_or(Error::Overflow)?;
    for n in 1..=r {
        let n2 = (n * n) as i128;
        let term = moment(g, n, (r + 1 - n) as u128)?
            .checked_mul(n2)
            .ok_or(Error::Overflow)?;
        s = s
            .checked_add(signed(term, (r + 1 - n) % 2 == 1)?)
            .ok_or(Error::Overflow)?;
    }
    Ok(s)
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
