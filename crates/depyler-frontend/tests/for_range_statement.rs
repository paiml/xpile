//! `for i in range(...)` stays one statement of the meta-HIR, and
//! `expand_for_ranges` writes it out as the counter loop.

use xpile_frontend::Frontend;
use xpile_meta_hir::{expand_for_ranges, Expr, Item, Module, Stmt};

fn module(source: &str) -> Module {
    depyler_frontend::PythonFrontend
        .parse_and_lower("s.py".as_ref(), source)
        .expect("the sample lowers")
}

fn body(module: &Module) -> &[Stmt] {
    let Item::Function(f) = &module.items[0] else {
        panic!("not a function");
    };
    &f.body.stmts
}

/// `start`, `step` and `declares` of the only loop in the function.
fn only_loop(source: &str) -> (Expr, i64, bool) {
    let module = module(source);
    let mut loops = body(&module).iter().filter_map(|s| match s {
        Stmt::ForRange {
            var,
            start,
            step,
            declares,
            ..
        } => {
            assert_eq!(var, "i");
            Some((start.clone(), *step, *declares))
        }
        Stmt::While { .. } => panic!("a `while` stands for the loop"),
        _ => None,
    });
    let first = loops.next().expect("a counted loop");
    assert!(loops.next().is_none());
    first
}

#[test]
fn each_form_of_range_is_one_statement() {
    let source = |range: &str, before: &str| {
        format!("def f(n: int) -> int:\n    s = 0\n{before}    for i in {range}:\n        s += i\n    return s\n")
    };
    let zero = || Expr::LitInt(0);
    assert_eq!(only_loop(&source("range(n)", "")), (zero(), 1, true));
    assert_eq!(
        only_loop(&source("range(2, n)", "")),
        (Expr::LitInt(2), 1, true)
    );
    assert_eq!(
        only_loop(&source("range(n, 0, -3)", "")),
        (Expr::Ident("n".into()), -3, true)
    );
    // A name that is bound already is assigned, not declared.
    assert_eq!(
        only_loop(&source("range(n)", "    i = 7\n")),
        (zero(), 1, false)
    );
}

/// The bound is read once, and a `continue` still counts.
#[test]
fn the_written_out_loop_keeps_the_hidden_counter() {
    let module = module(
        "def f(n: int) -> int:\n    s = 0\n    for i in range(n):\n        if i == 2:\n            continue\n        s += i\n    return s\n",
    );
    let written = expand_for_ranges(&module);
    let names: Vec<&str> = body(&written)
        .iter()
        .filter_map(|s| match s {
            Stmt::Let { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["s", "__forc0", "i", "__forstop1"]);
    let Some(Stmt::While { body, .. }) = body(&written).last() else {
        panic!("not a `while`");
    };
    let counts = |s: &Stmt| matches!(s, Stmt::Assign { name, .. } if name == "__forc0");
    assert!(counts(body.last().expect("a body")));
    let before_continue = body.iter().any(|s| {
        matches!(s, Stmt::If { then_body, .. }
            if matches!(&then_body[..], [a, Stmt::Continue] if counts(a)))
    });
    assert!(before_continue, "{body:?}");
}

/// Nothing is copied for a module without such a loop.
#[test]
fn a_module_without_a_counted_loop_is_borrowed() {
    let module = module("def f(n: int) -> int:\n    while n > 3:\n        n -= 1\n    return n\n");
    let written = expand_for_ranges(&module);
    assert!(matches!(written, std::borrow::Cow::Borrowed(_)));
}
