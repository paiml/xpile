//! Refusal diagnostics for statements the shell lane cannot render, checked
//! through the public `Backend::lower` entry point.

use xpile_backend::{Backend, BackendConfig, BackendError, Profile, Target};
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};

use bashrs_backend::BashrsBackend;

fn shell_module(stmts: Vec<Stmt>) -> Module {
    Module {
        name: "demo".into(),
        source_lang: SourceLang::Shell,
        items: vec![Item::Function(Function {
            name: "main".into(),
            params: vec![],
            return_type: Type::I64,
            body: Block {
                stmts,
                trailing_return: Expr::Unit,
            },
        })],
        ffi_boundaries: vec![],
    }
}

fn shell_config() -> BackendConfig {
    BackendConfig {
        emit_contracts: true,
        target: Target::Shell,
        profile: Profile::RustOut,
        hardware: None,
    }
}

fn refusal_message(stmts: Vec<Stmt>) -> String {
    let module = shell_module(stmts);
    match BashrsBackend
        .lower(&module, &shell_config())
        .expect_err("a non-renderable statement must be refused")
    {
        BackendError::Lower(msg) => msg,
        other => panic!("expected BackendError::Lower, got {other:?}"),
    }
}

#[test]
fn continue_statement_is_refused_with_its_label() {
    let msg = refusal_message(vec![Stmt::Continue]);
    assert!(
        msg.contains("bashrs-backend cannot render `continue`"),
        "expected the `continue` label in the refusal: {msg}"
    );
    assert!(
        msg.contains("statement 1 of function `main`"),
        "expected statement position 1 in the refusal: {msg}"
    );
}

#[test]
fn break_statement_is_refused_with_its_label() {
    let msg = refusal_message(vec![Stmt::Break]);
    assert!(
        msg.contains("bashrs-backend cannot render `break`"),
        "expected the `break` label in the refusal: {msg}"
    );
    assert!(
        msg.contains("statement 1 of function `main`"),
        "expected statement position 1 in the refusal: {msg}"
    );
}

#[test]
fn refusal_position_follows_the_renderable_statement_before_it() {
    // One renderable command precedes the `break`, so the refused statement
    // is reported as statement 2 of `main`.
    let msg = refusal_message(vec![
        Stmt::Cmd {
            program: "echo".into(),
            args: vec![Expr::LitStr("hi".into())],
        },
        Stmt::Break,
    ]);
    assert!(
        msg.contains("`break`"),
        "expected the `break` label in the refusal: {msg}"
    );
    assert!(
        msg.contains("statement 2 of function `main`"),
        "expected statement position 2 in the refusal: {msg}"
    );
}
