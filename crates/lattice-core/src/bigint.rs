//! A small signed big integer for the verifier: decimal I/O, `+`, `−`, `×`, comparison,
//! and division by a small number (identity (7) divides by `n + 1`).
//!
//! Sign and magnitude; the magnitude is little-endian limbs in base `10^9` (so decimal
//! output is direct), with no high zero limbs; zero is the empty magnitude and is never
//! negative. Limb arithmetic is in `u64`, where it cannot overflow: a limb is below
//! `10^9`, so a product plus two limbs and a carry stays below `10^18 + 3·10^9 < 2^64`.
//! Nothing here is fast; the verifier evaluates a few hundred terms.

use std::cmp::Ordering;
use std::fmt;

use crate::Error;

const BASE: u64 = 1_000_000_000;

/// A signed integer of any size.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BigInt {
    neg: bool,
    mag: Vec<u32>,
}

fn trim(mut v: Vec<u32>) -> Vec<u32> {
    while v.last() == Some(&0) {
        v.pop();
    }
    v
}

fn cmp_mag(a: &[u32], b: &[u32]) -> Ordering {
    a.len()
        .cmp(&b.len())
        .then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut out = Vec::with_capacity(long.len() + 1);
    let mut carry = 0u64;
    for (i, &x) in long.iter().enumerate() {
        let s = u64::from(x) + u64::from(short.get(i).copied().unwrap_or(0)) + carry;
        out.push((s % BASE) as u32);
        carry = s / BASE;
    }
    if carry > 0 {
        out.push(carry as u32);
    }
    out
}

/// `a − b` for `|a| ≥ |b|`.
fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0u64;
    for (i, &x) in a.iter().enumerate() {
        let y = u64::from(b.get(i).copied().unwrap_or(0)) + borrow;
        let x = u64::from(x);
        if x >= y {
            out.push((x - y) as u32);
            borrow = 0;
        } else {
            out.push((x + BASE - y) as u32);
            borrow = 1;
        }
    }
    trim(out)
}

#[allow(clippy::indexing_slicing)] // out has a.len() + b.len() limbs: i + j + 1 ≤ i + b.len()
fn mul_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let t = u64::from(out[i + j]) + u64::from(x) * u64::from(y) + carry;
            out[i + j] = (t % BASE) as u32;
            carry = t / BASE;
        }
        let mut k = i + b.len();
        while carry > 0 {
            let t = u64::from(out[k]) + carry;
            out[k] = (t % BASE) as u32;
            carry = t / BASE;
            k += 1;
        }
    }
    trim(out)
}

// Named methods taking references rather than operator overloads: every call site shows
// what is computed and nothing is moved or copied implicitly.
#[allow(clippy::should_implement_trait)]
impl BigInt {
    fn new(neg: bool, mag: Vec<u32>) -> BigInt {
        let mag = trim(mag);
        BigInt {
            neg: neg && !mag.is_empty(),
            mag,
        }
    }

    /// Zero.
    pub fn zero() -> BigInt {
        BigInt::new(false, Vec::new())
    }

    /// From an unsigned 128-bit integer.
    pub fn from_u128(mut x: u128) -> BigInt {
        let mut mag = Vec::new();
        while x > 0 {
            mag.push((x % u128::from(BASE)) as u32);
            x /= u128::from(BASE);
        }
        BigInt::new(false, mag)
    }

    /// From a signed 128-bit integer (including `i128::MIN`).
    pub fn from_i128(x: i128) -> BigInt {
        let m = BigInt::from_u128(x.unsigned_abs());
        BigInt::new(x < 0, m.mag)
    }

    /// The value as `i128`, if it fits.
    pub fn to_i128(&self) -> Option<i128> {
        let mut m: u128 = 0;
        for &l in self.mag.iter().rev() {
            m = m
                .checked_mul(u128::from(BASE))?
                .checked_add(u128::from(l))?;
        }
        if self.neg {
            0i128.checked_sub_unsigned(m)
        } else {
            i128::try_from(m).ok()
        }
    }

