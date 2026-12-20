//! Pins the `Display` text of every [`BackendError`] variant. The messages
//! are what a user sees when a lowering fails, and each one carries a value
//! (a target name or a caller-supplied string) that must appear verbatim.

use xpile_backend::{BackendError, Target};

#[test]
fn unsupported_target_names_the_target() {
    assert_eq!(
        BackendError::UnsupportedTarget(Target::Ptx).to_string(),
        "unsupported target: Ptx"
    );
    assert_eq!(
        BackendError::UnsupportedTarget(Target::Wgsl).to_string(),
        "unsupported target: Wgsl"
    );
}

#[test]
fn missing_hardware_names_the_target() {
    assert_eq!(
        BackendError::MissingHardware(Target::Spirv).to_string(),
        "missing hardware profile for target Spirv"
    );
    assert_eq!(
        BackendError::MissingHardware(Target::Ptx).to_string(),
        "missing hardware profile for target Ptx"
    );
}

#[test]
fn lower_error_prefixes_the_message() {
    assert_eq!(
        BackendError::Lower("boom".into()).to_string(),
        "lowering error: boom"
    );
    assert_eq!(
        BackendError::Lower("type mismatch".into()).to_string(),
        "lowering error: type mismatch"
    );
}

/// An empty message still keeps the separator: the prefix is `"lowering error: "`
/// with its trailing space, not trimmed.
#[test]
fn lower_error_with_empty_message_keeps_the_separator() {
    assert_eq!(
        BackendError::Lower(String::new()).to_string(),
        "lowering error: "
    );
}

#[test]
fn missing_citation_names_the_construct() {
    assert_eq!(
        BackendError::MissingCompileContractCitation("let x".into()).to_string(),
        "compile-contract citation missing for emitted construct: let x"
    );
    assert_eq!(
        BackendError::MissingCompileContractCitation("f64.add".into()).to_string(),
        "compile-contract citation missing for emitted construct: f64.add"
    );
}
