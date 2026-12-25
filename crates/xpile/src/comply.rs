//! Single-pass pre-act compliance check (`xpile program comply`, `UG-S2a`).
use crate::{
    dropped_by, escape_json, extract_metadata_id, load_contract_corpus, lowering_profile_for,
    parse_hardware, parse_target, profile_for, scan_roadmap_for_id,
};
use std::path::{Path, PathBuf};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    io::ErrorKind,
};
use xpile_backend::{Backend, BackendConfig, Target};
use xpile_core::TranspileSession;
use xpile_frontend::{Frontend, FrontendError};
use xpile_meta_hir::Item;
#[derive(clap::Args)]
pub(crate) struct Args {
    input: Option<PathBuf>,
    #[arg(long, default_value = "rust")]
    target: String,
    #[arg(long)]
    hardware: Option<String>,
    #[arg(long, default_value = "human", value_parser = ["human", "json"])]
    format: String,
    #[arg(long)]
    json: bool,
    /// Check a built-in good and planted-bad fixture for the listed rules only, not every rule, instead of a target (exit 3 if either is wrong).
    #[arg(long, conflicts_with = "input")]
    self_test: bool,
}
type Vio = (&'static str, String, String);
type Verdict = (usize, Vec<String>, Vec<Vio>);
type State = (BTreeSet<String>, Vec<Vio>);
type ErrRes = (i32, String);
type Srcs<'a> = Result<Vec<(&'a dyn Frontend, PathBuf, String)>, ErrRes>;
type Ctx<'a> = (&'a dyn Frontend, &'a dyn Backend, &'a BackendConfig);
/// Exit 3 for an entry or target that cannot be read; the message names its path.
fn read_err(p: &Path) -> ErrRes {
    (3, format!("failed to read source: {}", p.display()))
}
/// Execute `xpile program comply` and return exit code (0/1/2/3).
pub(crate) fn run(session: &TranspileSession, args: Args) -> i32 {
    if args.self_test {
        return self_test(session);
    }
    let json = args.json || args.format == "json";
    let p = args.input.as_deref();
    let label = p.map_or_else(String::new, |x| x.display().to_string());
    let res = p
        .ok_or((2, "missing target path".to_owned()))
        .and_then(|path| evaluate(session, path, &args.target, args.hardware.as_deref()));
    let (c, f, r, v) = match res {
        Ok((f, r, v)) => (i32::from(!v.is_empty()), f, r, v),
        Err((c, m)) => {
            let tag = if c == 2 { "no_verdict" } else { "error" };
            (c, 0, vec![], vec![(tag, label.clone(), m)])
        }
    };
    print!("{}", render((c, f, &r, &v), (&args.target, &label), json));
    c
}
/// Walk one directory with the selection of `collect_source_files` on main
/// (`crates/xpile/src/main.rs`): hidden entries and `target/` are skipped,
/// directory symlinks are followed, and a file is selected by its source
/// extension alone. Unlike main, nothing is skipped silently: an unreadable
/// directory, a real symlink loop (a directory reached again through one of
/// its own ancestors) or an unreadable source is an error (exit 3).
fn walk(
    d: &Path,
    ex: &[&str],
    stack: &mut Vec<PathBuf>,
    out: &mut Vec<PathBuf>,
) -> Result<(), ErrRes> {
    let canon = fs::canonicalize(d).map_err(|_| read_err(d))?;
    if stack.contains(&canon) {
        return Err(read_err(d));
    }
    stack.push(canon);
    for e in fs::read_dir(d).map_err(|_| read_err(d))? {
        let e = e.map_err(|_| read_err(d))?;
        if skipped(&e.file_name()) {
            continue;
        }
        visit(e.path(), ex, stack, out)?;
    }
    stack.pop();
    Ok(())
}
fn skipped(name: &std::ffi::OsStr) -> bool {
    matches!(name.to_str(), Some(x) if x.starts_with('.') || x == "target")
}
fn visit(
    q: PathBuf,
    ex: &[&str],
    stack: &mut Vec<PathBuf>,
    out: &mut Vec<PathBuf>,
) -> Result<(), ErrRes> {
    // `metadata` follows symlinks, as main's `is_dir()` does. Only "not found" (a dangling
    // link) leaves the entry absent; any other stat failure is an error, never a skip.
    let meta = match fs::metadata(&q) {
        Ok(m) => Some(m),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(_) => return Err(read_err(&q)),
    };
    if meta.as_ref().is_some_and(fs::Metadata::is_dir) {
        return walk(&q, ex, stack, out);
    }
    // Not a source extension: main never selects it, so it is neither read nor checked.
    if !q
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ex.contains(&e))
    {
        return Ok(());
    }
    // A source-named entry that is not a regular file (FIFO, socket, device, dangling
    // link) is refused here; it is never opened.
    if meta.is_some_and(|m| m.is_file()) {
        out.push(q);
        return Ok(());
    }
    Err(read_err(&q))
}
fn sources_for<'a>(s: &'a TranspileSession, p: &Path) -> Srcs<'a> {
    // A target that does not exist, or lies under a regular file or an unsearchable
    // directory, is a usage error (2), as on main's existence check.
    if fs::symlink_metadata(p).is_err() {
        return Err((2, "target path does not exist".to_owned()));
    }
    // An unreadable target is an error, never an empty selection.
    fs::metadata(p).map_err(|_| read_err(p))?;
    let ex: Vec<&str> = s
        .frontends
        .iter()
        .flat_map(|f| f.extensions().iter().copied())
        .collect();
    let mut out = Vec::new();
    visit(p.to_path_buf(), &ex, &mut Vec::new(), &mut out)?;
    // Main's root fallback (`sources_for` in comply.rs on main): a regular root file
    // with no source extension is checked when a frontend claims it.
    if out.is_empty()
        && fs::metadata(p).is_ok_and(|m| m.is_file())
        && s.frontends.iter().any(|f| f.matches_path(p))
    {
        out.push(p.to_path_buf());
    }
    out.sort();
    let mut f = Vec::new();
    for x in out {
        let Some(fe) = s.frontends.iter().find(|e| e.matches_path(&x)) else {
            return Err(read_err(&x));
        };
        let b = fs::read_to_string(&x).map_err(|_| read_err(&x))?;
        (!b.trim().is_empty()).then(|| f.push((fe.as_ref(), x, b)));
    }
    (!f.is_empty())
        .then_some(f)
        .ok_or((2, "empty target".to_owned()))
}
fn fail(st: &mut State, r: &'static str, sub: String, m: String) -> Result<(), ErrRes> {
    st.1.push((r, sub, m));
    Ok(())
}
fn check_one(ctx: Ctx<'_>, src: &Path, body: &str, st: &mut State) -> Result<(), ErrRes> {
    let (fe, be, cfg) = ctx;
    let sub = src.display().to_string();
    let m = match fe.parse_and_lower_profiled(src, body, lowering_profile_for(cfg.target)) {
        Err(FrontendError::Parse(m)) => return fail(st, "parse", sub, m),
        Err(FrontendError::Lower(m) | FrontendError::Unimplemented(m)) => {
            return fail(st, "supported_constructs", sub, m);
        }
        Err(FrontendError::Io(_)) => return Err((3, "io error".to_owned())),
        Ok(m) => m,
    };
    let mut add = |v: Vec<&'static str>| st.0.extend(v.into_iter().map(String::from));
    for i in &m.items {
        add(i.applicable_contracts());
        if let Item::Function(f) = i {
            add(f.applicable_contracts());
        } else if let Item::Struct { methods, .. } = i {
            methods.iter().for_each(|x| add(x.applicable_contracts()));
        }
    }
    if let Some(why) = dropped_by(cfg.profile, fe.name(), body) {
        return fail(st, "supported_constructs", sub, why);
    }
    let art = match be.lower(&m, cfg) {
        Ok(a) => a,
        Err(e) => return fail(st, "supported_constructs", sub, e.to_string()),
    };
    st.0.extend(art.citations.iter().map(ToString::to_string));
    for l in art.primary.lines() {
        if let Some((_, r)) = l.split_once("xpile-contract:") {
            let ids = r.trim().trim_end_matches("-/").split(',').map(str::trim);
            st.0.extend(ids.filter(|c| c.starts_with("C-")).map(String::from));
        }
    }
    Ok(())
}
/// The `contracts/` directory of `start`'s own project: the nearest ancestor (itself included)
/// holding one, no further than the repository root. Never the working directory.
fn find_contracts(start: &Path) -> Option<PathBuf> {
    let abs = fs::canonicalize(start).ok()?;
    for a in abs.ancestors() {
        let c = a.join("contracts");
        if c.is_dir() {
            return Some(c);
        }
        if a.join(".git").exists() {
            break;
        }
    }
    None
}

