use super::{architectural, check_one, lean_bound, render, same_faults, subject_in, ErrRes, State};
use std::collections::BTreeSet;
use std::path::Path;
use xpile_backend::{
    Artifact, Backend, BackendConfig, BackendError, Profile::RustOut, QuorumStatus, Target,
};
use xpile_contracts::ContractId;
use xpile_frontend::{Frontend, FrontendError};
use xpile_meta_hir::{Module, SourceLang};

/// A frontend that claims `.xyz` and fails every read with an I/O error.
struct UnreadableFrontend;

impl Frontend for UnreadableFrontend {
    fn name(&self) -> &'static str {
        "unreadable"
    }
    fn extensions(&self) -> &[&'static str] {
        &["xyz"]
    }
    fn refused_claims(&self) -> &[&'static str] {
        &[]
    }
    fn parse_and_lower(&self, _path: &Path, _source: &str) -> Result<Module, FrontendError> {
        Err(FrontendError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "gone",
        )))
    }
}

/// Run `check_one` on an unreadable input with the default backend; nothing touches the disk.
fn check_unreadable(st: &mut State) -> Result<(), ErrRes> {
    let session = xpile_core::default_session();
    let be = session.backends[0].as_ref();
    let cfg = BackendConfig {
        target: Target::Rust,
        profile: RustOut,
        hardware: None,
        emit_contracts: true,
    };
    check_one(
        (&UnreadableFrontend, be, &cfg),
        Path::new("a.xyz"),
        "x = 1\n",
        st,
    )
}

/// A frontend that claims `.xyz` and parses every input to an empty module.
struct EmptyFrontend;

impl Frontend for EmptyFrontend {
    fn name(&self) -> &'static str {
        "empty"
    }
    fn extensions(&self) -> &[&'static str] {
        &["xyz"]
    }
    fn refused_claims(&self) -> &[&'static str] {
        &[]
    }
    fn parse_and_lower(&self, path: &Path, _source: &str) -> Result<Module, FrontendError> {
        Ok(Module {
            name: path.display().to_string(),
            source_lang: SourceLang::Python,
            items: Vec::new(),
            ffi_boundaries: Vec::new(),
        })
    }
}

/// A backend that refuses every module it is given.
struct RefusingBackend;

impl Backend for RefusingBackend {
    fn name(&self) -> &'static str {
        "refusing"
    }
    fn targets(&self) -> &[Target] {
        &[Target::Rust]
    }
    fn lower(&self, _module: &Module, _config: &BackendConfig) -> Result<Artifact, BackendError> {
        Err(BackendError::Lower("backend refused".to_owned()))
    }
}

/// Run `check_one` on a parsed input whose backend refuses to lower it; nothing touches the disk.
fn check_backend_refusal(st: &mut State) -> Result<(), ErrRes> {
    let cfg = BackendConfig {
        target: Target::Rust,
        profile: RustOut,
        hardware: None,
        emit_contracts: true,
    };
    check_one(
        (&EmptyFrontend, &RefusingBackend, &cfg),
        Path::new("a.xyz"),
        "x = 1\n",
        st,
    )
}

#[test]
fn a_backend_refusal_is_a_supported_constructs_violation_with_its_message() {
    // `be.lower` refusing is one `supported_constructs` violation that carries the
    // backend's own error text, not an empty message.
    let mut st: State = (BTreeSet::new(), Vec::new());
    let _ = check_backend_refusal(&mut st);
    assert_eq!(
        st.1,
        vec![(
            "supported_constructs",
            "a.xyz".to_owned(),
            "lowering error: backend refused".to_owned()
        )]
    );
}

#[test]
fn a_backend_refusal_is_a_violation_not_an_io_error() {
    // The refusal is a verdict on the input: check_one keeps its Ok path. It must not
    // return the exit-3 error reserved for unreadable input.
    let mut st: State = (BTreeSet::new(), Vec::new());
    assert_eq!(check_backend_refusal(&mut st), Ok(()));
}

