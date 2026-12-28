//! Self-check of the Ruchy 5 writer: programs written from a seed run under
//! CPython and under Ruchy 5, and their results are compared by bits.
//! `XPILE_RUCHY5=<ruchy> cargo test -p xpile --test ruchy5_self_check -- --ignored --nocapture`
//! `XPILE_SELF_CHECK_SEED` and `XPILE_SELF_CHECK_PROGRAMS` change the run.

mod expr;
mod make;
#[allow(dead_code)]
#[path = "../ruchy5_support/mod.rs"]
mod ruchy5_support;
mod values;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use values::{Rng, Ty, V};
use xpile_frontend::Frontend;

const LIMIT: Duration = Duration::from_secs(20);
/// The one refusal a run accepts: the writer cannot trust such a literal.
const ACCEPTED: &str = "a returned float literal of 2^53 or more";
/// Of 100 programs at least this many must be compared.
const FLOOR: usize = 90;

fn programs(seed: u64, n: usize) -> Vec<String> {
    let mut r = Rng(seed);
    (0..n).map(|_| make::next(&mut r)).collect()
}

/// The Ruchy 5 text of the functions, or why xpile refuses them.
fn translate(python: &str) -> Result<String, String> {
    let f = python.split("\ndef main():").next().unwrap_or_default();
    let lowered = depyler_frontend::PythonFrontend.parse_and_lower(Path::new("m.py"), f);
    let module = lowered.map_err(|e| e.to_string())?;
    let functions = xpile_ruchy5_codegen::lower_module(&module)?;
    Ok(xpile_ruchy5_codegen::print(&functions))
}

/// `def main : (..) := (f 1, g 2)` with each called name as xpile writes it.
fn as_written(main: &str) -> Result<String, String> {
    let (head, calls) = main.split_once(":= (").ok_or("no calls")?;
    let calls = calls.split(", ").map(|call| {
        let (name, args) = call.split_once(' ').ok_or("a call without arguments")?;
        Ok(format!("{} {args}", xpile_ruchy5_codegen::name(name)?))
    });
    let calls = calls.collect::<Result<Vec<_>, String>>()?;
    Ok(format!("{head}:= ({}", calls.join(", ")))
}

/// Equal keys are equal bits; every NaN is one.
fn key(ty: &str, value: &str) -> String {
    match value.parse::<f64>() {
        Ok(v) if ty == "f64" && !v.is_nan() => format!("{:016x}", v.to_bits()),
        _ => value.to_lowercase(),
    }
}

fn keys<'a>(types: &[&str], values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let typed = values.enumerate();
    typed
        .map(|(i, v)| key(types.get(i).unwrap_or(&""), v))
        .collect()
}

fn cpython(source: &str) -> Result<String, String> {
    let source = source.to_string();
    let (send, got) = mpsc::channel();
    std::thread::spawn(move || send.send(xpile_oracle::PythonOracle.run_main(&source)));
    let done = got.recv_timeout(LIMIT).map_err(|_| "time limit")?;
    done.map_err(|e| e.to_string())
}

/// What `ruchy run` prints; `Ok(Err(..))` when it rejects or faults.
fn ruchy_run(ruchy: &Path, file: &Path) -> Ran {
    let mut run = Command::new(ruchy);
    run.arg("run").arg(file);
    run.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = run
        .spawn()
        .map_err(|e| format!("ruchy does not run: {e}"))?;
    let start = Instant::now();
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if start.elapsed() > LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("ruchy: time limit".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    Ok(match out.status.code() {
        Some(0) => Ok(text(&out.stdout)),
        code => Err(format!("exit {code:?}: {}", text(&out.stderr))),
    })
}

/// What `ruchy_run` returns.
type Ran = Result<Result<String, String>, String>;

/// The two runners, so that a test can stand in for either.
struct Tools<'a> {
    cpython: &'a mut dyn FnMut(&str) -> Result<String, String>,
    ruchy: &'a mut dyn FnMut(&Path) -> Ran,
}