/// A contract that DECLARES `layer: architectural` has no roadmap row by design.
fn architectural(yaml: &str) -> bool {
    // (indent, key) of each mapping key enclosing the current line, outermost first.
    let mut keys: Vec<(usize, &str)> = Vec::new();
    // Indent of the key whose block scalar body is being skipped.
    let mut scalar: Option<usize> = None;
    for line in yaml.lines() {
        let body = line.trim_start();
        let indent = line.len() - body.len();
        if body.is_empty() || scalar.is_some_and(|s| indent > s) {
            continue;
        }
        scalar = None;
        if body.starts_with('#') {
            continue;
        }
        keys.retain(|&(i, _)| i < indent);
        let Some((key, value)) = body.split_once(':').map(|(k, v)| (k.trim(), v.trim())) else {
            continue;
        };
        if declares_architectural(key, value, &keys) {
            return true;
        }
        scalar = matches!(value, "|" | ">" | "|-" | ">-" | "|+" | ">+").then_some(indent);
        keys.push((indent, key));
    }
    false
}

/// True for the `layer: architectural` line itself, when its enclosing keys are exactly `xpile`
/// (top level) or `metadata` then `xpile`.
fn declares_architectural(key: &str, value: &str, keys: &[(usize, &str)]) -> bool {
    let scope_ok = matches!(keys, [(_, "xpile")] | [(_, "metadata"), (_, "xpile")]);
    key == "layer" && value == "architectural" && scope_ok
}

/// True when the contract declares a `lean_theorem:` with a value. An empty value, or one that is
/// only quotes, names no theorem and is not a binding.
fn lean_bound(yaml: &str) -> bool {
    yaml.lines()
        .filter_map(|l| l.trim_start().strip_prefix("lean_theorem:"))
        .any(|v| !v.trim().trim_matches(['"', '\'']).trim().is_empty())
}

