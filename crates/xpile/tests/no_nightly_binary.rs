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

#[derive(Clone, Copy, PartialEq, Eq)]
enum EnvLevel {
    Workflow,
    Job,
    Step,
}

#[derive(Default)]
struct VarScope {
    wf_env: BTreeSet<String>,
    job_env: BTreeSet<String>,
    step_env: BTreeSet<String>,
    shell_vars: BTreeSet<String>,
    step_outputs: BTreeSet<(String, String)>,
    job_outputs: BTreeSet<(String, String)>,
    raw_job_outputs: Vec<(String, String, String)>,
    in_jobs: bool,
    job_indent: Option<usize>,
    steps_block: Option<usize>,
    step_indent: Option<usize>,
    current_job: Option<String>,
    current_step: Option<String>,
    env_block: Option<(usize, EnvLevel)>,
    job_outputs_block: Option<usize>,
    pending_step: Vec<(usize, String)>,
}

fn is_valid_ident(k: &str, allow_hyphen: bool) -> bool {
    !k.is_empty()
        && !k.as_bytes()[0].is_ascii_digit()
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || (allow_hyphen && b == b'-'))
}

fn is_nightly_val(v: &str) -> bool {
    let v = v
        .trim()
        .trim_end_matches(';')
        .trim_matches(['"', '\''])
        .trim_end_matches("\\n");
    v.strip_prefix("nightly")
        .is_some_and(|t| !t.starts_with(|c: char| c.is_ascii_alphanumeric()))
}

fn update_var(set: &mut BTreeSet<String>, k: &str, v: &str, allow_hyphen: bool) {
    let k = k.trim();
    if !is_valid_ident(k, allow_hyphen) {
        return;
    }
    if is_nightly_val(v) {
        set.insert(k.to_string());
    } else {
        set.remove(k);
    }
}

impl VarScope {
    fn has_env(&self, k: &str) -> bool {
        self.step_env.contains(k) || self.job_env.contains(k) || self.wf_env.contains(k)
    }

    fn has_shell(&self, k: &str) -> bool {
        self.shell_vars.contains(k) || self.has_env(k)
    }

    fn env_set_mut(&mut self, level: EnvLevel) -> &mut BTreeSet<String> {
        match level {
            EnvLevel::Workflow => &mut self.wf_env,
            EnvLevel::Job => &mut self.job_env,
            EnvLevel::Step => &mut self.step_env,
        }
    }

    fn flush_step(&mut self, display_path: &str, hits: &mut Vec<String>) {
        if self.pending_step.is_empty() {
            return;
        }
        let lines = std::mem::take(&mut self.pending_step);
        for (lineno, raw_low) in lines {
            let trimmed = raw_low.trim_start();
            collect_shell_vars(trimmed, self);
            let low = expand_nightly_vars(&raw_low, self);
            check_expanded_line(display_path, lineno, &low, hits);
        }
    }

    fn flush_job_outputs(&mut self) {
        let entries = std::mem::take(&mut self.raw_job_outputs);
        for (job, k, raw_v) in entries {
            let expanded = expand_nightly_vars(&raw_v, self);
            if is_nightly_val(&expanded) {
                self.job_outputs.insert((job, k));
            } else {
                self.job_outputs.remove(&(job, k));
            }
        }
    }

    fn reset_job_scope(&mut self, display_path: &str, hits: &mut Vec<String>) {
        self.flush_step(display_path, hits);
        self.flush_job_outputs();
        self.current_job = None;
        self.current_step = None;
        self.steps_block = None;
        self.step_indent = None;
        self.job_env.clear();
        self.step_env.clear();
        self.shell_vars.clear();
        self.step_outputs.clear();
    }

    fn enter_step(&mut self, indent: usize, display_path: &str, hits: &mut Vec<String>) {
        if self.steps_block.is_none() {
            return;
        }
        if self.step_indent.is_none_or(|si| indent <= si) {
            self.flush_step(display_path, hits);
            self.step_indent = Some(indent);
            self.current_step = None;
            self.step_env.clear();
            self.shell_vars.clear();
        }
    }

    fn maybe_enter_job(
        &mut self,
        indent: usize,
        trimmed: &str,
        display_path: &str,
        hits: &mut Vec<String>,
    ) {
        if !self.in_jobs || indent == 0 || trimmed.starts_with('-') {
            return;
        }
        let key_only = trimmed.split(" #").next().unwrap_or(trimmed).trim_end();
        let is_job_header = self.job_indent.is_none_or(|ji| indent == ji)
            && key_only.ends_with(':')
            && !matches!(
                key_only,
                "env:" | "steps:" | "outputs:" | "with:" | "strategy:" | "needs:"
            );
        if is_job_header {
            self.job_indent = Some(indent);
            self.reset_job_scope(display_path, hits);
            self.current_job = Some(key_only.trim_end_matches(':').to_string());
        }
    }

