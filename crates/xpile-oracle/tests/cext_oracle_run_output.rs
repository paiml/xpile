//! Pins how `CExtensionOracle::capture` reads the driver's stdout after the
//! driver has run: blank output lines are skipped, a line that is not an
//! integer is refused with a `parsing C output` message, and a driver that
//! dies is refused with a `C binary exited` message.
//!
//! Each test uses its own symbol, so the temporary driver file names (which
//! include the symbol) never collide when the tests run in parallel.

use serde_json::json;
use std::path::PathBuf;
use xpile_oracle::{CExtensionOracle, CapturedOutputs, Fixture, Oracle, OracleError};

/// Writes `c_source` to a file under the target tmp dir and runs `capture`
/// on it with `inputs`.
fn capture_c(
    name: &str,
    symbol: &str,
    c_source: &str,
    inputs: Vec<serde_json::Value>,
) -> Result<CapturedOutputs, OracleError> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("create the target tmp dir");
    let source = dir.join(format!("cext_run_output_{name}.c"));
    std::fs::write(&source, c_source).expect("write the C source");
    let fixture = Fixture { inputs };
    let result = CExtensionOracle::new(symbol).capture(&source, &fixture);
    let _ = std::fs::remove_file(&source);
    result
}

#[test]
fn blank_and_whitespace_only_output_lines_are_skipped_before_parsing() {
    if !CExtensionOracle::available() {
        eprintln!("warning: cc not on PATH; skipping blank-line output test");
        return;
    }
    // Before each result the function prints one empty line and one line of
    // spaces. Inputs 2 and 3 give 4 and 9, so a hardcoded result fails one.
    let src = "#include <stdio.h>\n\
               int cext_blank_probe(int x) { printf(\"\\n  \\n\"); return x * x; }\n";
    let captured = capture_c("blank", "cext_blank_probe", src, vec![json!(2), json!(3)])
        .expect("blank lines are skipped and the results are captured");
    assert_eq!(captured.outputs, vec![json!(4), json!(9)]);
}

#[test]
fn a_non_integer_output_line_is_refused_with_the_parsing_prefix() {
    if !CExtensionOracle::available() {
        eprintln!("warning: cc not on PATH; skipping non-integer output test");
        return;
    }
    // The function prints `ready` before its result, so the first non-blank
    // stdout line is not an integer.
    let src = "#include <stdio.h>\n\
               int cext_text_probe(int x) { printf(\"ready\\n\"); return x; }\n";
    match capture_c("text", "cext_text_probe", src, vec![json!(5)]) {
        Err(OracleError::Capture(msg)) => {
            assert!(msg.starts_with("parsing C output `ready`: "), "got: {msg}");
        }
        other => panic!("expected a parse refusal, got {other:?}"),
    }
}

#[test]
fn a_driver_that_traps_is_refused_with_the_binary_exited_prefix() {
    if !CExtensionOracle::available() {
        eprintln!("warning: cc not on PATH; skipping abnormal-exit test");
        return;
    }
    // `__builtin_trap` stops the driver process before any result is printed.
    let src = "int cext_trap_probe(int x) { __builtin_trap(); return x; }\n";
    match capture_c("trap", "cext_trap_probe", src, vec![json!(7)]) {
        Err(OracleError::Capture(msg)) => {
            assert!(msg.starts_with("C binary exited "), "got: {msg}");
        }
        other => panic!("expected an exit refusal, got {other:?}"),
    }
}
