//! Pins `FfiManifest::emit_hybrid_workspace` on two inputs the unit tests in
//! `src/lib.rs` do not assert: an unshimmable boundary must be refused before
//! the output directory is created, and an empty manifest with no C sources
//! must write a `main.rs` whose separator lines are exact.

use xpile_ffi_manifest::{FfiManifest, WorkspaceEmitError};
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
fn emit_hybrid_workspace_refuses_an_unshimmable_boundary_before_creating_the_directory() {
    // A Python -> CUDA boundary reconciles (the CUDA module defines `g`) but
    // has no shim, so the emit must fail with the shim error and create nothing.
    let modules = vec![
        module(
            "app",
            SourceLang::Python,
            vec![boundary(SourceLang::Python, SourceLang::Cuda, "g")],
        ),
        module_defining("cuda", SourceLang::Cuda, "g"),
    ];
    let manifest = FfiManifest::reconcile(&modules).expect("the CUDA symbol is defined");
    let dir = std::env::temp_dir().join(format!("xpile_0735_unshimmable_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let err = manifest
        .emit_hybrid_workspace(&modules, &[], "pub fn main() {}\n", &dir)
        .expect_err("a CUDA boundary has no shim");

    assert!(matches!(err, WorkspaceEmitError::Shims(_)));
    assert!(
        !dir.exists(),
        "no directory may be created on a shim failure"
    );
}

#[test]
fn emit_hybrid_workspace_with_no_boundaries_writes_the_exact_main_rs_layout() {
    // No boundaries and no C sources: `main.rs` is the `mod ffi_shims;` line,
    // an empty alias block, then the caller's source, each on its own line.
    let dir = std::env::temp_dir().join(format!("xpile_0735_empty_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    FfiManifest::new()
        .emit_hybrid_workspace(&[], &[], "pub fn main() {}\n", &dir)
        .expect("an empty manifest emits a workspace");

    assert_eq!(
        std::fs::read_to_string(dir.join("src").join("main.rs")).unwrap(),
        "mod ffi_shims;\n\npub fn main() {}\n\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
