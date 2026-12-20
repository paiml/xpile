//! Pins the installed-DiffExec-engine branch of `MultiEmitterBackend::lower`:
//! an engine error becomes a hard `BackendError::Lower` naming the target
//! (it must never masquerade as `NotRun`), and the engine receives the general
//! text, then the specialist text, then the configured tolerance.

use std::sync::{Arc, Mutex};

use xpile_backend::{
    Backend, BackendConfig, BackendError, DiffExecEngine, DiffExecResult, EmittedText,
    MultiEmitterBackend, Profile, QuorumPolicy, Target, TargetEmitter,
};
use xpile_meta_hir::{Module, SourceLang};

/// Emitter that always matches and returns a fixed name and body.
struct Fixed(&'static str, &'static str);

impl TargetEmitter for Fixed {
    fn name(&self) -> &str {
        self.0
    }

    fn try_emit(
        &self,
        _module: &Module,
        _config: &BackendConfig,
    ) -> Option<Result<EmittedText, BackendError>> {
        Some(Ok(EmittedText {
            primary: self.1.to_string(),
            citations: Vec::new(),
        }))
    }
}

/// Engine whose run fails with the given driver message.
struct FailingEngine(&'static str);

impl DiffExecEngine for FailingEngine {
    fn execute_and_compare(
        &self,
        _general_text: &str,
        _specialist_text: &str,
        _module: &Module,
        _config: &BackendConfig,
        _tolerance: f64,
    ) -> Result<DiffExecResult, String> {
        Err(self.0.to_string())
    }
}

/// Engine that records the arguments it was called with, then reports a match.
#[derive(Default)]
struct RecordingEngine {
    seen: Mutex<Option<(String, String, f64)>>,
}

impl DiffExecEngine for RecordingEngine {
    fn execute_and_compare(
        &self,
        general_text: &str,
        specialist_text: &str,
        _module: &Module,
        _config: &BackendConfig,
        tolerance: f64,
    ) -> Result<DiffExecResult, String> {
        *self.seen.lock().unwrap() = Some((
            general_text.to_string(),
            specialist_text.to_string(),
            tolerance,
        ));
        Ok(DiffExecResult::Match { max_abs_diff: 0.0 })
    }
}

fn module() -> Module {
    Module {
        name: "engine-hook".into(),
        source_lang: SourceLang::Rust,
        items: Vec::new(),
        ffi_boundaries: Vec::new(),
    }
}

fn config(target: Target) -> BackendConfig {
    BackendConfig {
        target,
        profile: Profile::RustOut,
        hardware: None,
        emit_contracts: true,
    }
}

/// Lower a two-emitter backend whose installed engine fails with `engine_err`,
/// and return the message of the hard error it must produce.
fn engine_failure_message(target: Target, engine_err: &'static str) -> String {
    let backend = MultiEmitterBackend::new_with_specialist(
        target,
        Box::new(Fixed("gen", "general body")),
        Box::new(Fixed("spec", "specialist body")),
        QuorumPolicy::DiffExec { tolerance: 1e-6 },
    )
    .with_diff_exec_engine(Arc::new(FailingEngine(engine_err)));
    match backend.lower(&module(), &config(target)) {
        Err(BackendError::Lower(msg)) => msg,
        other => panic!("expected a hard Lower error, got {other:?}"),
    }
}

#[test]
fn engine_error_on_ptx_is_a_hard_lower_error_with_the_engine_message() {
    assert_eq!(
        engine_failure_message(Target::Ptx, "driver fault"),
        "DiffExec engine for Ptx failed: driver fault"
    );
}

#[test]
fn engine_error_on_wgsl_names_that_target_and_its_own_message() {
    assert_eq!(
        engine_failure_message(Target::Wgsl, "launch error"),
        "DiffExec engine for Wgsl failed: launch error"
    );
}

/// Lower with a recording engine and return what the engine was called with.
fn recorded_call(
    general: &'static str,
    specialist: &'static str,
    tol: f64,
) -> (String, String, f64) {
    let engine = Arc::new(RecordingEngine::default());
    let backend = MultiEmitterBackend::new_with_specialist(
        Target::Ptx,
        Box::new(Fixed("gen", general)),
        Box::new(Fixed("spec", specialist)),
        QuorumPolicy::DiffExec { tolerance: tol },
    )
    .with_diff_exec_engine(engine.clone());
    backend
        .lower(&module(), &config(Target::Ptx))
        .expect("lower must succeed with a recording engine");
    let seen = engine.seen.lock().unwrap().clone();
    seen.expect("the installed engine must be called")
}

#[test]
fn engine_receives_general_then_specialist_text_and_tolerance() {
    assert_eq!(
        recorded_call("general alpha", "specialist one", 1e-6),
        (
            "general alpha".to_string(),
            "specialist one".to_string(),
            1e-6
        )
    );
}

#[test]
fn engine_receives_the_second_inputs_not_hardcoded_values() {
    assert_eq!(
        recorded_call("gen B", "spec B is longer", 2.5e-3),
        ("gen B".to_string(), "spec B is longer".to_string(), 2.5e-3)
    );
}
