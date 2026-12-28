//! Does Ruchy 5 accept what `xpile` writes? `--target ruchy`: no file.
//! `--target ruchy5`: every file, and `ruchy5_written.txt` lists them.
//! The CI job `workspace-test` runs the ignored tests; by hand:
//! `XPILE_RUCHY5=<ruchy> cargo test -p xpile --test ruchy5_accept -- --ignored --nocapture`

mod ruchy5_support;

use ruchy5_support::*;
use std::collections::BTreeSet;

const WRITTEN: &str = include_str!("ruchy5_written.txt");

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn ruchy5_accepts_no_file_of_the_ruchy_target() {
    let ruchy = ruchy5();
    let judged = each_written("lane", "ruchy", |file| judge(&ruchy, file));
    let judged: Vec<Judged> = judged.into_iter().map(|w| w.1).collect();
    let [as_written, changed] = accepted(&judged);
    let errors = BTreeSet::from_iter(judged.iter().filter_map(|j| j[1].as_ref().err()));
    println!("written: {}", judged.len());
    println!("accepted as written: {as_written}");
    println!("accepted after the header change: {changed}");
    println!("different first errors after the change: {}", errors.len());
    apply(Rule::NoneAccepted, &judged).unwrap();
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn ruchy5_accepts_every_file_of_the_ruchy5_target() {
    let ruchy = ruchy5();
    let written = each_written("lane5", "ruchy5", |file| judge(&ruchy, file));
    let refused: Vec<_> = written.iter().filter(|w| w.1[0].is_err()).collect();
    assert!(refused.is_empty(), "written, then refused: {refused:?}");
    let judged: Vec<Judged> = written.into_iter().map(|w| w.1).collect();
    println!("accepted as written: {}", accepted(&judged)[0]);
    apply(Rule::AllAccepted, &judged).unwrap();
}

/// Needs no `ruchy`: any change of the set of written samples shows in a diff.
#[test]
fn the_ruchy5_target_writes_exactly_the_listed_samples() {
    let written = each_written("list5", "ruchy5", |_| ());
    let names: Vec<&str> = written.iter().map(|w| w.0.as_str()).collect();
    assert_eq!(names, WRITTEN.lines().collect::<Vec<_>>());
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn controls_of_the_real_program() {
    let ruchy = ruchy5();
    let dir = scratch("controls");
    let control = |name: &str, text: &str| {
        let file = dir.join(name).with_extension("ruchy");
        std::fs::write(&file, text).expect("write control");
        judge(&ruchy, &file)
    };
    let good = "def add (a b : Int) : Int := a + b\n";
    assert_eq!(control("good", good), [Ok(()), Ok(())]);
    let bad = control("bad", "def bad (a : Int) : Int := a +\n");
    assert!(bad[0].is_err() && bad[1].is_err(), "{bad:?}");
    let old = control("old", &format!("// header\n{good}"));
    assert!(old[0].is_err() && old[1].is_ok(), "{old:?}");
}

#[test]
fn rules_on_made_up_results() {
    use Rule::{AllAccepted, NoneAccepted};
    let v = |ok: bool| ok.then_some(()).ok_or_else(|| "no".to_string());
    let run = |a, b| [v(a), v(b)];
    let (no, yes) = (run(false, false), run(true, true));
    let (none, all) = ([no.clone(), no.clone()], [yes.clone(), yes.clone()]);
    assert_eq!(apply(NoneAccepted, &none), Ok(()));
    assert_eq!(apply(AllAccepted, &all), Ok(()));
    let (mixed, late) = ([yes, no.clone()], [no, run(false, true)]);
    for refused in [&all[..], &late, &mixed, &[]] {
        assert!(apply(NoneAccepted, refused).is_err());
    }
    for refused in [&none[..], &late, &mixed, &[]] {
        assert!(apply(AllAccepted, refused).is_err());
    }
}

#[test]
fn what_counts_as_refused_and_as_a_comment() {
    let refusal = verdict(Some(1), "a", "a:2:7: expected `def`\n");
    assert_eq!(refusal, Ok(Err("expected `def`".to_string())));
    assert_eq!(verdict(Some(0), "a", ""), Ok(Ok(())));
    for (code, stderr) in [(1, "a: No such file"), (1, ""), (2, "a:2:7: usage")] {
        assert!(verdict(Some(code), "a", stderr).is_err(), "{stderr}");
    }
    assert_eq!(dash_comments("//a\n //b\nx//c"), "--a\n --b\nx//c");
}

/// The audit reads the older writer's citations, so it must not answer for `ruchy5`.
#[test]
fn the_audit_refuses_the_ruchy5_target_by_name() {
    let mut xpile = std::process::Command::new(env!("CARGO_BIN_EXE_xpile"));
    xpile.args(["audit", TESTS, "--target", "ruchy5"]);
    let out = xpile.output().expect("run xpile");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        stderr.contains("does not measure --target ruchy5"),
        "{stderr}"
    );
}

/// Exit code and both streams of one `xpile` run on a file holding `source`.
fn run_on(run: &str, source: &str, args: &[&str]) -> (Option<i32>, String) {
    let file = scratch(run).join("s.py");
    std::fs::write(&file, source).expect("write sample");
    let mut xpile = std::process::Command::new(env!("CARGO_BIN_EXE_xpile"));
    let out = xpile.args(args).arg(&file).output().expect("run xpile");
    let text = [out.stdout, out.stderr].concat();
    (
        out.status.code(),
        String::from_utf8_lossy(&text).into_owned(),
    )
}

/// `comply` must answer with the writer `transpile` uses for the same spelling.
#[test]
fn comply_fails_for_ruchy5_what_only_ruchy_writes() {
    let source = "def f(a: int) -> int:\n    while a > 3:\n        break\n    return a\n";
    for (target, code) in [("ruchy", 0), ("ruchy5", 1)] {
        let args = ["program", "comply", "--target", target];
        let (got, text) = run_on("comply5", source, &args);
        assert_eq!(got, Some(code), "{target}: {text}");
    }
}

/// `transpile` and `comply` both refuse `source` and name `what`.
fn refused(source: &str, what: &str) {
    // Tests run at once, so each needs its own folder: the name of its thread.
    let test = std::thread::current();
    for args in [&["transpile"][..], &["program", "comply"]] {
        let args = [args, &["--target", "ruchy5"]].concat();
        let (code, text) = run_on(test.name().expect("test thread"), source, &args);
        assert_eq!(code, Some(1), "{args:?}: {source}\n{text}");
        assert!(text.contains(what), "{args:?}: {source}\n{text}");
    }
}

/// Lists: only a parameter, only read, and no length as a number.
#[test]
fn a_list_outside_the_written_forms_is_refused() {
    for (lines, what) in [
        ("xs[0] = 1", "`Subscript`"),
        ("zs = xs", "`List`"),
        ("xs = ys", "the list `xs` is assigned"),
        ("a = a[0]", "`a` is not a list"),
        ("a = xs[a]", "a calculated index"),
        ("a = len(xs)", "a length as a number"),
        ("a = xs[0:1]", "`Slice`"),
        ("b = xs == ys", "on Vec Int ?"),
        (
            "for i in range(-1, len(xs)):\n        pass",
            "a length in a `range`",
        ),
        (
            "for i in range(len(xs), 0, -1):\n        pass",
            "a length in a `range`",
        ),
        (
            "for i in range(len(xs)):\n        a = i",
            "a length as a number",
        ),
        (
            "for i in range(len(xs)):\n        i = 1",
            "a length in a `range`",
        ),
        ("len = 3", "the name `len`"),
    ] {
        let head = "def f(xs: list[int], ys: list[int], a: int) -> int:";
        refused(&format!("{head}\n    {lines}\n    return a\n"), what);
    }
    refused("def f(xs: list[list[int]]) -> int:\n    return 1\n", "`xs`");
    refused(
        "def f(xs: list[int]) -> list[int]:\n    return xs\n",
        "the result of `f`",
    );
}

/// Each of these was once written with a wrong value, or could be.
#[test]
fn what_the_reader_hides_is_refused_by_name() {
    let f = "def f(a: int) -> int:\n    return a\n";
    let imports = [
        ("import os", "`import os`"),
        ("import math as f", "`import math`"),
        ("from enum import auto", "`from enum import auto`"),
        ("from abc import ABC", "`from abc import ABC`"),
        ("from .typing import x", "`from .typing import x`"),
        ("from typing import Final", "`from typing import Final`"),
        ("from typing import cast as f", "`from typing import cast`"),
        (
            "from typing import final as ｂool",
            "Python reads the name `ｂool` as `bool`",
        ),
        ("from typing import *", "`from typing import *`"),
        (
            "from typing_extensions import Final as float",
            "import Final`",
        ),
        (
            "from __future__ import annotations as f",
            "import annotations`",
        ),
        ("from __future__ import *", "`from __future__ import *`"),
        ("N = 3", "`Assign`"),
    ];
    for (line, what) in imports {
        refused(&format!("{line}\n{f}"), what);
        // An import after the function binds the name again.
        refused(&format!("{f}{line}\n"), what);
    }
    let own = |n: &str| format!("the name `{n}`, which the reader can take for another");
    for n in [
        "bool",
        "round",
        "int",
        "float",
        "__x",
        "__chain",
        "__future__",
        "__unpack0",
    ] {
        let def = format!("def {n}(a: int) -> int:\n    return a * 100\n");
        let uses = "def g(a: int) -> int:\n    return round(a)\n";
        refused(&format!("{def}{uses}"), &own(n));
        refused(&format!("{uses}{def}"), &own(n));
        assert!(xpile_core::not_carried(&format!("{def}{uses}")).is_some());
        assert!(xpile_core::not_carried(&format!("{uses}{def}")).is_some());
        refused(&format!("def f({n}: int) -> int:\n    return 1\n"), &own(n));
        for line in ["{} = a", "{}: int = a", "b = {} = a", "a, {} = 1, a"] {
            let line = line.replace("{}", n);
            let source = format!("def f(a: int) -> int:\n    {line}\n    return a\n");
            refused(&source, &own(n));
        }
        // A read of it is refused by the reader itself, as a name not defined.
        let read = format!("def f(a: int) -> int:\n    a = {n}\n    return a\n");
        refused(&read, &format!("the name `{n}`"));
        assert!(xpile_core::not_carried(&format!("def f() -> int:\n    return {n}\n")).is_some());
    }
    let g = "def g(a: int) -> bool:\n    return isinstance(\"Identifier(\", str)\n";
    let cases = [
        (
            "def f(a: int) -> int:\n    ｂool = a\n    return bool(a)\n".into(),
            "the name `ｂool` as `bool`",
        ),
        (format!("{g}def round(a: int) -> int:\n    return a * 100\n"), "`isinstance`"),
        (format!("{g}def f(__chain: int, b: int) -> int:\n    x = y = b\n    return __chain + x - y\n"), "`isinstance`"),
        ("def f(a: int) -> bool:\n    return type(\"Identifier(\") == str\n".into(), "`type`"),
        ("def f(ｒound: int) -> int:\n    return 1\n".into(), "the name `ｒound` as `round`"),
        ("def ｂool(a: int) -> int:\n    return a\n".into(), "the name `ｂool` as `bool`"),
        ("def f(a: int = 3) -> int:\n    return a\n".into(), "default value of `a` in function `f`"),
        ("def f(a) -> int:\n    return a\n".into(), "`a` in function `f`, which is not typed"),
        ("def f(a: int):\n    return a\n".into(), "the result of `f`, which is not typed"),
        ("def f(a: \"int\") -> int:\n    return a\n".into(), "`a` in function `f`, which is not typed"),
        ("def f(a: int, *b: int) -> int:\n    return a\n".into(), "of function `f`"),
        ("def f[T](a: int) -> int:\n    return a\n".into(), "of function `f`"),
        ("def f(a: int) -> int:\n    return round(a, 2)\n".into(), "call of `round`"),
        ("def f(a: int) -> int:\n    return h(a)\n".into(), "calls `h(...)`"),
        ("def h(a: int) -> int:\n    return a\ndef f(a: int) -> int:\n    h = a\n    return h\n".into(), "the name of the function `h`"),
        ("def h(a: int) -> int:\n    return a\ndef f(a: int) -> int:\n    return h(a=a)\n".into(), "this call of `h`"),
        ("def h(x: float) -> float:\n    return 0\ndef f(x: float) -> float:\n    return -h(x)\n".into(), "returns an int as a float"),
        ("def h(x: float) -> float:\n    return x\ndef f(x: float) -> float:\n    return h(3)\n".into(), "an int where a float"),
        ("def h(a: int) -> bool:\n    return a > 0 and f(a)\ndef f(a: int) -> bool:\n    return h(a - 1)\n".into(), "recursion"),
    ];
    for (source, what) in &cases {
        refused(source, what);
    }
    // The reader refuses such a call today, in its own words.
    let vars =
        "def vars(a: int) -> int:\n    return a\ndef f(a: int) -> int:\n    return vars(a)\n";
    let why = xpile_core::not_carried(vars).expect("refused");
    assert!(why.contains("the name of a function of Python"), "{why}");
}

/// Python decodes a file by its encoding line and may then run other code than the
/// reader sees, so every such line is refused, also one for UTF-8.
#[test]
fn an_encoding_line_is_refused_by_name() {
    let f = "def f(a: int) -> int:\n";
    for (codec, body) in [
        (
            "unicode_escape",
            "    # \\n    return a + 1\n    return a\n",
        ),
        (
            "raw_unicode_escape",
            "    # \\u000a    return a + 1\n    return a\n",
        ),
        ("utf-7", "    # +AAo-    return 7\n    return a\n"),
        ("hz", "    x = a\n    x = 5 # ~\n    x = 6\n    return x\n"),
        ("utf-8", "    return a\n"),
    ] {
        refused(&format!("# coding: {codec}\n{f}{body}"), "an encoding line");
    }
    // In line 2, where `\r\n` or a lone `\r` ends line 1.
    for end in ["\r\n", "\r"] {
        let lines = [
            "#!/usr/bin/env python3",
            "# -*- coding=utf-7 -*-",
            "def f(a: int) -> int:",
            "    # +AAo-    return 7",
            "    return a",
        ];
        refused(&lines.join(end), "an encoding line");
    }
    // Python reads no encoding from line 3.
    for end in ["\n", "\r\n", "\r"] {
        let lines = [
            "def f(a: int) -> int:",
            "    x = a",
            "    # coding: utf-7",
            "    return x",
        ];
        let args = ["transpile", "--target", "ruchy5"];
        let (code, text) = run_on("third5", &lines.join(end), &args);
        assert_eq!(code, Some(0), "{end:?}: {text}");
    }
}

/// Every form that the book lists under "The Ruchy 5 writer" is still written.
#[test]
fn every_form_in_the_book_is_written() {
    let bodies = [
        "return a",
        "return 3",
        "x = a\n    x = x + 1\n    return x",
        "x: int = 1\n    x += a\n    x -= 2\n    x *= 3\n    return x",
        "x = y = 1\n    return x + y",
        "x = y = a * 2\n    return x - y",
        "x = 1\n    y = a\n    x, y = y, x\n    return x - y",
        "pass\n    return -a",
        "b = a > 1 and not a == 3 or a != 4\n    b = a < 1\n    b = a <= 1\n    b = a >= 1\n    return a",
        "b = True\n    b = False\n    b = bool(a)\n    b = bool(1.5)\n    b = bool(b)\n    return a",
        "return round(a) + round(a + 1)",
        "if a > 1:\n        return 1\n    elif a:\n        a = 2\n    else:\n        pass\n    return a",
        "return a if a > 1 else 3",
    ];
    let whole = [
        "from __future__ import annotations, division\ndef f(a: int) -> int:\n    return a\n",
        "def f(x: float) -> float:\n    x += 1.5\n    return -x\ndef g(b: bool) -> bool:\n    return b\n",
        "def f(x: float) -> float:\n    return 3\n",
        "def f() -> int:\n    return 3\n",
    ];
    let bodies = bodies.map(|b| format!("def f(a: int) -> int:\n    {b}\n"));
    for source in bodies.iter().map(String::as_str).chain(whole) {
        for args in [&["transpile"][..], &["program", "comply"]] {
            let args = [args, &["--target", "ruchy5"]].concat();
            let (code, text) = run_on("forms5", source, &args);
            assert_eq!(code, Some(0), "{args:?}: {source}\n{text}");
        }
    }
}

/// The check is an allow list: a kind of code that it does not know is refused by
/// that kind, whether or not the reader takes it.
#[test]
fn a_kind_of_code_that_is_not_listed_is_refused() {
    let top = [
        ("class C:\n    x: int\n", "ClassDef"),
        (
            "async def g(a: int) -> int:\n    return a\n",
            "AsyncFunctionDef",
        ),
        ("type T = int\n", "TypeAlias"),
        ("if True:\n    pass\n", "If"),
        ("\"text\"\n", "Expr"),
    ];
    let inside = [
        ("with a:\n        pass", "With"),
        ("global b", "Global"),
        ("nonlocal b", "Nonlocal"),
        ("del a", "Delete"),
        ("try:\n        pass\n    except E:\n        pass", "Try"),
        ("match a:\n        case 1:\n            pass", "Match"),
        ("for i in range(a):\n        break", "Break"),
        ("for i in range(a):\n        continue", "Continue"),
        ("assert a", "Assert"),
        ("raise a", "Raise"),
        ("import os", "Import"),
        ("def g(a: int) -> int:\n        return a", "FunctionDef"),
        ("class C:\n        pass", "ClassDef"),
        ("return", "Return"),
        ("b: int", "AnnAssign"),
        ("a.b = 1", "Attribute"),
        ("a[0] = 1", "Subscript"),
        ("[b, c] = 1, 2", "List"),
        ("b, *c = 1, 2", "Starred"),
        ("a **= 2", "Pow"),
        ("print(a)", "Expr"),
        ("b = (c := a)", "NamedExpr"),
        ("b = lambda: a", "Lambda"),
        ("b = [i for i in a]", "ListComp"),
        ("b = {i for i in a}", "SetComp"),
        ("b = {i: i for i in a}", "DictComp"),
        ("b = bool(i for i in a)", "GeneratorExp"),
        ("b = f\"{a}\"", "JoinedStr"),
        ("b = \"text\"", "Str"),
        ("b = None", "None"),
        ("b = 1j", "Complex"),
        ("b = ...", "Ellipsis"),
        ("b = [a]", "List"),
        ("b = {a: a}", "Dict"),
        ("b = {a}", "Set"),
        ("b = a.real", "Attribute"),
        ("b = a[0:1]", "Slice"),
        ("b = (a)[0][0]", "Subscript"),
        ("b = bool(*a)", "Starred"),
        ("b = a.f()", "Call"),
        ("b = ~a", "UnaryOp"),
        ("b = a ** 2", "Pow"),
        ("b = a is a", "Compare"),
        ("b = 1 < a < 3", "Compare"),
        ("b = (1, 2) == a", "Tuple"),
        ("b = yield a", "Yield"),
    ];
    let inside = inside.map(|(line, kind)| {
        let source = format!("def f(a: int) -> int:\n    {line}\n    return a\n");
        (source, kind)
    });
    let top = top.map(|(source, kind)| (source.to_string(), kind));
    for (source, kind) in top.iter().chain(&inside) {
        assert_eq!(
            xpile_core::not_carried(source),
            Some(format!("`{kind}`")),
            "{source}"
        );
        let (code, text) = run_on("kinds5", source, &["transpile", "--target", "ruchy5"]);
        assert_eq!(code, Some(1), "{source}\n{text}");
    }
    let broken = xpile_core::not_carried("def f(:\n");
    assert_eq!(broken.as_deref(), Some("a source that does not parse"));
}

#[test]
fn a_loop_outside_the_written_forms_is_refused() {
    for (lines, what) in [
        ("for i in a:\n        pass", "iterates a non-collection"),
        ("for i in abs(a):\n        pass", "`for name in range(...)`"),
        (
            "for i, j in range(a):\n        pass",
            "`for name in range(...)`",
        ),
        (
            "for i in range(a):\n        pass\n    else:\n        pass",
            "the `else` of a loop",
        ),
        (
            "while a > 3:\n        a = c",
            "`c`, which may have no value",
        ),
        (
            "for i in range(a):\n        c = i\n    a = c",
            "`c`, which may have no value",
        ),
        ("range = 3", "the name `range`"),
        ("for i in range(a, 0, -2):\n        pass", "the step -2"),
        ("while a > 3:\n        return 1", "`Return`"),
    ] {
        let source = format!("def f(a: int) -> int:\n    {lines}\n    return a\n");
        // The reader refuses some of these before this check, in its own words.
        match xpile_core::not_carried(&source) {
            Some(why) => {
                assert!(why.contains(what), "{source}: {why}");
                refused(&source, "");
            }
            None => refused(&source, what),
        }
    }
}

#[test]
fn at_least_700_files_are_written() {
    let written = each_written("count", "ruchy", |_| ()).len();
    assert!(written >= 700, "only {written} files written");
}
