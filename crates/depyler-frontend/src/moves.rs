//! A copy of each value that the program uses again after Rust would move it.
//!
//! Python gives a name; Rust gives the value away. In `f(v); print(v)` the call
//! takes `v`, and the next line does not compile. This pass goes through each
//! function from its end to its start and knows at each point which names are
//! still read later. A value that is given away while its name is read later is
//! copied first.
//!
//! It runs after `shared_object`, which refuses the programs where a copy would
//! show: those that change an object and read it under another name.

use std::collections::{HashMap, HashSet};

use xpile_meta_hir::{
    expr_children, expr_children_mut, stmt_children, stmt_children_mut, Block, Child, ChildMut,
    Expr, Function, Item, Module, PairIterKind, SortKey, Stmt, Type,
};

pub(crate) type Names = HashSet<String>;

pub(crate) fn copy_used_again(module: &mut Module) {
    let mut returns = HashMap::new();
    let mut enums = Names::new();
    for item in &module.items {
        match item {
            Item::Function(f) => {
                returns.insert(f.name.clone(), f.return_type.clone());
            }
            Item::Enum { name, .. } => {
                enums.insert(name.clone());
            }
            Item::Struct { .. } | Item::Const { .. } => {}
        }
    }
    let run = |f: &mut Function| {
        let mut types = Types {
            returns: &returns,
            enums: &enums,
            of: HashMap::new(),
            moved: Names::new(),
            captured: HashMap::new(),
        };
        for p in &f.params {
            types.name(&p.name, Some(p.ty.clone()));
        }
        types.block(&f.body);
        let mut walk = Walk {
            moved: types.moved,
            captured: types.captured,
            ..Walk::default()
        };
        walk.block(&mut f.body);
    };
    for item in &mut module.items {
        match item {
            Item::Function(f) => run(f),
            Item::Struct { methods, .. } => methods.iter_mut().for_each(run),
            Item::Const { .. } | Item::Enum { .. } => {}
        }
    }
}

/// Which names hold a value that Rust moves.
struct Types<'m> {
    returns: &'m HashMap<String, Type>,
    enums: &'m Names,
    of: HashMap<String, Type>,
    moved: Names,
    /// The names from outside that each nested function reads.
    captured: HashMap<String, Names>,
}

impl Types<'_> {
    fn is_moved(&self, ty: &Type) -> bool {
        match ty {
            Type::Str | Type::List(_) | Type::Dict(..) | Type::Set(_) => true,
            Type::Struct(name) => !self.enums.contains(name),
            Type::Tuple(parts) => parts.iter().any(|t| self.is_moved(t)),
            Type::Optional(t) => self.is_moved(t),
            _ => false,
        }
    }

    fn name(&mut self, name: &str, ty: Option<Type>) {
        let Some(ty) = ty else { return };
        if self.is_moved(&ty) {
            self.moved.insert(name.to_string());
        }
        self.of.insert(name.to_string(), ty);
    }

    /// The type of a value, where it is plain to see.
    fn value(&self, e: &Expr) -> Option<Type> {
        match e {
            Expr::Ident(n) => self.of.get(n).cloned(),
            Expr::LitStr(_) => Some(Type::Str),
            Expr::LitInt(_) => Some(Type::I64),
            Expr::Clone(v) => self.value(v),
            Expr::Call { callee, .. } => self.returns.get(callee).cloned(),
            Expr::TupleLit(es) => {
                let parts = es.iter().map(|e| self.value(e).unwrap_or(Type::Unit));
                Some(Type::Tuple(parts.collect()))
            }
            _ => None,
        }
    }

    fn element(&self, e: &Expr) -> Option<Type> {
        match self.value(e)? {
            Type::List(t) | Type::Set(t) => Some(*t),
            _ => None,
        }
    }

    fn block(&mut self, b: &Block) {
        b.stmts.iter().for_each(|s| self.stmt(s));
        self.expr(&b.trailing_return);
    }

    fn expr(&mut self, e: &Expr) {
        expr_children(e).into_iter().for_each(|c| self.child(c));
    }

    fn child(&mut self, c: Child) {
        match c {
            Child::Expr(e) => self.expr(e),
            Child::Stmt(s) => self.stmt(s),
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { name, ty, .. } => self.name(name, Some(ty.clone())),
            Stmt::LetTuple { names, value, .. } => {
                if let Some(Type::Tuple(parts)) = self.value(value) {
                    for (n, t) in names.iter().zip(parts) {
                        self.name(n, Some(t));
                    }
                }
            }
            Stmt::ForEach { var, elem_ty, .. } => self.name(var, Some(elem_ty.clone())),
            Stmt::ForEachPair {
                first,
                second,
                iter,
                kind,
                ..
            } => match kind {
                PairIterKind::Zip(other) => {
                    self.name(first, self.element(iter));
                    self.name(second, self.element(other));
                }
                PairIterKind::Enumerate { .. } => self.name(second, self.element(iter)),
                PairIterKind::Pairs => match (self.value(iter), self.element(iter)) {
                    (Some(Type::Dict(k, v)), _) => {
                        self.name(first, Some(*k));
                        self.name(second, Some(*v));
                    }
                    (_, Some(Type::Tuple(parts))) => {
                        for (n, t) in [first, second].into_iter().zip(parts) {
                            self.name(n, Some(t));
                        }
                    }
                    _ => {}
                },
            },
            Stmt::ForEachZip3 {
                first,
                second,
                third,
                iter1,
                iter2,
                iter3,
                ..
            } => {
                for (n, i) in [(first, iter1), (second, iter2), (third, iter3)] {
                    self.name(n, self.element(i));
                }
            }
            Stmt::NestedFn { name, params, .. } | Stmt::ClosureLet { name, params, .. } => {
                for (n, t, _) in params {
                    self.name(n, Some(t.clone()));
                }
                self.captured.insert(name.clone(), outside(s));
            }
            _ => {}
        }
        stmt_children(s).into_iter().for_each(|c| self.child(c));
    }
}

