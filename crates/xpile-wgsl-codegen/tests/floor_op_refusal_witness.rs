//! Witness test for WGSL floor-op refusals (signed `i64 %`, float `//` and `%`)
//! and the unsigned `u32 %` accept path.

use xpile_backend::BackendError;
use xpile_meta_hir::{
    BinOp, Block, Expr, FloatOp, Function, Item, Module, Param, SourceLang, Type,
};
use xpile_wgsl_codegen::emit_wgsl_module;

fn module(items: Vec<Item>) -> Module {
    Module {
        name: "kernel".into(),
        source_lang: SourceLang::Rust,
        items,
        ffi_boundaries: Vec::new(),
    }
}

fn param(name: &str, ty: Type) -> Param {
    Param {
        name: name.into(),
        ty,
        mutable: false,
    }
}

fn ident(n: &str) -> Expr {
    Expr::Ident(n.into())
}

fn binop(op: BinOp, l: Expr, r: Expr) -> Expr {
    Expr::BinOp {
        op,
        lhs: Box::new(l),
        rhs: Box::new(r),
    }
}

fn assert_lower_refusal(f: Function, expected_substring: &str) {
    let err = emit_wgsl_module(&module(vec![Item::Function(f)])).unwrap_err();
    match &err {
        BackendError::Lower(msg) => {
            assert!(msg.contains(expected_substring), "{msg}");
        }
        other => panic!("expected BackendError::Lower, got {other:?}"),
    }
}

#[test]
fn refuses_floor_ops_pending_correction() {
    // Case 1: signed i64 `%` (maps to i32) needs floor correction.
    assert_lower_refusal(
        Function {
            name: "smod".into(),
            params: vec![param("a", Type::I64), param("b", Type::I64)],
            return_type: Type::I64,
            body: Block {
                stmts: vec![],
                trailing_return: binop(BinOp::Mod, ident("a"), ident("b")),
            },
        },
        "need a floor correction",
    );

    // Case 2: float `//` (FloatOp::FloorDiv) refused outside scalar subset.
    assert_lower_refusal(
        Function {
            name: "ffd".into(),
            params: vec![param("a", Type::F32), param("b", Type::F32)],
            return_type: Type::F32,
            body: Block {
                stmts: vec![],
                trailing_return: Expr::FloatBinOp {
                    op: FloatOp::FloorDiv,
                    lhs: Box::new(ident("a")),
                    rhs: Box::new(ident("b")),
                },
            },
        },
        "only + - * / are in the WGSL scalar subset",
    );

    // Case 3: float `%` (FloatOp::Mod) refused outside scalar subset.
    assert_lower_refusal(
        Function {
            name: "fmod".into(),
            params: vec![param("a", Type::F32), param("b", Type::F32)],
            return_type: Type::F32,
            body: Block {
                stmts: vec![],
                trailing_return: Expr::FloatBinOp {
                    op: FloatOp::Mod,
                    lhs: Box::new(ident("a")),
                    rhs: Box::new(ident("b")),
                },
            },
        },
        "only + - * / are in the WGSL scalar subset",
    );

    // Case 4 (accept side): unsigned `%` over u32 emits `%`.
    let unsigned_mod = Function {
        name: "umod".into(),
        params: vec![param("a", Type::CUInt), param("b", Type::CUInt)],
        return_type: Type::CUInt,
        body: Block {
            stmts: vec![],
            trailing_return: binop(BinOp::Mod, ident("a"), ident("b")),
        },
    };
    let wgsl = emit_wgsl_module(&module(vec![Item::Function(unsigned_mod)]))
        .expect("unsigned u32 mod must lower");
    assert!(wgsl.contains('%'), "{wgsl}");
}
