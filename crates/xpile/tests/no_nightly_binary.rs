//! R297 — falsifier banning stale nightly binary release publishing in `.github/workflows/`
//! and `scripts/` (pure Rust because XPILE-SHELLPOLICY-001 forbids `.sh` files outside
//! `crates/xpile/tests/fixtures/` and `crates/xpile/examples/inputs/`).
//!
//! Banned patterns:
//! - `nightly binary built is hard requirement` (even in comments)
//! - `tag_name: nightly`
//! - `gh release (create|upload|edit|delete) ... nightly`
//! - `releases/tags/nightly` or `releases/download/nightly`
//! - `refs/tags/nightly` or `git/ref(s)/tags/nightly`
//! - `-nightly-(linux|darwin|macos|windows|x86_64|aarch64)`
//!
//! Allowed patterns:
//! - `dtolnay/rust-toolchain@nightly`, `cargo +nightly`, `rustup toolchain install nightly`
//! - `NIGHTLY-NNN` spec/ticket IDs (e.g. `NIGHTLY-001`)
//! - Tagged release workflows (`v*`) and nightly CI/benchmark schedules.
//!
//! Scanned trees: `.github/workflows/*.{yml,yaml}`, every file under `.github/actions/`
//! (composite actions), and every file under `scripts/`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize repo root")
}

#[derive(Debug, PartialEq, Eq)]
enum ScanError {
    MissingWorkflowsDir(PathBuf),
    AntiVacuityZeroWorkflows(PathBuf),
    Io(String),
}

#[derive(Debug)]
struct ScanReport {
    workflows_scanned: usize,
    scripts_scanned: usize,
    violations: Vec<String>,
}

fn is_nightly_tag_name(low: &str) -> bool {
    let Some(pos) = low.find("tag_name:") else {
        return false;
    };
    let rest = low[pos + "tag_name:".len()..].trim_start();
    let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest);
    // Any `nightly*` tag whose name continues with a non-alphanumeric char is banned
    // (`nightly`, `nightly-xpile`, `nightly_x`, `nightly"`, `nightly #...`).
    rest.strip_prefix("nightly")
        .is_some_and(|tail| !tail.starts_with(|c: char| c.is_ascii_alphanumeric()))
}

fn is_gh_release_nightly(low: &str) -> bool {
    let tokens: Vec<&str> = low.split_whitespace().collect();
    for (i, tok) in tokens.iter().enumerate() {
        if *tok != "gh" {
            continue;
        }
        // `gh -R "$REPO" release upload ...`: flags and their values may sit before `release`.
        let window_end = (i + 9).min(tokens.len());
        for j in i + 1..window_end {
            if tokens[j] == "release"
                && j + 1 < tokens.len()
                && matches!(tokens[j + 1], "create" | "upload" | "edit" | "delete")
                && tokens[j + 2..].iter().any(|t| t.contains("nightly"))
            {
                return true;
            }
        }
    }
    false
}

fn has_delimited_path(low: &str, needle: &str, allow_git_suffix: bool) -> bool {
    let mut start = 0;
    while let Some(rel) = low[start..].find(needle) {
        let end = start + rel + needle.len();
        let tail = &low[end..];
        let ok = tail.is_empty()
            || tail.starts_with('/')
            || tail.starts_with('"')
            || tail.starts_with('\'')
            || tail.starts_with(' ')
            || tail.starts_with('\t')
            || (allow_git_suffix && (tail.starts_with('^') || tail.starts_with('{')));
        if ok {
            return true;
        }
        start = end;
    }
    false
}

fn has_hard_requirement_claim(low: &str) -> bool {
    let words: Vec<&str> = low.split_whitespace().collect();
    words
        .windows(6)
        .any(|w| w == ["nightly", "binary", "built", "is", "hard", "requirement"])
        || low.contains("nightly binary built is hard requirement")
}

