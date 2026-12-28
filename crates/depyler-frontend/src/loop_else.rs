//! `for … else` and `while … else` whose loop holds no `break`.
//!
//! Python runs the `else` suite when the loop ends without `break`. If the loop
//! has no `break` of its own, the suite always runs, so it is just the code
//! after the loop. Moving it there keeps its bindings at function scope; the
//! general lowering puts it inside `if !broke { … }`, where a Rust `let` dies at
//! the closing brace and a later read is rejected by rustc (E0425).

use rustpython_parser::ast;

/// Move every `else` suite that always runs to just after its loop.
pub(crate) fn splice(suite: Vec<ast::Stmt>) -> Vec<ast::Stmt> {
    let mut out = Vec::with_capacity(suite.len());
    for mut stmt in suite {
        for_each_suite(&mut stmt, &mut |body| {
            *body = splice(std::mem::take(body));
        });
        let orelse = match &mut stmt {
            ast::Stmt::For(f) if !has_own_break(&f.body) => std::mem::take(&mut f.orelse),
            ast::Stmt::While(w) if !has_own_break(&w.body) => std::mem::take(&mut w.orelse),
            _ => Vec::new(),
        };
        out.push(stmt);
        out.extend(orelse);
    }
    out
}

/// Whether `body` holds a `break` that ends the loop `body` belongs to. A
/// nested loop owns the breaks in its body, but not those in its `else`.
pub(crate) fn has_own_break(body: &[ast::Stmt]) -> bool {
    body.iter().any(|s| match s {
        ast::Stmt::Break(_) => true,
        ast::Stmt::For(f) => has_own_break(&f.orelse),
        ast::Stmt::AsyncFor(f) => has_own_break(&f.orelse),
        ast::Stmt::While(w) => has_own_break(&w.orelse),
        ast::Stmt::If(i) => has_own_break(&i.body) || has_own_break(&i.orelse),
        ast::Stmt::With(w) => has_own_break(&w.body),
        ast::Stmt::AsyncWith(w) => has_own_break(&w.body),
        ast::Stmt::Try(t) => {
            [&t.body, &t.orelse, &t.finalbody]
                .into_iter()
                .any(|b| has_own_break(b))
                || t.handlers.iter().any(|h| {
                    let ast::ExceptHandler::ExceptHandler(h) = h;
                    has_own_break(&h.body)
                })
        }
        // An `except*` group and a `match` may hold one; the general lowering
        // handles or refuses those, so answer "yes" and leave them alone.
        ast::Stmt::TryStar(_) | ast::Stmt::Match(_) => true,
        _ => false,
    })
}

fn for_each_suite(stmt: &mut ast::Stmt, f: &mut dyn FnMut(&mut Vec<ast::Stmt>)) {
    match stmt {
        ast::Stmt::FunctionDef(d) => f(&mut d.body),
        ast::Stmt::ClassDef(c) => f(&mut c.body),
        ast::Stmt::With(w) => f(&mut w.body),
        ast::Stmt::For(l) => {
            f(&mut l.body);
            f(&mut l.orelse);
        }
        ast::Stmt::While(w) => {
            f(&mut w.body);
            f(&mut w.orelse);
        }
        ast::Stmt::If(i) => {
            f(&mut i.body);
            f(&mut i.orelse);
        }
        ast::Stmt::Try(t) => {
            f(&mut t.body);
            f(&mut t.orelse);
            f(&mut t.finalbody);
            for h in &mut t.handlers {
                let ast::ExceptHandler::ExceptHandler(h) = h;
                f(&mut h.body);
            }
        }
        ast::Stmt::Match(m) => {
            for c in &mut m.cases {
                f(&mut c.body);
            }
        }
        _ => {}
    }
}
