//! Backslash-newline line continuations, removed before the source is
//! split into lines.

/// PMAT-086: splice POSIX backslash-newline line continuations.
/// In POSIX shell, a `\` immediately followed by a newline (with
/// no intervening characters) is removed entirely — both the
/// backslash and the newline disappear, joining the surrounding
/// text into a single logical line. Indentation on the next line
/// is preserved as whitespace within the logical line (the shell
/// then re-tokenizes on whitespace, so leading whitespace is
/// equivalent to a token separator).
///
/// Semantics:
///   `foo \` + `\nbar`   → `foo bar`   (POSIX: `\<newline>` removes both, indent is whitespace)
///   `foo\\` + `\nbar`   → `foo\\` then `bar` on next line (escaped backslash, not continuation)
///   `foo \ ` + `\nbar`  → `foo \ ` then `bar` (backslash followed by space, not newline)
///
/// What this DOESN'T handle (v0.2.0 source fold):
///   * Backslash-newline inside single quotes: POSIX preserves
///     these literally (single quotes don't interpret backslashes).
///     At v0.1.0 our splice runs on the raw source before any
///     quote-aware tokenization, so it incorrectly joins backslash-
///     newline inside single quotes too. Real-world shell scripts
///     rarely put literal backslash-newlines inside single quotes,
///     so the cost is bounded.
///   * Inside heredocs: heredoc bodies are also unaffected by
///     line continuation in POSIX; v0.1.0 has no heredoc support
///     yet (XPILE-BASHRS-HEREDOC-001), so this concern is moot.
pub(crate) fn splice_line_continuations(source: &str) -> String {
    // We walk the source char by char. When we see `\` followed
    // by `\n`, we drop both. When we see `\\` followed by `\n`,
    // we keep the first `\` (it's an escaped backslash) and drop
    // the second `\` + `\n` only if there's a third `\`... actually
    // POSIX is simpler: `\<newline>` always removes both, but
    // `\\<newline>` means literal-backslash followed by newline-
    // ending-the-line. So the rule is: count consecutive
    // backslashes immediately before a newline; if odd, the last
    // one is a continuation marker (drop it + the newline); if
    // even, keep them all and keep the newline.
    let mut out = String::with_capacity(source.len());
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i = splice_backslash_run(&chars, i, &mut out);
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Copy the run of backslashes that starts at `chars[i]` into `out`,
/// splicing a following newline if the run is odd. Returns the index of
/// the first character not consumed.
fn splice_backslash_run(chars: &[char], i: usize, out: &mut String) -> usize {
    // Count run of backslashes starting at i.
    let mut run = 0;
    while i + run < chars.len() && chars[i + run] == '\\' {
        run += 1;
    }
    // After the run, do we have a newline?
    let after = i + run;
    if after >= chars.len() || chars[after] != '\n' {
        // No trailing newline — backslash run is literal.
        push_backslashes(out, run);
        return after;
    }
    // Odd run → last backslash is a continuation.
    // Emit (run - 1) backslashes, drop the last + newline.
    // Even run → all backslashes are literal pairs;
    // emit them all, keep the newline.
    if run % 2 == 1 {
        push_backslashes(out, run - 1);
    } else {
        push_backslashes(out, run);
        out.push('\n');
    }
    // Skip the newline as read (with the trailing backslash if odd).
    after + 1
}

fn push_backslashes(out: &mut String, count: usize) {
    for _ in 0..count {
        out.push('\\');
    }
}
