//! Number functions of the typed form, as the Ruchy 5 tree.
//! Anything else is refused by name, and then nothing is returned.

use crate::loops::only_in_loops;
use crate::names::name;
use crate::tree::{Expr as R, Function, Op, Stmt as S, Ty};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use xpile_meta_hir::{collect_block_idents, Type, UnOp};
use xpile_meta_hir::{BinOp, Expr, FloatOp, Item, Module, NumBuiltinOp, SourceLang, Stmt};

/// The functions of the module: the parameters and the result.
pub(crate) type Functions = HashMap<String, (Vec<Ty>, Ty)>;

type Typed = Result<(R, Ty), String>;

/// The variant's own name, so a new variant is refused by name too.
fn no<T>(x: &impl Debug) -> Result<T, String> {
    let text = format!("{x:?}");
    let kind = text.split(|c: char| !c.is_alphanumeric()).next();
    Err(format!(
        "`{}` has no Ruchy 5 form",
        kind.unwrap_or_default()
    ))
}

fn help(name: &str, args: Vec<R>, t: Ty) -> Typed {
    Ok((R::Call(name.into(), args), t))
}

fn binary(op: BinOp, (left, t): (R, Ty), (right, u): (R, Ty)) -> Typed {
    use BinOp::*;
    let ints = t == Ty::INT && u == Ty::INT;
    match op {
        FloorDiv if ints => return help("py_floor_div", vec![left, right], t),
        Mod if ints => return help("py_mod", vec![left, right], t),
        _ => {}
    }
    let (to, fits, result) = match op {
        Add => (Op::ADD, t == Ty::INT, t),
        Sub => (Op::SUB, t == Ty::INT, t),
        Mul => (Op::MUL, t == Ty::INT, t),
        And => (Op::AND, t == Ty::BOOL, t),
        Or => (Op::OR, t == Ty::BOOL, t),
        Eq => (Op::EQ, true, Ty::BOOL),
        NotEq => (Op::NE, true, Ty::BOOL),
        Lt => (Op::LT, true, Ty::BOOL),
        LtEq => (Op::LE, true, Ty::BOOL),
        Gt => (Op::GT, true, Ty::BOOL),
        GtEq => (Op::GE, true, Ty::BOOL),
        _ => return no(&op),
    };
    let compared = matches!(op, Eq | NotEq | Lt | LtEq | Gt | GtEq);
    let counts = compared && (count(&left, t) && count(&right, u));
    if !counts && (!fits || u != t || t.element().is_some()) {
        return Err(format!("`{op:?}` on {} and {}", t.0, u.0));
    }
    // Python orders `False` before `True`; Ruchy 5 orders numbers only.
    let ordered = t == Ty::BOOL && matches!(op, Lt | LtEq | Gt | GtEq);
    let number = |b: R| match ordered {
        true => R::If(b.into(), R::Int(1).into(), R::Int(0).into()),
        false => b,
    };
    let (l, r) = (number(left), number(right));
    Ok((R::Binary(to, l.into(), r.into()), result))
}

/// Whether `x` can stand where a `Nat` is needed.
pub(crate) fn count(x: &R, t: Ty) -> bool {
    t == Ty::NAT || matches!(x, R::Int(0..))
}

/// The list `e` and the type of its values.
fn list(names: &Names, e: &Expr) -> Result<(String, Ty), String> {
    let Expr::Ident(n) = e else {
        return Err("a list that is not a plain name".into());
    };
    let element = names.get(n).and_then(|t| t.element());
    let element = element.ok_or_else(|| format!("`{n}` is not a list"))?;
    Ok((name(n)?, element))
}

