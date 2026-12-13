//! readme-root falsifier (xpile#2196): `pv-readme --check` must REFUSE each planted
//! README defect, or the readme-root shape is never shown able to fail. Four
//! refusal cases each plant one defect and must exit 1 naming it. Two pass controls
//! must pass: the committed README, and the unrun command in a `text` fence.
//! Refusals must also name the defect, so a checker that refuses everything fails.
//!
//! Each test is `#[ignore]`d: it needs `pv-readme` (aprender-contracts-cli 0.72.3)
//! on PATH, which the default run does not install. The readme-shape-nightly workflow
//! installs it and runs these with `--ignored`. Without the tool, or with a README
//! that does not conform, a case panics `NOT MEASURED`; it never reports a pass.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const UNRUN: &str = "xpile-readme-falsifier-never-run --planted";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize repo root")
}

fn base_readme() -> String {
    fs::read_to_string(repo_root().join("README.md")).expect("README.md is readable")
}

/// `pv-readme --check` on `file` from the repo root: (exit code, stdout+stderr).
fn check(file: &Path) -> (i32, String) {
    let out = Command::new("pv-readme")
        .args(["--check", "--readme"])
        .arg(file)
        .args(["--contracts", "contracts"])
        .current_dir(repo_root())
        .output()
        .unwrap_or_else(|e| panic!("NOT MEASURED: pv-readme is not on PATH: {e}"));
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code().unwrap_or(-1), text)
}

/// Exit `want`; a refusal must also name `needle`, or a checker that refuses
/// everything would pass every refusal case. A base README that does not conform
/// makes every refusal meaningless, so it is checked first.
fn expect_exit(want: i32, needle: &str, file: &Path) {
    let (base, out) = check(&repo_root().join("README.md"));
    assert_eq!(base, 0, "NOT MEASURED: README.md does not conform:\n{out}");
    let (got, out) = check(file);
    assert_eq!(got, want, "exit {got}, want {want}:\n{out}");
    assert!(
        out.contains(needle),
        "exit {got}, output does not name `{needle}`:\n{out}"
    );
}

/// A scratch file `name` holding `text`, in a directory this case owns.
fn scratch(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xpile-readme-shape-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("create scratch dir");
    let file = dir.join(name);
    fs::write(&file, text).expect("write plant");
    file
}

/// The README with each line starting `prefix` replaced by `replacement`; an empty
/// replacement drops it. A plant that changes nothing is not measured.
fn plant(prefix: &str, replacement: &str) -> String {
    let base = base_readme();
    let mut out = String::new();
    for line in base.lines() {
        if !line.starts_with(prefix) {
            out.push_str(line);
            out.push('\n');
        } else if !replacement.is_empty() {
            out.push_str(replacement);
            out.push('\n');
        }
    }
    assert_ne!(
        out, base,
        "NOT MEASURED: the plant for `{prefix}` changed nothing"
    );
    out
}

#[test]
#[ignore = "needs pv-readme on PATH; readme-shape-nightly runs it with --ignored"]
fn base_readme_conforms() {
    let (got, out) = check(&repo_root().join("README.md"));
    assert_eq!(got, 0, "NOT MEASURED: README.md does not conform:\n{out}");
}

#[test]
#[ignore = "needs pv-readme on PATH; readme-shape-nightly runs it with --ignored"]
fn unrun_bash_claim_is_refused_by_name() {
    let text = format!("{}\n```bash\n{UNRUN}\n```\n", base_readme());
    let file = scratch("unrun.md", &text);
    expect_exit(
        1,
        &format!("readme:verifiedCommand unresolved: {UNRUN}"),
        &file,
    );
}

#[test]
#[ignore = "needs pv-readme on PATH; readme-shape-nightly runs it with --ignored"]
fn same_command_in_text_fence_passes() {
    let text = format!("{}\n```text\n{UNRUN}\n```\n", base_readme());
    let file = scratch("text.md", &text);
    expect_exit(0, "", &file);
}

#[test]
#[ignore = "needs pv-readme on PATH; readme-shape-nightly runs it with --ignored"]
fn missing_kind_is_refused() {
    let file = scratch("no-kind.md", &plant("kind:", ""));
    expect_exit(1, "readme/kind", &file);
}

#[test]
#[ignore = "needs pv-readme on PATH; readme-shape-nightly runs it with --ignored"]
fn absent_entrypoint_is_refused() {
    let text = plant("entrypoints:", "entrypoints: [readme-falsifier-absent.rs]");
    let file = scratch("no-entry.md", &text);
    expect_exit(1, "readme/entrypoint", &file);
}

#[test]
#[ignore = "needs pv-readme on PATH; readme-shape-nightly runs it with --ignored"]
fn malformed_schema_version_is_refused() {
    let file = scratch(
        "bad-schema.md",
        &plant("schema_version:", "schema_version: \"one\""),
    );
    expect_exit(1, "schemaVersion", &file);
}
