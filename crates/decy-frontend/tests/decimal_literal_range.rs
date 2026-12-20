//! `CFrontend::parse_and_lower` reads a decimal integer literal as an `i64`:
//! a value up to `i64::MAX` lowers to that exact value, and one that does not
//! fit is refused with a message that names the literal.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Expr, Item};

/// Lower `int f(void) { return <literal>; }` and return the outcome.
fn lower_return(literal: &str) -> Result<i64, String> {
    let src = format!("int f(void) {{ return {literal}; }}");
    let module = CFrontend
        .parse_and_lower(Path::new("range.c"), &src)
        .map_err(|e| format!("{e:?}"))?;
    let Item::Function(f) = &module.items[0] else {
        unreachable!("the fixture is a single function")
    };
    match &f.body.trailing_return {
        Expr::LitInt(v) => Ok(*v),
        other => Err(format!(
            "`{literal}` lowered to {other:?}, not an integer literal"
        )),
    }
}

#[test]
fn a_decimal_literal_at_or_below_i64_max_lowers_to_its_exact_value() {
    // The largest i64 itself, and a different value (2^62) so that a
    // hardcoded result cannot pass both.
    assert_eq!(lower_return("9223372036854775807"), Ok(i64::MAX));
    assert_eq!(
        lower_return("4611686018427387904"),
        Ok(4_611_686_018_427_387_904)
    );
}

#[test]
fn a_decimal_literal_one_past_i64_max_is_refused_naming_the_literal() {
    // i64::MAX + 1 is the first value that does not fit; u64::MAX is far past it.
    for literal in ["9223372036854775808", "18446744073709551615"] {
        match lower_return(literal) {
            Ok(v) => panic!("`{literal}` must be refused, but lowered to {v}"),
            Err(text) => {
                assert!(
                    text.contains("does not fit in i64"),
                    "the refusal of `{literal}` must say it does not fit in i64, got: {text}"
                );
                assert!(
                    text.contains(&format!("`{literal}`")),
                    "the refusal must name the literal `{literal}`, got: {text}"
                );
            }
        }
    }
}
