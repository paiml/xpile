//! The one place that knows what quotes, escapes, expansions and comments
//! hide. Every split of shell text (`;`, `|`, `)`, words, keywords) goes
//! through [`code_chars`], so a character inside `'…'`, `"…"`, `` `…` ``,
//! `$(…)`, `$((…))`, `${…}` or behind a `\` is never taken for syntax
//! (#2476).

use xpile_frontend::FrontendError;

/// What starts at one position of a shell text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Span {
    /// An ordinary character.
    Plain,
    /// A quoted region, escape or expansion that ends before this offset.
    Closed(usize),
    /// One that never ends; the name is for the refusal.
    Open(&'static str),
}

/// A blank separates words. Not `char::is_whitespace`: a no-break space is an
/// ordinary character to the shell.
pub(crate) fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

/// A character that ends a word without a blank.
pub(crate) fn is_operator(c: char) -> bool {
    matches!(c, ';' | '&' | '|' | '(' | ')' | '<' | '>')
}

/// The region that opens at byte `i` of `text`, outside any other region.
pub(crate) fn span_at(text: &str, i: usize) -> Span {
    let rest = &text[i..];
    match rest.chars().next() {
        Some('\\') => {
            let escaped = rest[1..].chars().next().map_or(0, char::len_utf8);
            Span::Closed(i + 1 + escaped)
        }
        Some('\'') => match rest[1..].find('\'') {
            Some(n) => Span::Closed(i + 1 + n + 1),
            None => Span::Open("single quote"),
        },
        Some('"') => until_close(text, i + 1, '"', "double quote"),
        Some('`') => backtick(text, i + 1),
        Some('$') if rest.starts_with("$((") => arithmetic(text, i + 3),
        Some('$') if rest.starts_with("$(") => command_subst(text, i + 2),
        Some('$') if rest.starts_with("${") => parameter(text, i + 2, false),
        _ => Span::Plain,
    }
}

/// [`span_at`] inside `"…"`, where `'` is an ordinary character.
fn span_in_double(text: &str, i: usize) -> Span {
    let rest = &text[i..];
    if rest.starts_with('\'') || rest.starts_with('"') {
        Span::Plain
    } else if rest.starts_with("${") {
        parameter(text, i + 2, true)
    } else {
        span_at(text, i)
    }
}

fn char_len(text: &str, i: usize) -> usize {
    text[i..].chars().next().map_or(1, char::len_utf8)
}

/// Read double-quoted text from `i` to the `close` that ends it.
fn until_close(text: &str, mut i: usize, close: char, what: &'static str) -> Span {
    while i < text.len() {
        if text[i..].starts_with(close) {
            return Span::Closed(i + 1);
        }
        match span_in_double(text, i) {
            Span::Plain => i += char_len(text, i),
            Span::Closed(end) => i = end,
            open @ Span::Open(_) => return open,
        }
    }
    Span::Open(what)
}

fn backtick(text: &str, mut i: usize) -> Span {
    while i < text.len() {
        match text.as_bytes()[i] {
            b'`' => return Span::Closed(i + 1),
            b'\\' => i += 1,
            _ => {}
        }
        if i < text.len() {
            i += char_len(text, i);
        }
    }
    Span::Open("backtick substitution")
}

fn parameter(text: &str, i: usize, in_double: bool) -> Span {
    if in_double {
        // `"` opens a nested string here: `"${x:-"q"}"`.
        return parameter_text(text, i, |t, i| {
            if t[i..].starts_with('"') {
                span_at(t, i)
            } else {
                span_in_double(t, i)
            }
        });
    }
    parameter_text(text, i, span_at)
}

fn parameter_text(text: &str, mut i: usize, span: fn(&str, usize) -> Span) -> Span {
    while i < text.len() {
        if text[i..].starts_with('}') {
            return Span::Closed(i + 1);
        }
        match span(text, i) {
            Span::Plain => i += char_len(text, i),
            Span::Closed(end) => i = end,
            open @ Span::Open(_) => return open,
        }
    }
    Span::Open("`${...}` expansion")
}

