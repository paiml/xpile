//! `CFrontend::parse_and_lower` maps C's prefix `-` to the meta-HIR unary
//! `Neg`. Negation nests (`- -3`), binds to the operand it is written against
//! (`-a`), and in binary position stays the subtraction `BinOp::Sub`. Each
//! shape is pinned on two different inputs.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{BinOp, Expr, Item, UnOp};

/// Lower `int f(void) { return <body>; }` and return the returned expression.
fn returned(body: &str) -> Expr {
    let src = format!("int f(void) {{ return {body}; }}");
    let module = match CFrontend.parse_and_lower(Path::new("negate.c"), &src) {
        Ok(module) => module,
        Err(e) => panic!("`{body}` must lower, got {e:?}"),
    };
    let Item::Function(f) = &module.items[0] else {
        unreachable!("the fixture is a single function")
    };
    f.body.trailing_return.clone()
}

fn unop(op: UnOp, operand: Expr) -> Expr {
    Expr::UnOp {
        op,
        operand: Box::new(operand),
    }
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
fn prefix_minus_lowers_to_neg_on_two_literals() {
    assert_eq!(returned("-7"), unop(UnOp::Neg, lit(7)));
    assert_eq!(returned("-42"), unop(UnOp::Neg, lit(42)));
}

#[test]
fn prefix_minus_applies_to_an_identifier_operand() {
    assert_eq!(
        returned("-a"),
        unop(UnOp::Neg, Expr::Ident("a".to_string()))
    );
    assert_eq!(
        returned("-count"),
        unop(UnOp::Neg, Expr::Ident("count".to_string()))
    );
}

#[test]
fn double_minus_nests_two_negations() {
    // `- -3` is `Neg(Neg(3))`, not a single `Neg` or a literal `3`.
    assert_eq!(returned("- -3"), unop(UnOp::Neg, unop(UnOp::Neg, lit(3))));
    assert_eq!(
        returned("- -a"),
        unop(UnOp::Neg, unop(UnOp::Neg, Expr::Ident("a".to_string())))
    );
}

#[test]
fn binary_minus_stays_subtraction_next_to_a_negation() {
    // `5 - -2` is `Sub(5, Neg(2))`: the first `-` is binary, the second unary.
    assert_eq!(
        returned("5 - -2"),
        bin(BinOp::Sub, lit(5), unop(UnOp::Neg, lit(2)))
    );
    assert_eq!(returned("9 - 4"), bin(BinOp::Sub, lit(9), lit(4)));
}
