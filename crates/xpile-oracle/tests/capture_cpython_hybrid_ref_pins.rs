//! `capture_cpython_hybrid_ref` on its C-compile and CPython-exception error
//! returns, on `restype == None` bindings, and on relative-import lines that
//! are indented. The unit tests in `src/lib.rs` cover the success path with one
//! `c_int` binding.

use xpile_oracle::{
    capture_cpython_hybrid_ref, CExtensionOracle, CtypesBinding, OracleError, PythonOracle,
};

fn toolchain_available() -> bool {
    CExtensionOracle::available() && PythonOracle::available()
}

fn bump_c_source() -> Vec<(String, String)> {
    vec![(
        "_core.c".to_string(),
        "int bump(int x){return x+1;}\n".to_string(),
    )]
}

fn bump_binding(restype: Option<&'static str>) -> Vec<CtypesBinding> {
    vec![CtypesBinding {
        symbol: "bump".to_string(),
        argtypes: vec!["c_int"],
        restype,
    }]
}

#[test]
fn int_restype_binding_returns_the_computed_value_for_each_input() {
    if !toolchain_available() {
        eprintln!("warning: cc/python3 unavailable; skipping hybrid-ref restype test");
        return;
    }
    let py =
        "from ._core import bump\ndef main() -> None:\n    print(bump(7))\n    print(bump(41))";
    let out = capture_cpython_hybrid_ref(py, &bump_c_source(), &bump_binding(Some("c_int")))
        .expect("captures CPython ref");
    assert_eq!(out, "8\n42");
}

#[test]
fn void_restype_binding_makes_each_call_return_none() {
    if !toolchain_available() {
        eprintln!("warning: cc/python3 unavailable; skipping hybrid-ref void-restype test");
        return;
    }
    let py =
        "from ._core import bump\ndef main() -> None:\n    print(bump(7))\n    print(bump(41))";
    let out = capture_cpython_hybrid_ref(py, &bump_c_source(), &bump_binding(None))
        .expect("captures CPython ref");
    assert_eq!(out, "None\nNone");
}

#[test]
fn cpython_exception_is_reported_as_capture_error_naming_the_exception() {
    if !toolchain_available() {
        eprintln!("warning: cc/python3 unavailable; skipping hybrid-ref exception test");
        return;
    }
    for detail in ["boom-7", "boom-9"] {
        let py = format!(
            "from ._core import bump\ndef main() -> None:\n    raise ValueError('{detail}')"
        );
        match capture_cpython_hybrid_ref(&py, &bump_c_source(), &bump_binding(Some("c_int"))) {
            Err(OracleError::Capture(msg)) => {
                assert!(msg.starts_with("python3 exited "), "got: {msg}");
                assert!(msg.contains(&format!("ValueError: {detail}")), "got: {msg}");
            }
            other => panic!("expected a capture error for {detail}, got {other:?}"),
        }
    }
}

#[test]
fn c_compile_failure_is_reported_with_the_compiler_text() {
    if !CExtensionOracle::available() {
        eprintln!("warning: cc unavailable; skipping hybrid-ref compile-failure test");
        return;
    }
    let py = "from ._core import bump\ndef main() -> None:\n    print(bump(7))";
    let broken_sources = ["int bump(int x){return x+;}\n", "int bump(int x) {\n"];
    for src in broken_sources {
        let c = vec![("_core.c".to_string(), src.to_string())];
        match capture_cpython_hybrid_ref(py, &c, &bump_binding(Some("c_int"))) {
            Err(OracleError::Capture(msg)) => {
                assert!(msg.starts_with("cc -shared failed: "), "got: {msg}");
                assert!(
                    msg.len() > "cc -shared failed: ".len(),
                    "compiler text missing: {msg}"
                );
            }
            other => panic!("expected a capture error for {src:?}, got {other:?}"),
        }
    }
}

#[test]
fn relative_import_lines_indented_with_spaces_or_a_tab_are_stripped() {
    if !toolchain_available() {
        eprintln!("warning: cc/python3 unavailable; skipping hybrid-ref indented-import test");
        return;
    }
    // Leading spaces and a leading tab must both be stripped; otherwise the
    // import line is an unexpected indent and python3 exits non-zero.
    for prefix in ["   ", "\t"] {
        let py =
            format!("{prefix}from ._core import bump\ndef main() -> None:\n    print(bump(7))");
        let out = capture_cpython_hybrid_ref(&py, &bump_c_source(), &bump_binding(Some("c_int")))
            .expect("indented relative import is stripped");
        assert_eq!(out, "8", "prefix {prefix:?}");
    }
}
