//! Writes straight-line number programs from a seed. A program is several
//! functions: one for each statement, which returns the value that statement
//! assigned, and one with all statements and a `return` of its own.
//!
//! Left out, because Python allows it and xpile refuses it: chained
//! comparisons, int mixed with float or bool in arithmetic or comparison,
//! an int variable where a float is needed, `and`/`or` on numbers, `&=` and
//! `|=`, `/ // % **`, calls, `x if c else y`, tuples, unary plus, `if`,
//! `while`, a name that starts with a capital letter.
//!
//! Accepted by xpile but not written here: `b = c = a`, no parameters.

use crate::expr::{eval, expr, text, Node, Scope};
use crate::values::{argument_sets, Rng, Ty, V};
use Ty::{Bool, Float, Int};

/// How a statement binds its variable.
#[derive(Clone, Copy, PartialEq)]
enum Bind {
    Annotated,
    Plain,
    Augmented(&'static str),
}

struct Program {
    names: Vec<&'static str>,
    types: Vec<Ty>,
    body: Vec<(usize, Bind, Node)>,
    ret: (Ty, Node),
}

const PARAMS: usize = 6;
#[rustfmt::skip]
const NAMES: [&str; 20] = [
    "a", "b", "x", "y", "p", "q", "_t", "v_1", "def_", "total_",
    "sum_", "k2", "tool1", "mut_", "n0", "z9", "lo", "hi", "u_", "w",
];
#[rustfmt::skip]
const FUNCTIONS: [&str; 10] =
    ["f", "g", "h2", "let_", "calc_x", "_go", "if_", "match_", "fin_", "r8"];

fn shuffled<T: Copy>(r: &mut Rng, all: &[T]) -> Vec<T> {
    let mut all = all.to_vec();
    for i in (1..all.len()).rev() {
        all.swap(i, r.below(i + 1));
    }
    all
}

/// Two parameters of each type in any order, up to three locals, and 3 to 7
/// statements that bind a new name or assign to a bound one.
fn fresh(r: &mut Rng) -> Program {
    let mut types = shuffled(r, &[Int, Int, Float, Float, Bool, Bool]);
    types.extend((0..3).map(|_| r.pick(&[Int, Float, Bool])));
    let mut s = Scope {
        types,
        seen: (0..PARAMS).collect(),
    };
    let mut body = Vec::new();
    for _ in 0..3 + r.below(5) {
        let new = s.seen.len() < s.types.len() && r.below(2) == 0;
        let slot = if new { s.seen.len() } else { r.pick(&s.seen) };
        let ty = s.types[slot];
        let bind = match r.below(4) {
            0 => Bind::Plain,
            1 if !new && ty != Bool => Bind::Augmented(r.pick(&["+", "-", "*"])),
            _ if new => Bind::Annotated,
            _ => Bind::Plain,
        };
        body.push((slot, bind, expr(r, &s, ty, 3)));
        if new {
            s.seen.push(slot);
        }
    }
    let ty = r.pick(&[Int, Float, Bool]);
    let ret = match ty {
        // Python returns the int; under `-> float` it is written as a float.
        Float if r.below(10) == 0 => Node::Lit(V::I(r.below(2001) as i64 - 1000)),
        _ => expr(r, &s, ty, 3),
    };
    Program {
        names: shuffled(r, &NAMES),
        types: s.types,
        body,
        ret: (ty, ret),
    }
}

/// Whether every int of every step stays inside `i64` for these arguments,
/// so that an overflow which Ruchy 5 reports is a difference, not bad luck.
fn fits(p: &Program, args: &[V]) -> bool {
    let int = |v: &V| if let V::I(v) = v { *v } else { 0 };
    let mut env: Vec<i64> = args.iter().map(int).collect();
    env.resize(p.types.len(), 0);
    for (slot, bind, value) in &p.body {
        let whole = match bind {
            Bind::Augmented(op) => Node::Op(op, vec![Node::Var(*slot), value.clone()]),
            _ => value.clone(),
        };
        let Some(v) = eval(&p.types, &env, &whole) else {
            return false;
        };
        env[*slot] = v.unwrap_or(0);
    }
    eval(&p.types, &env, &p.ret.1).is_some()
}

/// The first `n` statements and the `return` line, as the function `name`.
fn function(p: &Program, name: &str, n: usize, ret: (Ty, String)) -> String {
    let params = (0..PARAMS).map(|i| format!("{}: {}", p.names[i], p.types[i].python()));
    let params: Vec<String> = params.collect();
    let mut out = format!("def {name}({}) -> {}:\n", params.join(", "), ret.0.python());
    for (slot, bind, value) in &p.body[..n] {
        let left = p.names[*slot];
        let how = match bind {
            Bind::Annotated => format!(": {} =", p.types[*slot].python()),
            Bind::Plain => " =".into(),
            Bind::Augmented(op) => format!(" {op}="),
        };
        out += &format!("    {left}{how} {}\n", text(&p.names, value));
    }
    out + &format!("    return {}\n", ret.1)
}

/// A whole module: the functions, a `main` that prints what each returns for
/// each argument list, and the same `main` for Ruchy 5 in a comment.
fn module(r: &mut Rng, p: &Program, sets: &[Vec<V>]) -> String {
    let names = shuffled(r, &FUNCTIONS);
    let mut out = String::new();
    let mut types = Vec::new();
    for (n, name) in names.iter().enumerate().take(p.body.len() + 1) {
        let ret = match p.body.get(n) {
            Some((slot, ..)) => (p.types[*slot], p.names[*slot].to_string()),
            None => (p.ret.0, text(&p.names, &p.ret.1)),
        };
        types.push(ret.0);
        let statements = (n + 1).min(p.body.len());
        out += &function(p, name, statements, ret);
    }
    let list = |args: &[V], ruchy: bool| args.iter().map(|a| a.text(ruchy)).collect::<Vec<_>>();
    let python = sets
        .iter()
        .map(|a| format!("({})", list(a, false).join(", ")));
    let python: Vec<String> = python.collect();
    out += &format!("def main():\n    for s in [{}]:\n", python.join(", "));
    for name in &names[..types.len()] {
        out += &format!("        print({name}(*s))\n");
    }
    let (mut wanted, mut calls) = (Vec::new(), Vec::new());
    for args in sets {
        let args = list(args, true).join(" ");
        for (name, ty) in names.iter().zip(&types) {
            wanted.push(ty.ruchy());
            calls.push(format!("{name} {args}"));
        }
    }
    let (wanted, calls) = (wanted.join(", "), calls.join(", "));
    out + &format!("# ruchy5: def main : ({wanted}) := ({calls})\n")
}

/// The next program, with the argument lists that keep its ints inside `i64`;
/// one with fewer than 8 such lists is thrown away.
pub fn next(r: &mut Rng) -> String {
    loop {
        let program = fresh(r);
        let mut sets = argument_sets(r, &program.types[..PARAMS]);
        sets.retain(|args| fits(&program, args));
        if sets.len() >= 8 {
            return module(r, &program, &sets);
        }
    }
}
