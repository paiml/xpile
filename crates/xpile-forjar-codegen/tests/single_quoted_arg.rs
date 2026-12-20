//! Pins the `QuotingStrategy::Single` arm of the forjar lane's argument
//! renderer (`render_arg`, reached through the public `emit_manifest`).
//! The in-crate tests pin the Double and Backslash arms only. This file
//! does not touch the `emit_manifest` refusal guards.

use serde_yaml::Value;
use xpile_forjar_codegen::emit_manifest;
use xpile_meta_hir::{
    Block, Expr, Function, Item, Module, QuotingStrategy, SourceLang, Stmt, Type,
};

/// Lower `echo '<content>'` (a single-quoted arg) and return the parsed
/// `command:` scalar of the single bare-command task resource.
fn echo_single_quoted(content: &str) -> String {
    let func = Function {
        name: "main".into(),
        params: Vec::new(),
        return_type: Type::I64,
        body: Block {
            stmts: vec![Stmt::Cmd {
                program: "echo".into(),
                args: vec![Expr::QuotedString {
                    content: content.into(),
                    quoting: QuotingStrategy::Single,
                }],
            }],
            trailing_return: Expr::LitInt(0),
        },
    };
    let module = Module {
        name: "quoted".into(),
        source_lang: SourceLang::Shell,
        items: vec![Item::Function(func)],
        ffi_boundaries: Vec::new(),
    };
    let yaml = emit_manifest(&module).expect("single-quoted arg lowers");
    let parsed: Value = serde_yaml::from_str(&yaml).expect("emitted forjar.yaml parses");
    parsed["resources"]["quoted-task"]["command"]
        .as_str()
        .expect("command scalar")
        .to_string()
}

#[test]
fn single_quoted_arg_wraps_content_in_single_quotes() {
    assert_eq!(echo_single_quoted("hello world"), "echo 'hello world'");
    assert_eq!(echo_single_quoted("$HOME"), "echo '$HOME'");
}

#[test]
fn single_quoted_arg_boundary_empty_and_one_character() {
    assert_eq!(echo_single_quoted(""), "echo ''");
    assert_eq!(echo_single_quoted("x"), "echo 'x'");
}
