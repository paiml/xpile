//! Exit 0 from `xpile transpile --target rust` means that `rustc` accepts the
//! output, and that it prints what CPython prints.
//!
//! `programs.txt` holds small Python programs, each with a `main()`. For each
//! one, xpile either refuses it, or writes Rust that compiles. If both programs
//! finish, they print the same. If CPython stops with an error, so does ours.
//! If only ours stops, it is at the documented 64-bit limit.
//!
//! Skipped with a message when `rustc` or `python3` is not installed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Programs that print something else than CPython, and why. An entry that
/// stops being true turns the test red. The list must be empty before 0.1.621.
///
/// All three: Python keeps an `int` in a place typed `float`, so it prints `1`
/// where the emitted Rust, which has one type there, prints `1.0`.
const DIFFERS: &[&str] = &["append_int_float", "mixed_list", "ternary_mixed"];

#[derive(Debug, PartialEq)]
enum Verdict {
    Refused,
    Same,
    BothStop,
    PastSixtyFourBits,
    Fault(String),
    /// Both finish and print different text.
    Prints(String),
}

fn programs() -> Vec<(&'static str, &'static str)> {
    include_str!("programs.txt")
        .split("### ")
        .skip(1)
        .map(|p| p.split_once('\n').expect("a name, then a program"))
        .collect()
}

fn run(cmd: &mut Command) -> Output {
    cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"))
}

fn installed(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().is_ok()
}

/// `--extern` arguments for each built copy of `indexmap`, which the emitted
/// code uses for `dict`. An old copy may come from another compiler.
fn indexmaps() -> Vec<Vec<OsString>> {
    let exe = std::env::current_exe().expect("this test's path");
    let deps = exe.parent().expect("the deps directory");
    let mut found: Vec<PathBuf> = std::fs::read_dir(deps)
        .expect("read the deps directory")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("libindexmap-") && name.ends_with(".rlib")
        })
        .collect();
    found.sort();
    found
        .into_iter()
        .map(|rlib| {
            let mut library = OsString::from("indexmap=");
            library.push(rlib);
            vec!["-L".into(), deps.into(), "--extern".into(), library]
        })
        .collect()
}

fn compile(rust: &str, dir: &Path, indexmaps: &[Vec<OsString>]) -> Result<PathBuf, String> {
    let source = dir.join("p.rs");
    let program = dir.join("p.bin");
    std::fs::write(&source, rust).expect("write the Rust");
    let mut last = String::new();
    for library in indexmaps {
        let out = run(Command::new("rustc")
            .args(["--edition=2021", "-Awarnings", "-o"])
            .arg(&program)
            .arg(&source)
            .args(library));
        if out.status.success() {
            return Ok(program);
        }
        last = String::from_utf8_lossy(&out.stderr).into_owned();
        // E0514: this copy was built by another compiler. Try the next one.
        if !last.contains("E0514") {
            break;
        }
    }
    Err(last)
}

fn judge(rust: &str, python: &str, dir: &Path, indexmaps: &[Vec<OsString>]) -> Verdict {
    let program = match compile(rust, dir, indexmaps) {
        Ok(p) => p,
        Err(e) => return Verdict::Fault(format!("rustc rejects the output:\n{e}")),
    };
    let ours = run(Command::new(program).current_dir(dir));
    let theirs = run(Command::new("python3")
        .args(["-c", &format!("{python}\nmain()\n")])
        .current_dir(dir));
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    match (ours.status.success(), theirs.status.success()) {
        (true, true) if ours.stdout == theirs.stdout => Verdict::Same,
        (true, true) => Verdict::Prints(format!(
            "prints {:?}, CPython prints {:?}",
            text(&ours.stdout),
            text(&theirs.stdout)
        )),
        (false, false) if ours.stdout == theirs.stdout => Verdict::BothStop,
        (false, true) if text(&ours.stderr).contains("overflow") => Verdict::PastSixtyFourBits,
        _ => Verdict::Fault(format!(
            "ours: {:?} {:?}\nCPython: {:?} {:?}",
            text(&ours.stdout),
            text(&ours.stderr),
            text(&theirs.stdout),
            text(&theirs.stderr)
        )),
    }
}

