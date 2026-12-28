//! #2481: the output must not hide a name of the source with a made-up one.
//!
//! The reader and the writers make up names such as `__chain`, `__unpack0`,
//! `__k` and `__s`. Each function below uses such names for its own values.
//! The output is run and compared with `python3`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const PROGRAM: &str = r#"
__unpack1: int = 40

def f(__chain: int, b: int) -> int:
    x = y = b + 1
    return __chain + x - y

def g(__unpack0: int, b: int) -> int:
    x, y = b, __unpack0
    return x * 1000 + y

def of_module(b: int) -> int:
    x, y = b, b + 1
    return __unpack1 + x - y

def h(__k: int, d: dict[int, int]) -> int:
    return d[__k] + d.get(__k, 7)

def i(__s: str, xs: list[str]) -> str:
    return __s.join(xs) + __s.replace("a", __s)

def j(__i: int, xs: list[int]) -> int:
    return xs[__i - 3]

def k(__e: float, __n: int) -> float:
    return round(__e * 3.14159, __n)

def m(__a: int, __b: int) -> int:
    return __b % __a + __b // __a + __b ** __a

def loops(__idx0: int, __xpile_comp: int, xs: list[int]) -> int:
    __v = 0
    for __fe0, x in enumerate(xs):
        __v += __fe0 * x + __idx0
    return __v + sum([x * __xpile_comp for x in xs])

def __helper(__acc: int) -> int:
    return __acc + 1

def main() -> None:
    print(f(100, 2), f(b=2, __chain=100))
    print(g(7, 2))
    print(of_module(2))
    print(h(3, {3: 9}))
    print(i("ba", ["x", "y"]))
    print(j(1, [1, 2, 3]))
    print(k(2.5, 2))
    print(m(3, 14))
    print(loops(5, 3, [1, 2, 3]))
    print(__helper(__acc=4))
    __t = [1, 2]
    __t[0] += 5
    print(f"{__t[0]} {__t[1]:03d}")
"#;

fn output(command: &mut Command) -> Result<String, String> {
    let out = command.output().map_err(|e| e.to_string())?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    if out.status.success() {
        Ok(text(&out.stdout))
    } else {
        Err(text(&out.stderr))
    }
}

/// A new directory for each call: the tests run at the same time.
fn scratch() -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let name = format!("xpile-made-up-names-{}-{n}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).expect("make a directory");
    dir
}

fn transpile(dir: &Path, source: &str, target: &str) -> Result<String, String> {
    let py = dir.join("p.py");
    std::fs::write(&py, source).expect("write the program");
    output(
        Command::new(env!("CARGO_BIN_EXE_xpile"))
            .arg("transpile")
            .arg(&py)
            .args(["--target", target]),
    )
}

/// The `indexmap` built for this test, which output with a `dict` needs.
fn indexmap() -> [std::ffi::OsString; 4] {
    let exe = std::env::current_exe().expect("this test");
    let deps = exe.parent().expect("its directory");
    let mut files = std::fs::read_dir(deps).expect("read it").flatten();
    let rlib = files.find(|f| {
        let name = f.file_name().to_string_lossy().into_owned();
        name.starts_with("libindexmap-") && name.ends_with(".rlib")
    });
    let rlib = rlib.expect("indexmap is a dependency of this crate").path();
    let mut dependency = std::ffi::OsString::from("dependency=");
    dependency.push(deps);
    let mut external = std::ffi::OsString::from("indexmap=");
    external.push(rlib);
    ["-L".into(), dependency, "--extern".into(), external]
}

#[test]
fn a_name_of_the_source_is_not_hidden() {
    let dir = scratch();
    let program = format!("{PROGRAM}\nmain()\n");
    let want = match output(Command::new("python3").arg("-c").arg(&program)) {
        Ok(want) => want,
        Err(why) => return eprintln!("skipped, python3 did not run: {why}"),
    };
    let rust = transpile(&dir, PROGRAM, "rust").expect("the program is accepted");
    let (file, binary) = (dir.join("p.rs"), dir.join("p"));
    std::fs::write(&file, &rust).expect("write the output");
    let mut rustc = Command::new("rustc");
    rustc.args(["--edition=2021", "-o"]).arg(&binary).arg(&file);
    output(rustc.args(indexmap())).unwrap_or_else(|why| panic!("rustc: {why}\n{rust}"));
    assert_eq!(output(&mut Command::new(&binary)), Ok(want), "\n{rust}");
    // A function keeps the name that others call it by.
    assert!(rust.contains("fn __helper("), "{rust}");
}

#[test]
fn the_ruchy_and_wasm_outputs_rename_too() {
    let dir = scratch();
    let source = "def f(__chain: int, b: int) -> int:\n    x = y = b + 1\n    \
                  return __chain + x - y\n";
    let item = "def f(__wasm_idx: int, xs: list[int]) -> int:\n    return xs[__wasm_idx]\n";
    let out = transpile(&dir, item, "wasm").expect("accepted");
    assert!(out.contains("$py__wasm_idx"), "{out}");
    for target in ["ruchy", "wasm"] {
        let out = transpile(&dir, source, target).expect(target);
        assert!(out.contains("py__chain"), "{target}: {out}");
    }
}

#[test]
fn a_new_name_is_free() {
    let dir = scratch();
    let source = "def f(__chain: int, py__chain: int) -> int:\n    return __chain - py__chain\n";
    let out = transpile(&dir, source, "rust").expect("accepted");
    assert!(
        out.contains("pyy__chain") && out.contains(" py__chain"),
        "{out}"
    );
}

#[test]
fn a_refusal_gives_the_name_in_the_source() {
    let dir = scratch();
    let hidden = "def __chain() -> int:\n    return 1\n\ndef f(__chain: int) -> int:\n    \
                  return __chain\n";
    let constant = "__chain: int = 1\n\ndef f(__chain: int) -> int:\n    return __chain\n";
    for source in [hidden, constant] {
        let why = transpile(&dir, source, "rust").expect_err("refused");
        assert!(
            why.contains("__chain") && !why.contains("py__chain"),
            "{why}"
        );
    }
}
