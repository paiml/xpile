//! `CFrontend::parse_and_lower` refuses an expression whose primary position
//! holds a token that cannot start an expression (a `)` or `;` after a binary
//! operator, or the end of input). The refusal is a `FrontendError::Lower`
//! whose text names the offending token and says it occurred `in expression`.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::{Frontend, FrontendError};

/// The refusal text for `source`, or a panic if it lowered cleanly or failed
/// with a different kind of error. The refusal is a `FrontendError::Lower`.
fn parse_failure(source: &str) -> String {
    match CFrontend.parse_and_lower(Path::new("refusal.c"), source) {
        Err(FrontendError::Lower(msg)) => msg,
        Err(other) => panic!("expected a lowering refusal, got {other:?}"),
        Ok(_) => panic!("expected a refusal, but {source:?} lowered"),
    }
}

#[test]
fn semicolon_where_an_operand_belongs_is_refused_in_expression() {
    let msg = parse_failure("int f(int x) { return x + ; }");
    assert!(
        msg.contains("unexpected token Some(Semi) in expression"),
        "the `;` is named as the unexpected token: {msg}"
    );
}

#[test]
fn closing_paren_where_an_operand_belongs_names_that_token() {
    // A different offending token, so a hardcoded token name fails one of them.
    let msg = parse_failure("int f(int x) { return x * ); }");
    assert!(
        msg.contains("unexpected token Some(RParen) in expression"),
        "the `)` is named as the unexpected token: {msg}"
    );
    assert!(
        !msg.contains("Semi"),
        "the message names only the token that was actually found: {msg}"
    );
}

#[test]
fn end_of_input_where_an_operand_belongs_is_refused_as_none() {
    // The input ends straight after the operator: nothing to bump.
    let msg = parse_failure("int f(int x) { return x -");
    assert!(
        msg.contains("unexpected token None in expression"),
        "end of input is named as `None`: {msg}"
    );
}
