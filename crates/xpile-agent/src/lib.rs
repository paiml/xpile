//! Bounded agent loop for transpile repair.
//!
//! Adapted from alchemize's four-tool loop, generalized for multiple
//! source languages and cross-language boundaries.
//!
//! Tools exposed to the agent:
//!   - `read_file(path)`
//!   - `write_file_in_lang(lang, path, content)`
//!   - `cargo_build()`
//!   - `cargo_test()`
//!   - `run_hybrid_oracle()`
//!   - `apply_skill(name)`
//!
//! Exit condition: `cargo_build` && `cargo_test --oracle` pass.
//! Failure mode: budget exhaustion (iterations / tokens / wall-clock).
//!
//! PMAT-908 (Sprint Day 9) lands the first *executing* increment: a bounded,
//! fail-closed, deterministic [`repair`] loop. See [`repair::RepairLoop`].

pub mod repair;

pub use repair::{
    FfiArgCastRepair, FfiReturnCastRepair, FloatReprRepair, HybridCcRustcProbe, Probe, RepairLoop,
    RepairOutcome, RepairRule, Symptom,
};

use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Budget {
    pub max_iterations: u32,
    pub max_tokens: u64,
    pub max_wall_clock: Duration,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_iterations: 8,
            max_tokens: 200_000,
            max_wall_clock: Duration::from_secs(300),
        }
    }
}

#[derive(Debug)]
pub struct Session {
    pub model_id: String,
    pub budget: Budget,
}

impl Session {
    pub fn new(model_id: impl Into<String>) -> Self {
        Self {
            model_id: model_id.into(),
            budget: Budget::default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("budget exhausted: {0}")]
    BudgetExhausted(String),
    #[error("oracle failure: {0}")]
    Oracle(String),
    #[error("io failure: {0}")]
    Io(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_default_pins_iteration_token_and_wall_clock_limits() {
        let b = Budget::default();
        assert_eq!(b.max_iterations, 8);
        assert_eq!(b.max_tokens, 200_000);
        assert_eq!(b.max_wall_clock, Duration::from_secs(300));
    }

    #[test]
    fn session_new_keeps_model_id_and_starts_with_default_budget() {
        let s = Session::new("model-x");
        assert_eq!(s.model_id, "model-x");
        assert_eq!(s.budget.max_iterations, Budget::default().max_iterations);
        assert_eq!(s.budget.max_tokens, Budget::default().max_tokens);
        assert_eq!(s.budget.max_wall_clock, Budget::default().max_wall_clock);
    }

    #[test]
    fn session_new_accepts_an_owned_model_id() {
        assert_eq!(Session::new(String::from("owned")).model_id, "owned");
    }

    #[test]
    fn agent_error_display_prefixes_each_failure_kind() {
        assert_eq!(
            AgentError::BudgetExhausted("8 iterations".into()).to_string(),
            "budget exhausted: 8 iterations"
        );
        assert_eq!(
            AgentError::Oracle("cargo test failed".into()).to_string(),
            "oracle failure: cargo test failed"
        );
        assert_eq!(
            AgentError::Io("broken pipe".into()).to_string(),
            "io failure: broken pipe"
        );
    }
}
