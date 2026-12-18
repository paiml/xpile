//! Bigint runtime for xpile-generated code.
//!
//! Wraps [`num_bigint::BigInt`] as the slow-path side of the Layer-1
//! contract `C-PY-INT-ARITH` (see `contracts/py-int-arith-v1.yaml`).
//! When the frontend can prove that an arithmetic computation may
//! overflow `i64`, it lowers the function in *BigInt mode* and the
//! Rust/Ruchy backends emit `xpile_bigint::BigInt` instead of `i64` —
//! no `.checked_*().expect(...)` panics, because BigInt is unbounded
//! and matches Python `int` semantics exactly.
//!
//! Lean's `Int` is already unbounded, so the Lean backend treats
//! `Type::I64` and `Type::BigInt` identically.
//!
//! ## Why re-export rather than newtype
//!
//! Generated code is the most common consumer. A newtype would force
//! every emitted expression through `.0` or method calls; a re-export
//! lets `+`, `-`, `*`, `==`, `<` work directly on the type the user
//! sees in the generated source. Future extensions (Python-floor
//! division via `num_integer::Integer::div_floor`) will be exposed as
//! free helper functions on this module rather than method overrides.
//!
//! See also: [audit-design.md §6](../../../docs/specifications/audit-design.md)
//! for the five-whys → provable-contract pattern this runtime closes.

pub use num_bigint::BigInt;

/// Python-floor division (`a // b`) for `BigInt`. Matches the i64 path's
/// semantics — round toward negative infinity, not toward zero — so
/// generated code can stay on a single floor-div op across both modes.
/// PMAT-538: that i64 path is `checked_div` + a floor correction, NOT
/// `checked_div_euclid`; Euclidean division rounds toward negative
/// infinity only for a positive divisor, so it is not floor division.
pub fn div_floor(a: &BigInt, b: &BigInt) -> BigInt {
    use num_integer::Integer;
    a.div_floor(b)
}

/// Python-floor modulo (`a % b`) for `BigInt`. Companion to
/// [`div_floor`]; result has the sign of `b`.
pub fn mod_floor(a: &BigInt, b: &BigInt) -> BigInt {
    use num_integer::Integer;
    a.mod_floor(b)
}

/// Left shift `a << b` on `BigInt`. The exponent must be non-negative
/// and fit in `usize` (per `num-bigint`'s `Shl<usize>` impl). PMAT-026.
/// Matches Python `a << b` semantics: `b < 0` raises `ValueError`,
/// which we surface here as a panic naming the contract.
pub fn shl(a: &BigInt, b: &BigInt) -> BigInt {
    use num_traits::ToPrimitive;
    let n = b.to_usize().expect(
        "xpile: BigInt shift amount must fit in usize and be non-negative \
         (contract C-PY-INT-ARITH)",
    );
    a << n
}

/// Right shift `a >> b` on `BigInt`. Same constraints as [`shl`].
/// PMAT-026.
pub fn shr(a: &BigInt, b: &BigInt) -> BigInt {
    use num_traits::ToPrimitive;
    let n = b.to_usize().expect(
        "xpile: BigInt shift amount must fit in usize and be non-negative \
         (contract C-PY-INT-ARITH)",
    );
    a >> n
}

