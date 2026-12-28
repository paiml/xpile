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

#[test]
fn open_expansion_whose_inner_parens_end_in_two_closers_is_refused() {
    // Each of the first four ends in `))` while the outer `$((` is still
    // open. The last closes every paren but splits the closing `))`.
    for source in [
        "echo $((1 + (2))\n",
        "echo $(((1 + 2))\n",
        "echo $((1 + ((2))\n",
        "x=$((1 + (2))\n",
        "echo $((1) )\n",
    ] {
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
fn closed_nested_arithmetic_expansion_stays_one_verbatim_word() {
    for want in [
        "$((1 + (2)))",
        "$(((1 + 2) * 3))",
        "$(((1) + (2)))",
        "$((2 * (3 + (4 - 1))))",
    ] {
        // A trailing word shows the expansion stops at its own `))`.
        let mut want_stmt = echo(want);
        if let Stmt::Cmd { args, .. } = &mut want_stmt {
            args.push(Expr::LitStr("done_".to_string()));
        }
        assert_eq!(lower_one(&format!("echo {want} done_\n")), want_stmt);
    }
}

fn lower_one(source: &str) -> Stmt {
    let module = BashrsFrontend
        .parse_and_lower(Path::new("/tmp/arith-pipe.sh"), source)
        .unwrap_or_else(|e| panic!("must LOWER, {source:?}: {e:?}"));
    let Item::Function(f) = &module.items[0] else {
        unreachable!("test fixture has no module constants")
    };
    assert_eq!(f.body.stmts.len(), 1, "one statement for {source:?}");
    f.body.stmts[0].clone()
}

fn echo(word: &str) -> Stmt {
    Stmt::Cmd {
        program: "echo".to_string(),
        args: vec![Expr::LitStr(word.to_string())],
    }
}

#[test]
fn pipe_inside_arithmetic_expansion_does_not_split_the_line() {
    for want in ["$(( (2 * (3 + 1)) | 1 ))", "$(( ((1)) | 2 ))", "$((1 | 2))"] {
        assert_eq!(lower_one(&format!("echo {want}\n")), echo(want));
    }
}

#[test]
fn pipe_after_arithmetic_expansion_still_splits_the_line() {
    let cat = Stmt::Cmd {
        program: "cat".to_string(),
        args: vec![],
    };
    for want in ["$((1 | 2))", "$((1 || 0))"] {
        assert_eq!(
            lower_one(&format!("echo {want} | cat\n")),
            Stmt::Pipeline {
                stages: vec![echo(want), cat.clone()],
            }
        );
    }
}

#[test]
fn quoted_opener_does_not_hide_a_pipe() {
    let source = "echo '$((' | cat '))'\n";
    assert!(
        matches!(lower_one(source), Stmt::Pipeline { ref stages } if stages.len() == 2),
        "two stages for {source:?}"
    );
}

#[test]
fn opener_in_double_quotes_runs_to_its_closer() {
    // `sh` reads the `$((` inside `"…"` too, up to the `))`: one string, and
    // no pipeline.
    let word = "$((\" | cat \"))";
    let stmt = lower_one(&format!("echo \"{word}\"\n"));
    assert!(
        matches!(&stmt, Stmt::Cmd { args, .. }
            if matches!(args.as_slice(), [Expr::QuotedString { content, .. }] if content == word)),
        "{stmt:?}"
    );
}

#[test]
fn commented_pipe_does_not_split_the_line() {
    let bare = Stmt::Cmd {
        program: "echo".to_string(),
        args: vec![],
    };
    assert_eq!(lower_one("echo # $(( | cat ))\n"), bare);
}