#[derive(Default)]
struct Walk {
    moved: Names,
    /// The names that are read later.
    live: Names,
    /// The names that can be read at any time: in a closure, the names from
    /// outside; in a `try`, the names of its handlers.
    held: Names,
    /// What is read after a `break` and after a `continue`.
    after_break: Names,
    after_continue: Names,
    /// The names from outside that each nested function reads.
    captured: HashMap<String, Names>,
}

impl Walk {
    fn block(&mut self, b: &mut Block) {
        self.expr(&mut b.trailing_return, true);
        self.stmts(&mut b.stmts);
    }

    fn stmts(&mut self, body: &mut [Stmt]) {
        body.iter_mut().rev().for_each(|s| self.stmt(s));
    }

    fn read(&mut self, name: &str) {
        if let Some(names) = self.captured.get(name) {
            self.live.extend(names.iter().cloned());
        }
        self.live.insert(name.to_string());
    }

    /// The value of `e` is given away if `given`.
    fn expr(&mut self, e: &mut Expr, given: bool) {
        match e {
            Expr::Ident(name) => {
                let name = name.clone();
                let again = self.live.contains(&name) || self.held.contains(&name);
                if given && again && self.moved.contains(&name) {
                    *e = Expr::Clone(Box::new(Expr::Ident(name.clone())));
                }
                self.read(&name);
            }
            Expr::Block(b) => self.block(b),
            Expr::IfExpr {
                cond,
                then_expr,
                else_expr,
            } => {
                let after = self.live.clone();
                self.expr(else_expr, true);
                let other = std::mem::replace(&mut self.live, after);
                self.expr(then_expr, true);
                self.live.extend(other);
                self.expr(cond, false);
            }
            Expr::TryCatch { body, handler, .. } => {
                self.expr(handler, true);
                self.expr(body, true);
            }
            Expr::Call { callee, args } => {
                self.all(args, true);
                let callee = callee.clone();
                self.read(&callee);
            }
            Expr::MethodCall { obj, args, .. } => {
                self.all(args, true);
                self.expr(obj, false);
            }
            Expr::ListLit(es) | Expr::SetLit(es) | Expr::TupleLit(es) => self.all(es, true),
            Expr::DictLit(pairs) => {
                // The writers copy each name here.
                for (k, v) in pairs.iter_mut().rev() {
                    self.expr(v, !matches!(v, Expr::Ident(_)));
                    self.expr(k, !matches!(k, Expr::Ident(_)));
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields.iter_mut().rev() {
                    self.expr(v, true);
                }
            }
            Expr::OptionExpr(Some(v)) => self.expr(v, true),
            Expr::DictGetOr { dict, key, default } => {
                self.expr(default, true);
                self.expr(key, false);
                self.expr(dict, false);
            }
            Expr::Map { list, lambda } | Expr::Filter { list, lambda } => {
                self.closure(lambda);
                self.expr(list, false);
            }
            Expr::Sorted {
                list,
                key: Some(key),
                ..
            }
            | Expr::ListMinMax {
                list,
                key: Some(key),
                default: None,
                ..
            } => {
                self.closure(key);
                self.expr(list, false);
            }
            _ => {
                for c in expr_children_mut(e).into_iter().rev() {
                    match c {
                        ChildMut::Expr(e) => self.expr(e, false),
                        ChildMut::Stmt(s) => self.stmt(s),
                    }
                }
            }
        }
    }

    fn all(&mut self, es: &mut [Expr], given: bool) {
        es.iter_mut().rev().for_each(|e| self.expr(e, given));
    }

    /// A body that can run many times: it can give away only its own names.
    fn many_times(&mut self, own: &[&str], outside: Names, body: impl FnOnce(&mut Self)) {
        let held = self.held.clone();
        self.held.extend(outside.iter().cloned());
        own.iter().for_each(|n| {
            self.held.remove(*n);
        });
        let after = std::mem::take(&mut self.live);
        body(self);
        self.held = held;
        self.live = after;
        self.live.extend(outside);
    }

    fn closure(&mut self, f: &mut SortKey) {
        let param = f.param.clone();
        let mut outside = Names::new();
        names_in_expr(&f.body, &mut outside);
        outside.remove(&param);
        self.many_times(&[&param], outside, |w| w.expr(&mut f.body, true));
    }

    fn repeat(&mut self, var: &[&str], mut head: impl FnMut(&mut Self), body: &mut [Stmt]) {
        let after = self.live.clone();
        let outer_break = std::mem::replace(&mut self.after_break, after.clone());
        let outer_continue = std::mem::take(&mut self.after_continue);
        let mut start = after;
        loop {
            self.live = start.clone();
            head(self);
            self.after_continue = self.live.clone();
            self.stmts(body);
            var.iter().for_each(|n| {
                self.live.remove(*n);
            });
            head(self);
            if self.live.is_subset(&start) {
                break;
            }
            start.extend(self.live.drain());
        }
        self.live = start;
        self.after_break = outer_break;
        self.after_continue = outer_continue;
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match s {
            Stmt::Return(e) => {
                self.live.clear();
                self.expr(e, true);
            }
            Stmt::Break => self.live = self.after_break.clone(),
            Stmt::Continue => self.live = self.after_continue.clone(),
            Stmt::Let { name, value, .. } | Stmt::Assign { name, value } => {
                self.live.remove(name);
                self.expr(value, true);
            }
            Stmt::LetTuple { names, value, .. } => {
                names.iter().for_each(|n| {
                    self.live.remove(n);
                });
                self.expr(value, true);
            }
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let after = self.live.clone();
                self.stmts(else_body);
                let other = std::mem::replace(&mut self.live, after);
                self.stmts(then_body);
                self.live.extend(other);
                self.expr(cond, false);
            }
            Stmt::While { cond, body } => self.repeat(&[], |w| w.expr(cond, false), body),
            Stmt::ForRange {
                start, stop, body, ..
            } => {
                self.repeat(&[], |_| {}, body);
                self.expr(stop, false);
                self.expr(start, false);
            }
            Stmt::ForEach {
                var, iter, body, ..
            } => {
                self.repeat(&[var], |_| {}, body);
                self.expr(iter, false);
            }
            Stmt::ForEachPair {
                first,
                second,
                iter,
                kind,
                body,
            } => {
                self.repeat(&[first, second], |_| {}, body);
                if let PairIterKind::Zip(other) = kind {
                    self.expr(other, false);
                }
                self.expr(iter, false);
            }
            Stmt::ForEachZip3 {
                first,
                second,
                third,
                iter1,
                iter2,
                iter3,
                body,
            } => {
                self.repeat(&[first, second, third], |_| {}, body);
                for iter in [iter3, iter2, iter1] {
                    self.expr(iter, false);
                }
            }
            Stmt::TryCatch {
                body,
                handler,
                extra_handlers,
                finally,
                ..
            } => {
                let outer = self.held.clone();
                self.stmts(finally);
                names_in(finally, &mut self.held);
                let after = self.live.clone();
                let mut handlers = Names::new();
                for h in [handler]
                    .into_iter()
                    .chain(extra_handlers.iter_mut().map(|h| &mut h.body))
                {
                    self.live = after.clone();
                    self.stmts(h);
                    names_in(h, &mut self.held);
                    handlers.extend(self.live.drain());
                }
                // Any part of the body can stop, and what follows then runs.
                self.held.extend(handlers.iter().cloned());
                self.live = after;
                self.stmts(body);
                self.live.extend(handlers);
                self.held = outer;
            }
            Stmt::NestedFn { name, params, .. } | Stmt::ClosureLet { name, params, .. } => {
                let own: Vec<String> = params.iter().map(|(n, ..)| n.clone()).collect();
                let own: Vec<&str> = own.iter().map(String::as_str).collect();
                let outside = self.captured.get(name).cloned().unwrap_or_default();
                self.many_times(&own, outside, |w| match s {
                    Stmt::NestedFn { body, .. } => w.block(body),
                    Stmt::ClosureLet { body, .. } => w.expr(body, true),
                    _ => {}
                });
            }
            Stmt::DictSet { value, key, .. } => {
                self.expr(value, true);
                self.expr(key, false);
                self.target(s);
            }
            Stmt::IndexAssign { indices, value, .. } => {
                self.expr(value, true);
                self.all(indices, false);
                self.target(s);
            }
            Stmt::ListInsert { index, elem, .. } => {
                self.expr(elem, true);
                self.expr(index, false);
                self.target(s);
            }
            Stmt::IndexAppend { index, elem, .. } => {
                self.expr(elem, true);
                self.expr(index, false);
                self.target(s);
            }
            Stmt::DictSetdefaultAppend {
                key, default, elem, ..
            } => {
                self.expr(elem, true);
                self.expr(default, true);
                self.expr(key, true);
                self.target(s);
            }
            Stmt::FieldAssign { value, .. }
            | Stmt::ListAppend { elem: value, .. }
            | Stmt::SetAdd { elem: value, .. } => {
                self.expr(value, true);
                self.target(s);
            }
            _ => {
                for c in stmt_children_mut(s).into_iter().rev() {
                    match c {
                        ChildMut::Expr(e) => self.expr(e, false),
                        ChildMut::Stmt(s) => self.stmt(s),
                    }
                }
                self.target(s);
            }
        }
    }