/// `$((…))` ends at the `))` that follows a balanced body (#2455).
fn arithmetic(text: &str, mut i: usize) -> Span {
    const OPEN: Span = Span::Open("`$((...))` arithmetic expansion");
    let mut depth = 0usize;
    while i < text.len() {
        match text.as_bytes()[i] {
            b'(' => depth += 1,
            b')' if depth > 0 => depth -= 1,
            b')' if text[i..].starts_with("))") => return Span::Closed(i + 2),
            b')' => return OPEN,
            _ => match span_in_double(text, i) {
                Span::Plain => {}
                Span::Closed(end) => {
                    i = end;
                    continue;
                }
                open @ Span::Open(_) => return open,
            },
        }
        i += char_len(text, i);
    }
    OPEN
}

fn command_subst(text: &str, mut i: usize) -> Span {
    const OPEN: Span = Span::Open("`$(...)` substitution");
    let mut depth = 0usize;
    let mut word_start = true;
    while i < text.len() {
        let Some(c) = text[i..].chars().next() else {
            break;
        };
        if c == '#' && word_start {
            match text[i..].find('\n') {
                Some(n) => i += n,
                None => return OPEN,
            }
            continue;
        }
        match span_at(text, i) {
            Span::Closed(end) => {
                i = end;
                word_start = false;
                continue;
            }
            open @ Span::Open(_) => return open,
            Span::Plain => {}
        }
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Span::Closed(i + 1),
            ')' => depth -= 1,
            _ => {}
        }
        word_start = is_blank(c) || is_operator(c);
        i += c.len_utf8();
    }
    OPEN
}

/// The characters of `text` that are syntax, with their offsets: those outside
/// every region. Stops at a region that never ends; [`logical_source`] has
/// refused those before any caller sees them.
pub(crate) fn code_chars(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < text.len() {
            match span_at(text, i) {
                Span::Closed(end) => i = end,
                Span::Open(_) => return None,
                Span::Plain => {
                    let c = text[i..].chars().next()?;
                    let at = i;
                    i += c.len_utf8();
                    return Some((at, c));
                }
            }
        }
        None
    })
}

/// The pieces of `text` between the code characters in `separators`.
pub(crate) fn split_code<'a>(text: &'a str, separators: &[char]) -> Vec<&'a str> {
    let mut pieces = Vec::new();
    let mut from = 0;
    for (i, c) in code_chars(text) {
        if separators.contains(&c) {
            pieces.push(&text[from..i]);
            from = i + c.len_utf8();
        }
    }
    pieces.push(&text[from..]);
    pieces
}

/// `text` without the blanks around it. A blank behind a `\` belongs to the
/// last word and stays.
pub(crate) fn trim_blanks(text: &str) -> &str {
    let text = text.trim_start_matches(is_blank);
    let trimmed = text.trim_end_matches(is_blank);
    let slashes = trimmed.len() - trimmed.trim_end_matches('\\').len();
    let keep = usize::from(slashes % 2 == 1 && trimmed.len() < text.len());
    &text[..trimmed.len() + keep]
}

/// The script with its comments dropped and its `\`-newline continuations
/// joined (PMAT-086), read once from the top so that neither can be mistaken
/// inside the other or inside a quoted region.
///
/// Refused here: a region that never ends, one that spans lines (the parser is
/// line-based), and here-documents, whose bodies are not shell text.
pub(crate) fn logical_source(source: &str) -> Result<String, FrontendError> {
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    let mut word_start = true;
    while i < source.len() {
        let rest = &source[i..];
        if rest.starts_with("\\\n") {
            i += 2;
            continue;
        }
        if rest == "\\" {
            // Literal at the end of the input. The emitted script goes on, so
            // it would become an escape or a continuation there.
            out.push_str("\\\\");
            break;
        }
        let Some(c) = rest.chars().next() else { break };
        if c == '#' && word_start {
            i += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("<<") {
            return Err(here_document(source, i));
        }
        match span_at(source, i) {
            Span::Plain => {
                out.push(c);
                word_start = is_blank(c) || is_operator(c);
                i += c.len_utf8();
            }
            Span::Closed(end) => {
                out.push_str(&one_line_region(source, i, end)?);
                word_start = false;
                i = end;
            }
            Span::Open(what) => {
                return Err(FrontendError::Lower(format!(
                    "shell line `{}` has an unterminated {what}",
                    line_at(source, i)
                )));
            }
        }
    }
    Ok(out)
}

/// The region `source[from..to]` with its continuations joined.
fn one_line_region(source: &str, from: usize, to: usize) -> Result<String, FrontendError> {
    let region = &source[from..to];
    if !region.contains('\n') {
        return Ok(region.to_string());
    }
    // `\`-newline is literal inside `'…'`, so a region that holds a `'` is not
    // joined; it is refused below.
    let joined = if region.contains('\'') {
        region.to_string()
    } else {
        join_continuations(region)
    };
    if joined.contains('\n') {
        return Err(FrontendError::Lower(format!(
            "shell line `{}` has a quoted string or expansion that is unterminated at the \
             end of the line; one that spans lines is not supported",
            line_at(source, from)
        )));
    }
    Ok(joined)
}

fn join_continuations(region: &str) -> String {
    let mut out = String::with_capacity(region.len());
    let mut chars = region.chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('\n') => {}
                Some(next) => out.extend(['\\', next]),
                None => out.push('\\'),
            },
            _ => out.push(c),
        }
    }
    out
}

