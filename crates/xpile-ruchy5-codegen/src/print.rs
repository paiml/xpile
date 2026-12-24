use crate::tree::Expr;

// How tightly a text binds, above the levels of `Op`. Zero is for `if` and
// unary minus, which are bare only where nothing surrounds them.
const BARE: u8 = 0;
const COMPARISON: u8 = 3;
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
    };
    if level < min {
        format!("({text})")
    } else {
        text
    }
}
