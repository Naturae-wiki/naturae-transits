//! The verifier's big integers against `i128`/`u128` on edge and random inputs, and on
//! numbers well beyond 128 bits (checked by independent residues).

use lattice_core::bigint::BigInt;
use std::cmp::Ordering;

/// splitmix64: a fixed, seedable generator for the random cases.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A random i128 with a random number of significant bits (so small and large values
    /// both appear) and a random sign.
    fn i128(&mut self) -> i128 {
        let bits = self.next() % 128;
        let raw = (u128::from(self.next()) << 64) | u128::from(self.next());
        let mag = if bits == 0 { 0 } else { raw >> (128 - bits) };
        let v = mag as i128; // < 2^127
        if self.next().is_multiple_of(2) { v } else { -v }
    }
}

fn edges() -> Vec<i128> {
    let mut v = vec![
        0,
        1,
        -1,
        2,
        999_999_999,
        1_000_000_000,
        1_000_000_001,
        999_999_999_999_999_999,
        1_000_000_000_000_000_000,
        i128::from(u64::MAX),
        i128::from(u64::MAX) + 1,
        i128::from(i64::MIN),
        i128::MAX,
        i128::MIN + 1,
        i128::MIN,
        10i128.pow(38) - 1,
    ];
    for x in v.clone() {
        if x != i128::MIN {
            v.push(-x);
        }
    }
    v
}

fn b(x: i128) -> BigInt {
    BigInt::from_i128(x)
}

#[test]
fn decimal_round_trip_and_strict_parsing() {
    for x in edges() {
        let s = x.to_string();
        assert_eq!(b(x).to_string(), s);
        assert_eq!(BigInt::parse(&s).unwrap(), b(x));
        assert_eq!(BigInt::parse(&s).unwrap().to_i128(), Some(x));
    }
    assert_eq!(
        BigInt::from_u128(u128::MAX).to_string(),
        u128::MAX.to_string()
    );
    assert_eq!(BigInt::from_u128(u128::MAX).to_i128(), None);
    let long = "123456789012345678901234567890123456789012345678901234567890";
    assert_eq!(BigInt::parse(long).unwrap().to_string(), long);
    assert_eq!(
        BigInt::parse(&format!("-{long}")).unwrap().to_string(),
        format!("-{long}")
    );
    for bad in [
        "", "-", "-0", "00", "01", "+1", "1a", " 1", "1 ", "--1", "1-", "１",
    ] {
        assert!(BigInt::parse(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn edge_values_agree_with_i128() {
    let e = edges();
    for &x in &e {
        for &y in &e {
            if let Some(s) = x.checked_add(y) {
                assert_eq!(b(x).add(&b(y)), b(s), "{x} + {y}");
            }
            if let Some(d) = x.checked_sub(y) {
                assert_eq!(b(x).sub(&b(y)), b(d), "{x} - {y}");
            }
            if let Some(p) = x.checked_mul(y) {
                assert_eq!(b(x).mul(&b(y)), b(p), "{x} * {y}");
            }
            assert_eq!(b(x).cmp(&b(y)), x.cmp(&y), "{x} cmp {y}");
        }
    }
}

#[test]
fn random_values_agree_with_i128() {
    let mut r = Rng(20261210);
    for _ in 0..200_000 {
        let (x, y) = (r.i128(), r.i128());
        let (bx, by) = (b(x), b(y));
        if let Some(s) = x.checked_add(y) {
            assert_eq!(bx.add(&by), b(s), "{x} + {y}");
        }
        if let Some(d) = x.checked_sub(y) {
            assert_eq!(bx.sub(&by), b(d), "{x} - {y}");
        }
        if let Some(p) = x.checked_mul(y) {
            assert_eq!(bx.mul(&by), b(p), "{x} * {y}");
        }
        assert_eq!(bx.cmp(&by), x.cmp(&y));
        let dv = (r.next() as u32).max(1);
        let (q, rem) = bx.div_rem_small(dv).unwrap();
        // Truncating division, remainder of the magnitude (as i128 does it).
        assert_eq!(q, b(x / i128::from(dv)), "{x} / {dv}");
        assert_eq!(i128::from(rem), (x % i128::from(dv)).abs(), "{x} % {dv}");
    }
}

#[test]
fn products_beyond_128_bits() {
    // 40! and 2^200, known decimal expansions.
    let mut f = BigInt::from_u128(1);
    for k in 1..=40u128 {
        f = f.mul(&BigInt::from_u128(k));
    }
    assert_eq!(
        f.to_string(),
        "815915283247897734345611269596115894272000000000"
    );
    let mut p = BigInt::from_u128(1);
    for _ in 0..200 {
        p = p.mul(&BigInt::from_u128(2));
    }
    assert_eq!(
        p.to_string(),
        "1606938044258990275541962092341162602522202993782792835301376"
    );
    // (x·y − r) / y = x with remainder r (truncating, remainder of the magnitude).
    let x = BigInt::parse("-98765432109876543210987654321098765432109876543210").unwrap();
    let y: u32 = 4_294_967_291;
    let r = BigInt::from_u128(12345);
    let (q, rem) = x
        .mul(&BigInt::from_u128(u128::from(y)))
        .sub(&r)
        .div_rem_small(y)
        .unwrap();
    assert_eq!(q, x);
    assert_eq!(rem, 12345);
    assert!(BigInt::from_u128(7).div_rem_small(0).is_err());
    assert_eq!(x.sub(&x), BigInt::from_u128(0));
    assert!(!x.sub(&x).is_negative());
}

/// `x mod p` in `0..p` from the big integer's truncating division.
fn residue(x: &BigInt, p: u32) -> u64 {
    let (_, r) = x.div_rem_small(p).unwrap();
    let r = u64::from(r);
    if x.is_negative() && r != 0 {
        u64::from(p) - r
    } else {
        r
    }
}

/// A random big integer of up to 60 decimal digits, random sign.
fn big(r: &mut Rng) -> BigInt {
    let digits = 1 + r.next() % 60;
    let mut s = String::new();
    for i in 0..digits {
        let d = r.next() % 10;
        s.push(char::from(b'0' + if i == 0 { 1 + d % 9 } else { d } as u8));
    }
    if r.next().is_multiple_of(2) {
        s.insert(0, '-');
    }
    BigInt::parse(&s).unwrap()
}

#[test]
fn random_big_values_agree_modulo_primes() {
    let primes = [
        4_294_967_291u32,
        4_294_967_279,
        2_147_483_647,
        1_000_000_007,
        999_999_937,
    ];
    let mut r = Rng(7);
    for _ in 0..20_000 {
        let (x, y) = (big(&mut r), big(&mut r));
        for &p in &primes {
            let (a, c) = (residue(&x, p), residue(&y, p));
            let pm = u64::from(p);
            assert_eq!(residue(&x.add(&y), p), (a + c) % pm);
            assert_eq!(residue(&x.sub(&y), p), (a + pm - c) % pm);
            assert_eq!(residue(&x.mul(&y), p), a * c % pm);
        }
        // Comparison agrees with the sign of the difference.
        let d = x.sub(&y);
        let want = if d.is_negative() {
            Ordering::Less
        } else if d == BigInt::from_u128(0) {
            Ordering::Equal
        } else {
            Ordering::Greater
        };
        assert_eq!(x.cmp(&y), want);
        // Decimal round trip.
        assert_eq!(BigInt::parse(&x.to_string()).unwrap(), x);
    }
}
