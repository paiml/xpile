//! Pins the `$(` token-boundary refusal of the bashrs frontend. A command
//! substitution glued to a preceding bareword (`foo$(bar)`) is REFUSED, and
//! the same substitution after whitespace lowers as its own argument. The
//! rule lives in the private `tokenize_line`, so it is reached here through
//! the public `Frontend::parse_and_lower`. Existing in-crate tests pin the
//! unterminated and nested `$(...)` forms and the glued-quote and backtick
//! cases, never this `$(` adjacency refusal.

use bashrs_frontend::BashrsFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Expr, Item, Stmt};

#[test]
fn command_substitution_glued_to_a_bareword_is_refused() {
    // Two different inputs: the bareword and the substituted text both
    // differ, so a fixed message cannot satisfy both.
    for source in ["echo foo$(bar)\n", "echo a$(b c)\n"] {
        let err = BashrsFrontend
            .parse_and_lower(Path::new("adjacent-subst.sh"), source)
            .expect_err("a `$(` glued to a bareword must be REFUSED");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("has `$(` adjacent to a bareword"),
            "refusal must name the `$(` adjacency for {source:?}, got: {msg}"
        );
    }
}

#[test]
fn command_substitution_after_whitespace_lowers_as_its_own_argument() {
    // The boundary one step on the other side: the same `$(` after a space
    // starts a fresh token, so the line lowers to a two-argument command.
    for (source, bareword) in [("echo foo $(bar)\n", "foo"), ("echo a $(b c)\n", "a")] {
        let module = BashrsFrontend
            .parse_and_lower(Path::new("spaced-subst.sh"), source)
            .unwrap_or_else(|e| panic!("`$(` after whitespace must LOWER, {source:?}: {e:?}"));
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
            panic!(
                "expected a Stmt::Cmd for {source:?}, got {:?}",
                f.body.stmts
            )
        };
        assert_eq!(program, "echo", "program for {source:?}");
        assert_eq!(args.len(), 2, "two arguments for {source:?}, got {args:?}");
        assert_eq!(
            args[0],
            Expr::LitStr(bareword.to_string()),
            "leading bareword for {source:?}"
        );
        assert!(
            matches!(args[1], Expr::CommandSubstitution(_)),
            "second argument must be a command substitution for {source:?}, got {:?}",
            args[1]
        );
    }
}
