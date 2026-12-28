//! XPILE-CRUX-001 — the known-answer gate on the RELEASED binary (xpile#2131).
//!
//! Every other witness in this crate runs the `xpile` built from this tree.
//! A release ships something else: the bytes `cargo install xpile` produces
//! from crates.io. This gate runs THAT binary, named by `XPILE_BIN`, against
//! a pinned known answer:
//!
//! 1. `$XPILE_BIN --version` must print `xpile <XPILE_CRUX_VERSION>` (default:
//!    this crate's version);
//! 2. the three published examples (`examples/{factorial,gcd,word_count}.py`,
//!    the files the README tells a reader to transpile), plus a fixed
//!    `main()` driver, are transpiled with `--emit-crate`, built with
//!    `cargo`, and run;
//! 3. the program's stdout must equal [`KNOWN_ANSWER`] byte for byte, AND
//!    `python3` running the same source must print the same bytes.
//!
//! 4. each program in [`GONE`] gave a wrong answer in a release before 0.1.621:
//!    the binary must refuse it, or its output must stop;
//! 5. [`ALIAS`], where one list has two names and changes, must be refused with
//!    the names and the change in the message;
//! 6. [`LIFT`] goes from Python to WAT, and that WAT to Rust. The Rust must run
//!    to [`LIFTED`], as `python3` does.
//!
//! Three-way, because each pair alone can be satisfied wrongly: a pinned table
//! alone could be wrong about Python, and a python3 comparison alone would pass
//! if both sides drifted together (e.g. an example edited to something
//! trivial).
//!
//! ```console
//! $ cargo install xpile --version 0.1.618 --locked --root /tmp/x
//! $ XPILE_BIN=/tmp/x/bin/xpile XPILE_CRUX_VERSION=0.1.618 \
//!     cargo test -p xpile --test released_binary_crux -- --ignored
//! ```
//!
//! ## Positive controls (each must go RED)
//!
//! - `XPILE_CRUX_SELF_TEST=flip` flips one line of the pinned answer.
//! - `XPILE_CRUX_SELF_TEST=old` puts back one answer that 0.1.620 gave.
//! - `XPILE_BIN=/bin/echo` is a stub binary: GNU echo answers `--version`
//!   with `echo (GNU coreutils) …`, which is not the expected version.
//!
//! The comparison logic is also exercised by the ordinary (non-ignored) tests
//! at the bottom, so a refactor that makes it vacuous reds in `workspace-test`
//! without anyone installing anything.
//!
//! `#[ignore]` because it needs an installed binary, `python3`, `cargo` and
//! the crates.io index. It never skips once asked to run: an unset
//! `XPILE_BIN` or a missing tool is a panic, not a pass.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What the driver prints, verified against CPython 3 on 2026-09-23.
/// `gcd(-7, 3) == 1` pins Python floor-mod: with Rust's truncating `%` the
/// same loop returns -1. (`gcd(-48, 18)` looks like it would, and does not:
/// both semantics reach 6.)
const KNOWN_ANSWER: &str = "\
2432902008176640000
21
1
the 3
cat 1
and 2
hat 1
bat 1
3002399751580331.0
a0,a1,a2,
[]
3
(1, 'b', 2, 3)
3.0
2 [1, 2] ([1, 2], 0)
2
2 3
2.0
[1, 2, 3]
";

/// The `XPILE_CRUX_SELF_TEST=flip` control: replace this line of the pinned
/// answer with a wrong one.
const FLIP: (&str, &str) = ("2432902008176640000\n", "2432902008176640001\n");

/// The `XPILE_CRUX_SELF_TEST=old` control: what 0.1.621 printed for
/// `xs.count(ys.pop())` and the length of `ys`, which it ran once for each element.
const OLD: (&str, &str) = ("2 3\n", "1 1\n");

/// Appended to the concatenated examples: a `main()` that calls into each
/// example (`gcd` twice, the second call to pin floor-mod) and prints the
/// results, so the emitted crate is a runnable binary.
const DRIVER: &str = r#"

def main() -> None:
    print(factorial(20))
    print(gcd(1071, 462))
    print(gcd(-7, 3))
    for word, n in word_count("the cat and the hat and the bat").items():
        print(word, n)
    fixed_in_0_1_621()
    fixed_in_0_1_622()
"#;

/// One line of output for each fault that 0.1.621 fixed: a division rounded once,
/// a file written in a loop, a file opened and not written, `int` of a digit that
/// is not ASCII, the text of a long tuple key, `math.fabs`, a value used again
/// after it was given away, and a name read after its loop.
const FIXED: &str = r#"
import math


