//! Expressions of the self-check, drawn from a seed.

use crate::values::{value, Rng, Ty, V};
use Ty::{Bool, Float, Int};

#[derive(Clone)]
pub enum Node {
    Lit(V),
    Var(usize),
    Op(&'static str, Vec<Node>),
}

/// The types of the variables, and those that are bound so far.
pub struct Scope {
    pub types: Vec<Ty>,
    pub seen: Vec<usize>,
}

pub fn expr(r: &mut Rng, s: &Scope, ty: Ty, depth: u32) -> Node {
    if depth == 0 || r.below(3) == 0 {
        let names = s.seen.iter().filter(|i| s.types[**i] == ty);
        let names: Vec<usize> = names.copied().collect();
        if r.below(4) > 0 && !names.is_empty() {
            return Node::Var(r.pick(&names));
        }
        // There is no literal for NaN.
        return Node::Lit(match value(r, ty) {
            V::F(v) if v.is_nan() => V::F(1e300),
            v => v,
        });
    }
    let any = r.pick(&[Int, Float, Bool]);
    let (op, of) = match (ty, r.below(5)) {
        (Bool, 0) => (r.pick(&["and", "or"]), vec![Bool; 2 + r.below(2)]),
        // Of an int or a float this asks whether it is zero.
        (Bool, 1) => ("not", vec![any]),
        (Bool, _) => (r.pick(&["==", "!=", "<", "<=", ">", ">="]), vec![any; 2]),
        (_, 0) => ("-", vec![ty]),
        _ => (r.pick(&["+", "-", "*"]), vec![ty; 2]),
    };
    let kids = of.into_iter().map(|t| expr(r, s, t, depth - 1));
    let mut kids: Vec<Node> = kids.collect();
    // The same thing on both sides: `x - x`, `x == x`.
    if kids.len() == 2 && r.below(4) == 0 {
        kids[1] = kids[0].clone();
    }
    Node::Op(op, kids)
}

/// Every operation is in parentheses, so the tree is the one that is read.
pub fn text(names: &[&str], n: &Node) -> String {
    match n {
        Node::Lit(v) => v.text(false),
        Node::Var(i) => names[*i].into(),
        Node::Op(op, kids) => {
            let kids: Vec<String> = kids.iter().map(|k| text(names, k)).collect();
            match &kids[..] {
                [a] => format!("({op} {a})"),
                _ => format!("({})", kids.join(&format!(" {op} "))),
            }
        }
    }
}

/// The value of `n` if it is an int, with `None` around it when a step of it
/// leaves `i64`.
pub fn eval(types: &[Ty], env: &[i64], n: &Node) -> Option<Option<i64>> {
    let kids = match n {
        Node::Lit(V::I(v)) => return Some(Some(*v)),
        Node::Lit(_) => return Some(None),
        Node::Var(i) => return Some((types[*i] == Int).then(|| env[*i])),
        Node::Op(_, kids) => kids.iter().map(|k| eval(types, env, k)),
    };
    let kids: Vec<Option<i64>> = kids.collect::<Option<_>>()?;
    let Node::Op(op, _) = n else { unreachable!() };
    match (*op, &kids[..]) {
        ("-", [Some(a)]) => a.checked_neg().map(Some),
        ("+", [Some(a), Some(b)]) => a.checked_add(*b).map(Some),
        ("-", [Some(a), Some(b)]) => a.checked_sub(*b).map(Some),
        ("*", [Some(a), Some(b)]) => a.checked_mul(*b).map(Some),
        _ => Some(None),
    }
}
