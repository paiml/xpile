//! Pins `CExtensionOracle::compare`: element-wise divergence and the
//! output-count fallback. This is pure comparison logic, so no C toolchain
//! is needed.

use serde_json::json;
use xpile_oracle::{CExtensionOracle, CapturedOutputs, ComparisonResult, Oracle};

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
fn identical_three_output_and_one_output_sequences_match() {
    let oracle = CExtensionOracle::new("square_sum");
    let three = outputs(vec![json!(4), json!(9), json!(49)]);
    let one = outputs(vec![json!(7)]);
    assert!(matches!(
        oracle.compare(&three, &three.clone()),
        ComparisonResult::Match
    ));
    assert!(matches!(
        oracle.compare(&one, &one.clone()),
        ComparisonResult::Match
    ));
}

#[test]
fn first_differing_element_is_reported_with_its_index_and_both_values() {
    let oracle = CExtensionOracle::new("square_sum");
    let expected = outputs(vec![json!(4), json!(9), json!(49)]);
    let differs_at_start = outputs(vec![json!(5), json!(9), json!(49)]);
    let differs_at_end = outputs(vec![json!(4), json!(9), json!(50)]);
    assert_eq!(
        divergence(oracle.compare(&expected, &differs_at_start)),
        (0, "4".to_string(), "5".to_string())
    );
    assert_eq!(
        divergence(oracle.compare(&expected, &differs_at_end)),
        (2, "49".to_string(), "50".to_string())
    );
}

#[test]
fn element_divergence_is_reported_before_a_length_difference() {
    let oracle = CExtensionOracle::new("square_sum");
    let expected = outputs(vec![json!(4), json!(8)]);
    let actual = outputs(vec![json!(4), json!(9), json!(1)]);
    assert_eq!(
        divergence(oracle.compare(&expected, &actual)),
        (1, "8".to_string(), "9".to_string())
    );
}

#[test]
fn length_mismatch_reports_both_output_counts_in_either_direction() {
    let oracle = CExtensionOracle::new("square_sum");
    let three = outputs(vec![json!(4), json!(9), json!(49)]);
    let one = outputs(vec![json!(4)]);
    assert_eq!(
        divergence(oracle.compare(&three, &one)),
        (1, "3 output(s)".to_string(), "1 output(s)".to_string())
    );
    assert_eq!(
        divergence(oracle.compare(&one, &three)),
        (1, "1 output(s)".to_string(), "3 output(s)".to_string())
    );
}
