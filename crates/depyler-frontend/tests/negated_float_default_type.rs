//! PMAT-821 pin: an unannotated parameter whose default is a NEGATED float
//! literal (`def f(x=-2.5)`) takes the float type, not the historic `i64`
//! fallback. `default_literal_type` recurses through the unary minus, so the
//! inner `2.5` decides the type. Exercised through the public
//! `PythonFrontend::parse_and_lower` entry point.

use std::path::{Path, PathBuf};

use depyler_frontend::PythonFrontend;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Item, Type};

/// Lower `source` and return the type of the first parameter of `function`.
fn first_param_type(source: &str, function: &str) -> Type {
    let module = PythonFrontend
        .parse_and_lower(&PathBuf::from(Path::new("pin_negated_default.py")), source)
        .expect("a plain Python function must lower");
    module
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(f) if f.name == function => Some(f.params[0].ty.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no function `{function}` in the lowered module"))
}

#[test]
fn negated_float_default_takes_the_float_type() {
    let src = "def f(x=-2.5):\n    return x\n";
    assert_eq!(first_param_type(src, "f"), Type::F64);
}

#[test]
fn negated_float_default_is_float_for_a_second_input() {
    // A second float literal with a different value.
    let src = "def g(y=-0.25):\n    return y\n";
    assert_eq!(first_param_type(src, "g"), Type::F64);
}

#[test]
fn negated_int_default_keeps_the_int_type() {
    // The inner literal decides the type, so a negated int stays I64: an
    // arm that answered F64 for every negated literal would fail here.
    let src = "def k(w=-1):\n    return w\n";
    assert_eq!(first_param_type(src, "k"), Type::I64);
}

#[test]
fn positive_float_default_is_float_too() {
    // The un-negated form on the same path, as the control.
    let src = "def h(z=2.5):\n    return z\n";
    assert_eq!(first_param_type(src, "h"), Type::F64);
}
