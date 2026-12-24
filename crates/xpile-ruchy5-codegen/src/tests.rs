use crate::tree::{Expr as E, Function, Op, Stmt as S, Ty};
use crate::{expr, print};

fn bin(op: Op, l: E, r: E) -> E {
    E::Binary(op, l.into(), r.into())
}
fn call(f: &str, args: Vec<E>) -> E {
    E::Call(f.into(), args)
}

/// Comparisons that are all true, each with its text.
#[rustfmt::skip]
fn cases() -> Vec<(E, &'static str)> {
    use E::{Bool as B, Int as I, F32 as S, F64 as D};
    let not = |x: E| E::Not(x.into());
    let neg = |x: E| E::Neg(x.into());
    // The shortest `f32` digits of this value read back as another `f32`.
    let v = f32::from_bits(0x15ae_43fd);
    let seven = E::Name("seven".into());
    let g = call("g", vec![call("g", vec![seven, I(1)]), I(-3)]);
    let pick = E::If(B(true).into(), I(3).into(), I(0).into());
    let sum = |a, b| bin(Op::ADD, I(a), I(b));
    vec![
        (bin(Op::EQ, bin(Op::SUB, I(10), bin(Op::SUB, I(4), I(1))), I(7)), "10 - (4 - 1) == 7"),
        (bin(Op::EQ, bin(Op::MUL, bin(Op::ADD, I(1), I(2)), I(3)), I(9)), "(1 + 2) * 3 == 9"),
        (bin(Op::AND, B(true), bin(Op::OR, B(false), B(true))), "true && (false || true)"),
        (not(bin(Op::AND, bin(Op::OR, B(true), B(false)), B(false))), "!((true || false) && false)"),
        (bin(Op::EQ, bin(Op::LT, I(1), I(2)), B(true)), "(1 < 2) == true"),
        (bin(Op::EQ, bin(Op::SUB, I(5), neg(I(2))), neg(neg(I(7)))), "5 - (-2) == (-(-7))"),
        (bin(Op::GE, bin(Op::REM, I(-7), I(2)), I(-1)), "(-7) % 2 >= (-1)"),
        (bin(Op::LT, I(i64::MIN), bin(Op::DIV, I(-7), I(2))), "(-9223372036854775808) < (-7) / 2"),
        (bin(Op::EQ, g, I(9)), "g (g seven 1) (-3) == 9"),
        (bin(Op::EQ, pick, I(3)), "(if true then 3 else 0) == 3"),
        (bin(Op::EQ, call("g", vec![call("seven", vec![]), I(1)]), I(6)), "g seven 1 == 6"),
        (bin(Op::EQ, bin(Op::MUL, bin(Op::SUB, I(10), I(4)), I(3)), I(18)), "(10 - 4) * 3 == 18"),
        (bin(Op::EQ, bin(Op::DIV, bin(Op::ADD, I(7), I(5)), I(4)), I(3)), "(7 + 5) / 4 == 3"),
        (bin(Op::EQ, bin(Op::REM, bin(Op::ADD, I(7), I(5)), I(5)), I(2)), "(7 + 5) % 5 == 2"),
        (bin(Op::EQ, bin(Op::REM, bin(Op::DIV, bin(Op::MUL, bin(Op::DIV, I(20), I(3)), I(7)), I(4)), I(5)), I(0)), "20 / 3 * 7 / 4 % 5 == 0"),
        (bin(Op::AND, B(true), bin(Op::EQ, sum(1, 1), sum(1, 1))), "true && 1 + 1 == 1 + 1"),
        (bin(Op::EQ, bin(Op::MUL, I(2), call("g", vec![I(7), I(1)])), I(12)), "2 * g 7 1 == 12"),
        (bin(Op::OR, E::If(B(true).into(), B(true).into(), B(false).into()), B(false)), "(if true then true else false) || false"),
        (bin(Op::AND, B(true), bin(Op::NE, sum(1, 1), sum(1, 2))), "true && 1 + 1 != 1 + 2"),
        (bin(Op::AND, B(true), bin(Op::LT, sum(1, 1), sum(1, 2))), "true && 1 + 1 < 1 + 2"),
        (bin(Op::AND, B(true), bin(Op::LE, sum(1, 1), sum(1, 1))), "true && 1 + 1 <= 1 + 1"),
        (bin(Op::AND, B(true), bin(Op::GT, sum(2, 2), sum(1, 2))), "true && 2 + 2 > 1 + 2"),
        (bin(Op::AND, B(true), bin(Op::GE, sum(2, 2), sum(2, 2))), "true && 2 + 2 >= 2 + 2"),
        (bin(Op::EQ, E::If(bin(Op::OR, B(true), B(false)).into(), I(1).into(), I(2).into()), I(1)), "(if true || false then 1 else 2) == 1"),
        (bin(Op::NE, D(f64::NAN), D(f64::NAN)), "(0.0 / 0.0) != (0.0 / 0.0)"),
        (bin(Op::GT, D(f64::INFINITY), D(1e21)), "(1.0 / 0.0) > 1e21"),
        (bin(Op::LT, D(f64::NEG_INFINITY), D(5e-324)), "(-1.0 / 0.0) < 5e-324"),
        (bin(Op::LE, D(-0.0), D(2.0)), "(-0.0) <= 2.0"),
        // True in `f32` only: the sum needs a 25th bit.
        (bin(Op::EQ, bin(Op::ADD, S(16_777_216.0), S(1.0)), S(16_777_216.0)), "f64_to_f32 16777216.0 + f64_to_f32 1.0 == f64_to_f32 16777216.0"),
        (bin(Op::EQ, call("f32_to_f64", vec![S(v)]), D(f64::from(v))), "f32_to_f64 (f64_to_f32 7.038530691851209e-26) == 7.038530691851209e-26"),
    ]
}

