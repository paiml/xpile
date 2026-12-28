//! Which expressions change a value when they run.
//!
//! Python runs each operand once, from left to right. A backend may write an
//! operand twice, or in another order, only if nothing can show the difference.

use crate::{
    expr_children, expr_children_mut, stmt_children, stmt_children_mut, Block, Child, ChildMut,
    Expr, Function, Item, Module, PairIterKind, Stmt, Type,
};
use std::collections::BTreeSet;

/// A name, a literal, or a conversion of one: it has no effect, it cannot stop
/// the program, and it can run any number of times at any place.
pub fn is_plain(e: &Expr) -> bool {
    match e {
        Expr::Ident(_)
        | Expr::LitInt(_)
        | Expr::LitFloat(_)
        | Expr::LitBool(_)
        | Expr::LitStr(_) => true,
        Expr::Clone(v) | Expr::NumCast { value: v, .. } => is_plain(v),
        Expr::FieldAccess { obj, .. } => is_plain(obj),
        _ => false,
    }
}

/// The name that a removal or a `setdefault` inside `e` changes.
fn changed_name(e: &Expr) -> Option<&str> {
    let (Expr::ListPop { list: c, .. }
    | Expr::DictPop { dict: c, .. }
    | Expr::DictSetDefault { dict: c, .. }) = e
    else {
        return None;
    };
    let mut c = &**c;
    loop {
        match c {
            Expr::Ident(n) => return Some(n),
            Expr::Index { collection: v, .. }
            | Expr::DictGet { dict: v, .. }
            | Expr::FieldAccess { obj: v, .. } => c = v,
            _ => return None,
        }
    }
}

fn any_child(children: Vec<Child<'_>>, test: &mut dyn FnMut(Child<'_>) -> bool) -> bool {
    children.into_iter().any(test)
}

/// Whether running `e` removes from or adds to a value. `changers` holds the
/// functions and methods of the module that change an argument.
pub fn changes(e: &Expr, changers: &BTreeSet<String>) -> bool {
    let here = match e {
        Expr::ListPop { .. } | Expr::DictPop { .. } | Expr::DictSetDefault { .. } => true,
        Expr::Call { callee: f, .. } | Expr::MethodCall { method: f, .. } => changers.contains(f),
        _ => false,
    };
    here || any_child(expr_children(e), &mut |c| match c {
        Child::Expr(e) => changes(e, changers),
        Child::Stmt(s) => stmt_changes(s, changers),
    })
}

fn stmt_changes(s: &Stmt, changers: &BTreeSet<String>) -> bool {
    any_child(stmt_children(s), &mut |c| match c {
        Child::Expr(e) => changes(e, changers),
        Child::Stmt(s) => stmt_changes(s, changers),
    })
}

