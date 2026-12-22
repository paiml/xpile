//! Pins `wrapper_native` on each of its arms: the float widths (`F64`, `F32`),
//! the two unsigned widths (`CUInt` -> `u32`, `CULong` -> `u64`, which must not
//! fall through to the signed default), and the `_` default that maps `I64`,
//! `CLong` and `Bool` to `i64`.

use xpile_ffi_manifest::wrapper_native;
use xpile_meta_hir::Type;

#[test]
fn float_widths_map_to_their_own_native_type() {
    assert_eq!(wrapper_native(&Type::F64), "f64");
    assert_eq!(wrapper_native(&Type::F32), "f32");
}

#[test]
fn unsigned_widths_keep_their_signedness_and_width() {
    assert_eq!(wrapper_native(&Type::CUInt), "u32");
    assert_eq!(wrapper_native(&Type::CULong), "u64");
    // The two unsigned widths must stay distinct from each other.
    assert_ne!(wrapper_native(&Type::CUInt), wrapper_native(&Type::CULong));
}

#[test]
fn signed_and_bool_types_fall_through_to_i64() {
    assert_eq!(wrapper_native(&Type::I64), "i64");
    assert_eq!(wrapper_native(&Type::CLong), "i64");
    assert_eq!(wrapper_native(&Type::Bool), "i64");
}
