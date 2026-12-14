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
//! (composite actions), and every file under `scripts/`. Workflows and composite
//! `action.{yml,yaml}` files also get scope-aware expansion.

use serde_yaml::Value;
use std::collections::BTreeMap;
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

fn scan_text(display_path: &str, content: &str) -> Vec<String> {
    let mut hits = Vec::new();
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
        violations.extend(scan_workflow_scopes(&rel, &content));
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
            if matches!(
                af.file_name().and_then(|n| n.to_str()),
                Some("action.yml" | "action.yaml")
            ) {
                violations.extend(scan_composite_scopes(&rel, &content));
            }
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

type Vars = BTreeMap<String, String>;
type Outputs = BTreeMap<String, Vars>;

#[derive(Default)]
struct ScopeContext {
    inputs: Vars,
    outputs: Outputs,
}

fn lookup_at(tail: &str, vars: &Vars, ctx: &ScopeContext) -> Option<(String, usize)> {
    if let Some(inner) = tail.strip_prefix("${{") {
        let end = inner.find("}}")?;
        let expr = inner[..end].trim();
        let value = if let Some(name) = expr.strip_prefix("env.") {
            vars.get(name)?
        } else if let Some(name) = expr.strip_prefix("inputs.") {
            ctx.inputs.get(name)?
        } else {
            let (id, name) = expr.strip_prefix("steps.")?.split_once(".outputs.")?;
            ctx.outputs.get(id)?.get(name)?
        };
        return Some((value.clone(), end + 5));
    }
    if let Some(inner) = tail.strip_prefix("${") {
        let end = inner.find('}')?;
        return Some((vars.get(&inner[..end])?.clone(), end + 3));
    }
    let body = &tail[1..];
    let n = body.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    let n = n.unwrap_or(body.len());
    Some((vars.get(&body[..n])?.clone(), n + 1))
}

fn expand(text: &str, vars: &Vars, ctx: &ScopeContext) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('$') {
        out.push_str(&rest[..pos]);
        let hit = lookup_at(&rest[pos..], vars, ctx);
        let (value, used) = hit.unwrap_or(("$".to_string(), 1));
        out.push_str(&value);
        rest = &rest[pos + used..];
    }
    out.push_str(rest);
    out
}

fn strip_keyword<'a>(s: &'a str, kw: &str) -> &'a str {
    s.strip_prefix(kw)
        .filter(|rest| rest.starts_with([' ', '\t']))
        .map_or(s, str::trim_start)
}

fn assignment(seg: &str) -> Option<(String, String)> {
    let seg = strip_keyword(seg.trim_start(), "export");
    let (name, raw) = seg.split_once('=')?;
    let ident = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    if !(ident && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        return None;
    }
    let value = match raw.chars().next() {
        Some(q @ ('"' | '\'')) => raw[1..].split(q).next().unwrap_or_default(),
        _ => raw.split_whitespace().next().unwrap_or_default(),
    };
    Some((name.to_string(), value.to_string()))
}

/// `echo "k=v" >> "$GITHUB_OUTPUT"` (or `GITHUB_ENV`): the `(name, value)` the line writes.
fn file_write(line: &str, sink: &str) -> Option<(String, String)> {
    let (head, _) = line.split_once(">>").filter(|(_, t)| t.contains(sink))?;
    let head = strip_keyword(head.trim(), "echo");
    let (name, value) = head.trim_matches(['"', '\'']).split_once('=')?;
    Some((name.trim().to_string(), value.trim().to_string()))
}

fn expand_line(line: &str, local: &mut Vars, ctx: &ScopeContext) -> String {
    let mut out = Vec::new();
    for seg in line.split(';') {
        if let Some((name, raw)) = assignment(seg) {
            let value = expand(&raw, local, ctx);
            local.insert(name, value);
        }
        out.push(expand(seg, local, ctx));
    }
    out.join(";")
}

fn entries(node: Option<&Value>) -> impl Iterator<Item = (&Value, &Value)> {
    node.and_then(Value::as_mapping).into_iter().flatten()
}

fn read_env(node: Option<&Value>, vars: &mut Vars, ctx: &ScopeContext) {
    for (k, v) in entries(node) {
        if let (Some(name), Some(raw)) = (k.as_str(), v.as_str()) {
            let value = expand(raw, vars, ctx);
            vars.insert(name.to_string(), value);
        }
    }
}

/// Extract `inputs.<name>.default` string literals from a composite action's `inputs` mapping.
fn read_input_defaults(node: Option<&Value>) -> Vars {
    let mut inputs = Vars::new();
    for (k, v) in entries(node) {
        if let (Some(name), Some(default)) = (k.as_str(), v.get("default").and_then(Value::as_str))
        {
            inputs.insert(name.to_string(), default.to_string());
        }
    }
    inputs
}

