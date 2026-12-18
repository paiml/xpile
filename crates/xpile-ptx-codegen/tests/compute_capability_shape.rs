//! Pins the shape check for PTX `.target` operands: `validate_compute_capability`.
//! Each input is a literal string; refusals must echo the rejected input back.

use xpile_ptx_codegen::validate_compute_capability;

#[test]
fn accepts_plain_and_variant_targets() {
    for cap in [
        "sm_80",
        "sm_89",
        "sm_90a",
        "sm_100f",
        "sm_120a",
        "compute_90",
    ] {
        assert!(
            validate_compute_capability(cap).is_ok(),
            "`{cap}` should be accepted"
        );
    }
}

#[test]
fn refuses_malformed_targets_and_echoes_the_input() {
    for cap in [
        "bogus",
        "SM_80",
        "sm_",
        "sm_a",
        "sm_80aa",
        "sm_8x",
        "sm_80 ; rm",
        "",
    ] {
        let err =
            validate_compute_capability(cap).expect_err("a malformed capability must be refused");
        assert_eq!(err.got, cap);
    }
}
