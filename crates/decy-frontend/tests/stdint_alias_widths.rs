//! The `<stdint.h>` least/fast width aliases in the decy lexer's keyword
//! table (`lex`): `int_least64_t` / `int_fast64_t` → `Type::CLong`,
//! `uint_least32_t` / `uint_fast32_t` → `Type::CUInt`, and
//! `uint_least64_t` / `uint_fast64_t` → `Type::CULong`. Each alias is pinned
//! in return, parameter and local-declaration position, on two different
//! aliases per width. The boundary cases are identifiers that extend an alias
//! by one character: they stay ordinary names and must not fold to a width.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Item, Module, Stmt, Type};

fn lower(src: &str) -> Result<Module, String> {
    CFrontend
        .parse_and_lower(Path::new("alias.c"), src)
        .map_err(|e| format!("{e:?}"))
}

/// Lower `T f(T x) { T y = x; return y; }` for the C scalar spelling `t` and
/// return its width in the return type, the parameter and the local, in order.
fn widths(t: &str) -> (Type, Type, Type) {
    let src = format!("{t} f({t} x) {{ {t} y = x; return y; }}");
    let module = match lower(&src) {
        Ok(module) => module,
        Err(e) => panic!("`{t}` must lower, got {e}"),
    };
    let Item::Function(f) = &module.items[0] else {
        unreachable!("the fixture is a single function")
    };
    let Stmt::Let { ty, .. } = &f.body.stmts[0] else {
        unreachable!("first stmt is the `{t} y` decl")
    };
    (f.return_type.clone(), f.params[0].ty.clone(), ty.clone())
}

#[test]
fn int_least64_and_int_fast64_fold_to_clong() {
    for t in ["int_least64_t", "int_fast64_t"] {
        assert_eq!(
            widths(t),
            (Type::CLong, Type::CLong, Type::CLong),
            "`{t}` → CLong in return, param and local"
        );
    }
}

#[test]
fn uint_least32_and_uint_fast32_fold_to_cuint() {
    for t in ["uint_least32_t", "uint_fast32_t"] {
        assert_eq!(
            widths(t),
            (Type::CUInt, Type::CUInt, Type::CUInt),
            "`{t}` → CUInt in return, param and local"
        );
    }
}

#[test]
fn uint_least64_and_uint_fast64_fold_to_culong() {
    for t in ["uint_least64_t", "uint_fast64_t"] {
        assert_eq!(
            widths(t),
            (Type::CULong, Type::CULong, Type::CULong),
            "`{t}` → CULong in return, param and local"
        );
    }
}

#[test]
fn identifiers_one_character_past_an_alias_stay_ordinary_names() {
    // `int_fast64_t2` is an identifier, not the alias: as a parameter name it
    // is a plain `int` (I64) parameter called `int_fast64_t2`.
    let param = lower("int f(int int_fast64_t2) { return int_fast64_t2; }")
        .unwrap_or_else(|e| panic!("`int_fast64_t2` as a name must lower, got {e}"));
    let Item::Function(f) = &param.items[0] else {
        unreachable!("the fixture is a single function")
    };
    assert_eq!(f.params[0].name, "int_fast64_t2");
    assert_eq!(f.params[0].ty, Type::I64, "not folded to CLong");

    // `uint_least64_t_n` as a local name: the `int` declaration keeps I64.
    let local = lower("int f(int x) { int uint_least64_t_n = x; return uint_least64_t_n; }")
        .unwrap_or_else(|e| panic!("`uint_least64_t_n` as a name must lower, got {e}"));
    let Item::Function(g) = &local.items[0] else {
        unreachable!("the fixture is a single function")
    };
    let Stmt::Let { name, ty, .. } = &g.body.stmts[0] else {
        unreachable!("first stmt is the `int uint_least64_t_n` decl")
    };
    assert_eq!(name, "uint_least64_t_n");
    assert_eq!(*ty, Type::I64, "not folded to CULong");
}
