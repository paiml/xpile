//! Pins `AliasSemantics::is_reference` for each binding model and for the
//! default. Lowering branches on this predicate, so a wrong answer would
//! silently pick the wrong alias dispositions for a target.

use xpile_frontend::AliasSemantics;

#[test]
fn reference_semantics_reports_reference() {
    assert!(AliasSemantics::Reference.is_reference());
}

#[test]
fn value_semantics_and_the_default_do_not_report_reference() {
    assert!(!AliasSemantics::Value.is_reference());
    assert!(!AliasSemantics::default().is_reference());
}
