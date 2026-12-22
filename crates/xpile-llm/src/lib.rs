//! Content-addressed cache key and error types for LLM calls.
//!
//! Cache key is the SHA-256 of `source_bytes`, a `0x00` byte, `xpile_version`,
//! a `0x00` byte, `model_id`, a `0x00` byte and `skills_hash`, in that order.
//! Equal inputs give equal keys on every run and machine. This crate does not
//! call a model or store or look up cached responses.
//!
//! See `contracts/xpile-determinism-v1.yaml` (TODO).

use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey(pub [u8; 32]);

impl CacheKey {
    pub fn compute(source: &[u8], xpile_version: &str, model_id: &str, skills_hash: &[u8]) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(source);
        hasher.update(b"\x00");
        hasher.update(xpile_version.as_bytes());
        hasher.update(b"\x00");
        hasher.update(model_id.as_bytes());
        hasher.update(b"\x00");
        hasher.update(skills_hash);
        let result = hasher.finalize();
        let mut bytes = [0u8; 32];
        bytes.copy_from_slice(&result);
        Self(bytes)
    }

    pub fn hex(&self) -> String {
        hex::encode(self.0)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("model invocation failed: {0}")]
    Invocation(String),
    #[error("cache error: {0}")]
    Cache(String),
}

#[cfg(test)]
mod tests {
    use super::{CacheKey, LlmError};

    // Known-answer vector. The digest was produced outside this crate:
    // sha256 over "src" NUL "0.1.619" NUL "model-x" NUL 0xab 0xcd, i.e. the
    // four fields joined by single NUL separators with no trailing NUL.
    #[test]
    fn compute_matches_known_sha256_digest_over_nul_joined_fields() {
        let key = CacheKey::compute(b"src", "0.1.619", "model-x", &[0xab, 0xcd]);
        assert_eq!(
            key.hex(),
            "1a4588bc85186b82574f6d19179ce6571c176b295c774c340c01b7bcf2a4338d"
        );
    }

    #[test]
    fn hex_is_64_lowercase_digits_matching_the_key_bytes() {
        let key = CacheKey::compute(b"src", "0.1.619", "model-x", &[0xab, 0xcd]);
        let hex = key.hex();
        assert_eq!(hex.len(), 64);
        assert!(hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
        assert!(hex.starts_with("1a4588bc85186b82"));
        let mut round_trip = [0u8; 32];
        for (i, pair) in hex.as_bytes().chunks(2).enumerate() {
            let s = std::str::from_utf8(pair).unwrap();
            round_trip[i] = u8::from_str_radix(s, 16).unwrap();
        }
        assert_eq!(round_trip, key.0);
    }

    #[test]
    fn each_of_the_four_inputs_changes_the_key() {
        let base = CacheKey::compute(b"src", "0.1.619", "model-x", &[1, 2]);
        assert_ne!(
            base,
            CacheKey::compute(b"srd", "0.1.619", "model-x", &[1, 2])
        );
        assert_ne!(
            base,
            CacheKey::compute(b"src", "0.1.620", "model-x", &[1, 2])
        );
        assert_ne!(
            base,
            CacheKey::compute(b"src", "0.1.619", "model-y", &[1, 2])
        );
        assert_ne!(
            base,
            CacheKey::compute(b"src", "0.1.619", "model-x", &[1, 3])
        );
    }

    #[test]
    fn nul_separator_stops_field_boundary_collisions() {
        // Without the separator, ("ab", "c") and ("a", "bc") hash the same bytes.
        let left = CacheKey::compute(b"ab", "c", "m", &[]);
        let right = CacheKey::compute(b"a", "bc", "m", &[]);
        assert_ne!(left, right);
        let version_vs_model = CacheKey::compute(b"s", "v", "w", &[]);
        let shifted = CacheKey::compute(b"s", "vw", "", &[]);
        assert_ne!(version_vs_model, shifted);
    }

    #[test]
    fn invocation_error_display_prefixes_the_model_failure_text() {
        let err = LlmError::Invocation("rate limited".to_string());
        assert_eq!(err.to_string(), "model invocation failed: rate limited");
    }

    #[test]
    fn cache_error_display_prefixes_the_cache_failure_text() {
        let err = LlmError::Cache("disk full".to_string());
        assert_eq!(err.to_string(), "cache error: disk full");
    }

    #[test]
    fn all_zero_key_renders_as_sixty_four_zero_digits() {
        assert_eq!(CacheKey([0u8; 32]).hex(), "0".repeat(64));
    }

    #[test]
    fn all_ones_key_renders_as_sixty_four_lowercase_f_digits() {
        assert_eq!(CacheKey([0xffu8; 32]).hex(), "f".repeat(64));
    }

    #[test]
    fn compute_twice_on_identical_inputs_gives_equal_keys() {
        let first = CacheKey::compute(b"src", "0.1.619", "model-x", &[0xab, 0xcd]);
        let second = CacheKey::compute(b"src", "0.1.619", "model-x", &[0xab, 0xcd]);
        assert_eq!(first, second);
    }

    #[test]
    fn empty_skills_hash_differs_from_a_single_zero_byte_skills_hash() {
        let empty = CacheKey::compute(b"src", "0.1.619", "model-x", &[]);
        let one_zero = CacheKey::compute(b"src", "0.1.619", "model-x", &[0]);
        assert_ne!(empty, one_zero);
    }
}
