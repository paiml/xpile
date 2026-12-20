//! Pins the `Display` text of `SpirvCompileError`, the message a caller sees
//! for each naga stage (WGSL parse, naga validation, SPIR-V emission). The
//! `emit_from_wgsl` wrapper prints this text inside its `WGSL->SPIR-V
//! compile:` message, and no existing test asserts any of these strings.

use xpile_spirv_codegen::{wgsl_to_spirv_words, SpirvCompileError};

#[test]
fn wgsl_parse_variant_displays_its_stage_prefix_and_payload() {
    let e = SpirvCompileError::WgslParse("unexpected token".to_string());
    assert_eq!(e.to_string(), "WGSL parse failed: unexpected token");
}

#[test]
fn wgsl_parse_payload_is_carried_verbatim_for_a_second_input() {
    // A second, different payload, so a hardcoded message fails one of them.
    let e = SpirvCompileError::WgslParse("expected `;`, found `}`".to_string());
    assert_eq!(e.to_string(), "WGSL parse failed: expected `;`, found `}`");
}

#[test]
fn validate_variant_displays_naga_validation_prefix_and_payload() {
    let e = SpirvCompileError::Validate("bad bound".to_string());
    assert_eq!(e.to_string(), "naga validation failed: bad bound");
    let other = SpirvCompileError::Validate("zero-sized array".to_string());
    assert_eq!(
        other.to_string(),
        "naga validation failed: zero-sized array"
    );
}

#[test]
fn spv_emit_variant_displays_emission_prefix_and_payload() {
    let e = SpirvCompileError::SpvEmit("no entry point".to_string());
    assert_eq!(e.to_string(), "SPIR-V emission failed: no entry point");
    let other = SpirvCompileError::SpvEmit("unsupported capability".to_string());
    assert_eq!(
        other.to_string(),
        "SPIR-V emission failed: unsupported capability"
    );
}

#[test]
fn each_stage_has_its_own_prefix_for_the_same_payload() {
    // Same payload for all three: the only difference is the stage prefix,
    // so an arm that reuses another stage's text is caught here.
    let wgsl = SpirvCompileError::WgslParse("x".to_string()).to_string();
    let validate = SpirvCompileError::Validate("x".to_string()).to_string();
    let spv = SpirvCompileError::SpvEmit("x".to_string()).to_string();
    assert_eq!(wgsl, "WGSL parse failed: x");
    assert_eq!(validate, "naga validation failed: x");
    assert_eq!(spv, "SPIR-V emission failed: x");
}

#[test]
fn real_unparseable_wgsl_is_refused_as_a_wgsl_parse_error() {
    // Reachability: the parse stage's real refusal is the WgslParse variant,
    // and its displayed text starts with that variant's prefix.
    let err = wgsl_to_spirv_words("this is not wgsl {{{").expect_err("refused");
    assert!(
        matches!(err, SpirvCompileError::WgslParse(_)),
        "got {err:?}"
    );
    assert!(
        err.to_string().starts_with("WGSL parse failed: "),
        "got: {err}"
    );
}
