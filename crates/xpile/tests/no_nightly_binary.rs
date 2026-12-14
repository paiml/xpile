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

use std::collections::HashMap;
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
    is_nightly_word(rest)
}

/// `nightly`, or `nightly` then a non-alphanumeric char: the one test for tags and bindings.
fn is_nightly_word(s: &str) -> bool {
    s.strip_prefix("nightly")
        .is_some_and(|tail| !tail.starts_with(|c: char| c.is_ascii_alphanumeric()))
}

fn is_ident(s: &str) -> bool {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    !s.is_empty() && s.chars().all(ok)
}

/// Records a line's binding (`NAME=v`, YAML `NAME: v`, or a GITHUB_OUTPUT/ENV write).
/// A non-nightly rebinding forgets the name.
fn note_binding(low: &str, vars: &mut HashMap<String, String>) {
    let binding = if low.contains("github_output") || low.contains("github_env") {
        let head = low.split(">>").next().unwrap_or("");
        head.split_once('=').and_then(|(lhs, rhs)| {
            let name = lhs
                .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .next()?;
            Some((name, rhs))
        })
    } else {
        let line = low.trim_start().trim_start_matches("export ").trim_start();
        match line.split_once('=') {
            Some((lhs, rhs)) if is_ident(lhs) => Some((lhs, rhs)),
            _ => line.split_once(':').filter(|(k, _)| is_ident(k)),
        }
    };
    let Some((name, rhs)) = binding.filter(|(n, _)| is_ident(n)) else {
        return;
    };
    let value = rhs.trim().trim_matches(['"', '\'']);
    let value = value.split_whitespace().next().unwrap_or("");
    if is_nightly_word(value) {
        vars.insert(name.to_string(), value.to_string());
    } else {
        vars.remove(name);
    }
}

/// Substitutes nightly-bound names: `${{ a.b.X }}` by last segment, then shell `$X` / `${X}`.
/// Identifier boundaries, so `$TAGS` never reads as `$TAG`.
fn expand_nightly_refs(line: &str, vars: &HashMap<String, String>) -> String {
    if vars.is_empty() {
        return line.to_string();
    }
    let mut actions = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("${{") {
        let Some(len) = rest[at..].find("}}") else {
            break;
        };
        actions.push_str(&rest[..at]);
        let inner = rest[at + 3..at + len].trim();
        match vars.get(inner.rsplit('.').next().unwrap_or("")) {
            Some(v) => actions.push_str(v),
            None => actions.push_str(&rest[at..at + len + 2]),
        }
        rest = &rest[at + len + 2..];
    }
    actions.push_str(rest);

    let mut out = String::with_capacity(actions.len());
    let mut rest = actions.as_str();
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let braced = after.starts_with('{');
        let body = if braced { &after[1..] } else { after };
        let name_len = body
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let name = &body[..name_len];
        let closed = braced && body[name_len..].starts_with('}');
        let skip = at + 1 + usize::from(braced) + name_len + usize::from(closed);
        match vars.get(name) {
            Some(v) if name_len > 0 && (!braced || closed) => {
                out.push_str(v);
                rest = &rest[skip..];
            }
            _ => {
                out.push('$');
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    out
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

fn scan_text(display_path: &str, content: &str) -> Vec<String> {
    let mut hits = Vec::new();
    // Variables bound to a nightly tag so far, in file order (name -> value).
    let mut vars: HashMap<String, String> = HashMap::new();
    for (idx, raw) in content.lines().enumerate() {
        let lineno = idx + 1;
        let low = raw.to_ascii_lowercase();
        if has_hard_requirement_claim(&low) {
            hits.push(format!(
                "{display_path}:{lineno}: stale nightly-binary hard-requirement claim (R297)"
            ));
        }
        if low.trim_start().starts_with('#') {
            continue;
        }
        // The sink checks read the line with nightly-bound variables substituted in.
        let sink = expand_nightly_refs(&low, &vars);
        note_binding(&low, &mut vars);
        if is_nightly_tag_name(&sink) {
            hits.push(format!(
                "{display_path}:{lineno}: nightly release tag_name is banned (R297)"
            ));
        }
        if is_gh_release_nightly(&sink) {
            hits.push(format!(
                "{display_path}:{lineno}: nightly binary gh release command is banned (R297)"
            ));
        }
        if has_delimited_path(&sink, "releases/tags/nightly", false)
            || has_delimited_path(&sink, "releases/download/nightly", false)
        {
            hits.push(format!(
                "{display_path}:{lineno}: nightly release URL/API path is banned (R297)"
            ));
        }
        if has_delimited_path(&sink, "refs/tags/nightly", true)
            || has_delimited_path(&sink, "git/ref/tags/nightly", true)
            || has_delimited_path(&sink, "git/refs/tags/nightly", true)
        {
            hits.push(format!(
                "{display_path}:{lineno}: nightly git tag ref manipulation is banned (R297)"
            ));
        }
        if has_nightly_artifact_name(&sink) {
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
        "name: Miri\njobs:\n  miri:\n    steps:\n      - uses: dtolnay/rust-toolchain@nightly\n      - run: cargo +nightly miri test\n",
    )
    .expect("write miri.yml");
    fs::write(
        dir.join(".github/workflows/release.yml"),
        "name: Release\n# Spec ref: NIGHTLY-001\njobs:\n  rel:\n    steps:\n      - run: gh release upload \"$GITHUB_REF_NAME\" app.tar.gz\n",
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
        (
            "shell-var-gh-release-upload",
            ".github/workflows/release.yml",
            "jobs:\n  r:\n    steps:\n      - run: |\n          TAG=nightly\n          gh release upload \"$TAG\" bin.tar.gz --clobber\n",
        ),
        (
            "yaml-env-tag-name",
            ".github/workflows/release.yml",
            "jobs:\n  r:\n    env:\n      REL: nightly\n    steps:\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ env.REL }}\n",
        ),
        (
            "github-output-release-create",
            ".github/workflows/release.yml",
            "jobs:\n  m:\n    steps:\n      - id: meta\n        run: echo \"tag=nightly\" >> \"$GITHUB_OUTPUT\"\n  r:\n    steps:\n      - run: gh release create ${{ steps.meta.outputs.tag }} artifacts/*\n",
        ),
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

#[test]
fn self_test_expanded_clean_controls_pass() {
    // Controls: nightly toolchain into a non-release sink; versioned tag into a release sink.
    let cases = [
        (
            "nightly-toolchain-var",
            "jobs:\n  miri:\n    env:\n      TOOLCHAIN: nightly\n    steps:\n      - uses: dtolnay/rust-toolchain@nightly\n      - run: cargo +$TOOLCHAIN miri test\n",
        ),
        (
            "versioned-tag-var",
            "jobs:\n  r:\n    steps:\n      - run: |\n          TAG=v1.2.3\n          gh release upload \"$TAG\" x.tar.gz\n",
        ),
    ];
    for (name, body) in cases {
        let dir = scratch(name);
        fs::create_dir_all(dir.join(".github/workflows")).expect("mkdir workflows");
        fs::write(dir.join(".github/workflows/ci.yml"), body).expect("write control");
        let report = scan_root(&dir).expect("clean control scans");
        let _ = fs::remove_dir_all(&dir);
        assert!(
            report.violations.is_empty(),
            "clean control [{name}] was flagged: {:?}",
            report.violations
        );
    }
}
