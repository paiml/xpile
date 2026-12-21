//! Pins the default `Frontend::matches_path` extension rule: the LAST
//! extension must equal one of `extensions()` exactly, case-sensitively, and
//! a dotfile with no stem has no extension. Dispatch routes every file
//! through this predicate, so a looser or stricter match silently sends a
//! file to the wrong frontend (or to no frontend at all).

use std::path::Path;
use xpile_frontend::{Frontend, FrontendError};
use xpile_meta_hir::Module;

struct PyLike;

impl Frontend for PyLike {
    fn name(&self) -> &'static str {
        "py-like"
    }

    fn extensions(&self) -> &[&'static str] {
        &["py", "pyi"]
    }

    fn refused_claims(&self) -> &[&'static str] {
        &[]
    }

    fn parse_and_lower(&self, _path: &Path, _source: &str) -> Result<Module, FrontendError> {
        Err(FrontendError::Unimplemented("py-like".to_string()))
    }
}

fn claims(path: &str) -> bool {
    PyLike.matches_path(Path::new(path))
}

#[test]
fn each_declared_extension_is_claimed_with_two_different_stems() {
    assert!(claims("src/tool.py"));
    assert!(claims("types/stubs.pyi"));
}

#[test]
fn only_the_last_extension_counts_for_a_multi_dot_name() {
    assert!(claims("archive.tar.py"));
    assert!(!claims("archive.py.tar"));
}

#[test]
fn an_extension_that_merely_starts_with_a_declared_one_is_not_claimed() {
    // `pyx` and `p` are not declared; `pyi` is declared and starts with `py`.
    // A prefix match would claim `pyx` because it starts with `py`.
    assert!(claims("x.pyi"));
    assert!(!claims("x.pyx"));
    assert!(!claims("x.p"));
}

#[test]
fn extension_match_is_case_sensitive() {
    assert!(!claims("TOOL.PY"));
    assert!(!claims("tool.Py"));
    assert!(claims("tool.py"));
}

#[test]
fn a_dotfile_has_no_extension_and_is_not_claimed() {
    assert!(!claims(".py"));
    assert!(!claims("dir/.pyi"));
}
