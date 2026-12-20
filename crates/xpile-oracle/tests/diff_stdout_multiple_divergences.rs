//! `diff_stdout` on inputs whose lines differ in more than one place.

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
fn reports_the_first_of_two_differing_lines_in_a_middle_position() {
    let (index, expected, actual) = divergence("a\nb\nc", "a\nX\nY");
    assert_eq!(index, 1);
    assert_eq!(expected, "b");
    assert_eq!(actual, "X");

    let (index, expected, actual) = divergence("p\nq\nr\ns", "p\nq\nZ\nW");
    assert_eq!(index, 2);
    assert_eq!(expected, "r");
    assert_eq!(actual, "Z");
}

#[test]
fn reports_a_first_line_difference_even_when_later_lines_also_differ() {
    let (index, expected, actual) = divergence("a\nb\nc", "X\nb\nZ");
    assert_eq!(index, 0);
    assert_eq!(expected, "a");
    assert_eq!(actual, "X");

    let (index, expected, actual) = divergence("1\n2", "9\n8");
    assert_eq!(index, 0);
    assert_eq!(expected, "1");
    assert_eq!(actual, "9");
}

#[test]
fn reports_a_last_line_only_difference_at_the_last_index() {
    let (index, expected, actual) = divergence("a\nb\nc", "a\nb\nZ");
    assert_eq!(index, 2);
    assert_eq!(expected, "c");
    assert_eq!(actual, "Z");

    let (index, expected, actual) = divergence("1\n2\n3\n4", "1\n2\n3\nQ");
    assert_eq!(index, 3);
    assert_eq!(expected, "4");
    assert_eq!(actual, "Q");
}
