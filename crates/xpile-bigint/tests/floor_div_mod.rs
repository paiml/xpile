//! Pins Python-floor `div_floor` and `mod_floor` on `BigInt`.
//!
//! Python `a // b` rounds toward negative infinity and `a % b` takes the
//! sign of the divisor. Truncating division (`/`, `%`) disagrees on every
//! case where the operands differ in sign, so each sign combination is
//! pinned with two different inputs.

use xpile_bigint::{div_floor, mod_floor, BigInt};

fn big(n: i64) -> BigInt {
    BigInt::from(n)
}

#[test]
fn div_floor_positive_operands() {
    assert_eq!(div_floor(&big(7), &big(2)), big(3));
    assert_eq!(div_floor(&big(10), &big(3)), big(3));
}

#[test]
fn div_floor_negative_dividend_rounds_down() {
    // -7 / 2 = -3.5, floor is -4 (truncation would give -3).
    assert_eq!(div_floor(&big(-7), &big(2)), big(-4));
    // -10 / 3 = -3.33, floor is -4.
    assert_eq!(div_floor(&big(-10), &big(3)), big(-4));
}

#[test]
fn div_floor_negative_divisor_rounds_down() {
    // 7 / -2 = -3.5, floor is -4.
    assert_eq!(div_floor(&big(7), &big(-2)), big(-4));
    // 10 / -3 = -3.33, floor is -4.
    assert_eq!(div_floor(&big(10), &big(-3)), big(-4));
}

#[test]
fn div_floor_both_negative_is_positive_floor() {
    // -7 / -2 = 3.5, floor is 3.
    assert_eq!(div_floor(&big(-7), &big(-2)), big(3));
    // -10 / -3 = 3.33, floor is 3.
    assert_eq!(div_floor(&big(-10), &big(-3)), big(3));
}

#[test]
fn div_floor_exact_boundary_one_step_each_side() {
    // Exact division: no rounding, floor equals the quotient.
    assert_eq!(div_floor(&big(-6), &big(2)), big(-3));
    // One step further negative crosses the integer boundary: -7 / 2 floors to -4.
    assert_eq!(div_floor(&big(-7), &big(2)), big(-4));
    // One step toward zero stays at -3: -5 / 2 = -2.5, floor is -3.
    assert_eq!(div_floor(&big(-5), &big(2)), big(-3));
}

#[test]
fn mod_floor_positive_operands() {
    assert_eq!(mod_floor(&big(7), &big(2)), big(1));
    assert_eq!(mod_floor(&big(10), &big(3)), big(1));
}

#[test]
fn mod_floor_negative_dividend_takes_divisor_sign() {
    // -7 mod 2 = 1 (Python), truncating remainder would be -1.
    assert_eq!(mod_floor(&big(-7), &big(2)), big(1));
    // -10 mod 3 = 2 (Python), truncating remainder would be -1.
    assert_eq!(mod_floor(&big(-10), &big(3)), big(2));
}

#[test]
fn mod_floor_negative_divisor_takes_divisor_sign() {
    // 7 mod -2 = -1 (Python), truncating remainder would be 1.
    assert_eq!(mod_floor(&big(7), &big(-2)), big(-1));
    // 10 mod -3 = -2 (Python), truncating remainder would be 1.
    assert_eq!(mod_floor(&big(10), &big(-3)), big(-2));
}

#[test]
fn mod_floor_both_negative() {
    // -7 mod -2 = -1 (Python).
    assert_eq!(mod_floor(&big(-7), &big(-2)), big(-1));
    // -10 mod -3 = -1 (Python).
    assert_eq!(mod_floor(&big(-10), &big(-3)), big(-1));
}

#[test]
fn mod_floor_exact_boundary_one_step_each_side() {
    // Exact division leaves a zero remainder.
    assert_eq!(mod_floor(&big(-6), &big(2)), big(0));
    // One step below -6 leaves remainder 1 (-7 = 2 * -4 + 1).
    assert_eq!(mod_floor(&big(-7), &big(2)), big(1));
    // One step above -6 leaves remainder 1 (-5 = 2 * -3 + 1).
    assert_eq!(mod_floor(&big(-5), &big(2)), big(1));
}

#[test]
fn floor_div_and_mod_satisfy_python_identity() {
    // a == b * (a // b) + (a % b) for every sign combination.
    let cases = [(7, 2), (-7, 2), (7, -2), (-7, -2), (10, -3), (-10, 3)];
    for (a, b) in cases {
        let q = div_floor(&big(a), &big(b));
        let r = mod_floor(&big(a), &big(b));
        assert_eq!(big(b) * q + r, big(a), "identity failed for a={a}, b={b}");
    }
}

#[test]
#[should_panic]
fn div_floor_by_zero_panics() {
    let _ = div_floor(&big(5), &big(0));
}

#[test]
#[should_panic]
fn mod_floor_by_zero_panics() {
    let _ = mod_floor(&big(5), &big(0));
}
