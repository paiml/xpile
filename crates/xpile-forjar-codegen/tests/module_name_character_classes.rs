//! Pins the character classes of the module-name sanitiser that the public
//! `emit_manifest` applies to `name:` (the private `sanitize_name`).
//!
//! The in-crate tests pin lowercasing, dash trimming and the empty fallback.
//! Nothing pins which characters survive: ASCII digits must be kept, Unicode
//! letters must be replaced (only ASCII `[a-z0-9]` survive), and the ASCII
//! punctuation that sits next to each kept range must be replaced. Each
//! boundary is checked with two different module names.

use serde_yaml::Value;
use xpile_forjar_codegen::emit_manifest;
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};

/// Emit a manifest for a shell module named `raw` and return its `name:`.
fn stack_name(raw: &str) -> String {
    let func = Function {
        name: "main".into(),
        params: Vec::new(),
        return_type: Type::I64,
        body: Block {
            stmts: vec![Stmt::Cmd {
                program: "true".into(),
                args: Vec::new(),
            }],
            trailing_return: Expr::LitInt(0),
        },
    };
    let module = Module {
        name: raw.into(),
        source_lang: SourceLang::Shell,
        items: vec![Item::Function(func)],
        ffi_boundaries: Vec::new(),
    };
    let yaml = emit_manifest(&module).expect("a bare command lowers cleanly");
    let parsed: Value = serde_yaml::from_str(&yaml).expect("emitted forjar.yaml parses");
    parsed["name"].as_str().expect("name scalar").to_string()
}

#[test]
fn ascii_digits_are_kept_in_the_stack_name() {
    // Digits sit inside the kept class: dropping them would turn "release 2.0"
    // into "release" and "node7" into "node".
    assert_eq!(stack_name("release 2.0"), "release-2-0");
    assert_eq!(stack_name("node7"), "node7");
}

#[test]
fn unicode_letters_are_replaced_not_kept() {
    // `é` and `ï` are letters but not ASCII [a-z0-9], so each becomes a dash.
    // "Caf\u{e9} Bar": the accent and the space both become `-`.
    assert_eq!(stack_name("Caf\u{e9} Bar"), "caf--bar");
    assert_eq!(stack_name("na\u{ef}ve"), "na-ve");
}

#[test]
fn punctuation_next_to_each_kept_range_is_replaced() {
    // Each of these is one code point outside a kept range: `/` below `0`,
    // `:` above `9`, `@` below `A`, `[` above `Z`, `` ` `` below `a`, `{` above `z`.
    assert_eq!(stack_name("a/b:c@d[e`f{g"), "a-b-c-d-e-f-g");
    // The edges of the kept ranges themselves survive, lowercased.
    assert_eq!(stack_name("09AZaz"), "09azaz");
}
