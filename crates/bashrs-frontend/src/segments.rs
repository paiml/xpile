//! The command-position SEGMENT stream of a `for`/`while`/`until`/`if`
//! block or of a `case`-arm body.

use crate::keywords::first_word;
use xpile_frontend::FrontendError;

/// The segments of one physical line: split on `;`, blank / comment
/// pieces dropped, a leading `do`/`then`/`else` carrying an inline first
/// command split from it.
fn line_segments(line: &str) -> Vec<&str> {
    let mut segs: Vec<&str> = Vec::new();
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return segs;
    }
    for raw in line.split(';') {
        let s = raw.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        // Normalise a leading block-body keyword (`do`/`then`/`else`)
        // carrying an inline first body command into `<kw>`,
        // `<rest>` — the rest may itself be a nested block header or
        // a flat command, handled uniformly by the recursive parser.
        let fw = first_word(s);
        if matches!(fw, "do" | "then" | "else") && s != fw {
            segs.push(fw);
            let rest = s[fw.len()..].trim();
            if !rest.is_empty() {
                segs.push(rest);
            }
        } else {
            segs.push(s);
        }
    }
    segs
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
/// skeleton is not quoting-aware — a `;` inside a quoted item /
/// condition mis-splits, but that degrades to a tokenizer error
/// (unbalanced quote) and thus a clean REFUSE, never a silent shred.
/// PMAT-1281: collect ONE loop region — from the header line `start`
/// through its depth-matched `done` — into a command-position SEGMENT
/// stream, and return that stream plus the index of the LINE just past
/// the matching `done`.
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
///
/// Note (pre-existing edge, unchanged): if the matching `done` sits
/// mid-line with content after it on the same physical line
/// (`… done; echo after`), that trailing content is not collected —
/// the caller resumes at the next line. This matched the pre-1281
/// single-`done` behaviour.
pub(crate) fn collect_block_region(
    lines: &[&str],
    start: usize,
) -> Result<(Vec<String>, usize), FrontendError> {
    let mut segs: Vec<String> = Vec::new();
    let mut depth: i32 = 0;
    for (li, line) in lines.iter().enumerate().skip(start) {
        for s in line_segments(line) {
            if account(&mut segs, &mut depth, s) {
                return Ok((segs, li + 1));
            }
        }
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
/// blank / comment segments, normalise a leading `do`/`then`/`else`
/// carrying an inline first command. Shares `line_segments` with
/// `collect_block_region` (minus the depth bookkeeping), so an arm body
/// feeds the same recursive `parse_segment_seq` and can therefore carry
/// a nested loop / conditional.
pub(crate) fn segments_of(text: &str) -> Vec<String> {
    text.lines()
        .flat_map(line_segments)
        .map(str::to_string)
        .collect()
}
