//! Pins `defining_function` on its four branches: a module whose source
//! language differs from the entry's `to_lang` is skipped, a function whose
//! name differs from the entry's symbol is skipped (a name that is only a
//! prefix of the symbol does not match), the first match in slice order wins,
//! and no match returns `None`.

use xpile_ffi_manifest::{defining_function, FfiEntry};
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Type};

fn module(name: &str, lang: SourceLang, functions: Vec<(&str, Type)>) -> Module {
    Module {
        name: name.to_string(),
        source_lang: lang,
        items: functions
            .into_iter()
            .map(|(symbol, return_type)| {
                Item::Function(Function {
                    name: symbol.to_string(),
                    params: Vec::new(),
                    return_type,
                    body: Block {
                        stmts: Vec::new(),
                        trailing_return: Expr::LitInt(0),
                    },
                })
            })
            .collect(),
        ffi_boundaries: Vec::new(),
    }
}

fn entry(symbol: &str, to_lang: SourceLang) -> FfiEntry {
    FfiEntry {
        symbol: symbol.to_string(),
        from_lang: SourceLang::Python,
        to_lang,
        source_signature: format!("{symbol}(...)"),
        rust_shim_signature: format!("fn {symbol}(...)"),
        shim_id: format!("shim_{symbol}"),
    }
}

#[test]
fn returns_the_named_function_of_the_entry_language() {
    // Two different symbols in one C module: each entry gets its own function,
    // so a hardcoded return type fails one of the two lookups.
    let modules = vec![module(
        "_c",
        SourceLang::C,
        vec![("h", Type::I64), ("k", Type::F64)],
    )];
    let h = defining_function(&modules, &entry("h", SourceLang::C)).expect("h is defined");
    assert_eq!(h.name, "h");
    assert_eq!(h.return_type, Type::I64);
    let k = defining_function(&modules, &entry("k", SourceLang::C)).expect("k is defined");
    assert_eq!(k.name, "k");
    assert_eq!(k.return_type, Type::F64);
}

#[test]
fn module_of_another_language_is_skipped() {
    // The same symbol `h` exists in a Rust module and a C module. An entry
    // whose to_lang is C must get the C definition; one whose to_lang is Rust
    // must get the Rust one. Listing Rust first makes a no-language-check
    // implementation return the Rust definition for the C entry.
    let modules = vec![
        module("_r", SourceLang::Rust, vec![("h", Type::F64)]),
        module("_c", SourceLang::C, vec![("h", Type::I64)]),
    ];
    let as_c = defining_function(&modules, &entry("h", SourceLang::C)).expect("C defines h");
    assert_eq!(as_c.return_type, Type::I64);
    let as_rust =
        defining_function(&modules, &entry("h", SourceLang::Rust)).expect("Rust defines h");
    assert_eq!(as_rust.return_type, Type::F64);
}

#[test]
fn symbol_must_match_the_function_name_exactly() {
    // `h` is defined; `hh` is not, and neither is the empty symbol. A prefix
    // or substring match would wrongly find `h` for `hh`.
    let modules = vec![module("_c", SourceLang::C, vec![("h", Type::I64)])];
    assert!(defining_function(&modules, &entry("hh", SourceLang::C)).is_none());
    assert!(defining_function(&modules, &entry("", SourceLang::C)).is_none());
    assert!(defining_function(&modules, &entry("h", SourceLang::C)).is_some());
}

#[test]
fn first_definition_in_slice_order_wins() {
    // Two C modules define `h` with different return types; the first one in
    // slice order is returned regardless of which one is listed second.
    let c_first = vec![
        module("_c1", SourceLang::C, vec![("h", Type::I64)]),
        module("_c2", SourceLang::C, vec![("h", Type::F64)]),
    ];
    let got = defining_function(&c_first, &entry("h", SourceLang::C)).expect("h is defined");
    assert_eq!(got.return_type, Type::I64);

    let f64_first = vec![
        module("_c2", SourceLang::C, vec![("h", Type::F64)]),
        module("_c1", SourceLang::C, vec![("h", Type::I64)]),
    ];
    let got = defining_function(&f64_first, &entry("h", SourceLang::C)).expect("h is defined");
    assert_eq!(got.return_type, Type::F64);
}

#[test]
fn no_matching_definition_returns_none() {
    // Nothing in the set is a C function named `h`: a Rust `h` is the wrong
    // language and a C `other` is the wrong name.
    let modules = vec![
        module("_r", SourceLang::Rust, vec![("h", Type::I64)]),
        module("_c", SourceLang::C, vec![("other", Type::I64)]),
    ];
    assert!(defining_function(&modules, &entry("h", SourceLang::C)).is_none());
    assert!(defining_function(&[], &entry("h", SourceLang::C)).is_none());
}
