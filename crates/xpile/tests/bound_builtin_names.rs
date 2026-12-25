//! #2484: each program here is refused by the name it binds, or its `f()`,
//! compiled for the `rust` target, gives what CPython gives.

use std::path::Path;
use std::process::Command;

const NAMES: &str = "round bool int float str len abs min max sum ord chr pow sorted isinstance";

/// Ways a program binds `$` for itself; each program then calls it.
const CALLED: &[&str] = &[
    "def $(a: int) -> int:\n    return a + 100\ndef f() -> int:\n    return $(5)\n",
    "def f() -> int:\n    return $(5)\ndef $(a: int) -> int:\n    return a + 100\n",
    "$ = 5\ndef f() -> int:\n    return $(1)\n",
    "from .ops import $\ndef f() -> int:\n    return $(5)\n",
    "from .ops import *\ndef f() -> int:\n    return $(5)\n",
    "def g($: int) -> int:\n return $(1)\ndef f() -> int:\n return g(5)\n",
    "def f() -> int:\n $ = 5\n return $(1)\n",
    "def f() -> int:\n for $ in [1]:\n  pass\n return $(1)\n",
    "def f() -> int:\n def $(a: int) -> int:\n  return a + 100\n return $(5)\n",
    "def f() -> int:\n g = lambda $: $(1)\n return g(5)\n",
    "def f() -> int:\n return [$(1) for $ in [5]][0]\n",
    "def f() -> int:\n try:\n  pass\n except Exception as $:\n  pass\n return $(1)\n",
    "def g() -> None:\n global $\n $ = 5\ndef f() -> int:\n g()\n return $(1)\n",
    "class C:\n def $(a: int) -> int:\n  return 77\n def h(a: int = $(1)) -> int:\n  return a\n",
    "def f[$]() -> int:\n return $(5)\n",
    "import $\ndef f() -> int:\n return $(1)\n",
    "def f() -> int:\n match 1:\n  case $:\n   pass\n return $(1)\n",
];

/// Other uses of `$`: as a decorator, as a base class and as a module.
const DECORATOR: &str = "def $(c: int) -> int:\n return c\n@$\nclass C:\n x: int\n";
const BASE: &str = "class $:\n pass\nclass C($):\n A = 1\ndef f() -> int:\n return C.A.value\n";
const OWN: &str = "class $:\n pi = 3\ndef f() -> float:\n return $.pi\n";
const STAR: &str = "from .ops import *\ndef f() -> float:\n return $.pi\n";
const PARAM: &str = "def g($: int) -> None:\n $.run([\"ls\"])\n";

/// Programs that use the builtin, each with what CPython's `f()` returns.
const BUILTIN: &[(&str, i64)] = &[
    ("def g() -> int:\n    abs = 5\n    return abs\ndef f() -> int:\n    return abs(-7) + g()\n", 12),
    ("def g(abs: int = abs(-3)) -> int:\n    return abs\ndef f() -> int:\n    return g()\n", 3),
    ("def f() -> int:\n    xs = [7, 8]\n    return [len for len in range(len(xs))][1]\n", 1),
    ("def f() -> int:\n    xs = [4]\n    return [max for max in [max(xs)]][0]\n", 4),
    ("class C:\n    def len(self) -> int:\n        return 9\ndef f() -> int:\n    return len([1, 2]) + C().len()\n", 11),
    // From here on each value is written by hand, with the Python rule it rests on.
    // 2 + 1: a parameter is local to its function, so `len` in `f` is the builtin (reference, "Resolution of names").
    ("def g(len: int) -> int:\n return len\ndef f() -> int:\n return g(2) + len([1])\n", 3),
    // 2: the names of a class block do not reach into its methods (reference, "Resolution of names").
    ("class C:\n def len(self) -> int:\n  return 9\n def h(self) -> int:\n  return len([1, 2])\ndef f() -> int:\n return C().h()\n", 2),
    // 1 + 2: a lambda's parameter is local to the lambda (reference, "Lambdas"), so the last `abs` is the builtin.
    ("def f() -> int:\n g = lambda abs: abs\n return g(1) + abs(-2)\n", 3),
    // 2: `import math` binds the name to that module (reference, "The import statement"), and 2 is the floor of 2.5.
    ("import math\ndef f() -> int:\n return math.floor(2.5)\n", 2),
    // 4: the name imported is the library's own `dataclass`, whose `__init__` stores the argument in `x`.
    ("from dataclasses import dataclass\n@dataclass\nclass C:\n x: int\ndef f() -> int:\n return C(4).x\n", 4),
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
    let other = [
        (DECORATOR, "dataclass"),
        (BASE, "Enum"),
        (OWN, "math"),
        (STAR, "math"),
    ];
    let other = other.into_iter().chain([(PARAM, "subprocess")]);
    let refused = other.map(|(p, n)| (p.replace('$', n), n));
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
