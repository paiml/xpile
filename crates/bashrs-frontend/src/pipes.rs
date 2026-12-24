//! Where the pipeline `|` characters of a line are.

/// Byte offsets of the `|` characters that can separate pipeline
/// stages: every `|` except those inside a closed `$((...))`, where it
/// is the arithmetic bitwise or logical OR. Quoted text and comments
/// never open an expansion; their pipes are still reported.
pub(crate) fn pipe_offsets(line: &str) -> Vec<usize> {
    let mut offsets = Vec::new();
    let mut quote: Option<char> = None;
    let mut comment = false;
    let mut escaped = false;
    let mut prev = ' ';
    let mut skip_to = 0;
    for (i, c) in line.char_indices() {
        if i < skip_to {
            continue;
        }
        if c == '|' {
            offsets.push(i);
        }
        if let Some(q) = quote {
            quote = quote_after(q, c, &mut escaped);
        } else if !comment {
            match c {
                '\'' | '"' | '`' => quote = Some(c),
                '#' if opens_comment_after(prev) => comment = true,
                '$' => skip_to = i + closed_arithmetic_len(&line[i..]),
                _ => {}
            }
        }
        prev = c;
    }
    offsets
}

/// The quote still open after reading `c` inside the quote `q`. A `\`
/// escapes the next character inside `"…"` only.
fn quote_after(q: char, c: char, escaped: &mut bool) -> Option<char> {
    if *escaped {
        *escaped = false;
    } else if c == '\\' && q == '"' {
        *escaped = true;
    } else if c == q {
        return None;
    }
    Some(q)
}

/// Whether a `#` that follows `prev` starts a comment.
fn opens_comment_after(prev: char) -> bool {
    prev.is_whitespace() || matches!(prev, '|' | '\'' | '"' | '`')
}

/// Byte length of the closed `$((...))` at the start of `text`, or 0 if
/// there is none (other text, still open, or a split closing `))`).
fn closed_arithmetic_len(text: &str) -> usize {
    if !text.starts_with("$((") {
        return 0;
    }
    let mut depth: usize = 0;
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return if text[..=i].ends_with("))") { i + 1 } else { 0 };
                }
            }
            _ => {}
        }
    }
    0
}

/// PMAT-088: detect whether a shell line has an *unambiguous* pipe
/// (single `|`) for `Stmt::Pipeline` parsing, distinguishing it from
/// `||` (short-circuit OR). Returns `true` iff the line contains at
/// least one `|` character that is NOT part of a `||` pair and is not
/// inside `$((...))`.
///
/// The check looks at each offset from [`pipe_offsets`] and its
/// immediate neighbours. A `|` is a real pipe
/// iff neither the previous nor the next char is also `|`. A `|`
/// that's part of `||` is logical-OR, not a pipe.
///
/// Edge case: `cmd1 ||| cmd2` (three pipes in a row) is invalid
/// POSIX; our scan sees the middle `|` flanked by `||` on both
/// sides which fails the unambiguous-pipe check, so the whole line
/// falls through to LitStr-args. That's the right behavior since
/// the input is ill-formed; the shell will reject it at execution
/// time if executed.
///
/// What's deliberately NOT handled (v0.2.0 source fold):
///   * Pipes inside quoted regions (`echo "a | b"` should NOT be
///     a pipeline). Current behavior is a known v0.1.0 limitation
///     called out in the PMAT-041 comment of `lower_flat_line`.
pub(crate) fn line_has_unambiguous_pipe(line: &str) -> bool {
    let bytes = line.as_bytes();
    pipe_offsets(line).into_iter().any(|i| {
        let prev_is_pipe = i > 0 && bytes[i - 1] == b'|';
        let next_is_pipe = bytes.get(i + 1) == Some(&b'|');
        !prev_is_pipe && !next_is_pipe
    })
}