/// Scope-aware pass over one workflow. It expands, in each step's `run` and `with` text, `env`
/// (workflow, job, step), `$X`, `${X}`, `${{ env.X }}` and `${{ steps.<id>.outputs.X }}`. Names
/// come only from `env` maps and from a command split on `;`, `&&` or `||` that starts with
/// `X=v` or `export X=v` (`v` is the first bare word or quoted string), or `echo "k=v" >> FILE`
/// to `GITHUB_ENV` or `GITHUB_OUTPUT`. Other text is not expanded. Unparseable YAML fails closed.
fn scan_workflow_scopes(display: &str, content: &str) -> Vec<String> {
    let doc: Value = match serde_yaml::from_str(content) {
        Ok(doc) => doc,
        Err(e) => return vec![format!("{display}: unparseable YAML: {e}")],
    };
    let empty_ctx = ScopeContext::default();
    let mut wf_env = Vars::new();
    read_env(doc.get("env"), &mut wf_env, &empty_ctx);
    let mut hits = Vec::new();
    for (job_key, job) in entries(doc.get("jobs")) {
        let job_name = job_key.as_str().unwrap_or("?");
        let mut job_vars = wf_env.clone();
        read_env(job.get("env"), &mut job_vars, &empty_ctx);
        let steps = job.get("steps").and_then(Value::as_sequence);
        hits.extend(scan_steps(
            &format!("{display}:{job_name}"),
            &mut job_vars,
            Vars::new(),
            steps.map_or(&[], Vec::as_slice),
        ));
    }
    hits
}

/// Scope-aware pass over one composite action (`runs.steps`). Expands `inputs.<name>` from
/// `inputs.<name>.default` and carries `GITHUB_ENV` writes across steps in a shared `Vars`.
fn scan_composite_scopes(display: &str, content: &str) -> Vec<String> {
    let doc: Value = match serde_yaml::from_str(content) {
        Ok(doc) => doc,
        Err(e) => return vec![format!("{display}: unparseable YAML: {e}")],
    };
    let inputs = read_input_defaults(doc.get("inputs"));
    let mut vars = Vars::new();
    let ctx = ScopeContext {
        inputs: inputs.clone(),
        outputs: Outputs::new(),
    };
    read_env(doc.get("env"), &mut vars, &ctx);
    let steps = doc
        .get("runs")
        .and_then(|runs| runs.get("steps"))
        .and_then(Value::as_sequence);
    scan_steps(display, &mut vars, inputs, steps.map_or(&[], Vec::as_slice))
}

/// Scope-aware pass over a sequence of workflow job steps or composite action steps.
fn scan_steps(at: &str, job_vars: &mut Vars, inputs: Vars, steps: &[Value]) -> Vec<String> {
    let mut hits = Vec::new();
    let mut ctx = ScopeContext {
        inputs,
        outputs: Outputs::new(),
    };
    for (idx, step) in steps.iter().enumerate() {
        let at = format!("{at}/step{}", idx + 1);
        let mut vars = job_vars.clone();
        read_env(step.get("env"), &mut vars, &ctx);
        let pairs = entries(step.get("with"));
        let with: String = pairs
            .filter_map(|(k, v)| {
                let val = expand(v.as_str()?, &vars, &ctx);
                Some(format!("{}: {val}\n", k.as_str()?))
            })
            .collect();
        hits.extend(scan_text(&format!("{at}/with"), &with));
        let Some(run) = step.get("run").and_then(Value::as_str) else {
            continue;
        };
        let (script, written) = expand_run(run, vars, &ctx, job_vars);
        hits.extend(scan_text(&format!("{at}/run"), &script));
        if let Some(id) = step.get("id").and_then(Value::as_str) {
            ctx.outputs.insert(id.to_string(), written);
        }
    }
    hits
}

