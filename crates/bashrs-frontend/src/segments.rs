//! The command-position SEGMENT stream of a `for`/`while`/`until`/`if`
//! block or of a `case`-arm body.

use crate::block::refuse_trailing_content;
use crate::keywords::first_word;
use xpile_frontend::FrontendError;

/// A `done` / `fi` that starts `segment`, and the text after it, glued or not.
pub(crate) fn block_closer(segment: &str) -> Option<(&str, &str)> {
    let end = segment.find(|c: char| c.is_whitespace() || "|&<>".contains(c));
    let (word, after) = segment.split_at(end.unwrap_or(segment.len()));
    matches!(word, "done" | "fi").then(|| (word, after.trim_start()))
}

/// Whether a `;` after `piece` is escaped or in `${...}`: no command ends there.
fn cuts_a_word(piece: &str) -> bool {
    let escaped = |s: &str| (s.len() - s.trim_end_matches('\\').len()) % 2 == 1;
    let open = piece.char_indices().fold(0u32, |open, (i, c)| match c {
        '{' if piece[..i].ends_with('$') => open + 1,
        '}' if !escaped(&piece[..i]) => open.saturating_sub(1),
        _ => open,
    });
    escaped(piece) || open > 0
}

/// The text of `line` after the closer `s`, a slice of it, to be lowered
/// next. Refuses what cannot be lowered; quotes are not read for a comment.
fn after_closer<'a>(line: &'a str, s: &str) -> Result<&'a str, FrontendError> {
    let end = s.as_ptr() as usize - line.as_ptr() as usize + s.len();
    let (head, after) = line.split_at(end);
    let after = after.trim_start();
    let rest = after.strip_prefix(';').unwrap_or(after).trim_start();
    if rest.starts_with([';', '&', '|']) {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{rest}` cannot follow `{s};`; refusing"
        )));
    }
    let commented = head
        .match_indices('#')
        .any(|(i, _)| head[..i].ends_with(|c: char| c.is_whitespace() || "|&;()<>".contains(c)));
    if !rest.is_empty() && !rest.starts_with('#') && commented {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{s}` may be inside a comment in `{line}`; refusing"
        )));
    }
    Ok(rest)
}

/// The segments of one physical line: split on `;`, blank / comment
/// pieces dropped, a leading `do`/`then`/`else` carrying an inline first
/// command split from it.
fn line_segments(line: &str) -> Result<Vec<&str>, FrontendError> {
    let mut segs: Vec<&str> = Vec::new();
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return Ok(segs);
    }
    for raw in line.split_inclusive(';') {
        let s = raw.trim_end_matches(';').trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if raw.strip_suffix(';').is_some_and(cuts_a_word) {
            return Err(FrontendError::Parse(format!(
                "bashrs-frontend: a `;` inside a word splits `{line}`; refusing"
            )));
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
    Ok(segs)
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
        for mut s in line_segments(line)? {
            // `done # note`: the closer counts, the rest is a comment.
            let noted = block_closer(s).filter(|(kw, after)| {
                let head = line.split('#').next().unwrap_or(line);
                let plain = !head.contains(['\\', '\'', '"', '`', '{']);
                after.starts_with('#') && plain && head.trim_end().ends_with(kw)
            });
            s = noted.map_or(s, |(kw, _)| kw);
            refuse_trailing_content(s)?;
            if account(&mut segs, &mut depth, s) {
                return Ok((segs, li, after_closer(line, s)?));
            }
            if noted.is_some() {
                break;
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
pub(crate) fn segments_of(text: &str) -> Result<Vec<String>, FrontendError> {
    let lines: Result<Vec<_>, _> = text.lines().map(line_segments).collect();
    Ok(lines?.concat().into_iter().map(str::to_string).collect())
}
