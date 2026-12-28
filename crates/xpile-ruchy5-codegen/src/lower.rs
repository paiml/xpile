//! Number functions of the typed form, as the Ruchy 5 tree.
//! Anything else is refused by name, and then nothing is returned.

use crate::helpers::is_helper;
use crate::loops::only_in_loops;
use crate::tree::{Expr as R, Function, Op, Stmt as S, Ty};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use xpile_meta_hir::{BinOp, Expr, FloatOp, Item, Module, NumBuiltinOp, SourceLang, Stmt};
use xpile_meta_hir::{Type, UnOp};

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
    Ok((n.clone(), element))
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
fn walk(names: &HashMap<String, Ty>, e: &Expr, depth: u8) -> Typed {
    if depth >= 64 {
        return Err("an expression nested more than 64 deep".into());
    }
    let inner = |x: &Expr| walk(names, x, depth + 1);
    match e {
        Expr::LitInt(v) => Ok((R::Int(*v), Ty::INT)),
        Expr::LitFloat(v) => Ok((R::F64(*v), Ty::F64)),
        Expr::LitBool(v) => Ok((R::Bool(*v), Ty::BOOL)),
        Expr::Ident(n) => match names.get(n) {
            Some(t) => Ok((R::Name(n.clone()), *t)),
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
        Expr::Len(xs) => Ok((R::Len(list(names, xs)?.0), Ty::NAT)),
        Expr::Index {
            collection,
            index: i,
        } => index(names, collection, inner(i)?),
        _ => no(e),
    }
}

/// `e` and its type, or why it has no Ruchy 5 form. `names` holds the names in
/// sight with their types; they are written as given.
pub fn lower_expr(names: &HashMap<String, Ty>, e: &Expr) -> Result<(R, Ty), String> {
    walk(names, e, 0)
}

// ruchy 5.21.0: its keywords, `main` and its built-in names without a dot.
const TAKEN: &str = "\
def total tool type let mut if then else match fun for in while do requires ensures \
true false secret declassify main \
sum map fold zeros fill fin nat int_to_f64 f64_to_f32 f32_to_f64 nat_to_f64 nat_to_f32 \
sum_f32 sqrt_f64 sqrt_f32 is_finite_f64 is_finite_f32 exp_f64 ln_f64 sin_f64 cos_f64 \
tanh_f64 abs_f64 floor_f64 ceil_f64 trunc_f64 nearest_f64 atan2_f64 atan_f64 asin_f64 \
acos_f64 sinh_f64 cosh_f64 log2_f64 log10_f64 tan_f64 hypot_f64 expm1_f64 ln1p_f64 \
sigmoid_f64 softplus_f64 clamp_f64 lerp_f64 smoothstep_f64 abs_f32 ceil_f32 floor_f32 \
trunc_f32 nearest_f32 min_f32 max_f32 copysign_f32 clamp_f32 lerp_f32 smoothstep_f32 \
hypot_f32 exp2_f64 cbrt_f64 erf_f64 gelu_f64 silu_f64 sign_f64 relu_f64 relu_f32 pow_f64 \
min_f64 max_f64 copysign_f64 cholesky cholesky_solve cholesky_f32 cholesky_solve_f32 \
lu_solve lu_l lu_u lu_p syrk syr2k trmm symm qr_r qr_q qr_solve trsm fft ifft rfft irfft \
fft2 fft3 ifft3 fft_batched dft philox threefry threefry_f64 tensor reshape einsum matmul \
batch_matmul outer trace csr sparse_identity sparse_dense spmm spgemm masked \
observed_counts filter_columns column_means sparse_column_means knn_graph read_file \
secret_file secret_env write_file print tool \
fma_f32 wrapping_add wrapping_sub wrapping_mul \
";

fn name(n: &str) -> Result<String, String> {
    let start = n.starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
    let plain = n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !start || !plain || n == "_" || TAKEN.split_whitespace().any(|t| t == n) || is_helper(n) {
        return Err(format!("the name `{n}` cannot be used"));
    }
    Ok(n.to_string())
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

fn typed(names: &HashMap<String, Ty>, e: &Expr, want: Ty) -> Result<R, String> {
    let (value, got) = lower_expr(names, e)?;
    if got == Ty::NAT && want == Ty::INT {
        return Err("a length as a number: Ruchy 5 has no conversion from `Nat`".into());
    }
    if got != want {
        return Err(format!("{} where {} is needed", got.0, want.0));
    }
    Ok(value)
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
    /// How many names were made up.
    pub made: Cell<usize>,
    /// The value after the last statement, and the type of the function.
    last: &'a Expr,
    ret: Ty,
}

pub(crate) type Names = HashMap<String, Ty>;

impl<'a> Body<'a> {
    fn result(&self, names: &Names, value: &Expr) -> Result<S, String> {
        // The reader rounds an int literal returned as a float, so a large one
        // cannot be trusted.
        if matches!(value, Expr::LitFloat(v) if v.abs() >= 9_007_199_254_740_992.0) {
            return Err("a returned float literal of 2^53 or more has no Ruchy 5 form".into());
        }
        Ok(S::Value(typed(names, value, self.ret)?))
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
                    let cond = typed(&names, cond, Ty::BOOL)?;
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
                let value = typed(names, value, t)?;
                // It would hide the outer one, and only up to the end of the block.
                if names.insert(name(n)?, t).is_some() && depth > 0 {
                    return Err(format!("`{n}` is bound again in a block"));
                }
                out.push(S::Let(self.again.contains(n.as_str()), n.clone(), t, value));
            }
            Stmt::Assign { name: n, value } => match names.get(n) {
                Some(t) if t.element().is_some() => {
                    return Err(format!("the list `{n}` is assigned"));
                }
                Some(t) => out.push(S::Assign(n.clone(), typed(names, value, *t)?)),
                // The reader leaves out the `let` of a name that is new in this
                // block and in another one. Code after the block cannot read it.
                None if depth > 0 => {
                    let (value, t) = lower_expr(names, value)?;
                    names.insert(name(n)?, t);
                    out.push(S::Let(true, n.clone(), t, value));
                }
                None => return Err(format!("`{n}` is assigned before it is bound")),
            },
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let cond = typed(names, cond, Ty::BOOL)?;
                let then = self.block(names, then_body, depth)?;
                out.push(S::If(cond, then, self.block(names, else_body, depth)?));
            }
            Stmt::While { cond, body } => {
                let cond = typed(names, cond, Ty::BOOL)?;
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
                let range = (lower_expr(names, start)?, lower_expr(names, stop)?);
                name(var)?;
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
                let var = name(var)?;
                self.each(names, &var, (&xs, element), body, depth, out)?;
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

fn function(f: &xpile_meta_hir::Function) -> Result<Function, String> {
    let mut again = HashSet::new();
    assigned(&f.body.stmts, &mut again);
    let (mut names, mut params, mut body) = (HashMap::new(), Vec::new(), Vec::new());
    for p in &f.params {
        let (n, t) = (name(&p.name)?, param_ty(&p.ty)?);
        if names.insert(n.clone(), t).is_some() {
            return Err(format!("the parameter `{n}` is repeated"));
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

/// The functions of a Python module, or why it has no Ruchy 5 form. Under `-> float`,
/// `return 3` is written `3.0`: the value CPython returns, but as a float, not an int.
pub fn lower_module(module: &Module) -> Result<Vec<Function>, String> {
    // C integers wrap at 32 bits, which Ruchy 5 integers do not.
    if module.source_lang != SourceLang::Python || !module.ffi_boundaries.is_empty() {
        return Err("ruchy5: only a Python module without foreign calls".into());
    }
    let mut seen = HashSet::new();
    let items = module.items.iter().map(|item| match item {
        Item::Function(f) if seen.insert(&f.name) => {
            function(f).map_err(|why| format!("ruchy5: function `{}`: {why}", f.name))
        }
        Item::Function(f) => Err(format!("ruchy5: function `{}` is declared twice", f.name)),
        other => no(other).map_err(|why| format!("ruchy5: {why}")),
    });
    items.collect()
}
