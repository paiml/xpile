use crate::{lower_module, print, tests::ruchy};
use xpile_meta_hir::{BinOp, Block, Expr as E, Function, Item, Module};
use xpile_meta_hir::{Param, SourceLang, Stmt, Type as T};

fn id(n: &str) -> E {
    E::Ident(n.into())
}
fn bin(op: BinOp, l: E, r: E) -> E {
    let (lhs, rhs) = (l.into(), r.into());
    E::BinOp { op, lhs, rhs }
}
#[rustfmt::skip]
fn module(name: &str, ret: T, last: E) -> Module {
    let params = ["a", "b"].map(|n| Param { name: n.into(), ty: T::I64, mutable: false });
    // c = a - b; a = a + c; c = c * a
    let c = Stmt::Let { name: "c".into(), ty: T::I64, value: bin(BinOp::Sub, id("a"), id("b")), mutable: true };
    let set = |n: &str, value| Stmt::Assign { name: n.into(), value };
    let stmts = vec![c, set("a", bin(BinOp::Add, id("a"), id("c"))), set("c", bin(BinOp::Mul, id("c"), id("a")))];
    let body = Block { stmts, trailing_return: last };
    let f = Function { name: name.into(), params: params.into(), return_type: ret, body };
    let (items, ffi_boundaries) = (vec![Item::Function(f)], vec![]);
    Module { name: "m".into(), source_lang: SourceLang::Python, items, ffi_boundaries }
}

#[test]
fn a_function_is_cited_and_shadows_what_it_assigns() {
    let text = print(&lower_module(&module("f", T::I64, id("c"))).unwrap());
    let want = "-- xpile-contract: C-PY-INT-ARITH\ndef f (a : Int) (b : Int) : Int :=\n  let mut a : Int := a\n  let mut c : Int := a - b\n  a := a + c\n  c := c * a\n  c\n";
    assert_eq!(text, want);
}

#[test]
fn a_module_outside_is_refused_by_name() {
    let good = || module("f", T::I64, id("c"));
    let (mut c, mut twice) = (good(), good());
    c.source_lang = SourceLang::C;
    twice.items.push(twice.items[0].clone());
    for (m, name) in [
        (module("f", T::Str, id("c")), "`Str`"),
        (module("f", T::F64, id("c")), "Int where f64"),
        (module("f", T::F64, E::LitFloat(9007199254740992.0)), "2^53"),
        (
            module(
                "f",
                T::I64,
                E::Call {
                    callee: "f".into(),
                    args: vec![],
                },
            ),
            "recursion",
        ),
        (twice, "twice"),
        (c, "Python"),
    ] {
        let why = lower_module(&m).err().expect(name);
        assert!(why.contains(name), "{name}: {why}");
    }
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn ruchy_runs_a_lowered_function_as_cpython_does() {
    let text = print(&lower_module(&module("f", T::I64, id("c"))).unwrap());
    let main = "def main : Int :=\n  f 3 10\n";
    assert_eq!(ruchy(&format!("{text}{main}")), "28\n");
}
