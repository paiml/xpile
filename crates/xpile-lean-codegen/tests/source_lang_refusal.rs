//! Pins `emit_module`'s refusal of every source language the Lean lane was not
//! written for (PMAT-1418). `reject_non_python_source` is the only gate: a
//! non-Python module must refuse, and each refusal must name its own language
//! and redirect to a backend that has a real path for it.
//!
//! The C, Shell and Wasm refusals are also checked end to end by
//! `crates/xpile/tests/lean_source_lang_refusal_witness.rs`; this file pins the
//! Rust, Lean, Ruchy, C++ and CUDA arms at the unit level, and keeps a Python
//! control so a backend that refuses everything cannot pass.

use xpile_lean_codegen::{emit_module, LeanCodegenError};
use xpile_meta_hir::{Module, SourceLang};

const NON_PYTHON: [SourceLang; 8] = [
    SourceLang::C,
    SourceLang::Cpp,
    SourceLang::Cuda,
    SourceLang::Ruchy,
    SourceLang::Rust,
    SourceLang::Lean,
    SourceLang::Shell,
    SourceLang::Wasm,
];

fn module_of(lang: SourceLang) -> Module {
    Module {
        name: "demo".to_string(),
        source_lang: lang,
        items: Vec::new(),
        ffi_boundaries: Vec::new(),
    }
}

fn refusal(lang: SourceLang) -> String {
    match emit_module(&module_of(lang)) {
        Err(LeanCodegenError::Unsupported(msg)) => msg,
        other => panic!("{lang:?}: expected an Unsupported refusal, got {other:?}"),
    }
}

#[test]
fn python_control_still_emits_while_every_other_language_is_refused() {
    let out = emit_module(&module_of(SourceLang::Python)).expect("Python must emit");
    assert_eq!(out, "-- xpile-generated from Python module demo\n\n");
    for lang in NON_PYTHON {
        assert!(
            emit_module(&module_of(lang)).is_err(),
            "{lang:?} must not emit Python semantics"
        );
    }
}

#[test]
fn every_non_python_refusal_names_its_own_language_and_redirects_to_rust() {
    for lang in NON_PYTHON {
        let msg = refusal(lang);
        assert!(
            msg.starts_with(&format!(
                "Lean backend does not lower a {lang:?} source module — "
            )),
            "{lang:?}: refusal must name its own language first: {msg}"
        );
        assert!(
            msg.contains(&format!(
                "emitting it for {lang:?} would produce a SILENT WRONG VALUE"
            )),
            "{lang:?}: refusal must name the language in the silent-value clause: {msg}"
        );
        assert!(
            msg.ends_with(&format!(
                "Use `--target rust` (which has a real {lang:?} path) instead."
            )),
            "{lang:?}: refusal must redirect to a backend with a real path: {msg}"
        );
    }
}

#[test]
fn rust_refusal_states_fixed_width_overflow_against_arbitrary_precision_int() {
    let msg = refusal(SourceLang::Rust);
    assert!(
        msg.contains(
            "Rust integers are fixed-width and panic or wrap on overflow, while Lean `Int` is \
             arbitrary-precision"
        ),
        "Rust refusal must give its own reason: {msg}"
    );
}

#[test]
fn lean_refusal_says_lean_source_is_not_reemitted_through_the_python_surface() {
    let msg = refusal(SourceLang::Lean);
    assert!(
        msg.contains("a Lean source module is not re-emitted through the Python→Lean surface"),
        "Lean refusal must give its own reason: {msg}"
    );
    assert!(
        msg.contains("the Lean code lane lowers to Rust instead"),
        "Lean refusal must point at the code lane: {msg}"
    );
}

#[test]
fn ruchy_refusal_says_no_ruchy_module_is_faithful() {
    let msg = refusal(SourceLang::Ruchy);
    assert!(
        msg.contains("the Ruchy frontend has no parser, so no Ruchy module is faithful here"),
        "Ruchy refusal must give its own reason: {msg}"
    );
}

#[test]
fn cpp_and_cuda_are_refused_with_the_c_integer_reason() {
    for lang in [SourceLang::Cpp, SourceLang::Cuda] {
        let msg = refusal(lang);
        assert!(
            msg.contains("C `int` is 32-bit and WRAPS on overflow"),
            "{lang:?} refusal must give the C integer reason: {msg}"
        );
        assert!(
            msg.contains("Contract C-C-INT-ARITH (not C-PY-INT-ARITH)"),
            "{lang:?} refusal must cite the C contract: {msg}"
        );
    }
}
