//! `CFrontend::parse_and_lower` names the lowered module after the source
//! path's file stem, and falls back to `unknown` when the path has no stem.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;

const SOURCE: &str = "int f(int x) { return x; }";

fn module_name(path: &str) -> String {
    CFrontend
        .parse_and_lower(Path::new(path), SOURCE)
        .expect("a one-function C source lowers")
        .name
}

#[test]
fn module_name_is_the_file_stem_without_directories() {
    assert_eq!(module_name("src/widget.c"), "widget");
    assert_eq!(module_name("include/gadget.h"), "gadget");
    assert_eq!(module_name("plain"), "plain");
}

#[test]
fn module_name_drops_only_the_last_extension() {
    assert_eq!(module_name("archive.tar.c"), "archive.tar");
    assert_eq!(module_name("/abs/dir.v2/math_ops.h"), "math_ops");
}

#[test]
fn module_name_falls_back_to_unknown_when_the_path_has_no_stem() {
    assert_eq!(module_name(""), "unknown");
    assert_eq!(module_name("/"), "unknown");
}
