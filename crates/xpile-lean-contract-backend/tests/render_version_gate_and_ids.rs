//! Behaviour of `LeanContractBackend::render` that the inline tests do not
//! pin: the Lean version gate one major version above the accepted 4, the
//! version carried in the rejection, the contract ID interpolated from the
//! input, and the citation list for a single dependency.

use xpile_contract_backend::{ContractBackend, ContractBackendError, ContractRenderConfig};
use xpile_contracts::{
    Contract, ContractFormat, ContractId, XpileContractLane, XpileContractLayer,
};
use xpile_lean_contract_backend::LeanContractBackend;

fn contract(id: &str, depends_on: &[&str]) -> Contract {
    Contract {
        id: ContractId::new(id),
        layer: XpileContractLayer::Translation,
        lane: XpileContractLane::Proof,
        depends_on: depends_on.iter().map(|d| ContractId::new(*d)).collect(),
        references: Vec::new(),
    }
}

fn config(lean_version: Option<(u32, u32)>) -> ContractRenderConfig {
    ContractRenderConfig {
        format: ContractFormat::LeanTheorem,
        embed_citation: true,
        include_falsification: false,
        lean_version,
    }
}

#[test]
fn lean_4_is_accepted_and_lean_5_is_rejected_with_the_version_it_was_given() {
    let c = contract("C-GATE", &[]);
    assert!(LeanContractBackend
        .render(&c, &config(Some((4, 0))))
        .is_ok());
    assert!(matches!(
        LeanContractBackend.render(&c, &config(Some((5, 0)))),
        Err(ContractBackendError::UnsupportedLeanVersion(Some((5, 0))))
    ));
}

#[test]
fn lean_2_is_rejected_and_the_error_carries_that_exact_version() {
    assert!(matches!(
        LeanContractBackend.render(&contract("C-GATE", &[]), &config(Some((2, 9)))),
        Err(ContractBackendError::UnsupportedLeanVersion(Some((2, 9))))
    ));
}

#[test]
fn render_interpolates_the_given_contract_id_and_cites_only_it_without_dependencies() {
    let doc = LeanContractBackend
        .render(&contract("C-OTHER-7", &[]), &config(None))
        .unwrap();
    assert!(doc
        .primary
        .contains("@[xpile_contract \"C-OTHER-7\", xpile_equation \"_scaffold\"]"));
    assert!(!doc.primary.contains("C-XPILE-EXAMPLE"));
    let cited: Vec<&str> = doc.citations.iter().map(ContractId::as_str).collect();
    assert_eq!(cited, ["C-OTHER-7"]);
}

#[test]
fn render_cites_own_id_then_a_single_dependency() {
    let doc = LeanContractBackend
        .render(
            &contract("C-THIRD-3", &["C-ONLY-DEP"]),
            &config(Some((4, 12))),
        )
        .unwrap();
    let cited: Vec<&str> = doc.citations.iter().map(ContractId::as_str).collect();
    assert_eq!(cited, ["C-THIRD-3", "C-ONLY-DEP"]);
}
