//! One FLAT (non-control-flow) line: the refusals, assignment, pipeline
//! and simple command.

use crate::keywords::first_word;
use crate::pipes::{line_has_unambiguous_pipe, pipe_offsets};
use crate::tokenizer::{tokenize_line, RawToken};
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
    refuse_here_document(line)?;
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

fn refuse_here_document(line: &str) -> Result<(), FrontendError> {
    // PMAT-1371: REFUSE here-documents. There is NO here-doc handling in
    // this frontend at all: `parse_and_lower` trims every source line and
    // drops every blank one globally, so a here-doc BODY is re-tokenized
    // as ordinary commands and space-joined by the backend. That produced
    // the worst failure shape in the repo — exit 0, `bash -n` on the
    // output CLEAN, and a semantically WRONG script: `cat <<EOF` over
    // "  keep  me" / "" / "after blank" emitted a here-doc whose body had
    // its leading and internal whitespace collapsed and its blank line
    // deleted. Nothing downstream catches that, and here-docs are how
    // shell emits config files, SQL, YAML and usage text. Inside an
    // indented block the backend's `indent_body` additionally tab-prefixed
    // the terminator, yielding "here-document delimited by end-of-file".
    // Fixing the global trim is not an option — it ripples through every
    // parser path. So: refuse, and leave here-docs to v0.2.0.
    //
    // Detection is on TOKENS, never the raw line: `echo "a << b"`
    // round-trips CORRECTLY today, and a `line.contains("<<")` guard would
    // regress it. Only an unquoted (`Bare`) token can carry the redirection
    // operator — a `DoubleQuoted` / `SingleQuoted` / `CommandSubst` token is
    // literal text.
    //
    // PMAT-1377: the scan is `contains("<<")`, NOT `starts_with("<<")`.
    // The `starts_with` form shipped at PMAT-1371 only saw the
    // SPACE-SEPARATED spelling `cat <<EOF`, because the v0.1.0 tokenizer
    // splits on whitespace ALONE — it does not split operators off a word.
    // So three ordinary spellings walked straight past the guard and
    // reproduced the exact defect PMAT-1371 was written to close:
    //
    //   * `cat<<EOF`     -> one token `cat<<EOF`  (no space before the operator)
    //   * `cat 0<<EOF`   -> one token `0<<EOF`    (an explicit fd number)
    //   * `cat<<-EOF`    -> one token `cat<<-EOF` (both at once)
    //
    // Each exited 0. Flat, the emitted script passed `bash -n` CLEAN and
    // executed DIFFERENTLY (a body of "  keep  me" / "" / "after blank"
    // came back as "keep me" / "after blank" — leading and internal
    // whitespace collapsed, blank line deleted). Nested in a `for`/`if`
    // body it was worse: `indent_body` tab-prefixed the terminator, so the
    // emitted script did not even parse ("here-document delimited by
    // end-of-file"). Both are witnessed by the tests in lib.rs.
    //
    // The ONE `<<` that is not a redirection is the arithmetic LEFT SHIFT
    // inside `$((…))`, which PMAT-090 captures VERBATIM as a single `Bare`
    // token opening with `$((`. `echo $((1 << 2))` and the tight
    // `$((1<<2))` both round-trip today, so that shape is exempted BEFORE
    // the operator scan rather than being caught and refused. (The
    // ASSIGNMENT form `x=$((1<<2))` never reaches the scan at all: the
    // full-line tokenize trips the "adjacent to a bareword" rule and the
    // guard fails open, exactly as designed below.) An escaped `a\<\<b`
    // also survives — the backslashes sit between the two `<`, so the
    // token does not contain the two-character operator.
    //
    // A tokenizer ERROR is deliberately NOT treated as a here-doc: the
    // v0.1.0 tokenizer rejects shapes that `lower_assignment`
    // handles from `value_part` alone (`NAME="Noah Gift"` trips the
    // adjacent-quote rule), so failing open here preserves those working
    // paths and lets the existing code report its own, more specific error.
    if let Ok(tokens) = tokenize_line(line) {
        if let Some(op) = tokens.iter().find_map(|t| match t {
            // PMAT-1377: `$((…))` arithmetic expansion — `<<` here is a left
            // shift, not a redirection. Skip it and keep scanning.
            RawToken::Bare(s) if s.starts_with("$((") => None,
            RawToken::Bare(s) if s.contains("<<") => Some(s.clone()),
            _ => None,
        }) {
            return Err(FrontendError::Parse(format!(
                "bashrs-frontend: here-document redirection in token `{op}` is not modelled \
                 (v0.2.0); refusing rather than silently rewriting the here-doc body. The \
                 frontend trims every line and drops blank lines, so a here-doc body would \
                 round-trip with its whitespace collapsed — a SILENT semantic change in a \
                 script that still passes `bash -n`. Offending line `{line}`."
            )));
        }
    }
    Ok(())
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
            let value_tokens = tokenize_line(value_part)?;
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
                    return Err(FrontendError::Lower(format!(
                        "shell line `{line}` has `VAR=val cmd args` shape — \
                         v0.1.0 supports only single-value assignments \
                         (`VAR=value` on its own line)"
                    )));
                }
            }
        }
    }
    Ok(None)
}

/// A line with an unambiguous `|`, as a `Stmt::Pipeline`.
fn lower_pipeline(line: &str) -> Result<Stmt, FrontendError> {
    let mut stages: Vec<Stmt> = Vec::new();
    let mut from = 0;
    for end in pipe_offsets(line).into_iter().chain([line.len()]) {
        let trimmed = line[from..end].trim();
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