/// The corpus rules of UG-S2. `proof_bindings`: every needed contract is in the corpus and
/// declares a `lean_theorem:` binding. `ledger_rows`: when the corpus is read from disk, its
/// roadmap ledger must exist (exit 2) and be readable (exit 3), and hold a row for every needed
/// contract. A target with a `contracts/` directory of its own is a project: every contract
/// there is needed, except those that declare `layer: architectural`.
fn check_contracts(path: &Path, req: &BTreeSet<String>, vios: &mut Vec<Vio>) -> Result<(), ErrRes> {
    let local = path.is_dir() && path.join("contracts").is_dir();
    let found = find_contracts(path);
    let corpus: Vec<(String, String)> = match &found {
        Some(cp) => {
            load_contract_corpus(cp)
                .map_err(|_| (3, "failed to load contracts".to_owned()))?
                .1
        }
        None => crate::embedded::EMBEDDED_CONTRACTS
            .iter()
            .map(|(n, c)| ((*n).to_string(), (*c).to_string()))
            .collect(),
    };
    if corpus.is_empty() {
        return Err((3, "empty contract corpus".to_owned()));
    }
    let cmap = corpus_by_id(corpus);
    let need = needed_ids(req, &cmap, local);
    for id in &need {
        binding_violations(id, cmap.get(id), vios);
    }
    match &found {
        Some(cp) => ledger_violations(cp, &need, vios),
        None => Ok(()),
    }
}

/// Every copy of an id is kept, so a duplicated id is checked as a whole, not by one copy.
fn corpus_by_id(corpus: Vec<(String, String)>) -> BTreeMap<String, Vec<String>> {
    let mut cmap: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (_, y) in corpus {
        if let Some(id) = extract_metadata_id(&y) {
            cmap.entry(id).or_default().push(y);
        }
    }
    cmap
}

/// The required ids, plus, in a project, every id with a copy that does not declare itself
/// architectural.
fn needed_ids(
    req: &BTreeSet<String>,
    cmap: &BTreeMap<String, Vec<String>>,
    local: bool,
) -> BTreeSet<String> {
    let mut need = req.clone();
    if local {
        need.extend(
            cmap.iter()
                .filter(|(_, ys)| ys.iter().any(|y| !architectural(y)))
                .map(|(id, _)| id.clone()),
        );
    }
    need
}

/// `proof_bindings` for one needed id: missing, declared more than once, or a copy with no
/// `lean_theorem` value.
fn binding_violations(id: &str, copies: Option<&Vec<String>>, vios: &mut Vec<Vio>) {
    let Some(ys) = copies else {
        vios.push(("proof_bindings", id.to_owned(), "missing contract".into()));
        return;
    };
    if ys.len() > 1 {
        let msg = format!("declared by {} contract files", ys.len());
        vios.push(("proof_bindings", id.to_owned(), msg));
    }
    if ys.iter().any(|y| !lean_bound(y)) {
        vios.push((
            "proof_bindings",
            id.to_owned(),
            "no lean_theorem binding".into(),
        ));
    }
}

/// `ledger_rows`: the roadmap beside the project's `contracts/` must exist (exit 2), be readable
/// (exit 3), and hold a row for every needed id.
fn ledger_violations(
    cp: &Path,
    need: &BTreeSet<String>,
    vios: &mut Vec<Vio>,
) -> Result<(), ErrRes> {
    let rp = cp
        .parent()
        .unwrap_or(Path::new("."))
        .join("docs/roadmaps/roadmap.yaml");
    // `try_exists` separates "not there" (exit 2) from "cannot tell" (EACCES, exit 3).
    match rp.try_exists() {
        Ok(true) => {}
        Ok(false) => return Err((2, format!("missing roadmap: {}", rp.display()))),
        Err(_) => return Err((3, format!("failed to read roadmap: {}", rp.display()))),
    }
    let rt = fs::read_to_string(&rp)
        .map_err(|_| (3, format!("failed to read roadmap: {}", rp.display())))?;
    for id in need {
        if scan_roadmap_for_id(&rt, id).is_empty() {
            vios.push(("ledger_rows", id.clone(), "missing attestation".into()));
        }
    }
    Ok(())
}

/// One verdict for `path`: `run` and `--self-test` both call this, so the self-test runs the real rules.
fn evaluate(
    session: &TranspileSession,
    path: &Path,
    target: &str,
    hardware: Option<&str>,
) -> Result<Verdict, ErrRes> {
    let t = parse_target(target).map_err(|_| (2, "unknown target".to_owned()))?;
    let hw = parse_hardware(hardware).map_err(|_| (2, "invalid hardware".to_owned()))?;
    match (t, &hw) {
        (Target::Ptx, None) => return Err((2, "--hardware required for ptx".to_owned())),
        (Target::Ptx, _) | (_, None) => {}
        (_, Some(_)) => return Err((2, "--hardware is for ptx only".to_owned())),
    }
    let sources = sources_for(session, path)?;
    let be = session.backends.iter().find(|b| b.targets().contains(&t));
    let be = be.ok_or((3, "missing backend".to_owned()))?.as_ref();
    let cfg = BackendConfig {
        target: t,
        profile: profile_for(target),
        hardware: hw,
        emit_contracts: true,
    };
    let mut st: State = (BTreeSet::new(), Vec::new());
    for (fe, src, body) in &sources {
        check_one((*fe, be, &cfg), src, body, &mut st)?;
    }
    check_contracts(path, &st.0, &mut st.1)?;
    st.1.sort();
    st.1.dedup();
    Ok((sources.len(), st.0.into_iter().collect(), st.1))
}

