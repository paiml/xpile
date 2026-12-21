//! Pins the hardware-profile gate of `SpirvDiffExecEngine::execute_and_compare`
//! (`src/spirv_diffexec.rs`). `None` and `HwProfile::Spirv` pass the gate;
//! every other profile is refused as a configuration error before any Vulkan
//! adapter is acquired or any attested text is parsed. The accepted cases
//! stop at the first parse step (empty summaries carry no WGSL block), so
//! these tests need no GPU.

use xpile_backend::{BackendConfig, DiffExecEngine, HwProfile, Profile, Target};
use xpile_meta_hir::{Module, SourceLang};
use xpile_spirv_codegen::SpirvDiffExecEngine;

fn empty_module() -> Module {
    Module {
        name: "gate".into(),
        source_lang: SourceLang::Rust,
        items: vec![],
        ffi_boundaries: vec![],
    }
}

fn config(hardware: Option<HwProfile>) -> BackendConfig {
    BackendConfig {
        emit_contracts: true,
        target: Target::Spirv,
        profile: Profile::RustOut,
        hardware,
    }
}

/// Run the engine with empty summaries, so any call that passes the gate
/// fails at WGSL recovery instead of touching a GPU.
fn run(hardware: Option<HwProfile>) -> String {
    match SpirvDiffExecEngine::new().execute_and_compare(
        "",
        "",
        &empty_module(),
        &config(hardware),
        0.0,
    ) {
        Ok(_) => panic!("empty summaries must not produce a DiffExecResult"),
        Err(e) => e,
    }
}

#[test]
fn refuses_a_ptx_hardware_profile_before_parsing() {
    let err = run(Some(HwProfile::Ptx {
        compute_capability: "sm_80".into(),
    }));
    assert!(err.contains("requires HwProfile::Spirv, got"), "got: {err}");
    assert!(err.contains("Ptx"), "got: {err}");
    assert!(
        !err.contains("recovering attested"),
        "refusal must happen before any summary is parsed: {err}"
    );
}

#[test]
fn refuses_a_wgsl_hardware_profile_and_names_it() {
    let err = run(Some(HwProfile::Wgsl {
        features: vec!["f16".into()],
    }));
    assert!(err.contains("requires HwProfile::Spirv, got"), "got: {err}");
    assert!(err.contains("features: [\"f16\"]"), "got: {err}");
}

#[test]
fn accepts_absent_hardware_and_reaches_the_parse_step() {
    let err = run(None);
    assert!(
        err.contains("recovering attested general WGSL"),
        "None must pass the gate and fail at parsing: {err}"
    );
    assert!(!err.contains("requires HwProfile"), "got: {err}");
}

#[test]
fn accepts_spirv_hardware_at_two_versions_and_reaches_the_parse_step() {
    for version in [(1, 3), (1, 6)] {
        let err = run(Some(HwProfile::Spirv { version }));
        assert!(
            err.contains("recovering attested general WGSL"),
            "Spirv {version:?} must pass the gate: {err}"
        );
        assert!(!err.contains("requires HwProfile"), "got: {err}");
    }
}
