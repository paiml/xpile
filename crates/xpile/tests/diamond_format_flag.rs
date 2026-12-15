//! UG-S5 (#2214): `xpile diamond --format human|json`, with `--json` kept as an
//! alias. The falsifier: before the flag exists, clap rejects `--format` with
//! exit 2 and the first assertion fails.

use std::path::PathBuf;
use std::process::{Command, Output};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn run_diamond(extra: &[&str]) -> Output {
    let root = workspace_root();
    let contracts = root.join("contracts");
    let mut args = vec!["diamond"];
    args.extend_from_slice(extra);
    args.extend_from_slice(&["--contracts-dir", contracts.to_str().unwrap()]);
    Command::new(env!("CARGO_BIN_EXE_xpile"))
        .args(&args)
        .output()
        .expect("run xpile diamond")
}

#[test]
fn format_json_matches_json_alias_byte_for_byte() {
    let by_format = run_diamond(&["--format", "json"]);
    let by_alias = run_diamond(&["--json"]);
    assert!(
        by_format.status.success(),
        "--format json failed: {}",
        String::from_utf8_lossy(&by_format.stderr)
    );
    assert_eq!(by_format.status.code(), by_alias.status.code());
    assert_eq!(by_format.stdout, by_alias.stdout);
}

#[test]
fn format_human_matches_default_output() {
    let by_format = run_diamond(&["--format", "human"]);
    let by_default = run_diamond(&[]);
    assert!(by_format.status.success());
    assert_eq!(by_format.stdout, by_default.stdout);
}

#[test]
fn unknown_format_is_a_usage_error() {
    let out = run_diamond(&["--format", "xml"]);
    assert_eq!(out.status.code(), Some(2));
}
