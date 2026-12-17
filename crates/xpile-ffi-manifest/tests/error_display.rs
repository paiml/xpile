//! Pins the user-facing text of the FFI error types. These strings are what
//! the driver prints when a hybrid build is refused, so a change to the
//! wording, the count, or the separator has to be deliberate.

use xpile_ffi_manifest::{FfiEmitError, FfiReconcileError, WorkspaceEmitError};

#[test]
fn reconcile_error_lists_every_unresolved_boundary_with_count_and_separator() {
    let one = FfiReconcileError {
        unresolved: vec!["C->Python `f` (i64): no module".into()],
    };
    assert_eq!(
        one.to_string(),
        "FFI reconciliation failed — 1 unresolved boundary(ies): C->Python `f` (i64): no module"
    );

    let two = FfiReconcileError {
        unresolved: vec!["a".into(), "b".into()],
    };
    assert_eq!(
        two.to_string(),
        "FFI reconciliation failed — 2 unresolved boundary(ies): a; b"
    );
}

#[test]
fn emit_error_lists_every_unsupported_boundary_with_count_and_separator() {
    let e = FfiEmitError {
        unsupported: vec!["x: return type Ptr".into(), "y: param".into()],
    };
    assert_eq!(
        e.to_string(),
        "FFI shim emission failed — 2 unsupported boundary(ies): x: return type Ptr; y: param"
    );
}

#[test]
fn workspace_error_io_variant_prefixes_the_io_message() {
    let err = WorkspaceEmitError::from(std::io::Error::other("disk full"));
    assert!(matches!(err, WorkspaceEmitError::Io(_)));
    assert_eq!(err.to_string(), "hybrid workspace I/O error: disk full");
}

#[test]
fn workspace_error_shims_variant_shows_the_inner_emit_message_unchanged() {
    let inner = FfiEmitError {
        unsupported: vec!["z: param `n` type Ptr".into()],
    };
    let expected = inner.to_string();
    let err = WorkspaceEmitError::from(inner);
    assert!(matches!(err, WorkspaceEmitError::Shims(_)));
    assert_eq!(err.to_string(), expected);
}
