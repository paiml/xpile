//! Integration witness for `xpile surface` (`UG-S1`, `paiml-surface/v1`).

use serde_json::Value;
use std::collections::BTreeSet;
use std::process::{Command, Output};

const VALID_INTENTS: &[&str] = &["ask", "observe", "plan", "act", "change", "repair"];

fn run_xpile(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xpile"))
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to run `xpile {}`: {e}", args.join(" ")))
}

fn help_subcommands() -> BTreeSet<String> {
    let out = run_xpile(&["--help"]);
    assert!(
        out.status.success(),
        "`xpile --help` exited {:?}",
        out.status.code()
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let mut names = BTreeSet::new();
    let mut in_commands = false;
    for line in text.lines() {
        if line.starts_with("Commands:") {
            in_commands = true;
            continue;
        }
        if in_commands {
            if line.trim().is_empty() || !line.starts_with("  ") {
                break;
            }
            if let Some(name) = line.split_whitespace().next() {
                if name != "help" {
                    names.insert(name.to_string());
                }
            }
        }
    }
    assert!(
        names.len() > 3,
        "failed to parse subcommands from `xpile --help`: {names:?}"
    );
    names
}

#[test]
fn surface_json_matches_help_and_intents() {
    let by_format = run_xpile(&["surface", "--format", "json"]);
    assert!(
        by_format.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&by_format.stderr)
    );

    let by_alias = run_xpile(&["surface", "--json"]);
    assert!(
        by_alias.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&by_alias.stderr)
    );
    assert_eq!(
        by_format.stdout, by_alias.stdout,
        "`--json` alias must match `--format json`"
    );

    let doc: Value = serde_json::from_slice(&by_format.stdout).expect("valid JSON");
    assert_eq!(doc["schema"], "paiml-surface/v1");
    assert_eq!(doc["tool"], "xpile");
    assert!(!doc["version"].as_str().unwrap_or("").is_empty());

    let commands = doc["commands"].as_array().expect("`commands` array");
    let mut listed = BTreeSet::new();
    for cmd in commands {
        let name = cmd["name"].as_str().expect("command name");
        let intent = cmd["intent"].as_str().expect("command intent");
        assert!(
            VALID_INTENTS.contains(&intent),
            "command `{name}` has invalid intent `{intent}`"
        );
        assert!(
            cmd["args"].is_array(),
            "command `{name}` missing `args` array"
        );
        let help = run_xpile(&[name, "--help"]);
        assert!(help.status.success(), "`xpile {name} --help` failed");
        listed.insert(name.to_string());
    }

    let expected = help_subcommands();
    assert_eq!(
        listed, expected,
        "surface command set must match `xpile --help`"
    );
}

#[test]
fn surface_deterministic_and_invalid_format_refused() {
    let first = run_xpile(&["surface", "--format", "json"]);
    let second = run_xpile(&["surface", "--format", "json"]);
    assert!(first.status.success());
    assert!(second.status.success());
    assert_eq!(
        first.stdout, second.stdout,
        "surface JSON must be deterministic"
    );

    let human = run_xpile(&["surface", "--format", "human"]);
    assert!(human.status.success(), "`--format human` must succeed");
    assert!(String::from_utf8_lossy(&human.stdout).contains("paiml-surface/v1"));

    let bogus = run_xpile(&["surface", "--format", "bogus"]);
    assert_eq!(
        bogus.status.code(),
        Some(2),
        "`--format bogus` is bad usage and must exit 2"
    );
}

#[test]
fn surface_unknown_flag_exits_two() {
    let out = run_xpile(&["surface", "--no-such-flag"]);
    assert_eq!(out.status.code(), Some(2), "an unknown flag must exit 2");
}