    fn feed_yaml_structure(
        &mut self,
        indent: usize,
        trimmed: &str,
        display_path: &str,
        hits: &mut Vec<String>,
    ) {
        if self.env_block.is_some_and(|(ei, _)| indent <= ei) {
            self.env_block = None;
        }
        if self.job_outputs_block.is_some_and(|oi| indent <= oi) {
            self.job_outputs_block = None;
        }
        if self.steps_block.is_some_and(|si| indent <= si) {
            self.flush_step(display_path, hits);
            self.steps_block = None;
            self.step_indent = None;
        }
        if indent == 0 && !trimmed.starts_with('-') {
            self.in_jobs = trimmed == "jobs:" || trimmed.starts_with("jobs: #");
            if !self.in_jobs {
                self.reset_job_scope(display_path, hits);
            }
        }
        self.maybe_enter_job(indent, trimmed, display_path, hits);
        if let Some(after_dash) = trimmed.strip_prefix("- ") {
            self.enter_step(indent, display_path, hits);
            self.feed_key_line(indent + 2, after_dash.trim_start());
            return;
        }
        self.feed_key_line(indent, trimmed);
    }

    fn feed_env_entry(&mut self, key_indent: usize, key_part: &str) {
        let Some((ei, level)) = self.env_block else {
            return;
        };
        if key_indent <= ei {
            return;
        }
        if let Some((k, v)) = key_part.split_once(':') {
            let v = v.split(" #").next().unwrap_or(v);
            let expanded = expand_nightly_vars(v, self);
            update_var(self.env_set_mut(level), k, &expanded, true);
        }
    }

    fn feed_job_output_entry(&mut self, key_indent: usize, key_part: &str) {
        let Some(oi) = self.job_outputs_block else {
            return;
        };
        if key_indent <= oi {
            return;
        }
        let (Some(job), Some((k, v))) = (self.current_job.clone(), key_part.split_once(':')) else {
            return;
        };
        let k = k.trim();
        if !is_valid_ident(k, true) {
            return;
        }
        let v = v.split(" #").next().unwrap_or(v).trim().to_string();
        self.raw_job_outputs.push((job, k.to_string(), v));
    }

    fn feed_block_opener(&mut self, key_indent: usize, key_part: &str) {
        if key_part == "steps:" || key_part.starts_with("steps: #") {
            self.steps_block = Some(key_indent);
            self.step_indent = None;
        } else if key_part == "env:" || key_part.starts_with("env: #") {
            let level = if self.step_indent.is_some_and(|si| key_indent >= si) {
                EnvLevel::Step
            } else if self.current_job.is_some() {
                EnvLevel::Job
            } else {
                EnvLevel::Workflow
            };
            self.env_block = Some((key_indent, level));
        } else if (key_part == "outputs:" || key_part.starts_with("outputs: #"))
            && self.current_job.is_some()
            && self.steps_block.is_none()
        {
            self.job_outputs_block = Some(key_indent);
        }
    }

    fn feed_key_line(&mut self, key_indent: usize, key_part: &str) {
        self.feed_env_entry(key_indent, key_part);
        self.feed_job_output_entry(key_indent, key_part);
        if let Some(id) = key_part.strip_prefix("id:") {
            let id = id
                .split(" #")
                .next()
                .unwrap_or(id)
                .trim()
                .trim_matches(['"', '\'']);
            if !id.is_empty() {
                self.current_step = Some(id.to_string());
            }
        }
        self.feed_block_opener(key_indent, key_part);
    }
}

fn collect_gh_file_vars(trimmed: &str, is_gh_output: bool, scope: &mut VarScope) {
    for tok in trimmed.split([' ', '\t', ';', '(', ')']) {
        let Some((k, v)) = tok.trim_matches(['"', '\'']).split_once('=') else {
            continue;
        };
        let k = k.trim();
        if !is_valid_ident(k, true) {
            continue;
        }
        let expanded = expand_nightly_vars(v, scope);
        if !is_gh_output {
            update_var(&mut scope.job_env, k, &expanded, true);
            continue;
        }
        let Some(step) = scope.current_step.clone() else {
            continue;
        };
        if is_nightly_val(&expanded) {
            scope.step_outputs.insert((step, k.to_string()));
        } else {
            scope.step_outputs.remove(&(step, k.to_string()));
        }
    }
}

