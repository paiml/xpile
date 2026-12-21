//! Pins the toolchain gate of `HybridCcRustcProbe::toolchain_available`: it is
//! true only when BOTH `cc` and `rustc` spawn and exit 0. The end-to-end repair
//! tests skip on `false`, so a wrong answer either runs without a toolchain or
//! silently skips a real check.
//!
//! PATH is pointed at directories that hold fake tools, so the answer does not
//! depend on the machine's real toolchain. PATH is process-wide, so this binary
//! holds one test and no other test runs beside it.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use xpile_agent::HybridCcRustcProbe;

/// Writes an executable named `name` into `dir` that exits with `code`.
fn write_fake_tool(dir: &Path, name: &str, code: u8) {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\nexit {code}\n")).expect("write fake tool");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("chmod fake tool");
}

/// A fresh, empty directory unique to this run and to `tag`.
fn fresh_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("xpile_toolchain_gate_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fake tool dir");
    dir
}

#[test]
fn toolchain_available_requires_both_cc_and_rustc_to_exit_zero() {
    // (dir tag, cc exit code if present, rustc exit code if present, expected)
    let cases: [(&str, Option<u8>, Option<u8>, bool); 6] = [
        ("none", None, None, false),
        ("cc_only", Some(0), None, false),
        ("rustc_only", None, Some(0), false),
        ("cc_fails", Some(1), Some(0), false),
        ("rustc_fails", Some(0), Some(1), false),
        ("both_ok", Some(0), Some(0), true),
    ];

    let original_path = std::env::var_os("PATH");
    let mut observed = Vec::new();
    let mut dirs = Vec::new();
    for (tag, cc, rustc, _) in cases {
        let dir = fresh_dir(tag);
        if let Some(code) = cc {
            write_fake_tool(&dir, "cc", code);
        }
        if let Some(code) = rustc {
            write_fake_tool(&dir, "rustc", code);
        }
        std::env::set_var("PATH", &dir);
        observed.push(HybridCcRustcProbe::toolchain_available());
        dirs.push(dir);
    }

    match original_path {
        Some(path) => std::env::set_var("PATH", path),
        None => std::env::remove_var("PATH"),
    }
    for dir in &dirs {
        let _ = std::fs::remove_dir_all(dir);
    }

    for ((tag, _, _, expected), got) in cases.iter().zip(observed) {
        assert_eq!(got, *expected, "toolchain_available() for case `{tag}`");
    }
}
