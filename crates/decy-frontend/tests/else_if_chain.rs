//! `CFrontend::parse_and_lower` lowers an `if`/`else if`/`else` chain to nested
//! `Stmt::If` values: each `else if` becomes the only statement of the previous
//! `if`'s else block, and a plain `else` block keeps its statements in order.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Expr, Item, Module, Stmt};

fn lower(source: &str) -> Module {
    CFrontend
        .parse_and_lower(Path::new("chain.c"), source)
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

/// The number of `if` links in a chain: the `if` itself plus each `else if`
/// nested as the sole statement of the block before it.
fn chain_links(stmt: &Stmt) -> usize {
    match branches(stmt).1 {
        [only @ Stmt::If { .. }] => 1 + chain_links(only),
        _ => 1,
    }
}

/// The else block at the end of a chain: the else block of its last link.
fn innermost_else(stmt: &Stmt) -> &[Stmt] {
    match branches(stmt).1 {
        [only @ Stmt::If { .. }] => innermost_else(only),
        block => block,
    }
}

/// The values of a block of `y = <int>;` assignments, in order.
fn assigned_values(stmts: &[Stmt]) -> Vec<i64> {
    stmts
        .iter()
        .map(|s| match s {
            Stmt::Assign {
                name,
                value: Expr::LitInt(v),
            } if name == "y" => *v,
            other => panic!("expected `y = <int>;`, got {other:?}"),
        })
        .collect()
}

#[test]
fn each_else_if_nests_one_if_inside_the_previous_else() {
    // Chains of 2 and of 4 `if` links, so a fixed count cannot pass both.
    let short = lower(
        "int f(int x) { int y = 0; if (x < 0) { y = 1; } else if (x == 0) { y = 2; } else { y = 3; } return y; }",
    );
    let long = lower(
        "int f(int x) { int y = 0; if (x < 0) { y = 1; } else if (x == 0) { y = 2; } \
         else if (x == 1) { y = 3; } else if (x == 2) { y = 4; } else { y = 5; } return y; }",
    );
    assert_eq!(chain_links(&body(&short)[1]), 2);
    assert_eq!(chain_links(&body(&long)[1]), 4);
    assert_eq!(assigned_values(innermost_else(&body(&short)[1])), vec![3]);
    assert_eq!(assigned_values(innermost_else(&body(&long)[1])), vec![5]);
}

#[test]
fn a_missing_else_leaves_the_innermost_else_block_empty() {
    // A plain `if` with no `else`, and an `else if` chain with no final `else`.
    let no_else = lower("int f(int x) { int y = 0; if (x < 0) { y = 1; } return y; }");
    let chain = lower(
        "int f(int x) { int y = 0; if (x < 0) { y = 1; } else if (x == 0) { y = 2; } return y; }",
    );
    assert_eq!(chain_links(&body(&no_else)[1]), 1);
    assert_eq!(chain_links(&body(&chain)[1]), 2);
    assert!(innermost_else(&body(&no_else)[1]).is_empty());
    assert!(innermost_else(&body(&chain)[1]).is_empty());
}

#[test]
fn a_plain_else_keeps_every_statement_of_its_block_in_order() {
    // One then-statement against three, and two else-statements against one,
    // so a fixed count cannot pass both inputs.
    let a =
        lower("int f(int x) { int y = 0; if (x < 0) { y = 1; } else { y = 2; y = 3; } return y; }");
    let b = lower(
        "int f(int x) { int y = 0; if (x < 0) { y = 4; y = 5; y = 6; } else { y = 7; } return y; }",
    );
    let (a_then, a_else) = branches(&body(&a)[1]);
    let (b_then, b_else) = branches(&body(&b)[1]);
    assert_eq!(assigned_values(a_then), vec![1]);
    assert_eq!(assigned_values(a_else), vec![2, 3]);
    assert_eq!(assigned_values(b_then), vec![4, 5, 6]);
    assert_eq!(assigned_values(b_else), vec![7]);
}
