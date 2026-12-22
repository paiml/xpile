//! `CFrontend::parse_and_lower` lowers a `return <int>;` inside an `if` or `else`
//! block to a non-final `Stmt::Return` carrying that literal, keeps the
//! statements after it in the same block, and leaves the trailing return as the
//! function's own `return`.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Expr, Item, Module, Stmt};

fn lower(source: &str) -> Module {
    CFrontend
        .parse_and_lower(Path::new("guard.c"), source)
        .expect("the fixture parses")
}

/// The statements of the single function's body.
fn body(m: &Module) -> &[Stmt] {
    let Item::Function(f) = &m.items[0] else {
        unreachable!("the fixture is a single function")
    };
    &f.body.stmts
}

/// The then-block and else-block of a `Stmt::If`.
fn branches(stmt: &Stmt) -> (&[Stmt], &[Stmt]) {
    match stmt {
        Stmt::If {
            then_body,
            else_body,
            ..
        } => (then_body.as_slice(), else_body.as_slice()),
        other => panic!("expected Stmt::If, got {other:?}"),
    }
}

/// The integer of a `return <int>;` statement.
fn returned_int(stmt: &Stmt) -> i64 {
    match stmt {
        Stmt::Return(Expr::LitInt(v)) => *v,
        other => panic!("expected `return <int>;`, got {other:?}"),
    }
}

#[test]
fn early_return_in_then_block_carries_its_own_value() {
    // Two different returned values, so a hardcoded payload fails one of them.
    let seven = lower("int f(int x) { if (x < 0) { return 7; } return 9; }");
    let eleven = lower("int f(int x) { if (x < 0) { return 11; } return 9; }");
    let (then_a, else_a) = branches(&body(&seven)[0]);
    let (then_b, _) = branches(&body(&eleven)[0]);
    assert_eq!(then_a.len(), 1, "the then-block is the single early return");
    assert_eq!(returned_int(&then_a[0]), 7);
    assert_eq!(returned_int(&then_b[0]), 11);
    assert!(
        else_a.is_empty(),
        "an `if` with no `else` has an empty else-block"
    );
}

#[test]
fn early_return_in_else_block_is_not_the_trailing_return() {
    // The trailing `return` stays the function's own; the `else` block holds
    // the early return. Two different values, one per fixture.
    let five = lower("int g(int x) { if (x == 0) { x = 1; } else { return 5; } return 0; }");
    let twelve = lower("int g(int x) { if (x == 0) { x = 1; } else { return 12; } return 0; }");
    let (then_a, else_a) = branches(&body(&five)[0]);
    let (_, else_b) = branches(&body(&twelve)[0]);
    assert_eq!(then_a.len(), 1, "the then-block keeps its assignment");
    assert_eq!(returned_int(&else_a[0]), 5);
    assert_eq!(returned_int(&else_b[0]), 12);
    // The function's own trailing return is still `return 0;`, untouched by
    // the early return inside the else block.
    for m in [&five, &twelve] {
        let Item::Function(func) = &m.items[0] else {
            unreachable!("the fixture is a single function")
        };
        assert!(
            matches!(func.body.trailing_return, Expr::LitInt(0)),
            "trailing return stays `return 0;`, got {:?}",
            func.body.trailing_return
        );
    }
}

#[test]
fn statements_after_an_early_return_stay_in_the_same_block() {
    // The early return does not end the block: the assignment after it is
    // lowered as a statement of the same then-block, in order.
    let m = lower("int h(int x) { int y = 0; if (x < 0) { return 2; y = 1; } return y; }");
    let (then_body, else_body) = branches(&body(&m)[1]);
    assert_eq!(then_body.len(), 2, "return then assignment, in order");
    assert_eq!(returned_int(&then_body[0]), 2);
    assert!(
        matches!(&then_body[1], Stmt::Assign { name, value: Expr::LitInt(1) } if name == "y"),
        "the statement after the early return is `y = 1;`, got {:?}",
        then_body[1]
    );
    assert!(else_body.is_empty());
}
