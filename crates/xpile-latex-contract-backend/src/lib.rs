//! LaTeX contract backend — scaffold stub.
//!
//! Renders [`xpile_contracts::Contract`] as publication-quality LaTeX.
//! Each theorem environment is preceded by a `\xpileContract{<id>}{<eq>}`
//! macro that expands to a `\label{xpile:<id>:<eq>}` — parseable by
//! `latexmk`, `biblatex`, and the standard LaTeX cross-reference
//! tooling (NOT regex over body text).
//!
//! See `docs/specifications/sub/contract-backend-trait.md` §"Citation bridge
//! (decision #4 — revised post-audit)". Vendors `xpile-contracts.sty`
//! as a sidecar.

use xpile_contract_backend::{
    ContractBackend, ContractBackendError, ContractRenderConfig, RenderedDoc,
};
use xpile_contracts::{Contract, ContractFormat};

pub struct LatexContractBackend;

impl ContractBackend for LatexContractBackend {
    fn name(&self) -> &'static str {
        "latex"
    }

    fn formats(&self) -> &[ContractFormat] {
        &[ContractFormat::LatexMath]
    }

    /// PMAT-1429: SCAFFOLD. `render` interpolates `contract.id` into a fixed
    /// theorem body labelled `_scaffold` and ignores every other field — and
    /// the whole of [`ContractRenderConfig`], including the documented
    /// `embed_citation` / `include_falsification` knobs. Nothing about the
    /// contract's content reaches the `.tex`.
    fn renders_contract_body(&self) -> bool {
        false
    }

    fn render(
        &self,
        contract: &Contract,
        _config: &ContractRenderConfig,
    ) -> Result<RenderedDoc, ContractBackendError> {
        let primary = format!(
            "% xpile-latex-contract-backend scaffold\n\
             % Requires xpile-contracts.sty\n\
             \n\
             \\xpileContract{{{id}}}{{_scaffold}}\n\
             \\begin{{theorem}}[\\texttt{{{id}}}]\n\
             Scaffold — replace with real rendering of contract equations.\n\
             \\end{{theorem}}\n",
            id = contract.id,
        );
        let citations = std::iter::once(contract.id.clone())
            .chain(contract.depends_on.iter().cloned())
            .collect();
        Ok(RenderedDoc {
            primary,
            sidecars: vec![(
                "xpile-contracts.sty".to_string(),
                b"% xpile-contracts.sty (vendored, scaffold)\n\\NeedsTeXFormat{LaTeX2e}\n\\ProvidesPackage{xpile-contracts}\n\\newcommand{\\xpileContract}[2]{\\label{xpile:#1:#2}}\n".to_vec(),
            )],
            citations,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xpile_contracts::{ContractId, XpileContractLane, XpileContractLayer};

    fn render(deps: &[&str]) -> RenderedDoc {
        let contract = Contract {
            id: ContractId::new("C-XPILE-A"),
            layer: XpileContractLayer::Translation,
            lane: XpileContractLane::Proof,
            depends_on: deps.iter().map(|d| ContractId::new(*d)).collect(),
            references: Vec::new(),
        };
        let config = ContractRenderConfig {
            format: ContractFormat::LatexMath,
            embed_citation: true,
            include_falsification: false,
            lean_version: None,
        };
        LatexContractBackend.render(&contract, &config).unwrap()
    }

    #[test]
    fn backend_reports_latex_name_format_and_scaffold_status() {
        assert_eq!(LatexContractBackend.name(), "latex");
        assert_eq!(LatexContractBackend.formats(), &[ContractFormat::LatexMath]);
        assert!(!LatexContractBackend.renders_contract_body());
    }

    #[test]
    fn render_emits_label_macro_and_theorem_for_contract_id() {
        let doc = render(&[]);
        assert!(doc
            .primary
            .contains("\\xpileContract{C-XPILE-A}{_scaffold}"));
        assert!(doc
            .primary
            .contains("\\begin{theorem}[\\texttt{C-XPILE-A}]"));
        assert!(doc.primary.contains("\\end{theorem}"));
    }

    #[test]
    fn render_citations_are_contract_id_then_dependencies_in_order() {
        let doc = render(&["C-XPILE-B", "C-XPILE-C"]);
        let ids = ["C-XPILE-A", "C-XPILE-B", "C-XPILE-C"];
        assert_eq!(doc.citations, ids.map(ContractId::new).to_vec());
    }

    #[test]
    fn render_ships_one_sidecar_package_with_label_macro() {
        let doc = render(&[]);
        assert_eq!(doc.sidecars.len(), 1);
        let (name, bytes) = &doc.sidecars[0];
        assert_eq!(name, "xpile-contracts.sty");
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\\ProvidesPackage{xpile-contracts}"));
        assert!(text.contains("\\newcommand{\\xpileContract}[2]{\\label{xpile:#1:#2}}"));
    }
}
