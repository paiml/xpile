//! `CFrontend::parse_and_lower` lowers a C call `callee(args)` to
//! `Expr::Call` with the callee's name and its arguments in source order.
//! An empty argument list gives no arguments, one argument gives one, and a
//! third argument is kept rather than dropped. Each of those shapes is pinned on
//! two different inputs, the argument order is checked by swapping operands, and
//! the last test covers one binary-expression and one nested-call argument.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{BinOp, Expr, Item};

/// Lower `int f(void) { return <body>; }` and return the returned expression.
fn returned(body: &str) -> Expr {
    let src = format!("int f(void) {{ return {body}; }}");
    let module = match CFrontend.parse_and_lower(Path::new("call.c"), &src) {
        Ok(module) => module,
        Err(e) => panic!("`{body}` must lower, got {e:?}"),
    };
    let Item::Function(f) = &module.items[0] else {
        unreachable!("the fixture is a single function")
    };
    f.body.trailing_return.clone()
}

fn call(callee: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        callee: callee.to_string(),
        args,
    }
}

fn bin(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    Expr::BinOp {
        op,
        lhs: Box::new(lhs),
        rhs: Box::new(rhs),
    }
}

fn ident(name: &str) -> Expr {
    Expr::Ident(name.to_string())
}

fn lit(v: i64) -> Expr {
    Expr::LitInt(v)
}

#[test]
fn a_call_with_no_arguments_has_an_empty_argument_list() {
    assert_eq!(returned("g()"), call("g", vec![]));
    assert_eq!(returned("helper()"), call("helper", vec![]));
}

#[test]
fn a_call_with_one_argument_keeps_exactly_that_argument() {
    assert_eq!(returned("g(7)"), call("g", vec![lit(7)]));
    assert_eq!(returned("g(a)"), call("g", vec![ident("a")]));
}

#[test]
fn a_call_with_two_arguments_keeps_both_in_source_order() {
    assert_eq!(returned("g(1, 2)"), call("g", vec![lit(1), lit(2)]));
    assert_eq!(returned("g(b, a)"), call("g", vec![ident("b"), ident("a")]));
}

#[test]
fn a_call_with_three_arguments_keeps_the_third_as_well() {
    // One step past the two-argument case: the third argument is not dropped.
    assert_eq!(
        returned("g(1, 2, 3)"),
        call("g", vec![lit(1), lit(2), lit(3)])
    );
    assert_eq!(
        returned("g(3, 2, 1)"),
        call("g", vec![lit(3), lit(2), lit(1)])
    );
}

#[test]
fn an_argument_may_be_a_binary_expression_or_a_nested_call() {
    // The comma ends the first argument (the sum); the nested call keeps its
    // own argument list.
    assert_eq!(
        returned("g(1 + 2, h(3))"),
        call(
            "g",
            vec![bin(BinOp::Add, lit(1), lit(2)), call("h", vec![lit(3)])]
        )
    );
}
