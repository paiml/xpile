//! Display text of `ContractBackendError` variants, pinned through the public API.

use xpile_contract_backend::ContractBackendError;
use xpile_contracts::ContractFormat;

#[test]
fn unsupported_format_display_names_the_format_variant() {
    let err = ContractBackendError::UnsupportedFormat(ContractFormat::MdBook);
    assert_eq!(
        err.to_string(),
        "unsupported format for this backend: MdBook"
    );
}

#[test]
fn unsupported_lean_version_display_shows_some_and_none_versions() {
    let lean3 = ContractBackendError::UnsupportedLeanVersion(Some((3, 11)));
    assert_eq!(
        lean3.to_string(),
        "unsupported Lean version: Some((3, 11)) (only Lean 4 is supported)"
    );
    let unset = ContractBackendError::UnsupportedLeanVersion(None);
    assert_eq!(
        unset.to_string(),
        "unsupported Lean version: None (only Lean 4 is supported)"
    );
}

#[test]
fn render_error_display_prefixes_the_render_text() {
    let err = ContractBackendError::Render("boom".to_string());
    assert_eq!(err.to_string(), "rendering error: boom");
}

#[test]
fn citation_bridge_display_prefixes_the_violation_text() {
    let err = ContractBackendError::CitationBridge("missing id".to_string());
    assert_eq!(err.to_string(), "citation bridge violation: missing id");
}