/// A frontend that claims `.xyz` and rejects every input as unparseable.
struct ParseErrorFrontend;

impl Frontend for ParseErrorFrontend {
    fn name(&self) -> &'static str {
        "parse_error"
    }
    fn extensions(&self) -> &[&'static str] {
        &["xyz"]
    }
    fn refused_claims(&self) -> &[&'static str] {
        &[]
    }
    fn parse_and_lower(&self, _path: &Path, _source: &str) -> Result<Module, FrontendError> {
        Err(FrontendError::Parse("unexpected token".to_owned()))
    }
}

/// Run `check_one` on an unparseable input with the default backend; nothing touches the disk.
fn check_parse_error(st: &mut State) -> Result<(), ErrRes> {
    let session = xpile_core::default_session();
    let be = session.backends[0].as_ref();
    let cfg = BackendConfig {
        target: Target::Rust,
        profile: RustOut,
        hardware: None,
        emit_contracts: true,
    };
    check_one(
        (&ParseErrorFrontend, be, &cfg),
        Path::new("a.xyz"),
        "x = 1\n",
        st,
    )
}

#[test]
fn a_parse_error_is_a_parse_violation_with_its_message() {
    // A parse failure is one `parse` violation that carries the parser's own message,
    // and the check keeps its Ok path.
    let mut st: State = (BTreeSet::new(), Vec::new());
    assert_eq!(check_parse_error(&mut st), Ok(()));
    assert_eq!(
        st.1,
        vec![("parse", "a.xyz".to_owned(), "unexpected token".to_owned())]
    );
}

#[test]
fn a_parse_error_is_a_violation_not_an_io_error() {
    // Unparseable input is a verdict on the input, not the exit-3 error for unreadable input.
    let mut st: State = (BTreeSet::new(), Vec::new());
    assert_eq!(check_parse_error(&mut st), Ok(()));
}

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

#[test]
fn an_unreadable_input_is_exit_three_with_io_error() {
    // An I/O failure is an error (exit 3), never a violation or a silent pass.
    let mut st: State = (BTreeSet::new(), Vec::new());
    assert_eq!(check_unreadable(&mut st), Err((3, "io error".to_owned())));
}

#[test]
fn an_unreadable_input_records_no_contract_and_no_violation() {
    // Exit 3 must not leave partial state: no contract citation, no violation row.
    let mut st: State = (BTreeSet::new(), Vec::new());
    let _ = check_unreadable(&mut st);
    assert!(st.0.is_empty(), "contracts: {:?}", st.0);
    assert!(st.1.is_empty(), "violations: {:?}", st.1);
}

/// A frontend that claims `.xyz` and refuses every input: `Lower` or `Unimplemented`.
struct RefusingFrontend {
    unimplemented: bool,
}

impl Frontend for RefusingFrontend {
    fn name(&self) -> &'static str {
        "refusing"
    }
    fn extensions(&self) -> &[&'static str] {
        &["xyz"]
    }
    fn refused_claims(&self) -> &[&'static str] {
        &[]
    }
    fn parse_and_lower(&self, _path: &Path, _source: &str) -> Result<Module, FrontendError> {
        let m = "nope".to_owned();
        Err(if self.unimplemented {
            FrontendError::Unimplemented(m)
        } else {
            FrontendError::Lower(m)
        })
    }
}

/// Run `check_one` on a refused input with the default backend; nothing touches the disk.
fn check_refused(unimplemented: bool, st: &mut State) -> Result<(), ErrRes> {
    let session = xpile_core::default_session();
    let be = session.backends[0].as_ref();
    let cfg = BackendConfig {
        target: Target::Rust,
        profile: RustOut,
        hardware: None,
        emit_contracts: true,
    };
    check_one(
        (&RefusingFrontend { unimplemented }, be, &cfg),
        Path::new("a.xyz"),
        "x = 1\n",
        st,
    )
}

