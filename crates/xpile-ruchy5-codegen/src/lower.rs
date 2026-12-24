//! Number expressions of the typed form, as the Ruchy 5 tree. Anything else
//! is refused by name.

use crate::tree::{Expr as R, Op, Ty};
use std::collections::HashMap;
use std::fmt::Debug;
use xpile_meta_hir::{BinOp, Expr, FloatOp, UnOp};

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