/// Power `a ** b` on `BigInt`. Exponent must fit in `u32` per
/// `num-bigint`'s `Pow<u32>` impl. Python `a ** b` with `b < 0`
/// returns `Float`, which v0.1.0's type lattice has no representation
/// for — surfaces here as a panic naming the contract. PMAT-026.
pub fn pow(a: &BigInt, b: &BigInt) -> BigInt {
    use num_traits::{Pow, ToPrimitive};
    let e: u32 = b.to_u32().expect(
        "xpile: BigInt exponent must fit in u32 and be non-negative \
         — Python returns Float for negative exponents which v0.1.0 \
         cannot represent (contract C-PY-INT-ARITH)",
    );
    a.clone().pow(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shl_doubles_repeatedly() {
        let a = BigInt::from(1);
        let b = BigInt::from(10);
        assert_eq!(shl(&a, &b), BigInt::from(1024));
    }

    #[test]
    fn shr_halves_repeatedly() {
        let a = BigInt::from(1024);
        let b = BigInt::from(10);
        assert_eq!(shr(&a, &b), BigInt::from(1));
    }

    #[test]
    fn pow_squares_and_cubes() {
        let two = BigInt::from(2);
        let three = BigInt::from(3);
        assert_eq!(pow(&two, &BigInt::from(10)), BigInt::from(1024));
        assert_eq!(pow(&three, &BigInt::from(5)), BigInt::from(243));
    }

    #[test]
    fn pow_handles_overflow_beyond_i64() {
        // 2^100 doesn't fit in i64; BigInt handles it natively.
        // 1267650600228229401496703205376 = 2^100
        let two = BigInt::from(2);
        let result = pow(&two, &BigInt::from(100));
        assert_eq!(result.to_string(), "1267650600228229401496703205376");
    }

    #[test]
    fn pow_keeps_the_sign_of_a_negative_base() {
        // Python: (-2) ** 3 == -8, (-3) ** 2 == 9, 0 ** 0 == 1, (-1) ** 0 == 1.
        assert_eq!(pow(&BigInt::from(-2), &BigInt::from(3)), BigInt::from(-8));
        assert_eq!(pow(&BigInt::from(-3), &BigInt::from(2)), BigInt::from(9));
        assert_eq!(pow(&BigInt::from(0), &BigInt::from(0)), BigInt::from(1));
        assert_eq!(pow(&BigInt::from(-1), &BigInt::from(0)), BigInt::from(1));
    }

    #[test]
    #[should_panic(expected = "xpile: BigInt exponent must fit in u32")]
    fn pow_panics_on_negative_exponent() {
        // Python returns a float here; the contract surfaces it as a panic.
        let _ = pow(&BigInt::from(2), &BigInt::from(-1));
    }

    #[test]
    #[should_panic(expected = "xpile: BigInt exponent must fit in u32")]
    fn pow_panics_on_exponent_beyond_u32() {
        // 2^32 does not fit in u32. Base 1 keeps the call cheap if the guard is gone.
        let _ = pow(&BigInt::from(1), &BigInt::from(u64::from(u32::MAX) + 1));
    }

    #[test]
    #[should_panic(expected = "xpile: BigInt shift amount")]
    fn shl_panics_on_negative_amount() {
        let a = BigInt::from(1);
        let b = BigInt::from(-1);
        let _ = shl(&a, &b);
    }

    #[test]
    fn div_floor_rounds_toward_negative_infinity() {
        // Python: -7 // 2 == -4, 7 // -2 == -4, -7 // -2 == 3, 7 // 2 == 3.
        let cases: [(i64, i64, i64); 4] = [(-7, 2, -4), (7, -2, -4), (-7, -2, 3), (7, 2, 3)];
        for (a, b, want) in cases {
            assert_eq!(
                div_floor(&BigInt::from(a), &BigInt::from(b)),
                BigInt::from(want),
                "{a} // {b}"
            );
        }
    }

    #[test]
    fn mod_floor_takes_the_sign_of_the_divisor() {
        // Python: -7 % 2 == 1, 7 % -2 == -1, -7 % -2 == -1, 7 % 2 == 1.
        let cases: [(i64, i64, i64); 4] = [(-7, 2, 1), (7, -2, -1), (-7, -2, -1), (7, 2, 1)];
        for (a, b, want) in cases {
            assert_eq!(
                mod_floor(&BigInt::from(a), &BigInt::from(b)),
                BigInt::from(want),
                "{a} % {b}"
            );
        }
    }

    #[test]
    #[should_panic(expected = "divide by zero")]
    fn div_floor_panics_on_zero_divisor() {
        let _ = div_floor(&BigInt::from(7), &BigInt::from(0));
    }

    #[test]
    #[should_panic(expected = "divide by zero")]
    fn mod_floor_panics_on_zero_divisor() {
        let _ = mod_floor(&BigInt::from(-7), &BigInt::from(0));
    }

    #[test]
    fn shr_of_negative_rounds_toward_negative_infinity() {
        // Python: -5 >> 1 == -3, -1 >> 10 == -1.
        assert_eq!(shr(&BigInt::from(-5), &BigInt::from(1)), BigInt::from(-3));
        assert_eq!(shr(&BigInt::from(-1), &BigInt::from(10)), BigInt::from(-1));
    }

    #[test]
    fn shl_and_shr_by_zero_are_identity() {
        // Python: -5 << 0 == -5, 7 << 0 == 7, 7 >> 0 == 7, -7 >> 0 == -7.
        let zero = BigInt::from(0);
        assert_eq!(shl(&BigInt::from(-5), &zero), BigInt::from(-5));
        assert_eq!(shl(&BigInt::from(7), &zero), BigInt::from(7));
        assert_eq!(shr(&BigInt::from(7), &zero), BigInt::from(7));
        assert_eq!(shr(&BigInt::from(-7), &zero), BigInt::from(-7));
    }

    #[test]
    #[should_panic(expected = "xpile: BigInt shift amount")]
    fn shr_panics_on_negative_amount() {
        // Python raises ValueError for a negative shift count; the contract surfaces a panic.
        let _ = shr(&BigInt::from(8), &BigInt::from(-1));
    }

    #[test]
    fn pow_at_the_u32_exponent_boundary_keeps_the_sign_of_minus_one() {
        // (-1) ** (u32::MAX) == -1 (odd exponent); (-1) ** (u32::MAX - 1) == 1 (even).
        let max = BigInt::from(u32::MAX);
        assert_eq!(pow(&BigInt::from(-1), &max), BigInt::from(-1));
        assert_eq!(
            pow(&BigInt::from(-1), &BigInt::from(u32::MAX - 1)),
            BigInt::from(1)
        );
    }

    #[test]
    fn pow_of_one_and_zero_at_the_u32_exponent_boundary() {
        // Python: 1 ** 4294967295 == 1 and 0 ** 4294967295 == 0.
        assert_eq!(
            pow(&BigInt::from(1), &BigInt::from(u32::MAX)),
            BigInt::from(1)
        );
        assert_eq!(
            pow(&BigInt::from(0), &BigInt::from(u32::MAX)),
            BigInt::from(0)
        );
    }
}
