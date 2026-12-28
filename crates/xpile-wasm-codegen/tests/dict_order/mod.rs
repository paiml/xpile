//! Shared by the witnesses of dict order (paiml/xpile#2127). A loop over a dict
//! may depend on the order: a removal keeps it, as in CPython. A module that uses
//! a set is the exception, because a dict filled from one has the set's order.
#![allow(dead_code)]

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use depyler_frontend::PythonFrontend;
use xpile_frontend::{AliasSemantics, Frontend, LoweringProfile};
use xpile_wasm_codegen::{emit_module, wasm_runtime_available};

/// The program `src` in a module that uses a set.
pub fn with_a_set(src: &str) -> String {
    format!("{src}\ndef uses_a_set() -> int:\n    s: set[int] = {{1}}\n    return len(s)\n")
}

pub fn emit(src: &str) -> Result<String, String> {
    let profile = LoweringProfile {
        alias_semantics: AliasSemantics::Reference,
        runtime_abort: true,
    };
    let module = PythonFrontend
        .parse_and_lower_profiled(Path::new("order.py"), src, profile)
        .map_err(|e| e.to_string())?;
    emit_module(&module).map_err(|e| e.to_string())
}

/// What `func()` of `wat` gives: its value, or `None` when it stops.
pub fn run_wat(wat: &str, func: &str) -> Option<String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("xpile-wasm-order-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("work dir");
    let (text, binary) = (dir.join("p.wat"), dir.join("p.wasm"));
    std::fs::write(&text, wat).expect("write wat");
    let built = Command::new("wat2wasm")
        .arg(&text)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("spawn wat2wasm");
    assert!(
        built.status.success(),
        "wat2wasm: {}\n{wat}",
        String::from_utf8_lossy(&built.stderr)
    );
    let run = Command::new("wasm-interp")
        .arg(&binary)
        .arg("--run-all-exports")
        .output()
        .expect("spawn wasm-interp");
    std::fs::remove_dir_all(&dir).ok();
    let shown = String::from_utf8_lossy(&run.stdout).into_owned();
    let start = format!("{func}() => ");
    let given = shown
        .lines()
        .find_map(|l| l.strip_prefix(&start))
        .unwrap_or_else(|| panic!("no result of `{func}` in:\n{shown}"));
    match given.split_once(':') {
        Some(("error", why)) => {
            let stops = ["unreachable executed", "integer divide by zero"];
            assert!(stops.contains(&why.trim()), "not a stop: {shown}");
            None
        }
        Some((_, value)) => Some(value.to_string()),
        None => panic!("not a result: {given}"),
    }
}

/// `func()` of `src` gives the same int on WASM as in CPython, or stops in both.
pub fn runs_as_python(src: &str, func: &str) {
    let wat = emit(src).unwrap_or_else(|e| panic!("refused: {e}\n{src}"));
    if !wasm_runtime_available() {
        eprintln!("SKIPPED the run: no WABT on this machine");
        return;
    }
    let py = Command::new("python3")
        .arg("-c")
        .arg(format!("{src}\nprint({func}())\n"))
        .output()
        .expect("spawn python3");
    let want = py
        .status
        .success()
        .then(|| String::from_utf8_lossy(&py.stdout).trim().to_string());
    assert_eq!(
        run_wat(&wat, func),
        want,
        "WASM differs from python3 on:\n{src}"
    );
}
