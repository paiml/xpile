//! Pins the `validate_ptx` well-formedness gate from outside the crate: each
//! error variant, the exact-match rule on the target arch, the `.address_size`
//! boundary, and the order in which the checks run.

use xpile_ptx_codegen::{validate_ptx, PtxValidationError};

const WELL_FORMED_SM80: &str =
    ".version 8.0\n.target sm_80\n.address_size 64\n.visible .entry k() { ret; }\n";

fn with_address_size(line: &str) -> String {
    format!(".version 8.0\n.target sm_80\n{line}\n.visible .entry k() {{ ret; }}\n")
}

#[test]
fn well_formed_module_passes_the_gate() {
    assert_eq!(validate_ptx(WELL_FORMED_SM80, "sm_80"), Ok(()));
}

#[test]
fn target_directive_missing_or_only_commented_out_is_missing_target() {
    let no_target = ".version 8.0\n.address_size 64\n.visible .entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(no_target, "sm_80"),
        Err(PtxValidationError::MissingTarget)
    );
    let commented =
        ".version 8.0\n// .target sm_80\n.address_size 64\n.visible .entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(commented, "sm_80"),
        Err(PtxValidationError::MissingTarget)
    );
}

#[test]
fn target_must_equal_the_requested_arch_not_just_prefix_it() {
    assert_eq!(validate_ptx(WELL_FORMED_SM80, "sm_80"), Ok(()));
    assert_eq!(
        validate_ptx(WELL_FORMED_SM80, "sm_8"),
        Err(PtxValidationError::TargetMismatch {
            expected: "sm_8".to_string(),
            found: "sm_80".to_string(),
        })
    );
    assert_eq!(
        validate_ptx(WELL_FORMED_SM80, "sm_800"),
        Err(PtxValidationError::TargetMismatch {
            expected: "sm_800".to_string(),
            found: "sm_80".to_string(),
        })
    );
    let sm120 = ".version 8.8\n.target sm_120\n.address_size 64\n.visible .entry k() { ret; }\n";
    assert_eq!(validate_ptx(sm120, "sm_120"), Ok(()));
    assert_eq!(
        validate_ptx(sm120, "sm_12"),
        Err(PtxValidationError::TargetMismatch {
            expected: "sm_12".to_string(),
            found: "sm_120".to_string(),
        })
    );
}

#[test]
fn address_size_must_be_64_one_step_either_side_is_rejected() {
    assert_eq!(
        validate_ptx(&with_address_size(".address_size 63"), "sm_80"),
        Err(PtxValidationError::MissingAddressSize)
    );
    assert_eq!(
        validate_ptx(&with_address_size(".address_size 64"), "sm_80"),
        Ok(())
    );
    assert_eq!(
        validate_ptx(&with_address_size(".address_size 65"), "sm_80"),
        Err(PtxValidationError::MissingAddressSize)
    );
    assert_eq!(
        validate_ptx(&with_address_size(".address_size 32"), "sm_80"),
        Err(PtxValidationError::MissingAddressSize)
    );
}

#[test]
fn entry_without_the_visible_keyword_is_missing_entry() {
    let bare_entry = ".version 8.0\n.target sm_80\n.address_size 64\n.entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(bare_entry, "sm_80"),
        Err(PtxValidationError::MissingEntry)
    );
    let visible = ".version 8.0\n.target sm_80\n.address_size 64\n.visible .entry k() { ret; }\n";
    assert_eq!(validate_ptx(visible, "sm_80"), Ok(()));
}

#[test]
fn version_directive_in_a_comment_does_not_count_and_indentation_is_allowed() {
    let commented_version =
        "// .version 8.0\n.target sm_80\n.address_size 64\n.visible .entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(commented_version, "sm_80"),
        Err(PtxValidationError::MissingVersion)
    );
    let indented_version =
        "   .version 6.0\n.target sm_80\n.address_size 64\n.visible .entry k() { ret; }\n";
    assert_eq!(validate_ptx(indented_version, "sm_80"), Ok(()));
}

#[test]
fn version_is_checked_before_target_and_target_before_address_and_entry() {
    let neither = ".address_size 32\n";
    assert_eq!(
        validate_ptx(neither, "sm_80"),
        Err(PtxValidationError::MissingVersion)
    );
    let no_version_with_target = ".target sm_90\n.address_size 64\n.visible .entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(no_version_with_target, "sm_80"),
        Err(PtxValidationError::MissingVersion)
    );
    let wrong_target_no_address = ".version 8.0\n.target sm_90\n.visible .entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(wrong_target_no_address, "sm_80"),
        Err(PtxValidationError::TargetMismatch {
            expected: "sm_80".to_string(),
            found: "sm_90".to_string(),
        })
    );
    let no_target_no_address = ".version 8.0\n.visible .entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(no_target_no_address, "sm_80"),
        Err(PtxValidationError::MissingTarget)
    );
    let wrong_target_bare_entry =
        ".version 8.0\n.target sm_90\n.address_size 64\n.entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(wrong_target_bare_entry, "sm_80"),
        Err(PtxValidationError::TargetMismatch {
            expected: "sm_80".to_string(),
            found: "sm_90".to_string(),
        })
    );
    let no_address_bare_entry = ".version 8.0\n.target sm_80\n.entry k() { ret; }\n";
    assert_eq!(
        validate_ptx(no_address_bare_entry, "sm_80"),
        Err(PtxValidationError::MissingAddressSize)
    );
}