fn line_at(source: &str, i: usize) -> &str {
    let start = source[..i].rfind('\n').map_or(0, |n| n + 1);
    source[start..].lines().next().unwrap_or("")
}

/// The refusal of a here-document at byte `i` (PMAT-1371 / 1377). Its body
/// would be read as commands and reflowed.
fn here_document(source: &str, i: usize) -> FrontendError {
    FrontendError::Parse(format!(
        "bashrs-frontend: here-document redirection `<<` is not modelled (v0.2.0); refusing \
         rather than silently rewriting the here-doc body. The frontend trims every line and \
         drops blank lines, so a here-doc body would round-trip with its whitespace collapsed \
         — a SILENT semantic change in a script that still passes `bash -n`. Offending line \
         `{}`.",
        line_at(source, i)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> String {
        code_chars(text).map(|(_, c)| c).collect()
    }

    #[test]
    fn regions_hide_their_text() {
        for (text, visible) in [
            ("a';'b\";\"c", "abc"),
            (r"a\;b", "ab"),
            ("a${x:-;}b$(c;d)e`;`f", "abef"),
            ("a$((1|(2)))b", "ab"),
            (r#"a"${x:-"}"}"b"#, "ab"),
            (r#"a"it's"b"#, "ab"),
            (r#"a$(echo ")")b"#, "ab"),
            ("a${x:- '}' ;y}b", "ab"),
        ] {
            assert_eq!(code(text), visible, "{text}");
        }
    }

    #[test]
    fn open_regions_are_named() {
        for (text, what) in [
            ("'a", "single quote"),
            ("\"a", "double quote"),
            ("`a", "backtick"),
            ("${a", "${...}"),
            ("$(a", "$(...)"),
            ("$((1 + (2))", "arithmetic"),
            ("$((1) + 2)", "arithmetic"),
            ("$(echo a # c)", "$(...)"),
        ] {
            let Span::Open(got) = span_at(text, 0) else {
                panic!("{text} must be open");
            };
            assert!(got.contains(what), "{text}: {got}");
        }
    }

    #[test]
    fn comments_and_continuations_do_not_nest() {
        for (source, logical) in [
            ("# c \\\necho hi", "\necho hi"),
            ("a # x | b\nc", "a \nc"),
            ("a#b \"c\"#d", "a#b \"c\"#d"),
            ("a;#c", "a;"),
            ("a \\\n  b", "a   b"),
            ("\"a \\\nb\"", "\"a b\""),
            ("a\\\\\nb", "a\\\\\nb"),
            ("x\\ #y", "x\\ #y"),
        ] {
            assert_eq!(logical_source(source).expect(source), logical, "{source}");
        }
        assert!(logical_source("echo 'a \\\nb'").is_err());
    }

    #[test]
    fn an_escaped_trailing_blank_stays() {
        assert_eq!(trim_blanks("  a\\  "), "a\\ ");
        assert_eq!(trim_blanks(" a\\\\ "), "a\\\\");
    }
}
