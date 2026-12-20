//! Pins these refusal guards of the public `emit_manifest`:
//!
//! - a SHELL-origin `main` whose body has no statements is refused with
//!   "lowered to zero commands" (the `lines.is_empty()` guard), and
//! - a SHELL-origin module holding more than one function is refused with
//!   "multiple functions" (the `single_shell_function` guard).
//!
//! Each refusal is checked on two module names, and each has an accepted
//! boundary case on the other side of the guard.

use xpile_forjar_codegen::emit_manifest;
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};

fn main_fn(stmts: Vec<Stmt>) -> Item {
    Item::Function(Function {
        name: "main".into(),
        params: Vec::new(),
        return_type: Type::I64,
        body: Block {
            stmts,
            trailing_return: Expr::LitInt(0),
        },
    })
}

fn shell_module(name: &str, items: Vec<Item>) -> Module {
    Module {
        name: name.into(),
        source_lang: SourceLang::Shell,
        items,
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
fn zero_statement_main_is_refused_for_each_module_name() {
    for name in ["idle-box", "quiet-node"] {
        let m = shell_module(name, vec![main_fn(Vec::new())]);
        let err = emit_manifest(&m).expect_err("a main with no statements must be refused");
        let msg = err.to_string();
        assert!(msg.contains("lowered to zero commands"), "got: {msg}");
        assert!(
            msg.contains(name),
            "the refusal must name module `{name}`, got: {msg}"
        );
    }
}

#[test]
fn one_statement_main_is_accepted_and_lowers_to_a_task() {
    let m = shell_module("idle-box", vec![main_fn(vec![echo("up")])]);
    let yaml = emit_manifest(&m).expect("a single command must lower");
    assert!(yaml.contains("  idle-box-task:"), "got:\n{yaml}");
    assert!(yaml.contains("command: \"echo up\""), "got:\n{yaml}");
}

#[test]
fn two_functions_are_refused_for_each_module_name() {
    for (name, first, second) in [("twin-a", "one", "two"), ("pair-b", "red", "blue")] {
        let m = shell_module(
            name,
            vec![main_fn(vec![echo(first)]), main_fn(vec![echo(second)])],
        );
        let err = emit_manifest(&m).expect_err("two functions must be refused");
        let msg = err.to_string();
        assert!(msg.contains("multiple functions"), "got: {msg}");
        assert!(
            msg.contains(name),
            "the refusal must name module `{name}`, got: {msg}"
        );
    }
}

#[test]
fn single_function_with_commands_is_accepted() {
    let m = shell_module("solo", vec![main_fn(vec![echo("a")])]);
    let yaml = emit_manifest(&m).expect("one function must lower");
    assert!(yaml.contains("  solo-task:"), "got:\n{yaml}");
}

#[test]
fn bare_command_without_arguments_renders_the_program_alone() {
    for program in ["true", "whoami"] {
        let m = shell_module(
            "bare",
            vec![main_fn(vec![Stmt::Cmd {
                program: program.into(),
                args: Vec::new(),
            }])],
        );
        let yaml = emit_manifest(&m).expect("a bare command must lower");
        assert!(
            yaml.contains(&format!("command: \"{program}\"\n")),
            "a command with no arguments must render as just the program; got:\n{yaml}"
        );
    }
}
