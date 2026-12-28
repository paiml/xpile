//! `a / b` over two ints is the quotient rounded once, as in CPython: for all
//! edge values, and for random ones. The seed is printed; `XPILE_SEED=<seed>`
//! runs it again.

use std::path::PathBuf;
use std::process::Command;

const PROGRAM: &str = "\
def by(a: int, b: int) -> float:
    return a / b


def by_len(a: int, xs: list[int]) -> float:
    return a / len(xs)


def rounded_first(a: int, b: int) -> float:
    return float(a) / float(b)
";

/// Prints `a, b, a / b, a / 3, float(a) / float(b)`, floats as bits or `stop`.
const EXPECTED: &str = "
import random, struct, sys
random.seed(int(sys.argv[1]))
MAX = 2**63 - 1
edges = [0, 1, 2, 3, 7, 10, 2**31, 2**52 + 1, 2**53 - 1, 2**53, 2**53 + 1, 2**53 + 3,
         2**54 + 2, 2**62 + 1, 3**39, MAX - 1, MAX]
edges += [-v for v in edges[1:]] + [-2**63]
pairs = [(a, b) for a in edges for b in edges]
def any_int():
    v = random.getrandbits(random.randint(1, 63))
    return random.choice([v, -v])
pairs += [(any_int(), any_int()) for _ in range(20000)]
# Near the middle of two floats, where a second rounding goes wrong.
for _ in range(20000):
    b = random.randint(3, 2**random.randint(2, 40))
    middle = 2 * random.randint(2**52, 2**53 - 1) + 1
    a = middle * b // 2**random.randint(1, 45) + random.randint(-1, 1)
    if abs(a) <= MAX:
        pairs.append((a, b))
def bits(f):
    try:
        return struct.pack('>d', f()).hex()
    except ZeroDivisionError:
        return 'stop'
for a, b in pairs:
    print(a, b, bits(lambda: a / b), bits(lambda: a / 3), bits(lambda: float(a) / float(b)))
";

const MAIN: &str = "
fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let bits = |f: &dyn Fn() -> f64| match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => format!(\"{:016x}\", v.to_bits()),
        Err(_) => \"stop\".to_string(),
    };
    for line in std::io::stdin().lines() {
        let line = line.unwrap();
        let v: Vec<i64> = line.split(' ').take(2).map(|v| v.parse().unwrap()).collect();
        let (a, b) = (v[0], v[1]);
        let (x, y) = (bits(&|| by(a, b)), bits(&|| by_len(a, vec![0, 0, 0])));
        println!(\"{a} {b} {x} {y} {}\", bits(&|| rounded_first(a, b)));
    }
}
";

fn run(command: &mut Command) -> String {
    let out = command.output().expect("the program starts");
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{command:?}: {errors}");
    String::from_utf8(out.stdout).expect("text")
}

fn seed() -> u64 {
    let now = std::time::UNIX_EPOCH.elapsed().expect("a clock").as_nanos() as u64;
    let given = std::env::var("XPILE_SEED").ok();
    given.map_or(now, |s| s.parse().expect("XPILE_SEED is a number"))
}

#[test]
fn an_int_quotient_is_rounded_once_as_in_cpython() {
    if Command::new("python3").arg("--version").output().is_err() {
        // `required_tools.rs` fails where python3 is required.
        eprintln!("skipped: no python3");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("int-true-division");
    std::fs::create_dir_all(&dir).expect("scratch");
    let (source, rust, program, table) = (
        dir.join("p.py"),
        dir.join("p.rs"),
        dir.join("p"),
        dir.join("table"),
    );
    std::fs::write(&source, PROGRAM).expect("write");
    let mut xpile = Command::new(env!("CARGO_BIN_EXE_xpile"));
    let written = run(xpile.args(["transpile", "--target", "rust"]).arg(&source));
    std::fs::write(&rust, written + MAIN).expect("write");
    let mut rustc = Command::new("rustc");
    rustc.args(["--edition", "2021", "-O", "-Awarnings", "-o"]);
    run(rustc.arg(&program).arg(&rust));

    let seed = seed();
    println!("XPILE_SEED={seed}");
    let want = run(Command::new("python3").args(["-c", EXPECTED, &seed.to_string()]));
    std::fs::write(&table, &want).expect("write");
    let got = run(Command::new(&program).stdin(std::fs::File::open(&table).expect("table")));
    let differ: Vec<_> = want
        .lines()
        .zip(got.lines())
        .filter(|(w, g)| w != g)
        .collect();
    assert_eq!(
        want.lines().count(),
        got.lines().count(),
        "XPILE_SEED={seed}"
    );
    let shown = &differ[..differ.len().min(10)];
    assert!(
        differ.is_empty(),
        "XPILE_SEED={seed}: {} differ: {shown:#?}",
        differ.len()
    );

    // Rounding the operands first is another function, so these arguments would
    // show it: the last column is `float(a) / float(b)`.
    let twice = |line: &&str| {
        let c: Vec<&str> = line.split(' ').collect();
        c[2] != c[4]
    };
    let shows = want.lines().filter(twice).count();
    println!(
        "{} pairs, {shows} show a second rounding",
        want.lines().count()
    );
    assert!(shows > 1000, "XPILE_SEED={seed}: only {shows}");
    let known = "9007199254740993 3 4325555555555556 ";
    let known = want.lines().any(|l| l.starts_with(known));
    assert!(known, "the pair of paiml/xpile#2494 is compared");
}