    /// The object that a statement changes is read too.
    fn target(&mut self, s: &Stmt) {
        if let Some(name) = changed(s) {
            let name = name.to_string();
            self.read(&name);
        }
    }
}

fn changed(s: &Stmt) -> Option<&str> {
    match s {
        Stmt::IndexAssign { list_name: n, .. }
        | Stmt::DictSet { dict_name: n, .. }
        | Stmt::IndexAppend { base: n, .. }
        | Stmt::DictSetdefaultAppend { dict: n, .. }
        | Stmt::NestedSubscriptAssign { base: n, .. }
        | Stmt::FieldIndexAssign { obj: n, .. }
        | Stmt::FieldAssign { obj: n, .. }
        | Stmt::DelItem { name: n, .. }
        | Stmt::ListAppend { list_name: n, .. }
        | Stmt::SetAdd { set_name: n, .. }
        | Stmt::SetRemove { set_name: n, .. }
        | Stmt::ListMutate { list_name: n, .. }
        | Stmt::ListExtend { list_name: n, .. }
        | Stmt::DictUpdate { dict_name: n, .. }
        | Stmt::ListInsert { list_name: n, .. }
        | Stmt::ListRemoveValue { list_name: n, .. } => Some(n.split('.').next().unwrap_or(n)),
        _ => None,
    }
}

