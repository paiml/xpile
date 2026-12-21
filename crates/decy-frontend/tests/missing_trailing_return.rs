//! `CFrontend::parse_and_lower` requires every function body to end with a
//! trailing `return <expr>;`. A body without one is a `FrontendError::Lower`
//! whose message names that function, and a `return` followed by another
//! statement is refused too, because the trailing return must be the last
//! statement of the body.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::{Frontend, FrontendError};
use xpile_meta_hir::{Expr, Item, Module};

fn lower(src: &str) -> Result<Module, FrontendError> {
    CFrontend.parse_and_lower(Path::new("unit.c"), src)
}

fn refusal(src: &str) -> String {
    match lower(src) {
        Err(FrontendError::Lower(msg)) => msg,
        Ok(_) => panic!("`{src}` must be refused"),
        Err(other) => panic!("a refusal of `{src}` must be Lower, got {other:?}"),
    }
}

#[test]
fn a_body_without_a_trailing_return_is_refused_naming_its_function() {
    // Two functions with two different names: the refusal must carry the
    // name of the function that lacks the return, not a fixed string.
    let empty = refusal("int alpha(void) { }");
    assert!(
        empty.contains("function `alpha` has no `return`"),
        "an empty body must name `alpha`, got: {empty}"
    );
    let decl_only = refusal("int beta(int x) { int y = x; }");
    assert!(
        decl_only.contains("function `beta` has no `return`"),
        "a body with only a declaration must name `beta`, got: {decl_only}"
    );
}

#[test]
fn a_body_whose_return_is_its_last_statement_is_accepted() {
    // One step on the other side of the boundary: the same declaration with
    // the `return` as the final statement lowers, and that return is the
    // trailing expression of the body.
    let m = lower("int gamma(int x) { int y = x; return y; }").expect("a trailing return lowers");
    let Item::Function(f) = &m.items[0] else {
        unreachable!("the fixture is one function")
    };
    assert_eq!(f.body.stmts.len(), 1, "the declaration is a statement");
    assert!(
        matches!(&f.body.trailing_return, Expr::Ident(n) if n == "y"),
        "the trailing return is `y`, got: {:?}",
        f.body.trailing_return
    );
}

#[test]
fn a_return_that_is_not_the_last_statement_is_refused() {
    // The parser stops at the first `return`. Whatever follows it must be the
    // closing brace, so a second `return` and a trailing declaration are each
    // refused as a Lower error, not silently accepted.
    for src in [
        "int f(void) { return 1; return 2; }",
        "int f(void) { return 1; int y = 2; }",
    ] {
        let msg = refusal(src);
        assert!(
            msg.contains("expected RBrace"),
            "`{src}` must be refused at the closing brace, got: {msg}"
        );
    }
}