/// `xs[i]`. A negative literal counts from the end, as in Python; both stop
/// outside of the list.
fn index(names: &Names, xs: &Expr, (at, t): (R, Ty)) -> Typed {
    let (xs, element) = list(names, xs)?;
    let from_end = match &at {
        R::Int(k) if *k < 0 => k.checked_neg(),
        R::Neg(k) => match **k {
            R::Int(k) if k > 0 => Some(k),
            _ => None,
        },
        _ => None,
    };
    let at = match from_end {
        Some(k) => R::Binary(Op::SUB, R::Len(xs.clone()).into(), R::Int(k).into()),
        None if count(&at, t) => at,
        None => return Err("a calculated index: Ruchy 5 has no conversion to `Nat`".into()),
    };
    Ok((R::Index(xs, at.into()), element))
}

/// An int literal that a float holds exactly.
fn exact(e: &Expr) -> Option<i64> {
    match e {
        Expr::LitInt(v) if v.unsigned_abs() <= 1 << 53 => Some(*v),
        Expr::UnOp {
            op: UnOp::Neg,
            operand,
        } => exact(operand).map(|v| -v),
        _ => None,
    }
}

/// `min` and `max` of two or more, and `abs`.
fn builtin(op: NumBuiltinOp, args: Vec<(R, Ty)>) -> Typed {
    let t = args.first().map_or(Ty::NAT, |a| a.1);
    if let Some((_, u)) = args.iter().find(|a| a.1 != t) {
        return Err(format!("`{op:?}` on {} and {}", t.0, u.0));
    }
    let name = match (op, t) {
        (NumBuiltinOp::Abs, Ty::INT) => "py_abs",
        (NumBuiltinOp::Abs, Ty::F64) => "abs_f64",
        (NumBuiltinOp::Min, Ty::INT) => "py_min",
        (NumBuiltinOp::Min, Ty::F64) => "py_min_f64",
        (NumBuiltinOp::Max, Ty::INT) => "py_max",
        (NumBuiltinOp::Max, Ty::F64) => "py_max_f64",
        (NumBuiltinOp::Abs | NumBuiltinOp::Min | NumBuiltinOp::Max, _) => {
            return Err(format!("`{op:?}` on {}", t.0));
        }
        _ => return no(&op),
    };
    let count = args.len();
    let mut args = args.into_iter().map(|a| a.0);
    match (op, count) {
        (NumBuiltinOp::Abs, 1) => help(name, args.collect(), t),
        (NumBuiltinOp::Min | NumBuiltinOp::Max, 2..) => {
            let first = args.next().ok_or("a call without a value")?;
            let all = args.fold(first, |a, b| R::Call(name.into(), vec![a, b]));
            Ok((all, t))
        }
        _ => Err(format!("`{op:?}` of {count} values")),
    }
}

fn float(op: &FloatOp, (left, t): (R, Ty), (right, u): (R, Ty)) -> Typed {
    if t != Ty::F64 || u != Ty::F64 {
        return Err(format!("float `{op:?}` on {} and {}", t.0, u.0));
    }
    let to = match op {
        FloatOp::Add => Op::ADD,
        FloatOp::Sub => Op::SUB,
        FloatOp::Mul => Op::MUL,
        FloatOp::Div => return help("py_div", vec![left, right], t),
        FloatOp::FloorDiv => return help("py_floor_div_f64", vec![left, right], t),
        FloatOp::Mod => return help("py_mod_f64", vec![left, right], t),
        _ => return no(op),
    };
    Ok((R::Binary(to, left.into(), right.into()), Ty::F64))
}

fn unary(op: UnOp, (x, t): (R, Ty)) -> Typed {
    match op {
        UnOp::Neg if t == Ty::INT || t == Ty::F64 => Ok((R::Neg(x.into()), t)),
        UnOp::Not if t == Ty::BOOL => Ok((R::Not(x.into()), t)),
        _ => Err(format!("`{op:?}` on {}", t.0)),
    }
}

