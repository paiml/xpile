//! Integration witness for paiml/xpile#2239 (parent #2204):
//! assert that integer `//` (`BinOp::FloorDiv`) and `%` (`BinOp::Mod`) over
//! `i64` refuse with the explicit missing-floor-op diagnostic rather than
//! silently emitting truncating PTX division/remainder.

use xpile_meta_hir::{BinOp, Block, Expr, Function, Param, Type};
use xpile_ptx_codegen::emit_kernel;

fn i64_param(name: &str) -> Param {
    Param {
        name: name.into(),
        ty: Type::I64,
        mutable: false,
    }
}

fn i64_binop_kernel(op: BinOp) -> Function {
    Function {
        name: "xpile_kernel".into(),
        params: vec![i64_param("a"), i64_param("b")],
        return_type: Type::I64,
        body: Block {
            stmts: Vec::new(),
            trailing_return: Expr::BinOp {
                op,
                lhs: Box::new(Expr::Ident("a".into())),
                rhs: Box::new(Expr::Ident("b".into())),
            },
        },
    }
}

#[test]
fn refuses_int_floordiv_and_mod_pending_floor_op() {
    const EXPECTED_REFUSAL: &str = "Python floor-div is not a single PTX op";

    let floordiv_err = emit_kernel(&i64_binop_kernel(BinOp::FloorDiv), "sm_80")
        .expect_err("i64 FloorDiv must be refused until Python floor-div lowering exists");
    let floordiv_msg = floordiv_err.to_string();
    assert!(
        floordiv_msg.contains(EXPECTED_REFUSAL),
        "FloorDiv refusal should mention `{EXPECTED_REFUSAL}`, got: {floordiv_msg}"
    );

    let mod_err = emit_kernel(&i64_binop_kernel(BinOp::Mod), "sm_80")
        .expect_err("i64 Mod must be refused until Python floor-mod lowering exists");
    let mod_msg = mod_err.to_string();
    assert!(
        mod_msg.contains(EXPECTED_REFUSAL),
        "Mod refusal should mention `{EXPECTED_REFUSAL}`, got: {mod_msg}"
    );

    // Control: the kernel's shape is accepted, so the refusals above are about the
    // operator. (`+` is refused too, since it wraps: see `emit.rs`.)
    let mut control = i64_binop_kernel(BinOp::Add);
    control.body.trailing_return = Expr::Ident("a".into());
    let ptx = emit_kernel(&control, "sm_80").expect("returning `a` should succeed");
    assert!(ptx.contains("ld.param.u64"), "no parameter load:\n{ptx}");
}
