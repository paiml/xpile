//! Python names as names of Ruchy 5.

use crate::helpers::is_helper;

// ruchy 5.21.0: its keywords, `main` and its built-in names without a dot.
const TAKEN: &str = "\
def total tool type let mut if then else match fun for in while do requires ensures \
true false secret declassify main \
sum map fold zeros fill fin nat int_to_f64 f64_to_f32 f32_to_f64 nat_to_f64 nat_to_f32 \
sum_f32 sqrt_f64 sqrt_f32 is_finite_f64 is_finite_f32 exp_f64 ln_f64 sin_f64 cos_f64 \
tanh_f64 abs_f64 floor_f64 ceil_f64 trunc_f64 nearest_f64 atan2_f64 atan_f64 asin_f64 \
acos_f64 sinh_f64 cosh_f64 log2_f64 log10_f64 tan_f64 hypot_f64 expm1_f64 ln1p_f64 \
sigmoid_f64 softplus_f64 clamp_f64 lerp_f64 smoothstep_f64 abs_f32 ceil_f32 floor_f32 \
trunc_f32 nearest_f32 min_f32 max_f32 copysign_f32 clamp_f32 lerp_f32 smoothstep_f32 \
hypot_f32 exp2_f64 cbrt_f64 erf_f64 gelu_f64 silu_f64 sign_f64 relu_f64 relu_f32 pow_f64 \
min_f64 max_f64 copysign_f64 cholesky cholesky_solve cholesky_f32 cholesky_solve_f32 \
lu_solve lu_l lu_u lu_p syrk syr2k trmm symm qr_r qr_q qr_solve trsm fft ifft rfft irfft \
fft2 fft3 ifft3 fft_batched dft philox threefry threefry_f64 tensor reshape einsum matmul \
batch_matmul outer trace csr sparse_identity sparse_dense spmm spgemm masked \
observed_counts filter_columns column_means sparse_column_means knn_graph read_file \
secret_file secret_env write_file print tool \
fma_f32 wrapping_add wrapping_sub wrapping_mul \
";

fn taken(n: &str) -> bool {
    TAKEN.split_whitespace().any(|t| t == n) || is_helper(n)
}

/// `n` as Ruchy 5 can take it. A taken name gets a `_` after it, and one that does
/// not start with a small letter gets `v_` before it. So that no two names become
/// one, `total_` and `v_N` get another `_` or `v_` too.
pub(crate) fn name(n: &str) -> Result<String, String> {
    if n.is_empty() || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("the name `{n}` cannot be used"));
    }
    if taken(n.trim_end_matches('_')) {
        return Ok(format!("{n}_"));
    }
    let bare = n.trim_start_matches("v_");
    if bare.starts_with(|c: char| c.is_ascii_uppercase()) || bare == "_" {
        return Ok(format!("v_{n}"));
    }
    Ok(n.to_string())
}

#[test]
fn no_two_names_become_one() {
    let base = [
        "total", "total_", "total__", "sum", "sum_", "py_mod", "py_mod_", "x", "x_",
    ];
    let more = [
        "N", "v_N", "v_v_N", "v_n", "v_", "_", "v__", "__", "_N", "v", "Total", "N_",
    ];
    let all: Vec<&str> = base.into_iter().chain(more).collect();
    let mut written: Vec<String> = all.iter().map(|n| name(n).unwrap()).collect();
    assert_eq!(name("total").unwrap(), "total_");
    assert_eq!(name("N").unwrap(), "v_N");
    assert_eq!(name("x").unwrap(), "x");
    for w in &written {
        let start = w.starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
        assert!(start && !taken(w) && w != "_", "{w}");
    }
    written.sort();
    written.dedup();
    assert_eq!(written.len(), all.len(), "{written:?}");
    assert!(name("").is_err() && name("é").is_err());
}