fn has_nightly_artifact_name(low: &str) -> bool {
    [
        "-nightly-linux",
        "-nightly-darwin",
        "-nightly-macos",
        "-nightly-windows",
        "-nightly-x86_64",
        "-nightly-aarch64",
    ]
    .iter()
    .any(|p| low.contains(p))
}

fn record_if_nightly(vars: &mut BTreeSet<String>, k: &str, v: &str) {
    let k = k.trim();
    let ident = !k.is_empty()
        && !k.as_bytes()[0].is_ascii_digit()
        && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let v = v
        .trim()
        .trim_end_matches(';')
        .trim_matches(['"', '\''])
        .trim_end_matches("\\n");
    let nightly = v
        .strip_prefix("nightly")
        .is_some_and(|t| !t.starts_with(|c: char| c.is_ascii_alphanumeric()));
    if ident && nightly {
        vars.insert(k.to_string());
    }
}

fn collect_shell_vars(trimmed: &str, vars: &mut BTreeSet<String>) {
    let all = trimmed.contains("github_output") || trimmed.contains("github_env");
    for tok in trimmed.split([' ', '\t', ';', '(', ')']) {
        if let Some((k, v)) = tok.trim_matches(['"', '\'']).split_once('=') {
            record_if_nightly(vars, k, v);
        } else if !all
            && !matches!(
                tok,
                "" | "export" | "local" | "readonly" | "-" | "run:" | "|"
            )
        {
            break;
        }
    }
}

fn collect_nightly_vars(content: &str) -> BTreeSet<String> {
    let (mut vars, mut env_indent) = (BTreeSet::new(), None);
    for raw in content.lines() {
        let low = raw.to_ascii_lowercase();
        let trimmed = low.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = low.len() - trimmed.len();
        if env_indent.is_some_and(|ei| indent <= ei) {
            env_indent = None;
        }
        if env_indent.is_some() {
            if let Some((k, v)) = trimmed.split_once(':') {
                record_if_nightly(&mut vars, k, v.split(" #").next().unwrap_or(v));
            }
        }
        if trimmed == "env:" || trimmed.starts_with("env: #") {
            env_indent = Some(indent);
        }
        collect_shell_vars(trimmed, &mut vars);
    }
    vars
}

fn try_expand_gha(rest: &str, vars: &BTreeSet<String>) -> Option<usize> {
    let end = rest.strip_prefix("${{")?.find("}}")?;
    let hit = rest[3..3 + end]
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .any(|t| {
            t.rsplit_once('.').is_some_and(|(p, v)| {
                vars.contains(v)
                    && (p == "env" || p == "vars" || p == "inputs" || p.ends_with(".outputs"))
            })
        });
    hit.then_some(end + 5)
}

fn try_expand_shell(rest: &str, vars: &BTreeSet<String>) -> Option<usize> {
    let after = rest.strip_prefix('$')?;
    let braced = after.starts_with('{');
    let body = after.strip_prefix('{').unwrap_or(after);
    let len = body
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    let closed = !braced || body.as_bytes().get(len) == Some(&b'}');
    (closed && len > 0 && vars.contains(&body[..len])).then_some(1 + len + usize::from(braced) * 2)
}