/// `depth` keeps the text inside the nesting limit of Ruchy 5.
fn walk(functions: &Functions, names: &Names, e: &Expr, depth: u8) -> Typed {
    if depth >= 64 {
        return Err("an expression nested more than 64 deep".into());
    }
    let inner = |x: &Expr| walk(functions, names, x, depth + 1);
    match e {
        Expr::LitInt(v) => Ok((R::Int(*v), Ty::INT)),
        Expr::LitFloat(v) => Ok((R::F64(*v), Ty::F64)),
        Expr::LitBool(v) => Ok((R::Bool(*v), Ty::BOOL)),
        Expr::Ident(n) => match names.get(n) {
            Some(t) => Ok((R::Name(name(n)?), *t)),
            None => Err(format!("`{n}` is not a known name")),
        },
        Expr::BinOp { op, lhs, rhs } => binary(*op, inner(lhs)?, inner(rhs)?),
        Expr::FloatBinOp {
            op: FloatOp::TrueDiv,
            ..
        } => Err("`/` of two ints, which Python rounds once, has no Ruchy 5 form".into()),
        Expr::FloatBinOp { op, lhs, rhs } => {
            // Python makes a float of an int beside a float, rounded as `int_to_f64` does.
            let side = |x: &Expr| match x {
                Expr::NumCast {
                    value,
                    to_float: true,
                    from_str: false,
                    from_float: false,
                } => match (exact(value), inner(value)?) {
                    (Some(v), _) => Ok((R::F64(v as f64), Ty::F64)),
                    (None, (v, Ty::INT)) => help("int_to_f64", vec![v], Ty::F64),
                    (None, (_, t)) => Err(format!("{} as a float", t.0)),
                },
                _ => inner(x),
            };
            float(op, side(lhs)?, side(rhs)?)
        }
        // Elsewhere Python keeps the int: `-(x if p else 0)` can be `0`, not `-0.0`.
        Expr::NumCast { .. } => Err("an int where a float is needed".into()),
        Expr::NumBuiltin { op, args, .. } => {
            let args: Result<Vec<_>, _> = args.iter().map(inner).collect();
            builtin(*op, args?)
        }
        Expr::UnOp { op, operand } => unary(*op, inner(operand)?),
        Expr::IfExpr {
            cond,
            then_expr,
            else_expr,
        } => {
            let ((c, test), (a, t), (b, u)) = (inner(cond)?, inner(then_expr)?, inner(else_expr)?);
            if test != Ty::BOOL || t != u {
                return Err(format!("`if` on {}, {} and {}", test.0, t.0, u.0));
            }
            Ok((R::If(c.into(), a.into(), b.into()), t))
        }
        Expr::Clone(x) => inner(x),
        Expr::Call { callee, args } => {
            let known = functions
                .get(callee)
                .filter(|_| !names.contains_key(callee));
            let (params, ret) = known.ok_or_else(|| format!("this call of `{callee}`"))?;
            let args: Result<Vec<_>, _> = args.iter().map(inner).collect();
            let args = args?;
            if !args.iter().map(|a| a.1).eq(params.iter().copied()) {
                return Err(format!("`{callee}` with other types than its parameters"));
            }
            help(
                &name(callee)?,
                args.into_iter().map(|a| a.0).collect(),
                *ret,
            )
        }
        Expr::Len(xs) => Ok((R::Len(list(names, xs)?.0), Ty::NAT)),
        Expr::Index {
            collection,
            index: i,
        } => index(names, collection, inner(i)?),
        _ => no(e),
    }
}

/// `e` and its type, or why it has no Ruchy 5 form. `names` holds the names in
/// sight with their types, `functions` what can be called.
pub(crate) fn lower_expr(functions: &Functions, names: &Names, e: &Expr) -> Typed {
    walk(functions, names, e, 0)
}

fn ty(t: &Type) -> Result<Ty, String> {
    match t {
        Type::I64 => Ok(Ty::INT),
        Type::F64 => Ok(Ty::F64),
        Type::Bool => Ok(Ty::BOOL),
        _ => no(t),
    }
}

