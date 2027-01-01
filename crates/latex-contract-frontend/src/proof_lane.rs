//! Three-class (`EXACT | OPAQUE | REJECT`) LaTeX Proof Lane frontend,
//! preamble `\newtheorem`/`\newenvironment` discovery, provenance/coverage KPI,
//! anti-vacuity lint, and whitespace-insensitive round-trip diffing.
//!
//! Pure Rust, zero external dependencies, zero `unsafe`.

use crate::THEOREM_CLASS_ENVIRONMENTS;
use std::collections::BTreeSet;
use std::fmt;

/// Three-class semantic classification for lowered LaTeX statements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticClass {
    /// Closed mathematical whitelist (finite sums/products, linear/affine algebra
    /// over Q/R, explicit quantifiers, standard relations).
    Exact,
    /// Informal math (`O(.)`, `w.h.p.`, implicit domains) lowered as uninterpreted
    /// variables/constants; promote-blocked pending human sign-off (zero custom axioms).
    Opaque,
    /// Unresolvable macro or undefined environment; fails closed.
    Reject,
}

impl SemanticClass {
    /// Canonical string tag serialized in contract provenance metadata.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Opaque => "uninterpreted",
            Self::Reject => "reject",
        }
    }
}

/// Typed failure codes for Proof Lane lowering, anti-vacuity, and round-trip checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProofLaneError {
    /// Environment used in `\begin{...}` is neither built-in nor declared in the preamble.
    UnsupportedEnvironment(String),
    /// Macro token is not in the supported whitelist or opaque set.
    UnsupportedMacro(String),
    /// Anti-vacuity lint rejected a trivial, tautological, or disconnected obligation.
    VacuousObligation(String),
    /// Re-rendered equation drifted from source equation beyond whitespace.
    RoundTripMismatch {
        /// Normalized source equation.
        source_norm: String,
        /// Normalized re-rendered equation.
        rendered_norm: String,
    },
}

impl fmt::Display for ProofLaneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedEnvironment(env) => {
                write!(f, "E_UNSUPPORTED_ENV: undefined environment '{env}'")
            }
            Self::UnsupportedMacro(mac) => {
                write!(f, "E_UNSUPPORTED_MACRO: unresolvable macro '{mac}'")
            }
            Self::VacuousObligation(reason) => {
                write!(f, "E_VACUOUS_OBLIGATION: {reason}")
            }
            Self::RoundTripMismatch {
                source_norm,
                rendered_norm,
            } => write!(
                f,
                "E_ROUNDTRIP_MISMATCH: source='{source_norm}' != rendered='{rendered_norm}'"
            ),
        }
    }
}

impl std::error::Error for ProofLaneError {}

/// Document-level provenance attached to every extracted Proof Lane obligation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObligationProvenance {
    /// arXiv paper identifier (e.g. `"2501.00001"`).
    pub arxiv_id: String,
    /// Paper revision tag (e.g. `"v1"`).
    pub version: String,
    /// Source `.tex` path relative to archive root.
    pub tex_file: String,
    /// 1-based start line in `tex_file`.
    pub line_start: usize,
    /// 1-based inclusive end line in `tex_file`.
    pub line_end: usize,
    /// Optional `\label{...}` or amsthm `[label]` anchor.
    pub equation_label: Option<String>,
}

/// One classified Proof Lane obligation with provenance and promotion gate state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofLaneObligation {
    /// Environment name (`theorem`, `lemma`, or preamble-declared `\newtheorem`).
    pub environment: String,
    /// Normalized assumption clauses.
    pub assumptions: Vec<String>,
    /// Normalized conclusion expression.
    pub conclusion: String,
    /// Three-class classification (`Exact`, `Opaque`, or `Reject`).
    pub semantic_class: SemanticClass,
    /// `true` for `Opaque` or `Reject` (cannot promote to `ProvableContractsCore`).
    pub promote_blocked: bool,
    /// Identifiers referenced from the document's equations AST.
    pub referenced_identifiers: Vec<String>,
    /// Source provenance.
    pub provenance: ObligationProvenance,
    /// Optional rejection diagnostic when `semantic_class == SemanticClass::Reject`.
    pub rejection_reason: Option<String>,
}

