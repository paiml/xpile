//! Each operand runs once, in the order of Python, also when the text of the
//! output needs its value twice (paiml/xpile#2127).
//!
//! In each row of `rows.txt` an operand takes the last element of a list. A
//! second run takes one more, and another order gives another result. The output
//! shows the result and what is left in every list. All rows are functions of one
//! module, so each target needs one run of rustc.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

const ROWS: &str = include_str!("rows.txt");

/// The values that a row may use, by name.
const VALUES: [(&str, &str); 10] = [
    ("xs", "list[int] = [1, 2, 3, 4, 3, 1, 2, 1, 3]"),
    ("ys", "list[int] = [5, 6, 7, 8, 5, 6]"),
    (
        "ss",
        "list[str] = [\"b\", \"ab\", \"abc\", \"bb\", \"a\", \"ab\", \"b\", \"a\"]",
    ),
    ("fs", "list[float] = [1.5, 2.25, 0.5, 2.5, 1.0, 3.75]"),
    ("ls", "list[list[int]] = [[1, 2], [3, 1], [2, 2], [1, 3]]"),
    (
        "sl",
        "list[list[str]] = [[\"a\", \"b\"], [\"c\", \"d\"], [\"e\", \"f\"]]",
    ),
    ("bs", "list[bool] = [True, False, True, False, True]"),
    ("d", "dict[int, int] = {1: 2, 2: 3, 3: 4}"),
    ("e", "dict[str, int] = {\"a\": 1, \"ab\": 2, \"b\": 5}"),
    ("st", "set[int] = {1, 2, 3}"),
];

/// Whether `row` uses `name`: as a word, and not as the text `"name"`.
fn uses(row: &str, name: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    row.match_indices(name).any(|(at, _)| {
        let before = row[..at].chars().next_back();
        let after = row[at + name.len()..].chars().next();
        !before.is_some_and(|c| is_word(c) || c == '%')
            && !after.is_some_and(|c| is_word(c) || c == '"')
    })
}

fn function(n: usize, row: &str) -> String {
    let mut f = format!("def f{n}() -> str:\n    r: str = \"\"\n    k: int = 0\n");
    let used = || VALUES.iter().filter(|(name, _)| uses(row, name));
    for (name, value) in used() {
        f += &format!("    {name}: {value}\n");
    }
    f += &format!(
        "    {}\n    r = r + \"|\" + str(k)\n",
        row.replace("\\n", "\n")
    );
    for (name, _) in used() {
        let shown = match *name {
            "st" => "sorted(st)",
            name => name,
        };
        f += &format!("    r = r + \"|\" + str({shown})\n");
    }
    f + "    return r\n\n\n"
}

fn work() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xpile-runs-once-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("work dir");
    dir
}

fn output(c: &mut Command) -> String {
    let out = c.output().unwrap_or_else(|e| panic!("{c:?}: {e}"));
    let shown = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{c:?}: {shown}");
    String::from_utf8(out.stdout).expect("utf-8")
}

fn transpile(py: &Path, target: &str) -> String {
    output(
        Command::new(env!("CARGO_BIN_EXE_xpile"))
            .arg("transpile")
            .arg(py)
            .args(["--target", target]),
    )
}

/// The `indexmap` of this build, for the dicts of the output.
fn indexmap() -> [OsString; 4] {
    let exe = std::env::current_exe().expect("this test");
    let deps = exe.parent().expect("deps");
    let is_indexmap = |p: &PathBuf| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        name.starts_with("libindexmap-") && name.ends_with(".rlib")
    };
    let rlib = std::fs::read_dir(deps)
        .expect("deps")
        .flatten()
        .map(|e| e.path())
        .filter(is_indexmap)
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
        .expect("indexmap is a dependency of this test");
    let mut name = OsString::from("indexmap=");
    name.push(rlib);
    ["--extern".into(), name, "-L".into(), deps.into()]
}

#[test]
fn every_operand_runs_once_and_in_order() {
    let rows: Vec<&str> = ROWS.lines().collect();
    assert!(rows.len() > 250, "{} rows", rows.len());
    let dir = work();
    let py = dir.join("rows.py");
    let mut src = String::from("import math\n\n\n");
    for (n, row) in rows.iter().enumerate() {
        src += &function(n, row);
    }
    std::fs::write(&py, &src).expect("write");
    let all: String = (0..rows.len())
        .map(|n| format!("print(f{n}())\n"))
        .collect();
    let want = output(
        Command::new("python3")
            .args(["-W", "ignore", "-c"])
            .arg(format!("{src}{all}")),
    );

    let main: String = (0..rows.len())
        .map(|n| format!("    println!(\"{{}}\", f{n}());\n"))
        .collect();
    for target in ["rust", "ruchy"] {
        // Ruchy 4 is Rust here, but for the word that starts a function.
        let out = transpile(&py, target).replace("\nfun f", "\nfn f");
        let (file, binary) = (dir.join(format!("{target}.rs")), dir.join(target));
        std::fs::write(&file, format!("{out}\nfn main() {{\n{main}}}\n")).expect("write");
        output(
            Command::new("rustc")
                .args(["--edition", "2021", "-A", "warnings", "-o"])
                .arg(&binary)
                .arg(&file)
                .args(indexmap()),
        );
        let got = output(&mut Command::new(&binary));
        assert_eq!(got.lines().count(), rows.len());
        for ((row, want), got) in rows.iter().zip(want.lines()).zip(got.lines()) {
            assert_eq!(got, want, "{target}: {row}");
        }
    }
}
