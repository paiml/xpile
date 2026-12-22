//! Pins the refusal of a C token that is not a scalar base type, through the
//! public `CFrontend::parse_and_lower`. The refusal lives in the private
//! `parse_c_base_type`: every return type and every parameter type goes
//! through it, so `void` in either place must come back as an error that
//! names the expected scalar list and the token it found. No in-crate or
//! integration test asserted this message before.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::{Frontend, FrontendError};

fn lower(src: &str) -> Result<xpile_meta_hir::Module, FrontendError> {
    CFrontend.parse_and_lower(Path::new("unit.c"), src)
}

fn refusal_message(src: &str) -> String {
    match lower(src) {
        Ok(_) => panic!("`{src}` must be refused"),
        Err(FrontendError::Lower(msg)) => msg,
        Err(other) => panic!("a refusal of `{src}` must be Lower, got {other:?}"),
    }
}

#[test]
fn void_return_type_is_refused_naming_the_scalar_list_and_the_token() {
    // Two different functions: one with no parameters, one with a parameter.
    for src in [
        "void f(void) { return 1; }\n",
        "void g(int a) { return a; }\n",
    ] {
        let msg = refusal_message(src);
        assert!(
            msg.contains("expected a C scalar type"),
            "the refusal of `{src}` must open with the scalar-type message, got: {msg}"
        );
        assert!(
            msg.contains("found Some(Void)"),
            "the refusal of `{src}` must name the token it found, got: {msg}"
        );
    }
}

#[test]
fn void_parameter_is_refused_while_a_long_parameter_lowers() {
    // Boundary pair: the same position holds `long` (accepted) or `void` (refused).
    let accepted = lower("int h(int a, long b) { return a; }\n");
    assert!(
        accepted.is_ok(),
        "a `long` parameter is a scalar and must lower: {accepted:?}"
    );

    let msg = refusal_message("int h(int a, void b) { return a; }\n");
    assert!(
        msg.contains("expected a C scalar type"),
        "a `void` parameter must be refused with the scalar-type message, got: {msg}"
    );
    assert!(
        msg.contains("found Some(Void)"),
        "a `void` parameter refusal must name the token it found, got: {msg}"
    );
}