const SELF_INT: &str = "metadata:\n  id: C-PY-INT-ARITH\nequations:\n  add:\n    lean_theorem: \"X.add\"\n    lean_file: \"contracts/lean/P.lean\"\n";
const SELF_ADD: &str = "def add(a: int, b: int) -> int:\n    return a + b\n";
const SELF_BASE: [(&str, &str); 2] = [("contracts/c-int.yaml", SELF_INT), ("add.py", SELF_ADD)];
const SELF_LEDGER: &str = "roadmap:\n- id: PMAT-1\n  c: C-PY-INT-ARITH\n- id: PMAT-2\n  c: C-NOBIND\n- id: PMAT-3\n  c: C-XLATE-PY-CLASS-TO-STRUCT\n- id: PMAT-4\n  c: C-EMPTY\n- id: PMAT-5\n  c: C-EMPTY-SQ\n- id: PMAT-6\n  c: C-PREFIX\n";
const SELF_ARCH: &str = "metadata:\n  id: C-ARCH\n  xpile:\n    layer: architectural\n";
/// `layer: architectural` under a nested key declares nothing: the contract is needed, with no row.
const SELF_NESTED: &str = "metadata:\n  id: C-NESTED\nequations:\n  h:\n    layer: architectural\n    lean_theorem: \"X.h\"\n";
/// A quoted-empty `lean_theorem` names no theorem: a planted proof-binding fault.
const SELF_EMPTY_BIND: &str =
    "metadata:\n  id: C-EMPTY\nequations:\n  k:\n    lean_theorem: \"\"\n";
/// A `layer: architectural` under `metadata: scope:` and under a nested `equations: xpile:` both
/// declare nothing: C-NESTED2 is needed and has no row.
const SELF_NESTED2: &str = "metadata:\n  id: C-NESTED2\n  scope:\n    layer: architectural\nequations:\n  xpile:\n    layer: architectural\n    lean_theorem: \"X.h\"\n";
/// A single-quoted empty `lean_theorem` names no theorem either: a planted proof-binding fault.
const SELF_EMPTY_SQ: &str = "metadata:\n  id: C-EMPTY-SQ\nequations:\n  k:\n    lean_theorem: ''\n";
/// Keys under `metadata: xpile:` other than `layer: architectural` declare nothing: C-KEYS is needed
/// and has no row. Its `layer: draft` (wrong value) must not exempt it either.
const SELF_KEYS: &str = "metadata:\n  id: C-KEYS\n  xpile:\n    owner: team\n    layer: draft\nequations:\n  k:\n    lean_theorem: \"X.k\"\n";
/// A `lean_theorem:` that does not start its line (here, a comment) names no binding: C-PREFIX is
/// needed, has a row, and has a proof-binding fault.
const SELF_PREFIX: &str =
    "metadata:\n  id: C-PREFIX\nequations:\n  k:\n    # lean_theorem: \"X.k\"\n";
/// A `layer: architectural` line inside a block scalar (`xpile: |`) is text, not a key: C-SCALAR is
/// needed and has no ledger row.
const SELF_SCALAR: &str = "metadata:\n  id: C-SCALAR\n  xpile: |\n    layer: architectural\nequations:\n  k:\n    lean_theorem: \"X.k\"\n";
/// `architectural` under any key but `layer` declares nothing: C-KEYARCH is needed and has no row.
const SELF_KEY_ARCH: &str = "metadata:\n  id: C-KEYARCH\n  xpile:\n    owner: architectural\nequations:\n  k:\n    lean_theorem: \"X.k\"\n";
/// A blank line inside the `xpile:` block does not end its scope: C-BLANKARCH stays architectural,
/// is not needed, and has no ledger row to report.
const SELF_BLANKARCH: &str = "metadata:\n  id: C-BLANKARCH\n  xpile:\n\n    layer: architectural\nequations:\n  k:\n    lean_theorem: \"X.k\"\n";
/// Two copies of C-DUP, one `layer: architectural` and one not: the non-architectural copy makes
/// it needed (`any`), so the duplicate is a proof-binding fault and its ledger row is required.
const SELF_DUP_ARCH: &str = "metadata:\n  id: C-DUP\n  xpile:\n    layer: architectural\nequations:\n  k:\n    lean_theorem: \"X.k\"\n";
const SELF_DUP_PLAIN: &str =
    "metadata:\n  id: C-DUP\nequations:\n  k:\n    lean_theorem: \"X.k\"\n";
const SELF_DUP_LEDGER: &str =
    "roadmap:\n- id: PMAT-1\n  c: C-PY-INT-ARITH\n- id: PMAT-7\n  c: C-DUP\n";
