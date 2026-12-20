//! Pins `PythonOracle::capture`: a missing source file is a `Capture` error
//! that names the path; a module whose `main()` exits 0 yields its stdout as
//! the single output; a module whose `main()` raises yields a `Capture` error
//! built from the non-zero exit. The two python3 tests skip with a warning
//! when `python3` is not on PATH, as the crate's other python3 tests do.

use serde_json::json;
use std::path::PathBuf;
use xpile_oracle::{CapturedOutputs, Fixture, Oracle, OracleError, PythonOracle};

fn target_tmp_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&dir).expect("create the target tmp dir");
    dir
}

/// Writes `program` to a file named after `name`, runs `capture` on it, and
/// removes the file again.
fn capture_program(name: &str, program: &str) -> Result<CapturedOutputs, OracleError> {
    let path = target_tmp_dir().join(format!("python_capture_{name}.py"));
    std::fs::write(&path, program).expect("write the Python module");
    let fixture = Fixture { inputs: vec![] };
    let result = PythonOracle::new().capture(&path, &fixture);
    let _ = std::fs::remove_file(&path);
    result
}

#[test]
fn missing_source_file_is_a_capture_error_naming_that_path() {
    let dir = target_tmp_dir();
    let fixture = Fixture { inputs: vec![] };
    for name in ["absent_alpha", "absent_beta"] {
        let path = dir.join(format!("python_capture_{name}.py"));
        match PythonOracle::new().capture(&path, &fixture) {
            Err(OracleError::Capture(msg)) => {
                assert!(msg.starts_with("reading "), "got: {msg}");
                assert!(
                    msg.contains(&format!("python_capture_{name}.py")),
                    "got: {msg}"
                );
            }
            other => panic!("expected a capture error, got {other:?}"),
        }
    }
}

#[test]
fn main_stdout_is_the_single_output_for_each_module() {
    if !PythonOracle::available() {
        eprintln!("warning: python3 not on PATH; skipping CPython capture test");
        return;
    }
    let two_lines = "def main() -> None:\n    print(2 + 3)\n    print('ok')";
    let captured = capture_program("two_lines", two_lines).expect("python3 runs");
    assert_eq!(captured.outputs, vec![json!("5\nok")]);

    let product = "def main() -> None:\n    print(6 * 7)";
    let captured = capture_program("product", product).expect("python3 runs");
    assert_eq!(captured.outputs, vec![json!("42")]);
}

#[test]
fn main_that_raises_is_a_capture_error_from_the_nonzero_exit() {
    if !PythonOracle::available() {
        eprintln!("warning: python3 not on PATH; skipping CPython raise test");
        return;
    }
    for message in ["boom", "bang"] {
        let program = format!("def main() -> None:\n    raise ValueError('{message}')");
        match capture_program(&format!("raises_{message}"), &program) {
            Err(OracleError::Capture(msg)) => {
                assert!(msg.starts_with("python3 exited"), "got: {msg}");
                assert!(
                    msg.contains(&format!("ValueError: {message}")),
                    "got: {msg}"
                );
            }
            other => panic!("expected a capture error, got {other:?}"),
        }
    }
}
