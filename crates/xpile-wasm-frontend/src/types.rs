//! The type of each `i32` (PMAT-952, PMAT-1392).
//!
//! The backend writes a bool, a C `unsigned int` and the address of a list, a
//! string or a dict as `i32`. The use of a value shows which one it is: a list is
//! indexed, a bool is the result of a comparison or the condition of an `if`. What is known of one
//! name holds for each name that it flows to, also through calls and returns.
//! An `i32` whose use shows nothing is refused, and not guessed.

use crate::memory::{Memory, DICT, LIST};
use std::collections::HashMap;
use xpile_frontend::FrontendError;
use xpile_meta_hir::{
    expr_children, expr_children_mut, stmt_children, stmt_children_mut, BinOp, Child, ChildMut,
    Expr, Function, Stmt, Type, UnOp,
};

/// A name of a function; the empty name is the value that the function returns.
type Name = (usize, String);

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Bool,
    Str,
    List,
    Dict,
}

/// What is known of an `i32`.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Known {
    kind: Option<Kind>,
    /// Of an element of the list, or of a key of the dict.
    part: Option<Type>,
    /// `len` reads it: it is a list or a dict.
    counted: bool,
}

impl Known {
    pub(crate) fn of(kind: Kind) -> Self {
        Self {
            kind: Some(kind),
            ..Self::default()
        }
    }

    pub(crate) fn list(elem: Option<Type>) -> Self {
        Self {
            part: elem,
            ..Self::of(Kind::List)
        }
    }

    pub(crate) fn dict(key: Option<Type>) -> Self {
        Self {
            part: key,
            ..Self::of(Kind::Dict)
        }
    }

    pub(crate) fn counted() -> Self {
        Self {
            counted: true,
            ..Self::default()
        }
    }
}

#[derive(Default)]
struct Types {
    funcs: HashMap<String, (usize, Vec<String>)>,
    literals: Vec<Vec<Known>>,
    of: HashMap<Name, usize>,
    parent: Vec<usize>,
    known: Vec<Known>,
    clash: Option<String>,
}

impl Types {
    fn node(&mut self, name: Name) -> usize {
        let next = self.parent.len();
        let n = *self.of.entry(name).or_insert(next);
        if n == next {
            self.parent.push(n);
            self.known.push(Known::default());
        }
        self.root(n)
    }

    fn root(&self, mut n: usize) -> usize {
        while self.parent[n] != n {
            n = self.parent[n];
        }
        n
    }

    fn learn(&mut self, name: Name, more: &Known) {
        let what = name.1.clone();
        let n = self.node(name);
        let old = &mut self.known[n];
        let differ = matches!((old.kind, more.kind), (Some(a), Some(b)) if a != b)
            || matches!((&old.part, &more.part), (Some(a), Some(b)) if a != b);
        old.kind = old.kind.or(more.kind);
        old.part = old.part.take().or(more.part.clone());
        old.counted |= more.counted;
        let one = matches!(old.kind, Some(Kind::Bool | Kind::Str));
        if differ || (one && old.counted) {
            self.clash.get_or_insert(what);
        }
    }

    fn join(&mut self, a: Name, b: Name) {
        let (from, to) = (self.node(a), self.node(b.clone()));
        if from != to {
            self.parent[from] = to;
            let known = std::mem::take(&mut self.known[from]);
            self.learn(b, &known);
        }
    }

    /// The value `e` in the function `f` goes to the name `to`.
    fn flow(&mut self, f: usize, e: &Expr, to: Name) {
        match e {
            Expr::Ident(n) => self.join((f, n.clone()), to),
            Expr::IfExpr {
                then_expr,
                else_expr,
                ..
            } => {
                self.flow(f, then_expr, to.clone());
                self.flow(f, else_expr, to);
            }
            Expr::Call { callee, .. } if self.funcs.contains_key(callee) => {
                let g = self.funcs[callee].0;
                self.join((g, String::new()), to);
            }
            _ => {
                if let Some(known) = self.made(f, e) {
                    self.learn(to, &known);
                }
            }
        }
    }

