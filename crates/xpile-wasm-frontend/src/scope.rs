//! A WASM local belongs to its function and starts at zero. A Rust `let` belongs
//! to its block. A local that is read or written outside the block of its first
//! write is declared at the start of the function, with the zero of its type.

use std::collections::{BTreeMap, HashSet};
use xpile_frontend::FrontendError;
use xpile_meta_hir::{
    expr_children, stmt_children, stmt_children_mut, Block, Child, ChildMut, Expr, Function, Stmt,
    Type,
};

pub(crate) fn declare_first(func: &mut Function) -> Result<(), FrontendError> {
    let mut scan = Scan::default();
    scan.seen.extend(func.params.iter().map(|p| p.name.clone()));
    scan.block(&func.body.stmts);
    scan.expr(&func.body.trailing_return);
    if scan.outside.is_empty() {
        return Ok(());
    }
    let mut types = BTreeMap::new();
    for s in &mut func.body.stmts {
        assign_only(s, &scan.outside, &mut types);
    }
    let mut first = Vec::new();
    for (name, ty) in types {
        first.push(Stmt::Let {
            value: zero(&ty)?,
            name,
            ty,
            mutable: true,
        });
    }
    let block: &mut Block = &mut func.body;
    first.append(&mut block.stmts);
    block.stmts = first;
    Ok(())
}

fn zero(ty: &Type) -> Result<Expr, FrontendError> {
    match ty {
        Type::I64 => Ok(Expr::LitInt(0)),
        Type::F64 => Ok(Expr::LitFloat(0.0)),
        Type::Bool => Ok(Expr::LitBool(false)),
        // The address 0 holds a zero count in the modules that the backend writes.
        Type::List(_) => Ok(Expr::ListLit(Vec::new())),
        Type::Dict(..) => Ok(Expr::DictLit(Vec::new())),
        Type::Str => Ok(Expr::LitStr(String::new())),
        other => Err(FrontendError::Lower(format!(
            "a local of type {other:?} is used outside the block that sets it first"
        ))),
    }
}

#[derive(Default)]
struct Scan {
    /// The names that a `let` or a parameter declares at this point.
    seen: HashSet<String>,
    outside: HashSet<String>,
}

impl Scan {
    fn block(&mut self, stmts: &[Stmt]) {
        stmts.iter().for_each(|s| self.stmt(s));
    }

    fn name(&mut self, n: &str) {
        if !self.seen.contains(n) {
            self.outside.insert(n.to_string());
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { name, value, .. } => {
                self.expr(value);
                self.seen.insert(name.clone());
            }
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                self.expr(cond);
                self.inner(then_body);
                self.inner(else_body);
            }
            Stmt::While { cond, body } => {
                self.expr(cond);
                self.inner(body);
            }
            _ => {
                match s {
                    Stmt::Assign { name, .. } => self.name(name),
                    Stmt::IndexAssign { list_name: n, .. }
                    | Stmt::ListAppend { list_name: n, .. }
                    | Stmt::DictSet { dict_name: n, .. }
                    | Stmt::DelItem { name: n, .. } => self.name(n),
                    _ => {}
                }
                for c in stmt_children(s) {
                    match c {
                        Child::Stmt(s) => self.stmt(s),
                        Child::Expr(e) => self.expr(e),
                    }
                }
            }
        }
    }

    fn inner(&mut self, stmts: &[Stmt]) {
        let before = self.seen.clone();
        self.block(stmts);
        self.seen = before;
    }

    fn expr(&mut self, e: &Expr) {
        if let Expr::Ident(n) = e {
            self.name(n);
        }
        for c in expr_children(e) {
            match c {
                Child::Stmt(s) => self.stmt(s),
                Child::Expr(e) => self.expr(e),
            }
        }
    }
}

/// Turn the `let` of each of these names into a write, and keep its type.
fn assign_only(s: &mut Stmt, names: &HashSet<String>, types: &mut BTreeMap<String, Type>) {
    if let Stmt::Let {
        name, ty, value, ..
    } = s
    {
        if names.contains(name) {
            types.insert(name.clone(), ty.clone());
            *s = Stmt::Assign {
                name: std::mem::take(name),
                value: std::mem::replace(value, Expr::Unit),
            };
        }
        return;
    }
    for c in stmt_children_mut(s) {
        if let ChildMut::Stmt(s) = c {
            assign_only(s, names, types);
        }
    }
}
