//! The tokenizer of one shell line. What a quote, escape or expansion covers
//! is decided by [`crate::lex`]; this module only turns each into a token.

use crate::lex::{code_chars, is_blank, is_operator, span_at, Span};
use xpile_frontend::FrontendError;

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

/// PMAT-049: tokenize a trimmed shell line into raw tokens.
///
/// A quoted region or `$(…)` must be a whole word: `foo"bar"` and `"foo"bar`
/// are one word to the shell, which this model cannot hold, so both are
/// refused (#2476). Operators do end a word: `"a">f` is two tokens.
pub(crate) fn tokenize_line(line: &str) -> Result<Vec<RawToken>, FrontendError> {
    Tokens::new(line, true).read()
}

/// Tokenize the text after `NAME=`, where a leading `#` is not a comment.
pub(crate) fn tokenize_value(value: &str) -> Result<Vec<RawToken>, FrontendError> {
    Tokens::new(value, false).read()
}

struct Tokens<'a> {
    line: &'a str,
    tokens: Vec<RawToken>,
    /// The bareword being read.
    current: String,
    /// A quoted region or `$(…)` ended right before this character.
    after_region: bool,
    word_start: bool,
}

impl<'a> Tokens<'a> {
    fn new(line: &'a str, word_start: bool) -> Self {
        Tokens {
            line,
            tokens: Vec::new(),
            current: String::new(),
            after_region: false,
            word_start,
        }
    }

    fn read(mut self) -> Result<Vec<RawToken>, FrontendError> {
        let mut i = 0;
        while let Some(c) = self.line[i..].chars().next() {
            match span_at(self.line, i) {
                Span::Plain if c == '#' && self.word_start => break,
                Span::Plain => {
                    self.plain(c)?;
                    i += c.len_utf8();
                }
                Span::Closed(end) => {
                    self.region(&self.line[i..end])?;
                    i = end;
                }
                Span::Open(what) => return Err(self.refused(&format!("an unterminated {what}"))),
            }
        }
        self.flush();
        Ok(self.tokens)
    }

    fn refused(&self, why: &str) -> FrontendError {
        FrontendError::Lower(format!("shell line `{}` has {why}", self.line))
    }

    fn flush(&mut self) {
        if !self.current.is_empty() {
            self.tokens
                .push(RawToken::Bare(std::mem::take(&mut self.current)));
        }
    }

    fn plain(&mut self, c: char) -> Result<(), FrontendError> {
        if is_blank(c) {
            self.flush();
        } else {
            if self.after_region && !is_operator(c) {
                return Err(self.text_after_region(c));
            }
            self.current.push(c);
        }
        self.after_region = false;
        self.word_start = is_blank(c) || is_operator(c);
        Ok(())
    }

    fn text_after_region(&self, c: char) -> FrontendError {
        self.refused(&format!(
            "`{c}` adjacent to the end of a quoted string or substitution (e.g., `\"foo\"bar`); \
             v0.1.0 requires quotes and `$(...)` at token boundaries"
        ))
    }

    /// One whole region: `'…'`, `"…"`, `` `…` ``, `$(…)`, `$((…))`, `${…}` or
    /// an escaped character.
    fn region(&mut self, region: &str) -> Result<(), FrontendError> {
        if self.after_region {
            return Err(self.text_after_region(region.chars().next().unwrap_or(' ')));
        }
        let glued = !std::mem::take(&mut self.word_start);
        if region.starts_with('\\') || region.starts_with("${") {
            self.current.push_str(region);
            return Ok(());
        }
        if glued {
            self.refuse_adjacent(region)?;
        }
        // `>"f"`: the operator keeps its own token.
        self.flush();
        self.tokens.push(self.region_token(region)?);
        self.after_region = true;
        Ok(())
    }

    fn refuse_adjacent(&self, region: &str) -> Result<(), FrontendError> {
        if self.current.is_empty() {
            return Ok(());
        }
        Err(self.refused(if region.starts_with('$') {
            "`$(` adjacent to a bareword (e.g., `foo$(bar)`); v0.1.0 requires `$(...)` at token \
             boundaries"
        } else if region.starts_with('`') {
            "a backtick adjacent to a bareword (e.g., `foo`bar``); v0.1.0 requires backticks at \
             token boundaries"
        } else if region.starts_with('"') {
            "a double quote adjacent to a bareword (e.g., `foo\"bar\"`); v0.1.0 requires quotes \
             at token boundaries"
        } else {
            "a single quote adjacent to a bareword (e.g., `foo'bar'`); v0.1.0 requires quotes at \
             token boundaries"
        }))
    }

    fn region_token(&self, region: &str) -> Result<RawToken, FrontendError> {
        let inner = |open: usize| region[open..region.len() - 1].to_string();
        if region.starts_with("$((") {
            // PMAT-090: `$((…))` is one opaque word.
            return Ok(RawToken::Bare(region.to_string()));
        }
        if region.starts_with("$(") {
            let inner = inner(2);
            if code_chars(&inner).any(|(_, c)| c == '(') || holds_substitution(&inner) {
                return Err(self.refused("nested `$(...)` — v0.1.0 supports only one level"));
            }
            return Ok(RawToken::CommandSubst(inner));
        }
        match region.as_bytes()[0] {
            b'\'' => Ok(RawToken::SingleQuoted(inner(1))),
            b'"' => Ok(RawToken::DoubleQuoted(inner(1))),
            _ if region.contains('\\') => Err(self.refused(
                "a `\\` inside backticks, which means something else inside the `$(...)` they \
                 are rewritten to; refusing",
            )),
            _ => Ok(RawToken::CommandSubst(inner(1))),
        }
    }
}

/// Whether a `$(…)` or `` `…` `` opens in `text` outside quotes.
fn holds_substitution(text: &str) -> bool {
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        let rest = &text[i..];
        if c == '`' || (rest.starts_with("$(") && !rest.starts_with("$((")) {
            return true;
        }
        i = match span_at(text, i) {
            Span::Closed(end) => end,
            _ => i + c.len_utf8(),
        };
    }
    false
}