def size(xs: list[int]) -> int:
    return len(xs)


def fixed_in_0_1_621() -> None:
    print(9007199254740993 / 3)
    with open("crux.txt", "w") as f:
        for i in range(3):
            f.write(f"a{i},")
    with open("crux.txt") as f:
        print(f.read())
    with open("crux.txt", "w") as f:
        if size([1]) > 5:
            f.write("never")
    print(open("crux.txt").readlines())
    print(int("\u0663"))
    seen: dict[tuple[int, str, int, int], int] = {(0, "a", 0, 0): 1}
    try:
        print(seen[(1, "b", 2, 3)])
    except KeyError as e:
        print(e)
    print(math.fabs(-3))
    v = [1, 2]
    pair = (v, 0)
    print(size(v), v, pair)
    for last in range(3):
        pass
    print(last)
"#;

/// One line for each fault that 0.1.622 fixed: an operand that ran more than once,
/// a division that ran its right side first, and an assignment that ran it last.
const FIXED_622: &str = r#"

def fixed_in_0_1_622() -> None:
    xs = [2, 2, 3]
    ys = [9, 8, 7, 2]
    n = xs.count(ys.pop())
    print(n, len(ys))
    fs = [1.0, 2.0, 4.0]
    q = fs.pop() / fs.pop()
    print(q)
    ws = [1, 2, 7, 3]
    ws[len(ws) - 1] = ws.pop()
    print(ws)
"#;

/// One list under two names, and a change.
const ALIAS: &str = "def main() -> None:\n    a = [1]\n    b = a\n    b.append(2)\n    print(a)\n";

/// A program that the WAT backend writes and the WAT frontend reads back.
const LIFT: &str = r#"
def backwards(s: str) -> str:
    t: str = ""
    i: int = 0
    while i < len(s):
        t = s[i] + t
        i = i + 1
    return t


def answer() -> int:
    xs: list[int] = [5, 3]
    xs.append(8)
    xs[0] = -7
    r: int = 0
    for x in xs:
        r = r * 10 + x // 2
    if backwards("héllo") == "olléh":
        r = r + 1000
    return r + len(backwards("héllo"))
"#;

const LIFTED: &str = "619\n";

/// What must become of a program that once ran to a wrong answer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Now {
    Refused,
    Stops,
}

/// Programs that printed something else than CPython before 0.1.621.
const GONE: [(&str, Now, &str); 5] = [
    (
        "a list inside a list, under two names",
        Now::Refused,
        "def main() -> None:\n    rows = [[1], [2]]\n    h = rows[0]\n    rows[0].append(9)\n    print(h)\n",
    ),
    (
        "a nested function that returns its parameter",
        Now::Refused,
        "def main() -> None:\n    v = [1]\n\n    def f(x: list[int]) -> list[int]:\n        return x\n\n    w = f(v)\n    w.append(2)\n    print(v)\n",
    ),
    (
        "an int printed from a place typed float",
        Now::Refused,
        "def f(x: float) -> float:\n    return x * 2\n\n\ndef main() -> None:\n    print(f(3))\n",
    ),
    (
        "a str plus an int",
        Now::Refused,
        "def main() -> None:\n    print(\"a\" + 1)\n",
    ),
    (
        "the sum of no floats",
        Now::Stops,
        "def main() -> None:\n    xs: list[float] = []\n    print(sum(xs))\n",
    ),
];

const EXAMPLES: [&str; 3] = [
    "examples/factorial.py",
    "examples/gcd.py",
    "examples/word_count.py",
];

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

/// `Ok` when `stdout` of `xpile --version` names exactly `expected`.
fn check_version(stdout: &str, expected: &str) -> Result<(), String> {
    let first = stdout.lines().next().unwrap_or("").trim();
    if first == format!("xpile {expected}") {
        Ok(())
    } else {
        Err(format!(
            "`--version` printed {first:?}, expected \"xpile {expected}\""
        ))
    }
}

/// `Ok` when the transpiled program, CPython and the pinned table all agree.
fn check_answers(known: &str, python: &str, xpile: &str) -> Result<(), String> {
    let mut errs = Vec::new();
    if python != known {
        errs.push(format!(
            "python3 disagrees with the pinned answer:\n--- pinned\n{known}--- python3\n{python}"
        ));
    }
    if xpile != known {
        errs.push(format!(
            "the transpiled program disagrees with the pinned answer:\n--- pinned\n{known}--- xpile\n{xpile}"
        ));
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.join("\n"))
    }
}

