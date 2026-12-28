//! One FLAT (non-control-flow) line: the refusals, assignment, pipeline
//! and simple command.

use crate::keywords::first_word;
use crate::lex::{is_blank, trim_blanks};
use crate::pipes::{line_has_unambiguous_pipe, pipe_offsets};
use crate::tokenizer::{tokenize_line, tokenize_value, RawToken};
use crate::words::{is_posix_identifier, lower_raw_token};
use xpile_frontend::FrontendError;
use xpile_meta_hir::{Expr, Stmt};

/// PMAT-1268: lower a single FLAT (non-control-flow) shell line to a
/// `Stmt`. Extracted verbatim from `parse_and_lower`'s inline body so
/// that `for`-loop bodies and the top-level walk share one lowering
/// path (the same DRY move PMAT-974 made on the backend's
/// `render_stmt_lines`).
///
/// Preconditions the caller guarantees: `line` is already trimmed,
/// non-empty, not a comment/shebang, and NOT shell control-flow
/// (`control_flow_keyword(line)` is `None`). Returns `Ok(None)` only
/// for a line that tokenizes to zero tokens (defensive; the caller's
/// filtering makes this unreachable in practice).
///
/// PMAT-1371: this is the ONE chokepoint for flat-line refusals. Both
/// call sites route through it — `lower_segment` for loop / `if` /
/// `case`-arm bodies and `lower_line_at` for the top-level walk — so a
/// guard here covers nested and top-level occurrences alike. A here-doc
/// operator always appears on the COMMAND line, which reaches this
/// function before any of the here-doc's body lines are processed, so
/// refusing here happens before the body can be mis-read as commands.
pub(crate) fn lower_flat_line(line: &str) -> Result<Option<Stmt>, FrontendError> {
    refuse_command_position_ampersand(line)?;
    if let Some(assignment) = lower_assignment(line)? {
        return Ok(Some(assignment));
    }
    // PMAT-041: detect pipeline via `|` separator between
    // command stages. A line without `|` produces a single
    // `Stmt::Cmd`; a line with `|` produces a `Stmt::Pipeline`
    // whose stages are each a Cmd built from that segment's
    // tokens. A `|` inside `$((...))` does not split; otherwise
    // the split is naive (no quoting awareness yet)
    // — `echo "a | b" | cat` is parsed as three stages, not
    // two with embedded pipe; that improves at v0.2.0 with
    // the real bashrs parser.
    //
    // PMAT-088: distinguish single `|` (pipe) from `||`
    // (short-circuit OR). A line that contains `||` but NOT
    // a single `|` falls through to `Stmt::Cmd` so the
    // `||` tokens survive as ordinary `LitStr` args. The
    // shell at execution time re-interprets `||` as a
    // short-circuit operator. The control-structure-faithful
    // representation (`Stmt::ShortCircuit { lhs, op, rhs }`)
    // is XPILE-BASHRS-LOGICAL-OPS-001 future work.
    if line_has_unambiguous_pipe(line) {
        return lower_pipeline(line).map(Some);
    }
    lower_command(line)
}

fn refuse_command_position_ampersand(line: &str) -> Result<(), FrontendError> {
    // PMAT-1371: a bare `&` in command position. Emitted verbatim before
    // this refusal, giving `bash -n` "syntax error near unexpected token
    // `&'". This is defence-in-depth for the `;&` shred path above and
    // independently covers a stray `&` on its own line. It must stay
    // narrow: a TRAILING `&` is POSIX background-execution and round-trips
    // correctly today (`sleep 0 &`), so only `&` in COMMAND position —
    // where no command word precedes it — refuses.
    if first_word(line) == "&" {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `&` in command position is not a command; refusing rather than \
             emitting it verbatim (the emitted script would fail `bash -n` with \
             \"syntax error near unexpected token `&'\"). Offending line `{line}`."
        )));
    }
    Ok(())
}