fn collect_shell_segment_vars(seg: &str, scope: &mut VarScope) {
    for tok in seg.split([' ', '\t', '(', ')']) {
        if let Some((k, v)) = tok.trim_matches(['"', '\'']).split_once('=') {
            let expanded = expand_nightly_vars(v, scope);
            update_var(&mut scope.shell_vars, k, &expanded, false);
        } else if !matches!(
            tok,
            "" | "export"
                | "local"
                | "readonly"
                | "if"
                | "then"
                | "else"
                | "elif"
                | "do"
                | "-"
                | "run:"
        ) {
            break;
        }
    }
}

fn collect_shell_vars(trimmed: &str, scope: &mut VarScope) {
    let is_gh_output = trimmed.contains("github_output");
    let is_gh_env = trimmed.contains("github_env");
    if is_gh_output || is_gh_env {
        collect_gh_file_vars(trimmed, is_gh_output, scope);
        return;
    }
    let normalized = trimmed.replace("&&", ";").replace("||", ";");
    for seg in normalized.split([';', '|']) {
        collect_shell_segment_vars(seg, scope);
    }
}

fn try_expand_gha(rest: &str, scope: &VarScope) -> Option<usize> {
    let end = rest.strip_prefix("${{")?.find("}}")?;
    let hit = rest[3..3 + end]
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-'))
        .any(|t| {
            let parts: Vec<&str> = t.split('.').collect();
            match parts.as_slice() {
                ["env", k] => scope.has_env(k),
                ["steps", id, "outputs", k] => scope
                    .step_outputs
                    .contains(&((*id).to_string(), (*k).to_string())),
                ["needs", job, "outputs", k] => scope
                    .job_outputs
                    .contains(&((*job).to_string(), (*k).to_string())),
                _ => false,
            }
        });
    hit.then_some(end + 5)
}

fn try_expand_shell(rest: &str, scope: &VarScope) -> Option<usize> {
    let after = rest.strip_prefix('$')?;
    let braced = after.starts_with('{');
    let body = after.strip_prefix('{').unwrap_or(after);
    let len = body
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    let closed = !braced || body.as_bytes().get(len) == Some(&b'}');
    (closed && len > 0 && scope.has_shell(&body[..len]))
        .then_some(1 + len + usize::from(braced) * 2)
}

