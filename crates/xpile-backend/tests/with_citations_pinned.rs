//! Pins `Artifact::with_citations`: the `emit` flag decides whether the
//! `xpile-contract` citations are stripped from `primary`, and nothing else
//! on the artifact changes.

use xpile_backend::{Artifact, QuorumStatus};
use xpile_contracts::ContractId;

fn artifact(primary: &str) -> Artifact {
    Artifact {
        primary: primary.to_string(),
        sidecars: vec![("notes.txt".to_string(), vec![1, 2, 3])],
        citations: vec![ContractId::new("C-PY-INT-ARITH")],
        quorum_status: QuorumStatus::Single {
            emitter: "rust".to_string(),
        },
    }
}

#[test]
fn with_citations_false_drops_a_standalone_citation_line_and_keeps_the_rest() {
    let original = artifact("// xpile-contract: C-PY-INT-ARITH\nfn f() {}\n");
    let expected = artifact("fn f() {}\n");
    assert_eq!(original.with_citations(false), expected);
}

#[test]
fn with_citations_true_keeps_the_primary_text_verbatim() {
    let text = "// xpile-contract: C-PY-INT-ARITH\nfn f() {}\n";
    let original = artifact(text);
    assert_eq!(original.clone().with_citations(true), original);
    assert_eq!(original.with_citations(true).primary, text);
}

#[test]
fn with_citations_false_trims_an_inline_citation_from_its_line() {
    let original = artifact("let x = 1; // xpile-contract: C-PY-INT-ARITH\n");
    let expected = artifact("let x = 1;\n");
    assert_eq!(original.with_citations(false), expected);
}
