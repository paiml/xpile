//! Self-check of the Ruchy 5 writer: programs written from a seed,
//! each of which the writer must translate or refuse by name.

mod expr;
mod make;
mod values;

use std::path::Path;
use values::{Rng, Ty, V};
use xpile_frontend::Frontend;

/// The one refusal a run accepts: the writer cannot trust such a literal.
const ACCEPTED: &str = "a returned float literal of 2^53 or more";

fn programs(seed: u64, n: usize) -> Vec<String> {
    let mut r = Rng(seed);
    (0..n).map(|_| make::next(&mut r)).collect()
}

/// The Ruchy 5 text of the functions, or why xpile refuses them.
fn translate(python: &str) -> Result<String, String> {
    let f = python.split("\ndef main():").next().unwrap_or_default();
    let lowered = depyler_frontend::PythonFrontend.parse_and_lower(Path::new("m.py"), f);
    let module = lowered.map_err(|e| e.to_string())?;
    let functions = xpile_ruchy5_codegen::lower_module(&module)?;
    Ok(xpile_ruchy5_codegen::print(&functions))
}

#[test]
fn a_seed_gives_the_same_programs_and_xpile_reads_them() {
    let (one, two) = (programs(7, 300), programs(7, 300));
    assert_eq!(one, two);
    assert_ne!(one, programs(8, 300));
    let refused: Vec<String> = one.iter().filter_map(|p| translate(p).err()).collect();
    assert!(
        refused.iter().all(|why| why.contains(ACCEPTED)),
        "{refused:?}"
    );
    assert!(refused.len() < 30, "{refused:?}");
}

#[test]
fn arguments_are_written_for_both_readers() {
    assert_eq!(V::I(-1).text(false), "(-1)");
    assert_eq!(V::F(-0.0).text(true), "(-0.0)");
    assert_eq!(V::F(f64::NEG_INFINITY).text(true), "(-1.0 / 0.0)");
    assert_eq!(V::F(f64::INFINITY).text(false), "1e999");
    assert_eq!(V::B(true).text(false), "True");
    let sets = values::argument_sets(&mut Rng(1), &[Ty::Float, Ty::Float]);
    let special = sets[..8].iter().map(|s| s[0].text(true));
    let special: Vec<String> = special.collect();
    for one in ["(-0.0)", "(0.0 / 0.0)", "(1.0 / 0.0)", "5e-324"] {
        assert!(special.iter().any(|s| s == one), "{special:?}");
    }
    let equal = |s: &Vec<V>| s[0].text(true) == s[1].text(true);
    assert!(sets[..8].iter().all(equal));
}

#[test]
fn xpile_reads_every_number_that_is_drawn() {
    let mut r = Rng(7);
    assert_eq!(Ty::Float.ruchy(), "f64");
    for ty in [Ty::Int, Ty::Float, Ty::Bool].repeat(100) {
        let v = values::value(&mut r, ty);
        // There is no literal for NaN.
        if matches!(v, V::F(x) if x.is_nan()) {
            continue;
        }
        let name = ty.python();
        let python = format!("def f() -> {name}:\n    return {}\n", v.text(false));
        if let Err(why) = translate(&python) {
            assert!(why.contains(ACCEPTED), "{python}{why}");
        }
    }
}

#[test]
fn xpile_reads_every_expression_that_is_drawn() {
    let mut r = Rng(7);
    let types = vec![Ty::Int, Ty::Float, Ty::Bool];
    let scope = expr::Scope {
        types: types.clone(),
        seen: vec![0, 1, 2],
    };
    for ty in types.repeat(100) {
        let drawn = expr::expr(&mut r, &scope, ty, 3);
        let e = expr::text(&["a", "x", "p"], &drawn);
        let name = ty.python();
        let python = format!("def f(a: int, x: float, p: bool) -> {name}:\n    return {e}\n");
        if let Err(why) = translate(&python) {
            assert!(why.contains(ACCEPTED), "{python}{why}");
        }
    }
}

#[test]
fn an_int_step_that_leaves_i64_is_seen() {
    let a = expr::Node::Var(0);
    let square = expr::Node::Op("*", vec![a.clone(), a]);
    assert_eq!(expr::eval(&[Ty::Int], &[3], &square), Some(Some(9)));
    assert_eq!(expr::eval(&[Ty::Int], &[i64::MAX], &square), None);
}
