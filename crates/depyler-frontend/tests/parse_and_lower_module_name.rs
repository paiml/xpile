//! Pins the module-name derivation in `PythonFrontend::parse_and_lower`
//! (the `Module::name` it returns): the path's file stem, with the literal
//! `unknown` when the path has no file stem at all. Driven through the
//! public `Frontend` API.

use std::path::Path;

use depyler_frontend::PythonFrontend;
use xpile_frontend::Frontend;

const TRIVIAL_PY: &str = "def f() -> int:\n    return 1\n";

fn lowered_name(path: &str) -> String {
    PythonFrontend
        .parse_and_lower(Path::new(path), TRIVIAL_PY)
        .expect("parse_and_lower should succeed")
        .name
}

#[test]
fn stem_names_the_module_without_its_directories() {
    assert_eq!(lowered_name("pkg/tool.py"), "tool");
    assert_eq!(lowered_name("src/nested/widget.py"), "widget");
}

#[test]
fn stem_strips_only_the_last_extension() {
    // `file_stem` drops one extension, so `widget.v2.py` keeps `widget.v2`.
    assert_eq!(lowered_name("widget.v2.py"), "widget.v2");
}

#[test]
fn one_character_stem_is_kept_as_is() {
    // A one-character stem is not mistaken for the empty fallback.
    assert_eq!(lowered_name("a.py"), "a");
}

#[test]
fn empty_path_with_no_file_stem_falls_back_to_unknown() {
    assert_eq!(lowered_name(""), "unknown");
}

#[test]
fn root_path_with_no_file_stem_falls_back_to_unknown() {
    // The root has no file name, so it has no stem either.
    assert_eq!(lowered_name("/"), "unknown");
}
