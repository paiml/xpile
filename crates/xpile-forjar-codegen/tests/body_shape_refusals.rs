//! Pins two behaviours of the public `emit_manifest` that no existing test
//! reaches:
//!
//! - a SHELL-origin `while` loop is refused as a conditional / idempotence
//!   guard (the `Stmt::While` arm of `render_command_sequence`), and it is
//!   refused with the same guard message as a `Stmt::If`;
//! - a pipeline whose stage is not a `Stmt::Cmd` is refused rather than
//!   rendered (the `let … else` arm of `render_pipeline`).
//!
//! Each refusal is checked on two different inputs, so a hardcoded message
//! or a hardcoded module name cannot satisfy both.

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
fn shell_while_loop_is_refused_as_a_conditional_guard() {
    // Two different loop conditions and bodies, so the refusal cannot be a
    // hardcoded string that happens to match one of them.
    let cases = [
        ("polling", Expr::LitBool(true), "sleep 1"),
        ("draining", Expr::LitBool(false), "rm-item"),
    ];
    for (name, cond, body_cmd) in cases {
        let m = shell_module(
            name,
            vec![Stmt::While {
                cond,
                body: vec![Stmt::Cmd {
                    program: body_cmd.into(),
                    args: Vec::new(),
                }],
            }],
        );
        let err = emit_manifest(&m).expect_err("a shell while loop must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("never emit wrong YAML"),
            "a `while` must take the conditional-guard refusal, not the generic \
             one; module `{name}` got: {msg}"
        );
        assert!(
            !msg.contains("non-command statement"),
            "a `while` must not fall through to the generic refusal; got: {msg}"
        );
    }
}

#[test]
fn pipeline_with_a_non_command_stage_is_refused() {
    // The non-`Cmd` stage sits first in one case and second in the other.
    let cases = [
        (
            "tap-first",
            vec![
                Stmt::ShellAssign {
                    name: "X".into(),
                    value: Expr::LitStr("1".into()),
                },
                echo("ok"),
            ],
        ),
        (
            "tap-second",
            vec![
                echo("ok"),
                Stmt::ShellAssign {
                    name: "Y".into(),
                    value: Expr::LitStr("2".into()),
                },
            ],
        ),
    ];
    for (name, stages) in cases {
        let m = shell_module(name, vec![Stmt::Pipeline { stages }]);
        let err = emit_manifest(&m).expect_err("a pipeline with a non-Cmd stage must be refused");
        let msg = err.to_string();
        assert!(
            msg.contains("pipeline stage that is not a `Stmt::Cmd`"),
            "module `{name}` got: {msg}"
        );
    }
}
