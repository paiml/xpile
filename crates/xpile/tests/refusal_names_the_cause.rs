//! A refusal names what it refuses (#2127): the change that two names of one
//! object cannot share (PMAT-1008), and the string method that no target has.

use std::process::Command;

/// `None` if xpile accepts the program, or else the text of the refusal.
fn refusal(name: &str, target: &str, python: &str) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("xpile-names-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("make a directory");
    let source = dir.join(format!("{name}_{target}.py"));
    std::fs::write(&source, python).expect("write the program");
    let out = Command::new(env!("CARGO_BIN_EXE_xpile"))
        .arg("transpile")
        .arg(&source)
        .args(["--target", target])
        .output()
        .expect("run xpile");
    std::fs::remove_file(&source).ok();
    (!out.status.success()).then(|| String::from_utf8_lossy(&out.stderr).into_owned())
}

const CLASS: &str = "\
class Box:
    def __init__(self, n: int) -> None:
        self.n = n
        self.items: list[int] = [n]
    def grow(self) -> None:
        self.n += 1
";

/// What makes the object, what changes it, and how the refusal shows the change.
const CHANGES: &[(&str, &str, &str)] = &[
    ("[1, 2]", "b.append(3)", "`b.append(...)`"),
    ("[1, 2]", "a.append(3)", "`a.append(...)`"),
    ("[1, 2]", "b.reverse()", "`b.reverse()`"),
    ("[1, 2]", "x = b.pop()", "`b.pop()`"),
    ("[1, 2]", "b[0] = 9", "`b[...] = ...`"),
    ("[1, 2]", "b[0] += 9", "`b[...] += ...`"),
    ("[1, 2]", "del b[0]", "`del b[...]`"),
    ("[[1], [2]]", "b[0].append(3)", "`b[...].append(...)`"),
    ("{1: 2}", "b[3] = 4", "`b[...] = ...`"),
    ("{1: 2}", "b.update({3: 4})", "`b.update(...)`"),
    ("{1, 2}", "b.add(3)", "`b.add(...)`"),
    ("Box(1)", "b.n = 3", "`b.n = ...`"),
    ("Box(1)", "b.grow()", "`b.grow()`"),
    ("Box(1)", "b.items.append(3)", "`b.items.append(...)`"),
    (
        "[1, 2]",
        "if len(a) > 1:\n        b.append(3)",
        "`b.append(...)`",
    ),
    (
        "[1, 2]",
        "for i in range(2):\n        b.append(i)",
        "`b.append(...)`",
    ),
];

#[test]
fn an_aliased_change_is_refused_by_its_names_and_its_statement() {
    for (i, (value, change, shown)) in CHANGES.iter().enumerate() {
        let python = format!(
            "{CLASS}def main() -> None:\n    a = {value}\n    b = a\n    {change}\n    \
             print(len([a]), len([b]))\n"
        );
        let why = refusal(&format!("alias{i}"), "rust", &python)
            .unwrap_or_else(|| panic!("`{change}` is accepted"));
        for needle in [*shown, "`a`", "`b`", "`main`"] {
            assert!(why.contains(needle), "`{change}`: no {needle} in\n{why}");
        }
    }
}

/// Without the second name, or with a copy, the same changes are accepted.
#[test]
fn a_change_of_one_name_is_accepted() {
    for (i, (value, change, _)) in CHANGES.iter().enumerate() {
        let python =
            format!("{CLASS}def main() -> None:\n    a = {value}\n    b = {value}\n    {change}\n    print(len([a]), len([b]))\n");
        let why = refusal(&format!("own{i}"), "rust", &python);
        assert!(why.is_none(), "`{change}`: {}", why.unwrap_or_default());
    }
}

#[test]
fn a_string_method_that_is_not_supported_is_refused_by_name() {
    for method in [
        "casefold",
        "encode",
        "format",
        "isdecimal",
        "isidentifier",
        "isprintable",
        "istitle",
    ] {
        let python = format!("def main() -> None:\n    s = \"Ab\"\n    print(s.{method}())\n");
        for target in ["rust", "ruchy", "wasm"] {
            let why = refusal(method, target, &python)
                .unwrap_or_else(|| panic!("{target} accepts `{method}`"));
            assert!(
                why.contains(&format!("`.{method}(...)`")),
                "{target}, `{method}`:\n{why}"
            );
        }
    }
}
