//! Many tests compare xpile's output with CPython or need a C compiler, and
//! skip with a warning when `python3` or `cc` is missing. With
//! `XPILE_REQUIRE_PYTHON=1` / `XPILE_REQUIRE_CC=1` a missing or broken tool is a
//! failure here, so a job cannot be green while those tests skip. Without the
//! switch nothing changes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The programs use `list[int]` annotations and `dict | dict`: 3.8 fails them.
const PYTHON_FLOOR: (u32, u32) = (3, 9);
const MARK: &str = "xpile-probe";

/// Run `program args` and return its stdout. `path` replaces `PATH` for the
/// lookup, which is how the planted cases hide or break a tool.
fn stdout_of(program: &str, args: &[&str], path: Option<&Path>) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(path) = path {
        cmd.env("PATH", path);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("{program} cannot be started: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{program} ended with {}: {err}", out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The skip guards ask `python3 --version`; the comparisons then run programs.
fn probe_python(path: Option<&Path>) -> Result<(), String> {
    stdout_of("python3", &["--version"], path)?;
    let program = format!("import sys; print('{MARK}', *sys.version_info[:2])");
    let out = stdout_of("python3", &["-c", &program], path)?;
    let words: Vec<&str> = out.split_whitespace().collect();
    let version = match words.as_slice() {
        [MARK, major, minor] => major.parse::<u32>().ok().zip(minor.parse::<u32>().ok()),
        _ => None,
    };
    match version {
        Some(v) if v >= PYTHON_FLOOR => Ok(()),
        Some(v) => Err(format!("python3 is {v:?}, older than {PYTHON_FLOOR:?}")),
        None => Err(format!("python3 ran a program but printed {out:?}")),
    }
}

/// A new, empty directory for one case.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xpile_required_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

/// The skip guards ask `cc --version`; the tests then compile and run C.
fn probe_cc(path: Option<&Path>, tag: &str) -> Result<(), String> {
    stdout_of("cc", &["--version"], path)?;
    let dir = scratch(tag);
    let (src, bin) = (dir.join("probe.c"), dir.join("probe"));
    let code = format!("#include <stdio.h>\nint main(void) {{ puts(\"{MARK}\"); return 0; }}\n");
    std::fs::write(&src, code).expect("write probe.c");
    let (src, bin) = (src.display().to_string(), bin.display().to_string());
    let out = stdout_of("cc", &[&src, "-o", &bin], path)
        .and_then(|_| stdout_of(&bin, &[], None))
        .map_err(|e| format!("cc cannot build a program that runs: {e}"));
    let _ = std::fs::remove_dir_all(&dir);
    match out?.as_str() {
        MARK => Ok(()),
        other => Err(format!("cc built a program that printed {other:?}")),
    }
}

fn require(
    switch: &str,
    value: Option<&str>,
    probe: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if value != Some("1") {
        return Ok(());
    }
    probe().map_err(|e| format!("{switch}=1, so this is a failure and not a skip: {e}"))
}

#[test]
fn python3_works_where_it_is_required() {
    let value = std::env::var("XPILE_REQUIRE_PYTHON").ok();
    let verdict = require("XPILE_REQUIRE_PYTHON", value.as_deref(), || {
        probe_python(None)
    });
    assert_eq!(verdict, Ok(()));
}

#[test]
fn cc_works_where_it_is_required() {
    let value = std::env::var("XPILE_REQUIRE_CC").ok();
    let verdict = require("XPILE_REQUIRE_CC", value.as_deref(), || {
        probe_cc(None, "real")
    });
    assert_eq!(verdict, Ok(()));
}

/// A `PATH` holding one fake tool with the shell `body`, or nothing at all. A
/// child shell writes it, so this process never holds it open for writing.
fn planted(tag: &str, tool: &str, body: Option<&str>) -> PathBuf {
    let dir = scratch(tag);
    if let Some(body) = body {
        let script = r#"printf '#!/bin/sh\n%s\n' "$1" > "$0" && chmod +x "$0""#;
        let file = dir.join(tool).display().to_string();
        stdout_of("/bin/sh", &["-c", script, &file, body], None).expect("plant tool");
    }
    dir
}

#[test]
fn planted_missing_and_broken_tools_are_named() {
    let old = format!("echo {MARK} {} {}", PYTHON_FLOOR.0, PYTHON_FLOOR.1 - 1);
    let cases = [
        ("python3", "absent", None),
        ("python3", "fails", Some("exit 1")),
        ("python3", "version_only", Some(r#"[ "$1" = --version ]"#)),
        ("python3", "silent", Some("exit 0")),
        ("python3", "old", Some(old.as_str())),
        ("cc", "absent", None),
        ("cc", "fails", Some("exit 1")),
        ("cc", "builds_nothing", Some("exit 0")),
    ];
    for (tool, case, body) in cases {
        let tag = format!("{tool}_{case}");
        let dir = planted(&tag, tool, body);
        let probe = || match tool {
            "cc" => probe_cc(Some(&dir), &format!("{tag}_build")),
            _ => probe_python(Some(&dir)),
        };
        let red = require("SWITCH", Some("1"), probe).expect_err(&tag);
        assert!(red.starts_with("SWITCH=1") && red.contains(tool), "{red}");
        assert_eq!(require("SWITCH", None, probe), Ok(()), "{tag}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    let good = format!("echo {MARK} {} {}", PYTHON_FLOOR.0, PYTHON_FLOOR.1);
    let dir = planted("python3_good", "python3", Some(&good));
    assert_eq!(probe_python(Some(&dir)), Ok(()));
    let _ = std::fs::remove_dir_all(&dir);
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn workspace_test_sets_both_switches() {
    let text =
        std::fs::read_to_string(repo_root().join(".github/workflows/ci.yml")).expect("ci.yml");
    let ci: serde_yaml::Value = serde_yaml::from_str(&text).expect("ci.yml is YAML");
    for switch in ["XPILE_REQUIRE_PYTHON", "XPILE_REQUIRE_CC"] {
        let set = ci["jobs"]["workspace-test"]["env"][switch].as_str();
        assert_eq!(set, Some("1"), "workspace-test must set {switch}");
    }
}

/// The probes above cover `python3` and `cc` (`gcc` is only a second choice
/// after `cc`). A guard or a run under another name needs its own look. Only a
/// name written straight into one of the four calls below is seen.
#[test]
fn no_source_starts_python_or_a_c_compiler_under_a_new_name() {
    let list = Command::new("git")
        .args(["ls-files", "*.rs"])
        .current_dir(repo_root())
        .output()
        .expect("git ls-files");
    let mut seen = BTreeSet::new();
    for file in String::from_utf8_lossy(&list.stdout).lines() {
        let text = std::fs::read_to_string(repo_root().join(file)).unwrap_or_default();
        for call in ["Command::new", "tool_present", "tool_available", "tool_ok"] {
            for rest in text.split(&format!("{call}(\"")).skip(1) {
                let name = rest.split('"').next().unwrap_or_default();
                let c = ["cc", "gcc", "clang", "c++", "g++", "tcc"].contains(&name);
                if c || name.starts_with("python") {
                    seen.insert(name.to_string());
                }
            }
        }
    }
    let known = ["cc", "gcc", "python3"].map(String::from);
    assert_eq!(seen, BTreeSet::from(known));
}
