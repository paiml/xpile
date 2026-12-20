//! Pins the `QuorumPolicy::Strict` arm of `MultiEmitterBackend::lower`: text
//! equality decides between `DiffExecResult::Match { max_abs_diff: 0.0 }` and
//! `DiffExecResult::Divergent { max_abs_diff: f64::INFINITY, tolerance: 0.0 }`
//! with those exact values, and the artifact's primary text is always the
//! general emitter's output, never the specialist's.

use xpile_backend::{
    Artifact, Backend, BackendConfig, BackendError, DiffExecResult, EmittedText,
    MultiEmitterBackend, Profile, QuorumPolicy, QuorumStatus, Target, TargetEmitter,
};
use xpile_meta_hir::{Module, SourceLang};

/// Emitter that always matches and returns a fixed name and body.
struct Fixed {
    name: &'static str,
    body: &'static str,
}

impl TargetEmitter for Fixed {
    fn name(&self) -> &str {
        self.name
    }

    fn try_emit(
        &self,
        _module: &Module,
        _config: &BackendConfig,
    ) -> Option<Result<EmittedText, BackendError>> {
        Some(Ok(EmittedText {
            primary: self.body.to_string(),
            citations: Vec::new(),
        }))
    }
}

fn module() -> Module {
    Module {
        name: "strict-pinned".into(),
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

/// Lower a general + specialist pair under `Strict`.
fn strict_lower(general: &'static str, specialist: &'static str) -> Artifact {
    MultiEmitterBackend::new_with_specialist(
        Target::Ptx,
        Box::new(Fixed {
            name: "gen",
            body: general,
        }),
        Box::new(Fixed {
            name: "spec",
            body: specialist,
        }),
        QuorumPolicy::Strict,
    )
    .lower(&module(), &config())
    .expect("Strict lowering does not fail on text differences")
}

/// The `diff_exec` verdict recorded on a `Multi` artifact.
fn diff_exec_of(artifact: &Artifact) -> Option<DiffExecResult> {
    match &artifact.quorum_status {
        QuorumStatus::Multi { diff_exec, .. } => diff_exec.clone(),
        other => panic!("expected a Multi quorum status, got {other:?}"),
    }
}

#[test]
fn identical_texts_record_a_zero_diff_match_with_the_general_primary() {
    let alpha = strict_lower("kernel alpha", "kernel alpha");
    assert_eq!(
        diff_exec_of(&alpha),
        Some(DiffExecResult::Match { max_abs_diff: 0.0 })
    );
    assert_eq!(alpha.primary, "kernel alpha");

    let beta = strict_lower("kernel beta", "kernel beta");
    assert_eq!(
        diff_exec_of(&beta),
        Some(DiffExecResult::Match { max_abs_diff: 0.0 })
    );
    assert_eq!(beta.primary, "kernel beta");
}

#[test]
fn one_character_difference_records_infinite_divergence_with_zero_tolerance() {
    // Boundary one step past equality: the last byte differs.
    let last_byte = strict_lower("kernel alpha", "kernel alphb");
    assert_eq!(
        diff_exec_of(&last_byte),
        Some(DiffExecResult::Divergent {
            max_abs_diff: f64::INFINITY,
            tolerance: 0.0,
        })
    );
    assert_eq!(last_byte.primary, "kernel alpha");

    // Boundary one step past equality: a single trailing newline.
    let trailing = strict_lower("kernel beta\n", "kernel beta");
    assert_eq!(
        diff_exec_of(&trailing),
        Some(DiffExecResult::Divergent {
            max_abs_diff: f64::INFINITY,
            tolerance: 0.0,
        })
    );
    assert_eq!(trailing.primary, "kernel beta\n");
}