/// A broken source under a hidden file, a hidden directory and `target/`: all are skipped, so none is read.
const SELF_SKIPPED: &str = "def broken(:\n    return 1\n";
/// A source that is only whitespace has no content: a target holding nothing else is empty (exit 2).
const SELF_BLANK: &str = "   \n\t\n";
/// An extensionless `Makefile` as the target itself: a frontend claims it, so it is checked (not "empty").
const SELF_MAKEFILE: &str = "all:\n\techo hi\n";
const SELF_FAULTS: [(&str, &str, &str, &str); 13] = [
    (
        "parse",
        "a_parse.py",
        "def broken(:\n    return 1\n",
        "a_parse.py",
    ),
    (
        "supported_constructs",
        "b_lower.py",
        "class F:\n    def __init__(self):\n        self.cb = lambda z: z + 1\n",
        "b_lower.py",
    ),
    (
        "proof_bindings",
        "contracts/c-nobind.yaml",
        "metadata:\n  id: C-NOBIND\nequations:\n  f:\n    lean_file: \"contracts/lean/P.lean\"\n",
        "C-NOBIND",
    ),
    (
        "ledger_rows",
        "contracts/c-norow.yaml",
        "metadata:\n  id: C-NOROW\nequations:\n  g:\n    lean_theorem: \"X.g\"\n",
        "C-NOROW",
    ),
    (
        "proof_bindings",
        "contracts/c-dup.yaml",
        SELF_INT,
        "C-PY-INT-ARITH",
    ),
    (
        "proof_bindings",
        "k_class.py",
        "class K:\n    x: int\n",
        "C-XLATE-PY-CLASS-TO-STRUCT",
    ),
    ("supported_constructs", "d_cmd.sh", "echo hi\n", "d_cmd.sh"),
    (
        "ledger_rows",
        "contracts/c-nested.yaml",
        SELF_NESTED,
        "C-NESTED",
    ),
    (
        "proof_bindings",
        "contracts/c-empty.yaml",
        SELF_EMPTY_BIND,
        "C-EMPTY",
    ),
    (
        "ledger_rows",
        "contracts/c-nested2.yaml",
        SELF_NESTED2,
        "C-NESTED2",
    ),
    (
        "proof_bindings",
        "contracts/c-empty-sq.yaml",
        SELF_EMPTY_SQ,
        "C-EMPTY-SQ",
    ),
    ("ledger_rows", "contracts/c-keys.yaml", SELF_KEYS, "C-KEYS"),
    (
        "proof_bindings",
        "contracts/c-prefix.yaml",
        SELF_PREFIX,
        "C-PREFIX",
    ),
];

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_fixture(dir: &Path, files: &[(&str, &str)]) -> Result<(), ErrRes> {
    for (rel, body) in files {
        let p = dir.join(rel);
        let made = p
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&p, body));
        made.map_err(|_| (3, "self-test fixture".to_owned()))?;
    }
    Ok(())
}

fn subject_in(subject: &str, dir: &Path) -> String {
    let prefix = format!("{}/", dir.display());
    subject.strip_prefix(&prefix).unwrap_or(subject).to_owned()
}

/// `--self-test`: the good fixture must be clean; the planted-bad one must report exactly its faults.
fn self_test(session: &TranspileSession) -> i32 {
    let root = std::env::temp_dir().join(format!("xpile-comply-self-test-{}", std::process::id()));
    if fs::create_dir(&root).is_err() {
        println!("xpile program comply --self-test: fail\n  - private directory: unavailable");
        return 3;
    }
    let _cleanup = Cleanup(root.clone());
    match self_test_checks(session, &root) {
        Ok((code, report)) => {
            print!("{report}");
            code
        }
        Err((_, m)) => {
            println!("xpile program comply --self-test: fail\n  - {m}");
            3
        }
    }
}

