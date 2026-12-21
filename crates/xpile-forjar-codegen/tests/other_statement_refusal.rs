//! Pins the catch-all arm of `render_command_sequence` (the forjar lane's
//! statement walker, reached through the public `emit_manifest`). A
//! statement that is none of `Stmt::Cmd`, `Stmt::Pipeline`,
//! `Stmt::ShellAssign`, `Stmt::ShellLoop`, `Stmt::If` or `Stmt::While` must
//! be REFUSED, and the refusal must name the offending statement with its
//! payload. Nothing may be silently dropped from the emitted manifest.
//!
//! Each refusal is checked on two different statements (a payload-free
//! `Break` and a `Return` carrying `LitInt(7)`), and a refused statement is
//! also checked when it follows a valid command, so the refusal cannot be
//! satisfied by emitting only the valid prefix.

use xpile_forjar_codegen::emit_manifest;
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};

fn shell_module(name: &str, stmts: Vec<Stmt>) -> Module {
    let func = Function {
        name: "main".into(),
        params: Vec::new(),
        return_type: Type::I64,
        body: Block {
            stmts,
            trailing_return: Expr::LitInt(0),
        },
    };
    Module {
        name: name.into(),
        source_lang: SourceLang::Shell,
        items: vec![Item::Function(func)],
        ffi_boundaries: Vec::new(),
    }
}

fn echo(word: &str) -> Stmt {
    Stmt::Cmd {
        program: "echo".into(),
        args: vec![Expr::LitStr(word.into())],
    }
}

#[test]
fn non_command_statements_are_refused_and_named() {
    // Three shapes: a payload-free statement alone, a statement carrying a
    // payload alone, and a payload-free statement after a valid command.
    let cases: [(&str, Vec<Stmt>, &str); 3] = [
        ("exits", vec![Stmt::Break], "non-command statement Break in"),
        (
            "early",
            vec![Stmt::Return(Expr::LitInt(7))],
            "non-command statement Return(LitInt(7)) in",
        ),
        (
            "after-cmd",
            vec![echo("ok"), Stmt::Break],
            "non-command statement Break in",
        ),
    ];
    for (name, stmts, want) in cases {
        let m = shell_module(name, stmts);
        let err = emit_manifest(&m).expect_err("a non-command statement must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains(want),
            "module `{name}` must refuse with `{want}`; got: {msg}"
        );
        assert!(
            msg.contains("the forjar lane lowers only"),
            "module `{name}` must state the lowerable statement set; got: {msg}"
        );
    }
}
