//! The code of a pull request must not run with a token that can write. A
//! workflow without a top-level `permissions:` gets the repository default,
//! which can be write-all; a job that has to write says so in its own block.

use std::path::Path;

/// The lines below a top-level `permissions:`, without comments and blanks.
fn default_scope(workflow: &str) -> Option<Vec<&str>> {
    let mut lines = workflow.lines();
    lines.find(|l| l.trim_end() == "permissions:")?;
    let below = lines.take_while(|l| l.is_empty() || l.starts_with([' ', '#']));
    let text = below.map(str::trim);
    Some(
        text.filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect(),
    )
}

#[test]
fn every_workflow_defaults_to_a_read_only_token() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).expect("workflow folder") {
        let path = entry.expect("workflow").path();
        let text = std::fs::read_to_string(&path).expect("read workflow");
        let scope = default_scope(&text);
        assert_eq!(scope, Some(vec!["contents: read"]), "{}", path.display());
        seen += 1;
    }
    assert!(seen >= 4, "only {seen} workflows read");
}

#[test]
fn a_missing_or_wider_default_is_seen() {
    assert_eq!(
        default_scope("on: push\njobs:\n  a:\n    permissions:\n"),
        None
    );
    let wide = "permissions:\n  contents: read\n  # why\n\n  pages: write\njobs:\n";
    let scope = default_scope(wide);
    assert_eq!(scope, Some(vec!["contents: read", "pages: write"]));
}
