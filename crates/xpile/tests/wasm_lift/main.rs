//! The lift of the WAT that xpile writes, with lists, strings and dicts in memory
//! (PMAT-952, paiml/xpile#2127). Each Python program goes to WAT, and that WAT
//! goes back to WAT and to Rust. Every form runs and must agree with python3.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROGRAMS: &str = include_str!("programs.py");

fn programs() -> Vec<(&'static str, &'static str)> {
    let found: Vec<_> = PROGRAMS
        .split("# name: ")
        .skip(1)
        .map(|p| p.split_once('\n').expect("a name, then a program"))
        .collect();
    assert_eq!(found.len(), 12);
    found
}

fn work(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xpile-lift-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("work dir");
    dir
}

fn transpile(input: &Path, target: &str) -> Result<String, String> {
    let out = run(Command::new(env!("CARGO_BIN_EXE_xpile"))
        .arg("transpile")
        .arg(input)
        .args(["--target", target]));
    match out.status.success() {
        true => Ok(String::from_utf8(out.stdout).expect("utf-8")),
        false => Err(String::from_utf8_lossy(&out.stderr).into_owned()),
    }
}

fn run(c: &mut Command) -> Output {
    c.output().unwrap_or_else(|e| panic!("{c:?}: {e}"))
}

fn have_wabt() -> bool {
    let found = ["wat2wasm", "wasm-interp"]
        .iter()
        .all(|tool| Command::new(tool).arg("--version").output().is_ok());
    if !found {
        eprintln!("SKIPPED: no WABT on this machine");
    }
    found
}

/// Each `name() => value` of the module at `wat`; `None` if it is not valid WAT,
/// or does not end in two seconds.
fn results(wat: &Path) -> Option<Vec<String>> {
    let binary = wat.with_extension("wasm");
    let built = run(Command::new("wat2wasm").arg(wat).arg("-o").arg(&binary));
    if !built.status.success() {
        return None;
    }
    let out = run(Command::new("timeout")
        .args(["2", "wasm-interp", "--run-all-exports"])
        .arg(&binary));
    if out.status.code() == Some(124) {
        return None;
    }
    let shown = String::from_utf8_lossy(&out.stdout).into_owned();
    Some(shown.lines().map(str::to_string).collect())
}

/// The value of `f()` as python3 prints it; `None` if it raises.
fn python(src: &str) -> Option<String> {
    let out = run(Command::new("python3")
        .arg("-c")
        .arg(format!("{src}\nprint(f())\n")));
    let shown = String::from_utf8_lossy(&out.stdout).trim().to_string();
    out.status.success().then_some(shown)
}

/// The arguments that give rustc the `indexmap` that Cargo built for the tests.
fn indexmap() -> Vec<String> {
    let deps = std::env::current_exe().expect("the test");
    let deps = deps.parent().expect("deps");
    let newest = std::fs::read_dir(deps)
        .expect("deps")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("libindexmap-") && name.ends_with(".rlib")
        })
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        .expect("indexmap is a dependency of the tests");
    vec![
        "--extern".into(),
        format!("indexmap={}", newest.display()),
        "-L".into(),
        deps.display().to_string(),
    ]
}

fn rust(dir: &Path, src: &str) -> Option<String> {
    let (file, binary) = (dir.join("m.rs"), dir.join("m"));
    let form = if src.contains("fn f() -> String") {
        "{}"
    } else {
        "{:?}"
    };
    let main = format!("fn main() {{ println!(\"{form}\", f()); }}\n");
    std::fs::write(&file, format!("{src}\n{main}")).expect("write");
    let built = run(Command::new("rustc")
        .args(["--edition", "2021", "-A", "warnings", "-o"])
        .arg(&binary)
        .args(indexmap())
        .arg(&file));
    assert!(
        built.status.success(),
        "rustc: {}\n{src}",
        String::from_utf8_lossy(&built.stderr)
    );
    let out = run(&mut Command::new(&binary));
    let shown = String::from_utf8_lossy(&out.stdout).trim().to_string();
    out.status.success().then_some(shown)
}

