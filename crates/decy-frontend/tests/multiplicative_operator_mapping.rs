//! `CFrontend::parse_and_lower` maps C's `*`, `/` and `%` to the meta-HIR
//! operators `Mul`, `FloorDiv` and `Mod`, and folds them left to right at one
//! precedence level. Each operator is pinned on two different operand pairs.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{BinOp, Expr, Item};

/// Lower `int f(void) { return <body>; }` and return the returned expression.
fn returned(body: &str) -> Expr {
    let src = format!("int f(void) {{ return {body}; }}");
    let module = match CFrontend.parse_and_lower(Path::new("ops.c"), &src) {
        Ok(module) => module,
        Err(e) => panic!("`{body}` must lower, got {e:?}"),
    };
    let Item::Function(f) = &module.items[0] else {
        unreachable!("the fixture is a single function")
    };
    f.body.trailing_return.clone()
}

fn bin(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    Expr::BinOp {
        op,
        lhs: Box::new(lhs),
        rhs: Box::new(rhs),
    }
}

fn lit(v: i64) -> Expr {
    Expr::LitInt(v)
}

#[test]
fn slash_lowers_to_floor_div_on_two_operand_pairs() {
    assert_eq!(returned("12 / 5"), bin(BinOp::FloorDiv, lit(12), lit(5)));
    assert_eq!(returned("9 / 4"), bin(BinOp::FloorDiv, lit(9), lit(4)));
}

#[test]
fn percent_lowers_to_mod_on_two_operand_pairs() {
    assert_eq!(returned("12 % 5"), bin(BinOp::Mod, lit(12), lit(5)));
    assert_eq!(returned("9 % 4"), bin(BinOp::Mod, lit(9), lit(4)));
}

#[test]
fn star_lowers_to_mul_on_two_operand_pairs() {
    assert_eq!(returned("3 * 4"), bin(BinOp::Mul, lit(3), lit(4)));
    assert_eq!(returned("7 * 2"), bin(BinOp::Mul, lit(7), lit(2)));
}

#[test]
fn star_slash_and_percent_share_one_level_and_fold_left_to_right() {
    // `12 / 5 % 4` is `(12 / 5) % 4`, not `12 / (5 % 4)`.
    assert_eq!(
        returned("12 / 5 % 4"),
        bin(BinOp::Mod, bin(BinOp::FloorDiv, lit(12), lit(5)), lit(4))
    );
    // `9 % 4 / 2` is `(9 % 4) / 2`.
    assert_eq!(
        returned("9 % 4 / 2"),
        bin(BinOp::FloorDiv, bin(BinOp::Mod, lit(9), lit(4)), lit(2))
    );
    // `3 * 4 / 2` is `(3 * 4) / 2`.
    assert_eq!(
        returned("3 * 4 / 2"),
        bin(BinOp::FloorDiv, bin(BinOp::Mul, lit(3), lit(4)), lit(2))
    );
}

#[test]
fn a_multiplicative_chain_ends_where_an_additive_operator_begins() {
    // The multiplicative loop stops at `+`, so the sum is `(12 / 5) + 1`.
    assert_eq!(
        returned("12 / 5 + 1"),
        bin(BinOp::Add, bin(BinOp::FloorDiv, lit(12), lit(5)), lit(1))
    );
}
