//! Pins the `cc` failure path of `CExtensionOracle::capture`: a C source that
//! the compiler rejects is refused with a `Capture` error whose message starts
//! with `cc failed: `, and the same function with its one missing character
//! restored is compiled and run.
//!
//! Each test uses its own symbol, so the temporary driver file names (which
//! include the symbol) never collide when the tests run in parallel.

use serde_json::json;
use std::path::PathBuf;
use xpile_oracle::{CExtensionOracle, Fixture, Oracle, OracleError};

const CC_FAILED_PREFIX: &str = "cc failed: ";

/// Writes `c_source` to a file under the target tmp dir and runs `capture`
/// on it with `inputs`.
fn capture_c(
    name: &str,
    symbol: &str,
    c_source: &str,
    inputs: Vec<serde_json::Value>,
) -> Result<xpile_oracle::CapturedOutputs, OracleError> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("create the target tmp dir");
    let source = dir.join(format!("cext_cc_failure_{name}.c"));
    std::fs::write(&source, c_source).expect("write the C source");
    let fixture = Fixture { inputs };
    let result = CExtensionOracle::new(symbol).capture(&source, &fixture);
    let _ = std::fs::remove_file(&source);
    result
}

/// Asserts that `capture` refused the source with a `cc failed: ` message
/// that carries the compiler's own text after the prefix.
fn assert_cc_refusal(result: Result<xpile_oracle::CapturedOutputs, OracleError>) {
    match result {
        Err(OracleError::Capture(msg)) => {
            assert!(msg.starts_with(CC_FAILED_PREFIX), "got: {msg}");
            assert!(
                msg.len() > CC_FAILED_PREFIX.len(),
                "the compiler text after the prefix is empty: {msg}"
            );
        }
        other => panic!("expected a cc refusal, got {other:?}"),
    }
}

#[test]
fn a_missing_closing_brace_is_refused_with_the_cc_failed_prefix() {
    if !CExtensionOracle::available() {
        eprintln!("warning: cc not on PATH; skipping cc-failure refusal test");
        return;
    }
    let broken = "int cext_brace_probe(int x) { return x * x;\n";
    let result = capture_c("brace", "cext_brace_probe", broken, vec![json!(7)]);
    assert_cc_refusal(result);
}

#[test]
fn a_missing_semicolon_is_refused_with_the_cc_failed_prefix() {
    if !CExtensionOracle::available() {
        eprintln!("warning: cc not on PATH; skipping cc-failure refusal test");
        return;
    }
    let broken = "int cext_semi_probe(int x) { return x * x }\n";
    let result = capture_c("semi", "cext_semi_probe", broken, vec![json!(7)]);
    assert_cc_refusal(result);
}

#[test]
fn the_same_function_with_its_closing_brace_restored_compiles_and_captures_squares() {
    if !CExtensionOracle::available() {
        eprintln!("warning: cc not on PATH; skipping cc-failure boundary test");
        return;
    }
    // One step past the broken source above: the brace is present, so cc
    // accepts the file. Two inputs, so a hardcoded result fails one of them.
    let fixed = "int cext_fixed_probe(int x) { return x * x; }\n";
    let captured = capture_c(
        "fixed",
        "cext_fixed_probe",
        fixed,
        vec![json!(7), json!(12)],
    )
    .expect("a compilable source captures");
    assert_eq!(captured.outputs, vec![json!(49), json!(144)]);
}
