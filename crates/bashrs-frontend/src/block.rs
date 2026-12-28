//! Loops and `if` conditionals: the headers, and the recursive descent
//! over the segment stream.

use crate::flat::lower_flat_line;
use crate::keywords::{control_flow_keyword, first_word};
use crate::lex::trim_blanks;
use crate::segments::{block_closer, collect_block_region};
use crate::tokenizer::{tokenize_line, RawToken};
use crate::words::{is_posix_identifier, lower_raw_token};
use xpile_frontend::FrontendError;
use xpile_meta_hir::{Expr, LoopKind, Stmt};

/// PMAT-1268: parse a `for VAR in ITEMS` header segment into its
/// loop variable and item `Expr`s. `header` is the command-position
/// segment BEFORE the `do` keyword (structural `;`/newline splitting
/// already stripped any `; do …` tail). Refuses — never shreds —
/// anything outside the slice-1 subset.
fn parse_for_header(header: &str) -> Result<(String, Vec<Expr>), FrontendError> {
    let tokens = tokenize_line(header)?;
    let mut it = tokens.iter();
    // tokens[0] must be the bareword `for` (the caller only reaches
    // here for a `for`-first line, but re-check defensively).
    match it.next() {
        Some(RawToken::Bare(w)) if w == "for" => {}
        _ => {
            return Err(FrontendError::Parse(format!(
                "bashrs-frontend: malformed `for` header `{header}` (expected `for`)"
            )));
        }
    }
    let var = match it.next() {
        Some(RawToken::Bare(v)) if is_posix_identifier(v) => v.clone(),
        other => {
            return Err(FrontendError::Parse(format!(
                "bashrs-frontend: `for` loop variable must be a POSIX identifier, \
                 got {other:?} in header `{header}`"
            )));
        }
    };
    match it.next() {
        Some(RawToken::Bare(w)) if w == "in" => {}
        None => {
            // `for x; do …` iterates the positional parameters
            // (`"$@"`). That's a distinct semantics we don't model
            // at slice 1 — refuse rather than guess an item list.
            return Err(FrontendError::Parse(format!(
                "bashrs-frontend: `for {var}` without an explicit `in <items>` iterates \
                 the positional parameters (`$@`) — unsupported at this slice; \
                 use `for {var} in <items>; do … done`"
            )));
        }
        other => {
            return Err(FrontendError::Parse(format!(
                "bashrs-frontend: expected `in` after `for {var}`, got {other:?}"
            )));
        }
    }
    let mut items: Vec<Expr> = Vec::new();
    for tok in it {
        // A stray `do` in the item list means the header was not
        // separated from `do` by `;` or a newline (invalid POSIX);
        // refuse rather than fold `do` into the item list.
        if let RawToken::Bare(w) = tok {
            if w == "do" {
                return Err(FrontendError::Parse(format!(
                    "bashrs-frontend: `for` header `{header}` is not separated from `do` \
                     by `;` or a newline; write `for {var} in …; do` or put `do` on its \
                     own line"
                )));
            }
        }
        items.push(lower_raw_token(tok)?);
    }
    Ok((var, items))
}

/// PMAT-1276: parse a loop HEADER segment (everything before `do`)
/// into its `LoopKind`, dispatching on the leading keyword.
///
///   * `for VAR in ITEMS` → `LoopKind::For` (via `parse_for_header`).
///   * `while COND` / `until COND` → `LoopKind::While`/`Until` whose
///     condition is captured VERBATIM as an opaque `Expr::LitStr`.
///     This matches the IR's documented v0.1.0 posture — the loop
///     condition is OPAQUE; the backend prints it back byte-for-byte
///     (`render_arg(LitStr(s)) == s`). We deliberately do NOT model
///     the `[ … ]` test structurally (that's the v0.2.0 real parser).
fn parse_loop_header(header: &str) -> Result<LoopKind, FrontendError> {
    match first_word(header) {
        "for" => {
            let (var, items) = parse_for_header(header)?;
            Ok(LoopKind::For { var, items })
        }
        kw @ ("while" | "until") => {
            // Condition = everything after the leading keyword, kept
            // verbatim as an opaque LitStr (round-trips through the
            // backend unchanged). `$VAR` refs inside stay literal in
            // the string; the shell expands them at run time.
            let cond_text = trim_blanks(
                header
                    .strip_prefix(kw)
                    .expect("first_word matched implies a prefix"),
            );
            if cond_text.is_empty() {
                return Err(FrontendError::Parse(format!(
                    "bashrs-frontend: `{kw}` loop has an empty condition; \
                     write `{kw} <cond>; do … done`"
                )));
            }
            let cond = Expr::LitStr(cond_text.to_string());
            Ok(if kw == "while" {
                LoopKind::While { cond }
            } else {
                LoopKind::Until { cond }
            })
        }
        other => Err(FrontendError::Parse(format!(
            "bashrs-frontend: unrecognized loop header keyword `{other}` in `{header}`"
        ))),
    }
}