    /// What an expression that is no name shows of its own value.
    fn made(&mut self, f: usize, e: &Expr) -> Option<Known> {
        match e {
            Expr::Call { callee, args } if callee == LIST || callee == DICT => {
                self.literal(f, args).cloned()
            }
            Expr::Index { collection, .. } => {
                let Expr::Ident(xs) = &**collection else {
                    return None;
                };
                let n = self.node((f, xs.clone()));
                (self.known[n].part == Some(Type::Bool)).then(|| Known::of(Kind::Bool))
            }
            Expr::BinOp { op, .. } if is_test(*op) => Some(Known::of(Kind::Bool)),
            Expr::ListContains { .. }
            | Expr::DictContains { .. }
            | Expr::StrContains { .. }
            | Expr::UnOp { op: UnOp::Not, .. } => Some(Known::of(Kind::Bool)),
            Expr::LitStr(_) | Expr::Concat { .. } | Expr::StrCharAt { .. } | Expr::Chr { .. } => {
                Some(Known::of(Kind::Str))
            }
            _ => None,
        }
    }

    fn literal(&self, f: usize, args: &[Expr]) -> Option<&Known> {
        match args.first() {
            Some(Expr::LitInt(k)) => self.literals[f].get(*k as usize),
            _ => None,
        }
    }

    fn is_bool(&mut self, f: usize, e: &Expr) {
        self.is(f, e, &Known::of(Kind::Bool));
    }

    /// The use of `e` shows `known`.
    fn is(&mut self, f: usize, e: &Expr, known: &Known) {
        match e {
            Expr::Ident(n) => self.learn((f, n.clone()), known),
            Expr::Call { callee, .. } if self.funcs.contains_key(callee) => {
                let g = self.funcs[callee].0;
                self.learn((g, String::new()), known);
            }
            Expr::IfExpr {
                then_expr,
                else_expr,
                ..
            } => {
                self.is(f, then_expr, known);
                self.is(f, else_expr, known);
            }
            _ => {
                let made = self.made(f, e).and_then(|m| m.kind);
                if matches!((made, known.kind), (Some(a), Some(b)) if a != b) {
                    self.clash.get_or_insert("of an expression".into());
                }
            }
        }
    }

    /// `i32.eq` compares addresses. It is `==` of two bools only.
    fn is_no_address(&mut self, f: usize, e: &Expr) -> bool {
        let name = match e {
            Expr::Ident(n) => (f, n.clone()),
            Expr::Call { callee, .. } if self.funcs.contains_key(callee) => {
                (self.funcs[callee].0, String::new())
            }
            Expr::IfExpr {
                then_expr,
                else_expr,
                ..
            } => return self.is_no_address(f, then_expr) && self.is_no_address(f, else_expr),
            _ => {
                let made = self.made(f, e).and_then(|m| m.kind);
                return matches!(made, None | Some(Kind::Bool));
            }
        };
        let n = self.node(name);
        matches!(self.known[n].kind, None | Some(Kind::Bool))
    }

    fn stmt(&mut self, f: usize, s: &Stmt) {
        match s {
            Stmt::Let { name, value, .. } | Stmt::Assign { name, value } => {
                self.flow(f, value, (f, name.clone()));
            }
            Stmt::Return(value) => self.flow(f, value, (f, String::new())),
            Stmt::If { cond, .. } | Stmt::While { cond, .. } => self.is_bool(f, cond),
            Stmt::IndexAssign {
                list_name, value, ..
            }
            | Stmt::ListAppend {
                list_name,
                elem: value,
            } => {
                let n = self.node((f, list_name.clone()));
                if self.known[n].part == Some(Type::Bool) {
                    self.is_bool(f, value);
                }
            }
            _ => {}
        }
        self.children(f, stmt_children(s));
    }

