use super::same_faults;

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
fn a_missing_planted_fault_fails() {
    let want = vec![pair("parse", "a.py"), pair("ledger_rows", "C-NOROW")];
    let got = vec![pair("parse", "a.py")];
    assert!(!same_faults(&got, &want));
}
