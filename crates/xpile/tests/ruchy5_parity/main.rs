//! One source, four answers: each program of `programs.py` runs under CPython,
//! as the Rust that xpile writes, and as the Ruchy 5 that xpile writes, both in
//! Ruchy's interpreter and as the Rust that Ruchy makes of it. The arguments are
//! the edge values of `table.py` and random ones. The answers are equal by bits.
//!
//! The one known difference is on the written list in
//! `book/src/reference/ruchy5.md`: when an int step leaves 64 bits, CPython goes
//! on and the other three stop. `table.py` follows each step, so such a call is
//! known by its cause, and one of the three that does not stop is an error too.
//!
//! `XPILE_RUCHY5=<ruchy> cargo test -p xpile --test ruchy5_parity -- --ignored`
//! prints the seed; `XPILE_SEED=<seed>` runs the same arguments again.

#[allow(dead_code)]
#[path = "../ruchy5_support/mod.rs"]
mod ruchy5_support;

use ruchy5_support::{ruchy5, scratch, TESTS};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const STOP: &str = "stop";
const PAST: &str = "past ";
const RANDOM_CALLS: &str = "200";

/// One call of the table.
#[derive(Clone)]
struct Call {
    program: usize,
    function: String,
    ret: String,
    types: String,
    python: String,
    rust: String,
    ruchy: String,
    want: String,
}

fn call(line: &str) -> Call {
    let columns: Vec<String> = line.split('\t').map(str::to_string).collect();
    let columns: [String; 8] = columns.try_into().expect("eight columns");
    let [program, function, ret, types, python, rust, ruchy, want] = columns;
    let program = program.parse().expect("a number");
    Call {
        program,
        function,
        ret,
        types,
        python,
        rust,
        ruchy,
        want,
    }
}

fn data(name: &str) -> PathBuf {
    Path::new(TESTS).join("ruchy5_parity").join(name)
}

/// From `XPILE_SEED`, or a new one for each run.
fn seed() -> u64 {
    let now = std::time::UNIX_EPOCH.elapsed().expect("a clock");
    let given = std::env::var("XPILE_SEED").ok();
    given.map_or(now.as_nanos() as u64, |s| {
        s.parse().expect("XPILE_SEED is a number")
    })
}

fn run(program: &mut Command) -> String {
    let out = program.output().expect("the program starts");
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{program:?}: {errors}");
    String::from_utf8(out.stdout).expect("text")
}

/// A printed value in the form of `table.py`.
fn text(ty: &str, value: &str) -> String {
    let value = value.trim();
    match (ty, value.parse::<f64>()) {
        ("float", Ok(v)) if v.is_nan() => "nan".into(),
        ("float", Ok(v)) => format!("{:016x}", v.to_bits()),
        ("float", Err(_)) => panic!("not a float: {value}"),
        _ => value.to_string(),
    }
}

/// The calls, and the three texts of each program.
struct Lanes {
    calls: Vec<Call>,
    rust: Vec<String>,
    ruchy: Vec<String>,
    /// The Rust that Ruchy makes of `ruchy`.
    compiled: Vec<String>,
}

impl Lanes {
    fn new(ruchy: &Path, dir: &Path, seed: u64) -> Lanes {
        let programs = std::fs::read_to_string(data("programs.py")).expect("programs");
        let mut python = Command::new("python3");
        let table = run(python
            .arg(data("table.py"))
            .arg(data("programs.py"))
            .args([&seed.to_string(), RANDOM_CALLS]));
        let mut lanes = Lanes {
            calls: table.lines().map(call).collect(),
            rust: Vec::new(),
            ruchy: Vec::new(),
            compiled: Vec::new(),
        };
        for (i, source) in programs.split("---\n").enumerate() {
            let file = dir.join(format!("p{i}.py"));
            std::fs::write(&file, source).expect("write program");
            let transpile = |target| {
                let mut xpile = Command::new(env!("CARGO_BIN_EXE_xpile"));
                run(xpile.args(["transpile", "--target", target]).arg(&file))
            };
            lanes.rust.push(transpile("rust"));
            lanes.ruchy.push(transpile("ruchy5"));
        }
        lanes.compile(ruchy, dir);
        lanes
    }

