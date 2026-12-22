//! `CFrontend::parse_and_lower` marks a `let` local `mutable` iff the local is
//! reassigned somewhere in the function (`mark_mutable`). The private helpers
//! `collect_reassigned` and `set_let_mut` each walk both branches of an `if`:
//! a local reassigned in the then-block, or in the else-block, is `let mut`,
//! and a `let` declared inside a branch is marked by its own branch. A local
//! that no statement reassigns stays immutable. Each case is pinned on two
//! different fixtures, so a hardcoded answer fails one of them.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Item, Module, Stmt};

fn lower(src: &str) -> Module {
    CFrontend
        .parse_and_lower(Path::new("mutability.c"), src)
        .expect("the fixture parses")
}

/// The statements of the single function's body.
fn body(m: &Module) -> &[Stmt] {
    let Item::Function(f) = &m.items[0] else {
        unreachable!("the fixture is a single function")
    };
    &f.body.stmts
}

/// The `mutable` flag of the `let` named `name`, searched through the body,
/// both branches of every `if`, and every `while` body. `None` if no such
/// `let` exists.
fn find_mutable(stmts: &[Stmt], name: &str) -> Option<bool> {
    for s in stmts {
        let found = match s {
            Stmt::Let {
                name: n, mutable, ..
            } if n == name => Some(*mutable),
            Stmt::If {
                then_body,
                else_body,
                ..
            } => find_mutable(then_body, name).or_else(|| find_mutable(else_body, name)),
            Stmt::While { body, .. } => find_mutable(body, name),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

#[test]
fn a_local_reassigned_in_the_then_block_is_mutable() {
    // Two locals with different names and different initial values.
    let a = lower("int f(int x) { int y = 0; if (x < 0) { y = 1; } return y; }");
    let b = lower("int g(int x) { int w = 7; if (x < 0) { w = 4; } return w; }");
    assert_eq!(
        find_mutable(body(&a), "y"),
        Some(true),
        "y is assigned in the then-block"
    );
    assert_eq!(
        find_mutable(body(&b), "w"),
        Some(true),
        "w is assigned in the then-block"
    );
}

#[test]
fn a_local_reassigned_in_the_else_block_is_mutable() {
    // The then-block is empty, so the only reassignment is in the else-block.
    let a = lower("int f(int x) { int y = 0; if (x < 0) { } else { y = 2; } return y; }");
    let b = lower("int g(int x) { int k = 9; if (x < 0) { } else { k = 5; } return k; }");
    assert_eq!(
        find_mutable(body(&a), "y"),
        Some(true),
        "y is assigned in the else-block"
    );
    assert_eq!(
        find_mutable(body(&b), "k"),
        Some(true),
        "k is assigned in the else-block"
    );
}

#[test]
fn a_local_no_statement_reassigns_stays_immutable() {
    // `z` and `a` are never assigned; `y` is assigned in both branches of an
    // if/else and so is mutable. The unassigned locals are the boundary.
    let a = lower(
        "int f(int x) { int y = 0; int z = 1; if (x < 0) { y = 4; } else { y = 5; } return z + y; }",
    );
    let b = lower("int g(int x) { int a = 3; if (x == 0) { } else { } return a; }");
    assert_eq!(
        find_mutable(body(&a), "z"),
        Some(false),
        "z is never reassigned"
    );
    assert_eq!(
        find_mutable(body(&a), "y"),
        Some(true),
        "y is reassigned in both branches"
    );
    assert_eq!(
        find_mutable(body(&b), "a"),
        Some(false),
        "a is never reassigned"
    );
}

#[test]
fn a_local_declared_and_reassigned_inside_a_branch_is_mutable() {
    // `t` is declared and reassigned in the then-block; `u` in the else-block.
    let a =
        lower("int f(int x) { int y = 0; if (x < 0) { int t = 5; t = t + x; y = t; } return y; }");
    let b = lower(
        "int g(int x) { int y = 0; if (x < 0) { y = 1; } else { int u = 8; u = u - x; y = u; } return y; }",
    );
    assert_eq!(
        find_mutable(body(&a), "t"),
        Some(true),
        "t is reassigned in the then-block"
    );
    assert_eq!(
        find_mutable(body(&b), "u"),
        Some(true),
        "u is reassigned in the else-block"
    );
}

#[test]
fn a_branch_local_that_is_never_reassigned_stays_immutable() {
    // `v` and `q` are declared inside a branch and only read there.
    let a = lower("int f(int x) { int y = 0; if (x < 0) { int v = 3; y = v; } return y; }");
    let b = lower(
        "int g(int x) { int y = 0; if (x < 0) { y = 1; } else { int q = 4; y = q; } return y; }",
    );
    assert_eq!(
        find_mutable(body(&a), "v"),
        Some(false),
        "v is never reassigned"
    );
    assert_eq!(
        find_mutable(body(&b), "q"),
        Some(false),
        "q is never reassigned"
    );
}