/// `Ok((n, None))` is `n` equal values, `Ok((n, Some(..)))` a difference,
/// `Err` not compared. A difference is saved in `dir`: the module itself.
type Checked = Result<(usize, Option<String>), String>;

fn check(tools: &mut Tools, dir: &Path, name: &str, python: &str) -> Checked {
    let written = translate(python).map_err(|why| format!("refused: {why}"))?;
    let main = python.split("# ruchy5: ").nth(1).ok_or("no ruchy5 line")?;
    let types = main.split_once('(').and_then(|t| t.1.split_once(')'));
    let types: Vec<&str> = types.ok_or("no types")?.0.split(", ").collect();
    let file = dir.join(name).with_extension("ruchy");
    let main = as_written(main)?;
    std::fs::write(&file, format!("{written}\n{main}")).map_err(|e| e.to_string())?;
    let want = (tools.cpython)(python).map_err(|why| format!("CPython: {why}"))?;
    let want = keys(&types, want.lines());
    if want.len() != types.len() {
        let (got, all) = (want.len(), types.len());
        return Err(format!("CPython: {got} values where {all} are needed"));
    }
    let what = match (tools.ruchy)(&file)? {
        Err(fault) => format!("Ruchy {fault}"),
        Ok(out) => {
            let got = keys(&types, out.trim_matches(['(', ')']).split(", "));
            if got == want {
                std::fs::remove_file(file).map_err(|e| e.to_string())?;
                return Ok((want.len(), None));
            }
            let at = (0..want.len()).find(|i| got.get(*i) != want.get(*i));
            let at = at.unwrap_or(want.len());
            let (w, g) = (want.get(at), got.get(at));
            format!(
                "value {} ({:?}): CPython {w:?}, Ruchy {g:?}",
                at + 1,
                types.get(at)
            )
        }
    };
    std::fs::write(file.with_extension("case"), python).map_err(|e| e.to_string())?;
    Ok((want.len(), Some(what)))
}

/// Prints the counts. Red when anything differs, when a program was not
/// compared for another reason than [`ACCEPTED`], or too few were compared.
fn report(title: &str, dir: &Path, results: &[Checked]) {
    let (mut compared, mut values, mut differ) = (0, 0, Vec::new());
    let mut other = BTreeMap::new();
    for (i, result) in results.iter().enumerate() {
        match result {
            Ok((n, what)) => {
                compared += 1;
                values += n;
                differ.extend(what.as_ref().map(|w| (i + 1, w)));
            }
            Err(why) => *other.entry(why.as_str()).or_insert(0) += 1,
        }
    }
    let (all, different, first) = (results.len(), differ.len(), differ.first());
    println!(
        "self-check: {title}, programs {all}, compared {compared}, values {values}, \
         different {different}, first at {:?}, not compared {other:?}",
        first.map(|d| d.0)
    );
    let dir = dir.display();
    assert!(first.is_none(), "cases saved in {dir}; first: {first:?}");
    other.retain(|why, _| !(why.starts_with("refused: ") && why.contains(ACCEPTED)));
    assert!(other.is_empty(), "not compared: {other:?}");
    let enough = compared > 0 && compared * 100 >= all * FLOOR;
    assert!(enough, "compared {compared} of {all}, fewer than {FLOOR}%");
}

fn run_all(tools: &mut Tools, dir: &Path, all: &[String]) -> Vec<Checked> {
    let each = all.iter().enumerate();
    each.map(|(i, python)| check(tools, dir, &format!("case{i}"), python))
        .collect()
}

/// Runs `then` with CPython and the Ruchy 5 of `XPILE_RUCHY5`.
fn with_real_tools(then: impl FnOnce(&mut Tools)) {
    let ruchy = ruchy5_support::ruchy5();
    then(&mut Tools {
        cpython: &mut cpython,
        ruchy: &mut |file| ruchy_run(&ruchy, file),
    });
}

