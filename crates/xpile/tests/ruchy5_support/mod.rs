use std::path::{Path, PathBuf};
use std::process::Command;

pub const TESTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");

#[derive(Debug)]
pub enum Rule {
    NoneAccepted,
    /// Accepted equals written, as written.
    AllAccepted,
}

/// `Ok` is accepted; `Err` holds the first error without its location.
pub type Verdict = Result<(), String>;
/// One written file: as written, and with `--` comments.
pub type Judged = [Verdict; 2];

pub fn accepted(judged: &[Judged]) -> [usize; 2] {
    [0, 1].map(|i| judged.iter().filter(|j| j[i].is_ok()).count())
}

pub fn apply(rule: Rule, judged: &[Judged]) -> Result<(), String> {
    let (n, [as_written, changed]) = (judged.len(), accepted(judged));
    let holds = match rule {
        Rule::NoneAccepted => as_written == 0 && changed == 0,
        Rule::AllAccepted => as_written == n,
    };
    let counts = format!("written {n}, as written {as_written}, after change {changed}");
    let error = || format!("{rule:?} does not hold: {counts}");
    (holds && n > 0).then_some(()).ok_or_else(error)
}

/// Exit 0 is accepted. Only exit 1 with `file:line:col: message` is a
/// refusal; anything else is a broken call.
pub fn verdict(code: Option<i32>, file: &str, stderr: &str) -> Result<Verdict, String> {
    if code == Some(0) {
        return Ok(Ok(()));
    }
    let first = stderr.lines().next().unwrap_or_default();
    let rest = first.strip_prefix(file).unwrap_or_default();
    let number = |p: &str| p.parse::<u32>().is_ok();
    match (code, &rest.splitn(4, ':').collect::<Vec<_>>()[..]) {
        (Some(1), ["", l, c, m]) if number(l) && number(c) => Ok(Err(m.trim().to_string())),
        _ => Err(format!("broken call on {file}: exit {code:?}: {stderr}")),
    }
}

/// Turns the `//` that leads a line into `--`; all other bytes stay.
pub fn dash_comments(text: &str) -> String {
    let change = |line: &str| match line.trim_start().strip_prefix("//") {
        Some(rest) => line[..line.len() - rest.len() - 2].to_string() + "--" + rest,
        None => line.to_string(),
    };
    text.split_inclusive('\n').map(change).collect()
}

pub fn ruchy5() -> PathBuf {
    let path = std::env::var_os("XPILE_RUCHY5").expect("XPILE_RUCHY5 is not set");
    let out = Command::new(&path).arg("--version").output();
    let version = out.expect("XPILE_RUCHY5 does not run").stdout;
    let version = String::from_utf8_lossy(&version);
    assert_eq!(version.trim(), "ruchy 5.20.0", "wrong XPILE_RUCHY5");
    path.into()
}

/// Judges one file twice; the changed text goes to a copy next to it.
pub fn judge(ruchy: &Path, file: &Path) -> Judged {
    let text = std::fs::read_to_string(file).expect("read written file");
    let copy = file.with_extension("dashes.ruchy");
    std::fs::write(&copy, dash_comments(&text)).expect("write copy");
    [file, &copy].map(|f| {
        let out = Command::new(ruchy).arg("check").arg(f).output();
        let out = out.expect("ruchy check does not run");
        let stderr = String::from_utf8_lossy(&out.stderr);
        verdict(out.status.code(), &f.to_string_lossy(), &stderr).unwrap_or_else(|e| panic!("{e}"))
    })
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch directory");
    dir
}

/// Writes every `.py` directly in the two sample folders on all cores and runs
/// `then` on each file written, by sample name. A refusal must write no file.
pub fn each_written<R: Send>(
    run: &str,
    target: &str,
    then: impl Fn(&Path) -> R + Sync,
) -> Vec<(String, R)> {
    let dir = scratch(run);
    let mut samples = Vec::new();
    for folder in ["fixtures", "oracle_fixtures"] {
        for entry in std::fs::read_dir(Path::new(TESTS).join(folder)).expect("sample folder") {
            let file = entry.expect("sample").file_name().into_string();
            samples.push(format!("{folder}/{}", file.expect("name")));
        }
    }
    samples.retain(|name| name.ends_with(".py"));
    samples.sort();
    let one = &|name: &String| {
        let file = dir.join(name.replace('/', "_")).with_extension("ruchy");
        let mut xpile = Command::new(env!("CARGO_BIN_EXE_xpile"));
        xpile.arg("transpile").arg(Path::new(TESTS).join(name));
        xpile.args(["--target", target, "--out"]).arg(&file);
        let status = xpile.output().expect("run xpile").status;
        if status.success() {
            return Some((name.clone(), then(&file)));
        }
        assert_eq!(status.code(), Some(1), "{name}: not a refusal");
        assert!(!file.exists(), "{name}: refused, yet a file is written");
        None
    };
    std::thread::scope(|s| {
        let chunks = samples.chunks(samples.len() / 16 + 1);
        let spawn = |c| s.spawn(move || <[String]>::iter(c).filter_map(one).collect::<Vec<_>>());
        let threads: Vec<_> = chunks.map(spawn).collect();
        let joined = threads.into_iter().map(|t| t.join().expect("worker"));
        joined.flatten().collect()
    })
}
