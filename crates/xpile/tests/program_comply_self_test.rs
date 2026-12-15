//! Witness for `xpile program comply --self-test` (issue #2214, UG-S2).
//!
//! The self-test runs a good fixture and a planted-bad fixture through the same rule
//! functions as a real run. Its output is fixed bytes, it writes only under TMPDIR in a
//! directory it creates and removes, and a target argument is a usage error.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fresh_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xpile-self-test-witness-{tag}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create witness dir");
    dir
}

fn self_test_in(tmpdir: &Path, cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xpile"))
        .args(["program", "comply"])
        .args(args)
        .env("TMPDIR", tmpdir)
        .current_dir(cwd)
        .output()
        .expect("run xpile")
}

#[test]
fn self_test_passes_and_prints_the_same_bytes_twice() {
    let tmp = fresh_dir("bytes");
    let cwd = fresh_dir("bytes-cwd");
    let first = self_test_in(&tmp, &cwd, &["--self-test"]);
    let second = self_test_in(&tmp, &cwd, &["--self-test"]);
    let text = String::from_utf8_lossy(&first.stdout).to_string();

    assert_eq!(
        first.status.code(),
        Some(0),
        "stdout: {text}\nstderr: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(text.contains("pass"), "{text}");
    assert!(text.contains("violations are sorted: true"), "{text}");
    assert_eq!(
        first.stdout, second.stdout,
        "two runs must print the same bytes"
    );
    assert_eq!(first.status.code(), second.status.code());
}

#[test]
fn self_test_names_every_rule_it_checks_and_never_prints_a_path() {
    let tmp = fresh_dir("names");
    let cwd = fresh_dir("names-cwd");
    let out = self_test_in(&tmp, &cwd, &["--self-test"]);
    let text = String::from_utf8_lossy(&out.stdout).to_string();

    for rule in [
        "parse",
        "supported_constructs",
        "proof_bindings",
        "ledger_rows",
    ] {
        assert!(text.contains(rule), "rule `{rule}` not named in: {text}");
    }
    assert!(
        !text.contains(&*tmp.display().to_string()),
        "the report must not name the temporary directory: {text}"
    );
}

#[test]
fn self_test_writes_only_under_tmpdir_and_cleans_up() {
    let tmp = fresh_dir("cleanup");
    let cwd = fresh_dir("cleanup-cwd");
    let out = self_test_in(&tmp, &cwd, &["--self-test"]);
    assert_eq!(out.status.code(), Some(0));

    let left: Vec<_> = fs::read_dir(&tmp)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(
        left.is_empty(),
        "self-test left files under TMPDIR: {left:?}"
    );
    let here: Vec<_> = fs::read_dir(&cwd)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(
        here.is_empty(),
        "self-test wrote into the working directory: {here:?}"
    );
}

#[test]
fn a_planted_bad_directory_exits_nonzero_through_run() {
    // Pins `run()`'s exit mapping: a directory with a violation must exit 1, not 0.
    let tmp = fresh_dir("exitmap");
    let cwd = fresh_dir("exitmap-cwd");
    let target = cwd.join("planted");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("a_parse.py"), "def broken(:\n    return 1\n").unwrap();
    let out = self_test_in(&tmp, &cwd, &[target.to_str().unwrap()]);
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(out.status.code(), Some(1), "planted-bad run: {text}");
    assert!(text.contains("[parse]"), "{text}");
}

#[test]
fn self_test_with_a_target_is_a_usage_error() {
    let tmp = fresh_dir("usage");
    let cwd = fresh_dir("usage-cwd");
    let file = cwd.join("a.py");
    fs::write(&file, "def add(a: int, b: int) -> int:\n    return a + b\n").unwrap();
    let out = self_test_in(&tmp, &cwd, &["--self-test", file.to_str().unwrap()]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "a target with --self-test must exit 2: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}
