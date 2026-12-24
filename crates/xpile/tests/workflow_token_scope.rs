//! The code of a pull request must not run with a token that can write. A
//! workflow without a top-level `permissions:` gets the repository default,
//! which can be write-all; a job that has to write says so in its own block,
//! and every such scope is named here.

use serde_yaml::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// The write scopes jobs ask for today, as (workflow, job, scope): the book's
/// deploy, and the night jobs that open or update an issue when they fail.
const MAY_WRITE: &[(&str, &str, &str)] = &[
    ("book.yml", "deploy", "id-token"),
    ("book.yml", "deploy", "pages"),
    ("ci.yml", "docs", "issues"),
    ("ci.yml", "kani", "issues"),
    ("ci.yml", "lake-build", "issues"),
    ("ci.yml", "lean-models", "issues"),
    ("ci.yml", "license-scan", "issues"),
    ("ci.yml", "shader-validate", "issues"),
    ("ci.yml", "wasi", "issues"),
];

fn yaml(workflow: &str) -> Value {
    serde_yaml::from_str(workflow).expect("workflow is YAML")
}

/// A `permissions:` value as `scope: access` lines, or the one word it is.
fn scopes(permissions: &Value) -> Vec<String> {
    let word = |v: &Value| v.as_str().map_or_else(|| format!("{v:?}"), str::to_owned);
    match permissions.as_mapping() {
        Some(map) => map
            .iter()
            .map(|(k, v)| format!("{}: {}", word(k), word(v)))
            .collect(),
        None => vec![word(permissions)],
    }
}

/// The scopes of the top-level `permissions:`.
fn default_scope(workflow: &str) -> Option<Vec<String>> {
    yaml(workflow).get("permissions").map(scopes)
}

/// (job, scope) for all that a job block asks beyond reading; `*` for a word
/// such as `write-all`.
fn job_writes(workflow: &str) -> Vec<(String, String)> {
    let doc = yaml(workflow);
    let jobs = doc.get("jobs").and_then(Value::as_mapping).expect("jobs");
    let mut writes = Vec::new();
    for (job, body) in jobs {
        let job = job.as_str().expect("job id");
        for line in body.get("permissions").map(scopes).unwrap_or_default() {
            let (scope, access) = line.split_once(": ").unwrap_or(("*", &line));
            if !matches!(access, "read" | "none" | "read-all") {
                writes.push((job.to_owned(), scope.to_owned()));
            }
        }
    }
    writes
}

fn workflows() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
    let read = |entry: std::io::Result<std::fs::DirEntry>| {
        let path = entry.expect("workflow").path();
        let name = path.file_name().expect("name").to_string_lossy();
        let text = std::fs::read_to_string(&path).expect("read workflow");
        (name.into_owned(), text)
    };
    let all: Vec<_> = std::fs::read_dir(dir)
        .expect("workflow folder")
        .map(read)
        .collect();
    assert!(all.len() >= 4, "only {} workflows read", all.len());
    all
}

#[test]
fn every_workflow_defaults_to_a_read_only_token() {
    for (name, text) in workflows() {
        let scope = default_scope(&text);
        assert_eq!(scope, Some(vec!["contents: read".to_owned()]), "{name}");
    }
}

#[test]
fn only_the_named_jobs_ask_for_a_write_scope() {
    let mut found = BTreeSet::new();
    for (name, text) in workflows() {
        for (job, scope) in job_writes(&text) {
            found.insert((name.clone(), job, scope));
        }
    }
    let named: BTreeSet<_> = MAY_WRITE
        .iter()
        .map(|&(w, j, s)| (w.to_owned(), j.to_owned(), s.to_owned()))
        .collect();
    assert_eq!(found, named, "write scopes of job blocks (left) differ");
}

#[test]
fn a_missing_or_wider_default_is_seen() {
    assert_eq!(
        default_scope("on: push\njobs:\n  a:\n    permissions:\n"),
        None
    );
    let wide = "permissions:\n  contents: read\n  # why\n\n  pages: write\njobs:\n";
    let scope = default_scope(wide).expect("a top-level block");
    assert_eq!(scope, ["contents: read", "pages: write"]);
}

#[test]
fn a_write_scope_in_a_job_block_is_seen_and_a_comment_is_not() {
    let pair = |job: &str, scope: &str| (job.to_owned(), scope.to_owned());
    let planted = "jobs:\n  a:\n    permissions:\n      contents: read # why\n\
                   \x20 b:\n    permissions:\n      contents: write # why\n\
                   \x20 c:\n    permissions: write-all\n\
                   \x20 d:\n    permissions: { issues: write }\n\
                   \x20 e:\n    permissions: read-all\n";
    let seen = [pair("b", "contents"), pair("c", "*"), pair("d", "issues")];
    assert_eq!(job_writes(planted), seen);
}