fn setting(name: &str, default: u64) -> u64 {
    let Ok(value) = std::env::var(name) else {
        return default;
    };
    value
        .parse()
        .unwrap_or_else(|_| panic!("{name} is not a number"))
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn written_programs_give_what_cpython_gives() {
    let seed = setting("XPILE_SELF_CHECK_SEED", 1);
    let all = programs(seed, setting("XPILE_SELF_CHECK_PROGRAMS", 1000) as usize);
    let dir = ruchy5_support::scratch(&format!("ruchy5-self-check-{seed}"));
    with_real_tools(|tools| {
        let start = Instant::now();
        let results = run_all(tools, &dir, &all);
        let rate = all.len() as f64 / start.elapsed().as_secs_f64();
        println!("self-check: {:?}, {rate:.0} programs/s", start.elapsed());
        report(&format!("seed {seed}"), &dir, &results);
    });
}

/// The kept cases: each was a difference once, or stands for one kind.
#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn kept_cases_give_what_cpython_gives() {
    let dir = ruchy5_support::scratch("ruchy5-self-check-cases");
    let kept = Path::new(ruchy5_support::TESTS).join("ruchy5_self_check/cases");
    let mut files: Vec<_> = std::fs::read_dir(kept)
        .expect("case folder")
        .map(|entry| entry.expect("case").path())
        .collect();
    files.sort();
    let read = |f| std::fs::read_to_string(f).expect("read case");
    let all: Vec<String> = files.iter().map(read).collect();
    with_real_tools(|tools| report("kept cases", &dir, &run_all(tools, &dir, &all)));
}

#[test]
fn a_seed_gives_the_same_programs_and_xpile_reads_them() {
    let (one, two) = (programs(7, 300), programs(7, 300));
    assert_eq!(one, two);
    assert_ne!(one, programs(8, 300));
    let refused: Vec<String> = one.iter().filter_map(|p| translate(p).err()).collect();
    assert!(
        refused.iter().all(|why| why.contains(ACCEPTED)),
        "{refused:?}"
    );
    assert!(refused.len() < 30, "{refused:?}");
}

#[test]
fn main_calls_the_names_that_xpile_writes() {
    let main = "def main : (Int, f64) := (match_ 1 (-2), f (-1.0 / 0.0))\n";
    let want = "def main : (Int, f64) := (match__ 1 (-2), f (-1.0 / 0.0))\n";
    assert_eq!(as_written(main).as_deref(), Ok(want));
}

#[test]
fn results_are_compared_by_bits() {
    assert_ne!(key("f64", "0.0"), key("f64", "-0.0"));
    assert_eq!(key("f64", "1e+21"), key("f64", "1e21"));
    assert_eq!(key("f64", "nan"), key("f64", "NaN"));
    assert_eq!(key("Bool", "True"), "true");
    let (big, next) = ("9007199254740992", "9007199254740993");
    assert_ne!(key("Int", big), key("Int", next));
}

#[test]
fn arguments_are_written_for_both_readers() {
    assert_eq!(V::I(-1).text(false), "(-1)");
    assert_eq!(V::F(-0.0).text(true), "(-0.0)");
    assert_eq!(V::F(f64::NEG_INFINITY).text(true), "(-1.0 / 0.0)");
    assert_eq!(V::F(f64::INFINITY).text(false), "1e999");
    assert_eq!(V::B(true).text(false), "True");
    let sets = values::argument_sets(&mut Rng(1), &[Ty::Float, Ty::Float]);
    let special = sets[..8].iter().map(|s| s[0].text(true));
    let special: Vec<String> = special.collect();
    for one in ["(-0.0)", "(0.0 / 0.0)", "(1.0 / 0.0)", "5e-324"] {
        assert!(special.iter().any(|s| s == one), "{special:?}");
    }
    let equal = |s: &Vec<V>| s[0].text(true) == s[1].text(true);
    assert!(sets[..8].iter().all(equal));
}