fn check(name: &str, python: &str, dir: &Path, indexmaps: &[Vec<OsString>]) -> Verdict {
    let dir = dir.join(name);
    std::fs::create_dir_all(&dir).expect("make a directory");
    let source = dir.join("p.py");
    std::fs::write(&source, python).expect("write the program");
    let out = run(Command::new(env!("CARGO_BIN_EXE_xpile"))
        .arg("transpile")
        .arg(&source)
        .args(["--target", "rust"]));
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return if why.contains("panicked") {
            Verdict::Fault(format!("xpile panics: {why}"))
        } else {
            Verdict::Refused
        };
    }
    judge(
        &String::from_utf8_lossy(&out.stdout),
        python,
        &dir,
        indexmaps,
    )
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xpile-exit0-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("make a directory");
    dir
}

fn tools() -> bool {
    let all = installed("rustc") && installed("python3");
    if !all {
        eprintln!("skipped: rustc and python3 are both needed");
    }
    all
}

#[test]
fn exit_zero_means_it_compiles_and_agrees_with_cpython() {
    if !tools() {
        return;
    }
    let (programs, indexmaps) = (programs(), indexmaps());
    assert!(!indexmaps.is_empty(), "no built indexmap to link");
    let (dir, next) = (scratch("programs"), AtomicUsize::new(0));
    let verdicts: Vec<(&str, Verdict)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..std::thread::available_parallelism().map_or(4, usize::from))
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    while let Some((name, python)) =
                        programs.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        mine.push((*name, check(name, python, &dir, &indexmaps)));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("a worker panicked"))
            .collect()
    });
    std::fs::remove_dir_all(&dir).ok();

    let mut faults = Vec::new();
    for (name, verdict) in &verdicts {
        match verdict {
            Verdict::Fault(why) => faults.push(format!("{name}: {why}")),
            Verdict::Prints(why) if !DIFFERS.contains(name) => {
                faults.push(format!("{name}: {why}"));
            }
            Verdict::Prints(_) => {}
            _ if DIFFERS.contains(name) => {
                faults.push(format!(
                    "{name}: no longer differs ({verdict:?}); take it off the list"
                ));
            }
            _ => {}
        }
    }
    let count = |v: Verdict| verdicts.iter().filter(|(_, got)| *got == v).count();
    let (same, stop, refused, past) = (
        count(Verdict::Same),
        count(Verdict::BothStop),
        count(Verdict::Refused),
        count(Verdict::PastSixtyFourBits),
    );
    println!("{same} print the same, {stop} stop with CPython, {past} pass 64 bits, {refused} refused, {} differ as listed", DIFFERS.len());
    assert!(
        faults.is_empty(),
        "{} faults:\n{}",
        faults.len(),
        faults.join("\n\n")
    );
    // Refusing everything would also give no faults.
    assert!(
        same >= 70,
        "only {same} programs still run and agree with CPython"
    );
}

#[test]
fn a_planted_fault_is_seen() {
    if !tools() {
        return;
    }
    let (dir, indexmaps) = (scratch("planted"), indexmaps());
    let python = "def main() -> None:\n    print(1)";
    let verdict = |rust: &str| judge(rust, python, &dir, &indexmaps);
    assert_eq!(
        verdict("fn main() { println!(\"1\"); }"),
        Verdict::Same,
        "the honest program"
    );
    assert!(matches!(
        verdict("fn main() { println!(\"{}\", y); }"),
        Verdict::Fault(_)
    ));
    assert!(matches!(
        verdict("fn main() { println!(\"2\"); }"),
        Verdict::Prints(_)
    ));
    assert!(matches!(
        verdict("fn main() { panic!(\"no\"); }"),
        Verdict::Fault(_)
    ));
    std::fs::remove_dir_all(&dir).ok();
}
