//! Pins `emit_module`'s refusal of class-shaped items and its header on a
//! module with no items.

use xpile_lean_codegen::{emit_module, LeanCodegenError};
use xpile_meta_hir::{Item, Module, SourceLang, Type};

fn module_with(items: Vec<Item>) -> Module {
    Module {
        name: "demo".to_string(),
        source_lang: SourceLang::Python,
        items,
        ffi_boundaries: Vec::new(),
    }
}

fn color_enum() -> Item {
    Item::Enum {
        name: "Color".to_string(),
        variants: vec![("Red".to_string(), 0), ("Green".to_string(), 1)],
    }
}

fn point_struct(frozen: bool, order: bool) -> Item {
    Item::Struct {
        name: "Point".to_string(),
        fields: vec![("x".to_string(), Type::I64), ("y".to_string(), Type::I64)],
        methods: Vec::new(),
        frozen,
        order,
    }
}

fn unsupported_message(result: Result<String, LeanCodegenError>) -> String {
    match result {
        Err(LeanCodegenError::Unsupported(msg)) => msg,
        other => panic!("expected an Unsupported refusal, got {other:?}"),
    }
}

#[test]
fn enum_item_is_refused_with_inductive_message() {
    let msg = unsupported_message(emit_module(&module_with(vec![color_enum()])));
    assert!(
        msg.contains("enum `Color`"),
        "refusal must name the enum: {msg}"
    );
    assert!(
        msg.contains("Lean `inductive`"),
        "refusal must name the Lean construct: {msg}"
    );
    assert!(
        msg.contains("--target rust"),
        "refusal must point at a working target: {msg}"
    );
}

#[test]
fn struct_item_is_refused_even_with_frozen_and_order_flags() {
    let msg = unsupported_message(emit_module(&module_with(vec![point_struct(true, true)])));
    assert!(
        msg.contains("`Point`"),
        "refusal must name the struct: {msg}"
    );
    assert!(
        msg.contains("Lean `structure`"),
        "refusal must name the Lean construct: {msg}"
    );
}

#[test]
fn first_refused_item_in_order_is_the_one_reported() {
    let msg = unsupported_message(emit_module(&module_with(vec![
        color_enum(),
        point_struct(false, false),
    ])));
    assert!(
        msg.contains("enum `Color`"),
        "the earlier enum must be the one reported: {msg}"
    );
    assert!(
        !msg.contains("Point"),
        "the later struct must not be reported first: {msg}"
    );
}

#[test]
fn python_module_without_items_emits_only_the_header() {
    let out = emit_module(&module_with(Vec::new())).expect("empty Python module must emit");
    assert_eq!(out, "-- xpile-generated from Python module demo\n\n");
}
