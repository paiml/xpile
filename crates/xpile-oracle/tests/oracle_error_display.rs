//! Pins the `Display` text of `OracleError` for the payloads tried: each
//! variant renders its fixed prefix followed by the payload string. The
//! payloads are two different strings per variant, plus an empty payload
//! and a one-character payload as the boundary pair.

use xpile_oracle::OracleError;

#[test]
fn capture_display_is_capture_failed_then_the_payload() {
    // Two different payloads, so a hardcoded message fails one of them.
    assert_eq!(
        OracleError::Capture("x".to_string()).to_string(),
        "capture failed: x"
    );
    assert_eq!(
        OracleError::Capture("disk".to_string()).to_string(),
        "capture failed: disk"
    );
}

#[test]
fn compare_display_is_comparison_failed_then_the_payload() {
    assert_eq!(
        OracleError::Compare("2 != 3".to_string()).to_string(),
        "comparison failed: 2 != 3"
    );
    assert_eq!(
        OracleError::Compare("line 7".to_string()).to_string(),
        "comparison failed: line 7"
    );
}

#[test]
fn empty_payload_keeps_the_prefix_and_its_trailing_space() {
    // Lower boundary: an empty payload leaves only the prefix.
    assert_eq!(
        OracleError::Capture(String::new()).to_string(),
        "capture failed: "
    );
    assert_eq!(
        OracleError::Compare(String::new()).to_string(),
        "comparison failed: "
    );
}

#[test]
fn one_character_payload_is_appended_after_the_prefix() {
    // One step above the empty-payload case.
    assert_eq!(
        OracleError::Capture("x".to_string()).to_string(),
        "capture failed: x"
    );
    assert_eq!(
        OracleError::Compare("x".to_string()).to_string(),
        "comparison failed: x"
    );
}

#[test]
fn the_two_variants_render_different_prefixes_for_the_same_payload() {
    let capture = OracleError::Capture("same".to_string()).to_string();
    let compare = OracleError::Compare("same".to_string()).to_string();
    assert_ne!(capture, compare);
    assert!(capture.starts_with("capture failed: "));
    assert!(compare.starts_with("comparison failed: "));
}

#[test]
fn padded_payload_keeps_its_surrounding_spaces() {
    assert_eq!(
        OracleError::Capture("  padded  ".to_string()).to_string(),
        "capture failed:   padded  "
    );
}
