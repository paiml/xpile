//! `FfiReturnCastRepair::apply` driven through the public `RepairRule` trait.
//! The rule must fire only on a type-mismatch symptom, and the cast it inserts
//! must use the rule's `native` field. Nothing here touches a toolchain.

use xpile_agent::{FfiReturnCastRepair, RepairRule, Symptom};

/// A wrapper whose tail is a bare `__r` line, so the rule has a line to rewrite.
const SHIM: &str = "pub fn shim(x: u8) -> u8 {\n    let __r = x;\n    __r\n}\n";

/// `SHIM` after the return cast is inserted with `native = "u8"`.
const SHIM_CAST_U8: &str = "pub fn shim(x: u8) -> u8 {\n    let __r = x;\n    __r as u8\n}\n";

fn rule() -> FfiReturnCastRepair {
    FfiReturnCastRepair {
        native: "u8".to_string(),
    }
}

#[test]
fn return_cast_fires_on_e0308_and_casts_to_the_native_field() {
    // No `mismatched types` text in this stderr: only the `E0308` code can match.
    let symptom = Symptom::BuildError {
        stderr: "error[E0308]: expected `u8`, found `i64`".to_string(),
    };
    assert_eq!(rule().apply(&symptom, SHIM).as_deref(), Some(SHIM_CAST_U8));
}

#[test]
fn return_cast_fires_on_mismatched_types_text_without_an_error_code() {
    // No `E0308` in this stderr: only the `mismatched types` text can match.
    let symptom = Symptom::BuildError {
        stderr: "mismatched types: expected `u8`, found `i64`".to_string(),
    };
    assert_eq!(rule().apply(&symptom, SHIM).as_deref(), Some(SHIM_CAST_U8));
}

#[test]
fn return_cast_declines_on_a_divergence_and_on_an_unrelated_build_error() {
    // SHIM still has its bare `__r` tail, so only the symptom gate can decline.
    let divergence = Symptom::Divergence {
        index: 0,
        expected: "7".to_string(),
        actual: "8".to_string(),
    };
    assert!(rule().apply(&divergence, SHIM).is_none());

    let unrelated = Symptom::BuildError {
        stderr: "error[E0425]: cannot find value `y` in this scope".to_string(),
    };
    assert!(rule().apply(&unrelated, SHIM).is_none());
}
