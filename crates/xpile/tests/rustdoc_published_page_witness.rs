//! XPILE-RUSTDOC-001 — the pages this project publishes to docs.rs must build
//! without rustdoc warnings (PMAT-1513).
//!
//! ## What was wrong
//!
//! Nothing in this repository ever ran `cargo doc`. No CI job invoked it and no
//! test did, so rustdoc warnings accumulated untouched on the **published**
//! artifact: measured at `04960561`, **58 defects across 13 of the 30 crates
//! that have a docs.rs page**, in three kinds —
//!
//! | kind | count |
//! |---|---|
//! | public documentation links to a private item | 38 |
//! | unresolved link | 18 |
//! | redundant explicit link target | 2 |
//!
//! The dominant kind is the visible one. `[`refuse_ieee_div`]` in a public doc
//! comment does not become a link when the target is private — docs.rs renders
//! the brackets literally, so `xpile-wasm-frontend`'s page told readers to
//! *"See [refuse_ieee_div]"* with nothing to follow, and it said it repeatedly.
//! A reader cannot tell that from the source, only from the rendered page, and
//! nobody was rendering the page.
//!
//! Repaired by dropping the brackets and keeping the code formatting — the
//! sentence still names the item, and it no longer promises a link that cannot
//! exist. Separately, `crates/xpile/src/main.rs` carried nine `unclosed HTML
//! tag` warnings because a CLI synopsis wrote `<path>` outside a code fence,
//! and rustdoc read the metavariables as HTML; that file has no docs.rs page,
//! but fixing it is what lets `-D warnings` be turned on for the whole
//! workspace rather than for a subset nobody can remember.
//!
//! ## Why this gate runs the build instead of reading the workflow
//!
//! Pinning "the CI job contains a `--` flag" checks the MECHANISM, not the
//! PROPERTY — PMAT-1500's clean-room tripwire passed for a year while matching
//! a spelling nobody wrote. This test performs the build and asserts on its
//! output, so it is true or false about the artifact regardless of how CI is
//! configured.
//!
//! ⚠️ It builds into its OWN target directory. `cargo doc` on the same
//! workspace from inside `cargo test` contends on the target-dir lock and
//! deadlocks; a separate `CARGO_TARGET_DIR` is what makes this runnable at all.
//!
//! ⚠️ It reads TEXT, so the text must be plain. The CI workflow sets
//! `CARGO_TERM_COLOR: always`, the child cargo inherited it, every warning line
//! began with an escape code instead of `warning:`, and this gate passed while
//! the build gave real warnings. The child now runs with colour off, and output
//! that still carries an escape code, or shows no doc build, is an error.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/xpile → repo root")
        .to_path_buf()
}

fn parse_rustdoc_output(success: bool, text: &str) -> Result<Vec<String>, String> {
    if !success {
        return Err(format!("cargo doc failed to run:\n{text}"));
    }
    if text.contains('\u{1b}') {
        return Err(format!(
            "cargo doc output carries escape codes, which hide `warning:` lines:\n{text}"
        ));
    }
    // Cargo prints both on a fresh build and on a fully cached one.
    let shows = |status: &str| text.lines().any(|l| l.trim_start().starts_with(status));
    if !(shows("Finished ") && shows("Generated ")) {
        return Err(format!(
            "cargo doc printed no `Finished` and `Generated` lines, so nothing shows it ran:\n{text}"
        ));
    }
    Ok(text
        .lines()
        .filter(|l| l.starts_with("warning:"))
        .map(|l| l.to_string())
        .collect())
}

