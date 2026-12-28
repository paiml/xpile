//! `for i in range(...)` as the counted loop of Ruchy 5.

use crate::lower::{assigned, count, Body, Names};
use crate::tree::{Expr as R, Op, Stmt as S, Ty};
use std::collections::HashSet;
use xpile_meta_hir::{collect_block_idents, Block, Expr, Stmt};

/// The names of loops that nothing outside of these loops uses. The reader binds
/// such a name before the loop, for Python code that reads it afterwards.
pub(crate) fn only_in_loops(body: &Block) -> HashSet<String> {
    let mut all = HashSet::new();
    variables(&body.stmts, &mut all);
    all.retain(|var| {
        let rest = Block {
            stmts: without_loops(&body.stmts, var),
            trailing_return: body.trailing_return.clone(),
        };
        let mut used = HashSet::new();
        collect_block_idents(&rest, &mut used);
        !used.contains(var)
    });
    all
}

fn variables(stmts: &[Stmt], out: &mut HashSet<String>) {
    for s in stmts {
        match s {
            Stmt::If {
                then_body,
                else_body,
                ..
            } => {
                variables(then_body, out);
                variables(else_body, out);
            }
            Stmt::While { body, .. } | Stmt::ForEach { body, .. } => variables(body, out),
            Stmt::ForRange { var, body, .. } => {
                out.insert(var.clone());
                variables(body, out);
            }
            _ => {}
        }
    }
}

/// `stmts` without the loops over `var` and without its `let`s of a literal.
fn without_loops(stmts: &[Stmt], var: &str) -> Vec<Stmt> {
    let kept = stmts.iter().filter(|s| match s {
        Stmt::ForRange { var: v, .. } => v != var,
        Stmt::Let { name, value, .. } => name != var || !matches!(value, Expr::LitInt(_)),
        _ => true,
    });
    let each = kept.cloned().map(|mut s| {
        match &mut s {
            Stmt::If {
                then_body,
                else_body,
                ..
            } => {
                *then_body = without_loops(then_body, var);
                *else_body = without_loops(else_body, var);
            }
            Stmt::While { body, .. } | Stmt::ForRange { body, .. } | Stmt::ForEach { body, .. } => {
                *body = without_loops(body, var);
            }
            _ => {}
        }
        s
    });
    each.collect()
}

impl<'a> Body<'a> {
    /// The reader refuses a name that starts with `__`, so this one is free.
    fn new_name(&self) -> String {
        let n = self.made.get();
        self.made.set(n + 1);
        format!("__for{n}")
    }

    /// `for var in low..high` when the body leaves `var` alone and no code after
    /// the loop can read it. If not, a made-up name counts and `var` gets its
    /// value in each pass, as Python does it. Ruchy 5 too reads the bounds once.
    #[allow(clippy::too_many_arguments)]
    pub fn counted(
        &self,
        names: &Names,
        var: &str,
        ((low, from), (high, to)): ((R, Ty), (R, Ty)),
        step: i64,
        body: &'a [Stmt],
        depth: u8,
        out: &mut Vec<S>,
    ) -> Result<(), String> {
        if step.abs() != 1 {
            // Its counter could pass 2^63 where Python just ends the loop.
            return Err(format!("a `range` with the step {step}"));
        }
        let mut changed = HashSet::new();
        assigned(body, &mut changed);
        let known = names.get(var);
        // Up to a length the variable is a `Nat`, which can be an index.
        if from == Ty::NAT || to == Ty::NAT {
            let kept = known.is_none() && !changed.contains(var);
            if !kept || step != 1 || !count(&low, from) || !count(&high, to) {
                return Err("a length in a `range` that is not counted up from 0 or more".into());
            }
            let mut inner = names.clone();
            inner.insert(var.to_string(), Ty::NAT);
            let block = self.block(&inner, body, depth)?;
            out.push(S::For(var.to_string(), low, high, block));
            return Ok(());
        }
        if from != Ty::INT || to != Ty::INT {
            return Err(format!("a `range` of {} and {}", from.0, to.0));
        }
        if known.is_some_and(|t| *t != Ty::INT) {
            return Err(format!("`{var}` is no int before its loop"));
        }
        let mut inner = names.clone();
        inner.insert(var.to_string(), Ty::INT);
        let block = self.block(&inner, body, depth)?;
        if step == 1 && known.is_none() && !changed.contains(var) {
            out.push(S::For(var.to_string(), low, high, block));
            return Ok(());
        }
        let counter = self.new_name();
        let count = || Box::new(R::Name(counter.clone()));
        let mut each = vec![match known {
            Some(_) => S::Assign(var.to_string(), *count()),
            None => S::Let(changed.contains(var), var.to_string(), Ty::INT, *count()),
        }];
        each.extend(block);
        if step == 1 {
            out.push(S::For(counter, low, high, each));
            return Ok(());
        }
        let stop = self.new_name();
        let next = R::Binary(Op::SUB, count(), R::Int(1).into());
        each.push(S::Assign(counter.clone(), next));
        let test = R::Binary(Op::GT, count(), R::Name(stop.clone()).into());
        out.push(S::Let(true, counter, Ty::INT, low));
        out.push(S::Let(false, stop, Ty::INT, high));
        out.push(S::While(test, each));
        Ok(())
    }

    /// `for var in xs`: over the places of the list.
    pub fn each(
        &self,
        names: &Names,
        var: &str,
        (xs, element): (&str, Ty),
        body: &'a [Stmt],
        depth: u8,
        out: &mut Vec<S>,
    ) -> Result<(), String> {
        if names.contains_key(var) {
            return Err(format!("`{var}` is bound before its loop"));
        }
        let mut changed = HashSet::new();
        assigned(body, &mut changed);
        let mut inner = names.clone();
        inner.insert(var.to_string(), element);
        let place = self.new_name();
        let value = R::Index(xs.to_string(), R::Name(place.clone()).into());
        let mutable = changed.contains(var);
        let mut looped = vec![S::Let(mutable, var.to_string(), element, value)];
        looped.extend(self.block(&inner, body, depth)?);
        out.push(S::For(place, R::Int(0), R::Len(xs.to_string()), looped));
        Ok(())
    }
}