/// The type of a parameter. Only a parameter can be a list, and the reader refuses
/// what changes one, so nobody can see that Ruchy 5 does not share it.
fn param_ty(t: &Type) -> Result<Ty, String> {
    let Type::List(of) = t else {
        return ty(t);
    };
    let all = [Ty::INTS, Ty::F64S, Ty::BOOLS];
    let of = ty(of)?;
    let list = all.into_iter().find(|l| l.element() == Some(of));
    list.ok_or_else(|| format!("a list of {}", of.0))
}

/// Whether the code after `s` runs only when `s` does not.
fn stops(s: &Stmt) -> bool {
    match s {
        Stmt::Return(_) => true,
        Stmt::If {
            then_body,
            else_body,
            ..
        } => ends(then_body) && ends(else_body),
        _ => false,
    }
}

fn ends(stmts: &[Stmt]) -> bool {
    stmts.iter().any(stops)
}

/// Whether a `return` stands somewhere in `s`.
fn may_stop(s: &Stmt) -> bool {
    match s {
        Stmt::If {
            then_body,
            else_body,
            ..
        } => then_body.iter().chain(else_body).any(may_stop),
        _ => stops(s),
    }
}

/// The names that `stmts` assign to, those of counted loops included.
pub(crate) fn assigned<'a>(stmts: &'a [Stmt], again: &mut HashSet<&'a str>) {
    for s in stmts {
        match s {
            Stmt::Assign { name, .. } => {
                again.insert(name);
            }
            Stmt::If {
                then_body,
                else_body,
                ..
            } => {
                assigned(then_body, again);
                assigned(else_body, again);
            }
            Stmt::While { body, .. } | Stmt::ForEach { body, .. } => assigned(body, again),
            Stmt::ForRange { var, body, .. } => {
                again.insert(var);
                assigned(body, again);
            }
            _ => {}
        }
    }
}

pub(crate) struct Body<'a> {
    /// These must be `mut`.
    pub again: HashSet<&'a str>,
    /// See [`only_in_loops`].
    pub inside: HashSet<String>,
    pub functions: &'a Functions,
    /// How many names were made up.
    pub made: Cell<usize>,
    /// The value after the last statement, and the type of the function.
    last: &'a Expr,
    ret: Ty,
}

pub(crate) type Names = HashMap<String, Ty>;

impl<'a> Body<'a> {
    fn lower(&self, names: &Names, e: &Expr) -> Typed {
        lower_expr(self.functions, names, e)
    }

    fn typed(&self, names: &Names, e: &Expr, want: Ty) -> Result<R, String> {
        let (value, got) = self.lower(names, e)?;
        if got == Ty::NAT && want == Ty::INT {
            return Err("a length as a number: Ruchy 5 has no conversion from `Nat`".into());
        }
        if got != want {
            return Err(format!("{} where {} is needed", got.0, want.0));
        }
        Ok(value)
    }

    fn result(&self, names: &Names, value: &Expr) -> Result<S, String> {
        // The reader rounds an int literal returned as a float, so a large one
        // cannot be trusted.
        if matches!(value, Expr::LitFloat(v) if v.abs() >= 9_007_199_254_740_992.0) {
            return Err("a returned float literal of 2^53 or more has no Ruchy 5 form".into());
        }
        Ok(S::Value(self.typed(names, value, self.ret)?))
    }

