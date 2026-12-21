//! Pins the provenance comments the public `emit_manifest` writes into every
//! forjar.yaml it emits:
//!
//! - the header names the RAW source module (not the sanitized stack name)
//!   and its source language, on line 2 of the file;
//! - the header cites the contract ID on its own `# contract:` line;
//! - each resource cites the contract with the label of the lowering branch
//!   that produced it: `(single bare command → task)` for one command, and
//!   `(script body → file)` / `(run the materialised script)` for a body.
//!
//! The YAML parser drops comments, so a parsed manifest cannot show these lines;
//! these tests assert on the raw text. Each test loops over two module names, and the
//! single-command test also varies the program. Each branch is checked on
//! both sides of the one-command boundary.

use xpile_forjar_codegen::emit_manifest;
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};

const CONTRACT: &str = "C-COMPILE-SHELL-TO-FORJAR";
const SINGLE_LABEL: &str = "(single bare command → task)";
const SCRIPT_LABEL: &str = "(script body → file)";
const RUN_LABEL: &str = "(run the materialised script)";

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

fn cmd(program: &str, word: &str) -> Stmt {
    Stmt::Cmd {
        program: program.into(),
        args: vec![Expr::LitStr(word.into())],
    }
}

#[test]
fn header_names_the_raw_module_and_its_language() {
    // "My App!!" sanitizes to `my-app`; the header must keep the raw name.
    for name in ["My App!!", "Deploy_Box"] {
        let yaml = emit_manifest(&shell_module(name, vec![cmd("uptime", "-s")]))
            .expect("a single command lowers");
        assert_eq!(
            yaml.lines().nth(1),
            Some(format!("# source module: {name} (Shell)").as_str()),
            "got:\n{yaml}"
        );
    }
}

#[test]
fn header_cites_the_contract_on_its_own_line() {
    for name in ["My App!!", "Deploy_Box"] {
        let yaml = emit_manifest(&shell_module(name, vec![cmd("uptime", "-s")]))
            .expect("a single command lowers");
        assert!(
            yaml.lines()
                .any(|line| line == format!("# contract: {CONTRACT}")),
            "the manifest must cite {CONTRACT} in its header; got:\n{yaml}"
        );
    }
}

#[test]
fn single_command_resource_cites_the_contract_with_the_task_label() {
    for (name, program) in [("My App!!", "uptime"), ("Deploy_Box", "date")] {
        let yaml = emit_manifest(&shell_module(name, vec![cmd(program, "-s")]))
            .expect("a single command lowers");
        let expected = format!("    # xpile-contract: {CONTRACT} {SINGLE_LABEL}");
        assert!(
            yaml.lines().any(|line| line == expected),
            "expected `{expected}`; got:\n{yaml}"
        );
        assert!(
            !yaml.contains(SCRIPT_LABEL) && !yaml.contains(RUN_LABEL),
            "a single command must not take the script-body labels; got:\n{yaml}"
        );
    }
}

#[test]
fn script_body_resources_cite_the_contract_with_their_own_labels() {
    for name in ["My App!!", "Deploy_Box"] {
        let yaml = emit_manifest(&shell_module(
            name,
            vec![cmd("mkdir", "-p"), cmd("chown", "app")],
        ))
        .expect("a two-command body lowers");
        let file_line = format!("    # xpile-contract: {CONTRACT} {SCRIPT_LABEL}");
        let run_line = format!("    # xpile-contract: {CONTRACT} {RUN_LABEL}");
        assert!(
            yaml.lines().any(|line| line == file_line),
            "expected `{file_line}`; got:\n{yaml}"
        );
        assert!(
            yaml.lines().any(|line| line == run_line),
            "expected `{run_line}`; got:\n{yaml}"
        );
        assert!(
            !yaml.contains(SINGLE_LABEL),
            "a script body must not take the single-command label; got:\n{yaml}"
        );
    }
}
