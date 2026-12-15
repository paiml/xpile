//! UG-S5 (#2214): `xpile diamond --format human|json`, with `--json` kept as an
//! alias.
//!
//! Falsifiers: `format_json_matches_json_alias_byte_for_byte` and
//! `format_human_matches_default_output`. Both fail on origin/main, where clap
//! rejects `--format` with exit 2.
//!
//! Precedence pin: `format_human_with_json_flag_prints_json`. It also fails on
//! origin/main, and it goes red if `--json` stops winning over `--format`.
//!
//! Guard: `unknown_format_is_a_usage_error`. It passes on origin/main (clap's
//! own check) and keeps a bad value a usage error.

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
fn format_human_with_json_flag_prints_json() {
    // `--json` wins over `--format human`, the same precedence as `program comply`.
    let combined = run_diamond(&["--format", "human", "--json"]);
    let by_alias = run_diamond(&["--json"]);
    let by_default = run_diamond(&[]);
    assert!(
        combined.status.success(),
        "--format human --json failed: {}",
        String::from_utf8_lossy(&combined.stderr)
    );
    assert_eq!(combined.stdout, by_alias.stdout);
    // Pins the JSON (not human) output independently of the alias comparison.
    assert_ne!(combined.stdout, by_default.stdout);
}

#[test]
fn unknown_format_is_a_usage_error() {
    let out = run_diamond(&["--format", "xml"]);
    assert_eq!(out.status.code(), Some(2));
}
