//! Pins the fixture-input check in `CExtensionOracle::capture`: every
//! fixture input must be a JSON integer. The check runs before the C source
//! is compiled, so these refusals need no C toolchain.

use serde_json::json;
use std::path::PathBuf;
use xpile_oracle::{CExtensionOracle, Fixture, Oracle, OracleError};

const C_SOURCE: &str = "int square_sum(int x) { return x * x; }\n";

/// Runs `capture` with `inputs` and returns the message of the `Capture`
/// refusal. Any other outcome fails the test.
fn capture_refusal(name: &str, inputs: Vec<serde_json::Value>) -> String {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("create the target tmp dir");
    let source = dir.join(format!("cext_capture_inputs_{name}.c"));
    std::fs::write(&source, C_SOURCE).expect("write the C source");
    let fixture = Fixture { inputs };
    let result = CExtensionOracle::new("square_sum").capture(&source, &fixture);
    let _ = std::fs::remove_file(&source);
    match result {
        Err(OracleError::Capture(msg)) => msg,
        other => panic!("expected a capture refusal, got {other:?}"),
    }
}

#[test]
fn string_fixture_input_is_refused_with_its_json_text() {
    let msg = capture_refusal("string_input", vec![json!("7")]);
    assert_eq!(msg, "C oracle fixture input is not an integer: \"7\"");
}

#[test]
fn fractional_fixture_input_is_refused_rather_than_truncated() {
    let msg = capture_refusal("fractional_input", vec![json!(1.5)]);
    assert_eq!(msg, "C oracle fixture input is not an integer: 1.5");
}

#[test]
fn i64_max_passes_the_integer_check_and_one_above_it_is_refused() {
    // The refusal names 2^63, so i64::MAX (listed first) passed the check.
    let msg = capture_refusal(
        "i64_boundary",
        vec![json!(i64::MAX), json!(i64::MAX as u64 + 1)],
    );
    assert_eq!(
        msg,
        "C oracle fixture input is not an integer: 9223372036854775808"
    );
}

#[test]
fn the_first_refused_input_is_the_one_named_when_several_are_refused() {
    // The leading 3 is a valid integer; "a" is the first refused input.
    let msg = capture_refusal("first_refused", vec![json!(3), json!("a"), json!(2.5)]);
    assert_eq!(msg, "C oracle fixture input is not an integer: \"a\"");
}