    fn children(&mut self, f: usize, children: Vec<Child<'_>>) {
        for c in children {
            match c {
                Child::Stmt(s) => self.stmt(f, s),
                Child::Expr(e) => self.expr(f, e),
            }
        }
    }

    fn expr(&mut self, f: usize, e: &Expr) {
        match e {
            Expr::Call { callee, args } if callee == LIST => {
                let known = self.literal(f, args);
                if known.is_some_and(|k| k.part == Some(Type::Bool)) {
                    args[1..].iter().for_each(|a| self.is_bool(f, a));
                }
            }
            Expr::Call { callee, args } => {
                if let Some((g, params)) = self.funcs.get(callee).cloned() {
                    for (a, p) in args.iter().zip(params) {
                        self.flow(f, a, (g, p));
                    }
                }
            }
            Expr::IfExpr { cond, .. } => self.is_bool(f, cond),
            Expr::UnOp {
                op: UnOp::Not,
                operand,
            } => self.is_bool(f, operand),
            Expr::BinOp { op, lhs, rhs } => match op {
                BinOp::And | BinOp::Or => {
                    self.is_bool(f, lhs);
                    self.is_bool(f, rhs);
                }
                BinOp::Eq | BinOp::NotEq => {
                    if let (Expr::Ident(a), Expr::Ident(b)) = (&**lhs, &**rhs) {
                        self.join((f, a.clone()), (f, b.clone()));
                    }
                }
                _ => {}
            },
            _ => {}
        }
        self.children(f, expr_children(e));
    }

    /// The type of the name, which is an `i32`.
    fn of(&mut self, func: &str, name: Name) -> Result<Type, FrontendError> {
        let what = match name.1.as_str() {
            "" => format!("the value that `{func}` returns"),
            n => format!("`{n}` of `{func}`"),
        };
        let n = self.node(name);
        let known = &self.known[n];
        match (known.kind, &known.part) {
            (Some(Kind::Bool), _) => Ok(Type::Bool),
            (Some(Kind::Str), _) => Ok(Type::Str),
            (Some(Kind::List), Some(elem)) => Ok(Type::List(Box::new(elem.clone()))),
            (Some(Kind::Dict), Some(key)) => {
                Ok(Type::Dict(Box::new(key.clone()), Box::new(Type::I64)))
            }
            (Some(_), _) => Err(FrontendError::Lower(format!(
                "{what} is a list or a dict in linear memory, and no instruction shows the type \
                 of its elements — it is outside the lift subset, and the lift does not guess"
            ))),
            (None, _) if known.counted => Err(FrontendError::Lower(format!(
                "{what} has a length, and no instruction shows if it is a list or a dict, or \
                 its elements — it is outside the lift subset, and the lift does not guess"
            ))),
            _ => Err(FrontendError::Lower(format!(
                "{what} is an `i32` that nothing in the module shows to be a bool, a C \
                 `unsigned int` or an address — it is outside the lift subset, and the lift \
                 does not guess (PMAT-1392)"
            ))),
        }
    }
}

/// A comparison, or a logical operator.
fn is_test(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq
            | BinOp::NotEq
            | BinOp::Lt
            | BinOp::LtEq
            | BinOp::Gt
            | BinOp::GtEq
            | BinOp::And
            | BinOp::Or
    )
}

