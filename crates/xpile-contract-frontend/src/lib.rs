//! ContractFrontend trait — proof-lane parsing abstraction.
//!
//! Parses notation into contract equation YAML. `latex` (math spans +
//! theorem-class environments) is the one registered
//! [`ContractFrontend`]. Sibling of `xpile_frontend::Frontend`; the
//! proof lane is disjoint from the code lane and does NOT produce
//! meta-HIR.
//!
//! Through v0.1.617 this summary advertised two further notations that
//! no impl parses — see PMAT-1465 and `crate_metadata_honesty.rs`, which
//! derives the parseable set from the live registry.
//!
//! Architectural invariants codified in
//! `contracts/xpile-contract-frontend-trait-v1.yaml`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use xpile_contracts::{ContractFormat, ContractId};

/// A single equation parsed from notation, in canonical YAML form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Equation {
    pub formula: String,
    pub domain: String,
    pub invariants: Vec<String>,
    pub preconditions: Vec<String>,
}

/// A single proof obligation parsed from a theorem-class environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofObligation {
    pub ty: ObligationType,
    pub property: String,
    pub formal: String,
    pub applies_to: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObligationType {
    Precondition,
    Postcondition,
    Invariant,
    Frame,
    Bound,
}

/// External reference (BibTeX entry, URL, file path).
pub type Reference = String;

/// Result of parsing a notation source into the proof-lane contract
/// substrate. `equations_only` invariant: NO meta-HIR is produced or
/// mutated by ContractFrontend implementations.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquationsBlock {
    pub equations: BTreeMap<String, Equation>,
    pub proof_obligations: Vec<ProofObligation>,
    pub references: Vec<Reference>,
    /// Contract IDs textually present in the source via structured
    /// citation constructs (LaTeX `\cite{}`/`\xpileContract{}`, Lean
    /// `@[xpile_contract ...]`, mdBook `<!-- xpile-contract: ... -->`).
    /// Parsers MUST extract these via the host format's structured
    /// parser, not via regex over body text. See
    /// `docs/specifications/sub/contract-frontend-trait.md`.
    pub citations: Vec<ContractId>,
}

#[derive(Debug, thiserror::Error)]
pub enum ContractFrontendError {
    #[error("parse error: {0}")]
    Parse(String),
    #[error("malformed citation construct: {0}")]
    MalformedCitation(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Proof-lane parsing trait. See `docs/specifications/sub/contract-frontend-trait.md`.
pub trait ContractFrontend: Send + Sync {
    /// Human-readable name, e.g. "latex", "lean-theorem", "mdbook".
    fn name(&self) -> &'static str;

    /// Formats this frontend handles. Each [`ContractFormat`] variant
    /// is owned by exactly one ContractFrontend (`format_ownership`).
    fn formats(&self) -> &[ContractFormat];

    /// Parse notation source to an EquationsBlock.
    ///
    /// Invariants: deterministic; produces no Module; preserves every
    /// citation textually present in the source.
    fn parse_to_equations(&self, source: &str) -> Result<EquationsBlock, ContractFrontendError>;
}

#[cfg(test)]
mod tests {
    use super::{ContractFrontendError, EquationsBlock, ObligationType};

    #[test]
    fn parse_error_display_prefixes_the_parse_failure_text() {
        let err = ContractFrontendError::Parse("unexpected token".to_string());
        assert_eq!(err.to_string(), "parse error: unexpected token");
    }

    #[test]
    fn malformed_citation_display_prefixes_the_citation_text() {
        let err = ContractFrontendError::MalformedCitation("\\xpileContract{".to_string());
        assert_eq!(
            err.to_string(),
            "malformed citation construct: \\xpileContract{"
        );
    }

    #[test]
    fn io_error_converts_with_from_and_displays_the_inner_message() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "no such file");
        let err = ContractFrontendError::from(io);
        assert!(matches!(err, ContractFrontendError::Io(_)));
        assert_eq!(err.to_string(), "io error: no such file");
    }

    #[test]
    fn default_equations_block_is_empty_in_every_field() {
        let block = EquationsBlock::default();
        assert!(block.equations.is_empty());
        assert!(block.proof_obligations.is_empty());
        assert!(block.references.is_empty());
        assert!(block.citations.is_empty());
    }

    fn parse_obligation_type(s: &str) -> Result<ObligationType, serde::de::value::Error> {
        use serde::de::IntoDeserializer;
        use serde::Deserialize;
        ObligationType::deserialize(s.into_deserializer())
    }

    #[test]
    fn obligation_type_deserializes_snake_case_names_and_rejects_pascal_case() {
        assert_eq!(
            parse_obligation_type("precondition").unwrap(),
            ObligationType::Precondition
        );
        assert_eq!(
            parse_obligation_type("postcondition").unwrap(),
            ObligationType::Postcondition
        );
        assert_eq!(
            parse_obligation_type("invariant").unwrap(),
            ObligationType::Invariant
        );
        assert_eq!(
            parse_obligation_type("frame").unwrap(),
            ObligationType::Frame
        );
        assert_eq!(
            parse_obligation_type("bound").unwrap(),
            ObligationType::Bound
        );
        assert!(parse_obligation_type("Precondition").is_err());
    }
}
