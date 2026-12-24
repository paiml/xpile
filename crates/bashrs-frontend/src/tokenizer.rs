//! The quoting-aware tokenizer of one shell line: raw tokens, and one
//! scanner per region that a `` ` ``, `$(`, `'` or `"` opens.

use xpile_frontend::FrontendError;

/// The characters of the line still to be read.
type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

/// PMAT-049: raw token produced by the bashrs-frontend tokenizer.
/// Distinguishes barewords from quoted strings so the downstream
/// lowering can produce the right `Expr` variant (LitStr / ShellVar
/// for barewords, QuotedString for quoted regions).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RawToken {
    /// Whitespace-separated bareword. Forwarded to `lower_token`
    /// which further distinguishes `$NAME` (ShellVar) from
    /// everything else (LitStr).
    Bare(String),
    /// `'...'` — single-quoted region. No expansion / no escapes
    /// inside (POSIX semantics). Lowers to
    /// `Expr::QuotedString { quoting: Single }`.
    SingleQuoted(String),
    /// `"..."` — double-quoted region. Variable expansion happens
    /// at shell-execution time (preserved as-is in content at
    /// v0.1.0; future PR adds an Expr-template variant). Lowers
    /// to `Expr::QuotedString { quoting: Double }`.
    DoubleQuoted(String),
    /// `$(cmd args...)` — command substitution. PMAT-050. Inner
    /// content is the substring between the matching parentheses
    /// (no nesting allowed at v0.1.0). Lowers to
    /// `Expr::CommandSubstitution(Box<Stmt::Cmd>)` by recursively
    /// tokenizing + parsing the inner content as a single Cmd.
    CommandSubst(String),
}

/// PMAT-049: tokenize a non-empty trimmed shell line into raw
/// tokens. Recognises single and double quotes; bareword regions
/// are split on whitespace. Returns an error on unterminated
/// quotes — POSIX sh rejects those too.
///
/// What's deliberately NOT here (v0.2.0 source fold delivers):
///   * Escape sequences (`\"` / `\'` / `\\`) — quotes don't have
///     escapes inside themselves at v0.1.0; double quotes don't
///     interpret `\$` etc.
///   * String concatenation (`foo"bar"` → one token `foobar`) —
///     v0.1.0 requires quotes to appear at token boundaries.
///   * Inline `#` comments — `echo hi # noisy` is treated as 3
///     bareword tokens including the `#` (existing behaviour).
pub(crate) fn tokenize_line(line: &str) -> Result<Vec<RawToken>, FrontendError> {
    let mut tokens: Vec<RawToken> = Vec::new();
    let mut current: String = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // PMAT-054: inline `#` comment. POSIX shell strips
            // `#` to end-of-line *when it appears at a word
            // boundary* (i.e., not adjacent to a bareword). So
            // `echo hi # noisy` strips ` # noisy`, but `echo a#b`
            // keeps `a#b` as one token. Quoted regions are
            // unaffected (the `#` inside `"..."` or `'...'` is
            // literal — handled by the quote arms below before
            // we ever reach this match).
            //
            // What we DON'T handle yet: `#` inside backslash escape
            // (POSIX corner case; v0.2.0 source fold).
            '#' if current.is_empty() => {
                // Drain the rest of the input — everything after
                // is comment.
                for _ in chars.by_ref() {}
                break;
            }
            c if c.is_whitespace() => flush_bare(&mut tokens, &mut current),
            // PMAT-053: backtick `` `cmd` `` command substitution.
            // Semantically identical to `$(cmd)` (POSIX older
            // syntax). Reuses `RawToken::CommandSubst` so the
            // lowering path is unchanged. No nesting supported at
            // v0.1.0 (POSIX backticks technically allow it via
            // backslash-escaping but it's a horror-show; the v0.2.0
            // bashrs source fold will handle the corner cases).
            '`' => tokens.push(scan_backtick(&current, &mut chars, line)?),
            // PMAT-050: `$(cmd)` command substitution. Recognised as
            // an atomic token; inner content is captured verbatim
            // and lowered into Stmt::Cmd by `lower_raw_token`.
            // Nested `$(...)` is rejected at v0.1.0.
            //
            // PMAT-090: `$((...))` arithmetic expansion is a
            // syntactically distinct form. The current logic peeks
            // PAST the first `(` to see if the second char is also
            // `(`. If so, we capture the entire `$((...))` as a
            // single Bare token (LitStr-passthrough at v0.1.0); the
            // structured `Expr::ArithExpansion { expr }` variant is
            // XPILE-BASHRS-ARITH-EXPANSION-001 future work. The
            // shell at execution time correctly interprets the
            // emitted `$((...))` as arithmetic — same byte-level
            // round-trip preservation as PMAT-085..089.
            '$' if chars.peek() == Some(&'(') => {
                tokens.push(scan_dollar_paren(&current, &mut chars, line)?);
            }
            '\'' => tokens.push(scan_single_quoted(&current, &mut chars, line)?),
            '"' => tokens.push(scan_double_quoted(&current, &mut chars, line)?),
            other => current.push(other),
        }
    }
    flush_bare(&mut tokens, &mut current);
    Ok(tokens)
}

/// Move the bareword collected so far, if any, into `tokens`.
fn flush_bare(tokens: &mut Vec<RawToken>, current: &mut String) {
    if !current.is_empty() {
        tokens.push(RawToken::Bare(std::mem::take(current)));
    }
}

/// The text up to the next `close`, which is consumed. `None` if the
/// line ends first.
fn take_until(chars: &mut Chars<'_>, close: char) -> Option<String> {
    let mut content = String::new();
    for inner in chars.by_ref() {
        if inner == close {
            return Some(content);
        }
        content.push(inner);
    }
    None
}

