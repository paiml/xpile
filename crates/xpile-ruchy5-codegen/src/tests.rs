use crate::expr;
use crate::tree::{Expr as E, Op};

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
fn ruchy(source: &str) -> String {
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