fn expand_run(run: &str, vars: Vars, ctx: &ScopeContext, job_vars: &mut Vars) -> (String, Vars) {
    let (mut local, mut written, mut script) = (vars, Vars::new(), String::new());
    for line in run.replace("&&", ";").replace("||", ";").lines() {
        let expanded = expand_line(line, &mut local, ctx);
        for seg in expanded.split(';') {
            if let Some((k, v)) = file_write(seg, "GITHUB_OUTPUT") {
                written.insert(k, v);
            }
            if let Some((k, v)) = file_write(seg, "GITHUB_ENV") {
                job_vars.insert(k, v);
            }
        }
        script.push_str(&expanded);
        script.push('\n');
    }
    (script, written)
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
            "scope-env-write-then-release",
            ".github/workflows/nightly.yml",
            "jobs:\n  r:\n    steps:\n      - run: echo \"T=nightly\" >> \"$GITHUB_ENV\"\n      - run: gh release create \"$T\"\n",
        ),
        (
            "composite-action-env-write-then-release",
            ".github/actions/rel/action.yml",
            "name: rel\nruns:\n  using: composite\n  steps:\n    - shell: bash\n      run: echo \"T=nightly\" >> \"$GITHUB_ENV\"\n    - shell: bash\n      run: gh release create \"$T\"\n",
        ),
        (
            "composite-action-input-default-release",
            ".github/actions/rel/action.yml",
            "name: rel\ninputs:\n  tag:\n    default: nightly\nruns:\n  using: composite\n  steps:\n    - shell: bash\n      run: gh release create \"${{ inputs.tag }}\"\n",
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
fn scope_scan_expands_names_the_line_scanner_cannot_see() {
    let bad = [
        "jobs:\n  r:\n    steps:\n      - env: {V: nightly}\n        run: gh release upload t \"${V}\"\n",
        "jobs:\n  r:\n    env: {T: nightly}\n    steps:\n      - with: {tag_name: \"${{ env.T }}\"}\n",
        "jobs:\n  r:\n    steps:\n      - id: t\n        run: echo \"a=x\" >> \"$GITHUB_OUTPUT\"; echo \"tag=nightly\" >> \"$GITHUB_OUTPUT\"\n      - run: gh release create \"${{ steps.t.outputs.tag }}\"\n",
        "jobs:\n  r:\n    steps:\n      - run: echo \"T=nightly\" >> \"$GITHUB_ENV\"\n      - run: gh release create \"$T\"\n",
        "jobs:\n  r:\n    steps:\n      - run: |\n          true && V=nightly\n          gh release upload t \"$V\"\n",
    ];
    for yaml in bad {
        assert!(scan_text("wf.yml", yaml).is_empty(), "miss: {yaml}");
        assert!(
            !scan_workflow_scopes("wf.yml", yaml).is_empty(),
            "hit: {yaml}"
        );
    }
}

#[test]
fn scope_scan_keeps_names_inside_their_job_and_step() {
    let other_job = "jobs:\n  a:\n    env: {V: nightly}\n    steps: []\n  b:\n    steps:\n      - run: gh release upload t \"$V\"\n";
    let earlier = "jobs:\n  r:\n    steps:\n      - env: {V: nightly}\n        run: true\n      - run: gh release upload t \"$V\"\n";
    let shell = "jobs:\n  r:\n    steps:\n      - run: V=nightly; true\n      - run: gh release upload t \"$V\"\n";
    for yaml in [other_job, earlier, shell] {
        assert!(
            scan_workflow_scopes("wf.yml", yaml).is_empty(),
            "leak: {yaml}"
        );
    }
}

#[test]
fn scope_scan_clean_control_passes_and_bad_yaml_fails_closed() {
    let clean = "env:\n  TAG: v1.2.3\njobs:\n  r:\n    steps:\n      - run: echo \"done — ok\"\n      - run: gh release upload \"$TAG\" dist/x\n";
    assert!(scan_workflow_scopes("wf.yml", clean).is_empty());
    assert!(!scan_workflow_scopes("wf.yml", "jobs: [\n").is_empty());
}

#[test]
fn composite_scope_scan_handles_input_defaults_and_isolation() {
    let via_env = "inputs:\n  tag:\n    default: nightly\nruns:\n  using: composite\n  steps:\n    - env:\n        T: ${{ inputs.tag }}\n      run: gh release create \"$T\"\n";
    assert!(scan_text("action.yml", via_env).is_empty());
    assert!(!scan_composite_scopes("action.yml", via_env).is_empty());

    let no_default = "inputs:\n  tag:\n    required: true\nruns:\n  using: composite\n  steps:\n    - run: gh release create \"${{ inputs.tag }}\"\n";
    assert!(scan_composite_scopes("action.yml", no_default).is_empty());

    let clean_default = "inputs:\n  tag:\n    default: v1.2.3\nruns:\n  using: composite\n  steps:\n    - run: gh release create \"${{ inputs.tag }}\"\n";
    assert!(scan_composite_scopes("action.yml", clean_default).is_empty());

    let workflow_inputs = "on:\n  workflow_dispatch:\n    inputs:\n      tag:\n        default: nightly\njobs:\n  r:\n    steps:\n      - run: gh release create \"${{ inputs.tag }}\"\n";
    assert!(scan_workflow_scopes("wf.yml", workflow_inputs).is_empty());
    assert!(!scan_composite_scopes("action.yml", "runs: [\n").is_empty());
}

#[test]
fn scope_scan_accepts_tab_after_export_and_echo() {
    let bad = [
        "jobs:\n  r:\n    steps:\n      - run: |\n          export\tV=nightly\n          gh release upload t \"$V\"\n",
        "jobs:\n  r:\n    steps:\n      - run: echo\t\"T=nightly\" >> \"$GITHUB_ENV\"\n      - run: gh release create \"$T\"\n",
    ];
    for yaml in bad {
        assert!(scan_text("wf.yml", yaml).is_empty(), "miss: {yaml}");
        assert!(
            !scan_workflow_scopes("wf.yml", yaml).is_empty(),
            "hit: {yaml}"
        );
    }
    let non_keyword = [
        "jobs:\n  r:\n    steps:\n      - run: |\n          exportfoo=nightly\n          gh release upload t \"$foo\"\n",
        "jobs:\n  r:\n    steps:\n      - run: echofoo=nightly >> \"$GITHUB_ENV\"\n      - run: gh release create \"$foo\"\n",
    ];
    for yaml in non_keyword {
        assert!(
            scan_workflow_scopes("wf.yml", yaml).is_empty(),
            "false hit: {yaml}"
        );
    }
}
