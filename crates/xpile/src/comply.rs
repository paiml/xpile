//! Single-pass pre-act compliance check (`xpile program comply`, `UG-S2a`).

use crate::{collect_source_files, escape_json, lowering_profile_for, parse_target};
use std::path::{Path, PathBuf};
use std::{collections::BTreeSet, fmt::Write as _, fs};
use xpile_backend::{Backend, BackendConfig, Profile::RustOut, Target};
use xpile_core::TranspileSession;
use xpile_frontend::FrontendError;
use xpile_meta_hir::{Item, Module};

#[derive(clap::Args)]
pub(crate) struct Args {
    input: Option<PathBuf>,
    #[arg(long = "target", default_value = "rust")]
    target: String,
    #[arg(long, default_value = "human", value_parser = ["human", "json"])]
    format: String,
    #[arg(long)]
    json: bool,
}

type Vio = (&'static str, String, String);
type State = (BTreeSet<String>, Vec<Vio>);
type ErrRes = (i32, &'static str);
type Ctx<'a> = (&'a TranspileSession, &'a dyn Backend, &'a BackendConfig);
type EvalRes = Result<(usize, Vec<String>, Vec<Vio>), ErrRes>;

/// Execute `xpile program comply` and return exit code (0/1/2/3).
pub(crate) fn run(session: &TranspileSession, args: Args) -> i32 {
    let json = args.json || args.format == "json";
    let p = args.input.as_deref();
    let label = p.map_or_else(String::new, |x| x.display().to_string());
    let res = match (p, parse_target(&args.target)) {
        (None, _) => Err((2, "missing target path")),
        (Some(_), Err(_)) => Err((2, "unknown target")),
        (Some(path), Ok(t)) => evaluate(session, path, t),
    };
    let (c, f, r, v) = match res {
        Ok((f, r, v)) => (i32::from(!v.is_empty()), f, r, v),
        Err((c, m)) => {
            let tag = if c == 2 { "no_verdict" } else { "error" };
            (c, 0, vec![], vec![(tag, label.clone(), m.into())])
        }
    };
    print!("{}", render((c, f, &r, &v), (&args.target, &label), json));
    c
}

fn sources_for(s: &TranspileSession, p: &Path) -> Result<Vec<(PathBuf, String)>, ErrRes> {
    if !p.exists() {
        return Err(match fs::symlink_metadata(p) {
            Ok(_) => (3, "failed to read source"),
            Err(_) => (2, "target path does not exist"),
        });
    }
    let mut out = collect_source_files(s, p);
    if out.is_empty() && p.is_file() && s.frontends.iter().any(|f| f.matches_path(p)) {
        out.push(p.into());
    }
    out.sort();
    let files = out.into_iter().try_fold(Vec::new(), |mut acc, x| {
        let body = fs::read_to_string(&x).map_err(|_| (3, "failed to read source"))?;
        (!body.trim().is_empty()).then(|| acc.push((x, body)));
        Ok(acc)
    })?;
    (!files.is_empty())
        .then_some(files)
        .ok_or((2, "empty target"))
}

fn evaluate(s: &TranspileSession, path: &Path, target: Target) -> EvalRes {
    let sources = sources_for(s, path)?;
    let mut st: State = (BTreeSet::new(), Vec::new());
    let Some(be) = s.backends.iter().find(|b| b.targets().contains(&target)) else {
        return Err((3, "missing backend"));
    };
    let cfg = BackendConfig {
        target,
        profile: RustOut,
        hardware: None,
        emit_contracts: true,
    };
    for (src, body) in &sources {
        check_one((s, be.as_ref(), &cfg), src, body, &mut st)?;
    }
    st.1.sort();
    st.1.dedup();
    Ok((sources.len(), st.0.into_iter().collect(), st.1))
}

fn collect_req(m: &Module, req: &mut BTreeSet<String>) {
    let mut add = |v: Vec<&'static str>| req.extend(v.into_iter().map(String::from));
    for i in &m.items {
        add(i.applicable_contracts());
        if let Item::Function(f) = i {
            add(f.applicable_contracts());
        } else if let Item::Struct { methods, .. } = i {
            methods.iter().for_each(|x| add(x.applicable_contracts()));
        }
    }
}

fn fail(st: &mut State, r: &'static str, sub: String, m: String) -> Result<(), ErrRes> {
    st.1.push((r, sub, m));
    Ok(())
}

fn check_one(ctx: Ctx<'_>, src: &Path, body: &str, st: &mut State) -> Result<(), ErrRes> {
    let (s, be, cfg) = ctx;
    let sub = src.display().to_string();
    let Some(fe) = s.frontends.iter().find(|f| f.matches_path(src)) else {
        return Ok(());
    };
    let prof = lowering_profile_for(cfg.target);
    let m = match fe.parse_and_lower_profiled(src, body, prof) {
        Err(FrontendError::Parse(m)) => return fail(st, "parse", sub, m),
        Err(FrontendError::Lower(m) | FrontendError::Unimplemented(m)) => {
            return fail(st, "supported_constructs", sub, m);
        }
        Err(FrontendError::Io(_)) => return Err((3, "io error")),
        Ok(m) => m,
    };
    collect_req(&m, &mut st.0);
    let art = match be.lower(&m, cfg) {
        Ok(a) => a,
        Err(e) => return fail(st, "supported_constructs", sub, e.to_string()),
    };
    st.0.extend(art.citations.iter().map(ToString::to_string));
    for r in art
        .primary
        .lines()
        .filter_map(|l| l.split("xpile-contract:").nth(1))
    {
        let ids = r.trim().trim_end_matches("-/").split(',').map(str::trim);
        st.0.extend(ids.filter(|c| c.starts_with("C-")).map(String::from));
    }
    Ok(())
}

fn render(res: (i32, usize, &[String], &[Vio]), tp: (&str, &str), json: bool) -> String {
    let (c, files, req, vios) = res;
    let v = ["pass", "fail", "no_verdict", "error"][c.clamp(0, 3) as usize];
    let (t, n) = (tp.0, vios.len());
    if !json {
        let mut out =
            format!("xpile program comply: {v} [target={t}, files={files}, violations={n}]\n");
        for (r, s, m) in vios {
            _ = writeln!(out, "  - [{r}] {s}: {m}");
        }
        return out;
    }
    let j = escape_json;
    let rj: Vec<_> = req.iter().map(|x| format!("\"{}\"", j(x))).collect();
    let obj = |(r, s, m): &Vio| {
        let (js, jm) = (j(s), j(m));
        format!("{{\"rule\":\"{r}\",\"subject\":\"{js}\",\"message\":\"{jm}\"}}")
    };
    let vj: Vec<_> = vios.iter().map(obj).collect();
    let (ver, tg, pa) = (env!("CARGO_PKG_VERSION"), j(t), j(tp.1));
    format!("{{\"schema\":\"paiml-comply/v1\",\"tool\":\"xpile\",\"version\":\"{ver}\",\"target\":\"{tg}\",\"path\":\"{pa}\",\"verdict\":\"{v}\",\"exit_code\":{c},\"files_checked\":{files},\"required_contracts\":[{}],\"violations\":[{}]}}\n", rj.join(","), vj.join(","))
}
