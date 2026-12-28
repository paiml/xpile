//! Where the pipeline `|` characters of a line are.

use crate::lex::code_chars;

/// Byte offsets of the `|` characters that can separate pipeline stages: those
/// outside quotes and expansions, except the `|` of the redirection `>|`.
pub(crate) fn pipe_offsets(line: &str) -> Vec<usize> {
    let mut offsets = Vec::new();
    let mut prev = None;
    for (i, c) in code_chars(line) {
        let clobber = i > 0 && prev == Some((i - 1, '>'));
        if c == '|' && !clobber {
            offsets.push(i);
        }
        prev = Some((i, c));
    }
    offsets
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
    let offsets = pipe_offsets(line);
    let doubled = |i: usize| (i > 0 && offsets.contains(&(i - 1))) || offsets.contains(&(i + 1));
    offsets.iter().any(|&i| !doubled(i))
}