/// Build the workspace docs ONCE per test binary and return `(warnings, target_dir)`.
///
/// Clears any stale `doc/xpile_core/index.html` first so `the_doc_build_actually_ran`
/// proves THIS run produced documentation rather than reading a leftover file from an
/// earlier run. Sharing via `OnceLock` also avoids two tests contending on the same
/// `CARGO_TARGET_DIR` lock.
///
/// `Err` means the build failed or could not be run, which is reported rather than
/// treated as a pass.
fn run_rustdoc_once() -> &'static Result<(Vec<String>, PathBuf), String> {
    static RUN: OnceLock<Result<(Vec<String>, PathBuf), String>> = OnceLock::new();
    RUN.get_or_init(|| {
        let root = repo_root();
        let target = std::env::temp_dir().join("xpile-rustdoc-witness-target");
        let sentinel = target.join("doc").join("xpile_core").join("index.html");
        let _ = std::fs::remove_file(&sentinel);
        let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .args(["doc", "--workspace", "--no-deps"])
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", &target)
            .env("RUSTDOCFLAGS", "-W warnings")
            .env("CARGO_TERM_COLOR", "never")
            .output()
            .map_err(|e| format!("spawn cargo doc: {e}"))?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let warnings = parse_rustdoc_output(out.status.success(), &text)?;
        Ok((warnings, target))
    })
}

/// The published surface: crates that get a docs.rs page. A binary target does
/// not, so its warnings are real but not reader-visible — they are held to the
/// same standard here anyway, because a split standard is one nobody applies.
#[test]
fn the_published_pages_build_without_rustdoc_warnings() {
    let (warnings, _) = match run_rustdoc_once() {
        Ok(res) => res,
        Err(e) => panic!("{e}"),
    };
    assert!(
        warnings.is_empty(),
        "rustdoc emitted {} warning(s). These land on the PUBLISHED docs.rs page, where a \
         link to a private item renders as literal brackets — a reader sees \
         \"See [foo]\" with nothing to follow:\n{}",
        warnings.len(),
        warnings.join("\n")
    );
}

/// ANTI-VACUITY. If the build stopped running — a renamed flag, a cargo that
/// cannot be found, a workspace that no longer resolves — the property above
/// would report an empty warning list and pass forever. This asserts the build
/// actually produced documentation.
#[test]
fn the_doc_build_actually_ran() {
    let (_, target) = run_rustdoc_once()
        .as_ref()
        .expect("cargo doc must be runnable");
    let index = target.join("doc").join("xpile_core").join("index.html");
    assert!(
        index.is_file(),
        "no rendered page at {} — `cargo doc` reported no warnings because it did not \
         produce documentation, not because the documentation is clean",
        index.display()
    );
}

#[test]
fn parse_rustdoc_output_fails_closed_on_nonzero_exit_with_warning_substring() {
    let err_out = "error[E0433]: failed to resolve: could not find `warning_helper`\n";
    let res = parse_rustdoc_output(false, err_out);
    assert!(
        res.is_err(),
        "non-zero `cargo doc` exit must return Err even when output contains the substring `warning`, got: {res:?}"
    );
}

#[test]
fn parse_rustdoc_output_reads_warnings_only_from_plain_output_of_a_build() {
    let ran = "    Finished `dev` profile in 0.09s\n   Generated t/doc/a/index.html\n";
    let warning = "warning: public documentation for `a` links to private item `b`";

    let plain = parse_rustdoc_output(true, &format!("{warning}\n{ran}"));
    assert_eq!(plain, Ok(vec![warning.to_string()]));
    assert_eq!(parse_rustdoc_output(true, ran), Ok(Vec::new()));

    let coloured = "\u{1b}[1m\u{1b}[33mwarning\u{1b}[0m\u{1b}[1m: public documentation";
    let res = parse_rustdoc_output(true, &format!("{coloured}\n{ran}"));
    assert!(
        res.is_err(),
        "coloured output must not read as clean: {res:?}"
    );

    for silent in ["", "    Finished `dev` profile in 0.09s\n"] {
        let res = parse_rustdoc_output(true, silent);
        assert!(
            res.is_err(),
            "no sign of a doc build in {silent:?}: {res:?}"
        );
    }
}