fn self_test_checks(session: &TranspileSession, root: &Path) -> Result<(i32, String), ErrRes> {
    let (good, bad, noroad) = (root.join("good"), root.join("bad"), root.join("noroad"));
    let (empty, nocorpus) = (root.join("empty"), root.join("nocorpus"));
    let blank = root.join("blank");
    let mut good_files = SELF_BASE.to_vec();
    good_files.push(("docs/roadmaps/roadmap.yaml", SELF_LEDGER));
    good_files.push(("contracts/c-arch.yaml", SELF_ARCH));
    good_files.push((".broken.py", SELF_SKIPPED));
    good_files.push((".skipped/broken.py", SELF_SKIPPED));
    good_files.push(("target/broken.py", SELF_SKIPPED));
    let mut bad_files = SELF_BASE.to_vec();
    bad_files.push(("docs/roadmaps/roadmap.yaml", SELF_LEDGER));
    bad_files.extend(SELF_FAULTS.iter().map(|f| (f.1, f.2)));
    write_fixture(&good, &good_files)?;
    write_fixture(&bad, &bad_files)?;
    write_fixture(&noroad, &SELF_BASE)?;
    // An empty directory is no source (exit 2); a project with an empty `contracts/` has no corpus (exit 3).
    fs::create_dir_all(&empty).map_err(|_| (3, "self-test fixture".to_owned()))?;
    write_fixture(&nocorpus, &[("add.py", SELF_ADD)])?;
    fs::create_dir_all(nocorpus.join("contracts"))
        .map_err(|_| (3, "self-test fixture".to_owned()))?;
    // A whitespace-only source is dropped, so a target holding only such sources is empty (exit 2).
    write_fixture(&blank, &[("add.py", SELF_BLANK)])?;
    // A root `Makefile` with no source extension is written beside the fixture directories.
    write_fixture(root, &[("Makefile", SELF_MAKEFILE)])?;
    // A roadmap path that is a directory exists but cannot be read as a file: an error (exit 3).
    let unroad = root.join("unroad");
    write_fixture(
        &unroad,
        &[("contracts/c-int.yaml", SELF_INT), ("add.py", SELF_ADD)],
    )?;
    fs::create_dir_all(unroad.join("docs/roadmaps/roadmap.yaml"))
        .map_err(|_| (3, "self-test fixture".to_owned()))?;

    let mut ok = matches!(evaluate(session, &good, "rust", None), Ok((_, _, v)) if v.is_empty());
    let mut rep = format!(
        "  - good fixture: {}\n",
        if ok { "no violation" } else { "FAILED" }
    );
    let got: Vec<(String, String)> = match evaluate(session, &bad, "rust", None) {
        Ok((_, _, v)) => v
            .into_iter()
            .map(|(r, s, _)| (r.to_owned(), subject_in(&s, &bad)))
            .collect(),
        Err(_) => Vec::new(),
    };
    let mut want = Vec::new();
    for (rule, file, _, subject) in SELF_FAULTS {
        want.push((rule.to_owned(), subject.to_owned()));
        let hit = got.contains(&(rule.to_owned(), subject.to_owned()));
        ok &= hit;
        _ = writeln!(
            rep,
            "  - planted {rule} ({file}): {}",
            if hit { "reported" } else { "missing" }
        );
    }
    let exact = same_faults(&got, &want);
    ok &= exact;
    _ = writeln!(
        rep,
        "  - no other violation: {}",
        if exact { "yes" } else { "NO" }
    );
    // `evaluate` returns its violations sorted (`st.1.sort()`): the planted-bad report is in order.
    let sorted = matches!(evaluate(session, &bad, "rust", None), Ok((_, _, v))
        if v.windows(2).all(|w| w[0] <= w[1]));
    ok &= sorted;
    _ = writeln!(rep, "  - violations are sorted: {sorted}");
    let road = matches!(evaluate(session, &noroad, "rust", None), Err((2, _)));
    ok &= road;
    _ = writeln!(rep, "  - missing roadmap exits 2: {road}");
    let no_src = matches!(evaluate(session, &empty, "rust", None), Err((2, _)));
    ok &= no_src;
    _ = writeln!(rep, "  - empty target exits 2: {no_src}");
    // A target path that does not exist is a usage error (2), not a read failure (3).
    let no_path = matches!(
        evaluate(session, &root.join("absent"), "rust", None),
        Err((2, _))
    );
    ok &= no_path;
    _ = writeln!(rep, "  - nonexistent target exits 2: {no_path}");
    // A dangling link as the target is stat-able but not readable: an error (exit 3), not an
    // empty target. Its name has no source extension, so a later read error cannot exit 3 instead.
    #[cfg(unix)]
    {
        let dangling = root.join("dangling");
        std::os::unix::fs::symlink(root.join("absent"), &dangling)
            .map_err(|_| (3, "self-test fixture".to_owned()))?;
        let unread_target = matches!(evaluate(session, &dangling, "rust", None), Err((3, _)));
        ok &= unread_target;
        _ = writeln!(rep, "  - dangling target exits 3: {unread_target}");
    }
    // A self-referencing entry with no source extension: its stat fails with a loop error, which
    // is not "not found", so it is refused (exit 3), never skipped as a missing link.
    #[cfg(unix)]
    {
        let looped = root.join("looped");
        fs::create_dir_all(&looped).map_err(|_| (3, "self-test fixture".to_owned()))?;
        std::os::unix::fs::symlink("loop", looped.join("loop"))
            .map_err(|_| (3, "self-test fixture".to_owned()))?;
        let stat_refused =
            matches!(evaluate(session, &looped, "rust", None), Err((3, m)) if m.ends_with("loop"));
        ok &= stat_refused;
        _ = writeln!(
            rep,
            "  - entry with a stat error is refused, not skipped: {stat_refused}"
        );
    }
    // A source-named entry that is not a regular file (a dangling link `dangle.py`) is refused
    // (exit 3) and never skipped: `visit` must not drop it as if it were not a source.
    #[cfg(unix)]
    {
        let dangling_src = root.join("dangling-src");
        fs::create_dir_all(&dangling_src).map_err(|_| (3, "self-test fixture".to_owned()))?;
        std::os::unix::fs::symlink("absent.py", dangling_src.join("dangle.py"))
            .map_err(|_| (3, "self-test fixture".to_owned()))?;
        let src_refused = matches!(evaluate(session, &dangling_src, "rust", None), Err((3, m)) if m.ends_with("dangle.py"));
        ok &= src_refused;
        _ = writeln!(
            rep,
            "  - dangling source entry is refused, not skipped: {src_refused}"
        );
    }
    // A directory that holds a symlink back to itself is refused where it is reached again (exit 3,
    // naming that entry), not walked deeper: without the check the walk keeps descending the loop.
    #[cfg(unix)]
    {
        let cycle = root.join("cycle");
        fs::create_dir_all(&cycle).map_err(|_| (3, "self-test fixture".to_owned()))?;
        std::os::unix::fs::symlink(".", cycle.join("self"))
            .map_err(|_| (3, "self-test fixture".to_owned()))?;
        let walk_loop = matches!(evaluate(session, &cycle, "rust", None), Err((3, m)) if m.ends_with("cycle/self"));
        ok &= walk_loop;
        _ = writeln!(
            rep,
            "  - directory symlink loop is refused on revisit: {walk_loop}"
        );
    }
    // A directory whose listing is refused is an error (exit 3), not an empty directory (exit 2).
    // A process that can read a mode-000 directory (root) cannot measure this, and says so.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = root.join("locked");
        fs::create_dir_all(&locked).map_err(|_| (3, "self-test fixture".to_owned()))?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))
            .map_err(|_| (3, "self-test fixture".to_owned()))?;
        let measurable = fs::read_dir(&locked).is_err();
        let refused = measurable && matches!(evaluate(session, &locked, "rust", None), Err((3, _)));
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))
            .map_err(|_| (3, "self-test fixture".to_owned()))?;
        ok &= !measurable || refused;
        let state = if measurable {
            refused.to_string()
        } else {
            "not measured (readable by this user)".to_owned()
        };
        _ = writeln!(rep, "  - unreadable directory exits 3: {state}");
    }
    let no_corpus = matches!(evaluate(session, &nocorpus, "rust", None), Err((3, _)));
    ok &= no_corpus;
    _ = writeln!(rep, "  - empty contract corpus exits 3: {no_corpus}");
    let unread = matches!(evaluate(session, &unroad, "rust", None), Err((3, _)));
    ok &= unread;
    _ = writeln!(rep, "  - unreadable roadmap exits 3: {unread}");
    // A roadmap beside a directory with no search permission cannot be stat-ed: that is an error
    // (exit 3), not a missing roadmap (exit 2) and not a skipped ledger. Not measurable as root.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let roadlock = root.join("roadlock");
        let roadmaps = roadlock.join("docs/roadmaps");
        write_fixture(
            &roadlock,
            &[
                ("contracts/c-int.yaml", SELF_INT),
                ("add.py", SELF_ADD),
                ("docs/roadmaps/roadmap.yaml", SELF_LEDGER),
            ],
        )?;
        fs::set_permissions(&roadmaps, fs::Permissions::from_mode(0o000))
            .map_err(|_| (3, "self-test fixture".to_owned()))?;
        let measurable = roadmaps.join("roadmap.yaml").try_exists().is_err();
        let refused = measurable
            && matches!(evaluate(session, &roadlock.join("add.py"), "rust", None), Err((3, m)) if m.starts_with("failed to read roadmap"));
        // Restored before anything can return early, so the fixture stays removable.
        let restored = fs::set_permissions(&roadmaps, fs::Permissions::from_mode(0o755)).is_ok();
        ok &= restored && (!measurable || refused);
        let state = if measurable {
            refused.to_string()
        } else {
            "not measured (readable by this user)".to_owned()
        };
        _ = writeln!(
            rep,
            "  - roadmap beside an unsearchable directory exits 3: {state}"
        );
    }
    let no_blank = matches!(evaluate(session, &blank, "rust", None), Err((2, _)));
    ok &= no_blank;
    _ = writeln!(rep, "  - whitespace-only target exits 2: {no_blank}");
    // A regular root file with no source extension that a frontend claims is checked, not "empty".
    let root_file = evaluate(session, &root.join("Makefile"), "rust", None).is_ok();
    ok &= root_file;
    _ = writeln!(
        rep,
        "  - root file with no source extension is checked: {root_file}"
    );
    // A directory named like that root file is not a single-file target: it holds no source, so it
    // is an empty target (exit 2), never read as a file (exit 3).
    let dir_named = root.join("dirmake").join("Makefile");
    fs::create_dir_all(&dir_named).map_err(|_| (3, "self-test fixture".to_owned()))?;
    let dir_empty = matches!(evaluate(session, &dir_named, "rust", None), Err((2, _)));
    ok &= dir_empty;
    _ = writeln!(
        rep,
        "  - directory named like a root file is an empty target: {dir_empty}"
    );
    // A project's own `.git` ends the contracts search: the `contracts/` above it is not its corpus.
    // Without that stop, the outer empty corpus is found and the project fails with exit 3.
    let outer = root.join("outer");
    write_fixture(
        &outer.join("proj"),
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("add.py", SELF_ADD),
        ],
    )?;
    fs::create_dir_all(outer.join("contracts")).map_err(|_| (3, "self-test fixture".to_owned()))?;
    let git_stop = evaluate(session, &outer.join("proj"), "rust", None).is_ok();
    ok &= git_stop;
    _ = writeln!(rep, "  - contracts search stops at .git: {git_stop}");
    // A blank line inside the `xpile:` scope keeps the contract architectural: no ledger row is
    // needed. Without the blank-line guard the scope is cleared there and the contract is needed.
    let blank_arch_dir = root.join("blankarch");
    let mut blank_arch_files = SELF_BASE.to_vec();
    blank_arch_files.push(("contracts/c-blankarch.yaml", SELF_BLANKARCH));
    blank_arch_files.push(("docs/roadmaps/roadmap.yaml", SELF_LEDGER));
    write_fixture(&blank_arch_dir, &blank_arch_files)?;
    let blank_arch =
        matches!(evaluate(session, &blank_arch_dir, "rust", None), Ok((_, _, v)) if v.is_empty());
    ok &= blank_arch;
    _ = writeln!(
        rep,
        "  - blank line inside the xpile scope keeps it architectural: {blank_arch}"
    );
    // A duplicate id with one architectural copy is still needed: its only fault is the duplicate.
    let dup = root.join("dup");
    let mut dup_files = SELF_BASE.to_vec();
    dup_files.push(("contracts/c-dup-arch.yaml", SELF_DUP_ARCH));
    dup_files.push(("contracts/c-dup-plain.yaml", SELF_DUP_PLAIN));
    dup_files.push(("docs/roadmaps/roadmap.yaml", SELF_DUP_LEDGER));
    write_fixture(&dup, &dup_files)?;
    let dup_fault = matches!(evaluate(session, &dup, "rust", None), Ok((_, _, v))
        if matches!(v.as_slice(), [(r, s, m)]
            if *r == "proof_bindings" && s.as_str() == "C-DUP" && m.as_str() == "declared by 2 contract files"));
    ok &= dup_fault;
    _ = writeln!(
        rep,
        "  - duplicate id with an architectural copy is needed: {dup_fault}"
    );
    // A `layer: architectural` line inside a block scalar is text: C-SCALAR is needed, has no row,
    // and its one fault is `ledger_rows`. Without the block-scalar skip it would be exempt.
    let scalar = root.join("scalar");
    let mut scalar_files = SELF_BASE.to_vec();
    scalar_files.push(("docs/roadmaps/roadmap.yaml", SELF_LEDGER));
    scalar_files.push(("contracts/c-scalar.yaml", SELF_SCALAR));
    write_fixture(&scalar, &scalar_files)?;
    let block_scalar = matches!(evaluate(session, &scalar, "rust", None), Ok((_, _, v))
        if matches!(v.as_slice(), [(r, s, _)] if *r == "ledger_rows" && s.as_str() == "C-SCALAR"));
    ok &= block_scalar;
    _ = writeln!(
        rep,
        "  - block-scalar text is not an architectural key: {block_scalar}"
    );
    // Only the `layer` key declares a contract architectural: the value under another key does not.
    let keyarch = root.join("keyarch");
    let mut keyarch_files = SELF_BASE.to_vec();
    keyarch_files.push(("docs/roadmaps/roadmap.yaml", SELF_LEDGER));
    keyarch_files.push(("contracts/c-keyarch.yaml", SELF_KEY_ARCH));
    write_fixture(&keyarch, &keyarch_files)?;
    let key_fault = matches!(evaluate(session, &keyarch, "rust", None), Ok((_, _, v))
        if matches!(v.as_slice(), [(r, s, _)] if *r == "ledger_rows" && s.as_str() == "C-KEYARCH"));
    ok &= key_fault;
    _ = writeln!(
        rep,
        "  - architectural under a non-layer key is not architectural: {key_fault}"
    );
    // `--hardware` is for ptx alone: with another target it is a usage error (2), and ptx needs it.
    let hw_other = matches!(evaluate(session, &good, "rust", Some("ptx")),
        Err((2, m)) if m.as_str() == "--hardware is for ptx only");
    ok &= hw_other;
    _ = writeln!(
        rep,
        "  - --hardware with a non-ptx target exits 2: {hw_other}"
    );
    let hw_none = matches!(evaluate(session, &good, "ptx", None),
        Err((2, m)) if m.as_str() == "--hardware required for ptx");
    ok &= hw_none;
    _ = writeln!(rep, "  - ptx without --hardware exits 2: {hw_none}");
    let head = if ok { "pass" } else { "fail" };
    Ok((
        if ok { 0 } else { 3 },
        format!("xpile program comply --self-test: {head}\n{rep}"),
    ))
}

