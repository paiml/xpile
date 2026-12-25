//! #2484: each program here is refused by the name it binds, or its `f()`,
//! compiled for the `rust` target, gives what CPython gives.

use std::path::Path;
use std::process::Command;

const NAMES: &str = "round bool int float str len abs min max sum ord chr pow sorted isinstance";

/// Ways a module binds `$` for itself; each program then calls it.
const CALLED: &[&str] = &[
    "def $(a: int) -> int:\n    return a + 100\ndef f() -> int:\n    return $(5)\n",
    "def f() -> int:\n    return $(5)\ndef $(a: int) -> int:\n    return a + 100\n",
    "$ = 5\ndef f() -> int:\n    return $(1)\n",
    "from .ops import $\ndef f() -> int:\n    return $(5)\n",
    "from .ops import *\ndef f() -> int:\n    return $(5)\n",
];

/// Other uses of `$`: as a decorator and as a base class.
const DECORATOR: &str = "def $(c: int) -> int:\n return c\n@$\nclass C:\n x: int\n";
const BASE: &str = "class $:\n pass\nclass C($):\n A = 1\ndef f() -> int:\n return C.A.value\n";

/// Programs that use the builtin, each with what CPython's `f()` returns.
const BUILTIN: &[(&str, i64)] = &[
    ("def g() -> int:\n    abs = 5\n    return abs\ndef f() -> int:\n    return abs(-7) + g()\n", 12),
    ("def g(abs: int = abs(-3)) -> int:\n    return abs\ndef f() -> int:\n    return g()\n", 3),
    ("def f() -> int:\n    xs = [7, 8]\n    return [len for len in range(len(xs))][1]\n", 1),
    ("def f() -> int:\n    xs = [4]\n    return [max for max in [max(xs)]][0]\n", 4),
    ("class C:\n    def len(self) -> int:\n        return 9\ndef f() -> int:\n    return len([1, 2]) + C().len()\n", 11),
];

/// The Rust written for `source`, or the refusal.
fn transpile(dir: &Path, source: &str) -> Result<String, String> {
    let py = dir.join("p.py");
    std::fs::write(&py, source).expect("write the program");
    let out = Command::new(env!("CARGO_BIN_EXE_xpile"))
        .args(["transpile", "--target", "rust"])
        .arg(&py)
        .output()
        .expect("run xpile");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let written = out.status.success().then(|| text(&out.stdout));
    written.ok_or_else(|| text(&out.stderr))
}

#[test]
fn a_bound_name_is_never_the_builtin() {
    let dir = std::env::temp_dir().join(format!("xpile-bound-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch");
    let called = NAMES
        .split_whitespace()
        .flat_map(|n| CALLED.iter().map(move |p| (p.replace('$', n), n)));
    let refused = [(DECORATOR, "dataclass"), (BASE, "Enum")].map(|(p, n)| (p.replace('$', n), n));
    let mut wrong = Vec::new();
    for (program, name) in called.chain(refused) {
        match transpile(&dir, &program) {
            Err(e) if e.contains(&format!("the name `{name}`, which the reader")) => {}
            other => wrong.push(format!("not refused by `{name}`: {program}{other:?}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let (rs, bin) = (dir.join("p.rs"), dir.join("p"));
    for (program, want) in BUILTIN {
        let rust = transpile(&dir, program).unwrap_or_else(|e| panic!("{program}{e}"));
        let main = "\nfn main() {\n    print!(\"{}\", f())\n}\n";
        std::fs::write(&rs, rust + main).expect("write rust");
        let built = Command::new("rustc")
            .args(["--edition=2021", "-o"])
            .args([&bin, &rs])
            .status();
        assert!(built.expect("run rustc").success(), "{program}");
        let ran = Command::new(&bin).output().expect("run the program");
        let got = String::from_utf8_lossy(&ran.stdout);
        assert_eq!(got, want.to_string(), "{program}");
    }
    std::fs::remove_dir_all(&dir).expect("clean up");
}