    /// Fills `compiled` from `ruchy`.
    fn compile(&mut self, ruchy: &Path, dir: &Path) {
        let first = |i| self.calls.iter().find(|c| c.program == i);
        let each = self.ruchy.iter().enumerate().map(|(i, text)| {
            let c = first(i).expect("each program is called");
            let file = dir.join(format!("p{i}.ruchy"));
            std::fs::write(&file, with_main(text, c)).expect("write Ruchy");
            run(Command::new(ruchy).arg("transpile").arg(&file))
        });
        self.compiled = each.collect();
    }
}

fn ruchy_type(ty: &str) -> &str {
    match ty {
        "int" => "Int",
        "float" => "f64",
        "bool" => "Bool",
        _ => panic!("no Ruchy type for {ty}"),
    }
}

/// The name of the last function of a Ruchy text, the one that is called.
fn last_function(ruchy: &str) -> &str {
    let mut names = ruchy.lines().filter_map(|l| l.strip_prefix("def "));
    let name = names.next_back().and_then(|l| l.split(' ').next());
    name.expect("a function")
}

fn with_main(ruchy: &str, c: &Call) -> String {
    let (name, ret) = (last_function(ruchy), ruchy_type(&c.ret));
    format!("{ruchy}\ndef main : {ret} := {name} {}\n", c.ruchy)
}

/// What the calls print as Rust, in one program. `head` and `body` give for each
/// program its text and the expression that prints one answer for `v`.
fn in_rust(
    dir: &Path,
    name: &str,
    calls: &[Call],
    part: &dyn Fn(usize) -> [String; 2],
) -> Vec<String> {
    let mut rows: BTreeMap<usize, Vec<&Call>> = BTreeMap::new();
    for c in calls {
        rows.entry(c.program).or_default().push(c);
    }
    let mut source = String::from("#![allow(warnings)]\n");
    let mut main = String::new();
    for (i, calls) in &rows {
        let [text, print] = part(*i);
        let types = calls[0].types.replace("int", "i64").replace("float", "f64");
        let types = types.replace("list[", "Vec<").replace(']', ">");
        let types: String = types.split('|').map(|t| format!("{t}, ")).collect();
        let args: String = calls
            .iter()
            .map(|c| format!("({},), ", c.rust.replace('|', ", ")))
            .collect();
        source += &format!(
            "mod p{i} {{\n{text}\npub fn calls() {{\nlet all: &[({types})] = &[{args}];\nfor v in all.iter().cloned() {{ {print} }}\n}}\n}}\n"
        );
        main += &format!("p{i}::calls();\n");
    }
    source += &format!("fn main() {{\nstd::panic::set_hook(Box::new(|_| {{}}));\n{main}}}\n");
    let (file, program) = (dir.join(name).with_extension("rs"), dir.join(name));
    std::fs::write(&file, source).expect("write Rust");
    // Optimized, as a user builds it: a plain `+` would wrap here.
    let mut rustc = Command::new("rustc");
    rustc.args(["--edition", "2021", "-O", "-o"]);
    run(rustc.arg(&program).arg(&file));
    let printed = run(&mut Command::new(program));
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), calls.len(), "{name}: one line for each call");
    let answers = lines.iter().zip(calls).map(|(line, c)| match *line {
        STOP => STOP.into(),
        value => text(&c.ret, value),
    });
    answers.collect()
}

/// The arguments of one call; `list` gives the text for a list.
fn arguments(c: &Call, list: fn(String) -> String) -> String {
    let each = c.types.split('|').enumerate().map(|(k, t)| {
        let v = format!("v.{k}");
        if t.starts_with("list[") {
            list(v)
        } else {
            v
        }
    });
    each.collect::<Vec<_>>().join(", ")
}

impl Lanes {
    fn first(&self, program: usize) -> &Call {
        let mut calls = self.calls.iter();
        calls.find(|c| c.program == program).expect("a call")
    }

