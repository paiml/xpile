//! Straight-line number functions of the typed form, as the Ruchy 5 tree.
//! Anything else is refused by name, and then nothing is returned.

use crate::tree::{Expr as R, Function, Op, Stmt as S, Ty};
use std::collections::HashMap;
use std::fmt::Debug;
use xpile_meta_hir::{BinOp, Expr, FloatOp, Item, Module, SourceLang, Stmt, Type, UnOp};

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

fn binary(op: BinOp, (left, t): (R, Ty), (right, u): (R, Ty)) -> Typed {
    use BinOp::*;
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
    if !fits || u != t {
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

fn float(op: &FloatOp, (left, t): (R, Ty), (right, u): (R, Ty)) -> Typed {
    let to = match op {
        FloatOp::Add => Op::ADD,
        FloatOp::Sub => Op::SUB,
        FloatOp::Mul => Op::MUL,
        _ => return no(op),
    };
    if t != Ty::F64 || u != Ty::F64 {
        return Err(format!("float `{op:?}` on {} and {}", t.0, u.0));
    }
    Ok((R::Binary(to, left.into(), right.into()), Ty::F64))
}

fn unary(op: UnOp, (x, t): (R, Ty)) -> Typed {
    match op {
        UnOp::Neg if t != Ty::BOOL => Ok((R::Neg(x.into()), t)),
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
        Expr::FloatBinOp { op, lhs, rhs } => float(op, inner(lhs)?, inner(rhs)?),
        Expr::UnOp { op, operand } => unary(*op, inner(operand)?),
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
    if !start || !plain || n == "_" || TAKEN.split_whitespace().any(|t| t == n) {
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

fn typed(names: &HashMap<String, Ty>, e: &Expr, want: Ty) -> Result<R, String> {
    let (value, got) = lower_expr(names, e)?;
    if got != want {
        return Err(format!("{} where {} is needed", got.0, want.0));
    }
    Ok(value)
}

/// `again` holds the names the body assigns to: they must be `mut`.
fn stmt(names: &mut HashMap<String, Ty>, again: &[&String], s: &Stmt) -> Result<S, String> {
    match s {
        Stmt::Let {
            name: n,
            ty: t,
            value,
            ..
        } => {
            let t = ty(t)?;
            let value = typed(names, value, t)?;
            names.insert(name(n)?, t);
            Ok(S::Let(again.contains(&n), n.clone(), t, value))
        }
        Stmt::Assign { name: n, value } => match names.get(n) {
            Some(t) => Ok(S::Assign(n.clone(), typed(names, value, *t)?)),
            None => Err(format!("`{n}` is assigned before it is bound")),
        },
        _ => no(s),
    }
}

fn function(f: &xpile_meta_hir::Function) -> Result<Function, String> {
    let assigned = f.body.stmts.iter().filter_map(|s| match s {
        Stmt::Assign { name, .. } => Some(name),
        _ => None,
    });
    let again: Vec<&String> = assigned.collect();
    let (mut names, mut params, mut body) = (HashMap::new(), Vec::new(), Vec::new());
    for p in &f.params {
        let (n, t) = (name(&p.name)?, ty(&p.ty)?);
        if names.insert(n.clone(), t).is_some() {
            return Err(format!("the parameter `{n}` is repeated"));
        }
        // A parameter of Ruchy 5 cannot change; a `let mut` of its name can.
        if again.contains(&&p.name) {
            body.push(S::Let(true, n.clone(), t, R::Name(n.clone())));
        }
        params.push((n, t));
    }
    let ret = ty(&f.return_type)?;
    for s in &f.body.stmts {
        body.push(stmt(&mut names, &again, s)?);
    }
    // The reader rounds an int literal returned as a float, so a large one cannot be trusted.
    if matches!(f.body.trailing_return, Expr::LitFloat(v) if v.abs() >= 9_007_199_254_740_992.0) {
        return Err("a returned float literal of 2^53 or more has no Ruchy 5 form".into());
    }
    let last = typed(&names, &f.body.trailing_return, ret)?;
    body.push(S::Value(last));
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
    let mut seen = std::collections::HashSet::new();
    let items = module.items.iter().map(|item| match item {
        Item::Function(f) if seen.insert(&f.name) => {
            function(f).map_err(|why| format!("ruchy5: function `{}`: {why}", f.name))
        }
        Item::Function(f) => Err(format!("ruchy5: function `{}` is declared twice", f.name)),
        other => no(other).map_err(|why| format!("ruchy5: {why}")),
    });
    items.collect()
}
