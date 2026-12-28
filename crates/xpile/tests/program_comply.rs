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

/// `--format` accepts only `human` or `json` (UG-S5): any other value is bad usage (exit 2), not a
/// silent fallback to human output with a pass verdict.
#[test]
fn unknown_format_value_exits_two() {
    let s = Scratch::new("bad-format");
    let py = s.write("add.py", ADD_PY);

    let out = run_xpile(&[
        "program",
        "comply",
        py.to_str().unwrap(),
        "--format",
        "bogus",
    ]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "`--format bogus` must exit 2, got {:?}: stdout={}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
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

#[cfg(unix)]
#[test]
fn unreadable_subdir_exits_three_and_symlink_loop_does_not_hang() {
    use std::os::unix::fs::PermissionsExt;

    let s_perm = Scratch::new("perm-sub");
    s_perm.write(
        "a_ok.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    let locked = s_perm.0.join("locked");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("inner.py"), "def x() -> int:\n    return 1\n").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let _guard = Restore(locked.clone());

    if fs::read_dir(&locked).is_err() {
        let out = run_xpile(&["program", "comply", s_perm.0.to_str().unwrap(), "--json"]);
        assert_eq!(
            out.status.code(),
            Some(3),
            "unreadable subdir must exit 3, got {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stdout)
        );
        let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
        assert_eq!(doc["verdict"], "error");
        assert_eq!(doc["exit_code"], 3);
    }

    let s_loop = Scratch::new("sym-loop");
    s_loop.write(
        "a_ok.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    std::os::unix::fs::symlink(".", s_loop.0.join("loop")).expect("create dir symlink loop");
    let loop_out = run_xpile(&["program", "comply", s_loop.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        loop_out.status.code(),
        Some(3),
        "directory symlink loop must be a reported error, got {:?}: {}",
        loop_out.status.code(),
        String::from_utf8_lossy(&loop_out.stdout)
    );
    let ldoc: Value = serde_json::from_slice(&loop_out.stdout).expect("valid JSON");
    assert_eq!(ldoc["verdict"], "error");

    let self_link = s_loop.0.join("self_loop.py");
    std::os::unix::fs::symlink(&self_link, &self_link).expect("create self symlink loop");
    let self_out = run_xpile(&["program", "comply", self_link.to_str().unwrap(), "--json"]);
    assert_eq!(self_out.status.code(), Some(3));
}

#[test]
fn hardware_flag_supports_ptx_and_rejects_non_ptx_or_invalid() {
    let s = Scratch::new("ptx-hw");
    let py = s.write(
        "kernel.py",
        "def add(a: float, b: float) -> float:\n    return a + b\n",
    );
    let path = py.to_str().unwrap();

    for hw in ["ptx", "ptx:sm_89"] {
        let ok = run_xpile(&[
            "program",
            "comply",
            path,
            "--target",
            "ptx",
            "--hardware",
            hw,
            "--json",
        ]);
        assert_eq!(
            ok.status.code(),
            Some(0),
            "ptx with --hardware {hw} must exit 0: {}",
            String::from_utf8_lossy(&ok.stdout)
        );
        let doc: Value = serde_json::from_slice(&ok.stdout).expect("valid JSON");
        assert_eq!(doc["verdict"], "pass");
        assert_eq!(doc["target"], "ptx");
    }

    for args in [
        vec![
            "program",
            "comply",
            path,
            "--target",
            "rust",
            "--hardware",
            "ptx",
        ],
        vec!["program", "comply", path, "--target", "ptx"],
        vec![
            "program",
            "comply",
            path,
            "--target",
            "ptx",
            "--hardware",
            "bogus",
        ],
    ] {
        let bad = run_xpile(&args);
        assert_eq!(
            bad.status.code(),
            Some(2),
            "`xpile {}` must exit 2: {}",
            args.join(" "),
            String::from_utf8_lossy(&bad.stdout)
        );
    }

    let multi = s.write(
        "two.py",
        "def f(a: int) -> int:\n    return a\ndef g(b: int) -> int:\n    return b\n",
    );
    let fail = run_xpile(&[
        "program",
        "comply",
        multi.to_str().unwrap(),
        "--target",
        "ptx",
        "--hardware",
        "ptx",
        "--json",
    ]);
    assert_eq!(fail.status.code(), Some(1));
    let fdoc: Value = serde_json::from_slice(&fail.stdout).expect("valid JSON");
    assert_eq!(fdoc["violations"][0]["rule"], "supported_constructs");
}

#[cfg(unix)]
#[test]
fn directory_symlink_is_followed_as_on_main() {
    let s = Scratch::new("dir-link");
    s.write(
        "proj/a_ok.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    s.write(
        "shared/b_ok.py",
        "def sub(a: int, b: int) -> int:\n    return a - b\n",
    );
    std::os::unix::fs::symlink(s.0.join("shared"), s.0.join("proj/link")).expect("create link");

    let out = run_xpile(&[
        "program",
        "comply",
        s.0.join("proj").to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "a directory symlink to a readable tree must be followed, got {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(doc["verdict"], "pass");
    assert_eq!(doc["files_checked"], 2);
}

#[test]
fn extensionless_files_are_not_selected_as_on_main() {
    let s = Scratch::new("extless");
    s.write(
        "a.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    s.write("Makefile", "all:\n\techo hi\n");

    let dir = s.0.to_str().unwrap();
    let out = run_xpile(&["program", "comply", dir, "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "an extensionless Makefile must not be parsed: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(doc["files_checked"], 1);

    // A root file with no source extension is checked when a frontend claims it, as on
    // main's root fallback: the Makefile is parsed and its syntax violation is reported.
    let root = s.0.join("Makefile");
    let root_out = run_xpile(&["program", "comply", root.to_str().unwrap(), "--json"]);
    assert_eq!(
        root_out.status.code(),
        Some(1),
        "a root Makefile claimed by a frontend must be checked, got {:?}: {}",
        root_out.status.code(),
        String::from_utf8_lossy(&root_out.stdout)
    );
    let root_doc: Value = serde_json::from_slice(&root_out.stdout).expect("valid JSON");
    assert_eq!(root_doc["files_checked"], 1);
    assert_eq!(root_doc["violations"][0]["rule"], "parse");
}

#[test]
fn whitespace_only_source_is_selected_then_dropped_as_on_main() {
    // Main's `collect_source_files` selects `ws.py`, then its content filter drops any
    // file whose body is blank, so it is not counted and not checked. Pinned to main.
    let s = Scratch::new("whitespace");
    s.write(
        "a.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    s.write("ws.py", "   \n\t\n");

    let out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "a blank source must not fail the run: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(doc["files_checked"], 1);
    assert_eq!(doc["violations"].as_array().unwrap().len(), 0);
}

#[cfg(unix)]
#[test]
fn fifo_with_source_extension_exits_three_and_is_not_opened() {
    let s = Scratch::new("fifo");
    s.write(
        "a.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    let fifo = s.0.join("fifo.py");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("run mkfifo");
    assert!(made.success(), "mkfifo failed");

    let dir_out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        dir_out.status.code(),
        Some(3),
        "a FIFO with a source extension must exit 3, got {:?}: {}",
        dir_out.status.code(),
        String::from_utf8_lossy(&dir_out.stdout)
    );
    let doc: Value = serde_json::from_slice(&dir_out.stdout).expect("valid JSON");
    assert_eq!(doc["verdict"], "error");

    let root_out = run_xpile(&["program", "comply", fifo.to_str().unwrap(), "--json"]);
    assert_eq!(root_out.status.code(), Some(3));
}

#[cfg(unix)]
#[test]
fn symlink_loop_without_source_extension_exits_three() {
    // A self-looping link with no source extension is not a source, but its stat fails with
    // a loop error. That is an error, not a skip.
    let s = Scratch::new("loop-noext");
    s.write(
        "a_ok.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    let looped = s.0.join("loop");
    std::os::unix::fs::symlink(&looped, &looped).expect("create self loop");

    let out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(3),
        "a self-looping link must not be skipped: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(doc["verdict"], "error");
    let msg = doc["violations"][0]["message"].as_str().unwrap();
    assert!(
        msg.contains(&*looped.display().to_string()),
        "the error must name the path: {msg}"
    );
}

#[cfg(unix)]
#[test]
fn unsearchable_dir_with_bad_source_exits_three_and_names_it() {
    use std::os::unix::fs::PermissionsExt;

    let s = Scratch::new("unsearchable");
    s.write(
        "a_ok.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    let locked = s.0.join("locked");
    // The entry `inner` has no source extension: on head its failed stat is a silent skip.
    fs::create_dir_all(locked.join("inner")).unwrap();
    fs::write(
        locked.join("inner").join("bad.py"),
        "def broken(:\n    return 1\n",
    )
    .unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();

    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let _guard = Restore(locked.clone());

    // Readable but not searchable: the entries are listed but cannot be stat'ed. A process
    // that can search the directory anyway (root) cannot exercise this case, so it is skipped.
    if fs::metadata(locked.join("inner")).is_ok() {
        eprintln!("skipped: this process can search a 0600 directory (running as root?)");
        return;
    }
    let out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(3),
        "a bad source in an unsearchable dir must not pass: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(doc["verdict"], "error");
    let msg = doc["violations"][0]["message"].as_str().unwrap();
    assert!(msg.contains("inner"), "the error must name the path: {msg}");
}

#[cfg(unix)]
#[test]
fn target_under_regular_file_exits_two_as_on_main() {
    let s = Scratch::new("under-file");
    s.write("file.txt", "hello\n");
    let child = s.0.join("file.txt").join("child");

    let out = run_xpile(&["program", "comply", child.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "a target under a regular file must exit 2, got {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(
        doc["violations"][0]["message"],
        "target path does not exist"
    );
}

#[test]
fn hidden_file_is_skipped_as_on_main() {
    // Pins main's behaviour: `collect_source_files` on main skips every entry whose name starts
    // with `.`, files included. This passes on head and must keep passing.
    let s = Scratch::new("hidden");
    s.write(
        "a.py",
        "def add(a: int, b: int) -> int:\n    return a + b\n",
    );
    s.write(".bad.py", "def broken(:\n    return 1\n");

    let out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(doc["files_checked"], 1);
}

const INT_CONTRACT: &str = "metadata:\n  id: C-PY-INT-ARITH\nequations:\n  add:\n    lean_theorem: \"X.add\"\n    lean_file: \"contracts/lean/P.lean\"\n";
const ADD_PY: &str = "def add(a: int, b: int) -> int:\n    return a + b\n";

/// `(rule, subject)` of every violation in a `paiml-comply/v1` document, in output order.
fn violations(out: &Output) -> Vec<(String, String)> {
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    doc["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["rule"].as_str().unwrap().to_owned(),
                v["subject"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// Three planted faults in one project (a parse error, a contract with no lean binding, a
/// contract with no roadmap row) are all reported in one pass, and two runs give the same bytes.
#[test]
fn contract_rules_report_three_planted_faults_in_one_pass() {
    let s = Scratch::new("three-faults");
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write(
        "contracts/c-nobind.yaml",
        "metadata:\n  id: C-NOBIND\nequations:\n  f:\n    lean_file: \"contracts/lean/P.lean\"\n",
    );
    s.write(
        "contracts/c-norow.yaml",
        "metadata:\n  id: C-NOROW\nequations:\n  g:\n    lean_theorem: \"X.g\"\n",
    );
    s.write(
        "docs/roadmaps/roadmap.yaml",
        "roadmap:\n- id: PMAT-1\n  contracts: [C-PY-INT-ARITH, C-NOBIND]\n",
    );
    s.write("add.py", ADD_PY);
    s.write("bad.py", "def broken(:\n    return 1\n");
    let path = s.0.to_str().unwrap();

    let out = run_xpile(&["program", "comply", path, "--json"]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let got = violations(&out);
    let rules: Vec<&str> = got.iter().map(|(r, _)| r.as_str()).collect();
    assert_eq!(rules, ["ledger_rows", "parse", "proof_bindings"], "{got:?}");
    assert_eq!(got[0].1, "C-NOROW");
    assert_eq!(got[2].1, "C-NOBIND");

    let again = run_xpile(&["program", "comply", path, "--json"]);
    assert_eq!(
        out.stdout, again.stdout,
        "two runs must give the same bytes"
    );
}

/// A project with a contracts directory and no roadmap ledger is not a pass: exit 2.
#[test]
fn missing_roadmap_ledger_is_no_verdict_not_a_pass() {
    let s = Scratch::new("no-ledger");
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write("add.py", ADD_PY);

    let out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    assert_eq!(doc["verdict"], "no_verdict");
    let msg = doc["violations"][0]["message"].as_str().unwrap();
    assert!(msg.contains("missing roadmap"), "{msg}");
}

/// A roadmap ledger that exists but cannot be read is a broken tool (exit 3), and names its path.
#[test]
fn unreadable_roadmap_ledger_exits_three_and_names_it() {
    let s = Scratch::new("bad-ledger");
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write("add.py", ADD_PY);
    // A directory where the ledger file should be: present, but it cannot be read as one.
    fs::create_dir_all(s.0.join("docs/roadmaps/roadmap.yaml")).expect("create ledger dir");

    let out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let msg = doc["violations"][0]["message"].as_str().unwrap();
    assert!(msg.contains("roadmap.yaml"), "{msg}");
}

/// A contract that DECLARES `layer: architectural` needs no roadmap row; the same contract
/// without that declaration is missing one. The scoping is by declared property, not by name.
#[test]
fn architectural_declaration_scopes_out_the_ledger_row() {
    let s = Scratch::new("architectural");
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write(
        "docs/roadmaps/roadmap.yaml",
        "roadmap:\n- id: PMAT-1\n  c: C-PY-INT-ARITH\n",
    );
    s.write("add.py", ADD_PY);
    let shape = |layer: &str| {
        format!("metadata:\n  id: C-SHAPE-X\nxpile:\n{layer}equations:\n  h:\n    lean_theorem: \"X.h\"\n")
    };
    let path = s.0.to_str().unwrap();

    s.write("contracts/c-shape.yaml", &shape("  layer: architectural\n"));
    let scoped = run_xpile(&["program", "comply", path, "--json"]);
    assert_eq!(
        scoped.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&scoped.stdout)
    );

    s.write("contracts/c-shape.yaml", &shape(""));
    let unscoped = run_xpile(&["program", "comply", path, "--json"]);
    assert_eq!(unscoped.status.code(), Some(1));
    assert_eq!(
        violations(&unscoped),
        [("ledger_rows".to_owned(), "C-SHAPE-X".to_owned())]
    );
}

/// An empty `lean_theorem:` names no theorem: it is not a binding (issue 2214, "bound").
#[test]
fn empty_lean_theorem_is_not_a_binding() {
    for (tag, value) in [("bare", ""), ("quoted", " \"\"")] {
        let s = Scratch::new(&format!("empty-binding-{tag}"));
        s.write(
            "contracts/c-empty.yaml",
            &format!(
                "metadata:\n  id: C-EMPTY\nequations:\n  f:\n    lean_theorem:{value}\n    lean_file: \"contracts/lean/P.lean\"\n"
            ),
        );
        // `add.py` requires C-PY-INT-ARITH, so the corpus must hold it, bound and attested.
        s.write("contracts/c-int.yaml", INT_CONTRACT);
        s.write(
            "docs/roadmaps/roadmap.yaml",
            "roadmap:\n- id: PMAT-1\n  c: C-EMPTY\n- id: PMAT-2\n  c: C-PY-INT-ARITH\n",
        );
        s.write("add.py", ADD_PY);

        let out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
        assert_eq!(
            out.status.code(),
            Some(1),
            "{tag}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert_eq!(
            violations(&out),
            [("proof_bindings".to_owned(), "C-EMPTY".to_owned())],
            "{tag}"
        );
    }
}

/// An unreadable ledger reached through a FILE target is unreadable (exit 3), not missing (exit 2).
#[test]
fn unreadable_ledger_behind_a_file_target_exits_three() {
    use std::os::unix::fs::PermissionsExt;

    let s = Scratch::new("locked-ledger-file-target");
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write(
        "docs/roadmaps/roadmap.yaml",
        "roadmap:\n- id: PMAT-1\n  c: C-PY-INT-ARITH\n",
    );
    s.write("add.py", ADD_PY);
    let roadmaps = s.0.join("docs/roadmaps");
    fs::set_permissions(&roadmaps, fs::Permissions::from_mode(0o000)).unwrap();
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let _guard = Restore(roadmaps.clone());

    if fs::metadata(roadmaps.join("roadmap.yaml")).is_ok() {
        return; // a privileged runner reads through mode 000; the EACCES case cannot arise here
    }
    let file_target = s.0.join("add.py");
    let out = run_xpile(&["program", "comply", file_target.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let doc: Value = serde_json::from_slice(&out.stdout).expect("valid JSON");
    let msg = doc["violations"][0]["message"].as_str().unwrap();
    assert!(msg.contains("roadmap.yaml"), "{msg}");
}

/// `layer: architectural` inside a `description: |` block is prose, not a declaration: the contract
/// stays required and is missing its roadmap row.
#[test]
fn layer_text_in_a_description_block_does_not_scope_a_contract_out() {
    let s = Scratch::new("description-layer");
    s.write(
        "contracts/c-esc.yaml",
        "metadata:\n  id: C-ESC\n  description: |\n    layer: architectural\nequations:\n  h:\n    lean_theorem: \"X.h\"\n",
    );
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write(
        "docs/roadmaps/roadmap.yaml",
        "roadmap:\n- id: PMAT-1\n  c: C-PY-INT-ARITH\n",
    );
    s.write("add.py", ADD_PY);

    let out = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(
        violations(&out),
        [("ledger_rows".to_owned(), "C-ESC".to_owned())]
    );
}

/// Two files declaring one id give the same verdict whichever file name sorts first.
#[test]
fn duplicate_contract_id_verdict_ignores_file_names() {
    const PLAIN: &str = "metadata:\n  id: C-DUP\nequations:\n  f:\n    lean_file: \"x.lean\"\n";
    const ARCH: &str = "metadata:\n  id: C-DUP\n  xpile:\n    layer: architectural\nequations:\n  f:\n    lean_theorem: \"X.f\"\n";
    let run_with = |tag: &str, a: &str, z: &str| {
        let s = Scratch::new(tag);
        s.write("contracts/a-plain.yaml", a);
        s.write("contracts/z-arch.yaml", z);
        s.write(
            "docs/roadmaps/roadmap.yaml",
            "roadmap:\n- id: PMAT-1\n  c: C-DUP\n",
        );
        s.write("add.py", ADD_PY);
        run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"])
    };
    let forward = run_with("dup-forward", PLAIN, ARCH);
    let swapped = run_with("dup-swapped", ARCH, PLAIN);
    assert_eq!(forward.status.code(), Some(1));
    assert_eq!(swapped.status.code(), Some(1));
    let got = violations(&forward);
    assert!(
        got.iter()
            .any(|(r, s)| r == "proof_bindings" && s == "C-DUP"),
        "{got:?}"
    );
    assert_eq!(
        got,
        violations(&swapped),
        "the verdict must not depend on file names"
    );
}

/// A FILE target is checked against the contracts its sources require; the whole-project rule
/// (every contract in `contracts/`) applies to a DIRECTORY target only. Pinned here as the
/// documented behaviour (book/src/reference/cli.md).
#[test]
fn file_target_checks_only_the_contracts_its_sources_require() {
    let s = Scratch::new("file-vs-dir-scope");
    s.write(
        "contracts/c-norow.yaml",
        "metadata:\n  id: C-NOROW\nequations:\n  g:\n    lean_theorem: \"X.g\"\n",
    );
    s.write("contracts/c-int.yaml", INT_CONTRACT);
    s.write(
        "docs/roadmaps/roadmap.yaml",
        "roadmap:\n- id: PMAT-1\n  c: C-PY-INT-ARITH\n",
    );
    s.write("add.py", ADD_PY);

    let dir = run_xpile(&["program", "comply", s.0.to_str().unwrap(), "--json"]);
    assert_eq!(dir.status.code(), Some(1));
    assert_eq!(
        violations(&dir),
        [("ledger_rows".to_owned(), "C-NOROW".to_owned())]
    );

    let file = s.0.join("add.py");
    let one = run_xpile(&["program", "comply", file.to_str().unwrap(), "--json"]);
    assert_eq!(
        one.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&one.stdout)
    );
}
