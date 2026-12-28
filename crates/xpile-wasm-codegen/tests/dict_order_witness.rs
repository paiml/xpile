//! A dict iterates in the order of insertion after a removal and a new insert,
//! as in CPython (paiml/xpile#2127). Every program runs under WABT and python3.

mod dict_order;

use dict_order::{emit, runs_as_python};

/// `f()` of `src` gives the same int on WASM as in CPython, or stops in both.
fn runs(src: &str) {
    if xpile_wasm_codegen::wasm_runtime_available() {
        runs_as_python(src, "f");
    } else {
        eprintln!("SKIPPED the run: no WABT on this machine");
        emit(src).unwrap_or_else(|e| panic!("refused: {e}\n{src}"));
    }
}

const START: &str =
    "def f() -> int:\n    d: dict[int, int] = {3: 1, 1: 2, 2: 3, 7: 4}\n    r: int = 0\n";

fn on_start(rest: &str) -> String {
    format!("{START}{rest}    return r\n")
}

#[test]
fn a_removed_key_comes_back_last() {
    for rest in [
        "    del d[1]\n    d[1] = 9\n    for k in d:\n        r = r * 10 + k\n",
        "    r = d.pop(3)\n    d[3] = 9\n    for k, v in d.items():\n        r = r * 100 + k * 10 + v\n",
        "    del d[2]\n    d[2] = 9\n    for v in d.values():\n        r = r * 10 + v\n",
        "    d.clear()\n    d[8] = 1\n    d[5] = 2\n    for k in d.keys():\n        r = r * 10 + k\n",
        "    del d[7]\n    r = d.setdefault(7, 5)\n    for k in d:\n        for j in d:\n            r = (r * 7 + k * 10 + j) % 100003\n",
    ] {
        runs(&on_start(rest));
    }
    runs(
        "def f() -> int:\n    d: dict[str, int] = {\"a\": 1, \"bb\": 2, \"ccc\": 3}\n    del d[\"a\"]\n    d[\"dddd\"] = 4\n    d[\"a\"] = 5\n    r: int = 0\n    for k in d:\n        r = r * 100 + len(k) * 10 + d[k]\n    return r\n");
}

/// A change of size during the loop stops the program, as `RuntimeError` does.
/// The last step counts too, and a `break` right after the change does not stop.
#[test]
fn a_change_of_size_during_the_loop_stops() {
    for rest in [
        "    for k in d:\n        r = r + 1\n        d[k + 10] = 1\n",
        "    for k, v in d.items():\n        r = r + v\n        d[k + 10] = 1\n",
        "    for k in d:\n        r = r + 1\n        if k == 7:\n            del d[3]\n",
        "    for v in d.values():\n        r = r + v\n        if v == 2:\n            r = r + d.pop(3)\n",
        "    for k in d:\n        r = r * 10 + k\n        if k == 1:\n            del d[k]\n            break\n",
        "    for k in d:\n        r = r * 10 + k\n        d[k] = r\n    for v in d.values():\n        r = r + v\n",
    ] {
        runs(&on_start(rest));
    }
}

/// The size alone does not show these changes, so they are refused.
#[test]
fn a_hidden_change_during_the_loop_is_refused() {
    let helpers = "def drop(d: dict[int, int]) -> int:\n    del d[3]\n    return 1\n\ndef pass_on(d: dict[int, int]) -> int:\n    return drop(d)\n\ndef look(d: dict[int, int], k: int) -> int:\n    return d[k] * 2\n\n";
    for (step, why) in [
        ("        r = r + drop(d)\n", "a function that changes it"),
        ("        r = r + pass_on(d)\n", "a function that changes it"),
        (
            "        del d[k]\n        d[k] = 1\n        r = r + 1\n        if r > 9:\n            break\n",
            "both adds and removes keys",
        ),
    ] {
        let src = format!("{helpers}{}", on_start(&format!("    for k in d:\n{step}")));
        let err = emit(&src).expect_err("a hidden change");
        assert!(err.contains(why), "expected `{why}`, got: {err}");
    }
    let reads = "    for k in d:\n        r = r * 10 + look(d, k)\n";
    runs(&format!("{helpers}{}", on_start(reads)));
}

/// Random removals and inserts; the fold depends on the order of every entry.
#[test]
fn random_changes_keep_the_order() {
    let mut seed: u64 = 0x2127;
    let mut next = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    for _ in 0..12 {
        let mut body = String::new();
        for _ in 0..40 {
            let (k, v) = (next(12), next(90));
            body += &match next(5) {
                0 => format!("    if {k} in d:\n        del d[{k}]\n"),
                1 => format!("    r = r + d.pop({k}, 0)\n"),
                2 => format!("    r = r + d.setdefault({k}, {v})\n"),
                _ => format!("    d[{k}] = {v}\n"),
            };
        }
        body += "    for k, v in d.items():\n        r = (r * 131 + k * 97 + v) % 1000003\n";
        body +=
            "    ks: list[int] = list(d)\n    for k in ks:\n        r = (r * 13 + k) % 1000003\n";
        runs(&on_start(&body));
    }
}
