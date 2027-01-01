use latex_contract_frontend::proof_lane::{
    allowed_environments, check_obligation_vacuity, check_round_trip_whitespace_insensitive,
    classify_statement, compute_coverage_report, extract_preamble_environments,
    validate_environment, ObligationProvenance, ProofLaneError, ProofLaneObligation, SemanticClass,
};

fn dummy_provenance() -> ObligationProvenance {
    ObligationProvenance {
        arxiv_id: "2601.00042".into(),
        version: "v1".into(),
        tex_file: "main.tex".into(),
        line_start: 10,
        line_end: 18,
        equation_label: Some("thm:main".into()),
    }
}

#[test]
fn preamble_newtheorem_extends_whitelist_and_rejects_undefined() {
    let doc = r#"
\documentclass{article}
\newtheorem{assumption}{Assumption}
\newtheorem*{invariant}{Invariant}
\newenvironment{lawbox}{}{}
\begin{document}
\begin{assumption} $x \ge 0$ \end{assumption}
\end{document}
"#;
    let custom = extract_preamble_environments(doc);
    assert!(custom.contains("assumption"));
    assert!(custom.contains("invariant"));
    assert!(custom.contains("lawbox"));

    let allowed = allowed_environments(doc);
    assert!(validate_environment("theorem", &allowed).is_ok());
    assert!(validate_environment("assumption", &allowed).is_ok());
    assert!(validate_environment("invariant", &allowed).is_ok());
    assert!(matches!(
        validate_environment("mysteryenv", &allowed),
        Err(ProofLaneError::UnsupportedEnvironment(ref e)) if e == "mysteryenv"
    ));
}

#[test]
fn three_class_classifier_distinguishes_exact_opaque_and_reject() {
    let (exact_cls, exact_err) =
        classify_statement(r"\forall x \in \mathbb{R}, \sum_{i=1}^{n} x_i \ge 0");
    assert_eq!(exact_cls, SemanticClass::Exact);
    assert!(exact_err.is_none());

    let (opaque_cls, opaque_err) =
        classify_statement(r"\text{error} = \mathcal{O}(\epsilon) \text{ w.h.p.}");
    assert_eq!(opaque_cls, SemanticClass::Opaque);
    assert!(opaque_err.is_none());
    assert_eq!(opaque_cls.as_str(), "uninterpreted");

    let (rej_cls, rej_err) = classify_statement(r"\customUnknownMacro{x} = 1");
    assert_eq!(rej_cls, SemanticClass::Reject);
    assert!(matches!(
        rej_err,
        Some(ProofLaneError::UnsupportedMacro(ref m)) if m == "\\customUnknownMacro"
    ));
}

#[test]
fn planted_vacuous_fixtures_are_rejected_fail_closed() {
    // 1. Conclusion syntactically identical to an assumption -> MUST FAIL
    let err_id =
        check_obligation_vacuity(&["x >= 0".into()], "x   >=   0", &["x".into()]).unwrap_err();
    assert!(matches!(err_id, ProofLaneError::VacuousObligation(_)));

    // 2. Trivial True/False conclusion -> MUST FAIL
    let err_true = check_obligation_vacuity(&["x >= 0".into()], "True", &["x".into()]).unwrap_err();
    assert!(matches!(err_true, ProofLaneError::VacuousObligation(_)));

    // 3. Zero referenced AST identifiers -> MUST FAIL
    let err_no_id = check_obligation_vacuity(&["x >= 0".into()], "y >= 0", &[]).unwrap_err();
    assert!(matches!(err_no_id, ProofLaneError::VacuousObligation(_)));

    // 4. Non-vacuous obligation with AST identifier -> PASS
    assert!(check_obligation_vacuity(&["x >= 0".into()], "x + 1 >= 1", &["x".into()]).is_ok());
}

#[test]
fn round_trip_diff_allows_whitespace_and_rejects_drift() {
    assert!(check_round_trip_whitespace_insensitive(
        r"\sum_{i=1}^n   x_i  \ge 0",
        r"\sum_{i=1}^n x_i \ge 0"
    )
    .is_ok());

    let err =
        check_round_trip_whitespace_insensitive(r"\sum_{i=1}^n x_i \ge 0", r"\sum_{i=1}^n x_i > 0")
            .unwrap_err();
    assert!(matches!(err, ProofLaneError::RoundTripMismatch { .. }));
}

#[test]
fn coverage_kpi_computes_exact_opaque_reject_percentages() {
    let obs = vec![
        ProofLaneObligation {
            environment: "theorem".into(),
            assumptions: vec!["x >= 0".into()],
            conclusion: "x + 1 >= 1".into(),
            semantic_class: SemanticClass::Exact,
            promote_blocked: false,
            referenced_identifiers: vec!["x".into()],
            provenance: dummy_provenance(),
            rejection_reason: None,
        },
        ProofLaneObligation {
            environment: "lemma".into(),
            assumptions: vec!["n >= 1".into()],
            conclusion: "err = O(1/n)".into(),
            semantic_class: SemanticClass::Opaque,
            promote_blocked: true,
            referenced_identifiers: vec!["n".into()],
            provenance: dummy_provenance(),
            rejection_reason: None,
        },
        ProofLaneObligation {
            environment: "theorem".into(),
            assumptions: vec![],
            conclusion: r"\unknown{x}".into(),
            semantic_class: SemanticClass::Reject,
            promote_blocked: true,
            referenced_identifiers: vec!["x".into()],
            provenance: dummy_provenance(),
            rejection_reason: Some("E_UNSUPPORTED_MACRO".into()),
        },
        ProofLaneObligation {
            environment: "corollary".into(),
            assumptions: vec!["a > 0".into()],
            conclusion: "2*a > 0".into(),
            semantic_class: SemanticClass::Exact,
            promote_blocked: false,
            referenced_identifiers: vec!["a".into()],
            provenance: dummy_provenance(),
            rejection_reason: None,
        },
    ];
    let report = compute_coverage_report(&obs);
    assert_eq!(report.total, 4);
    assert_eq!(report.exact, 2);
    assert_eq!(report.opaque, 1);
    assert_eq!(report.rejected, 1);
    assert!((report.exact_pct - 50.0).abs() < 1e-6);
    assert!((report.opaque_pct - 25.0).abs() < 1e-6);
    assert!((report.reject_pct - 25.0).abs() < 1e-6);
}