/// `NAME=value` on its own line. `Ok(None)` if the line is not an
/// assignment at all.
fn lower_assignment(line: &str) -> Result<Option<Stmt>, FrontendError> {
    // PMAT-051: detect `NAME=value` variable assignment at
    // the start of a line. Recognises the canonical POSIX
    // form: one bareword token whose name part is a
    // POSIX-legal identifier, immediately followed by `=`,
    // immediately followed by the value (the rest of the
    // first token; further whitespace-separated tokens on
    // the line are NOT supported at v0.1.0 — that'd be the
    // `VAR=val cmd args` "exported once for next command"
    // POSIX form). Whitespace around `=` is disallowed by
    // POSIX, and we follow.
    if let Some(eq_idx) = line.find('=') {
        let name_part = &line[..eq_idx];
        let value_part = &line[eq_idx + 1..];
        if is_posix_identifier(name_part) {
            // Tokenize the value_part so we can distinguish:
            //   - exactly one token → `Stmt::ShellAssign`
            //   - multiple tokens → POSIX's
            //     `VAR=val cmd args` "exported for next
            //     command" form (not supported at v0.1.0)
            // This is quoting-aware — `NAME="Noah Gift"` is
            // one (DoubleQuoted) token, not two barewords.
            if value_part.starts_with(is_blank) {
                return Err(prefix_assignment(line));
            }
            let value_tokens = tokenize_value(value_part)?;
            match value_tokens.len() {
                0 => {
                    // `NAME=` with empty value — POSIX-legal,
                    // means unset / empty. We model as
                    // LitStr("").
                    return Ok(Some(Stmt::ShellAssign {
                        name: name_part.to_string(),
                        value: Expr::LitStr(String::new()),
                    }));
                }
                1 => {
                    let value_expr = lower_raw_token(&value_tokens[0])?;
                    return Ok(Some(Stmt::ShellAssign {
                        name: name_part.to_string(),
                        value: value_expr,
                    }));
                }
                _ => {
                    // Multi-token RHS = the
                    // `VAR=val cmd args` POSIX form.
                    // Reject at v0.1.0 — it's a less-used
                    // idiom and supporting it correctly
                    // requires modelling temporary-export
                    // semantics. Fall through is *not*
                    // safe (the line doesn't pipe or
                    // bareword-command cleanly); error
                    // explicitly.
                    return Err(prefix_assignment(line));
                }
            }
        }
    }
    Ok(None)
}

fn prefix_assignment(line: &str) -> FrontendError {
    FrontendError::Lower(format!(
        "shell line `{line}` has `VAR=val cmd args` shape — v0.1.0 supports only \
         single-value assignments (`VAR=value` on its own line)"
    ))
}

/// A line with an unambiguous `|`, as a `Stmt::Pipeline`.
fn lower_pipeline(line: &str) -> Result<Stmt, FrontendError> {
    let mut stages: Vec<Stmt> = Vec::new();
    let mut from = 0;
    for end in pipe_offsets(line).into_iter().chain([line.len()]) {
        let trimmed = trim_blanks(&line[from..end]);
        from = end + 1;
        if trimmed.is_empty() {
            // Reject `cmd | | cmd` and `| cmd` /
            // `cmd |` shapes — they're either empty
            // stages or trailing/leading pipes that
            // POSIX sh would reject too.
            return Err(FrontendError::Lower(format!(
                "shell pipeline at line `{line}` has an empty stage \
                     (leading, trailing, or `| |`); each stage must be a \
                     non-empty command"
            )));
        }
        stages.extend(lower_stage(trimmed)?);
    }
    if stages.len() < 2 {
        // Containing `|` but yielding fewer than 2 stages
        // means the user wrote a degenerate pipeline
        // (e.g., `||` is shell-OR, which we don't support;
        // also rejected above as empty-stage). Defensive
        // belt-and-braces.
        return Err(FrontendError::Lower(format!(
            "shell pipeline at line `{line}` parses to {} stage(s); \
                 need ≥2 (use a single command without `|` for one-stage \
                 invocations)",
            stages.len()
        )));
    }
    Ok(Stmt::Pipeline { stages })
}

/// One trimmed, non-empty pipeline stage. `Ok(None)` if it tokenizes
/// to nothing.
fn lower_stage(trimmed: &str) -> Result<Option<Stmt>, FrontendError> {
    // PMAT-049: quoting-aware tokenizer. The program
    // name must be a Bare token (a quoted program
    // name is unusual and unsupported at v0.1.0).
    let raw_tokens = tokenize_line(trimmed)?;
    let mut iter = raw_tokens.iter();
    let Some(first) = iter.next() else {
        return Ok(None);
    };
    let program = match first {
        RawToken::Bare(s) => s.clone(),
        _ => {
            return Err(FrontendError::Lower(format!(
                "shell pipeline stage `{trimmed}` starts with a quoted \
                         program name; v0.1.0 requires the program to be a \
                         bareword token"
            )));
        }
    };
    let args: Vec<Expr> = iter.map(lower_raw_token).collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Stmt::Cmd { program, args }))
}

/// A simple command: the program word and its arguments.
fn lower_command(line: &str) -> Result<Option<Stmt>, FrontendError> {
    // PMAT-049: quoting-aware tokenizer. Same logic as the
    // pipeline-stage version above.
    let raw_tokens = tokenize_line(line)?;
    let mut iter = raw_tokens.iter();
    let Some(first) = iter.next() else {
        return Ok(None);
    };
    let program = match first {
        RawToken::Bare(s) => s.clone(),
        _ => {
            return Err(FrontendError::Lower(format!(
                "shell line `{line}` starts with a quoted program name; \
                 v0.1.0 requires the program to be a bareword token"
            )));
        }
    };
    let args: Vec<Expr> = iter.map(lower_raw_token).collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Stmt::Cmd { program, args }))
}