    fn rust_answers(&self, dir: &Path) -> Vec<String> {
        in_rust(dir, "xpile", &self.calls, &|i| {
            let c = self.first(i);
            let print = format!(
                "match std::panic::catch_unwind(|| {}({})) {{ Ok(v) => println!(\"{{v:?}}\"), Err(_) => println!(\"{STOP}\") }}",
                c.function,
                arguments(c, |v| v)
            );
            [self.rust[i].clone(), print]
        })
    }

    fn compiled_answers(&self, dir: &Path) -> Vec<String> {
        in_rust(dir, "compiled", &self.calls, &|i| {
            let text = &self.compiled[i];
            // `// name`, and after it `fn f0(rt: &mut Rt, ..`.
            let head = format!("\n// {}\n", last_function(&self.ruchy[i]));
            let after = text.split_once(&head).expect("the function").1;
            let after = after.split_once("fn ").expect("its head").1;
            let name = after.split_once('(').expect("its parameters").0;
            let print = format!(
                "let mut rt = Rt {{ depth: 0, regs: 0, out: std::io::stdout() }};
                match {name}(&mut rt, {}).map_err(|e| *e) {{
                    Ok(v) => println!(\"{{v:?}}\"),
                    Err(Fault::Internal(e)) => panic!(\"{{e}}\"),
                    Err(_) => println!(\"{STOP}\"),
                }}",
                arguments(self.first(i), |v| format!("std::rc::Rc::new({v})"))
            );
            [text.clone(), print]
        })
    }

    /// What Ruchy's interpreter prints, one run for each call, on all cores.
    fn ruchy_answers(&self, ruchy: &Path, dir: &Path) -> Vec<String> {
        let answer = |k: usize, c: &Call| {
            let file = dir.join(format!("call{k}.ruchy"));
            let source = with_main(&self.ruchy[c.program], c);
            std::fs::write(&file, source).expect("write Ruchy");
            let out = Command::new(ruchy).arg("run").arg(file).output();
            let out = out.expect("ruchy starts");
            let errors = String::from_utf8_lossy(&out.stderr);
            // Only a fault is `stop`: a text that Ruchy refuses is an error here.
            match out.status.success() {
                true => text(&c.ret, &String::from_utf8_lossy(&out.stdout)),
                false if errors.contains(": fault: ") => STOP.into(),
                false => panic!("{}({}): {errors}", c.function, c.python),
            }
        };
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let size = self.calls.len().div_ceil(threads);
        std::thread::scope(|s| {
            let chunks = self.calls.chunks(size).enumerate();
            let spawned = chunks.map(|(n, chunk)| {
                let calls = chunk.iter().enumerate();
                s.spawn(move || calls.map(|(k, c)| answer(n * size + k, c)).collect())
            });
            let spawned: Vec<_> = spawned.collect();
            let joined = spawned.into_iter().map(|t| t.join().expect("worker"));
            joined.flat_map(|v: Vec<String>| v).collect()
        })
    }

    /// One line for each call without one answer.
    fn differences(&self, ruchy: &Path, dir: &Path) -> Vec<String> {
        let (rust, run) = (self.rust_answers(dir), self.ruchy_answers(ruchy, dir));
        let compiled = self.compiled_answers(dir);
        let each = self.calls.iter().enumerate();
        let each = each.filter_map(|(k, c)| difference(c, [&rust[k], &run[k], &compiled[k]]));
        each.collect()
    }
}

/// Names a call without one answer. Where a step leaves 64 bits all three stop;
/// only xpile's Rust can have the answer of CPython, from a product in 128 bits.
fn difference(c: &Call, got: [&str; 3]) -> Option<String> {
    let exact = c.want.strip_prefix(PAST);
    let want = if exact.is_some() { STOP } else { &c.want };
    let same = |(k, got): (usize, &&str)| **got == *want || k == 0 && exact == Some(*got);
    let line = || {
        let [rust, run, compiled] = got;
        let (function, python, want) = (&c.function, &c.python, &c.want);
        format!("{function}({python}): CPython {want}, Rust {rust}, Ruchy {run}, Ruchy's Rust {compiled}")
    };
    (!got.iter().enumerate().all(same)).then(line)
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn cpython_rust_and_ruchy_give_one_answer() {
    let (ruchy, dir, seed) = (ruchy5(), scratch("ruchy5-parity"), seed());
    println!("XPILE_SEED={seed}");
    let lanes = Lanes::new(&ruchy, &dir, seed);
    let found = lanes.differences(&ruchy, &dir);
    let past = lanes
        .calls
        .iter()
        .filter(|c| c.want.starts_with(PAST))
        .count();
    println!(
        "parity: programs {}, calls {}, past 64 bits {past}, other differences {}",
        lanes.rust.len(),
        lanes.calls.len(),
        found.len()
    );
    assert!(found.is_empty(), "XPILE_SEED={seed}: {found:#?}");
    assert!(past > 0, "the known difference is not met");
}

/// The rule for `past` above is the whole written list: a second row needs a
/// second rule here.
#[test]
fn the_written_list_has_the_one_known_difference() {
    let file = format!("{TESTS}/../../../book/src/reference/ruchy5.md");
    let page = std::fs::read_to_string(file).expect("the page");
    let list = page.split_once("## Known differences").expect("the list").1;
    let list = list.split("\n## ").next().unwrap_or_default();
    let rows: Vec<&str> = list.lines().filter(|l| l.starts_with("- ")).collect();
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert!(rows[0].contains("outside 64 bits"), "{rows:#?}");
}

/// The comparison sees a wrong rounding, a dropped overflow check and a swapped
/// operand, each planted in the texts that xpile or Ruchy writes.
#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn planted_faults_are_differences() {
    let (ruchy, dir) = (ruchy5(), scratch("ruchy5-parity-planted"));
    let lanes = Lanes::new(&ruchy, &dir, 1);
    let wrong = |lane: &str, function: &str, from: &str, to: &str| {
        let calls: Vec<Call> = lanes
            .calls
            .iter()
            .filter(|c| c.function == function)
            .cloned()
            .collect();
        let program = calls[0].program;
        let mut one = Lanes {
            calls,
            rust: lanes.rust.clone(),
            ruchy: lanes.ruchy.clone(),
            compiled: lanes.compiled.clone(),
        };
        assert_eq!(
            one.differences(&ruchy, &dir),
            Vec::<String>::new(),
            "before the fault"
        );
        let text = match lane {
            "Rust" => &mut one.rust[program],
            "Ruchy" => &mut one.ruchy[program],
            _ => &mut one.compiled[program],
        };
        assert_eq!(
            text.matches(from).count(),
            1,
            "{lane} {function}: {from} in {text}"
        );
        *text = text.replace(from, to);
        if lane == "Ruchy" {
            let file = dir.join("planted.ruchy");
            std::fs::write(&file, with_main(&one.ruchy[program], &one.calls[0])).expect("write");
            one.compiled[program] = run(Command::new(&ruchy).arg("transpile").arg(&file));
        }
        let found = one.differences(&ruchy, &dir);
        println!(
            "planted in {lane}: {from} -> {to}: {} of {} calls differ",
            found.len(),
            one.calls.len()
        );
        assert!(
            !found.is_empty(),
            "{lane} {function}: the fault is not seen"
        );
    };
    // A wrong rounding: through 32 bits.
    wrong("Rust", "float_times", "x * y", "f64::from((x * y) as f32)");
    wrong(
        "Ruchy",
        "float_times",
        "x * y",
        "f32_to_f64 (f64_to_f32 (x * y))",
    );
    // A dropped overflow check.
    wrong(
        "Rust",
        "plus",
        "(a).checked_add(b)",
        "Some((a).wrapping_add(b))",
    );
    wrong(
        "Ruchy's Rust",
        "plus",
        "r0.checked_add(r1)",
        "Some(r0.wrapping_add(r1))",
    );
    // Swapped operands.
    wrong("Rust", "minus", "(a).checked_sub(b)", "(b).checked_sub(a)");
    wrong("Ruchy", "minus", "a - b", "b - a");
}

/// `pairs.txt` holds Python and, after `===`, Ruchy written by hand. Ruchy's one
/// typed form of both is the same text; a changed Ruchy text has another.
#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.21.0 in XPILE_RUCHY5"]
fn each_pair_has_one_typed_form() {
    let (ruchy, dir) = (ruchy5(), scratch("ruchy5-pairs"));
    let form = |name: String, text: &str| {
        let file = dir.join(name);
        std::fs::write(&file, text).expect("write Ruchy");
        run(Command::new(&ruchy).arg("ir").arg(&file))
    };
    let pairs = std::fs::read_to_string(data("pairs.txt")).expect("pairs");
    let pairs: Vec<&str> = pairs.split("---\n").collect();
    assert!(pairs.len() >= 6, "pairs.txt holds {} pairs", pairs.len());
    for (i, pair) in pairs.iter().enumerate() {
        let (python, hand) = pair.split_once("===\n").expect("a pair");
        let file = dir.join(format!("p{i}.py"));
        std::fs::write(&file, python).expect("write Python");
        let mut xpile = Command::new(env!("CARGO_BIN_EXE_xpile"));
        let written = run(xpile.args(["transpile", "--target", "ruchy5"]).arg(&file));
        let hand_form = form(format!("hand{i}.ruchy"), hand);
        assert_eq!(
            form(format!("p{i}.ruchy"), &written),
            hand_form,
            "{written}"
        );
        let changed = hand.replacen(" < ", " <= ", 1).replacen(" + ", " - ", 1);
        let changed = changed.replacen(" > ", " >= ", 1);
        assert_ne!(changed, hand, "pair {i} has nothing to change");
        assert_ne!(form(format!("changed{i}.ruchy"), &changed), hand_form);
    }
    println!("pairs with one form: {}", pairs.len());
}

#[test]
fn a_wrong_answer_of_any_program_is_a_difference() {
    let row = |want: &str| call(&format!("0\tf\tint\tint\t1\t1i64\t1\t{want}"));
    for (want, got, same) in [
        ("3", ["3", "3", "3"], true),
        ("3", ["4", "3", "3"], false),
        ("3", ["3", "4", "3"], false),
        ("3", ["3", "3", "4"], false),
        ("3", ["3", STOP, "3"], false),
        (STOP, [STOP, STOP, STOP], true),
        (STOP, [STOP, "0", STOP], false),
        ("past 7", [STOP, STOP, STOP], true),
        ("past 7", ["7", STOP, STOP], true),
        ("past 7", ["-9", STOP, STOP], false),
        ("past 7", ["7", "7", STOP], false),
        ("past 7", [STOP, STOP, "-9"], false),
    ] {
        let found = difference(&row(want), got);
        assert_eq!(found.is_none(), same, "{want} {got:?}");
    }
    assert_ne!(text("float", "0.0"), text("float", "-0.0"));
}

/// A job that no longer runs these tests must not stay green.
#[test]
fn the_required_job_runs_the_tests_that_need_ruchy() {
    let file = format!("{TESTS}/../../../.github/workflows/ci.yml");
    let ci: serde_yaml::Value =
        serde_yaml::from_str(&std::fs::read_to_string(file).expect("ci.yml")).expect("YAML");
    let job = &ci["jobs"]["workspace-test"];
    let steps = job["steps"].as_sequence().expect("steps").iter();
    let runs: Vec<&str> = steps.filter_map(|s| s["run"].as_str()).collect();
    let step = runs.iter().find(|r| r.contains("--test ruchy5_parity"));
    let step = step.expect("workspace-test runs the parity test");
    for word in [
        "--test ruchy5_accept",
        "--test ruchy5_self_check",
        "--ignored",
    ] {
        assert!(step.contains(word), "{word} is not in {step}");
    }
    let install = "cargo install ruchy --locked --version 5.21.0";
    assert!(runs.iter().any(|r| r.contains(install)), "{install}");
    assert!(job["continue-on-error"].is_null(), "the job may not fail");
}
