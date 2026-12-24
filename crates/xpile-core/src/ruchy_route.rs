//! One backend owns [`Target::Ruchy`]; the profile picks its writer.
//! [`Profile::RuchyOut`] writes Ruchy 5, [`Profile::RustOut`] the older text.

use xpile_backend::{Artifact, Backend, BackendConfig, BackendError, Profile};
use xpile_backend::{QuorumStatus, Target};
use xpile_meta_hir::Module;
use xpile_ruchy_codegen::RuchyBackend;

pub struct RuchyRoute;

impl Backend for RuchyRoute {
    fn name(&self) -> &'static str {
        "ruchy"
    }

    fn targets(&self) -> &[Target] {
        &[Target::Ruchy]
    }

    fn lower(&self, module: &Module, config: &BackendConfig) -> Result<Artifact, BackendError> {
        match config.profile {
            Profile::RustOut => RuchyBackend.lower(module, config),
            Profile::RuchyOut => ruchy5(module, config),
        }
    }
}

/// The whole module, or a refusal by name and no text at all.
fn ruchy5(module: &Module, config: &BackendConfig) -> Result<Artifact, BackendError> {
    let functions = xpile_ruchy5_codegen::lower_module(module).map_err(BackendError::Lower)?;
    let artifact = Artifact {
        primary: xpile_ruchy5_codegen::print(&functions),
        sidecars: Vec::new(),
        citations: Vec::new(),
        quorum_status: QuorumStatus::Single {
            emitter: "xpile-ruchy5-codegen".to_string(),
        },
    };
    Ok(artifact.with_citations(config.emit_contracts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use xpile_frontend::Frontend;

    #[test]
    fn the_profile_picks_the_writer() {
        let config = |profile| BackendConfig {
            target: Target::Ruchy,
            profile,
            hardware: None,
            emit_contracts: true,
        };
        for source in [
            "def add(a: int, b: int) -> int:\n    return a + b\n",
            "def neg(x: float) -> float:\n    return -x\n",
            "def both(a: bool, b: bool) -> bool:\n    return a and b\n",
        ] {
            let module = depyler_frontend::PythonFrontend
                .parse_and_lower("s.py".as_ref(), source)
                .expect("sample lowers");
            let lower = |backend: &dyn Backend, p| backend.lower(&module, &config(p)).unwrap();
            let old = lower(&RuchyBackend, Profile::RustOut);
            assert_eq!(lower(&RuchyRoute, Profile::RustOut), old);
            let new = lower(&RuchyRoute, Profile::RuchyOut).primary;
            assert!(new.lines().any(|l| l.starts_with("def ")), "{new}");
        }
    }
}
