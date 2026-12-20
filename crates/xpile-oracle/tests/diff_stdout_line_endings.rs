//! `diff_stdout` on line endings and on empty output.
//!
//! `str::lines` strips a `\r\n` terminator, so CRLF text and LF text compare
//! equal line by line even though the strings are not byte-identical. A lone
//! `\r` is not a line break. An empty string has no lines, while `"\n"` has one
//! empty line.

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
fn crlf_text_with_the_same_lines_as_lf_text_diverges_past_the_last_line() {
    // Every line compares equal, so the index is one past the last line.
    let (index, expected, actual) = divergence("a\r\nb\r\nc", "a\nb\nc");
    assert_eq!(index, 3);
    assert_eq!(expected, "<no line>");
    assert_eq!(actual, "<no line>");

    let (index, expected, actual) = divergence("p\r\nq", "p\nq");
    assert_eq!(index, 2);
    assert_eq!(expected, "<no line>");
    assert_eq!(actual, "<no line>");
}

#[test]
fn crlf_text_shorter_than_lf_text_reports_the_first_extra_lf_line() {
    let (index, expected, actual) = divergence("a\r\nb", "a\nb\nc");
    assert_eq!(index, 2);
    assert_eq!(expected, "<no line>");
    assert_eq!(actual, "c");
}

#[test]
fn a_lone_carriage_return_is_not_a_line_break() {
    let (index, expected, actual) = divergence("a\rb", "a\nb");
    assert_eq!(index, 0);
    assert_eq!(expected, "a\rb");
    assert_eq!(actual, "a");

    let (index, expected, actual) = divergence("x\ry\rz", "x\ny");
    assert_eq!(index, 0);
    assert_eq!(expected, "x\ry\rz");
    assert_eq!(actual, "x");
}

#[test]
fn empty_output_has_no_line_while_a_single_newline_has_one_empty_line() {
    let (index, expected, actual) = divergence("", "\n");
    assert_eq!(index, 0);
    assert_eq!(expected, "<no line>");
    assert_eq!(actual, "");

    let (index, expected, actual) = divergence("\n", "");
    assert_eq!(index, 0);
    assert_eq!(expected, "");
    assert_eq!(actual, "<no line>");
}

#[test]
fn two_empty_outputs_match() {
    assert!(matches!(diff_stdout("", ""), ComparisonResult::Match));
}
