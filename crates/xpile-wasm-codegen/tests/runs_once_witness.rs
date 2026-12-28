//! An operand runs once on WASM, as in CPython, or the program is refused
//! (paiml/xpile#2127). A concatenation reads each operand three times, and
//! `d.get(k, default)` reads the key twice and the default on a miss only.

mod dict_order;

use dict_order::{emit, runs_as_python};

const HELPERS: &str = "def take(xs: list[int]) -> int:\n    return xs.pop()\n\ndef pass_on(xs: list[int]) -> int:\n    ys = xs\n    return take(ys)\n\ndef word(xs: list[int]) -> str:\n    return \"a\" if xs.pop() == 3 else \"bb\"\n\ndef build(n: int) -> str:\n    own: list[int] = [n]\n    own.append(n + 1)\n    return str(take(own))\n\n";

fn program(rest: &str) -> String {
    format!(
        "{HELPERS}def f() -> int:\n    xs: list[int] = [1, 2, 3, 1, 2, 3]\n    d: dict[int, int] = {{1: 2, 2: 3}}\n    s: str = \"\"\n    r: int = 0\n    z: int = 0\n{rest}    return r * 1000 + len(xs) * 100 + len(s) * 10 + len(d)\n"
    )
}

fn runs(rest: &str) {
    let src = program(rest);
    if xpile_wasm_codegen::wasm_runtime_available() {
        runs_as_python(&src, "f");
    } else {
        eprintln!("SKIPPED the run: no WABT on this machine");
        emit(&src).unwrap_or_else(|e| panic!("refused: {e}\n{src}"));
    }
}

#[test]
fn an_operand_that_changes_a_value_is_refused_by_name() {
    for (rest, form) in [
        ("    s = \"x\" + word(xs)\n", "string concatenation"),
        ("    s = f\"<{take(xs)}>\"\n", "string concatenation"),
        ("    s = \"x\" + str(pass_on(xs))\n", "string concatenation"),
        ("    s = \"x\" + str(xs.pop())\n", "string concatenation"),
        (
            "    e: dict[int, str] = {1: \"b\"}\n    s = str(len(e)) + e.setdefault(2, \"c\")\n",
            "string concatenation",
        ),
        ("    r = d.get(take(xs), 7)\n", "`d.get(k, default)`"),
        ("    r = d.get(1, xs.pop())\n", "`d.get(k, default)`"),
        ("    r = d.pop(xs.pop(), 9)\n", "`d.pop(k, default)`"),
        (
            "    r = d.setdefault(1, take(xs))\n",
            "`d.setdefault(k, default)`",
        ),
    ] {
        let err = emit(&program(rest)).expect_err(rest);
        assert!(
            err.contains(form) && err.contains("bind its value to a name first"),
            "{rest}: {err}"
        );
    }
}

/// The advice of the refusal works, and so does a function that changes only a
/// list of its own.
#[test]
fn a_name_for_the_value_is_accepted() {
    for rest in [
        "    w: str = word(xs)\n    s = \"x\" + w\n",
        "    n: int = take(xs)\n    r = d.get(n, 7)\n",
        "    n: int = xs.pop()\n    r = d.pop(n, 9)\n",
        "    s = \"x\" + build(4) + build(5)\n",
        "    r = take(xs) + pass_on(xs) * 10\n",
        "    r = d.get(1, r + 1) + d.get(5, r + 1)\n",
        "    e: dict[int, str] = {1: \"b\"}\n    s = \"x\" + e.setdefault(2, \"c\") + e.setdefault(2, \"dd\")\n    r = len(e)\n",
    ] {
        runs(rest);
    }
}

/// Python runs the default also when the key is there.
#[test]
fn a_default_that_stops_the_program_stops_it() {
    for rest in [
        "    r = d.get(1, 5 // z)\n",
        "    r = d.pop(1, xs[9])\n",
        "    r = d.setdefault(1, xs[9])\n",
        "    e: dict[str, str] = {\"a\": \"b\"}\n    s = e.get(\"a\", \"abc\"[z + 7])\n",
    ] {
        runs(rest);
    }
}
