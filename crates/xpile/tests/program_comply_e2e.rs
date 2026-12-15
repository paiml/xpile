//! End-to-end witnesses for `xpile program comply` (`UG-S2a`) on planted directories.
//!
//! Each test runs the built binary on a planted tree in a temporary directory and pins the exit
//! code and the reported rule. Every test names the one `comply.rs` clause it pins.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const ADD_PY: &str = "def add(a: int, b: int) -> int:\n    return a + b\n";
const BROKEN_PY: &str = "def broken(:\n    return 1\n";
/// Declares `C-PY-INT-ARITH`, the contract that `ADD_PY` requires.
const INT_CONTRACT: &str = "metadata:\n  id: C-PY-INT-ARITH\nequations:\n  add:\n    lean_theorem: \"X.add\"\n    lean_file: \"contracts/lean/P.lean\"\n";
/// The roadmap row that attests `C-PY-INT-ARITH`.
const ROADMAP_ROW: &str = "roadmap:\n- id: PMAT-1\n  c: C-PY-INT-ARITH\n";

fn run_xpile(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xpile"))
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to run `xpile {}`: {e}", args.join(" ")))
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "valid paiml-comply/v1 JSON ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

/// `(rule, subject)` of every violation in a `paiml-comply/v1` document, in output order.
fn violations(out: &Output) -> Vec<(String, String)> {
    json(out)["violations"]
        .as_array()
        .expect("violations array")
        .iter()
        .map(|v| {
            (
                v["rule"].as_str().expect("rule").to_owned(),
                v["subject"].as_str().expect("subject").to_owned(),
            )
        })
        .collect()
}

fn show(out: &Output) -> String {
    format!(
        "exit={:?} stdout={} stderr={}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("xpile-comply-e2e-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create scratch dir");
        // An empty `.git` ends `find_contracts`' ancestor walk at this root, so a TMPDIR inside a
        // checkout cannot leak that checkout's `contracts/` into a scratch verdict.
        fs::create_dir_all(dir.join(".git")).expect("create scratch .git");
        Self(dir)
    }

    fn write(&self, rel: &str, body: &str) -> PathBuf {
        let p = self.0.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(&p, body).expect("write scratch file");
        p
    }

    fn dir(&self) -> &str {
        self.0.to_str().expect("utf-8 scratch path")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Pins `run`'s exit code `i32::from(!v.is_empty())`: a project with a parse fault is a fail (1),
/// the verdict names the faulty file, and the one good file contributes no violation.
#[test]
fn planted_bad_project_exits_one_and_reports_parse() {
    let s = Scratch::new("planted-bad");
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write("docs/roadmaps/roadmap.yaml", ROADMAP_ROW);
    s.write("add.py", ADD_PY);
    let bad = s.write("bad.py", BROKEN_PY);

    let out = run_xpile(&["program", "comply", s.dir(), "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", show(&out));
    let doc = json(&out);
    assert_eq!(doc["verdict"], "fail");
    assert_eq!(doc["exit_code"], 1);
    assert_eq!(
        violations(&out),
        [("parse".to_owned(), bad.display().to_string())],
        "{}",
        show(&out)
    );
}

/// Pins the bound-true case of `binding_violations`' `lean_bound` check: a `C-PY-INT-ARITH`
/// contract with a theorem binding and a roadmap row passes (0) with no violations.
#[test]
fn clean_project_exits_zero_with_no_violations() {
    let s = Scratch::new("clean");
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write("docs/roadmaps/roadmap.yaml", ROADMAP_ROW);
    s.write("add.py", ADD_PY);

    let out = run_xpile(&["program", "comply", s.dir(), "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    let doc = json(&out);
    assert_eq!(doc["verdict"], "pass");
    assert_eq!(doc["files_checked"], 1);
    assert!(
        violations(&out).is_empty(),
        "a clean project must have no violations: {}",
        show(&out)
    );
    let reqs = doc["required_contracts"].as_array().expect("reqs array");
    assert!(reqs.iter().any(|v| v == "C-PY-INT-ARITH"), "reqs: {reqs:?}");
}

/// Pins `run`'s report clause: a single file outside any `contracts/` project (no ledger, no
/// corpus on disk) reports the contract its source requires, and passes.
#[test]
fn single_file_outside_a_project_reports_its_contract_requirements() {
    let s = Scratch::new("single-file");
    let file = s.write("add.py", ADD_PY);

    let out = run_xpile(&["program", "comply", file.to_str().expect("utf-8"), "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    let doc = json(&out);
    assert_eq!(doc["verdict"], "pass");
    assert_eq!(doc["target"], "rust");
    assert_eq!(doc["files_checked"], 1);
    assert!(violations(&out).is_empty(), "{}", show(&out));
    let reqs = doc["required_contracts"].as_array().expect("reqs array");
    assert!(
        reqs.iter().any(|v| v == "C-PY-INT-ARITH"),
        "the single file must report C-PY-INT-ARITH: {reqs:?}"
    );
}

/// Pins `sources_for`' existence check: a target that does not exist is a usage error (2),
/// reported under the `no_verdict` rule, and is never read as an empty selection.
#[test]
fn nonexistent_target_exits_two_as_no_verdict() {
    let s = Scratch::new("missing");
    let missing = s.0.join("does_not_exist.py");

    let out = run_xpile(&[
        "program",
        "comply",
        missing.to_str().expect("utf-8"),
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(2), "{}", show(&out));
    let doc = json(&out);
    assert_eq!(doc["verdict"], "no_verdict");
    assert_eq!(doc["exit_code"], 2);
    assert_eq!(
        violations(&out),
        [("no_verdict".to_owned(), missing.display().to_string())],
        "{}",
        show(&out)
    );
    let msg = json(&out)["violations"][0]["message"].clone();
    assert_eq!(msg, "target path does not exist");
}

/// Pins `sources_for`' empty-selection check: a directory with no source, and a directory whose
/// only source is blank, are both empty targets (2, `no_verdict`), never a pass.
#[test]
fn empty_target_exits_two_as_no_verdict() {
    let s = Scratch::new("empty");
    let empty_dir = s.0.join("empty_sub");
    fs::create_dir_all(&empty_dir).expect("create empty dir");
    let blank_dir = s.0.join("blank_sub");
    s.write("blank_sub/ws.py", "   \n\t\n");

    for target in [&empty_dir, &blank_dir] {
        let out = run_xpile(&[
            "program",
            "comply",
            target.to_str().expect("utf-8"),
            "--json",
        ]);
        assert_eq!(out.status.code(), Some(2), "{}", show(&out));
        let doc = json(&out);
        assert_eq!(doc["verdict"], "no_verdict", "{}", show(&out));
        assert_eq!(doc["violations"][0]["rule"], "no_verdict");
        assert_eq!(doc["violations"][0]["message"], "empty target");
    }
}

/// Pins `skipped`'s hidden-name clause (`x.starts_with('.')`): a hidden directory's contents are
/// never selected, so a broken source inside it does not fail the run.
#[test]
fn hidden_directory_is_skipped() {
    let s = Scratch::new("hidden-dir");
    s.write("add.py", ADD_PY);
    s.write(".cache/broken.py", BROKEN_PY);

    let out = run_xpile(&["program", "comply", s.dir(), "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    let doc = json(&out);
    assert_eq!(doc["verdict"], "pass");
    assert_eq!(doc["files_checked"], 1);
    assert!(violations(&out).is_empty(), "{}", show(&out));
}

/// Pins `skipped`'s `target/` clause (`x == "target"`): a build-output directory's contents are
/// never selected, so a broken source inside it does not fail the run.
#[test]
fn target_directory_is_skipped() {
    let s = Scratch::new("target-dir");
    s.write("add.py", ADD_PY);
    s.write("target/broken.py", BROKEN_PY);
    s.write("target/debug/deps/nested.py", BROKEN_PY);

    let out = run_xpile(&["program", "comply", s.dir(), "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", show(&out));
    let doc = json(&out);
    assert_eq!(doc["verdict"], "pass");
    assert_eq!(doc["files_checked"], 1);
    assert!(violations(&out).is_empty(), "{}", show(&out));
}
