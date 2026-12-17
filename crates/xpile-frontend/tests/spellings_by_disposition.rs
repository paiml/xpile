//! Pins `Frontend::spellings_by_disposition` against a fixed in-test frontend.
//!
//! The default method splits a frontend's claimed path spellings into the
//! ones it lowers and the ones it routes to a refusal. These tests use a
//! frontend with a known declaration, so the split is checked without any
//! real language frontend.

use std::path::Path;
use xpile_frontend::{Frontend, FrontendError, SpellingScope};
use xpile_meta_hir::Module;

/// Routes `.py`, `.mk` and `.sh`. `*.mk` and the `Makefile` filename are
/// declared as refused, so `*.py` and `*.sh` are the lowering half.
const EXTENSIONS: &[&str] = &["py", "mk", "sh"];
const REFUSED: &[&str] = &["*.mk", "Makefile"];

struct Fixture;

impl Frontend for Fixture {
    fn name(&self) -> &'static str {
        "fixture"
    }

    fn extensions(&self) -> &[&'static str] {
        EXTENSIONS
    }

    fn matches_path(&self, path: &Path) -> bool {
        path.file_name().and_then(|n| n.to_str()) == Some("Makefile")
            || path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTENSIONS.contains(&e))
    }

    fn refused_claims(&self) -> &[&'static str] {
        REFUSED
    }

    fn parse_and_lower(&self, _path: &Path, _source: &str) -> Result<Module, FrontendError> {
        Err(FrontendError::Unimplemented("fixture".to_string()))
    }
}

#[test]
fn extension_scope_splits_globs_into_lowering_and_refused_in_registration_order() {
    let (lowers, refused) = Fixture.spellings_by_disposition(SpellingScope::Extensions);
    assert_eq!(lowers, vec!["*.py".to_string(), "*.sh".to_string()]);
    assert_eq!(refused, vec!["*.mk".to_string()]);
}

#[test]
fn all_scope_appends_extensionless_refusals_once_after_the_glob_refusals() {
    let (lowers, refused) = Fixture.spellings_by_disposition(SpellingScope::All);
    assert_eq!(lowers, vec!["*.py".to_string(), "*.sh".to_string()]);
    assert_eq!(refused, vec!["*.mk".to_string(), "Makefile".to_string()]);
}
