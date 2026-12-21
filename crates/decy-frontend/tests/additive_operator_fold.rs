//! `CFrontend::parse_and_lower` maps C's `+` and `-` to the meta-HIR operators
//! `Add` and `Sub`, and folds a run of them left to right at one precedence
//! level. The existing shift tests only use one additive operator at a time,
//! so the fold direction and the operator mapping are pinned here on chains
//! of two different operand sets.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{BinOp, Expr, Item};

/// Lower `int f(void) { return <body>; }` and return the returned expression.
fn returned(body: &str) -> Expr {
    let src = format!("int f(void) {{ return {body}; }}");
    let module = match CFrontend.parse_and_lower(Path::new("add.c"), &src) {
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
fn plus_lowers_to_add_on_two_operand_pairs() {
    assert_eq!(returned("9 + 4"), bin(BinOp::Add, lit(9), lit(4)));
    assert_eq!(returned("13 + 21"), bin(BinOp::Add, lit(13), lit(21)));
}

#[test]
fn minus_lowers_to_sub_on_two_operand_pairs() {
    assert_eq!(returned("15 - 6"), bin(BinOp::Sub, lit(15), lit(6)));
    assert_eq!(returned("8 - 11"), bin(BinOp::Sub, lit(8), lit(11)));
}

#[test]
fn subtraction_chains_fold_left_to_right() {
    // `10 - 3 - 2` is `(10 - 3) - 2`, not `10 - (3 - 2)` (which is 9, not 5).
    assert_eq!(
        returned("10 - 3 - 2"),
        bin(BinOp::Sub, bin(BinOp::Sub, lit(10), lit(3)), lit(2))
    );
    // `20 - 5 - 4` is `(20 - 5) - 4`.
    assert_eq!(
        returned("20 - 5 - 4"),
        bin(BinOp::Sub, bin(BinOp::Sub, lit(20), lit(5)), lit(4))
    );
}

#[test]
fn mixed_additive_chains_fold_left_to_right() {
    // `12 - 4 + 3` is `(12 - 4) + 3`, and `7 + 9 - 2` is `(7 + 9) - 2`.
    assert_eq!(
        returned("12 - 4 + 3"),
        bin(BinOp::Add, bin(BinOp::Sub, lit(12), lit(4)), lit(3))
    );
    assert_eq!(
        returned("7 + 9 - 2"),
        bin(BinOp::Sub, bin(BinOp::Add, lit(7), lit(9)), lit(2))
    );
}

#[test]
fn additive_chain_keeps_every_operand_in_order() {
    // `1 + 2 + 3 + 4` is `((1 + 2) + 3) + 4`: each operator takes the whole
    // sum so far as its left operand and the next literal as its right.
    assert_eq!(
        returned("1 + 2 + 3 + 4"),
        bin(
            BinOp::Add,
            bin(BinOp::Add, bin(BinOp::Add, lit(1), lit(2)), lit(3)),
            lit(4)
        )
    );
}
