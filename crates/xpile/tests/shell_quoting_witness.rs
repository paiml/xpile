//! Quotes, escapes, expansions and comments hide syntax from the shell
//! frontend exactly as they do from `sh` (#2476, #2455).
//!
//! An accepted script must print, and exit, as its source does under `sh`, and
//! emitting it again must change nothing. Everything else is refused by name.

use std::path::Path;
use std::process::{Command, Output};

fn sh(script: &str) -> Output {
    let args = ["10", "sh", "-c", script];
    Command::new("timeout").args(args).output().expect("run sh")
}

fn transpile(dir: &Path, source: &str) -> Output {
    std::fs::create_dir_all(dir).expect("scratch dir");
    let path = dir.join("script.sh");
    std::fs::write(&path, source).expect("write script");
    Command::new(env!("CARGO_BIN_EXE_xpile"))
        .arg("transpile")
        .arg(&path)
        .args(["--target", "shell"])
        .output()
        .expect("run xpile")
}

fn scratch(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("shell_quoting_{name}"))
}

/// Every source runs, and what it prints is not empty, so that two failures
/// cannot pass for agreement.
const SAME: &[&str] = &[
    // Comments.
    "echo a # x | echo RUN",
    "# c \\\necho hi",
    "for i in 1; do\necho $i # x; echo NO\ndone",
    "if true; then echo a # x; echo b\nfi",
    "echo a;echo b # c;echo d",
    "echo a#b '#' \\# \"#\"",
    "x=#abc\necho \"$x\"",
    // `;`, `|` and `)` that are not syntax.
    "if [ \"x;#\" = y ]; then echo A; else echo B; fi",
    "while [ \"$i\" != \";done\" ]; do i=\";done\"; done; echo $i",
    "for i in \"a;b\" c; do echo $i; done",
    "for i in 1; do\necho ${x:- '}' ;y}\ndone",
    "for i in 1; do\necho '${'; echo b\ndone",
    "for i in 1; do\necho \\${; echo b\ndone",
    "echo \"a|b\" | cat",
    "echo a\\|b",
    "echo ${x:-|}",
    "echo $(echo \")\")",
    "echo \"$(echo \")\")\"",
    // `case`.
    "case a in a) echo x\\;; esac",
    "case a in \"a)\") echo no ;; a) echo yes ;; esac",
    "case a in a) echo \";;\" ;; esac",
    "case \"a b\" in \"a b\") echo q ;; esac",
    "case a in a) echo esac ;; esac",
    "case a in (a) echo p ;; esac",
    "case a in a) echo last\nesac",
    // Words.
    "echo a\\\"b \\\"c",
    "echo a\\  b",
    "echo a\\ \necho b",
    "echo ${x:-\"a  b\"} \"${x:-\"q\"}\"",
    "echo \"a \\\nb\"",
    "echo \"a\">/dev/stdout",
    "echo a\u{a0}b",
    "echo a\\",
];

#[test]
fn accepted_scripts_run_as_their_source_does() {
    let dir = scratch("same");
    for source in SAME {
        let want = sh(source);
        assert!(want.status.success() && !want.stdout.is_empty(), "{source}");
        let out = transpile(&dir, source);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{source:?}: {err}");
        let emitted = String::from_utf8(out.stdout).expect("utf-8");
        let got = sh(&emitted);
        assert_eq!(got.stdout, want.stdout, "{source:?} became {emitted}");
        assert_eq!(got.status.code(), want.status.code(), "{source:?}");
        let again = transpile(&dir, &emitted);
        assert_eq!(String::from_utf8_lossy(&again.stdout), emitted);
    }
}

/// What the frontend cannot hold, and what the refusal says.
const REFUSED: &[(&str, &str)] = &[
    // One word to the shell; split in two before #2476.
    ("echo \"a\"#b", "adjacent"),
    ("echo \"a\"b", "adjacent"),
    ("echo 'a'\"b\"", "adjacent"),
    ("echo $(echo a)b", "adjacent"),
    ("echo `echo a`b", "adjacent"),
    ("echo $((1+2))x", "adjacent"),
    ("echo a\\>\"b\"", "adjacent"),
    ("x=\"q\"#r", "adjacent"),
    // `x= ls` runs `ls` with an empty `x`; it does not assign `ls`.
    ("x= ls", "VAR=val"),
    // A `\` inside backticks is read twice, inside `$(…)` once.
    ("echo `echo \\\\$x`", "inside backticks"),
    // Regions over several lines.
    ("for i in 1; do\necho ${x:-a\nb;c}\ndone", "spans lines"),
    ("echo 'a \\\nb'", "spans lines"),
    ("if [ \"a\nb\" = c ]; then echo x; fi", "spans lines"),
    // Not valid shell.
    ("echo \"$((1 + (2))\"", "arithmetic expansion"),
    (
        "if [ $((1+(2)) = 3 ]; then echo a; fi",
        "arithmetic expansion",
    ),
    ("case a in $((1+(2))) echo a ;; esac", "unterminated `case`"),
    ("for i in 1; do\necho a ;;\ndone", "ends no command"),
    ("case a in a||b) echo x ;; esac", "malformed pattern"),
    ("case a in a) ;; ;; esac", "case"),
];

#[test]
fn what_cannot_be_held_is_refused_by_name() {
    let dir = scratch("refused");
    for (source, reason) in REFUSED {
        let out = transpile(&dir, source);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{source:?} was accepted");
        assert!(err.contains(reason), "{source:?}: {err}");
    }
}
