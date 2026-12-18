//! Lean 4 contract backend — scaffold stub.
//!
//! Renders [`xpile_contracts::Contract`] as Lean 4 theorem text. Each
//! emitted theorem carries an `@[xpile_contract "<id>", xpile_equation "<eq>"]`
//! attribute (parsed by Lean's elaborator — NOT regex) with the
//! contract ID preserved VERBATIM (no dash→underscore mangling).
//!
//! See `docs/specifications/sub/contract-backend-trait.md` §"Citation bridge
//! (decision #4 — revised post-audit)". Layer 2 contract:
//! `contracts/xlate-rust-fn-to-lean-thm-v1.yaml`.

use xpile_contract_backend::{
    ContractBackend, ContractBackendError, ContractRenderConfig, RenderedDoc,
};
use xpile_contracts::{Contract, ContractFormat};

pub struct LeanContractBackend;

impl ContractBackend for LeanContractBackend {
    fn name(&self) -> &'static str {
        "lean-theorem"
    }

    fn formats(&self) -> &[ContractFormat] {
        &[ContractFormat::LeanTheorem]
    }

    /// PMAT-1429: SCAFFOLD. `render` interpolates `contract.id` into a fixed
    /// `theorem _scaffold : True := True.intro` and ignores every other
    /// field. The only config knob it reads is `lean_version` (to reject
    /// Lean 3); `embed_citation` / `include_falsification` are ignored.
    fn renders_contract_body(&self) -> bool {
        false
    }

    fn render(
        &self,
        contract: &Contract,
        config: &ContractRenderConfig,
    ) -> Result<RenderedDoc, ContractBackendError> {
        // Lean 4 only — reject Lean 3 explicitly per design decision #1.
        match config.lean_version {
            Some((4, _)) | None => {}
            other => return Err(ContractBackendError::UnsupportedLeanVersion(other)),
        }
        // Stub rendering. Real impl emits theorems with @[xpile_contract] attrs.
        let primary = format!(
            "-- xpile-lean-contract-backend scaffold\n\
             import XpileContracts.Attr\n\
             \n\
             @[xpile_contract \"{id}\", xpile_equation \"_scaffold\"]\n\
             theorem _scaffold : True := True.intro\n",
            id = contract.id,
        );
        let citations = std::iter::once(contract.id.clone())
            .chain(contract.depends_on.iter().cloned())
            .collect();
        Ok(RenderedDoc {
            primary,
            sidecars: Vec::new(),
            citations,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xpile_contracts::{ContractId, XpileContractLane, XpileContractLayer};

    fn render(lean_version: Option<(u32, u32)>) -> Result<RenderedDoc, ContractBackendError> {
        let contract = Contract {
            id: ContractId::new("C-XPILE-EXAMPLE"),
            layer: XpileContractLayer::Translation,
            lane: XpileContractLane::Proof,
            depends_on: vec![ContractId::new("C-DEP-ONE"), ContractId::new("C-DEP-TWO")],
            references: Vec::new(),
        };
        let config = ContractRenderConfig {
            format: ContractFormat::LeanTheorem,
            embed_citation: true,
            include_falsification: false,
            lean_version,
        };
        LeanContractBackend.render(&contract, &config)
    }

    #[test]
    fn render_emits_contract_id_verbatim_in_the_xpile_contract_attribute() {
        let doc = render(Some((4, 0))).unwrap();
        assert!(doc
            .primary
            .contains("@[xpile_contract \"C-XPILE-EXAMPLE\", xpile_equation \"_scaffold\"]"));
        assert!(doc.sidecars.is_empty());
    }

    #[test]
    fn render_cites_own_id_then_each_dependency_in_order() {
        let doc = render(None).unwrap();
        let cited: Vec<&str> = doc.citations.iter().map(ContractId::as_str).collect();
        assert_eq!(cited, ["C-XPILE-EXAMPLE", "C-DEP-ONE", "C-DEP-TWO"]);
    }

    #[test]
    fn render_rejects_lean_3_and_accepts_lean_4_or_unset_version() {
        assert!(matches!(
            render(Some((3, 9))),
            Err(ContractBackendError::UnsupportedLeanVersion(Some((3, 9))))
        ));
        assert!(render(Some((4, 12))).is_ok());
        assert!(render(None).is_ok());
    }

    #[test]
    fn backend_declares_itself_a_scaffold_for_lean_theorem_only() {
        assert_eq!(LeanContractBackend.name(), "lean-theorem");
        assert_eq!(
            LeanContractBackend.formats(),
            &[ContractFormat::LeanTheorem]
        );
        assert!(!LeanContractBackend.renders_contract_body());
    }
}