#[test]
fn xpile_reads_every_number_that_is_drawn() {
    let mut r = Rng(7);
    assert_eq!(Ty::Float.ruchy(), "f64");
    for ty in [Ty::Int, Ty::Float, Ty::Bool].repeat(100) {
        let v = values::value(&mut r, ty);
        // There is no literal for NaN.
        if matches!(v, V::F(x) if x.is_nan()) {
            continue;
        }
        let name = ty.python();
        let python = format!("def f() -> {name}:\n    return {}\n", v.text(false));
        if let Err(why) = translate(&python) {
            assert!(why.contains(ACCEPTED), "{python}{why}");
        }
    }
}

#[test]
fn xpile_reads_every_expression_that_is_drawn() {
    let mut r = Rng(7);
    let types = vec![Ty::Int, Ty::Float, Ty::Bool];
    let scope = expr::Scope {
        types: types.clone(),
        seen: vec![0, 1, 2],
    };
    for ty in types.repeat(100) {
        let drawn = expr::expr(&mut r, &scope, ty, 3);
        let e = expr::text(&["a", "x", "p"], &drawn);
        let name = ty.python();
        let python = format!("def f(a: int, x: float, p: bool) -> {name}:\n    return {e}\n");
        if let Err(why) = translate(&python) {
            assert!(why.contains(ACCEPTED), "{python}{why}");
        }
    }
}

#[test]
fn an_int_step_that_leaves_i64_is_seen() {
    let a = expr::Node::Var(0);
    let square = expr::Node::Op("*", vec![a.clone(), a]);
    assert_eq!(expr::eval(&[Ty::Int], &[3], &square), Some(Some(9)));
    assert_eq!(expr::eval(&[Ty::Int], &[i64::MAX], &square), None);
}

const ONE: &str = "def f(a: int) -> int:\n    return a\ndef main():\n    print(f(1))\n\
                   # ruchy5: def main : (Int, Int) := (f 1, f 1)\n";

/// Ten programs where CPython, or Ruchy 5, works once and then fails.
fn stand_ins(python_fails: bool, ruchy_fails: bool) {
    let (mut pythons, mut ruchys) = (0, 0);
    let mut tools = Tools {
        cpython: &mut |_| {
            pythons += 1;
            match pythons > 1 && python_fails {
                true => Err("exit status: 139".into()),
                false => Ok("1\n1".into()),
            }
        },
        ruchy: &mut |_| {
            ruchys += 1;
            match ruchys > 1 && ruchy_fails {
                true => Err("ruchy: time limit".into()),
                false => Ok(Ok("(1, 1)".into())),
            }
        },
    };
    let dir = ruchy5_support::scratch(&format!("stand-ins-{python_fails}-{ruchy_fails}"));
    let all = vec![ONE.to_string(); 10];
    report("stand-ins", &dir, &run_all(&mut tools, &dir, &all));
}

#[test]
fn stand_ins_that_always_work_are_green() {
    stand_ins(false, false);
}

#[test]
#[should_panic(expected = "exit status: 139")]
fn a_cpython_that_fails_after_the_first_program_is_red() {
    stand_ins(true, false);
}

#[test]
#[should_panic(expected = "ruchy: time limit")]
fn a_ruchy_that_hangs_after_the_first_program_is_red() {
    stand_ins(false, true);
}

#[test]
#[should_panic(expected = "compared 8 of 10")]
fn too_few_compared_programs_are_red() {
    let refused = Err(format!("refused: {ACCEPTED}"));
    let mut results = vec![Ok((2, None)); 8];
    results.extend([refused.clone(), refused]);
    report("floor", Path::new("."), &results);
}

#[test]
#[should_panic(expected = "not compared")]
fn another_refusal_is_red() {
    let mut results = vec![Ok((2, None)); 99];
    results.push(Err("refused: `Block` has no Ruchy 5 form".into()));
    report("refusal", Path::new("."), &results);
}
