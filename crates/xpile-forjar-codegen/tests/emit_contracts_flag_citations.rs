//! Pins what `BackendConfig::emit_contracts` does to the primary text that
//! `ForjarBackend::lower` returns, through the public `Backend::lower`.
//!
//! `ForjarBackend::lower` ends with `.with_citations(config.emit_contracts)`:
//! with `true` every `# xpile-contract:` citation line stays in the emitted
//! forjar.yaml; with `false` those lines are stripped. A mutant that ignores
//! the flag or inverts it fails these tests.
//!
//! Both emitted shapes are covered: a single bare command (one `type: task`
//! resource) and a multi-command body (a `type: file` script plus its
//! `type: task` runner), each on two module names with two different
//! commands, so a hardcoded primary cannot satisfy both.

use xpile_backend::{Backend, BackendConfig, Profile, Target};
use xpile_forjar_codegen::ForjarBackend;
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};

fn config(emit_contracts: bool) -> BackendConfig {
    BackendConfig {
        emit_contracts,
        target: Target::ForjarYaml,
        profile: Profile::RustOut,
        hardware: None,
    }
}

fn shell_module(name: &str, stmts: Vec<Stmt>) -> Module {
    Module {
        name: name.into(),
        source_lang: SourceLang::Shell,
        items: vec![Item::Function(Function {
            name: "main".into(),
            params: Vec::new(),
            return_type: Type::I64,
            body: Block {
                stmts,
                trailing_return: Expr::LitInt(0),
            },
        })],
        ffi_boundaries: Vec::new(),
    }
}

fn echo(word: &str) -> Stmt {
    Stmt::Cmd {
        program: "echo".into(),
        args: vec![Expr::LitStr(word.into())],
    }
}

fn primary(module: &Module, emit_contracts: bool) -> String {
    ForjarBackend::new()
        .lower(module, &config(emit_contracts))
        .expect("a shell command sequence must lower")
        .primary
}

#[test]
fn single_command_keeps_its_citation_only_when_emit_contracts_is_true() {
    for (name, word) in [("idle-box", "up"), ("quiet-node", "down")] {
        let m = shell_module(name, vec![echo(word)]);

        let kept = primary(&m, true);
        assert!(
            kept.contains(
                "# xpile-contract: C-COMPILE-SHELL-TO-FORJAR (single bare command → task)"
            ),
            "emit_contracts=true must keep the task citation for `{name}`, got:\n{kept}"
        );
        assert!(
            kept.contains(&format!("command: \"echo {word}\"")),
            "got:\n{kept}"
        );

        let stripped = primary(&m, false);
        assert!(
            !stripped.contains("xpile-contract:"),
            "emit_contracts=false must strip every citation line for `{name}`, got:\n{stripped}"
        );
        assert!(
            stripped.contains(&format!("  {name}-task:")),
            "stripping citations must keep the resource for `{name}`, got:\n{stripped}"
        );
        assert!(
            stripped.contains(&format!("command: \"echo {word}\"")),
            "stripping citations must keep the command for `{name}`, got:\n{stripped}"
        );
    }
}

#[test]
fn script_body_keeps_both_citations_only_when_emit_contracts_is_true() {
    for (name, first, second) in [("twin-a", "one", "two"), ("pair-b", "red", "blue")] {
        let m = shell_module(name, vec![echo(first), echo(second)]);

        let kept = primary(&m, true);
        assert!(
            kept.contains("# xpile-contract: C-COMPILE-SHELL-TO-FORJAR (script body → file)"),
            "emit_contracts=true must keep the file citation for `{name}`, got:\n{kept}"
        );
        assert!(
            kept.contains(
                "# xpile-contract: C-COMPILE-SHELL-TO-FORJAR (run the materialised script)"
            ),
            "emit_contracts=true must keep the run citation for `{name}`, got:\n{kept}"
        );

        let stripped = primary(&m, false);
        assert!(
            !stripped.contains("xpile-contract:"),
            "emit_contracts=false must strip both citation lines for `{name}`, got:\n{stripped}"
        );
        assert!(
            stripped.contains(&format!("  {name}-run:")),
            "stripping citations must keep the runner for `{name}`, got:\n{stripped}"
        );
        assert!(
            stripped.contains(&format!("      echo {first}"))
                && stripped.contains(&format!("      echo {second}")),
            "stripping citations must keep the script body for `{name}`, got:\n{stripped}"
        );
    }
}