    /// True for values below zero.
    pub fn is_negative(&self) -> bool {
        self.neg
    }

    /// Parses `-?[1-9][0-9]*|0` exactly (no `+`, no spaces, no leading zeros, no `-0`).
    pub fn parse(s: &str) -> Result<BigInt, Error> {
        let (neg, digits) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s),
        };
        let ok = !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && (digits == "0" || !digits.starts_with('0'))
            && !(neg && digits == "0");
        if !ok {
            return Err(Error::Json(format!("not a canonical integer: {s:?}")));
        }
        let bytes = digits.as_bytes();
        let mut mag = Vec::with_capacity(bytes.len() / 9 + 1);
        for chunk in bytes.rchunks(9) {
            let mut limb = 0u32;
            for &b in chunk {
                limb = limb * 10 + u32::from(b - b'0');
            }
            mag.push(limb);
        }
        Ok(BigInt::new(neg, mag))
    }

    /// `self + other`.
    pub fn add(&self, other: &BigInt) -> BigInt {
        if self.neg == other.neg {
            return BigInt::new(self.neg, add_mag(&self.mag, &other.mag));
        }
        match cmp_mag(&self.mag, &other.mag) {
            Ordering::Equal => BigInt::zero(),
            Ordering::Greater => BigInt::new(self.neg, sub_mag(&self.mag, &other.mag)),
            Ordering::Less => BigInt::new(other.neg, sub_mag(&other.mag, &self.mag)),
        }
    }

    /// `−self`.
    pub fn neg(&self) -> BigInt {
        BigInt::new(!self.neg, self.mag.clone())
    }

    /// `self − other`.
    pub fn sub(&self, other: &BigInt) -> BigInt {
        self.add(&other.neg())
    }

    /// `self × other`.
    pub fn mul(&self, other: &BigInt) -> BigInt {
        BigInt::new(self.neg != other.neg, mul_mag(&self.mag, &other.mag))
    }

    /// Truncating division by `d > 0`: `(q, r)` with `self = q·d ± r`, `0 ≤ r < d`, the sign
    /// of `q` that of `self` (as Rust's `/` on integers) and `r` the remainder of `|self|`.
    pub fn div_rem_small(&self, d: u32) -> Result<(BigInt, u32), Error> {
        if d == 0 {
            return Err(Error::InvalidParams("division by zero".into()));
        }
        let d = u64::from(d);
        let mut q = vec![0u32; self.mag.len()];
        let mut r = 0u64;
        for (slot, &l) in q.iter_mut().zip(&self.mag).rev() {
            let cur = r * BASE + u64::from(l); // r < d ≤ 2^32: cur < 2^62
            *slot = (cur / d) as u32; // < BASE since r < d
            r = cur % d;
        }
        Ok((BigInt::new(self.neg, q), r as u32))
    }
}

impl Ord for BigInt {
    fn cmp(&self, other: &BigInt) -> Ordering {
        match (self.neg, other.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => cmp_mag(&self.mag, &other.mag),
            (true, true) => cmp_mag(&other.mag, &self.mag),
        }
    }
}

impl PartialOrd for BigInt {
    fn partial_cmp(&self, other: &BigInt) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for BigInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut it = self.mag.iter().rev();
        match it.next() {
            None => write!(f, "0"),
            Some(top) => {
                if self.neg {
                    write!(f, "-")?;
                }
                write!(f, "{top}")?;
                for l in it {
                    write!(f, "{l:09}")?;
                }
                Ok(())
            }
        }
    }
}

impl From<u64> for BigInt {
    fn from(x: u64) -> BigInt {
        BigInt::from_u128(u128::from(x))
    }
}

impl From<u128> for BigInt {
    fn from(x: u128) -> BigInt {
        BigInt::from_u128(x)
    }
}
