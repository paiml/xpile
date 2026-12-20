//! Pins the non-negative-count rule for `>>` (`reject_possibly_negative_count`
//! via `provably_nonnegative_count`): a literal count at or above zero lowers,
//! a negative literal is refused as a definite miscompile, a negated literal
//! lowers only when it is `-0`, and any count the lane cannot see is refused.

use xpile_lean_codegen::{emit_module, LeanCodegenError};
use xpile_meta_hir::{BinOp, Expr, Function, Item, Module, Param, SourceLang, Type, UnOp};

/// `fn shr(a: Int) -> Int := a >> <rhs>`.
fn shr_module(rhs: Expr) -> Module {
    let f = Function {
        name: "shr".into(),
        params: vec![Param {
            name: "a".into(),
            ty: Type::I64,
            mutable: false,
        }],
        return_type: Type::I64,
        body: Expr::BinOp {
            op: BinOp::Shr,
            lhs: Box::new(Expr::Ident("a".into())),
            rhs: Box::new(rhs),
        }
        .into(),
    };
    Module {
        name: "fixture".into(),
        source_lang: SourceLang::Python,
        items: vec![Item::Function(f)],
        ffi_boundaries: Vec::new(),
    }
}

fn neg(e: Expr) -> Expr {
    Expr::UnOp {
        op: UnOp::Neg,
        operand: Box::new(e),
    }
}

fn refusal_text(rhs: Expr) -> String {
    match emit_module(&shr_module(rhs)) {
        Err(LeanCodegenError::Unsupported(msg)) => msg,
        Err(other) => panic!("expected an Unsupported refusal, got {other:?}"),
        Ok(lean) => panic!("expected a refusal, but it lowered to:\n{lean}"),
    }
}

#[test]
fn literal_counts_at_or_above_zero_lower() {
    // Two inputs away from the boundary, and the boundary itself.
    for v in [0, 3, 70] {
        let lean = emit_module(&shr_module(Expr::LitInt(v)))
            .unwrap_or_else(|e| panic!("count {v} must lower, got {e}"));
        assert!(lean.contains(">>>"), "count {v}: {lean}");
    }
}

#[test]
fn negative_literal_counts_are_refused_as_definite_miscompiles() {
    // One step below the boundary, and a further one.
    for v in [-1, -70] {
        let msg = refusal_text(Expr::LitInt(v));
        assert!(msg.contains("`>>`"), "count {v}: {msg}");
        assert!(
            msg.contains("the shift count is a negative literal, so this is a definite miscompile"),
            "count {v}: {msg}"
        );
    }
}

#[test]
fn negated_zero_is_a_provably_non_negative_count() {
    let lean = emit_module(&shr_module(neg(Expr::LitInt(0))))
        .expect("-0 is the one negated literal the lane can prove non-negative");
    assert!(lean.contains(">>>"), "{lean}");
}

#[test]
fn negated_positive_literals_are_refused_as_definite_miscompiles() {
    for v in [3, 70] {
        let msg = refusal_text(neg(Expr::LitInt(v)));
        assert!(
            msg.contains("the shift count is a negative literal, so this is a definite miscompile"),
            "-{v}: {msg}"
        );
    }
}

#[test]
fn a_count_the_lane_cannot_see_is_refused_as_possibly_negative() {
    let msg = refusal_text(Expr::Ident("b".into()));
    assert!(
        msg.contains(
            "the shift count is not a provably-non-negative literal, so it may be negative at runtime"
        ),
        "{msg}"
    );
}
