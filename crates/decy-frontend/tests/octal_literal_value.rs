//! `CFrontend::parse_and_lower` reads an integer literal with a leading zero
//! as octal, and refuses one that contains an 8 or a 9.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Expr, Item};

/// Lower `int f(void) { return <literal>; }` and return the literal's value.
fn returned_literal(literal: &str) -> i64 {
    let src = format!("int f(void) {{ return {literal}; }}");
    let module = match CFrontend.parse_and_lower(Path::new("literal.c"), &src) {
        Ok(module) => module,
        Err(e) => panic!("`{literal}` must lower, got {e:?}"),
    };
    let Item::Function(f) = &module.items[0] else {
        unreachable!("the fixture is a single function")
    };
    match &f.body.trailing_return {
        Expr::LitInt(v) => *v,
        _ => panic!("`{literal}` must lower to an integer literal"),
    }
}

#[test]
fn leading_zero_literals_are_read_in_base_eight() {
    // 0755 octal = 493 (decimal 755 would be wrong); 0017 octal = 15.
    assert_eq!(returned_literal("0755"), 493);
    assert_eq!(returned_literal("0017"), 15);
}

#[test]
fn a_three_character_leading_zero_literal_is_octal_not_decimal() {
    // 016 octal = 14 (decimal 16 would be wrong).
    assert_eq!(returned_literal("016"), 14);
}

#[test]
fn a_lone_zero_is_decimal_zero() {
    // A lone `0` has no digits after the zero, so it is read as decimal zero.
    assert_eq!(returned_literal("0"), 0);
}

#[test]
fn leading_zero_literals_with_an_eight_or_a_nine_are_refused_naming_octal() {
    for (literal, digits) in [("09", "9"), ("0128", "128")] {
        let src = format!("int f(void) {{ return {literal}; }}");
        match CFrontend.parse_and_lower(Path::new("literal.c"), &src) {
            Ok(_) => panic!("`{literal}` must be refused"),
            Err(e) => {
                let text = format!("{e:?}");
                assert!(
                    text.contains("OCTAL"),
                    "the refusal of `{literal}` must name the octal reading, got: {text}"
                );
                assert!(
                    text.contains(&format!("`{digits}`")),
                    "the refusal of `{literal}` must name the digits `{digits}`, got: {text}"
                );
            }
        }
    }
}
