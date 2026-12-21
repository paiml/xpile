//! Pins the module-name fallback in `WasmFrontend::parse_and_lower`: when the
//! WAT source carries no `;; source module:` header, the name is the path's
//! file stem, and when the path has no file stem at all, the literal
//! `wasm_module`. The in-crate tests cover the stem branch only.

use std::path::Path;

use xpile_frontend::Frontend;
use xpile_wasm_frontend::WasmFrontend;

const WAT_WITHOUT_NAME_HEADER: &str = "(module\n  ;; name not recorded\n  (func $id (param $x i64) (result i64)\n    local.get $x))\n";

fn lifted_name(path: &str) -> String {
    WasmFrontend::new()
        .parse_and_lower(Path::new(path), WAT_WITHOUT_NAME_HEADER)
        .expect("parse_and_lower should succeed")
        .name
}

#[test]
fn stem_names_the_module_when_the_header_is_absent() {
    assert_eq!(lifted_name("/tmp/whatever.wat"), "whatever");
    assert_eq!(lifted_name("/a"), "a");
}

#[test]
fn root_path_with_no_file_stem_falls_back_to_wasm_module() {
    // One step from "/a" above: "/" has no file stem, so the literal is used.
    assert_eq!(lifted_name("/"), "wasm_module");
}

#[test]
fn empty_path_with_no_file_stem_falls_back_to_wasm_module() {
    assert_eq!(lifted_name(""), "wasm_module");
}

#[cfg(unix)]
#[test]
fn non_utf8_stem_falls_back_to_wasm_module() {
    // The stem exists but is not valid UTF-8, so `to_str()` yields None.
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let path = Path::new(OsStr::from_bytes(b"\xff.wat"));
    let name = WasmFrontend::new()
        .parse_and_lower(path, WAT_WITHOUT_NAME_HEADER)
        .expect("parse_and_lower should succeed")
        .name;
    assert_eq!(name, "wasm_module");
}
