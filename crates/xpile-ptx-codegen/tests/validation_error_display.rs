//! Pins the `Display` text of each [`PtxValidationError`] variant.
//!
//! The `validate_ptx` tests match on the variants themselves; nothing else
//! asserts the sentence a reader gets when the PTX gate refuses an artifact.

use xpile_ptx_codegen::PtxValidationError;

#[test]
fn missing_directive_messages_name_the_version_and_target_directives() {
    assert_eq!(
        PtxValidationError::MissingVersion.to_string(),
        "PTX is missing a `.version` directive"
    );
    assert_eq!(
        PtxValidationError::MissingTarget.to_string(),
        "PTX is missing a `.target` directive"
    );
}

#[test]
fn missing_address_size_and_entry_messages_name_their_directives() {
    assert_eq!(
        PtxValidationError::MissingAddressSize.to_string(),
        "PTX is missing `.address_size 64`"
    );
    assert_eq!(
        PtxValidationError::MissingEntry.to_string(),
        "PTX has no `.visible .entry` kernel"
    );
}

#[test]
fn target_mismatch_message_puts_found_before_expected_for_two_inputs() {
    let first = PtxValidationError::TargetMismatch {
        expected: "sm_80".to_string(),
        found: "sm_70".to_string(),
    };
    assert_eq!(
        first.to_string(),
        "PTX `.target sm_70` does not match requested compute capability `sm_80`"
    );
    let second = PtxValidationError::TargetMismatch {
        expected: "sm_89".to_string(),
        found: "sm_121".to_string(),
    };
    assert_eq!(
        second.to_string(),
        "PTX `.target sm_121` does not match requested compute capability `sm_89`"
    );
}

#[test]
fn each_variant_has_a_distinct_message() {
    let messages = [
        PtxValidationError::MissingVersion.to_string(),
        PtxValidationError::MissingTarget.to_string(),
        PtxValidationError::TargetMismatch {
            expected: "sm_80".to_string(),
            found: "sm_70".to_string(),
        }
        .to_string(),
        PtxValidationError::MissingAddressSize.to_string(),
        PtxValidationError::MissingEntry.to_string(),
    ];
    for (i, a) in messages.iter().enumerate() {
        for b in &messages[i + 1..] {
            assert_ne!(a, b);
        }
    }
}
