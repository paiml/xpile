//! Boundary pins for `validate_spirv`, the CPU-only SPIR-V header gate.
//!
//! The unit tests in `src/lib.rs` already cover a 4-word refusal, a 5-word
//! pass and a zero bound with word 4 equal to zero. These tests add what they
//! leave open: the word count reported in the refusal message (1, 3 and 4
//! words), a zero id-bound with a non-zero word 4 (so a read of the wrong
//! word is caught), and non-zero bounds of 7, 42 and 1000.

use xpile_spirv_codegen::{validate_spirv, SpirvCompileError, SPIRV_MAGIC};

/// SPIR-V 1.3 version word (`0x00010300`).
const VERSION_1_3: u32 = 0x0001_0300;

fn spv_error_message(words: &[u32]) -> String {
    match validate_spirv(words) {
        Err(SpirvCompileError::SpvEmit(msg)) => msg,
        other => panic!("expected an SpvEmit refusal for {words:?}, got {other:?}"),
    }
}

#[test]
fn four_words_is_one_under_the_header_floor() {
    let msg = spv_error_message(&[SPIRV_MAGIC, VERSION_1_3, 0, 7]);
    assert!(
        msg.contains("truncated SPIR-V header: 4 words"),
        "got: {msg}"
    );
}

#[test]
fn five_words_is_exactly_the_header_floor_and_passes() {
    assert_eq!(validate_spirv(&[SPIRV_MAGIC, VERSION_1_3, 0, 7, 0]), Ok(()));
}

#[test]
fn truncation_message_reports_the_actual_word_count() {
    // Two different lengths, so a hardcoded count in the message fails one.
    let one = spv_error_message(&[SPIRV_MAGIC]);
    assert!(
        one.contains("truncated SPIR-V header: 1 words"),
        "got: {one}"
    );
    let three = spv_error_message(&[SPIRV_MAGIC, VERSION_1_3, 0]);
    assert!(
        three.contains("truncated SPIR-V header: 3 words"),
        "got: {three}"
    );
}

#[test]
fn zero_id_bound_at_word_three_is_refused() {
    // Word 4 is non-zero, so a gate that reads the wrong index would pass.
    let msg = spv_error_message(&[SPIRV_MAGIC, VERSION_1_3, 0, 0, 9]);
    assert!(msg.contains("id-bound is zero"), "got: {msg}");
}

#[test]
fn id_bound_one_step_above_zero_passes() {
    assert_eq!(validate_spirv(&[SPIRV_MAGIC, VERSION_1_3, 0, 1, 0]), Ok(()));
}

#[test]
fn any_nonzero_id_bound_passes_with_different_values() {
    // Two different bounds, so a gate that only accepts one value fails.
    assert_eq!(
        validate_spirv(&[SPIRV_MAGIC, VERSION_1_3, 7, 42, 0]),
        Ok(())
    );
    assert_eq!(
        validate_spirv(&[SPIRV_MAGIC, VERSION_1_3, 7, 1000, 0]),
        Ok(())
    );
}
