//! Pins how `strip_contract_citations` handles shell-style `#` citations,
//! indented citation lines, and a line that carries two different markers.

use xpile_backend::strip_contract_citations;

#[test]
fn hash_comment_citation_line_is_dropped_whole() {
    let src = "# xpile-contract: C-SHELL-SUBPROCESS\necho hello\n";
    assert_eq!(strip_contract_citations(src), "echo hello\n");
}

#[test]
fn indented_citation_line_is_dropped_whole() {
    let src = "fn f() {\n    // xpile-contract: C-PY-INT-ARITH\n    1\n}\n";
    assert_eq!(strip_contract_citations(src), "fn f() {\n    1\n}\n");
}

#[test]
fn inline_hash_citation_trims_the_code_before_it() {
    let src = "echo hi   # xpile-contract: C-SHELL-SUBPROCESS\n";
    assert_eq!(strip_contract_citations(src), "echo hi\n");
}

#[test]
fn line_with_two_markers_is_cut_at_the_earlier_one() {
    let src = "x = 1 # xpile-contract: A ;; xpile-contract: B\n";
    assert_eq!(strip_contract_citations(src), "x = 1\n");
}