/// The pinned answer, with one wrong line under a self-test.
fn known_answer() -> String {
    match std::env::var("XPILE_CRUX_SELF_TEST").as_deref() {
        Ok("flip") => KNOWN_ANSWER.replacen(FLIP.0, FLIP.1, 1),
        Ok("old") => KNOWN_ANSWER.replacen(OLD.0, OLD.1, 1),
        Ok(other) => panic!("XPILE_CRUX_SELF_TEST={other:?}: the controls are `flip` and `old`"),
        Err(_) => KNOWN_ANSWER.to_string(),
    }
}

fn run(cmd: &mut Command, what: &str) -> String {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("XPILE-CRUX-001: could not start {what}: {e}"));
    assert!(
        out.status.success(),
        "XPILE-CRUX-001: {what} failed ({}):\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 stdout")
}

/// `Ok` when the binary refuses the program, or its output stops, as wanted.
fn gone(bin: &str, scratch: &Path, now: Now, source: &str) -> Result<(), String> {
    let (py, krate) = (scratch.join("gone.py"), scratch.join("gone"));
    let _ = fs::remove_dir_all(&krate);
    fs::write(&py, source).expect("write gone.py");
    let mut transpile = Command::new(bin);
    transpile
        .arg("transpile")
        .arg(&py)
        .arg("--emit-crate")
        .arg(&krate);
    let out = transpile.output().expect("start xpile");
    if now == Now::Refused {
        return refused(out.status.code(), &String::from_utf8_lossy(&out.stderr));
    }
    if !out.status.success() {
        return Err("refused; it was accepted when this was written".into());
    }
    let target = scratch.join("target");
    let cargo = |what: &str| {
        let mut c = Command::new("cargo");
        c.args([what, "--quiet", "--release"]).current_dir(&krate);
        c.env("CARGO_TARGET_DIR", &target)
            .output()
            .expect("start cargo")
    };
    if !cargo("build").status.success() {
        return Err("the output does not compile".into());
    }
    let ran = cargo("run");
    if ran.status.success() || !ran.stdout.is_empty() {
        let text = String::from_utf8_lossy(&ran.stdout).into_owned();
        return Err(format!("the output runs on and prints {text:?}"));
    }
    Ok(())
}

/// `Ok` when [`ALIAS`] is refused, with both names and the change.
fn alias(bin: &str, scratch: &Path) -> Result<(), String> {
    let py = scratch.join("alias.py");
    fs::write(&py, ALIAS).expect("write alias.py");
    let out = Command::new(bin).arg("transpile").arg(&py).output();
    let out = out.expect("start xpile");
    let why = String::from_utf8_lossy(&out.stderr);
    refused(out.status.code(), &why)?;
    match ["`a`", "`b`", "`b.append(...)`"]
        .iter()
        .find(|w| !why.contains(**w))
    {
        Some(missing) => Err(format!("the refusal of an alias lacks {missing}: {why}")),
        None => Ok(()),
    }
}

/// `Ok` when the lifted program and CPython both give [`LIFTED`].
fn lifted(bin: &str, scratch: &Path) -> Result<(), String> {
    let transpile = |file: &Path, target: &str| {
        let mut c = Command::new(bin);
        c.arg("transpile").arg(file).args(["--target", target]);
        run(&mut c, &format!("xpile transpile --target {target}"))
    };
    let (py, wat) = (scratch.join("lift.py"), scratch.join("lift.wat"));
    let (rs, exe) = (scratch.join("lift.rs"), scratch.join("lift"));
    fs::write(&py, LIFT).expect("write lift.py");
    fs::write(&wat, transpile(&py, "wasm")).expect("write lift.wat");
    let mut rust = transpile(&wat, "rust");
    rust.push_str("\nfn main() { println!(\"{}\", answer()); }\n");
    fs::write(&rs, rust).expect("write lift.rs");
    let mut rustc = Command::new("rustc");
    rustc.args(["--edition", "2021", "-o"]).arg(&exe).arg(&rs);
    run(&mut rustc, "rustc (lifted program)");
    let source = format!("{LIFT}\nprint(answer())\n");
    let python = run(Command::new("python3").arg("-c").arg(source), "python3");
    check_answers(
        LIFTED,
        &python,
        &run(&mut Command::new(&exe), "the lifted program"),
    )
}

/// Exit 1 with a reason is a refusal. A crash is not.
fn refused(code: Option<i32>, stderr: &str) -> Result<(), String> {
    match code {
        Some(1) if stderr.contains("lowering error") => Ok(()),
        _ => Err(format!("not refused (exit {code:?}): {stderr}")),
    }
}

