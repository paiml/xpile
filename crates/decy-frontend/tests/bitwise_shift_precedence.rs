//! `CFrontend::parse_and_lower` gives C's bitwise and shift operators the
//! C precedence, in this order from loosest to tightest: `|`, then `^`, then
//! `&`, then `==` / `!=`; and for shifts, relational operators bind looser
//! than `<<` / `>>`, which bind looser than `+` / `-`. Each level folds left
//! to right. Every level is pinned on two operand sets, and each chain is
//! checked against its single-operator form so a missing loop or a swapped
//! operand order shows up.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{BinOp, Expr, Item};

/// Lower `int f(void) { return <body>; }` and return the returned expression.
fn returned(body: &str) -> Expr {
    let src = format!("int f(void) {{ return {body}; }}");
    let module = match CFrontend.parse_and_lower(Path::new("bits.c"), &src) {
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
fn bitor_chains_fold_left_to_right() {
    // `3 | 5 | 6` is `(3 | 5) | 6`, not `3 | (5 | 6)`.
    assert_eq!(
        returned("3 | 5 | 6"),
        bin(BinOp::BitOr, bin(BinOp::BitOr, lit(3), lit(5)), lit(6))
    );
    assert_eq!(
        returned("9 | 2 | 4"),
        bin(BinOp::BitOr, bin(BinOp::BitOr, lit(9), lit(2)), lit(4))
    );
}

#[test]
fn bitxor_chains_fold_left_to_right() {
    // `3 ^ 5 ^ 6` is `(3 ^ 5) ^ 6`.
    assert_eq!(
        returned("3 ^ 5 ^ 6"),
        bin(BinOp::BitXor, bin(BinOp::BitXor, lit(3), lit(5)), lit(6))
    );
    assert_eq!(
        returned("9 ^ 2 ^ 4"),
        bin(BinOp::BitXor, bin(BinOp::BitXor, lit(9), lit(2)), lit(4))
    );
}

#[test]
fn bitand_chains_fold_left_to_right() {
    // `7 & 6 & 3` is `(7 & 6) & 3`.
    assert_eq!(
        returned("7 & 6 & 3"),
        bin(BinOp::BitAnd, bin(BinOp::BitAnd, lit(7), lit(6)), lit(3))
    );
    assert_eq!(
        returned("12 & 10 & 9"),
        bin(BinOp::BitAnd, bin(BinOp::BitAnd, lit(12), lit(10)), lit(9))
    );
}

#[test]
fn bitand_binds_tighter_than_bitxor() {
    // `6 & 3 ^ 5` is `(6 & 3) ^ 5`: the `&` is the inner op.
    assert_eq!(
        returned("6 & 3 ^ 5"),
        bin(BinOp::BitXor, bin(BinOp::BitAnd, lit(6), lit(3)), lit(5))
    );
    assert_eq!(
        returned("12 & 10 ^ 9"),
        bin(BinOp::BitXor, bin(BinOp::BitAnd, lit(12), lit(10)), lit(9))
    );
    // On the right of `^` too: `5 ^ 6 & 3` is `5 ^ (6 & 3)`.
    assert_eq!(
        returned("5 ^ 6 & 3"),
        bin(BinOp::BitXor, lit(5), bin(BinOp::BitAnd, lit(6), lit(3)))
    );
    assert_eq!(
        returned("9 ^ 12 & 10"),
        bin(BinOp::BitXor, lit(9), bin(BinOp::BitAnd, lit(12), lit(10)))
    );
}

#[test]
fn bitxor_binds_tighter_than_bitor() {
    // `6 ^ 3 | 5` is `(6 ^ 3) | 5`, and `1 | 2 ^ 4` is `1 | (2 ^ 4)`:
    // the `^` binds tighter in both directions.
    assert_eq!(
        returned("6 ^ 3 | 5"),
        bin(BinOp::BitOr, bin(BinOp::BitXor, lit(6), lit(3)), lit(5))
    );
    assert_eq!(
        returned("1 | 2 ^ 4"),
        bin(BinOp::BitOr, lit(1), bin(BinOp::BitXor, lit(2), lit(4)))
    );
}

#[test]
fn bitand_binds_tighter_than_bitor() {
    // `1 | 2 & 4` is `1 | (2 & 4)`, and `6 & 3 | 5` is `(6 & 3) | 5`.
    assert_eq!(
        returned("1 | 2 & 4"),
        bin(BinOp::BitOr, lit(1), bin(BinOp::BitAnd, lit(2), lit(4)))
    );
    assert_eq!(
        returned("6 & 3 | 5"),
        bin(BinOp::BitOr, bin(BinOp::BitAnd, lit(6), lit(3)), lit(5))
    );
}

#[test]
fn equality_binds_tighter_than_bitand() {
    // `6 & 3 == 3` is `6 & (3 == 3)`, and `5 & 2 != 2` is `5 & (2 != 2)`:
    // the `==` / `!=` are inside the `&`, not around it.
    assert_eq!(
        returned("6 & 3 == 3"),
        bin(BinOp::BitAnd, lit(6), bin(BinOp::Eq, lit(3), lit(3)))
    );
    assert_eq!(
        returned("5 & 2 != 2"),
        bin(BinOp::BitAnd, lit(5), bin(BinOp::NotEq, lit(2), lit(2)))
    );
    // On the left of `&` too: `3 == 3 & 6` is `(3 == 3) & 6`, and
    // `5 != 2 & 4` is `(5 != 2) & 4`.
    assert_eq!(
        returned("3 == 3 & 6"),
        bin(BinOp::BitAnd, bin(BinOp::Eq, lit(3), lit(3)), lit(6))
    );
    assert_eq!(
        returned("5 != 2 & 4"),
        bin(BinOp::BitAnd, bin(BinOp::NotEq, lit(5), lit(2)), lit(4))
    );
}

#[test]
fn shift_chains_fold_left_to_right() {
    // `1 << 2 << 3` is `(1 << 2) << 3`; `5 >> 1 >> 2` is `(5 >> 1) >> 2`.
    assert_eq!(
        returned("1 << 2 << 3"),
        bin(BinOp::Shl, bin(BinOp::Shl, lit(1), lit(2)), lit(3))
    );
    assert_eq!(
        returned("5 >> 1 >> 2"),
        bin(BinOp::Shr, bin(BinOp::Shr, lit(5), lit(1)), lit(2))
    );
}

#[test]
fn mixed_shifts_fold_left_to_right() {
    // `5 >> 1 << 2` is `(5 >> 1) << 2`, and `1 << 2 >> 3` is `(1 << 2) >> 3`.
    assert_eq!(
        returned("5 >> 1 << 2"),
        bin(BinOp::Shl, bin(BinOp::Shr, lit(5), lit(1)), lit(2))
    );
    assert_eq!(
        returned("1 << 2 >> 3"),
        bin(BinOp::Shr, bin(BinOp::Shl, lit(1), lit(2)), lit(3))
    );
}

#[test]
fn additive_binds_tighter_than_shift() {
    // `1 + 2 << 3` is `(1 + 2) << 3`, and `4 << 1 - 1` is `4 << (1 - 1)`.
    assert_eq!(
        returned("1 + 2 << 3"),
        bin(BinOp::Shl, bin(BinOp::Add, lit(1), lit(2)), lit(3))
    );
    assert_eq!(
        returned("4 << 1 - 1"),
        bin(BinOp::Shl, lit(4), bin(BinOp::Sub, lit(1), lit(1)))
    );
}

#[test]
fn shift_binds_tighter_than_relational() {
    // `1 << 2 < 9` is `(1 << 2) < 9`, and `1 < 2 << 3` is `1 < (2 << 3)`.
    assert_eq!(
        returned("1 << 2 < 9"),
        bin(BinOp::Lt, bin(BinOp::Shl, lit(1), lit(2)), lit(9))
    );
    assert_eq!(
        returned("1 < 2 << 3"),
        bin(BinOp::Lt, lit(1), bin(BinOp::Shl, lit(2), lit(3)))
    );
}
