//! Pins `PythonOracle::available` and `CExtensionOracle::available` against a
//! direct probe of the same program. The other oracle tests use these functions
//! only as skip guards, so a constant `false` here would make them pass without
//! running anything.

use std::process::Command;
use xpile_oracle::{CExtensionOracle, PythonOracle};

/// Run `program --version` the way the oracles' availability checks do, and
/// report whether the process could be spawned.
fn probe(program: &str) -> bool {
    Command::new(program).arg("--version").output().is_ok()
}

#[test]
fn python_oracle_available_matches_a_direct_python3_probe() {
    assert_eq!(PythonOracle::available(), probe("python3"));
}

#[test]
fn c_extension_oracle_available_matches_a_direct_cc_probe() {
    assert_eq!(CExtensionOracle::available(), probe("cc"));
}
