//! `RepairOutcome::is_match` on each terminal variant, built from plain values.
//! Nothing here runs a loop or touches a toolchain.

use xpile_agent::{RepairOutcome, Symptom};

#[test]
fn is_match_is_false_for_exhausted_build_error_and_divergence() {
    let build = RepairOutcome::Exhausted {
        iterations: 3,
        last: Symptom::BuildError {
            stderr: "error[E0308]: mismatched types".to_string(),
        },
    };
    assert!(!build.is_match());

    // Zero iterations and a divergence symptom: a different iteration count and a
    // different symptom kind from the case above.
    let divergence = RepairOutcome::Exhausted {
        iterations: 0,
        last: Symptom::Divergence {
            index: 1,
            expected: "7".to_string(),
            actual: "8".to_string(),
        },
    };
    assert!(!divergence.is_match());
}

#[test]
fn is_match_is_true_for_already_matching_and_repaired() {
    let already = RepairOutcome::AlreadyMatching {
        source: "fn a() {}".to_string(),
    };
    assert!(already.is_match());

    let repaired = RepairOutcome::Repaired {
        iterations: 2,
        source: "fn b() {}".to_string(),
    };
    assert!(repaired.is_match());
}
