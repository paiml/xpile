//! An allow list: the reader reads past or rewrites some code, and the meta-HIR does
//! not show it. Each function names what it refuses; only an arm for it allows a thing.

use rustpython_parser::ast::{self, CmpOp, Constant as C, Expr as E, Operator as O, Stmt as S};
use rustpython_parser::Parse;

/// All names with a meaning for the reader in the code that is allowed here.
const CALLS: [&str; 2] = ["bool", "round"];
const TYPES: [&str; 3] = ["bool", "float", "int"];
const OPERATORS: [O; 3] = [O::Add, O::Sub, O::Mult];

/// Refuses `x` by its kind. The text is only shown; nothing is decided by it.
fn no(x: &impl std::fmt::Debug) -> Option<String> {
    let kind = format!("{x:?}").replace(|c: char| !c.is_alphanumeric(), " ");
    Some(format!("`{}`", kind.split(' ').next().unwrap_or("code")))
}

/// The reader's own variables start with `__`; Python reads fullwidth letters as ASCII.
fn name(n: &str) -> Option<String> {
    let taken = !n.is_ascii() || n.starts_with("__") || CALLS.contains(&n) || TYPES.contains(&n);
    taken.then(|| format!("the name `{n}`, which the reader can take for another,"))
}

fn untyped(annotation: Option<&E>, what: &str) -> Option<String> {
    let typed = matches!(annotation, Some(E::Name(n)) if TYPES.contains(&n.id.as_str()));
    (!typed).then(|| format!("{what}, which is not typed int, float or bool,"))
}

fn expr(e: &E) -> Option<String> {
    use CmpOp::{Eq, Gt, GtE, Lt, LtE, NotEq};
    match e {
        E::Name(n) => name(&n.id),
        E::Constant(c) if matches!(c.value, C::Int(_) | C::Float(_) | C::Bool(_)) => None,
        E::Constant(c) => no(&c.value),
        E::UnaryOp(u) if u.op.is_u_sub() || u.op.is_not() => expr(&u.operand),
        E::BinOp(b) if !OPERATORS.contains(&b.op) => no(&b.op),
        E::BinOp(b) => expr(&b.left).or_else(|| expr(&b.right)),
        E::BoolOp(b) => b.values.iter().find_map(expr),
        E::Compare(c) if matches!(c.ops[..], [Eq | NotEq | Lt | LtE | Gt | GtE]) => {
            expr(&c.left).or_else(|| c.comparators.iter().find_map(expr))
        }
        E::Call(c) => match (&*c.func, &c.args[..], &c.keywords[..]) {
            (E::Name(f), [x], []) if CALLS.contains(&f.id.as_str()) => expr(x),
            (E::Name(f), ..) => Some(format!("this call of `{}`", f.id)),
            _ => no(e),
        },
        _ => no(e),
    }
}

/// A plain name, or a tuple of them; the reader refuses a tuple in a tuple.
fn target(e: &E) -> Option<String> {
    match e {
        E::Name(n) => name(&n.id),
        E::Tuple(t) => t.elts.iter().find_map(target),
        _ => no(e),
    }
}

fn stmt(s: &S) -> Option<String> {
    match s {
        S::Pass(_) => None,
        S::Assign(a) => {
            let wrong = a.targets.iter().find_map(target);
            wrong.or_else(|| match &*a.value {
                E::Tuple(t) => t.elts.iter().find_map(expr),
                value => expr(value),
            })
        }
        S::AnnAssign(a) => untyped(Some(&a.annotation), "a variable")
            .or_else(|| target(&a.target))
            .or_else(|| a.value.as_deref().map_or_else(|| no(s), expr)),
        S::AugAssign(a) if !OPERATORS.contains(&a.op) => no(&a.op),
        S::AugAssign(a) => target(&a.target).or_else(|| expr(&a.value)),
        S::Return(r) => r.value.as_deref().map_or_else(|| no(s), expr),
        _ => no(s),
    }
}

fn param(p: &ast::ArgWithDefault, f: &str) -> Option<String> {
    let what = format!("`{}` in function `{f}`", p.def.arg);
    let default = p.default.is_some();
    let default = default.then(|| format!("the default value of {what}"));
    default
        .or_else(|| name(&p.def.arg))
        .or_else(|| untyped(p.def.annotation.as_deref(), &what))
}

fn function(f: &ast::StmtFunctionDef) -> Option<String> {
    let (n, a) = (&f.name, &f.args);
    let marks = a.posonlyargs.len() + a.kwonlyargs.len() + f.decorator_list.len();
    let more = marks + f.type_params.len() > 0 || a.vararg.is_some() || a.kwarg.is_some();
    more.then(|| format!("a decorator, type parameter, `*` or `/` of function `{n}`"))
        .or_else(|| name(n))
        .or_else(|| a.args.iter().find_map(|p| param(p, n)))
        .or_else(|| untyped(f.returns.as_deref(), &format!("the result of `{n}`")))
        .or_else(|| f.body.iter().find_map(stmt))
}

fn import(i: &ast::StmtImportFrom) -> Option<String> {
    let dots = ".".repeat(i.level.map_or(0, |l| l.to_usize()));
    let from = dots + i.module.as_ref().map_or("", |m| m.as_str());
    let plain = |a: &ast::Alias| a.asname.is_none() && a.name.as_str() != "*";
    let refused = i.names.iter().find(|a| from != "__future__" || !plain(a));
    refused.map(|a| format!("this form of `from {from} import {}`", a.name))
}

/// The first thing in `source` that a writer of the meta-HIR could get wrong, by name.
pub fn not_carried(source: &str) -> Option<String> {
    // Python may take another encoding from one of its first two lines (PEP 263).
    let lines = source.replace("\r\n", "\n");
    let mut head = lines.split(['\n', '\r']).take(2);
    if head.any(|l| l.contains("coding:") || l.contains("coding=")) {
        return Some("an encoding line".into());
    }
    let Ok(suite) = ast::Suite::parse(source, "<source>") else {
        return Some("a source that does not parse".into());
    };
    suite.iter().find_map(|s| match s {
        S::FunctionDef(f) => function(f),
        S::Import(i) => Some(format!("`import {}`", i.names[0].name)),
        S::ImportFrom(i) => import(i),
        _ => no(s),
    })
}
