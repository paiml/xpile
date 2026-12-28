//! An allow list: the reader reads past or rewrites some code, and the meta-HIR does
//! not show it. Each function names what it refuses; only an arm for it allows a thing.

use rustpython_parser::ast::{self, CmpOp, Constant as C, Expr as E, Operator as O, Stmt as S};
use rustpython_parser::Parse;
use std::collections::HashSet;

/// All names with a meaning for the reader in the code that is allowed here.
const CALLS: [&str; 6] = ["abs", "bool", "len", "max", "min", "round"];
const TYPES: [&str; 3] = ["bool", "float", "int"];
const OPERATORS: [O; 6] = [O::Add, O::Sub, O::Mult, O::Div, O::FloorDiv, O::Mod];

/// Refuses `x` by its kind. The text is only shown; nothing is decided by it.
fn no(x: &impl std::fmt::Debug) -> Option<String> {
    let kind = format!("{x:?}").replace(|c: char| !c.is_alphanumeric(), " ");
    Some(format!("`{}`", kind.split(' ').next().unwrap_or("code")))
}

/// The reader's own variables start with `__`; Python reads fullwidth letters as ASCII.
fn name(n: &str) -> Option<String> {
    let known = CALLS.contains(&n) || TYPES.contains(&n) || ["list", "range"].contains(&n);
    let taken = !n.is_ascii() || n.starts_with("__") || known;
    taken.then(|| format!("the name `{n}`, which the reader can take for another,"))
}

fn number(e: &E) -> bool {
    matches!(e, E::Name(n) if TYPES.contains(&n.id.as_str()))
}

fn untyped(annotation: Option<&E>, what: &str) -> Option<String> {
    let typed = annotation.is_some_and(number);
    (!typed).then(|| format!("{what}, which is not typed int, float or bool,"))
}

/// The names that have a value on every way to a line. Python stops at another
/// one; the reader gives it a value of its own.
#[derive(Clone)]
struct Bound(HashSet<String>);

impl Bound {
    fn read(&self, n: &str) -> Option<String> {
        name(n).or_else(|| {
            let known = self.0.contains(n);
            (!known).then(|| format!("the name `{n}`, which may have no value here,"))
        })
    }

    fn expr(&self, e: &E) -> Option<String> {
        use CmpOp::{Eq, Gt, GtE, Lt, LtE, NotEq};
        let all = |x: &[E]| x.iter().find_map(|e| self.expr(e));
        match e {
            E::Name(n) => self.read(&n.id),
            E::Constant(c) if matches!(c.value, C::Int(_) | C::Float(_) | C::Bool(_)) => None,
            E::Constant(c) => no(&c.value),
            E::UnaryOp(u) if u.op.is_u_sub() || u.op.is_not() => self.expr(&u.operand),
            E::BinOp(b) if !OPERATORS.contains(&b.op) => no(&b.op),
            E::BinOp(b) => self.expr(&b.left).or_else(|| self.expr(&b.right)),
            E::BoolOp(b) => all(&b.values),
            E::Compare(c) if matches!(c.ops[..], [Eq | NotEq | Lt | LtE | Gt | GtE]) => {
                self.expr(&c.left).or_else(|| all(&c.comparators))
            }
            E::IfExp(i) => {
                let parts = [&i.test, &i.body, &i.orelse];
                parts.into_iter().find_map(|e| self.expr(e))
            }
            E::Call(c) => match (&*c.func, &c.args[..], &c.keywords[..]) {
                // Of one list, `min` and `max` look at its values.
                (E::Name(f), args, [])
                    if matches!(f.id.as_str(), "max" | "min") && args.len() > 1 =>
                {
                    all(args)
                }
                (E::Name(f), [x], [])
                    if matches!(f.id.as_str(), "abs" | "bool" | "len" | "round") =>
                {
                    self.expr(x)
                }
                (E::Name(f), ..) => Some(format!("this call of `{}`", f.id)),
                _ => no(e),
            },
            E::Subscript(s) if matches!(&*s.value, E::Name(_)) => {
                self.expr(&s.value).or_else(|| self.expr(&s.slice))
            }
            _ => no(e),
        }
    }

    /// A plain name, or a tuple of them; the reader refuses a tuple in a tuple.
    fn target(&mut self, e: &E) -> Option<String> {
        match e {
            E::Name(n) => {
                self.0.insert(n.id.to_string());
                name(&n.id)
            }
            E::Tuple(t) => t.elts.iter().find_map(|x| self.target(x)),
            _ => no(e),
        }
    }

