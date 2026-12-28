use crate::lower::lower_expr;
use crate::tree::{Function, Stmt, Ty};
use crate::{expr, print, tests::ruchy};
use xpile_meta_hir::{BinOp, Expr as E, FloatOp, UnOp};

fn id(n: &str) -> E {
    E::Ident(n.into())
}
fn bin(op: BinOp, l: E, r: E) -> E {
    let (lhs, rhs) = (l.into(), r.into());
    E::BinOp { op, lhs, rhs }
}
fn un(op: UnOp, x: E) -> E {
    let operand = x.into();
    E::UnOp { op, operand }
}
fn names() -> [(&'static str, Ty); 6] {
    let (i, f, b) = (Ty::INT, Ty::F64, Ty::BOOL);
    [("a", i), ("b", i), ("x", f), ("y", f), ("p", b), ("q", b)]
}
fn lower(e: &E) -> Result<(crate::tree::Expr, Ty), String> {
    let names = names().into_iter().map(|(n, t)| (n.to_string(), t));
    lower_expr(&Default::default(), &names.collect(), e)
}

/// Each expression with its Ruchy text.
fn cases() -> Vec<(E, &'static str)> {
    let product = E::FloatBinOp {
        op: FloatOp::Mul,
        lhs: id("x").into(),
        rhs: id("y").into(),
    };
    let diff = bin(BinOp::Sub, id("a"), bin(BinOp::Mul, id("b"), id("a")));
    let less = bin(BinOp::Lt, id("p"), id("q"));
    let neither = un(UnOp::Not, bin(BinOp::And, id("p"), id("q")));
    vec![
        (diff, "a - b * a"),
        (un(UnOp::Neg, product), "-(x * y)"),
        (less, "(if p then 1 else 0) < (if q then 1 else 0)"),
        (neither, "!(p && q)"),
    ]
}

#[test]
fn number_expressions_have_these_texts() {
    cases()
        .into_iter()
        .for_each(|(e, want)| assert_eq!(expr(&lower(&e).unwrap().0, 0), want));
}

#[test]
fn what_is_outside_is_refused_by_name() {
    let deep = (0..64).fold(id("a"), |x, _| un(UnOp::Neg, x));
    for (e, name) in [
        (E::DictLit(vec![]), "`DictLit`"),
        (bin(BinOp::Pow, id("a"), id("b")), "`Pow`"),
        (bin(BinOp::Add, id("a"), id("p")), "Int and Bool"),
        (bin(BinOp::Eq, id("a"), id("x")), "Int and f64"),
        (un(UnOp::Not, id("a")), "`Not` on Int"),
        (id("z"), "`z`"),
        (deep, "64 deep"),
    ] {
        let why = lower(&e).err().expect(name);
        assert!(why.contains(name), "{name}: {why}");
    }
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn ruchy_computes_what_cpython_computes() {
    let functions = cases().into_iter().enumerate().map(|(k, (e, _))| {
        let (value, ret) = lower(&e).unwrap();
        Function {
            comments: vec![],
            name: format!("f{k}"),
            params: names().map(|(n, t)| (n.to_string(), t)).into(),
            ret,
            body: vec![Stmt::Value(value)],
        }
    });
    let text = print(&functions.collect::<Vec<_>>());
    // a = 7, b = 9, x = -0.0, y = 0.0, p = False, q = True
    let args = "7 9 (-0.0) 0.0 false true";
    let main = format!("def main : Bool :=\n  f0 {args} == (-56) && 1.0 / f1 {args} > 0.0 && f2 {args} && f3 {args}\n");
    assert_eq!(ruchy(&format!("{text}{main}")), "true\n");
}
