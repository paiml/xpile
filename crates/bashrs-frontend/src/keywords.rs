//! Command-position words: the shell control-flow keywords and the
//! checks that look for them.

use crate::lex::{is_blank, split_code};

/// PMAT-989: POSIX shell control-flow keywords. A line that opens,
/// closes, or chains a compound command — loops (`for`/`while`/
/// `until`/`do`/`done`), conditionals (`if`/`then`/`elif`/`else`/
/// `fi`), and `case` (`case`/`esac`) — is NOT part of the
/// flat-command subset this frontend supports.
///
/// Historically the hand-rolled parser silently SHREDDED these:
/// `for i in 1 2 3; do echo $i; done` became four independent
/// bareword `Stmt::Cmd`s (`for`, `do`, `echo`, `done`) with the
/// loop structure destroyed and no diagnostic. That is a
/// correctness hazard — the lowered IR claims to be the script but
/// has none of its control flow. We now REFUSE such input with a
/// hard `FrontendError` rather than mislower it.
///
/// `in` is intentionally NOT in this set as a standalone reserved
/// word: it is only a keyword inside a `for`/`case` header, both of
/// which are already caught by the leading-keyword check. Treating
/// a bare `in` line as control-flow would over-reject (e.g. a
/// program literally named `in`), and a real `for … in …` header
/// is caught by its `for` prefix.
const CONTROL_FLOW_KEYWORDS: &[&str] = &[
    "for", "while", "until", "do", "done", "if", "then", "elif", "else", "fi", "case", "esac",
];

/// PMAT-989: does this logical line participate in shell
/// control-flow? Returns the offending keyword if so.
///
/// Detects both shapes that the old parser shredded:
///   * Multi-line bodies, where each keyword sits alone on its own
///     line (`for …` / `do` / `echo $i` / `done`): the standalone
///     `do` / `done` / `then` / `fi` / `else` / `esac` lines and
///     the leading `for` / `while` / `until` / `if` / `elif` /
///     `case` are caught.
///   * Single-line compound commands
///     (`for i in 1 2 3; do echo $i; done`): the `; do`, `; done`,
///     `; then`, `; fi`, etc. segments are caught by scanning the
///     `;`/`&&`/`||`-and-whitespace-delimited words for a keyword.
///
/// The check is deliberately conservative about false positives:
/// it only treats a keyword as control-flow when it appears as a
/// whole word at a command position (start of the line, or right
/// after a `;` / `&` / `|` separator). A keyword used as a mere
/// argument (`grep -w done file`, `echo if`) is left alone.
pub(crate) fn control_flow_keyword(line: &str) -> Option<&'static str> {
    // Split the line into command-position segments. A command
    // position is the start of the line and anything immediately
    // following a `;`, `&`, or `|` separator. The first whole word
    // of any such segment being a control-flow keyword means the
    // line participates in a compound command.
    for segment in split_code(line, &[';', '&', '|']) {
        let first_word = first_word(segment);
        if let Some(kw) = CONTROL_FLOW_KEYWORDS.iter().find(|kw| **kw == first_word) {
            return Some(kw);
        }
    }
    None
}

/// The first whitespace-delimited word of a (already-trimmed) line,
/// or `""` if the line is blank. Used for command-position keyword
/// checks (`for` / `do` / `done`).
pub(crate) fn first_word(s: &str) -> &str {
    s.split(is_blank).find(|w| !w.is_empty()).unwrap_or("")
}