    /// A loop over `range(...)` or over a list with a name. It may run no pass, so what it binds has no
    /// certain value after it.
    fn counted(&self, l: &ast::StmtFor) -> Option<String> {
        let other = || Some("a `for` that is not `for name in range(...)` or over a list".into());
        let bounds = match (&*l.target, &*l.iter) {
            (E::Name(_), E::Name(xs)) => self.read(&xs.id),
            (E::Name(_), E::Call(c)) if c.keywords.is_empty() => match &*c.func {
                E::Name(f) if f.id.as_str() == "range" => c.args.iter().find_map(|e| self.expr(e)),
                _ => return other(),
            },
            _ => return other(),
        };
        let E::Name(var) = &*l.target else {
            return other();
        };
        bounds
            .or_else(|| name(&var.id))
            .or_else(|| self.looped(Some(&var.id), &l.body, &l.orelse))
    }

    fn looped(&self, var: Option<&str>, body: &[S], orelse: &[S]) -> Option<String> {
        if !orelse.is_empty() {
            return Some("the `else` of a loop".into());
        }
        let mut inner = self.clone();
        inner.0.extend(var.map(str::to_string));
        inner.block(body).err()
    }

    /// Checks `body`, and returns the names with a value after it.
    fn block(&self, body: &[S]) -> Result<Bound, String> {
        let mut inner = self.clone();
        let wrong = body.iter().find_map(|s| inner.stmt(s));
        wrong.map_or(Ok(inner), Err)
    }

    fn stmt(&mut self, s: &S) -> Option<String> {
        match s {
            S::Pass(_) => None,
            S::Assign(a) => {
                let value = match &*a.value {
                    E::Tuple(t) => t.elts.iter().find_map(|x| self.expr(x)),
                    value => self.expr(value),
                };
                value.or_else(|| a.targets.iter().find_map(|t| self.target(t)))
            }
            S::AnnAssign(a) => untyped(Some(&a.annotation), "a variable")
                .or_else(|| a.value.as_deref().map_or_else(|| no(s), |v| self.expr(v)))
                .or_else(|| self.target(&a.target)),
            S::AugAssign(a) if !OPERATORS.contains(&a.op) => no(&a.op),
            S::AugAssign(a) => match &*a.target {
                E::Name(n) => self.read(&n.id).or_else(|| self.expr(&a.value)),
                target => no(target),
            },
            S::Return(r) => r.value.as_deref().map_or_else(|| no(s), |v| self.expr(v)),
            S::If(i) => {
                if let Some(why) = self.expr(&i.test) {
                    return Some(why);
                }
                let (then, other) = match (self.block(&i.body), self.block(&i.orelse)) {
                    (Ok(then), Ok(other)) => (then, other),
                    (Err(why), _) | (_, Err(why)) => return Some(why),
                };
                *self = match (stops(&i.body), stops(&i.orelse)) {
                    (true, _) => other,
                    (_, true) => then,
                    _ => Bound(then.0.intersection(&other.0).cloned().collect()),
                };
                None
            }
            S::While(w) => {
                let test = self.expr(&w.test);
                test.or_else(|| self.looped(None, &w.body, &w.orelse))
            }
            S::For(l) => self.counted(l),
            _ => no(s),
        }
    }
}

/// Whether the code after `body` runs only when `body` does not.
fn stops(body: &[S]) -> bool {
    body.iter().any(|s| match s {
        S::Return(_) => true,
        S::If(i) => stops(&i.body) && stops(&i.orelse),
        _ => false,
    })
}

fn param(p: &ast::ArgWithDefault, f: &str) -> Option<String> {
    let what = format!("`{}` in function `{f}`", p.def.arg);
    let default = p.default.is_some();
    let default = default.then(|| format!("the default value of {what}"));
    default.or_else(|| name(&p.def.arg)).or_else(|| {
        let list = matches!(p.def.annotation.as_deref(), Some(E::Subscript(s))
                if number(&s.slice) && matches!(&*s.value, E::Name(l) if l.id.as_str() == "list"));
        let wrong = untyped(p.def.annotation.as_deref(), &what);
        wrong.filter(|_| !list)
    })
}

fn function(f: &ast::StmtFunctionDef) -> Option<String> {
    let (n, a) = (&f.name, &f.args);
    let mut bound = Bound(a.args.iter().map(|p| p.def.arg.to_string()).collect());
    let marks = a.posonlyargs.len() + a.kwonlyargs.len() + f.decorator_list.len();
    let more = marks + f.type_params.len() > 0 || a.vararg.is_some() || a.kwarg.is_some();
    more.then(|| format!("a decorator, type parameter, `*` or `/` of function `{n}`"))
        .or_else(|| name(n))
        .or_else(|| a.args.iter().find_map(|p| param(p, n)))
        .or_else(|| untyped(f.returns.as_deref(), &format!("the result of `{n}`")))
        .or_else(|| f.body.iter().find_map(|s| bound.stmt(s)))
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
