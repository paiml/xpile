//! `CFrontend::parse_and_lower` maps C's `<`, `<=`, `>` and `>=` to the
//! meta-HIR operators `Lt`, `LtEq`, `Gt` and `GtEq`, and `==` and `!=` to `Eq`
//! and `NotEq`. Relational operators bind tighter than equality operators, and
//! each level folds left to right. Each operator is pinned on two different
//! operand pairs, and the `<` / `<=` pair is also checked on equal operands,
//! the boundary where the two must still differ.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{BinOp, Expr, Item};

/// Lower `int f(void) { return <body>; }` and return the returned expression.
fn returned(body: &str) -> Expr {
    let src = format!("int f(void) {{ return {body}; }}");
    let module = match CFrontend.parse_and_lower(Path::new("cmp.c"), &src) {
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
fn less_than_lowers_to_lt_on_two_operand_pairs() {
    assert_eq!(returned("3 < 4"), bin(BinOp::Lt, lit(3), lit(4)));
    assert_eq!(returned("9 < 2"), bin(BinOp::Lt, lit(9), lit(2)));
}

#[test]
fn less_equal_lowers_to_lt_eq_on_two_operand_pairs() {
    assert_eq!(returned("3 <= 4"), bin(BinOp::LtEq, lit(3), lit(4)));
    assert_eq!(returned("8 <= 3"), bin(BinOp::LtEq, lit(8), lit(3)));
}

#[test]
fn less_than_and_less_equal_differ_on_equal_operands() {
    // The boundary: `4 < 4` is false and `4 <= 4` is true, so the two must
    // stay distinct operators even when the operands are equal.
    assert_eq!(returned("4 < 4"), bin(BinOp::Lt, lit(4), lit(4)));
    assert_eq!(returned("4 <= 4"), bin(BinOp::LtEq, lit(4), lit(4)));
}

#[test]
fn greater_than_lowers_to_gt_on_two_operand_pairs() {
    assert_eq!(returned("6 > 1"), bin(BinOp::Gt, lit(6), lit(1)));
    assert_eq!(returned("2 > 7"), bin(BinOp::Gt, lit(2), lit(7)));
}

#[test]
fn greater_equal_lowers_to_gt_eq_on_two_operand_pairs() {
    assert_eq!(returned("6 >= 1"), bin(BinOp::GtEq, lit(6), lit(1)));
    assert_eq!(returned("2 >= 7"), bin(BinOp::GtEq, lit(2), lit(7)));
}

#[test]
fn equal_lowers_to_eq_on_two_operand_pairs() {
    assert_eq!(returned("5 == 5"), bin(BinOp::Eq, lit(5), lit(5)));
    assert_eq!(returned("0 == 9"), bin(BinOp::Eq, lit(0), lit(9)));
}

#[test]
fn not_equal_lowers_to_not_eq_on_two_operand_pairs() {
    assert_eq!(returned("5 != 5"), bin(BinOp::NotEq, lit(5), lit(5)));
    assert_eq!(returned("0 != 9"), bin(BinOp::NotEq, lit(0), lit(9)));
}

#[test]
fn relational_chains_fold_left_to_right() {
    // `5 > 3 >= 2` is `(5 > 3) >= 2`, and `1 < 2 <= 3` is `(1 < 2) <= 3`.
    assert_eq!(
        returned("5 > 3 >= 2"),
        bin(BinOp::GtEq, bin(BinOp::Gt, lit(5), lit(3)), lit(2))
    );
    assert_eq!(
        returned("1 < 2 <= 3"),
        bin(BinOp::LtEq, bin(BinOp::Lt, lit(1), lit(2)), lit(3))
    );
}

#[test]
fn equality_chains_fold_left_to_right() {
    // `1 == 1 != 0` is `(1 == 1) != 0`, not `1 == (1 != 0)`.
    assert_eq!(
        returned("1 == 1 != 0"),
        bin(BinOp::NotEq, bin(BinOp::Eq, lit(1), lit(1)), lit(0))
    );
}

#[test]
fn relational_binds_tighter_than_equality() {
    // `1 < 2 == 3 < 4` is `(1 < 2) == (3 < 4)`: the equality is the outer op.
    assert_eq!(
        returned("1 < 2 == 3 < 4"),
        bin(
            BinOp::Eq,
            bin(BinOp::Lt, lit(1), lit(2)),
            bin(BinOp::Lt, lit(3), lit(4))
        )
    );
    // `1 == 2 < 3` is `1 == (2 < 3)`, with the relational on the right.
    assert_eq!(
        returned("1 == 2 < 3"),
        bin(BinOp::Eq, lit(1), bin(BinOp::Lt, lit(2), lit(3)))
    );
}
