//! Pins `RepairOutcome::source` for the matching variants: each returns the text
//! it stores.

use xpile_agent::RepairOutcome;

#[test]
fn already_matching_source_returns_the_stored_text_for_two_inputs() {
    let first = RepairOutcome::AlreadyMatching {
        source: "fn main() {}\n".to_string(),
    };
    let second = RepairOutcome::AlreadyMatching {
        source: "let total = 7;".to_string(),
    };
    assert_eq!(first.source(), Some("fn main() {}\n"));
    assert_eq!(second.source(), Some("let total = 7;"));
}

#[test]
fn repaired_source_returns_the_stored_text_after_one_and_after_four_iterations() {
    let one = RepairOutcome::Repaired {
        iterations: 1,
        source: "a".to_string(),
    };
    let four = RepairOutcome::Repaired {
        iterations: 4,
        source: "b".to_string(),
    };
    assert_eq!(one.source(), Some("a"));
    assert_eq!(four.source(), Some("b"));
}
