use crate::tree::{Expr, Function, Stmt};

// How tightly a text binds, above the levels of `Op`. Zero is for `if` and
// unary minus, which are bare only where nothing surrounds them.
const BARE: u8 = 0;
const COMPARISON: u8 = 3;
const SUM: u8 = 4;
const CALL: u8 = 6;
const ATOM: u8 = 7;

/// An `f32` widened to `f64` gets digits that read back as that same `f64`.
fn float(v: f64) -> String {
    match v {
        _ if v.is_nan() => "(0.0 / 0.0)".into(),
        f64::INFINITY => "(1.0 / 0.0)".into(),
        f64::NEG_INFINITY => "(-1.0 / 0.0)".into(),
        _ if v.is_sign_negative() => format!("({v:?})"),
        _ => format!("{v:?}"),
    }
}

/// `e` as text, in parentheses when it binds less tightly than `min`.
pub fn expr(e: &Expr, min: u8) -> String {
    let (text, level) = match e {
        Expr::Int(v) if *v < 0 => (format!("({v})"), ATOM),
        Expr::Int(v) => (v.to_string(), ATOM),
        Expr::F64(v) => (float(*v), ATOM),
        // A comparison asks for no type, so an `f32` literal must say its own.
        Expr::F32(v) => (format!("f64_to_f32 {}", float(f64::from(*v))), CALL),
        Expr::Bool(v) => (v.to_string(), ATOM),
        Expr::Name(name) => (name.clone(), ATOM),
        // Never next to another minus: `--` starts a comment.
        Expr::Neg(x) => (format!("-{}", expr(x, ATOM)), BARE),
        Expr::Not(x) => (format!("!{}", expr(x, ATOM)), CALL),
        Expr::Binary(op, l, r) => {
            // Comparisons do not chain; the other operators group to the left.
            let left = op.1 + u8::from(op.1 == COMPARISON);
            let text = format!("{} {} {}", expr(l, left), op.0, expr(r, op.1 + 1));
            (text, op.1)
        }
        Expr::Call(name, args) => {
            let args_text: String = args.iter().map(|a| format!(" {}", expr(a, ATOM))).collect();
            let level = if args.is_empty() { ATOM } else { CALL };
            (format!("{name}{args_text}"), level)
        }
        Expr::If(c, a, b) => {
            let (c, a, b) = (expr(c, 1), expr(a, 1), expr(b, 1));
            (format!("if {c} then {a} else {b}"), BARE)
        }
        Expr::Index(name, i) => (format!("{name}[{}]", expr(i, BARE)), ATOM),
        Expr::Len(name) => (format!("{name}.len"), ATOM),
    };
    if level < min {
        format!("({text})")
    } else {
        text
    }
}

fn line(out: &mut String, depth: usize, text: &str) {
    *out += &format!("{}{text}\n", "  ".repeat(depth));
}

fn block(out: &mut String, depth: usize, stmts: &[Stmt]) {
    if stmts.is_empty() {
        line(out, depth, "()");
    }
    stmts.iter().for_each(|s| stmt(out, depth, s));
}

/// A body always goes on its own lines: `then x := 1` on one line is an error.
fn stmt(out: &mut String, depth: usize, s: &Stmt) {
    match s {
        Stmt::Let(mutable, name, ty, value) => {
            let m = if *mutable { "mut " } else { "" };
            let text = format!("let {m}{name} : {} := {}", ty.0, expr(value, BARE));
            line(out, depth, &text);
        }
        Stmt::Assign(name, v) => line(out, depth, &format!("{name} := {}", expr(v, BARE))),
        Stmt::If(c, then, other) => {
            let (mut c, mut then, mut other) = (c, then, other);
            let mut head = "if";
            // A chain of `elif` stays flat.
            loop {
                line(out, depth, &format!("{head} {} then", expr(c, 1)));
                block(out, depth + 1, then);
                let [Stmt::If(next, a, b)] = &other[..] else {
                    break;
                };
                (head, c, then, other) = ("else if", next, a, b);
            }
            if !other.is_empty() {
                line(out, depth, "else");
                block(out, depth + 1, other);
            }
        }
        Stmt::While(c, body) => {
            line(out, depth, &format!("while {} do", expr(c, 1)));
            block(out, depth + 1, body);
        }
        Stmt::For(name, low, high, body) => {
            let (low, high) = (expr(low, SUM), expr(high, SUM));
            line(out, depth, &format!("for {name} in {low}..{high} do"));
            block(out, depth + 1, body);
        }
        Stmt::Value(v) => line(out, depth, &expr(v, BARE)),
    }
}

/// The program as Ruchy 5 text, after the helpers that it calls.
pub fn print(functions: &[Function]) -> String {
    let mut out = String::new();
    for f in functions {
        for part in f.comments.iter().flat_map(|c| c.split(['\n', '\r'])) {
            line(&mut out, 0, &format!("-- {part}"));
        }
        let params = f.params.iter().map(|(n, t)| format!(" ({n} : {})", t.0));
        let params: String = params.collect();
        let head = format!("def {}{params} : {} :=", f.name, f.ret.0);
        line(&mut out, 0, &head);
        block(&mut out, 1, &f.body);
    }
    crate::helpers::called(&out) + &out
}
