//! Single-pass pre-act compliance check (`xpile program comply`, `UG-S2a`).
use crate::{
    escape_json, extract_metadata_id, load_contract_corpus, lowering_profile_for, parse_hardware,
    parse_target, scan_roadmap_for_id,
};
use std::path::{Path, PathBuf};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    io::ErrorKind,
};
use xpile_backend::{Backend, BackendConfig, Profile::RustOut, Target};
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
}
type Vio = (&'static str, String, String);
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
    let json = args.json || args.format == "json";
    let p = args.input.as_deref();
    let label = p.map_or_else(String::new, |x| x.display().to_string());
    let res: Result<(usize, Vec<String>, Vec<Vio>), ErrRes> = (|| {
        let path = p.ok_or((2, "missing target path".to_owned()))?;
        let t = parse_target(&args.target).map_err(|_| (2, "unknown target".to_owned()))?;
        let hw = parse_hardware(args.hardware.as_deref())
            .map_err(|_| (2, "invalid hardware".to_owned()))?;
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
            profile: RustOut,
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
    })();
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
/// holding one, searched no further than the repository root (`.git`). Never the working
/// directory, so the verdict does not depend on where xpile is run.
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
    yaml.lines().any(|l| l.trim() == "layer: architectural")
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
    let cmap: BTreeMap<String, String> = corpus
        .into_iter()
        .filter_map(|(_, y)| extract_metadata_id(&y).map(|id| (id, y)))
        .collect();
    let mut need = req.clone();
    if local {
        need.extend(
            cmap.iter()
                .filter(|(_, y)| !architectural(y))
                .map(|(id, _)| id.clone()),
        );
    }
    for id in &need {
        match cmap.get(id) {
            None => vios.push(("proof_bindings", id.clone(), "missing contract".into())),
            Some(y)
                if !y
                    .lines()
                    .any(|l| l.trim_start().starts_with("lean_theorem:")) =>
            {
                vios.push((
                    "proof_bindings",
                    id.clone(),
                    "no lean_theorem binding".into(),
                ))
            }
            Some(_) => {}
        }
    }
    if let Some(cp) = &found {
        let rp = cp
            .parent()
            .unwrap_or(Path::new("."))
            .join("docs/roadmaps/roadmap.yaml");
        if !rp.exists() {
            return Err((2, format!("missing roadmap: {}", rp.display())));
        }
        let rt = fs::read_to_string(&rp)
            .map_err(|_| (3, format!("failed to read roadmap: {}", rp.display())))?;
        for id in &need {
            if scan_roadmap_for_id(&rt, id).is_empty() {
                vios.push(("ledger_rows", id.clone(), "missing attestation".into()));
            }
        }
    }
    Ok(())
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