/// Per-corpus `EXACT / OPAQUE / REJECT` coverage KPI summary.
#[derive(Debug, Clone, PartialEq)]
pub struct CoverageReport {
    /// Total obligations inspected.
    pub total: usize,
    /// Count of `SemanticClass::Exact`.
    pub exact: usize,
    /// Count of `SemanticClass::Opaque`.
    pub opaque: usize,
    /// Count of `SemanticClass::Reject`.
    pub rejected: usize,
    /// Percentage of `Exact` obligations in `[0.0, 100.0]`.
    pub exact_pct: f64,
    /// Percentage of `Opaque` obligations in `[0.0, 100.0]`.
    pub opaque_pct: f64,
    /// Percentage of `Reject` obligations in `[0.0, 100.0]`.
    pub reject_pct: f64,
}

const EXACT_MACROS: &[&str] = &[
    "sum",
    "prod",
    "forall",
    "exists",
    "in",
    "notin",
    "subset",
    "subseteq",
    "le",
    "leq",
    "ge",
    "geq",
    "neq",
    "cdot",
    "times",
    "frac",
    "sqrt",
    "mathbb",
    "mathrm",
    "mathbf",
    "left",
    "right",
    "alpha",
    "beta",
    "gamma",
    "delta",
    "epsilon",
    "varepsilon",
    "lambda",
    "mu",
    "sigma",
    "tau",
    "theta",
    "pi",
    "infty",
    "log",
    "ln",
    "exp",
    "min",
    "max",
    "sup",
    "inf",
    "arg",
    "label",
    "textbf",
    "text",
    "quad",
    "qquad",
    "land",
    "lor",
    "neg",
    "implies",
    "iff",
    "to",
    "mapsto",
    "norm",
    "abs",
];

const OPAQUE_MARKERS: &[&str] = &[
    "\\mathcal{O}",
    "\\mathcal{o}",
    "\\tilde{O}",
    "\\widetilde{O}",
    "\\Omega(",
    "\\Theta(",
    "O(",
    "w.h.p.",
    "almost surely",
    "asymptotically",
    "\\approx",
    "\\sim",
    "\\propto",
    "\\dots",
    "\\cdots",
    "\\ldots",
];

/// Extract custom theorem-class environment names declared via `\newtheorem{name}`
/// (including `\newtheorem*{name}`) or `\newenvironment{name}` in a LaTeX preamble.
#[must_use]
pub fn extract_preamble_environments(source: &str) -> BTreeSet<String> {
    let preamble = match source.find("\\begin{document}") {
        Some(idx) => &source[..idx],
        None => source,
    };
    let mut envs = BTreeSet::new();
    for macro_prefix in ["\\newtheorem*{", "\\newtheorem{", "\\newenvironment{"] {
        let mut rest = preamble;
        while let Some(pos) = rest.find(macro_prefix) {
            let after = &rest[pos + macro_prefix.len()..];
            if let Some(end) = after.find('}') {
                let name = after[..end].trim();
                if is_valid_env_name(name) {
                    envs.insert(name.to_string());
                }
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
    }
    envs
}

fn is_valid_env_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'*')
}

/// Build the full allowed environment whitelist: built-in [`THEOREM_CLASS_ENVIRONMENTS`]
/// union preamble-declared `\newtheorem`/`\newenvironment` entries.
#[must_use]
pub fn allowed_environments(source: &str) -> BTreeSet<String> {
    let mut set: BTreeSet<String> = THEOREM_CLASS_ENVIRONMENTS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    set.extend(extract_preamble_environments(source));
    set
}

/// Validate that `env` is either a built-in theorem environment or declared in the preamble.
///
/// # Errors
///
/// Returns [`ProofLaneError::UnsupportedEnvironment`] if `env` is not whitelisted.
pub fn validate_environment(env: &str, allowed: &BTreeSet<String>) -> Result<(), ProofLaneError> {
    if allowed.contains(env) {
        Ok(())
    } else {
        Err(ProofLaneError::UnsupportedEnvironment(env.to_string()))
    }
}

