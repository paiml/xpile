//! Pins how `emit_module` lowers a module-level constant (`Item::Const`): each
//! constant becomes one `def NAME : T := value` line, in module order, after the
//! module header.

use xpile_lean_codegen::emit_module;
use xpile_meta_hir::{Expr, Item, Module, SourceLang, Type};

fn module_with(items: Vec<Item>) -> Module {
    Module {
        name: "consts".to_string(),
        source_lang: SourceLang::Python,
        items,
        ffi_boundaries: Vec::new(),
    }
}

fn int_const(name: &str, value: i64) -> Item {
    Item::Const {
        name: name.to_string(),
        ty: Type::I64,
        value: Expr::LitInt(value),
    }
}

const HEADER: &str = "-- xpile-generated from Python module consts\n\n";

#[test]
fn int_constant_emits_one_def_line_with_int_type() {
    let out = emit_module(&module_with(vec![int_const("LIMIT", 42)])).expect("const must emit");
    assert_eq!(out, format!("{HEADER}def LIMIT : Int := (42: Int)\n"));
}

#[test]
fn int_constant_value_is_carried_through_for_a_different_input() {
    let out = emit_module(&module_with(vec![int_const("RETRIES", 1000)])).expect("const must emit");
    assert_eq!(out, format!("{HEADER}def RETRIES : Int := (1000: Int)\n"));
}

#[test]
fn constants_are_emitted_one_per_line_in_module_order() {
    let out = emit_module(&module_with(vec![int_const("A", 1), int_const("B", 2)]))
        .expect("consts must emit");
    assert_eq!(
        out,
        format!("{HEADER}def A : Int := (1: Int)\ndef B : Int := (2: Int)\n")
    );
}
