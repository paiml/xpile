//! `CFrontend::parse_and_lower` maps C's `||` and `&&` to the meta-HIR logical
//! operators `Or` and `And`. `&&` binds tighter than `||`, both fold left to
//! right, bitwise `|` binds tighter than `&&`, and the `?:` condition takes the
//! whole `||` chain. Each operator is pinned on two different operand pairs.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{BinOp, Expr, Item};

/// Lower `int f(void) { return <body>; }` and return the returned expression.
fn returned(body: &str) -> Expr {
    let src = format!("int f(void) {{ return {body}; }}");
    let module = match CFrontend.parse_and_lower(Path::new("logic.c"), &src) {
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
fn double_pipe_lowers_to_or_on_two_operand_pairs() {
    assert_eq!(returned("1 || 0"), bin(BinOp::Or, lit(1), lit(0)));
    assert_eq!(returned("0 || 7"), bin(BinOp::Or, lit(0), lit(7)));
}

#[test]
fn double_amp_lowers_to_and_on_two_operand_pairs() {
    assert_eq!(returned("1 && 0"), bin(BinOp::And, lit(1), lit(0)));
    assert_eq!(returned("3 && 5"), bin(BinOp::And, lit(3), lit(5)));
}

#[test]
fn or_chain_folds_left_to_right() {
    // `1 || 0 || 7` is `(1 || 0) || 7`, not `1 || (0 || 7)`.
    assert_eq!(
        returned("1 || 0 || 7"),
        bin(BinOp::Or, bin(BinOp::Or, lit(1), lit(0)), lit(7))
    );
    assert_eq!(
        returned("0 || 2 || 3"),
        bin(BinOp::Or, bin(BinOp::Or, lit(0), lit(2)), lit(3))
    );
}

#[test]
fn and_chain_folds_left_to_right() {
    // `1 && 0 && 7` is `(1 && 0) && 7`, not `1 && (0 && 7)`.
    assert_eq!(
        returned("1 && 0 && 7"),
        bin(BinOp::And, bin(BinOp::And, lit(1), lit(0)), lit(7))
    );
    assert_eq!(
        returned("0 && 2 && 3"),
        bin(BinOp::And, bin(BinOp::And, lit(0), lit(2)), lit(3))
    );
}

#[test]
fn and_binds_tighter_than_or_in_both_positions() {
    // `1 || 0 && 7` is `1 || (0 && 7)`; `0 && 2 || 3` is `(0 && 2) || 3`.
    assert_eq!(
        returned("1 || 0 && 7"),
        bin(BinOp::Or, lit(1), bin(BinOp::And, lit(0), lit(7)))
    );
    assert_eq!(
        returned("0 && 2 || 3"),
        bin(BinOp::Or, bin(BinOp::And, lit(0), lit(2)), lit(3))
    );
}

#[test]
fn bitwise_or_binds_tighter_than_logical_and() {
    // `|` binds tighter than `&&`: `1 | 2 && 3` is `(1 | 2) && 3`,
    // and `2 && 3 | 1` is `2 && (3 | 1)`.
    assert_eq!(
        returned("1 | 2 && 3"),
        bin(BinOp::And, bin(BinOp::BitOr, lit(1), lit(2)), lit(3))
    );
    assert_eq!(
        returned("2 && 3 | 1"),
        bin(BinOp::And, lit(2), bin(BinOp::BitOr, lit(3), lit(1)))
    );
}

#[test]
fn logical_or_is_the_condition_of_a_conditional_expression() {
    // The `?:` condition takes the whole `||` chain, so `1 || 0 ? 5 : 6`
    // is `(1 || 0) ? 5 : 6`.
    assert_eq!(
        returned("1 || 0 ? 5 : 6"),
        Expr::IfExpr {
            cond: Box::new(bin(BinOp::Or, lit(1), lit(0))),
            then_expr: Box::new(lit(5)),
            else_expr: Box::new(lit(6)),
        }
    );
    // A longer chain is still the whole condition: `1 || 0 || 7 ? 5 : 6`
    // is `((1 || 0) || 7) ? 5 : 6`.
    assert_eq!(
        returned("1 || 0 || 7 ? 5 : 6"),
        Expr::IfExpr {
            cond: Box::new(bin(BinOp::Or, bin(BinOp::Or, lit(1), lit(0)), lit(7))),
            then_expr: Box::new(lit(5)),
            else_expr: Box::new(lit(6)),
        }
    );
    assert_eq!(
        returned("0 && 4 ? 8 : 9"),
        Expr::IfExpr {
            cond: Box::new(bin(BinOp::And, lit(0), lit(4))),
            then_expr: Box::new(lit(8)),
            else_expr: Box::new(lit(9)),
        }
    );
}