    /// `stmts` to the end of the function. Ruchy 5 has no `return`, so the code
    /// after an `if` that returns becomes the other branch.
    fn to_the_end(
        &self,
        mut names: Names,
        stmts: &[&'a Stmt],
        depth: u8,
    ) -> Result<Vec<S>, String> {
        let mut out = Vec::new();
        for (k, s) in stmts.iter().enumerate() {
            match s {
                Stmt::Return(value) => {
                    out.push(self.result(&names, value)?);
                    return Ok(out);
                }
                Stmt::If {
                    cond,
                    then_body,
                    else_body,
                } if may_stop(s) => {
                    let rest = &stmts[k + 1..];
                    if !ends(then_body) && !ends(else_body) {
                        return Err("code after an `if` with a `return` in an inner `if`".into());
                    }
                    let with = |body: &'a [Stmt]| -> Vec<&'a Stmt> {
                        let rest = if ends(body) { &[] } else { rest };
                        body.iter().chain(rest.iter().copied()).collect()
                    };
                    let cond = self.typed(&names, cond, Ty::BOOL)?;
                    let inner = nested(depth)?;
                    let then = self.to_the_end(names.clone(), &with(then_body), inner)?;
                    let other = self.to_the_end(names, &with(else_body), inner)?;
                    out.push(S::If(cond, then, other));
                    return Ok(out);
                }
                _ => self.stmt(&mut names, s, depth, &mut out)?,
            }
        }
        out.push(self.result(&names, self.last)?);
        Ok(out)
    }

    /// `body` as a block of its own: the names that it binds end with it.
    pub fn block(&self, names: &Names, body: &'a [Stmt], depth: u8) -> Result<Vec<S>, String> {
        let (mut names, inner) = (names.clone(), nested(depth)?);
        let mut out = Vec::new();
        for s in body {
            self.stmt(&mut names, s, inner, &mut out)?;
        }
        Ok(out)
    }

    fn stmt(
        &self,
        names: &mut Names,
        s: &'a Stmt,
        depth: u8,
        out: &mut Vec<S>,
    ) -> Result<(), String> {
        match s {
            // Nothing reads this value: only loops use the name.
            Stmt::Let {
                name: n,
                value: Expr::LitInt(_),
                ..
            } if self.inside.contains(n) => {}
            Stmt::Let {
                name: n,
                ty: t,
                value,
                ..
            } => {
                let t = ty(t)?;
                let value = self.typed(names, value, t)?;
                // It would hide the outer one, and only up to the end of the block.
                if names.insert(n.clone(), t).is_some() && depth > 0 {
                    return Err(format!("`{n}` is bound again in a block"));
                }
                out.push(S::Let(self.again.contains(n.as_str()), name(n)?, t, value));
            }
            Stmt::Assign { name: n, value } => match names.get(n) {
                Some(t) if t.element().is_some() => {
                    return Err(format!("the list `{n}` is assigned"));
                }
                Some(t) => out.push(S::Assign(name(n)?, self.typed(names, value, *t)?)),
                // The reader leaves out the `let` of a name that is new in this
                // block and in another one. Code after the block cannot read it.
                None if depth > 0 => {
                    let (value, t) = self.lower(names, value)?;
                    names.insert(n.clone(), t);
                    out.push(S::Let(true, name(n)?, t, value));
                }
                None => return Err(format!("`{n}` is assigned before it is bound")),
            },
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let cond = self.typed(names, cond, Ty::BOOL)?;
                let then = self.block(names, then_body, depth)?;
                out.push(S::If(cond, then, self.block(names, else_body, depth)?));
            }
            Stmt::While { cond, body } => {
                let cond = self.typed(names, cond, Ty::BOOL)?;
                out.push(S::While(cond, self.block(names, body, depth)?));
            }
            Stmt::ForRange {
                var,
                start,
                stop,
                step,
                body,
                ..
            } => {
                let range = (self.lower(names, start)?, self.lower(names, stop)?);
                self.counted(names, var, range, *step, body, depth, out)?;
            }
            Stmt::ForEach {
                var,
                iter,
                elem_ty,
                body,
                over_keys: false,
                dict_guard: None,
                mutate_elems: false,
            } => {
                let (xs, element) = list(names, iter)?;
                if ty(elem_ty)? != element {
                    return no(elem_ty);
                }
                self.each(names, var, (&xs, element), body, depth, out)?;
            }
            _ => return no(s),
        }
        Ok(())
    }
}

fn nested(depth: u8) -> Result<u8, String> {
    let fits = depth < 48;
    fits.then_some(depth + 1)
        .ok_or_else(|| "blocks nested more than 48 deep".into())
}