fn expand_nightly_vars(low: &str, scope: &VarScope) -> String {
    if !low.contains('$') {
        return low.to_string();
    }
    let (mut out, mut i) = (String::with_capacity(low.len()), 0);
    while i < low.len() {
        let rest = &low[i..];
        if let Some(skip) = try_expand_gha(rest, scope).or_else(|| try_expand_shell(rest, scope)) {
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

fn check_expanded_line(display_path: &str, lineno: usize, low: &str, hits: &mut Vec<String>) {
    if is_nightly_tag_name(low) {
        hits.push(format!(
            "{display_path}:{lineno}: nightly release tag_name is banned (R297)"
        ));
    }
    if is_gh_release_nightly(low) {
        hits.push(format!(
            "{display_path}:{lineno}: nightly binary gh release command is banned (R297)"
        ));
    }
    if has_delimited_path(low, "releases/tags/nightly", false)
        || has_delimited_path(low, "releases/download/nightly", false)
    {
        hits.push(format!(
            "{display_path}:{lineno}: nightly release URL/API path is banned (R297)"
        ));
    }
    if has_delimited_path(low, "refs/tags/nightly", true)
        || has_delimited_path(low, "git/ref/tags/nightly", true)
        || has_delimited_path(low, "git/refs/tags/nightly", true)
    {
        hits.push(format!(
            "{display_path}:{lineno}: nightly git tag ref manipulation is banned (R297)"
        ));
    }
    if has_nightly_artifact_name(low) {
        hits.push(format!(
            "{display_path}:{lineno}: nightly binary artifact naming is banned (R297)"
        ));
    }
}

fn scan_text(display_path: &str, content: &str) -> Vec<String> {
    let is_yaml = display_path.ends_with(".yml") || display_path.ends_with(".yaml");
    let mut scope = VarScope::default();
    let mut hits = Vec::new();
    for (idx, raw) in content.lines().enumerate() {
        let lineno = idx + 1;
        let raw_low = raw.to_ascii_lowercase();
        if has_hard_requirement_claim(&raw_low) {
            hits.push(format!(
                "{display_path}:{lineno}: stale nightly-binary hard-requirement claim (R297)"
            ));
        }
        let trimmed = raw_low.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if is_yaml {
            let indent = raw_low.len() - trimmed.len();
            scope.feed_yaml_structure(indent, trimmed, display_path, &mut hits);
            if scope.step_indent.is_some() {
                scope.pending_step.push((lineno, raw_low));
                continue;
            }
        }
        collect_shell_vars(trimmed, &mut scope);
        let low = expand_nightly_vars(&raw_low, &scope);
        check_expanded_line(display_path, lineno, &low, &mut hits);
    }
    scope.flush_step(display_path, &mut hits);
    scope.flush_job_outputs();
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
        ("chained-and-shell-var", ".github/workflows/nightly.yml", "jobs:\n  r:\n    steps:\n      - run: |\n          cd out && TAG=nightly\n          gh release create \"$TAG\" artifacts/*\n"),
        ("if-then-shell-var", ".github/workflows/nightly.yml", "jobs:\n  r:\n    steps:\n      - run: |\n          if true; then TAG=nightly; fi\n          gh release create \"$TAG\" artifacts/*\n"),
        ("dash-env-block", ".github/workflows/nightly.yml", "jobs:\n  r:\n    steps:\n      - env:\n          TAG: nightly\n        run: gh release create \"$TAG\" artifacts/*\n"),
        ("hyphenated-step-output", ".github/workflows/release.yml", "jobs:\n  r:\n    steps:\n      - id: t\n        run: echo \"release-tag=nightly\" >> \"$GITHUB_OUTPUT\"\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ steps.t.outputs.release-tag }}\n"),
        ("script-col0-shell-var", "scripts/release.sh", "#!/usr/bin/env bash\nTAG=nightly\ngh release create \"$TAG\" artifacts/*\n"),
        ("indirect-github-output", ".github/workflows/release.yml", "jobs:\n  r:\n    steps:\n      - id: t\n        run: |\n          TAG=nightly\n          echo \"tag=$TAG\" >> \"$GITHUB_OUTPUT\"\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ steps.t.outputs.tag }}\n"),
        ("step-env-and-id-after-run", ".github/workflows/release.yml", "jobs:\n  r:\n    steps:\n      - run: gh release create \"$TAG\" artifacts/*\n        env:\n          TAG: nightly\n"),
        ("step-id-after-run", ".github/workflows/release.yml", "jobs:\n  r:\n    steps:\n      - run: echo \"tag=nightly\" >> \"$GITHUB_OUTPUT\"\n        id: later\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ steps.later.outputs.tag }}\n"),
        ("job-outputs-before-steps-and-needs", ".github/workflows/release.yml", "jobs:\n  prep: # build tag\n    needs:\n      - lint\n    outputs:\n      tag: ${{ steps.t.outputs.tag }}\n    steps:\n      - id: t\n        run: echo \"tag=nightly\" >> \"$GITHUB_OUTPUT\"\n  pub: # publish\n    needs: prep\n    steps:\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ needs.prep.outputs.tag }}\n"),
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
fn self_test_var_expansion_does_not_overmatch_across_jobs_or_step_ids() {
    let safe_cases = [
        (
            "reassigned-across-jobs",
            "jobs:\n  miri:\n    steps:\n      - run: TAG=nightly\n  release:\n    steps:\n      - run: |\n          TAG=v1.2.3\n          gh release create \"$TAG\" artifacts/*\n",
        ),
        (
            "reassigned-in-same-step",
            "jobs:\n  release:\n    steps:\n      - run: |\n          TAG=nightly\n          TAG=v1.2.3\n          gh release create \"$TAG\" artifacts/*\n",
        ),
        (
            "unrelated-step-output-id",
            "jobs:\n  release:\n    steps:\n      - id: other\n        run: echo \"tag=nightly\" >> \"$GITHUB_OUTPUT\"\n      - id: meta\n        run: echo \"tag=v1.2.3\" >> \"$GITHUB_OUTPUT\"\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ steps.meta.outputs.tag }}\n",
        ),
        (
            "env-var-does-not-poison-step-output",
            "env:\n  tag: nightly\njobs:\n  release:\n    steps:\n      - id: meta\n        run: echo \"tag=v1.2.3\" >> \"$GITHUB_OUTPUT\"\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ steps.meta.outputs.tag }}\n",
        ),
        (
            "env-var-does-not-poison-inputs-or-vars",
            "env:\n  tag: nightly\njobs:\n  release: # release job\n    steps:\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ inputs.tag }}\n      - uses: softprops/action-gh-release@v3\n        with:\n          tag_name: ${{ vars.tag }}\n",
        ),
    ];

    for (name, body) in safe_cases {
        let hits = scan_text(".github/workflows/release.yml", body);
        assert!(
            hits.is_empty(),
            "safe fixture [{name}] must not false-positive, got: {hits:?}"
        );
    }
}