#[test]
fn a_lowering_refusal_is_a_supported_constructs_violation() {
    // `Lower` is a refusal of the input, not an I/O error: it is recorded as one
    // `supported_constructs` violation and the check keeps its Ok path.
    let mut st: State = (BTreeSet::new(), Vec::new());
    assert_eq!(check_refused(false, &mut st), Ok(()));
    assert_eq!(
        st.1,
        vec![(
            "supported_constructs",
            "a.xyz".to_owned(),
            "nope".to_owned()
        )]
    );
}

/// A backend that lowers every module to a fixed artifact: two `C-` citation lines, one
/// non-contract marker, and one structural citation.
struct CitingBackend;

impl Backend for CitingBackend {
    fn name(&self) -> &'static str {
        "citing"
    }
    fn targets(&self) -> &[Target] {
        &[Target::Rust]
    }
    fn lower(&self, _module: &Module, _config: &BackendConfig) -> Result<Artifact, BackendError> {
        Ok(Artifact {
            primary: "// xpile-contract: C-ONE, C-TWO\n/-- xpile-contract: C-THREE -/\n// xpile-contract: NOT-A-CONTRACT\n".to_owned(),
            sidecars: Vec::new(),
            citations: vec![ContractId("C-CITED".to_owned())],
            quorum_status: QuorumStatus::Single {
                emitter: "citing".to_owned(),
            },
        })
    }
}

/// Run `check_one` on a parsed input whose backend lowers it to a citing artifact; nothing touches the disk.
fn check_citing(st: &mut State) -> Result<(), ErrRes> {
    let cfg = BackendConfig {
        target: Target::Rust,
        profile: RustOut,
        hardware: None,
        emit_contracts: true,
    };
    check_one(
        (&EmptyFrontend, &CitingBackend, &cfg),
        Path::new("a.xyz"),
        "x = 1\n",
        st,
    )
}

#[test]
fn a_lowered_artifact_contributes_its_citations_and_contract_markers() {
    // A successful lowering keeps the Ok path, records no violation, and collects every
    // structural citation plus every `C-` id on a `xpile-contract:` line. A marker whose id
    // does not start with `C-` is not a contract and is not collected.
    let mut st: State = (BTreeSet::new(), Vec::new());
    assert_eq!(check_citing(&mut st), Ok(()));
    assert!(st.1.is_empty(), "violations: {:?}", st.1);
    let got: Vec<String> = st.0.into_iter().collect();
    assert_eq!(
        got,
        vec![
            "C-CITED".to_owned(),
            "C-ONE".to_owned(),
            "C-THREE".to_owned(),
            "C-TWO".to_owned(),
        ]
    );
}

#[test]
fn an_unimplemented_construct_is_a_supported_constructs_violation() {
    // `Unimplemented` takes the same refusal path as `Lower`, with the same rule name.
    let mut st: State = (BTreeSet::new(), Vec::new());
    assert_eq!(check_refused(true, &mut st), Ok(()));
    assert_eq!(
        st.1,
        vec![(
            "supported_constructs",
            "a.xyz".to_owned(),
            "nope".to_owned()
        )]
    );
}

#[test]
fn a_subject_under_the_directory_is_shown_relative_to_it() {
    // The directory and its separator are removed from a subject beneath it.
    assert_eq!(
        subject_in("proj/src/a.py", Path::new("proj")),
        "src/a.py".to_owned()
    );
}

#[test]
fn a_subject_outside_the_directory_is_kept_whole_even_with_a_shared_name_prefix() {
    // `projx/a.py` shares the text `proj` but is not beneath `proj/`, so it is kept as is.
    assert_eq!(
        subject_in("projx/a.py", Path::new("proj")),
        "projx/a.py".to_owned()
    );
    assert_eq!(
        subject_in("other/a.py", Path::new("proj")),
        "other/a.py".to_owned()
    );
}
