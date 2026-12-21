//! Pins the ORDER of the lines in a multi-command script body. The forjar
//! lane emits one POSIX line per statement in source order
//! (`render_command_sequence` pushes as it walks the body). A reversed or
//! re-sorted body must therefore fail these tests. The boundary is the
//! statement count: one command lowers to a single `type: task`, two or more
//! lower to a `type: file` script plus its `type: task`.

use serde_yaml::Value;
use xpile_forjar_codegen::emit_manifest;
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};

/// Lower a shell module whose body is `commands` (program, then args) and
/// return the parsed forjar.yaml.
fn parsed_manifest(name: &str, commands: Vec<Vec<&str>>) -> Value {
    let stmts = commands
        .into_iter()
        .map(|words| {
            let (program, args) = words.split_first().expect("a command has a program");
            Stmt::Cmd {
                program: (*program).into(),
                args: args.iter().map(|a| Expr::LitStr((*a).into())).collect(),
            }
        })
        .collect();
    let module = Module {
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
    };
    let yaml = emit_manifest(&module).expect("shell command sequence lowers");
    serde_yaml::from_str(&yaml).expect("emitted forjar.yaml parses")
}

/// The script body as its lines, in the order they appear in `content`.
fn script_lines(v: &Value, name: &str) -> Vec<String> {
    let key = format!("{name}-script");
    let content = v["resources"][key.as_str()]["content"]
        .as_str()
        .expect("script content");
    content.lines().map(str::to_string).collect()
}

#[test]
fn one_command_is_below_the_script_boundary_and_has_no_file() {
    let v = parsed_manifest("solo", vec![vec!["echo", "only"]]);
    let resources = v["resources"].as_mapping().expect("resources mapping");
    assert_eq!(
        resources.len(),
        1,
        "one command → task only, no script file"
    );
    assert_eq!(
        v["resources"]["solo-task"]["command"].as_str(),
        Some("echo only")
    );
}

#[test]
fn two_commands_are_the_boundary_and_keep_their_order() {
    let v = parsed_manifest("pair", vec![vec!["echo", "one"], vec!["echo", "two"]]);
    let resources = v["resources"].as_mapping().expect("resources mapping");
    assert_eq!(resources.len(), 2, "two commands → script file + task");
    assert_eq!(
        script_lines(&v, "pair"),
        ["#!/bin/sh", "echo one", "echo two"]
    );
}

#[test]
fn three_commands_keep_source_order_for_the_first_body() {
    let v = parsed_manifest(
        "provision",
        vec![
            vec!["mkdir", "-p", "/opt/app"],
            vec!["chown", "app:app", "/opt/app"],
            vec!["systemctl", "enable", "app"],
        ],
    );
    assert_eq!(
        script_lines(&v, "provision"),
        [
            "#!/bin/sh",
            "mkdir -p /opt/app",
            "chown app:app /opt/app",
            "systemctl enable app",
        ]
    );
}

#[test]
fn three_commands_keep_source_order_for_a_second_body() {
    // Not sorted and not reversed: "zeta" would sort last, "alpha" first.
    let v = parsed_manifest(
        "ordered",
        vec![vec!["zeta"], vec!["alpha"], vec!["mid", "--flag"]],
    );
    assert_eq!(
        script_lines(&v, "ordered"),
        ["#!/bin/sh", "zeta", "alpha", "mid --flag"]
    );
}
