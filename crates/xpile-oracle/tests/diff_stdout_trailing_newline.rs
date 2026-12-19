//! `diff_stdout` on inputs that differ only by a trailing newline.

use xpile_oracle::{diff_stdout, ComparisonResult};

fn divergence(reference: &str, actual: &str) -> (usize, String, String) {
    match diff_stdout(reference, actual) {
        ComparisonResult::Divergence {
            index,
            expected,
            actual,
        } => (index, expected, actual),
        ComparisonResult::Match => {
            panic!("expected a divergence for {reference:?} against {actual:?}")
        }
    }
}

#[test]
fn trailing_newline_only_difference_reports_index_after_two_lines() {
    let (index, expected, actual) = divergence("1\n2\n", "1\n2");
    assert_eq!(index, 2);
    assert_eq!(expected, "<no line>");
    assert_eq!(actual, "<no line>");
}

#[test]
fn trailing_newline_only_difference_reports_index_after_three_lines_with_sides_swapped() {
    let (index, expected, actual) = divergence("a\nb\nc", "a\nb\nc\n");
    assert_eq!(index, 3);
    assert_eq!(expected, "<no line>");
    assert_eq!(actual, "<no line>");
}

#[test]
fn trailing_newline_after_a_single_line_reports_index_one() {
    let (index, expected, actual) = divergence("x\n", "x");
    assert_eq!(index, 1);
    assert_eq!(expected, "<no line>");
    assert_eq!(actual, "<no line>");
}