/// `` `cmd` ``, called just after the opening backtick.
fn scan_backtick(
    current: &str,
    chars: &mut Chars<'_>,
    line: &str,
) -> Result<RawToken, FrontendError> {
    if !current.is_empty() {
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has a backtick adjacent to a bareword \
                         (e.g., `foo`bar``); v0.1.0 requires backticks at token boundaries"
        )));
    }
    let Some(content) = take_until(chars, '`') else {
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has an unterminated backtick substitution"
        )));
    };
    Ok(RawToken::CommandSubst(content))
}

/// `$(cmd)` or `$((expr))`, called just after the `$` with `(` next.
fn scan_dollar_paren(
    current: &str,
    chars: &mut Chars<'_>,
    line: &str,
) -> Result<RawToken, FrontendError> {
    if !current.is_empty() {
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has `$(` adjacent to a bareword \
                         (e.g., `foo$(bar)`); v0.1.0 requires `$(...)` at token boundaries"
        )));
    }
    chars.next(); // consume the first `(`
                  // PMAT-090: distinguish `$((` (arithmetic) from
                  // `$(` (command substitution). The arithmetic form
                  // is captured verbatim as a Bare token; the
                  // command-substitution form continues into the
                  // existing path.
    if chars.peek() == Some(&'(') {
        return scan_arithmetic(chars, line);
    }
    scan_command_subst(chars, line)
}

/// `$((expr))`, called just before the second `(`.
fn scan_arithmetic(chars: &mut Chars<'_>, line: &str) -> Result<RawToken, FrontendError> {
    // Arithmetic expansion. Consume the second `(`
    // and read until matching `))`. We track paren
    // depth so nested parens inside the arithmetic
    // expression (e.g., `$(((1 + 2) * 3))`) parse
    // correctly.
    chars.next(); // consume the second `(`
    let mut buf = String::from("$((");
    let mut depth: usize = 2; // we've opened two `(`
    for inner in chars.by_ref() {
        if inner == '(' {
            depth += 1;
            buf.push(inner);
        } else if inner == ')' {
            depth -= 1;
            buf.push(inner);
            if depth == 0 {
                // Closed the outer `))` — done.
                break;
            }
        } else {
            buf.push(inner);
        }
    }
    // `depth > 0`: the input ran out while still open, even
    // if the inner parens left `))` at the end. The suffix
    // check still refuses a split closer such as `$((1) )`.
    if depth > 0 || !buf.ends_with("))") {
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has an unterminated `$((...))` arithmetic expansion"
        )));
    }
    Ok(RawToken::Bare(buf))
}

/// The body of `$(cmd)`, called just after the `(`.
fn scan_command_subst(chars: &mut Chars<'_>, line: &str) -> Result<RawToken, FrontendError> {
    let mut content = String::new();
    let mut closed = false;
    for inner in chars.by_ref() {
        if inner == '(' {
            return Err(FrontendError::Lower(format!(
                "shell line `{line}` has nested `$(...)` — v0.1.0 supports only one level"
            )));
        }
        if inner == ')' {
            closed = true;
            break;
        }
        content.push(inner);
    }
    if !closed {
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has an unterminated `$(...)` substitution"
        )));
    }
    Ok(RawToken::CommandSubst(content))
}

/// `'...'`, called just after the opening quote.
fn scan_single_quoted(
    current: &str,
    chars: &mut Chars<'_>,
    line: &str,
) -> Result<RawToken, FrontendError> {
    if !current.is_empty() {
        // String concatenation isn't supported at v0.1.0.
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has a single quote adjacent to a bareword \
                         (e.g., `foo'bar'`); v0.1.0 requires quotes at token boundaries"
        )));
    }
    let Some(content) = take_until(chars, '\'') else {
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has an unterminated single quote"
        )));
    };
    Ok(RawToken::SingleQuoted(content))
}

/// `"..."`, called just after the opening quote.
fn scan_double_quoted(
    current: &str,
    chars: &mut Chars<'_>,
    line: &str,
) -> Result<RawToken, FrontendError> {
    if !current.is_empty() {
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has a double quote adjacent to a bareword \
                         (e.g., `foo\"bar\"`); v0.1.0 requires quotes at token boundaries"
        )));
    }
    // PMAT-056: inside double quotes, POSIX recognises
    // backslash as an escape for `$`, `` ` ``, `"`, `\`,
    // and newline. We preserve escapes *verbatim* in the
    // content (don't decode) so the round-trip stays
    // information-lossless — this matters because `$`
    // and `\$` mean different things at shell-execution
    // time (the former triggers variable expansion; the
    // latter is literal). If we decoded escapes here we
    // couldn't distinguish them on the render side.
    //
    // The escape recognition is load-bearing for
    // termination: `\"` must NOT close the string.
    //
    // Single quotes (`scan_single_quoted`) deliberately do NOT
    // handle escapes — POSIX says single quotes are
    // fully literal (no `\'` even allowed).
    let mut content = String::new();
    let mut closed = false;
    while let Some(inner) = chars.next() {
        if inner == '\\' {
            // Push the backslash AND the next char
            // (whatever it is) verbatim. If next is one
            // of the POSIX double-quote escapes, this
            // means the inner `"` won't close the
            // string. Other backslashes are preserved
            // per POSIX rules.
            content.push('\\');
            if let Some(next) = chars.next() {
                content.push(next);
            }
            continue;
        }
        if inner == '"' {
            closed = true;
            break;
        }
        content.push(inner);
    }
    if !closed {
        return Err(FrontendError::Lower(format!(
            "shell line `{line}` has an unterminated double quote"
        )));
    }
    Ok(RawToken::DoubleQuoted(content))
}