#[test]
#[ignore = "needs an installed release binary in XPILE_BIN, python3 and cargo"]
fn released_binary_matches_the_known_answer() {
    let bin = std::env::var("XPILE_BIN").unwrap_or_else(|_| {
        panic!(
            "XPILE-CRUX-001: set XPILE_BIN to the installed release binary \
             (`cargo install xpile --version <X> --locked --root <dir>`). This \
             gate does not fall back to the tree's own build."
        )
    });
    let expected =
        std::env::var("XPILE_CRUX_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());

    let version = run(Command::new(&bin).arg("--version"), "xpile --version");
    if let Err(e) = check_version(&version, &expected) {
        panic!("XPILE-CRUX-001: {bin}: {e}");
    }

    let scratch = std::env::temp_dir().join(format!("xpile-crux-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).expect("create scratch dir");

    let mut source = String::new();
    for ex in EXAMPLES {
        source.push_str(&fs::read_to_string(workspace_root().join(ex)).expect("read example"));
        source.push('\n');
    }
    source.push_str(FIXED);
    source.push_str(FIXED_622);
    source.push_str(DRIVER);
    let py = scratch.join("crux.py");
    fs::write(&py, &source).expect("write crux.py");

    let python = run(
        Command::new("python3")
            .arg("-c")
            .arg(format!(
                "import runpy; runpy.run_path({:?})['main']()",
                py.display().to_string()
            ))
            .current_dir(&scratch),
        "python3",
    );

    let krate = scratch.join("crate");
    run(
        Command::new(&bin)
            .arg("transpile")
            .arg(&py)
            .arg("--emit-crate")
            .arg(&krate),
        "xpile transpile --emit-crate",
    );
    let xpile = run(
        Command::new("cargo")
            .args(["run", "--quiet", "--release"])
            .current_dir(&krate)
            .env("CARGO_TARGET_DIR", scratch.join("target")),
        "cargo run (emitted crate)",
    );

    let mut result = check_answers(&known_answer(), &python, &xpile);
    for (name, now, source) in GONE {
        if result.is_err() {
            break;
        }
        result = gone(&bin, &scratch, now, source).map_err(|e| format!("{name}: {e}"));
    }
    let result = result
        .and_then(|()| alias(&bin, &scratch))
        .and_then(|()| lifted(&bin, &scratch));
    let _ = fs::remove_dir_all(&scratch);
    if let Err(e) = result {
        panic!("XPILE-CRUX-001 ({bin}, {expected}): {e}");
    }
    eprintln!("XPILE-CRUX-001: {bin} ({expected}) matches the known answer and CPython");
}

// ── The comparison logic, exercised without an installed binary ──────────

#[test]
fn the_version_check_rejects_a_stub_and_a_wrong_version() {
    assert!(check_version("xpile 0.1.618\n", "0.1.618").is_ok());
    assert!(check_version("xpile 0.1.617\n", "0.1.618").is_err());
    // What `XPILE_BIN=/bin/echo` printed for `--version` (GNU coreutils).
    assert!(check_version("echo (GNU coreutils) 8.32\n", "0.1.618").is_err());
    assert!(check_version("--version\n", "0.1.618").is_err());
    assert!(check_version("", "0.1.618").is_err());
}

#[test]
fn the_answer_check_rejects_each_single_side_drift() {
    let k = KNOWN_ANSWER;
    assert!(check_answers(k, k, k).is_ok());
    let flipped = k.replacen("21\n", "22\n", 1);
    assert!(check_answers(k, &flipped, k).is_err(), "python drift");
    assert!(check_answers(k, k, &flipped).is_err(), "xpile drift");
    // Both drifting together still disagrees with the pinned table.
    assert!(check_answers(k, &flipped, &flipped).is_err(), "joint drift");
}

#[test]
fn each_control_changes_the_pinned_answer() {
    for (name, control) in [("flip", FLIP), ("old", OLD)] {
        assert!(
            KNOWN_ANSWER.contains(control.0) && control.0 != control.1,
            "the control no longer matches a line of the pinned answer, so \
             XPILE_CRUX_SELF_TEST={name} would be a no-op"
        );
    }
}

#[test]
fn a_crash_or_an_accepted_program_is_not_a_refusal() {
    assert!(refused(Some(1), "lowering error: no").is_ok());
    assert!(refused(Some(0), "").is_err());
    assert!(refused(Some(101), "lowering error: a panic").is_err());
    assert!(refused(None, "").is_err());
}