#[test]
fn each_lifted_program_runs_as_its_source() {
    let wabt = have_wabt();
    let mut run_as_wasm = 0;
    for (name, src) in programs() {
        let dir = work(name);
        let (py, wat, again) = (dir.join("p.py"), dir.join("p.wat"), dir.join("again.wat"));
        std::fs::write(&py, src).expect("write");
        let want = python(src);
        assert_eq!(want.is_none(), name.ends_with("_error"), "{name}: {want:?}");

        let first = transpile(&py, "wasm").expect("the backend writes it");
        std::fs::write(&wat, &first).expect("write");
        let second = transpile(&wat, "wasm").unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(first, second, "{name}: the lift changed the module");

        let lifted = transpile(&wat, "rust").unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            rust(&dir, &lifted),
            want,
            "{name}: Rust differs from python3"
        );
        // A text is an address in the output of `wasm-interp`; its module is the
        // one that the backend wrote.
        if wabt && !src.contains("def f() -> str") {
            std::fs::write(&again, &second).expect("write");
            let shown = results(&again).expect("valid WAT");
            let of_f = shown.iter().find_map(|l| l.strip_prefix("f() => "));
            let value = of_f.and_then(|v| match v.split_once(':') {
                Some(("i64", v)) => Some(v.to_string()),
                Some(("f64", v)) => Some(format!("{:?}", v.parse::<f64>().expect("a float"))),
                _ => None,
            });
            assert_eq!(
                value, want,
                "{name}: WASM differs from python3 in {shown:?}"
            );
            run_as_wasm += 1;
        }
    }
    assert_eq!(run_as_wasm, if wabt { 11 } else { 0 });
}

fn lift(tag: &str, body: &str, target: &str) -> Result<String, String> {
    let dir = work(tag);
    let wat = dir.join("p.wat");
    std::fs::write(&wat, body).expect("write");
    transpile(&wat, target)
}

/// A read that waits on the stack while a statement writes its name. The lift of
/// 0.1.621 gave the new value.
#[test]
fn a_read_before_a_write_is_not_moved_after_it() {
    let wat = "(module\n (func $g (param $x i64) (result i64) (local $y i64)\n  i64.const 1\n  local.set $y\n  local.get $y\n  local.get $x\n  i64.const 0\n  i64.gt_s\n  if\n   i64.const 9\n   local.set $y\n  end\n )\n (export \"g\" (func $g))\n)\n";
    for target in ["rust", "wasm"] {
        let why = lift("order", wat, target).expect_err("refused");
        assert!(why.contains("wait on the stack"), "{why}");
    }
}

/// A type that nothing shows is refused by the name of the value.
#[test]
fn an_i32_that_shows_no_type_is_refused() {
    let same = "(module\n (func $g (param $u i32) (result i32)\n  local.get $u\n )\n (export \"g\" (func $g))\n)\n";
    let why = lift("same", same, "rust").expect_err("refused");
    assert!(
        why.contains("`u` of `g`") && why.contains("does not guess"),
        "{why}"
    );

    let py = work("empty").join("p.py");
    std::fs::write(
        &py,
        "def f() -> int:\n    xs: list[int] = []\n    return len(xs)\n",
    )
    .unwrap();
    let wat = transpile(&py, "wasm").expect("the backend writes it");
    let why = lift("empty", &wat, "rust").expect_err("refused");
    assert!(
        why.contains("`xs` of `f`") && why.contains("its elements"),
        "{why}"
    );
}

/// A list is one object under two names. Rust would copy it, so a change that the
/// other name sees is refused; WASM keeps the one object.
#[test]
fn a_change_through_a_call_is_refused_on_rust() {
    let py = work("shared").join("p.py");
    let src = "def g(xs: list[int]) -> int:\n    xs[0] = 9\n    return 1\n\ndef f() -> int:\n    xs: list[int] = [1, 2]\n    a: int = g(xs)\n    return a + xs[0]\n";
    std::fs::write(&py, src).unwrap();
    let wat = transpile(&py, "wasm").expect("the backend writes it");
    assert_eq!(lift("shared", &wat, "wasm").expect("one object"), wat);
    let why = lift("shared", &wat, "rust").expect_err("refused");
    assert!(why.contains("after `g` changed"), "{why}");
}

/// Change one line of a module. The lift refuses the new module, or gives one
/// that runs to the same results.
#[test]
fn a_changed_module_is_refused_or_keeps_its_results() {
    if !have_wabt() {
        return;
    }
    let counts: Vec<(usize, usize)> = std::thread::scope(|scope| {
        let work: Vec<_> = programs()
            .into_iter()
            .zip(1..)
            .map(|((name, src), seed)| scope.spawn(move || change_lines(name, src, seed)))
            .collect();
        work.into_iter()
            .map(|w| w.join().expect("no difference"))
            .collect()
    });
    let same: usize = counts.iter().map(|c| c.0).sum();
    let refused: usize = counts.iter().map(|c| c.1).sum();
    eprintln!("changed modules: {same} keep their results, {refused} are refused");
    assert!(same > 40 && refused > 40, "too few: {same} and {refused}");
}