fn function(f: &xpile_meta_hir::Function, functions: &Functions) -> Result<Function, String> {
    let mut again = HashSet::new();
    assigned(&f.body.stmts, &mut again);
    let (mut names, mut params, mut body) = (HashMap::new(), Vec::new(), Vec::new());
    for p in &f.params {
        let (n, t) = (name(&p.name)?, param_ty(&p.ty)?);
        if names.insert(p.name.clone(), t).is_some() {
            return Err(format!("the parameter `{}` is repeated", p.name));
        }
        // A parameter of Ruchy 5 cannot change; a `let mut` of its name can.
        if again.contains(p.name.as_str()) {
            body.push(S::Let(true, n.clone(), t, R::Name(n.clone())));
        }
        params.push((n, t));
    }
    let ret = ty(&f.return_type)?;
    let last = &f.body.trailing_return;
    let whole = Body {
        again,
        inside: only_in_loops(&f.body),
        functions,
        made: Cell::new(0),
        last,
        ret,
    };
    let stmts: Vec<&Stmt> = f.body.stmts.iter().collect();
    body.extend(whole.to_the_end(names, &stmts, 0)?);
    let cited = f.applicable_contracts().into_iter();
    Ok(Function {
        comments: cited.map(|id| format!("xpile-contract: {id}")).collect(),
        name: name(&f.name)?,
        params,
        ret,
        body,
    })
}

/// The first function that can come to call itself.
fn recursive<'a>(all: &[&'a xpile_meta_hir::Function]) -> Option<&'a str> {
    let calls = |f: &&'a xpile_meta_hir::Function| {
        let mut used = HashSet::new();
        collect_block_idents(&f.body, &mut used);
        (f.name.as_str(), used)
    };
    let calls: HashMap<&str, HashSet<String>> = all.iter().map(calls).collect();
    let again = |f: &str| {
        let (mut seen, mut next) = (HashSet::new(), vec![f]);
        while let Some(used) = next.pop().and_then(|n| calls.get(n)) {
            if used.contains(f) {
                return true;
            }
            let known = used.iter().map(String::as_str);
            next.extend(known.filter(|n| calls.contains_key(n) && seen.insert(*n)));
        }
        false
    };
    all.iter().map(|f| f.name.as_str()).find(|f| again(f))
}

/// The functions of a Python module, or why it has no Ruchy 5 form. Under `-> float`,
/// `return 3` is written `3.0`: the value CPython returns, but as a float, not an int.
pub fn lower_module(module: &Module) -> Result<Vec<Function>, String> {
    // C integers wrap at 32 bits, which Ruchy 5 integers do not.
    if module.source_lang != SourceLang::Python || !module.ffi_boundaries.is_empty() {
        return Err("ruchy5: only a Python module without foreign calls".into());
    }
    let mut all = Vec::new();
    let mut functions = Functions::new();
    let wrong = |f: &xpile_meta_hir::Function, why| format!("ruchy5: function `{}`: {why}", f.name);
    for item in &module.items {
        let Item::Function(f) = item else {
            return no(item).map_err(|why| format!("ruchy5: {why}"));
        };
        let head = || -> Result<_, String> {
            let params: Result<_, _> = f.params.iter().map(|p| param_ty(&p.ty)).collect();
            Ok((params?, ty(&f.return_type)?))
        };
        let head = head().map_err(|why| wrong(f, why))?;
        if functions.insert(f.name.clone(), head).is_some() {
            return Err(format!("ruchy5: function `{}` is declared twice", f.name));
        }
        all.push(f);
    }
    if let Some(f) = recursive(&all) {
        return Err(format!(
            "ruchy5: function `{f}`: recursion, which CPython stops at a depth of 1000"
        ));
    }
    let written = all
        .into_iter()
        .map(|f| function(f, &functions).map_err(|why| wrong(f, why)));
    written.collect()
}
