//! Pins the `usize` guard on the shift amount in `shl` and `shr` at its
//! upper edge. The in-crate tests cover negative amounts, zero and small
//! amounts only; nothing there reaches `usize::MAX` or one past it.
//!
//! Two of the cases pass the limit exactly, so a guard that is too strict
//! (for example one that only accepts `u32` amounts) fails them. The
//! `usize::MAX + 1` cases fail a guard that wraps or truncates the amount
//! instead of panicking.

use xpile_bigint::{shl, shr, BigInt};

fn max_amount() -> BigInt {
    BigInt::from(usize::MAX)
}

fn one_past_max_amount() -> BigInt {
    max_amount() + BigInt::from(1)
}

#[test]
fn shr_by_usize_max_rounds_a_positive_value_to_zero() {
    // Python: 5 >> (2**64 - 1) == 0. The amount equals the limit, so it is accepted.
    assert_eq!(shr(&BigInt::from(5), &max_amount()), BigInt::from(0));
}

#[test]
fn shr_by_usize_max_rounds_a_negative_value_to_minus_one() {
    // Python: -5 >> (2**64 - 1) == -1 (rounds toward negative infinity).
    // A different input from the positive case, so a hardcoded result fails one of them.
    assert_eq!(shr(&BigInt::from(-5), &max_amount()), BigInt::from(-1));
    assert_eq!(shr(&BigInt::from(-1), &max_amount()), BigInt::from(-1));
}

#[test]
fn shl_of_zero_by_usize_max_is_zero() {
    // Python: 0 << (2**64 - 1) == 0. Zero short-circuits, so no large allocation.
    assert_eq!(shl(&BigInt::from(0), &max_amount()), BigInt::from(0));
}

#[test]
#[should_panic(expected = "xpile: BigInt shift amount")]
fn shr_panics_one_past_usize_max() {
    // Python would shift by 2**64; the amount does not fit in usize, so the contract panics.
    let _ = shr(&BigInt::from(5), &one_past_max_amount());
}

#[test]
#[should_panic(expected = "xpile: BigInt shift amount")]
fn shl_panics_one_past_usize_max() {
    // Zero base: a panic here can only come from the amount guard, not from allocating the shift.
    let _ = shl(&BigInt::from(0), &one_past_max_amount());
}
