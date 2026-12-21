//! Pins the SPIR-V version word that `wgsl_to_spirv_words` writes into a real
//! compiled module. The naga `spv` options set `lang_version: (1, 3)`, so word
//! 1 of every emitted module must be `0x0001_0300` (SPIR-V 1.3).
//!
//! Two different real shaders are compiled, the xpile general emitter output
//! and a minimal inline `@compute` entry point, so the pin is not tied to one
//! module's body.

use xpile_spirv_codegen::{general_real_wgsl, wgsl_to_spirv_words};

/// SPIR-V 1.3 version word (`(major << 16) | (minor << 8)`).
const SPIRV_1_3: u32 = 0x0001_0300;

/// The version word (word 1) of the module compiled from `wgsl`.
fn version_word(wgsl: &str) -> u32 {
    let words = wgsl_to_spirv_words(wgsl).expect("shader must compile to SPIR-V");
    words[1]
}

#[test]
fn real_compile_declares_spirv_1_3_for_two_different_shaders() {
    let emitted = general_real_wgsl().expect("real xpile WGSL emit");
    let minimal = "@compute @workgroup_size(1)\nfn main() {}\n";
    assert_eq!(
        version_word(&emitted),
        SPIRV_1_3,
        "xpile's emitted saxpy shader must compile to SPIR-V 1.3"
    );
    assert_eq!(
        version_word(minimal),
        SPIRV_1_3,
        "a minimal compute entry point must compile to SPIR-V 1.3"
    );
}