/// Changed modules for each program.
const CHANGES: usize = 60;

/// The number of changed modules that the lift keeps, and that it refuses.
fn change_lines(name: &str, src: &str, mut seed: u64) -> (usize, usize) {
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let dir = work(&format!("changed-{name}"));
    let py = dir.join("p.py");
    std::fs::write(&py, src).expect("write");
    let wat = transpile(&py, "wasm").expect("the backend writes it");
    let lines: Vec<&str> = wat.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.starts_with("  (func $") && !l.starts_with("  (func $__"))
        .expect("a function");
    let body: Vec<usize> = (start + 1..lines.len())
        .filter(|&i| {
            let line = lines[i].trim_start();
            line.starts_with(|c: char| c.is_ascii_lowercase())
        })
        .collect();
    let numbers: Vec<usize> = body
        .iter()
        .copied()
        .filter(|&i| lines[i].contains("i64.const") || lines[i].contains("i32.const"))
        .collect();
    let (mut same, mut refused) = (0, 0);
    for _ in 0..CHANGES {
        let mut new: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        let (at, other) = (body[next(body.len())], body[next(body.len())]);
        match next(6) {
            0 => {
                new.remove(at);
            }
            1 => new.insert(at, lines[at].to_string()),
            2 => new[at] = lines[other].to_string(),
            3 => new.swap(at, at + 1),
            _ => {
                let at = numbers[next(numbers.len())];
                let (op, n) = lines[at].rsplit_once(' ').expect("a constant");
                let n: i64 = n.parse().expect("a number");
                new[at] = format!("{op} {}", n + [1, -1, 4, 8][next(4)]);
            }
        }
        let file = dir.join("changed.wat");
        std::fs::write(&file, new.join("\n")).expect("write");
        let Some(want) = results(&file) else { continue };
        let Ok(lifted) = transpile(&file, "wasm") else {
            refused += 1;
            continue;
        };
        let again = dir.join("lifted.wat");
        std::fs::write(&again, lifted).expect("write");
        let got = results(&again).expect("valid WAT");
        let new = new.join("\n");
        assert_eq!(got, want, "{name}: the lift changed\n{new}");
        same += 1;
    }
    (same, refused)
}

/// Text that the backend never writes, or that has no one meaning.
#[test]
fn a_use_of_memory_with_another_meaning_is_refused_by_name() {
    let emitted = |tag: &str, src: &str| {
        let py = work(tag).join("p.py");
        std::fs::write(&py, src).expect("write");
        transpile(&py, "wasm").expect("the backend writes it")
    };
    let has = |tag: &str, wat: &str, part: &str| {
        let why = lift(tag, wat, "wasm").expect_err(tag);
        assert!(why.contains(part), "{tag}: {why}");
    };
    // A statement between two elements would move out of the literal.
    let list = emitted(
        "literal",
        "def f(a: int) -> int:\n    xs: list[int] = [a, a]\n    return xs[0]\n",
    );
    let store = "i64.store offset=8\n";
    assert!(list.contains(store));
    let moved = format!("{store}    i64.const 7\n    local.set $a\n");
    has("literal", &list.replace(store, &moved), "wait on the stack");

    let string = "def g(a: str, b: str) -> bool:\n    return a == b\n";
    let by_content = emitted("identity", string);
    let user = by_content.rfind("call $__wasm_str_eq").expect("the call");
    let by_address = format!(
        "{}i32.eq{}",
        &by_content[..user],
        &by_content[user + "call $__wasm_str_eq".len()..]
    );
    has("identity", &by_address, "`g`");

    for (tag, src, part) in [
        (
            "entries",
            "def f() -> int:\n    r: int = 0\n    d: dict[int, int] = {1: 2}\n    for k in d:\n        r = r + k\n    return r\n",
            "a loop over the entries of a dict",
        ),
        (
            "floats",
            "def f() -> float:\n    d: dict[int, float] = {1: 2.5}\n    return d[1]\n",
            "a dict whose values are not ints",
        ),
        (
            "texts",
            "def f() -> str:\n    d: dict[int, str] = {1: \"a\"}\n    return d[1]\n",
            "a dict whose values are not ints",
        ),
    ] {
        has(tag, &emitted(tag, src), part);
    }
}
