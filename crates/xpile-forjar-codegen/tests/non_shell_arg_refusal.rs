//! Pins the catch-all arm of `render_arg` (the forjar lane's argument
//! renderer, reached through the public `emit_manifest`). An argument
//! expression outside the shell `Expr` surface must be refused and the
//! refusal must name the offending variant with its payload. The
//! accepted neighbour `Expr::ShellVar` is checked on two names so the
//! refusal is shown to be selective, not blanket.

use xpile_forjar_codegen::emit_manifest;
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};

/// A SHELL-origin module whose `main` is a single `echo <arg>` command.
fn echo_with_arg(arg: Expr) -> Module {
    let func = Function {
        name: "main".into(),
        params: Vec::new(),
        return_type: Type::I64,
        body: Block {
            stmts: vec![Stmt::Cmd {
                program: "echo".into(),
                args: vec![arg],
            }],
            trailing_return: Expr::LitInt(0),
        },
    };
    Module {
        name: "argcheck".into(),
        source_lang: SourceLang::Shell,
        items: vec![Item::Function(func)],
        ffi_boundaries: Vec::new(),
    }
}

#[test]
fn non_shell_expression_args_are_refused_and_named() {
    // Two different value-level expressions, each outside the shell surface.
    for (arg, shown) in [
        (Expr::LitInt(7), "LitInt(7)"),
        (Expr::LitBool(true), "LitBool(true)"),
    ] {
        let err = emit_manifest(&echo_with_arg(arg))
            .expect_err("a value-level expression arg must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("non-shell command arg"),
            "the refusal must use the non-shell-arg message; got: {msg}"
        );
        assert!(
            msg.contains(shown),
            "the refusal must name the offending expression `{shown}`; got: {msg}"
        );
    }
}

#[test]
fn shell_var_args_are_accepted_as_dollar_names() {
    // The neighbouring accepted variant: each name renders to its own
    // `$NAME`, so a hardcoded value fails one of the two inputs.
    for (name, want) in [("HOME", "echo $HOME"), ("PATH", "echo $PATH")] {
        let yaml = emit_manifest(&echo_with_arg(Expr::ShellVar(name.into())))
            .expect("a shell variable arg must lower");
        assert!(
            yaml.contains(&format!("command: \"{want}\"")),
            "expected `{want}` in the emitted task; got:\n{yaml}"
        );
    }
}