fn expand_nightly_vars(low: &str, vars: &BTreeSet<String>) -> String {
    if vars.is_empty() || !low.contains('$') {
        return low.to_string();
    }
    let (mut out, mut i) = (String::with_capacity(low.len()), 0);
    while i < low.len() {
        let rest = &low[i..];
        if let Some(skip) = try_expand_gha(rest, vars).or_else(|| try_expand_shell(rest, vars)) {
            out.push_str("nightly");
            i += skip;
            continue;
        }
        let ch = rest.chars().next().expect("utf8");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn scan_text(display_path: &str, content: &str) -> Vec<String> {
    let vars = collect_nightly_vars(content);
    let mut hits = Vec::new();
    for (idx, raw) in content.lines().enumerate() {
        let lineno = idx + 1;
        let raw_low = raw.to_ascii_lowercase();
        if has_hard_requirement_claim(&raw_low) {
            hits.push(format!(
                "{display_path}:{lineno}: stale nightly-binary hard-requirement claim (R297)"
            ));
        }
        if raw_low.trim_start().starts_with('#') {
            continue;
        }
        let low = expand_nightly_vars(&raw_low, &vars);
        if is_nightly_tag_name(&low) {
            hits.push(format!(
                "{display_path}:{lineno}: nightly release tag_name is banned (R297)"
            ));
        }
        if is_gh_release_nightly(&low) {
            hits.push(format!(
                "{display_path}:{lineno}: nightly binary gh release command is banned (R297)"
            ));
        }
        if has_delimited_path(&low, "releases/tags/nightly", false)
            || has_delimited_path(&low, "releases/download/nightly", false)
        {
            hits.push(format!(
                "{display_path}:{lineno}: nightly release URL/API path is banned (R297)"
            ));
        }
        if has_delimited_path(&low, "refs/tags/nightly", true)
            || has_delimited_path(&low, "git/ref/tags/nightly", true)
            || has_delimited_path(&low, "git/refs/tags/nightly", true)
        {
            hits.push(format!(
                "{display_path}:{lineno}: nightly git tag ref manipulation is banned (R297)"
            ));
        }
        if has_nightly_artifact_name(&low) {
            hits.push(format!(
                "{display_path}:{lineno}: nightly binary artifact naming is banned (R297)"
            ));
        }
    }
    hits
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), ScanError> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| ScanError::Io(format!("read_dir {}: {e}", dir.display())))?
        .map(|entry| {
            entry
                .map(|e| e.path())
                .map_err(|e| ScanError::Io(format!("dir entry in {}: {e}", dir.display())))
        })
        .collect::<Result<Vec<PathBuf>, _>>()?;
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_files_recursive(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn scan_root(root: &Path) -> Result<ScanReport, ScanError> {
    let wf_dir = root.join(".github/workflows");
    if !wf_dir.is_dir() {
        return Err(ScanError::MissingWorkflowsDir(wf_dir));
    }

    let mut wf_files: Vec<PathBuf> = fs::read_dir(&wf_dir)
        .map_err(|e| ScanError::Io(format!("read_dir {}: {e}", wf_dir.display())))?
        .map(|entry| {
            entry
                .map(|e| e.path())
                .map_err(|e| ScanError::Io(format!("dir entry in {}: {e}", wf_dir.display())))
        })
        .collect::<Result<Vec<PathBuf>, _>>()?
        .into_iter()
        .filter(|p| {
            p.is_file() && matches!(p.extension().and_then(|e| e.to_str()), Some("yml" | "yaml"))
        })
        .collect();
    wf_files.sort();

    if wf_files.is_empty() {
        return Err(ScanError::AntiVacuityZeroWorkflows(wf_dir));
    }

    let mut violations = Vec::new();
    for wf in &wf_files {
        let content = fs::read_to_string(wf)
            .map_err(|e| ScanError::Io(format!("read {}: {e}", wf.display())))?;
        let rel = wf.strip_prefix(root).unwrap_or(wf).display().to_string();
        violations.extend(scan_text(&rel, &content));
    }

    // Composite actions run `gh` steps on behalf of workflows, so they are scanned too.
    let actions_dir = root.join(".github/actions");
    let mut action_files = Vec::new();
    if actions_dir.is_dir() {
        collect_files_recursive(&actions_dir, &mut action_files)?;
        for af in &action_files {
            let content = fs::read_to_string(af)
                .map_err(|e| ScanError::Io(format!("read {}: {e}", af.display())))?;
            let rel = af.strip_prefix(root).unwrap_or(af).display().to_string();
            violations.extend(scan_text(&rel, &content));
        }
    }

    let scripts_dir = root.join("scripts");
    let mut script_files = Vec::new();
    if scripts_dir.is_dir() {
        collect_files_recursive(&scripts_dir, &mut script_files)?;
        for sf in &script_files {
            let content = fs::read_to_string(sf)
                .map_err(|e| ScanError::Io(format!("read {}: {e}", sf.display())))?;
            let rel = sf.strip_prefix(root).unwrap_or(sf).display().to_string();
            violations.extend(scan_text(&rel, &content));
        }
    }

    Ok(ScanReport {
        workflows_scanned: wf_files.len(),
        scripts_scanned: script_files.len() + action_files.len(),
        violations,
    })
}

fn scratch(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir()
        .join("xpile-no-nightly-binary")
        .join(format!(
            "{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

#[test]
fn repo_has_no_stale_nightly_binary_publishing() {
    let root = repo_root();
    let report = scan_root(&root).expect("scan_root must succeed and find workflows");
    assert!(
        report.workflows_scanned >= 1,
        "anti-vacuity: expected at least 1 workflow"
    );
    assert!(
        report.violations.is_empty(),
        "stale R297 nightly binary publishing found (scanned {} workflow(s), {} script(s)):\n{}",
        report.workflows_scanned,
        report.scripts_scanned,
        report.violations.join("\n")
    );
    eprintln!(
        "no-nightly-binary: scanned {} workflow(s) and {} script(s), 0 violations",
        report.workflows_scanned, report.scripts_scanned
    );
}

#[test]
fn self_test_clean_toolchain_and_spec_ids_pass() {
    let dir = scratch("clean");
    fs::create_dir_all(dir.join(".github/workflows")).expect("mkdir workflows");
    fs::create_dir_all(dir.join("scripts")).expect("mkdir scripts");
    fs::write(
        dir.join(".github/workflows/miri.yml"),
        "name: Miri\nenv:\n  TOOLCHAIN: nightly\njobs:\n  miri:\n    steps:\n      - uses: dtolnay/rust-toolchain@nightly\n      - run: cargo +$TOOLCHAIN miri test\n",
    )
    .expect("write miri.yml");
    fs::write(
        dir.join(".github/workflows/release.yml"),
        "name: Release\n# Spec ref: NIGHTLY-001\njobs:\n  rel:\n    steps:\n      - run: TAG=\"v1.2.3\" gh release upload \"$TAG\" app.tar.gz\n",
    )
    .expect("write release.yml");
    fs::write(
        dir.join("scripts/ok.sh"),
        "#!/usr/bin/env bash\n# Ticket: NIGHTLY-001\necho ok\n",
    )
    .expect("write ok.sh");

    let report = scan_root(&dir).expect("clean fixture scans");
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(report.workflows_scanned, 2);
    assert_eq!(report.scripts_scanned, 1);
    assert!(
        report.violations.is_empty(),
        "clean fixture had unexpected violations: {:?}",
        report.violations
    );
}

#[test]
fn self_test_known_bad_fixtures_fail_loudly() {
    let cases = [
        (
            "tag-name-nightly",
            ".github/workflows/nightly.yml",
            "jobs:\n  r:\n    steps:\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: nightly\n",
        ),
        (
            "gh-release-delete",
            ".github/workflows/nightly.yml",
            "jobs:\n  r:\n    steps:\n      - run: gh release delete nightly --yes --cleanup-tag\n",
        ),
        (
            "gh-release-create",
            ".github/workflows/nightly.yml",
            "jobs:\n  r:\n    steps:\n      - run: gh release create nightly artifacts/*\n",
        ),
        (
            "gh-release-upload",
            ".github/workflows/nightly.yml",
            "jobs:\n  r:\n    steps:\n      - run: gh release upload nightly bin.tar.gz --clobber\n",
        ),
        (
            "gh-release-edit",
            ".github/workflows/nightly.yml",
            "jobs:\n  r:\n    steps:\n      - run: gh release edit nightly --prerelease\n",
        ),
        (
            "releases-tags-nightly",
            ".github/workflows/nightly.yml",
            "jobs:\n  r:\n    steps:\n      - run: gh api repos/paiml/xpile/releases/tags/nightly\n",
        ),
        (
            "releases-download-nightly",
            "scripts/install.sh",
            "#!/usr/bin/env bash\ncurl -fsSL https://github.com/paiml/xpile/releases/download/nightly/xpile.tar.gz\n",
        ),
        (
            "nightly-linux-artifact",
            ".github/workflows/nightly.yml",
            "jobs:\n  b:\n    steps:\n      - run: cp target/release/xpile staged/xpile-nightly-linux-x86_64\n",
        ),
        (
            "hard-requirement-claim",
            "scripts/check.sh",
            "#!/usr/bin/env bash\n# nightly binary built is hard requirement\n",
        ),
        (
            "gh-flag-before-release-upload",
            ".github/workflows/nightly.yml",
            "jobs:\n  r:\n    steps:\n      - run: gh -R \"$REPO\" release upload nightly x.tar.gz\n",
        ),
        (
            "composite-action-release-upload",
            ".github/actions/publish/action.yml",
            "name: publish\nruns:\n  using: composite\n  steps:\n    - shell: bash\n      run: gh release upload nightly x.tar.gz\n",
        ),
        (
            "tag-name-nightly-suffix",
            ".github/workflows/release.yml",
            "jobs:\n  r:\n    steps:\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: nightly-xpile\n",
        ),
        ("shell-var-gh-release", ".github/workflows/nightly.yml", "jobs:\n  r:\n    steps:\n      - run: |\n          TAG=\"nightly\"\n          gh release create \"$TAG\" artifacts/*\n"),
        ("env-var-tag-name", ".github/workflows/release.yml", "env:\n  RELEASE_TAG: nightly-xpile\njobs:\n  r:\n    steps:\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ env.RELEASE_TAG }}\n"),
        ("step-output-tag-name", ".github/workflows/release.yml", "jobs:\n  r:\n    steps:\n      - id: tag\n        run: echo \"tag=nightly\" >> \"$GITHUB_OUTPUT\"\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ steps.tag.outputs.tag }}\n"),
    ];

    for (name, rel_path, body) in cases {
        let dir = scratch(name);
        fs::create_dir_all(dir.join(".github/workflows")).expect("mkdir workflows");
        if !rel_path.starts_with(".github/workflows/") {
            fs::write(dir.join(".github/workflows/ci.yml"), "name: CI\non: push\n")
                .expect("write ci.yml");
        }
        if let Some(parent) = dir.join(rel_path).parent() {
            fs::create_dir_all(parent).expect("mkdir fixture parent");
        }
        fs::write(dir.join(rel_path), body).expect("write fixture");
        let report = scan_root(&dir).expect("bad fixture scans");
        let _ = fs::remove_dir_all(&dir);
        assert!(
            !report.violations.is_empty(),
            "known-bad fixture [{name}] must fail loudly"
        );
    }
}

#[test]
fn self_test_anti_vacuity_rejects_empty_and_missing_workflows() {
    let empty = scratch("empty");
    fs::create_dir_all(empty.join(".github/workflows")).expect("mkdir empty workflows");
    let res = scan_root(&empty);
    let _ = fs::remove_dir_all(&empty);
    assert!(
        matches!(res, Err(ScanError::AntiVacuityZeroWorkflows(_))),
        "expected AntiVacuityZeroWorkflows, got {res:?}"
    );

    let missing = scratch("missing");
    let res = scan_root(&missing);
    let _ = fs::remove_dir_all(&missing);
    assert!(
        matches!(res, Err(ScanError::MissingWorkflowsDir(_))),
        "expected MissingWorkflowsDir, got {res:?}"
    );
}