/// The names that a nested function reads from outside.
pub(crate) fn outside(f: &Stmt) -> Names {
    let (mut names, mut own) = (Names::new(), Names::new());
    for c in stmt_children(f) {
        made_in(&c, &mut own);
        names_in_child(c, &mut names);
    }
    if let Stmt::NestedFn { params, .. } | Stmt::ClosureLet { params, .. } = f {
        own.extend(params.iter().map(|(n, ..)| n.clone()));
    }
    names.retain(|n| !own.contains(n));
    names
}

/// The names that a part of a function makes.
fn made_in(c: &Child, own: &mut Names) {
    let below = match c {
        Child::Expr(e) => expr_children(e),
        Child::Stmt(s) => {
            match s {
                Stmt::Let { name, .. }
                | Stmt::ForRange { var: name, .. }
                | Stmt::ForEach { var: name, .. } => {
                    own.insert(name.clone());
                }
                Stmt::LetTuple { names, .. } => own.extend(names.iter().cloned()),
                Stmt::ForEachPair { first, second, .. } => {
                    own.extend([first.clone(), second.clone()]);
                }
                Stmt::ForEachZip3 {
                    first,
                    second,
                    third,
                    ..
                } => own.extend([first.clone(), second.clone(), third.clone()]),
                _ => {}
            }
            stmt_children(s)
        }
    };
    below.iter().for_each(|c| made_in(c, own));
}

fn names_in(body: &[Stmt], out: &mut Names) {
    for s in body {
        out.extend(changed(s).map(str::to_string));
        for c in stmt_children(s) {
            names_in_child(c, out);
        }
    }
}

fn names_in_expr(e: &Expr, out: &mut Names) {
    if let Expr::Ident(n) = e {
        out.insert(n.clone());
    }
    for c in expr_children(e) {
        names_in_child(c, out);
    }
}

fn names_in_child(c: Child, out: &mut Names) {
    match c {
        Child::Expr(e) => names_in_expr(e, out),
        Child::Stmt(s) => names_in(std::slice::from_ref(s), out),
    }
}
