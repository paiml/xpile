//! Pins the naga-validation stage of `wgsl_to_spirv_words`: WGSL that the
//! parser ACCEPTS but the `naga::valid::Validator` rejects must come back as
//! `SpirvCompileError::Validate`, not `WgslParse` or `SpvEmit`.

use xpile_spirv_codegen::{spirv_looks_real, wgsl_to_spirv_words, SpirvCompileError};

fn compute_main(workgroup_size: &str) -> String {
    format!("@compute @workgroup_size({workgroup_size}) fn main() {{}}")
}

#[test]
fn zero_workgroup_dimension_is_refused_by_naga_validation() {
    // Two different inputs: a zero in the first dimension and a zero in the
    // second. Both parse; both must be refused at the validation stage.
    for size in ["0", "1, 0"] {
        let err = wgsl_to_spirv_words(&compute_main(size))
            .expect_err("a zero workgroup dimension must be refused");
        assert!(
            matches!(&err, SpirvCompileError::Validate(msg) if msg.contains("OutOfRangeWorkgroupSize")),
            "@workgroup_size({size}) must fail at naga validation, got {err:?}"
        );
    }
}

#[test]
fn workgroup_dimension_of_one_is_the_accepted_boundary() {
    // One step above the refusal boundary: a dimension of 1 is accepted and
    // compiles to a real SPIR-V module.
    for size in ["1", "1, 1, 1"] {
        let words = wgsl_to_spirv_words(&compute_main(size))
            .unwrap_or_else(|e| panic!("@workgroup_size({size}) must compile, got {e}"));
        assert!(
            spirv_looks_real(&words),
            "@workgroup_size({size}) gave {words:?}"
        );
    }
}
