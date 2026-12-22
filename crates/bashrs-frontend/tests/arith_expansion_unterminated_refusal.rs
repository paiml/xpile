//! Pins the unterminated `$((...))` arithmetic-expansion refusal of the
//! bashrs frontend. The refusal lives in the private `tokenize_line`, so
//! it is reached here through the public `Frontend::parse_and_lower`.
//! Existing in-crate tests only pin the unterminated `$(...)` form and
//! the well-formed `$((...))` form, never the unterminated arithmetic one.

use bashrs_frontend::BashrsFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Expr, Item, Stmt};

#[test]
fn unterminated_arithmetic_expansion_is_refused() {
    // Two different inputs. The second is one `)` short of closed, the
    // boundary one step below the accepted `))` ending.
    for source in ["echo $((1 + 2\n", "echo $((3 * 4)\n"] {
        let err = BashrsFrontend
            .parse_and_lower(Path::new("/tmp/arith-open.sh"), source)
            .expect_err("an unterminated `$((...))` must be REFUSED");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("unterminated `$((...))` arithmetic expansion"),
            "refusal must name the unterminated arithmetic expansion for {source:?}, got: {msg}"
        );
    }
}

#[test]
fn closed_arithmetic_expansion_lowers_to_one_verbatim_word() {
    // Two different computed values, so a hardcoded result fails one of
    // them. Each lowers to a single LitStr argument carrying the whole
    // `$((...))` text, including its inner spaces.
    for (source, want) in [
        ("echo $((1 + 2))\n", "$((1 + 2))"),
        ("echo $((3 * 4))\n", "$((3 * 4))"),
    ] {
        let module = BashrsFrontend
            .parse_and_lower(Path::new("/tmp/arith-closed.sh"), source)
            .unwrap_or_else(|e| panic!("closed `$((...))` must LOWER, {source:?}: {e:?}"));
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        assert_eq!(
            f.body.stmts,
            vec![Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::LitStr(want.to_string())],
            }],
            "lowered body for {source:?}"
        );
    }
}
