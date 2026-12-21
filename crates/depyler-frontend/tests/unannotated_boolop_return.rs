//! Pins `infer_unannotated_return`'s `BoolOp` arm through the
//! public `PythonFrontend` API: an unannotated function whose trailing return
//! is `a and b` / `a or b` is `bool` only when EVERY operand is itself a
//! bool-returning expression. Any non-bool operand keeps the I64 default.

use std::path::PathBuf;

use depyler_frontend::PythonFrontend;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Item, Type};

/// Lowers `src` and returns the return type of the function named `name`.
fn return_type_of(src: &str, name: &str) -> Type {
    let module = PythonFrontend
        .parse_and_lower(&PathBuf::from("unannotated_boolop.py"), src)
        .expect("source must lower");
    module
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(f) if f.name == name => Some(f.return_type.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no function named {name} in lowered module"))
}

#[test]
fn chained_comparison_and_is_bool() {
    // Both operands are Compare: every operand is bool-returning.
    let src = "def in_range(lo, x, hi):\n    return lo <= x and x <= hi\n";
    assert_eq!(return_type_of(src, "in_range"), Type::Bool);
}

#[test]
fn or_with_not_operand_is_bool() {
    // `or` over a Compare and a `not` (UnaryOp::Not): both bool-returning.
    let src = "def either(a, b, c):\n    return a < b or not c\n";
    assert_eq!(return_type_of(src, "either"), Type::Bool);
}

#[test]
fn nested_bool_ops_of_comparisons_are_bool() {
    // The recursion through a nested BoolOp must also classify as bool.
    let src = "def nested(a, b, c, d):\n    return (a < b and c < d) or a == d\n";
    assert_eq!(return_type_of(src, "nested"), Type::Bool);
}

#[test]
fn mixed_and_with_trailing_non_comparison_operand_stays_i64() {
    // `a < b` is bool-returning but the bool-annotated name `x` is a plain
    // Name, which `returns_bool` does not classify as bool. So the `and` is
    // NOT all-bool and keeps the I64 default. (`x` is annotated `bool` so the
    // body lowers; an unannotated `c` is refused as a mixed-type value.)
    let src = "def mixed(x: bool, a, b):\n    return a < b and x\n";
    assert_eq!(return_type_of(src, "mixed"), Type::I64);
}

#[test]
fn mixed_and_with_leading_non_comparison_operand_stays_i64() {
    // Same with the plain operand first: `all` must fail on the leading
    // operand as well, not only on a trailing one.
    let src = "def mixed_first(x: bool, a, b):\n    return x and a < b\n";
    assert_eq!(return_type_of(src, "mixed_first"), Type::I64);
}

#[test]
fn and_over_plain_names_stays_i64() {
    // No operand is bool-returning, so the `_ => false` arm applies to each.
    let src = "def plain(a, b):\n    return a and b\n";
    assert_eq!(return_type_of(src, "plain"), Type::I64);
}
