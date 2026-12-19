//! Pins `FfiManifest::reconcile` on inputs that mix resolved and unresolved
//! boundaries, and on the Shell export rule (a Shell module is addressed by
//! its program name). The unit tests in `src/lib.rs` cover one failing
//! boundary at a time; these pin what the error reports when resolved and
//! unresolved boundaries share a dispatch, and in what order.

use xpile_meta_hir::{Block, Expr, FfiBoundary, Function, Item, Module, SourceLang, Type};

use xpile_ffi_manifest::FfiManifest;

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
fn resolved_boundary_is_dropped_and_only_the_unresolved_one_is_reported() {
    // `sum` resolves against the C module; `g` has no Rust module at all.
    // The whole reconcile fails, and the error names only `g`.
    let modules = vec![
        module(
            "app",
            SourceLang::Python,
            vec![
                boundary(SourceLang::Python, SourceLang::C, "sum"),
                boundary(SourceLang::Python, SourceLang::Rust, "g"),
            ],
        ),
        module_defining("_core", SourceLang::C, "sum"),
    ];
    let err = FfiManifest::reconcile(&modules).unwrap_err();
    assert_eq!(
        err.unresolved,
        vec!["Python->Rust `g` (g(...)): no Rust module in the dispatched set".to_string()]
    );
    assert_eq!(
        err.to_string(),
        "FFI reconciliation failed — 1 unresolved boundary(ies): \
         Python->Rust `g` (g(...)): no Rust module in the dispatched set"
    );
}

#[test]
fn unresolved_boundaries_are_reported_in_module_order_and_same_language_is_skipped() {
    // `app` first: a same-language `local` boundary (skipped), then a Shell
    // boundary with no Shell module. `core` second: a Rust boundary with no
    // Rust module. Both failures are reported, in that order; `local` is not.
    let modules = vec![
        module(
            "app",
            SourceLang::Python,
            vec![
                boundary(SourceLang::Python, SourceLang::Python, "local"),
                boundary(SourceLang::Python, SourceLang::Shell, "run"),
            ],
        ),
        module(
            "core",
            SourceLang::C,
            vec![boundary(SourceLang::C, SourceLang::Rust, "h")],
        ),
    ];
    let err = FfiManifest::reconcile(&modules).unwrap_err();
    assert_eq!(
        err.unresolved,
        vec![
            "Python->Shell `run` (run(...)): no Shell module in the dispatched set".to_string(),
            "C->Rust `h` (h(...)): no Rust module in the dispatched set".to_string(),
        ]
    );
}

#[test]
fn shell_boundary_resolves_by_module_name_and_not_by_items() {
    // A Shell module is addressed by its program name (`Module::name`).
    // Here `run` resolves against the Shell module named `run` with no items.
    let modules = vec![
        module(
            "app",
            SourceLang::Python,
            vec![boundary(SourceLang::Python, SourceLang::Shell, "run")],
        ),
        module("run", SourceLang::Shell, Vec::new()),
    ];
    let manifest = FfiManifest::reconcile(&modules).expect("program name resolves");
    assert_eq!(manifest.entries.len(), 1);
    let entry = &manifest.entries[0];
    assert_eq!(entry.symbol, "run");
    assert_eq!(entry.from_lang, SourceLang::Python);
    assert_eq!(entry.to_lang, SourceLang::Shell);
    assert_eq!(entry.source_signature, "run(...)");
    assert_eq!(entry.rust_shim_signature, "fn run(/* run(...) */)");
    assert!(!entry.shim_id.is_empty());

    // A Shell module whose name differs, even with a defined item, does not
    // resolve the boundary: the language is present but the program is not.
    let wrong_name = vec![
        module(
            "app",
            SourceLang::Python,
            vec![boundary(SourceLang::Python, SourceLang::Shell, "run")],
        ),
        module_defining("other", SourceLang::Shell, "run"),
    ];
    let err = FfiManifest::reconcile(&wrong_name).unwrap_err();
    assert_eq!(
        err.unresolved,
        vec!["Python->Shell `run` (run(...)): no Shell module defines `run`".to_string()]
    );
}