/// The functions and methods of the module that change a value they get.
pub fn changers(module: &Module) -> BTreeSet<String> {
    let mut functions: Vec<&Function> = Vec::new();
    for item in &module.items {
        match item {
            Item::Function(f) => functions.push(f),
            Item::Struct { methods, .. } => functions.extend(methods),
            _ => {}
        }
    }
    let mut found = BTreeSet::new();
    loop {
        let before = found.len();
        for f in &functions {
            if !found.contains(&f.name) && changes_what_it_gets(f, &found) {
                found.insert(f.name.clone());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

fn changes_what_it_gets(f: &Function, changers: &BTreeSet<String>) -> bool {
    let mut scan = Given {
        names: f
            .params
            .iter()
            .filter(|p| is_object(&p.ty))
            .map(|p| p.name.clone())
            .collect(),
        changers,
        found: false,
    };
    // A name that comes later in the text can give its value to an earlier one
    // in a loop, so the scan repeats until it knows every name.
    loop {
        let before = scan.names.len();
        f.body.stmts.iter().for_each(|s| scan.stmt(s));
        scan.expr(&f.body.trailing_return);
        if scan.found || scan.names.len() == before {
            return scan.found;
        }
    }
}

/// The names that may hold a value from the caller, or a part of one.
struct Given<'a> {
    names: BTreeSet<String>,
    changers: &'a BTreeSet<String>,
    found: bool,
}

impl Given<'_> {
    fn reads(&self, e: &Expr) -> bool {
        matches!(e, Expr::Ident(n) if self.names.contains(n))
            || any_child(expr_children(e), &mut |c| match c {
                Child::Expr(e) => self.reads(e),
                Child::Stmt(_) => true,
            })
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let {
                name, ty, value, ..
            } if is_object(ty) && self.reads(value) => {
                self.names.insert(name.clone());
            }
            Stmt::ForEach {
                var, iter, elem_ty, ..
            } if is_object(elem_ty) && self.reads(iter) => {
                self.names.insert(var.clone());
            }
            Stmt::ForEachPair {
                first,
                second,
                iter,
                kind,
                ..
            } => {
                let other = matches!(kind, PairIterKind::Zip(b) if self.reads(b));
                if other || self.reads(iter) {
                    self.names.extend([first.clone(), second.clone()]);
                }
            }
            Stmt::IndexAssign { list_name: n, .. }
            | Stmt::ListAppend { list_name: n, .. }
            | Stmt::ListMutate { list_name: n, .. }
            | Stmt::ListInsert { list_name: n, .. }
            | Stmt::DictSet { dict_name: n, .. }
            | Stmt::DictUpdate { dict_name: n, .. }
            | Stmt::DictSetdefaultAppend { dict: n, .. }
            | Stmt::IndexAppend { base: n, .. }
            | Stmt::NestedSubscriptAssign { base: n, .. }
            | Stmt::SetAdd { set_name: n, .. }
            | Stmt::SetRemove { set_name: n, .. }
            | Stmt::FieldIndexAssign { obj: n, .. }
            | Stmt::FieldAssign { obj: n, .. }
            | Stmt::DelItem { name: n, .. } => self.found |= self.names.contains(n),
            _ => {}
        }
        for c in stmt_children(s) {
            self.child(c);
        }
    }

    fn expr(&mut self, e: &Expr) {
        self.found |= changed_name(e).is_some_and(|n| self.names.contains(n));
        if let Expr::Call { callee: f, args }
        | Expr::MethodCall {
            method: f, args, ..
        } = e
        {
            let given = args.iter().any(|a| self.reads(a));
            let object = matches!(e, Expr::MethodCall { obj, .. } if self.reads(obj));
            self.found |= self.changers.contains(f) && (given || object);
        }
        for c in expr_children(e) {
            self.child(c);
        }
    }

    fn child(&mut self, c: Child<'_>) {
        match c {
            Child::Expr(e) => self.expr(e),
            Child::Stmt(s) => self.stmt(s),
        }
    }
}

/// Two names can hold one value of this type, and see each other's change.
fn is_object(ty: &Type) -> bool {
    !matches!(
        ty,
        Type::I64 | Type::F64 | Type::Bool | Type::Str | Type::Unit
    )
}

/// Make each name mutable that an expression removes from or adds to.
pub fn mark_changed_names(module: &mut Module) {
    for item in &mut module.items {
        match item {
            Item::Function(f) => mark_function(f),
            Item::Struct { methods, .. } => methods.iter_mut().for_each(mark_function),
            _ => {}
        }
    }
}

fn mark_function(f: &mut Function) {
    let mut names = BTreeSet::new();
    names_in_block(&f.body, &mut names);
    if names.is_empty() {
        return;
    }
    for p in &mut f.params {
        p.mutable |= names.contains(&p.name);
    }
    mark_block(&mut f.body, &names);
}

fn names_in_block(b: &Block, names: &mut BTreeSet<String>) {
    b.stmts.iter().for_each(|s| names_in(Child::Stmt(s), names));
    names_in(Child::Expr(&b.trailing_return), names);
}

fn names_in(c: Child<'_>, names: &mut BTreeSet<String>) {
    let inner = match c {
        Child::Expr(e) => {
            names.extend(changed_name(e).map(str::to_string));
            expr_children(e)
        }
        Child::Stmt(s) => stmt_children(s),
    };
    inner.into_iter().for_each(|c| names_in(c, names));
}

fn mark_block(b: &mut Block, names: &BTreeSet<String>) {
    b.stmts
        .iter_mut()
        .for_each(|s| mark(ChildMut::Stmt(s), names));
    mark(ChildMut::Expr(&mut b.trailing_return), names);
}

fn mark(c: ChildMut<'_>, names: &BTreeSet<String>) {
    let inner = match c {
        ChildMut::Expr(e) => expr_children_mut(e),
        ChildMut::Stmt(s) => {
            if let Stmt::Let { name, mutable, .. } = s {
                *mutable |= names.contains(name);
            }
            stmt_children_mut(s)
        }
    };
    inner.into_iter().for_each(|c| mark(c, names));
}