/// PMAT-1268/1276/1281/1283: parse the control-flow BLOCK beginning at
/// line `start` — a `for`/`while`/`until` loop or an `if` conditional.
/// Collects the block region (depth-matched through its `done`/`fi`) and
/// parses it — including any NESTED blocks in the body — returning the
/// built `Stmt`, the terminator's LINE index and the line text after it.
pub(crate) fn parse_block<'a>(
    lines: &[&'a str],
    start: usize,
) -> Result<(Stmt, usize, &'a str), FrontendError> {
    let (segs, close_line, rest) = collect_block_region(lines, start)?;
    let (stmt, _seg_end) = if first_word(&segs[0]) == "if" {
        parse_if_at(&segs, 0)?
    } else {
        parse_loop_at(&segs, 0)?
    };
    Ok((stmt, close_line, rest))
}

/// PMAT-1281: parse a sequence of command-position segments (from
/// `flatten_to_segments`) into `Stmt`s by recursive descent, starting
/// at `pos`. When `in_loop` is true we are inside a `do … done` body:
/// a `done` segment terminates the sequence (its index + 1 is returned
/// so the caller resumes just past it); when false (top level) a stray
/// `done` is an error. Loop headers recurse into `parse_loop_at`, so
/// NESTING is handled to arbitrary depth (each loop consumes its own
/// matching `done`). `if`/`case` (and any stray control keyword) still
/// REFUSE — never shred.
pub(crate) fn parse_segment_seq<'a>(
    segs: &'a [String],
    pos: usize,
    terminators: &[&str],
) -> Result<(Vec<Stmt>, usize, Option<&'a str>), FrontendError> {
    let mut stmts: Vec<Stmt> = Vec::new();
    let mut i = pos;
    while i < segs.len() {
        let seg = &segs[i];
        let fw = first_word(seg);
        refuse_trailing_content(seg)?;
        // A terminator keyword ends this sequence; return WITHOUT
        // consuming it (the caller consumes / dispatches). For block
        // closers (`done`/`fi`) require no trailing content.
        if terminators.contains(&fw) {
            return Ok((stmts, i, Some(fw)));
        }
        let (stmt, next) = parse_segment_at(segs, i)?;
        stmts.extend(stmt);
        i = next;
    }
    if !terminators.is_empty() {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: unterminated block — reached end of input expecting one of \
             {terminators:?}"
        )));
    }
    Ok((stmts, i, None))
}

/// A block closer (`done`/`fi`) must be the whole segment.
pub(crate) fn refuse_trailing_content(seg: &str) -> Result<(), FrontendError> {
    if let Some((fw, _)) = block_closer(seg).filter(|(_, after)| !after.is_empty()) {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{fw}` has trailing content `{seg}` \
                     (redirects / chained commands after `{fw}` are not supported); \
                     refusing rather than dropping it"
        )));
    }
    Ok(())
}

/// The statement that starts at `segs[i]`, a segment that is not an
/// expected terminator, and the index just past it.
fn parse_segment_at(segs: &[String], i: usize) -> Result<(Option<Stmt>, usize), FrontendError> {
    let seg = &segs[i];
    let fw = first_word(seg);
    match fw {
        "for" | "while" | "until" => {
            let (loop_stmt, next) = parse_loop_at(segs, i)?;
            Ok((Some(loop_stmt), next))
        }
        "if" => {
            let (if_stmt, next) = parse_if_at(segs, i)?;
            Ok((Some(if_stmt), next))
        }
        "do" | "done" | "then" | "elif" | "else" | "fi" => {
            // A structural keyword that is NOT an expected terminator
            // here — a stray `done`/`fi`/`elif`/`else` with no open
            // block expecting it (well-formed loop/if/elif chains are
            // consumed by `parse_loop_at`/`parse_if_at`). Refuse —
            // never shred.
            Err(FrontendError::Parse(format!(
                "bashrs-frontend: stray shell keyword `{fw}` in `{seg}` — no open \
                     block expects it here; refusing rather than shredding into barewords"
            )))
        }
        "case" | "esac" => {
            // `case`/`esac` IS supported at TOP LEVEL (PMAT-1285); only
            // a `case` NESTED inside a loop/if body refuses — this
            // `;`-segment-split context would mangle the arm `;;`
            // terminators (v0.2.0 work).
            Err(FrontendError::Parse(format!(
                "bashrs-frontend: shell `case`/`esac` is top-level only — a `case` \
                     nested inside a loop/if body is not supported (the `;`-segment \
                     split would mangle arm `;;` terminators); refusing rather than \
                     shredding `{seg}` into barewords."
            )))
        }
        _ => Ok((lower_segment(seg)?, i + 1)),
    }
}

/// A segment whose first word is not a control keyword.
fn lower_segment(seg: &str) -> Result<Option<Stmt>, FrontendError> {
    // First word isn't a control keyword, but one can hide
    // AFTER a `&&`/`||`/`|` our `;`-only split didn't separate
    // (e.g. `echo a && if …`). Refuse rather than let
    // `lower_flat_line` shred it into barewords.
    if let Some(kw) = control_flow_keyword(seg) {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: shell control-flow keyword `{kw}` after a \
                         `&&`/`||`/`|` in `{seg}` — compound control-flow is not supported; \
                         refusing rather than shredding into barewords."
        )));
    }
    lower_flat_line(seg)
}

/// PMAT-1268/1276/1281: parse one loop whose header is `segs[start]`
/// (`for`/`while`/`until`). Expects `segs[start + 1]` to be the `do`
/// keyword; the body is parsed recursively (so a NESTED block is
/// handled) up to the matching `done`. Returns the `Stmt::ShellLoop`
/// and the index just past that `done`.
fn parse_loop_at(segs: &[String], start: usize) -> Result<(Stmt, usize), FrontendError> {
    let kw = first_word(&segs[start]);
    let kind = parse_loop_header(&segs[start])?;
    if start + 1 >= segs.len() || first_word(&segs[start + 1]) != "do" {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{kw}` loop header `{}` must be followed by `do`",
            &segs[start]
        )));
    }
    let (body, done_idx, _term) = parse_segment_seq(segs, start + 2, &["done"])?;
    Ok((Stmt::ShellLoop { kind, body }, done_idx + 1))
}