#[cfg(test)]
mod tests;
/// Whether the reported (rule, subject) pairs equal the planted ones as multisets: a repeat is a fault.
fn same_faults(got: &[(String, String)], want: &[(String, String)]) -> bool {
    let (mut g, mut w) = (got.to_vec(), want.to_vec());
    g.sort();
    w.sort();
    g == w
}

fn render(res: (i32, usize, &[String], &[Vio]), tp: (&str, &str), json: bool) -> String {
    let (c, f, req, vios) = res;
    let v = ["pass", "fail", "no_verdict", "error"][c.clamp(0, 3) as usize];
    let (t, j, n) = (tp.0, escape_json, vios.len());
    if !json {
        let mut o = format!("xpile program comply: {v} [target={t}, files={f}, violations={n}]\n");
        for (r, x, m) in vios {
            _ = writeln!(o, "  - [{r}] {x}: {m}");
        }
        return o;
    }
    let rj: Vec<_> = req.iter().map(|x| format!("\"{}\"", j(x))).collect();
    let mut vj = Vec::new();
    for (r, s, m) in vios {
        let (js, jm) = (j(s), j(m));
        let row = format!("{{\"rule\":\"{r}\",\"subject\":\"{js}\",\"message\":\"{jm}\"}}");
        vj.push(row);
    }
    let (ver, tg, pa) = (env!("CARGO_PKG_VERSION"), j(t), j(tp.1));
    format!("{{\"schema\":\"paiml-comply/v1\",\"tool\":\"xpile\",\"version\":\"{ver}\",\"target\":\"{tg}\",\"path\":\"{pa}\",\"verdict\":\"{v}\",\"exit_code\":{c},\"files_checked\":{f},\"required_contracts\":[{}],\"violations\":[{}]}}\n", rj.join(","), vj.join(","))
}
