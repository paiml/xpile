use super::{architectural, lean_bound, render, same_faults};

fn pair(rule: &str, subject: &str) -> (String, String) {
    (rule.to_owned(), subject.to_owned())
}

#[test]
fn the_exact_planted_list_passes_in_any_order() {
    let want = vec![pair("parse", "a.py"), pair("ledger_rows", "C-NOROW")];
    let got = vec![pair("ledger_rows", "C-NOROW"), pair("parse", "a.py")];
    assert!(same_faults(&got, &want));
}

#[test]
fn a_duplicated_violation_is_an_extra_fault() {
    // Two `proof_bindings` violations for one subject (declared twice, no binding) must fail.
    let want = vec![pair("proof_bindings", "C-PY-INT-ARITH")];
    let got = vec![
        pair("proof_bindings", "C-PY-INT-ARITH"),
        pair("proof_bindings", "C-PY-INT-ARITH"),
    ];
    assert!(!same_faults(&got, &want), "a repeated violation must fail");
}

#[test]
fn a_block_scalar_body_never_declares_architectural() {
    // `xpile: |` opens a block scalar, so its indented `layer: architectural` line is text.
    // Without the scalar skip in `architectural`, that line would sit under the top-level
    // `xpile` key and declare the contract architectural.
    assert!(!architectural("xpile: |\n  layer: architectural\n"));
}

#[test]
fn a_mapping_layer_declaration_under_xpile_is_architectural() {
    // Positive control: the same line as a real mapping key is a declaration.
    assert!(architectural("xpile:\n  layer: architectural\n"));
}

#[test]
fn a_named_lean_theorem_is_a_binding() {
    assert!(lean_bound("xpile:\n  lean_theorem: Xpile.Int.add_comm\n"));
    assert!(lean_bound("  lean_theorem: 'Xpile.Int.add_comm'\n"));
}

#[test]
fn an_empty_or_blank_lean_theorem_is_not_a_binding() {
    // A bare key, a whitespace-only value and a quote-only value name no theorem.
    assert!(!lean_bound("xpile:\n  lean_theorem:\n"));
    assert!(!lean_bound("  lean_theorem:    \n"));
    assert!(!lean_bound("  lean_theorem: \"\"\n"));
}

#[test]
fn a_single_quoted_empty_lean_theorem_is_not_a_binding() {
    // Separate from the double-quote case: each quote kind must be trimmed on its own.
    assert!(!lean_bound("  lean_theorem: ''\n"));
}

#[test]
fn a_missing_planted_fault_fails() {
    let want = vec![pair("parse", "a.py"), pair("ledger_rows", "C-NOROW")];
    let got = vec![pair("parse", "a.py")];
    assert!(!same_faults(&got, &want));
}

#[test]
fn human_pass_line_names_target_files_and_zero_violations() {
    let out = render((0, 2, &[], &[]), ("rust", "dir"), false);
    assert_eq!(
        out,
        "xpile program comply: pass [target=rust, files=2, violations=0]\n"
    );
}

#[test]
fn human_fail_lists_each_violation_as_rule_subject_then_message() {
    let vios = vec![("parse", "a.py".to_owned(), "boom".to_owned())];
    let out = render((1, 2, &[], &vios), ("rust", "dir"), false);
    assert_eq!(
        out,
        "xpile program comply: fail [target=rust, files=2, violations=1]\n  - [parse] a.py: boom\n"
    );
}

#[test]
fn exit_codes_two_and_three_render_as_no_verdict_and_error() {
    let no = render((2, 0, &[], &[]), ("rust", ""), false);
    let err = render((3, 0, &[], &[]), ("rust", ""), false);
    assert!(no.starts_with("xpile program comply: no_verdict ["), "{no}");
    assert!(err.starts_with("xpile program comply: error ["), "{err}");
}

#[test]
fn json_record_lists_every_required_contract_comma_joined() {
    let req = vec!["C-A".to_owned(), "C-B".to_owned()];
    let out = render((0, 1, &req, &[]), ("rust", "dir"), true);
    assert!(
        out.contains("\"required_contracts\":[\"C-A\",\"C-B\"]"),
        "{out}"
    );
}

#[test]
fn json_record_escapes_subject_and_message() {
    let vios = vec![("parse", "a\"b.py".to_owned(), "x\ny".to_owned())];
    let out = render((1, 2, &[], &vios), ("rust", "dir"), true);
    let want = format!(
        concat!(
            "{{\"schema\":\"paiml-comply/v1\",\"tool\":\"xpile\",\"version\":\"{ver}\",",
            "\"target\":\"rust\",\"path\":\"dir\",\"verdict\":\"fail\",\"exit_code\":1,",
            "\"files_checked\":2,\"required_contracts\":[],",
            "\"violations\":[{{\"rule\":\"parse\",\"subject\":\"a\\\"b.py\",\"message\":\"x\\ny\"}}]}}\n"
        ),
        ver = env!("CARGO_PKG_VERSION")
    );
    assert_eq!(out, want);
}
