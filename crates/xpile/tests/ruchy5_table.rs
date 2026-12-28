//! Runs every row of `book/src/reference/ruchy5.md`: the Python of the row is
//! written as the Ruchy 5 of the row, or refused in the words of the row.

#[allow(dead_code)]
mod ruchy5_support;

use ruchy5_support::{scratch, TESTS};
use std::process::Command;

struct Row {
    signature: String,
    python: String,
    refused: bool,
    /// The body that is written, or words of the refusal.
    ruchy: String,
}

/// The code in a cell; `<br>` ends a line and `\|` is a bar.
fn code(cell: &str) -> String {
    let lines = cell.split("<br>").map(|line| {
        let inner = line.trim().strip_prefix('`');
        let inner = inner.and_then(|l| l.strip_suffix('`'));
        inner.unwrap_or_else(|| panic!("not code: {cell}"))
    });
    lines.collect::<Vec<_>>().join("\n").replace("\\|", "|")
}

fn rows(page: &str) -> Vec<Row> {
    let table = page.lines().filter(|l| l.starts_with("| `"));
    let row = |line: &str| {
        let line = line.replace("\\|", "\0");
        let cells: Vec<String> = line.split('|').map(|c| c.replace('\0', "\\|")).collect();
        let [_, signature, python, ruchy, _notes, _] = &cells[..] else {
            panic!("not four columns: {line}");
        };
        let words = ruchy.trim().strip_prefix("refused: ");
        Row {
            signature: code(signature),
            python: code(python),
            refused: words.is_some(),
            ruchy: words.map_or_else(|| code(ruchy), str::to_string),
        }
    };
    table.map(row).collect()
}

fn page() -> String {
    let file = format!("{TESTS}/../../../book/src/reference/ruchy5.md");
    std::fs::read_to_string(file).expect("the page")
}

fn indented(text: &str, by: &str) -> String {
    text.lines().map(|l| format!("{by}{l}\n")).collect()
}

#[test]
fn every_row_is_what_xpile_does() {
    let dir = scratch("ruchy5-table");
    let mut wrong = Vec::new();
    for (k, row) in rows(&page()).iter().enumerate() {
        let source = format!("def f{}:\n{}", row.signature, indented(&row.python, "    "));
        let file = dir.join(format!("row{k}.py"));
        std::fs::write(&file, &source).expect("write row");
        let mut xpile = Command::new(env!("CARGO_BIN_EXE_xpile"));
        xpile.args(["transpile", "--target", "ruchy5"]).arg(&file);
        let out = xpile.output().expect("run xpile");
        let (text, why) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        let holds = if row.refused {
            out.status.code() == Some(1) && text.is_empty() && why.contains(&row.ruchy)
        } else {
            // The helpers stand before `f`.
            let f = text.split_once("\ndef f ").map_or(&*text, |t| t.1);
            let body = f.split_once(":=\n").map(|t| t.1);
            out.status.success() && body == Some(&indented(&row.ruchy, "  "))
        };
        if !holds {
            wrong.push(format!("{source}wanted {}\ngot {text}{why}", row.ruchy));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// The page names each of these, as paiml/xpile#2494 asks.
#[test]
fn the_page_has_the_rows_that_were_asked_for() {
    let page = page();
    for topic in [
        "**Early `return`:**",
        "**`break`:**",
        "**A growing list:**",
        "**Negative index:**",
        "**Overflow:**",
        "**NaN:**",
        "**Division by zero**",
    ] {
        let line = page.lines().find(|l| l.contains(topic)).expect(topic);
        assert_eq!(rows(line).len(), 1, "{topic} is in a row");
    }
    let all = rows(&page);
    let refused = all.iter().filter(|r| r.refused).count();
    println!("rows: written {}, refused {refused}", all.len() - refused);
    let lines = page.lines().filter(|l| l.starts_with('|')).count();
    // Each of the three tables has two lines that are no row.
    assert_eq!(all.len(), lines - 6, "a line of a table is not read");
}
