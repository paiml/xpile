//! `CFrontend::parse_and_lower` lowers each top-level C function to one
//! `Item::Function`, in source order, and refuses a source whose text the
//! lexer cannot read by returning `FrontendError::Lower` with the lexer's
//! message.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::{Frontend, FrontendError};
use xpile_meta_hir::{Item, Module};

fn lower(src: &str) -> Result<Module, FrontendError> {
    CFrontend.parse_and_lower(Path::new("unit.c"), src)
}

fn function_names(module: &Module) -> Vec<&str> {
    module
        .items
        .iter()
        .map(|item| match item {
            Item::Function(f) => f.name.as_str(),
            _ => panic!("the C frontend lowers only functions here"),
        })
        .collect()
}

#[test]
fn functions_lower_to_items_in_source_order() {
    let two = lower("int first(int a) { return a; }\nint second(int b) { return b + 1; }")
        .expect("two functions lower");
    assert_eq!(function_names(&two), vec!["first", "second"]);

    let three = lower(
        "int zeta(void) { return 1; }\nint alpha(void) { return 2; }\nint mid(void) { return 3; }",
    )
    .expect("three functions lower");
    assert_eq!(function_names(&three), vec!["zeta", "alpha", "mid"]);
}

#[test]
fn a_character_the_lexer_cannot_read_is_a_lower_error_with_its_message() {
    for bad in ["@", "$"] {
        let src = format!("int f(int a) {{ return a {bad} 1; }}");
        match lower(&src) {
            Ok(_) => panic!("`{bad}` must be refused"),
            Err(FrontendError::Lower(msg)) => assert!(
                msg.contains(&format!("unexpected character `{bad}` in C source")),
                "the refusal of `{bad}` must carry the lexer message, got: {msg}"
            ),
            Err(other) => panic!("a lexer refusal of `{bad}` must be Lower, got {other:?}"),
        }
    }
}

#[test]
fn a_bad_later_function_refuses_the_whole_source() {
    // The first function is well formed; the second is not. The source is
    // refused, not lowered with the second function dropped.
    for bad in [
        "int bad(void) { return; }",
        "int bad(void) { int y; return y; }",
    ] {
        let src = format!("int ok(void) {{ return 1; }}\n{bad}");
        assert!(
            matches!(lower(&src), Err(FrontendError::Lower(_))),
            "a source whose second function is `{bad}` must be a Lower refusal"
        );
    }
}
