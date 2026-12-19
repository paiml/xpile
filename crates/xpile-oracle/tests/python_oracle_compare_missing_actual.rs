//! Pins `PythonOracle::compare` when the actual side has no first output.
//! The missing actual output is read as the empty string, so the result is
//! the diff of the expected stdout against "". Pure comparison logic: no
//! python3 is needed.

use serde_json::json;
use xpile_oracle::{CapturedOutputs, ComparisonResult, Oracle, PythonOracle};

fn outputs(values: Vec<serde_json::Value>) -> CapturedOutputs {
    CapturedOutputs { outputs: values }
}

fn divergence(result: ComparisonResult) -> (usize, String, String) {
    match result {
        ComparisonResult::Divergence {
            index,
            expected,
            actual,
        } => (index, expected, actual),
        ComparisonResult::Match => panic!("expected a divergence, got a match"),
    }
}

#[test]
fn missing_actual_output_diverges_at_line_zero_with_the_expected_first_line() {
    // Two different expected texts: a hardcoded expected line fails one of them.
    let oracle = PythonOracle::new();
    let (index, expected, actual) =
        divergence(oracle.compare(&outputs(vec![json!("ab\ncd")]), &outputs(vec![])));
    assert_eq!(index, 0);
    assert_eq!(expected, "ab");
    assert_eq!(actual, "<no line>");

    let (index, expected, actual) =
        divergence(oracle.compare(&outputs(vec![json!("q")]), &outputs(vec![])));
    assert_eq!(index, 0);
    assert_eq!(expected, "q");
    assert_eq!(actual, "<no line>");
}

#[test]
fn missing_actual_and_missing_expected_outputs_match() {
    let oracle = PythonOracle::new();
    assert!(matches!(
        oracle.compare(&outputs(vec![]), &outputs(vec![])),
        ComparisonResult::Match
    ));
}

#[test]
fn missing_actual_output_equals_an_empty_string_output_one_step_away_from_a_blank_line() {
    let oracle = PythonOracle::new();
    let expected = outputs(vec![json!("x")]);

    // A missing output and an empty-string output both read as "" and so
    // have no lines: the actual side shows "<no line>".
    let (index, exp, act) = divergence(oracle.compare(&expected, &outputs(vec![])));
    assert_eq!((index, exp.as_str(), act.as_str()), (0, "x", "<no line>"));
    let (index, exp, act) = divergence(oracle.compare(&expected, &outputs(vec![json!("")])));
    assert_eq!((index, exp.as_str(), act.as_str()), (0, "x", "<no line>"));

    // One step on: a single newline is one empty line, so the actual side is "".
    let (index, exp, act) = divergence(oracle.compare(&expected, &outputs(vec![json!("\n")])));
    assert_eq!((index, exp.as_str(), act.as_str()), (0, "x", ""));
}