/// Classify a LaTeX math statement into `EXACT`, `OPAQUE`, or `REJECT`.
///
/// Returns `(SemanticClass, Option<ProofLaneError>)`.
#[must_use]
pub fn classify_statement(statement: &str) -> (SemanticClass, Option<ProofLaneError>) {
    if let Some(bad_macro) = find_unsupported_macro(statement) {
        return (
            SemanticClass::Reject,
            Some(ProofLaneError::UnsupportedMacro(bad_macro)),
        );
    }
    if OPAQUE_MARKERS.iter().any(|m| statement.contains(m)) {
        return (SemanticClass::Opaque, None);
    }
    (SemanticClass::Exact, None)
}

fn find_unsupported_macro(statement: &str) -> Option<String> {
    let bytes = statement.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_alphabetic() {
                end += 1;
            }
            if end > start {
                let name = &statement[start..end];
                if !is_allowed_macro(name) {
                    return Some(format!("\\{name}"));
                }
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

fn is_allowed_macro(name: &str) -> bool {
    EXACT_MACROS.contains(&name)
        || matches!(
            name,
            "mathcal"
                | "tilde"
                | "widetilde"
                | "Omega"
                | "Theta"
                | "approx"
                | "sim"
                | "propto"
                | "dots"
                | "cdots"
                | "ldots"
                | "begin"
                | "end"
        )
}

/// Normalize whitespace (collapsing all ASCII whitespace runs to a single space).
#[must_use]
pub fn normalize_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Bidirectional round-trip gate: compare source equation vs re-rendered equation
/// modulo whitespace; any semantic or token drift fails closed.
///
/// # Errors
///
/// Returns [`ProofLaneError::RoundTripMismatch`] on any difference beyond whitespace.
pub fn check_round_trip_whitespace_insensitive(
    source_eq: &str,
    rendered_eq: &str,
) -> Result<(), ProofLaneError> {
    let source_norm = normalize_whitespace(source_eq);
    let rendered_norm = normalize_whitespace(rendered_eq);
    if source_norm.is_empty() || source_norm != rendered_norm {
        return Err(ProofLaneError::RoundTripMismatch {
            source_norm,
            rendered_norm,
        });
    }
    Ok(())
}

/// Anti-vacuity lint for a Proof Lane obligation.
///
/// Rejects:
/// - empty or `True`/`False`-only conclusions
/// - conclusions syntactically identical to any assumption
/// - obligations referencing zero identifiers from the document's equations AST
///
/// # Errors
///
/// Returns [`ProofLaneError::VacuousObligation`] when any vacuity condition triggers.
pub fn check_obligation_vacuity(
    assumptions: &[String],
    conclusion: &str,
    referenced_identifiers: &[String],
) -> Result<(), ProofLaneError> {
    let conc_norm = normalize_whitespace(conclusion);
    if conc_norm.is_empty() {
        return Err(ProofLaneError::VacuousObligation(
            "conclusion is empty".into(),
        ));
    }
    let lower = conc_norm.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "true" | "false" | "\\top" | "\\bot" | "0 = 0" | "1 = 1"
    ) {
        return Err(ProofLaneError::VacuousObligation(format!(
            "trivial constant conclusion '{conc_norm}'"
        )));
    }
    for asm in assumptions {
        if normalize_whitespace(asm) == conc_norm {
            return Err(ProofLaneError::VacuousObligation(format!(
                "conclusion '{conc_norm}' is syntactically identical to an assumption"
            )));
        }
    }
    if referenced_identifiers.is_empty() {
        return Err(ProofLaneError::VacuousObligation(
            "obligation references zero identifiers from the equations AST".into(),
        ));
    }
    Ok(())
}

/// Compute per-corpus `EXACT / OPAQUE / REJECT` coverage percentages.
#[must_use]
pub fn compute_coverage_report(obligations: &[ProofLaneObligation]) -> CoverageReport {
    let total = obligations.len();
    let mut exact = 0usize;
    let mut opaque = 0usize;
    let mut rejected = 0usize;
    for ob in obligations {
        match ob.semantic_class {
            SemanticClass::Exact => exact += 1,
            SemanticClass::Opaque => opaque += 1,
            SemanticClass::Reject => rejected += 1,
        }
    }
    let denom = total.max(1) as f64;
    let pct = |n: usize| {
        if total == 0 {
            0.0
        } else {
            (n as f64) * 100.0 / denom
        }
    };
    CoverageReport {
        total,
        exact,
        opaque,
        rejected,
        exact_pct: pct(exact),
        opaque_pct: pct(opaque),
        reject_pct: pct(rejected),
    }
}