/// Give each `i32` of the functions its type, and each list literal its form.
pub(crate) fn resolve(funcs: &mut [Function], memories: &[Memory]) -> Result<(), FrontendError> {
    let mut types = Types {
        literals: memories.iter().map(|m| m.literals.clone()).collect(),
        ..Types::default()
    };
    for (f, func) in funcs.iter().enumerate() {
        let params = func.params.iter().map(|p| p.name.clone()).collect();
        types.funcs.insert(func.name.clone(), (f, params));
    }
    for (f, memory) in memories.iter().enumerate() {
        for (e, known) in &memory.shown {
            types.is(f, e, known);
        }
    }
    // What is known of a list flows to its elements, and back: go on until no
    // more is learned. Each turn learns of one name at least, so it ends.
    loop {
        let before = (types.known.clone(), types.parent.clone());
        for (f, func) in funcs.iter().enumerate() {
            func.body.stmts.iter().for_each(|s| types.stmt(f, s));
            types.expr(f, &func.body.trailing_return);
            types.flow(f, &func.body.trailing_return, (f, String::new()));
        }
        if before == (types.known.clone(), types.parent.clone()) {
            break;
        }
    }
    if let Some(name) = types.clash {
        return Err(FrontendError::Lower(format!(
            "the `i32` `{name}` is used as two types that do not agree"
        )));
    }
    for (f, memory) in memories.iter().enumerate() {
        if !memory.compared.iter().all(|e| types.is_no_address(f, e)) {
            return Err(FrontendError::Lower(
                "`i32.eq` or `i32.ne` compares two addresses, which shows if they are one object \
                 — it is outside the lift subset"
                    .into(),
            ));
        }
    }
    for (f, func) in funcs.iter_mut().enumerate() {
        let name = func.name.clone();
        for p in &mut func.params {
            if p.ty == Type::Bool {
                p.ty = types.of(&name, (f, p.name.clone()))?;
            }
        }
        if func.return_type == Type::Bool {
            func.return_type = types.of(&name, (f, String::new()))?;
        }
        let mut lets = Vec::new();
        func.body
            .stmts
            .iter_mut()
            .for_each(|s| settle_stmt(s, &mut lets));
        settle(&mut func.body.trailing_return, &mut lets);
        for (local, ty) in lets {
            *ty = types.of(&name, (f, local))?;
        }
    }
    Ok(())
}

/// A mark that no store took: part of a store without the other part.
pub(crate) fn mark_left(func: &Function) -> Option<String> {
    fn of(c: Child<'_>) -> Option<String> {
        match c {
            Child::Expr(Expr::Call { callee, .. }) if callee.contains(' ') => Some(callee.clone()),
            Child::Expr(e) => expr_children(e).into_iter().find_map(of),
            Child::Stmt(s) => stmt_children(s).into_iter().find_map(of),
        }
    }
    let stmts = func.body.stmts.iter().map(Child::Stmt);
    stmts
        .chain([Child::Expr(&func.body.trailing_return)])
        .find_map(of)
}

/// Collect the types of the `i32` locals, and turn each mark into its list.
fn settle_stmt<'a>(s: &'a mut Stmt, lets: &mut Vec<(String, &'a mut Type)>) {
    if let Stmt::Let {
        name, ty, value, ..
    } = s
    {
        if *ty == Type::Bool {
            lets.push((name.clone(), ty));
        }
        settle(value, lets);
        return;
    }
    for c in stmt_children_mut(s) {
        match c {
            ChildMut::Stmt(s) => settle_stmt(s, lets),
            ChildMut::Expr(e) => settle(e, lets),
        }
    }
}

fn settle<'a>(e: &'a mut Expr, lets: &mut Vec<(String, &'a mut Type)>) {
    if let Expr::Call { callee, args } = e {
        if callee == LIST {
            args.remove(0);
            *e = Expr::ListLit(std::mem::take(args));
        } else if callee == DICT {
            let mut parts = args.drain(1..);
            let mut pairs = Vec::new();
            while let (Some(key), Some(value)) = (parts.next(), parts.next()) {
                pairs.push((key, value));
            }
            drop(parts);
            *e = Expr::DictLit(pairs);
        }
    }
    for c in expr_children_mut(e) {
        match c {
            ChildMut::Stmt(s) => settle_stmt(s, lets),
            ChildMut::Expr(e) => settle(e, lets),
        }
    }
}
