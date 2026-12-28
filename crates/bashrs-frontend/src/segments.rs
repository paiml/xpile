//! The command-position SEGMENT stream of a `for`/`while`/`until`/`if`
//! block or of a `case`-arm body.

use crate::block::refuse_trailing_content;
use crate::keywords::first_word;
use crate::lex::{is_blank, split_code, trim_blanks};
use xpile_frontend::FrontendError;

/// A `done` / `fi` that starts `segment`, and the text after it, glued or not.
pub(crate) fn block_closer(segment: &str) -> Option<(&str, &str)> {
    let end = segment.find(|c: char| is_blank(c) || "|&<>".contains(c));
    let (word, after) = segment.split_at(end.unwrap_or(segment.len()));
    matches!(word, "done" | "fi").then(|| (word, after.trim_start_matches(is_blank)))
}

/// The text of `line` after the closer `s`, a slice of it, to be lowered next.
/// Refuses what cannot follow a command.
pub(crate) fn after_closer<'a>(line: &'a str, s: &str) -> Result<&'a str, FrontendError> {
    let end = s.as_ptr() as usize - line.as_ptr() as usize + s.len();
    let after = trim_blanks(&line[end..]);
    let rest = trim_blanks(after.strip_prefix(';').unwrap_or(after));
    if rest.starts_with([';', '&', '|']) {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{rest}` cannot follow `{s};`; refusing"
        )));
    }
    Ok(rest)
}

/// The segments of one line: split on `;`, with a leading `do`/`then`/`else`
/// that carries an inline first command split from it. They end at a `;` that
/// ends no command, which is an error unless the block is closed before it.
fn line_segments(line: &str) -> (Vec<&str>, Result<(), FrontendError>) {
    let mut segs: Vec<&str> = Vec::new();
    let mut pieces = split_code(line, &[';']);
    let last = trim_blanks(pieces.pop().unwrap_or(""));
    for raw in pieces {
        let s = trim_blanks(raw);
        if s.is_empty() || matches!(s, "do" | "then" | "else") {
            let stray = FrontendError::Parse(format!(
                "bashrs-frontend: a `;` that ends no command in `{line}` — a stray `;` or \
                 `;;`, or the arm of a `case` nested in a loop/if body (`case` is top-level \
                 only); refusing"
            ));
            return (segs, Err(stray));
        }
        push_segment(&mut segs, s);
    }
    if !last.is_empty() {
        push_segment(&mut segs, last);
    }
    (segs, Ok(()))
}

/// Normalise a leading block-body keyword (`do`/`then`/`else`) carrying an
/// inline first body command into `<kw>`, `<rest>` — the rest may itself be a
/// nested block header or a flat command, handled uniformly by the recursive
/// parser.
fn push_segment<'a>(segs: &mut Vec<&'a str>, s: &'a str) {
    let fw = first_word(s);
    if matches!(fw, "do" | "then" | "else") && s != fw {
        segs.push(fw);
        segs.push(trim_blanks(&s[fw.len()..]));
    } else {
        segs.push(s);
    }
}

/// Push a segment and account for its depth effect; returns true if
/// this segment is the region-closing terminator (depth back to 0).
/// Block OPENERS `for`/`while`/`until`/`if` push depth; CLOSERS
/// `done` (loop) / `fi` (if) pop it. `do`/`then`/`else` are
/// depth-neutral mid-block keywords.
fn account(segs: &mut Vec<String>, depth: &mut i32, s: &str) -> bool {
    segs.push(s.to_string());
    match first_word(s) {
        "for" | "while" | "until" | "if" => {
            *depth += 1;
            false
        }
        "done" | "fi" => {
            *depth -= 1;
            *depth == 0
        }
        _ => false,
    }
}

/// PMAT-1268/1276: parse a POSIX `for`/`while`/`until` loop beginning
/// at `lines[start]` (lines are pre-trimmed). Returns the built
/// `Stmt::ShellLoop` and the index of the line AFTER the matching
/// `done`.
///
/// SLICE SCOPE (honest boundary):
///   - `for VAR in ITEMS; do FLAT-BODY done` (PMAT-1268).
///   - `while COND; do FLAT-BODY done` / `until COND; do … done`
///     (PMAT-1276) — COND is captured verbatim as an opaque
///     `Expr::LitStr` (see `parse_loop_header`); the `[ … ]` test is
///     NOT modelled structurally.
///
/// Both dialects require a FLAT body (Cmd / Pipeline / ShellAssign).
/// NESTED control-flow inside the body (another loop, or `if`/`case`)
/// is REFUSED, as are trailing constructs after `done` (redirects,
/// `&`, chained commands). `if`/`case` headers themselves are still
/// refused by the caller. The structural `;`/newline split of the loop
/// skeleton reads quotes, escapes and expansions through [`crate::lex`].
/// PMAT-1281: collect ONE loop region — from the header line `start`
/// through its depth-matched `done` — into a command-position SEGMENT
/// stream, and return it with the closer's line index and the text after it.
///
/// The region's lines are split on `;` (the same loop-scoped `;`
/// handling the pre-1281 flat parser used — the TOP level stays
/// line-based, so top-level `;`-as-literal and quoted `;` are
/// unaffected). A leading `do` carrying an inline first body command
/// (`do echo $i`, or even `do for j …`) is normalised into a standalone
/// `do` segment followed by its remainder, so `parse_loop_at` /
/// `parse_segment_seq` see a keyword-at-front stream and handle
/// arbitrarily NESTED loops by recursion. Depth tracks
/// `for`/`while`/`until` openers (+1) against `done` (-1); the region
/// ends when depth returns to 0.
pub(crate) fn collect_block_region<'a>(
    lines: &[&'a str],
    start: usize,
) -> Result<(Vec<String>, usize, &'a str), FrontendError> {
    let mut segs: Vec<String> = Vec::new();
    let mut depth: i32 = 0;
    for (li, &line) in lines.iter().enumerate().skip(start) {
        let (of_line, rest) = line_segments(line);
        for s in of_line {
            refuse_trailing_content(s)?;
            if account(&mut segs, &mut depth, s) {
                return Ok((segs, li, after_closer(line, s)?));
            }
        }
        rest?;
    }
    let (kind, term) = if first_word(lines[start]) == "if" {
        ("if", "fi")
    } else {
        ("loop", "done")
    };
    Err(FrontendError::Parse(format!(
        "bashrs-frontend: unterminated `{}` block starting at `{}` — no matching `{term}`",
        kind, lines[start]
    )))
}

/// PMAT-1285: build the command-position segment stream for a piece of
/// shell TEXT (a `case`-arm body) — split on `;` and newline, drop
/// blank lines, normalise a leading `do`/`then`/`else`
/// carrying an inline first command. Shares `line_segments` with
/// `collect_block_region` (minus the depth bookkeeping), so an arm body
/// feeds the same recursive `parse_segment_seq` and can therefore carry
/// a nested loop / conditional.
pub(crate) fn segments_of(text: &str) -> Result<Vec<String>, FrontendError> {
    let mut segs = Vec::new();
    for (of_line, rest) in text.lines().map(line_segments) {
        rest?;
        segs.extend(of_line.into_iter().map(str::to_string));
    }
    Ok(segs)
}
