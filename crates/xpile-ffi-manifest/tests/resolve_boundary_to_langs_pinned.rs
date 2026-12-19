//! Pins `resolve_boundary_to_langs` on three inputs: two modules that export
//! the same symbol (the first module in slice order wins), a Shell module
//! addressed by its program name, and a symbol no module exports (the
//! boundary keeps its provisional `to_lang`).

use xpile_ffi_manifest::resolve_boundary_to_langs;
use xpile_meta_hir::{Block, Expr, FfiBoundary, Function, Item, Module, SourceLang, Type};

fn module(name: &str, lang: SourceLang, boundaries: Vec<FfiBoundary>) -> Module {
    Module {
        name: name.to_string(),
        source_lang: lang,
        items: Vec::new(),
        ffi_boundaries: boundaries,
    }
}

/// A module of `lang` whose single item is a function named `symbol`.
fn module_defining(name: &str, lang: SourceLang, symbol: &str) -> Module {
    Module {
        name: name.to_string(),
        source_lang: lang,
        items: vec![Item::Function(Function {
            name: symbol.to_string(),
            params: Vec::new(),
            return_type: Type::I64,
            body: Block {
                stmts: Vec::new(),
                trailing_return: Expr::LitInt(0),
            },
        })],
        ffi_boundaries: Vec::new(),
    }
}

fn boundary(from: SourceLang, to: SourceLang, symbol: &str) -> FfiBoundary {
    FfiBoundary {
        from_lang: from,
        to_lang: to,
        symbol: symbol.to_string(),
        signature: format!("{symbol}(...)"),
    }
}

#[test]
fn first_exporter_in_slice_order_sets_to_lang() {
    // Two modules export `h`: a C module and a Rust module. The Python caller's
    // provisional to_lang is C. With the C module listed first the result is C
    // (a last-wins rule would give Rust). With the Rust module listed first the
    // result is Rust (a no-op would leave the provisional C).
    let mut c_first = vec![
        module_defining("_c", SourceLang::C, "h"),
        module_defining("_r", SourceLang::Rust, "h"),
        module(
            "app",
            SourceLang::Python,
            vec![boundary(SourceLang::Python, SourceLang::C, "h")],
        ),
    ];
    resolve_boundary_to_langs(&mut c_first);
    assert_eq!(c_first[2].ffi_boundaries[0].to_lang, SourceLang::C);

    let mut rust_first = vec![
        module_defining("_r", SourceLang::Rust, "h"),
        module_defining("_c", SourceLang::C, "h"),
        module(
            "app",
            SourceLang::Python,
            vec![boundary(SourceLang::Python, SourceLang::C, "h")],
        ),
    ];
    resolve_boundary_to_langs(&mut rust_first);
    assert_eq!(rust_first[2].ffi_boundaries[0].to_lang, SourceLang::Rust);
}

#[test]
fn shell_module_is_exported_under_its_program_name() {
    // A Shell module's only item is not the export; its module name is. The
    // boundary symbol `tool` matches the module name `tool`, so to_lang becomes
    // Shell. The Shell module has no items, so only the name can match.
    let mut modules = vec![
        module("tool", SourceLang::Shell, Vec::new()),
        module(
            "app",
            SourceLang::Python,
            vec![boundary(SourceLang::Python, SourceLang::C, "tool")],
        ),
    ];
    resolve_boundary_to_langs(&mut modules);
    assert_eq!(modules[1].ffi_boundaries[0].to_lang, SourceLang::Shell);
}

#[test]
fn unexported_symbol_keeps_provisional_to_lang() {
    // No module exports `missing`, so the boundary's provisional C is kept.
    // A Python module that exports `other` does not match it.
    let mut modules = vec![
        module_defining("lib", SourceLang::Python, "other"),
        module(
            "app",
            SourceLang::Python,
            vec![boundary(SourceLang::Python, SourceLang::C, "missing")],
        ),
    ];
    resolve_boundary_to_langs(&mut modules);
    assert_eq!(modules[1].ffi_boundaries[0].to_lang, SourceLang::C);
}
