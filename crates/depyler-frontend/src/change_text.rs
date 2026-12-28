//! PMAT-1008: the text of the first change of an object, for the refusal of an
//! aliased one. `b.append(...)` tells the reader where to look; "mutates the
//! shared object" does not.

use rustpython_ast::fold::{self, Fold};
use rustpython_parser::{ast, text_size::TextRange as R};
use std::collections::HashSet;

/// The first change in `body`, in source order, of an object that `names` name.
pub(crate) fn first(
    body: &[ast::Stmt],
    names: &[&str],
    changes: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let mut find = Find {
        names: names.iter().copied().collect(),
        changes,
        found: None,
    };
    for s in body {
        let Ok(_) = find.fold_stmt(s.clone());
        if find.found.is_some() {
            break;
        }
    }
    find.found
}

struct Find<'a> {
    names: HashSet<&'a str>,
    /// Whether a method of this name changes its object.
    changes: &'a dyn Fn(&str) -> bool,
    found: Option<String>,
}

impl Find<'_> {
    /// `b`, `b.items`, `b[...]`: the text of a place inside one of the names.
    fn place(&self, e: &ast::Expr) -> Option<String> {
        match e {
            ast::Expr::Name(n) => self.names.contains(n.id.as_str()).then(|| n.id.to_string()),
            ast::Expr::Attribute(a) => Some(format!("{}.{}", self.place(&a.value)?, a.attr)),
            ast::Expr::Subscript(s) => Some(format!("{}[...]", self.place(&s.value)?)),
            _ => None,
        }
    }

    /// A store into a place changes the object; one into the bare name does not.
    fn store(&mut self, target: &ast::Expr, text: impl Fn(&str) -> String) {
        if self.found.is_none() && !matches!(target, ast::Expr::Name(_)) {
            self.found = self.place(target).map(|p| text(&p));
        }
    }
}

impl Fold<R> for Find<'_> {
    type TargetU = R;
    type Error = std::convert::Infallible;
    type UserContext = ();

    fn will_map_user(&mut self, _: &R) {}

    fn map_user(&mut self, r: R, (): ()) -> Result<R, Self::Error> {
        Ok(r)
    }

    fn fold_stmt(&mut self, s: ast::Stmt) -> Result<ast::Stmt, Self::Error> {
        // The right side runs before the store.
        if let ast::Stmt::Assign(a) = &s {
            let Ok(_) = self.fold_expr((*a.value).clone());
            for t in &a.targets {
                self.store(t, |p| format!("{p} = ..."));
            }
        }
        match &s {
            ast::Stmt::AugAssign(a) => self.store(&a.target, |p| format!("{p} {}= ...", op(a.op))),
            ast::Stmt::Delete(d) => {
                for t in &d.targets {
                    self.store(t, |p| format!("del {p}"));
                }
            }
            _ => {}
        }
        fold::fold_stmt(self, s)
    }

    fn fold_expr(&mut self, e: ast::Expr) -> Result<ast::Expr, Self::Error> {
        if let (None, ast::Expr::Call(c)) = (&self.found, &e) {
            if let ast::Expr::Attribute(a) = c.func.as_ref() {
                if (self.changes)(a.attr.as_str()) {
                    let args = if c.args.is_empty() && c.keywords.is_empty() {
                        ""
                    } else {
                        "..."
                    };
                    self.found = self
                        .place(&a.value)
                        .map(|p| format!("{p}.{}({args})", a.attr));
                }
            }
        }
        fold::fold_expr(self, e)
    }
}

fn op(op: ast::Operator) -> &'static str {
    match op {
        ast::Operator::Add => "+",
        ast::Operator::Sub => "-",
        ast::Operator::Mult => "*",
        ast::Operator::MatMult => "@",
        ast::Operator::Div => "/",
        ast::Operator::Mod => "%",
        ast::Operator::Pow => "**",
        ast::Operator::LShift => "<<",
        ast::Operator::RShift => ">>",
        ast::Operator::BitOr => "|",
        ast::Operator::BitXor => "^",
        ast::Operator::BitAnd => "&",
        ast::Operator::FloorDiv => "//",
    }
}
