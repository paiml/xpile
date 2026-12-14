//! Integration witness for `xpile program comply` (`UG-S2a`, `paiml-comply/v1`).

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn run_xpile(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xpile"))
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to run `xpile {}`: {e}", args.join(" ")))
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("xpile-program-comply-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create scratch dir");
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
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn valid_source_exits_zero_in_human_and_json_and_default_noun_matches() {
    let s = Scratch::new("valid");
    let py = s.write(
        "add.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    let path = py.to_str().unwrap();

    let human = run_xpile(&["program", "comply", path]);
    assert_eq!(
        human.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&human.stderr)
    );
    let htxt = String::from_utf8_lossy(&human.stdout);
    assert!(htxt.contains("xpile program comply: pass"));
    assert!(htxt.contains("violations=0"));

    let json = run_xpile(&["program", "comply", path, "--format", "json"]);
    assert_eq!(json.status.code(), Some(0));
    let doc: Value = serde_json::from_slice(&json.stdout).expect("valid paiml-comply/v1 JSON");
    assert_eq!(doc["schema"], "paiml-comply/v1");
    assert_eq!(doc["tool"], "xpile");
    assert_eq!(doc["target"], "rust");
    assert_eq!(doc["verdict"], "pass");
    assert_eq!(doc["exit_code"], 0);
    assert_eq!(doc["files_checked"], 1);
    assert_eq!(doc["violations"].as_array().unwrap().len(), 0);
    let reqs = doc["required_contracts"].as_array().unwrap();
    assert!(reqs.iter().any(|v| v == "C-PY-INT-ARITH"), "reqs: {reqs:?}");

    let alias_flag = run_xpile(&["program", "comply", path, "--json"]);
    assert_eq!(alias_flag.status.code(), Some(0));
    assert_eq!(
        json.stdout, alias_flag.stdout,
        "`--json` must match `--format json`"
    );

    let default_noun = run_xpile(&["comply", path, "--json"]);
    assert_eq!(default_noun.status.code(), Some(0));
    assert_eq!(
        json.stdout, default_noun.stdout,
        "`xpile comply` must match `xpile program comply`"
    );
}

#[test]
fn multifault_directory_exits_one_and_reports_all_violations_in_one_pass() {
    let s = Scratch::new("multifault");
    s.write("a_parse.py", "def broken(:\n    return 1\n");
    s.write(
        "b_lower.py",
        "class F:\n    def __init__(self):\n        self.cb = lambda z: z + 1\n",
    );
    s.write(
        "c_ok.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );

    let dir = s.0.to_str().unwrap();
    let out = run_xpile(&["program", "comply", dir, "--json"]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "expected exit 1, got {:?}",
        out.status.code()
    );

    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(doc["verdict"], "fail");
    assert_eq!(doc["exit_code"], 1);
    assert_eq!(doc["files_checked"], 3);
    let vios = doc["violations"].as_array().unwrap();
    assert_eq!(
        vios.len(),
        2,
        "expected both faults reported in one pass: {vios:?}"
    );
    assert!(vios.iter().any(|v| v["rule"] == "parse"));
    assert!(vios.iter().any(|v| v["rule"] == "supported_constructs"));

    // Backend-specific construct refusal (runtime // on `--target lean`) reports supported_constructs.
    let lean_bad = s.write(
        "d_div.py",
        "def fdiv(a: int, b: int) -> int:\n    return a // b\n",
    );
    let rust_ok = run_xpile(&["program", "comply", lean_bad.to_str().unwrap(), "--json"]);
    assert_eq!(rust_ok.status.code(), Some(0));
    let lean_out = run_xpile(&[
        "program",
        "comply",
        lean_bad.to_str().unwrap(),
        "--target",
        "lean",
        "--json",
    ]);
    assert_eq!(lean_out.status.code(), Some(1));
    let lean_doc: Value = serde_json::from_slice(&lean_out.stdout).expect("valid JSON");
    assert_eq!(lean_doc["violations"][0]["rule"], "supported_constructs");
}

#[test]
fn empty_missing_and_bad_usage_targets_exit_two() {
    let s = Scratch::new("empty");
    let empty_file = s.write("empty.py", "   \n\t\n");
    let unknown_ext = s.write("notes.txt", "hello world\n");
    let empty_dir = s.0.join("empty_sub");
    fs::create_dir_all(&empty_dir).unwrap();
    let missing = s.0.join("does_not_exist.py");

    for args in [
        vec!["program", "comply"],
        vec!["program", "comply", missing.to_str().unwrap()],
        vec!["program", "comply", empty_file.to_str().unwrap()],
        vec!["program", "comply", empty_dir.to_str().unwrap()],
        vec!["program", "comply", unknown_ext.to_str().unwrap()],
        vec![
            "program",
            "comply",
            empty_file.to_str().unwrap(),
            "--target",
            "no_such_target",
        ],
        vec!["program", "comply", "--unknown-flag"],
    ] {
        let out = run_xpile(&args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "`xpile {}` must exit 2 (no verdict), got {:?}; stdout={} stderr={}",
            args.join(" "),
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
    }
}

#[test]
fn output_is_byte_deterministic_across_consecutive_runs() {
    let s = Scratch::new("determinism");
    s.write("a.py", "def broken(:\n    return 1\n");
    s.write(
        "b.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    let dir = s.0.to_str().unwrap();

    for flags in [
        &["program", "comply", dir][..],
        &["program", "comply", dir, "--format", "json"][..],
    ] {
        let first = run_xpile(flags);
        let second = run_xpile(flags);
        assert_eq!(first.status.code(), Some(1));
        assert_eq!(first.status.code(), second.status.code());
        assert_eq!(
            first.stdout, second.stdout,
            "stdout must be byte-identical for {flags:?}"
        );
    }
}

#[test]
fn program_noun_registered_in_surface_and_help() {
    let help = run_xpile(&["program", "--help"]);
    assert!(help.status.success());
    let sub_help = run_xpile(&["program", "comply", "--help"]);
    assert!(sub_help.status.success());
    let surf = run_xpile(&["surface", "--format", "json"]);
    assert!(surf.status.success());
    let doc: Value = serde_json::from_slice(&surf.stdout).unwrap();
    let cmds = doc["commands"].as_array().unwrap();
    let prog = cmds
        .iter()
        .find(|c| c["name"] == "program")
        .expect("`program` in surface");
    assert_eq!(prog["intent"], "ask");
}

#[test]
fn non_utf8_file_and_mixed_dir_exit_three() {
    let s = Scratch::new("non-utf8");
    let bad = s.0.join("bad.py");
    fs::write(&bad, [0xff, 0xfe]).expect("write non-utf8 file");

    let single = run_xpile(&["program", "comply", bad.to_str().unwrap(), "--json"]);
    assert_eq!(single.status.code(), Some(3));
    let doc: Value = serde_json::from_slice(&single.stdout).expect("valid JSON");
    assert_eq!(doc["verdict"], "error");
    assert_eq!(doc["exit_code"], 3);
    assert_eq!(doc["violations"][0]["rule"], "error");

    for (tag, bad_name, ok_name) in [
        ("ok-first", "z_bad.py", "a_ok.py"),
        ("bad-first", "a_bad.py", "z_ok.py"),
    ] {
        let d = Scratch::new(tag);
        fs::write(d.0.join(bad_name), [0xff, 0xfe]).expect("write bad file");
        d.write(
            ok_name,
            "def add(a: int, b: int) -> int:\n    return a + b\n",
        );
        let out = run_xpile(&["program", "comply", d.0.to_str().unwrap(), "--json"]);
        assert_eq!(
            out.status.code(),
            Some(3),
            "dir {tag} must exit 3, got {:?}",
            out.status.code()
        );
        let ddoc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
        assert_eq!(ddoc["verdict"], "error");
        assert_eq!(ddoc["exit_code"], 3);
    }
}

#[cfg(unix)]
#[test]
fn broken_symlink_target_exits_three() {
    let s = Scratch::new("broken-link");
    let link = s.0.join("broken.py");
    std::os::unix::fs::symlink(s.0.join("does_not_exist.py"), &link).expect("create symlink");

    let single = run_xpile(&["program", "comply", link.to_str().unwrap(), "--json"]);
    assert_eq!(single.status.code(), Some(3));
    let doc: Value = serde_json::from_slice(&single.stdout).expect("valid JSON");
    assert_eq!(doc["verdict"], "error");
    assert_eq!(doc["exit_code"], 3);
    assert_eq!(doc["violations"][0]["rule"], "error");

    s.write(
        "a_ok.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    let dir_out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(dir_out.status.code(), Some(3));
}
