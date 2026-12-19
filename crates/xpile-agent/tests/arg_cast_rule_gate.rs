//! `FfiArgCastRepair::apply` driven through the public `RepairRule` trait.
//! The rule must fire on a type-mismatch symptom, cast each argument of the
//! named call with the rule's `abi` field, and decline when the symptom is
//! unrelated or the named call is absent. Nothing here touches a toolchain.

use xpile_agent::{FfiArgCastRepair, RepairRule, Symptom};

/// A two-argument C call with an uncast argument list; the extern declaration
/// also names `add(`, so the rule must skip it and rewrite the call site only.
const SHIM: &str = "unsafe extern \"C\" {\n    fn add(a: ::std::os::raw::c_int, b: ::std::os::raw::c_int) -> ::std::os::raw::c_int;\n}\npub fn shim(a: i64, b: i64) -> i64 {\n    let __r = unsafe { add(a, b) };\n    __r\n}\n";

/// `SHIM` after the argument cast is inserted with `abi = "::std::os::raw::c_int"`.
const SHIM_CAST_C_INT: &str = "unsafe extern \"C\" {\n    fn add(a: ::std::os::raw::c_int, b: ::std::os::raw::c_int) -> ::std::os::raw::c_int;\n}\npub fn shim(a: i64, b: i64) -> i64 {\n    let __r = unsafe { add(a as ::std::os::raw::c_int, b as ::std::os::raw::c_int) };\n    __r\n}\n";

/// `SHIM` after the argument cast is inserted with `abi = "i64"`.
const SHIM_CAST_I64: &str = "unsafe extern \"C\" {\n    fn add(a: ::std::os::raw::c_int, b: ::std::os::raw::c_int) -> ::std::os::raw::c_int;\n}\npub fn shim(a: i64, b: i64) -> i64 {\n    let __r = unsafe { add(a as i64, b as i64) };\n    __r\n}\n";

fn rule(symbol: &str, abi: &str) -> FfiArgCastRepair {
    FfiArgCastRepair {
        symbol: symbol.to_string(),
        abi: abi.to_string(),
    }
}

#[test]
fn arg_cast_fires_on_e0308_and_casts_each_argument_to_the_rule_abi() {
    // The stderr carries the `E0308` code only, so the code path alone can match.
    let symptom = Symptom::BuildError {
        stderr: "error[E0308]: expected `c_int`, found `i64`".to_string(),
    };
    assert_eq!(
        rule("add", "::std::os::raw::c_int")
            .apply(&symptom, SHIM)
            .as_deref(),
        Some(SHIM_CAST_C_INT)
    );
}

#[test]
fn arg_cast_fires_on_mismatched_types_text_without_an_error_code() {
    // No `E0308` in this stderr: only the `mismatched types` text can match.
    // A second abi value, so a cast type fixed in the rule cannot pass both tests.
    let symptom = Symptom::BuildError {
        stderr: "mismatched types: expected `c_int`, found `i64`".to_string(),
    };
    assert_eq!(
        rule("add", "i64").apply(&symptom, SHIM).as_deref(),
        Some(SHIM_CAST_I64)
    );
}

#[test]
fn arg_cast_declines_on_an_unrelated_build_error() {
    // SHIM still has uncast arguments, so only the symptom gate can decline.
    let unrelated = Symptom::BuildError {
        stderr: "error[E0425]: cannot find value `y` in this scope".to_string(),
    };
    assert!(rule("add", "::std::os::raw::c_int")
        .apply(&unrelated, SHIM)
        .is_none());
}

#[test]
fn arg_cast_declines_when_the_rule_symbol_is_not_called_in_the_candidate() {
    // The E0308 symptom matches, and SHIM has no `sub(` call, so the rule declines.
    let symptom = Symptom::BuildError {
        stderr: "error[E0308]: expected `c_int`, found `i64`".to_string(),
    };
    assert!(rule("sub", "::std::os::raw::c_int")
        .apply(&symptom, SHIM)
        .is_none());
}