#[test]
fn texts() {
    cases()
        .into_iter()
        .for_each(|(e, t)| assert_eq!(expr(&e, 0), t));
}

/// Runs `source` with the real ruchy and returns what it prints.
pub(crate) fn ruchy(source: &str) -> String {
    let ruchy = std::env::var("XPILE_RUCHY5").expect("XPILE_RUCHY5 names ruchy 5.20.0");
    let file = std::env::temp_dir().join(format!("t{}-{}.ruchy", std::process::id(), source.len()));
    std::fs::write(&file, source).unwrap();
    let run = |args: &[&str]| {
        let out = std::process::Command::new(&ruchy).args(args).output();
        let out = out.unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}\n{source}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(run(&["--version"]).trim(), "ruchy 5.20.0");
    run(&["check", file.to_str().unwrap()]);
    let printed = run(&["run", file.to_str().unwrap()]);
    std::fs::remove_file(file).unwrap();
    printed
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.20.0 in XPILE_RUCHY5"]
fn ruchy_finds_every_case_true() {
    let all = cases()
        .into_iter()
        .fold(E::Bool(true), |a, (b, _)| bin(Op::AND, a, b));
    let defs = "def g (a : Int) (b : Int) : Int :=\n  a - b\ndef seven : Int :=\n  7\n";
    let main = format!("def main : Int :=\n  if {} then 20 else 0\n", expr(&all, 0));
    assert_eq!(ruchy(&format!("{defs}{main}")), "20\n");
}

/// Every statement, from two functions; `main` is 20 only if they all work.
#[rustfmt::skip]
fn program() -> Vec<Function> {
    let name = |n: &str| E::Name(n.into());
    let (n, k, int) = (|| name("n"), || name("k"), E::Int);
    let set = |to| S::Assign("n".into(), to);
    let function = |name: &str, params, body| Function {
        comments: vec!["a\nb\rc".into()], name: name.into(), params, ret: Ty::INT, body,
    };
    let high = E::If(E::Bool(true).into(), int(3).into(), int(0).into());
    let add = set(bin(Op::ADD, n(), call("twice", vec![k()])));
    let narrow = call("f64_to_f32", vec![call("int_to_f64", vec![n()])]);
    let main = vec![
        S::Let(true, "n".into(), Ty::INT, int(0)),
        S::For("k".into(), int(0), high, vec![add]),
        S::While(bin(Op::LT, n(), int(10)), vec![set(bin(Op::ADD, n(), int(1)))]),
        S::If(E::Bool(true), vec![set(bin(Op::SUB, n(), E::Neg(n().into())))], vec![]),
        S::If(E::Not(E::Bool(true).into()), vec![], vec![set(n())]),
        S::While(E::Bool(false), vec![]),
        S::Let(false, "x".into(), Ty::F32, narrow),
        S::Let(false, "y".into(), Ty::F64, call("f32_to_f64", vec![name("x")])),
        S::Let(false, "ok".into(), Ty::BOOL, bin(Op::EQ, name("y"), E::F64(20.0))),
        S::Value(E::If(name("ok").into(), n().into(), int(-1).into())),
    ];
    let twice = S::Value(bin(Op::MUL, k(), int(2)));
    vec![function("twice", vec![("k".into(), Ty::INT)], vec![twice]), function("main", vec![], main)]
}

#[test]
fn layout_comments_and_for_bounds() {
    let text = print(&program());
    assert!(
        text.starts_with("-- a\n-- b\n-- c\ndef twice (k : Int) : Int :=\n  k * 2\n"),
        "{text}"
    );
    assert!(
        text.contains("\n  if true then\n    n := n - (-n)\n  if "),
        "{text}"
    );
    assert!(text.contains("\n  while false do\n    ()\n"), "{text}");
    // A bound that binds less tightly than a sum is put in parentheses.
    let low = bin(Op::LT, E::Int(1), E::Int(2));
    let high = bin(Op::LT, E::Int(3), E::Int(4));
    let sum = || bin(Op::ADD, E::Int(1), E::Int(2));
    let f = Function {
        comments: vec![],
        name: "f".into(),
        params: vec![],
        ret: Ty::INT,
        body: vec![
            S::For("j".into(), sum(), sum(), vec![]),
            S::For("k".into(), low, high, vec![]),
        ],
    };
    let want = "\n  for j in 1 + 2..1 + 2 do\n    ()\n  for k in (1 < 2)..(3 < 4) do\n    ()\n";
    assert!(print(&[f]).ends_with(want));
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.20.0 in XPILE_RUCHY5"]
fn ruchy_checks_and_runs_every_statement() {
    assert_eq!(ruchy(&print(&program())), "20\n");
}