/// PMAT-1283: parse one `if COND; then … [else …] fi` conditional whose
/// header is `segs[start]` (`if COND`). The condition is captured
/// verbatim as an opaque `Expr::LitStr` (same posture as loop
/// conditions). The then/else bodies are parsed recursively — so a
/// NESTED loop / conditional in either branch is handled — and each
/// consumes up to its terminator. Returns the `Stmt::ShellIf` and the
/// index just past the matching `fi`.
fn parse_if_at(segs: &[String], start: usize) -> Result<(Stmt, usize), FrontendError> {
    // The opener is `if` (top of a chain) or `elif` (a recursive
    // continuation). PMAT-1284: `elif` is DESUGARED into a nested
    // `Stmt::ShellIf` living in the parent's `else_body`, so the whole
    // `if … elif … [else …] fi` chain shares one `Stmt::ShellIf` shape
    // (no new IR); the backend re-sugars a lone-`ShellIf` else-body back
    // to `elif`. The chain closes on a single `fi`.
    let opener = first_word(&segs[start]);
    debug_assert!(opener == "if" || opener == "elif");
    let cond = parse_if_condition(segs, start, opener)?;
    // then-body runs until `elif` / `else` / `fi`.
    let (then_body, t_idx, term) = parse_segment_seq(segs, start + 2, &["elif", "else", "fi"])?;
    let (else_body, next) = parse_if_tail(segs, t_idx, term, opener)?;
    Ok((
        Stmt::ShellIf {
            cond,
            then_body,
            else_body,
        },
        next,
    ))
}

/// The condition of the `if` / `elif` at `segs[start]`, which must be
/// followed by `then`.
fn parse_if_condition(segs: &[String], start: usize, opener: &str) -> Result<Expr, FrontendError> {
    let cond_text = trim_blanks(
        segs[start]
            .strip_prefix(opener)
            .expect("caller dispatched on the opener keyword"),
    );
    if cond_text.is_empty() {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{opener}` has an empty condition; write \
             `{opener} <cond>; then …`"
        )));
    }
    let cond = Expr::LitStr(cond_text.to_string());
    if start + 1 >= segs.len() || first_word(&segs[start + 1]) != "then" {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{opener} {cond_text}` must be followed by `then`"
        )));
    }
    Ok(cond)
}

/// What follows the then-body that ended with `term` at `segs[t_idx]`:
/// the else-body, and the index just past the closing `fi`.
fn parse_if_tail(
    segs: &[String],
    t_idx: usize,
    term: Option<&str>,
    opener: &str,
) -> Result<(Vec<Stmt>, usize), FrontendError> {
    match term {
        Some("fi") => Ok((Vec::new(), t_idx + 1)),
        Some("elif") => {
            // Recurse: the `elif` opens a nested conditional whose own
            // `else`/`elif`/`fi` continues (and closes) the chain.
            let (nested, next) = parse_if_at(segs, t_idx)?;
            Ok((vec![nested], next))
        }
        Some("else") => {
            // else-body runs until `fi`.
            let (else_body, f_idx, _) = parse_segment_seq(segs, t_idx + 1, &["fi"])?;
            Ok((else_body, f_idx + 1))
        }
        _ => Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{opener}` without a matching `fi`"
        ))),
    }
}
