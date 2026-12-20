//! Pins the PMAT-1006 gate in `MultiEmitterBackend::lower`: the extra
//! emitters added with `with_diff_exec_extra_emitters` are reported in
//! `QuorumStatus::Multi::emitters` only when the DiffExec engine actually
//! executed (`Match` or `Divergent`), never for `NotRun` or when no engine
//! is installed.

use std::sync::Arc;

use xpile_backend::{
    Backend, BackendConfig, BackendError, DiffExecEngine, DiffExecResult, EmittedText,
    MultiEmitterBackend, Profile, QuorumPolicy, QuorumStatus, Target, TargetEmitter,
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

/// DiffExec engine that returns a result chosen by the test.
struct FixedEngine(DiffExecResult);

impl DiffExecEngine for FixedEngine {
    fn execute_and_compare(
        &self,
        _general_text: &str,
        _specialist_text: &str,
        _module: &Module,
        _config: &BackendConfig,
        _tolerance: f64,
    ) -> Result<DiffExecResult, String> {
        Ok(self.0.clone())
    }
}

fn module() -> Module {
    Module {
        name: "pinned".into(),
        source_lang: SourceLang::Rust,
        items: Vec::new(),
        ffi_boundaries: Vec::new(),
    }
}

fn config() -> BackendConfig {
    BackendConfig {
        target: Target::Ptx,
        profile: Profile::RustOut,
        hardware: None,
        emit_contracts: true,
    }
}

fn backend(
    general: &'static str,
    specialist: &'static str,
    engine: Option<DiffExecResult>,
    extras: &[&str],
) -> MultiEmitterBackend {
    let mut b = MultiEmitterBackend::new_with_specialist(
        Target::Ptx,
        Box::new(Fixed(general, "general body")),
        Box::new(Fixed(specialist, "specialist body")),
        QuorumPolicy::DiffExec { tolerance: 1e-6 },
    )
    .with_diff_exec_extra_emitters(extras.iter().map(|s| s.to_string()).collect());
    if let Some(result) = engine {
        b = b.with_diff_exec_engine(Arc::new(FixedEngine(result)));
    }
    b
}

fn lowered_emitters(b: &MultiEmitterBackend) -> Vec<String> {
    let artifact = b.lower(&module(), &config()).expect("lower must succeed");
    match artifact.quorum_status {
        QuorumStatus::Multi { emitters, .. } => emitters,
        other => panic!("expected a Multi quorum status, got {other:?}"),
    }
}

#[test]
fn executed_match_appends_the_extra_emitter() {
    let b = backend(
        "gen-one",
        "spec-one",
        Some(DiffExecResult::Match { max_abs_diff: 0.0 }),
        &["rustc-nvptx"],
    );
    assert_eq!(
        lowered_emitters(&b),
        vec!["gen-one", "spec-one", "rustc-nvptx"]
    );
}

#[test]
fn executed_divergence_appends_every_extra_emitter_in_order() {
    let b = backend(
        "gen-two",
        "spec-two",
        Some(DiffExecResult::Divergent {
            max_abs_diff: 1.5,
            tolerance: 1e-6,
        }),
        &["alpha", "beta"],
    );
    assert_eq!(
        lowered_emitters(&b),
        vec!["gen-two", "spec-two", "alpha", "beta"]
    );
}

#[test]
fn not_run_engine_drops_the_extra_emitters() {
    let b = backend(
        "gen-one",
        "spec-one",
        Some(DiffExecResult::NotRun {
            reason: "no GPU".to_string(),
        }),
        &["rustc-nvptx"],
    );
    assert_eq!(lowered_emitters(&b), vec!["gen-one", "spec-one"]);
}

#[test]
fn missing_engine_drops_the_extra_emitters() {
    let b = backend("gen-two", "spec-two", None, &["rustc-nvptx", "other"]);
    assert_eq!(lowered_emitters(&b), vec!["gen-two", "spec-two"]);
}

#[test]
fn executed_match_with_no_extras_reports_only_the_voters() {
    let b = backend(
        "gen-two",
        "spec-two",
        Some(DiffExecResult::Match { max_abs_diff: 0.0 }),
        &[],
    );
    assert_eq!(lowered_emitters(&b), vec!["gen-two", "spec-two"]);
}
