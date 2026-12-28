//! The top-level `case … esac` statement.

use crate::block::parse_segment_seq;
use crate::lex::{code_chars, is_blank, is_operator, split_code, trim_blanks};
use crate::segments::segments_of;
use crate::tokenizer::tokenize_line;
use crate::words::lower_raw_token;
use xpile_frontend::FrontendError;
use xpile_meta_hir::{CaseArm, Expr, Stmt};

/// PMAT-1285: parse a TOP-LEVEL `case WORD in PAT) BODY ;; … esac` that starts
/// `text`, returning the built `Stmt::ShellCase` and the offset just past its
/// `esac`.
///
/// SCOPE (honest boundary): only a TOP-LEVEL `case` — one nested inside a loop
/// / `if` / arm body is refused. Arm BODIES may contain nested loops /
/// conditionals (they parse through the shared `parse_segment_seq`). `;&` /
/// `;;&` (bash fall-through) is REFUSED (PMAT-1371). The word, the patterns and
/// the bodies are cut at characters outside quotes and expansions (#2476).
pub(crate) fn parse_case(text: &str) -> Result<(Stmt, usize), FrontendError> {
    let mut at = Cursor { text, i: 4 };
    at.skip_blanks();
    let word_tok = at.take_word();
    if word_tok.is_empty() {
        return Err(FrontendError::Parse(
            "bashrs-frontend: `case` has no word to match; write `case WORD in … esac`".to_string(),
        ));
    }
    let word = lower_case_word(word_tok)?;
    at.skip_blanks();
    if at.take_word() != "in" {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `case {word_tok}` must be followed by `in`"
        )));
    }
    let mut arms: Vec<CaseArm> = Vec::new();
    loop {
        at.skip_blanks();
        if at.at_esac() {
            break;
        }
        arms.push(at.arm()?);
    }
    if arms.is_empty() {
        return Err(FrontendError::Parse(
            "bashrs-frontend: `case … in … esac` has no arms".to_string(),
        ));
    }
    Ok((Stmt::ShellCase { word, arms }, at.i + "esac".len()))
}

struct Cursor<'a> {
    text: &'a str,
    i: usize,
}

impl<'a> Cursor<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.i..]
    }

    fn skip_blanks(&mut self) {
        self.i = self.text.len() - self.rest().trim_start_matches(is_blank).len();
    }

    /// The text up to the next blank or operator outside quotes.
    fn take_word(&mut self) -> &'a str {
        let rest = self.rest();
        let end = code_chars(rest).find(|&(_, c)| is_blank(c) || is_operator(c));
        let word = &rest[..end.map_or(rest.len(), |(i, _)| i)];
        self.i += word.len();
        word
    }

    fn at_esac(&self) -> bool {
        self.rest().strip_prefix("esac").is_some_and(|after| {
            after.is_empty() || after.starts_with(|c| is_blank(c) || is_operator(c))
        })
    }

    fn unterminated(&self) -> FrontendError {
        FrontendError::Parse(format!(
            "bashrs-frontend: unterminated `case` starting at `{}` — no matching `esac`",
            self.text.lines().next().unwrap_or("")
        ))
    }

    /// One `PATTERNS) BODY` arm, with its `;;` when it has one.
    fn arm(&mut self) -> Result<CaseArm, FrontendError> {
        let rest = self.rest();
        let Some((paren, _)) = code_chars(rest).find(|&(_, c)| c == ')') else {
            return Err(self.unterminated());
        };
        let patterns = parse_patterns(&rest[..paren])?;
        self.i += paren + 1;
        let body = self.body()?;
        let (body, _end, _term) = parse_segment_seq(&segments_of(body)?, 0, &[])?;
        Ok(CaseArm { patterns, body })
    }

    /// The text up to the `;;` that ends the arm, which is consumed, or up to
    /// the `esac` that ends the statement, which is not.
    fn body(&mut self) -> Result<&'a str, FrontendError> {
        let rest = self.rest();
        let mut command_start = true;
        for (i, c) in code_chars(rest) {
            if is_blank(c) && c != '\n' {
                continue;
            }
            let here = Cursor {
                text: self.text,
                i: self.i + i,
            };
            if command_start && here.at_esac() {
                self.i = here.i;
                return Ok(&rest[..i]);
            }
            refuse_fall_through(&rest[i..])?;
            if rest[i..].starts_with(";;") {
                self.i = here.i + 2;
                return Ok(&rest[..i]);
            }
            command_start = matches!(c, ';' | '\n' | '&' | '|' | '(');
        }
        Err(self.unterminated())
    }
}

fn refuse_fall_through(text: &str) -> Result<(), FrontendError> {
    let Some(form) = [";;&", ";&"].into_iter().find(|f| text.starts_with(f)) else {
        return Ok(());
    };
    Err(FrontendError::Parse(format!(
        "bashrs-frontend: bash `case` fall-through `{form}` is not modelled (v0.2.0); refusing \
         rather than shredding it into barewords. Terminate the arm with `;;`."
    )))
}

/// The `|`-separated patterns before an arm's `)`, kept verbatim, with the
/// optional `(` on the first.
fn parse_patterns(list: &str) -> Result<Vec<String>, FrontendError> {
    let patterns: Vec<String> = split_code(list, &['|'])
        .into_iter()
        .map(|p| trim_blanks(p).to_string())
        .collect();
    let bad = |p: &String| {
        let p = p.strip_prefix('(').unwrap_or(p);
        p.is_empty() || code_chars(trim_blanks(p)).any(|(_, c)| is_blank(c) || is_operator(c))
    };
    if patterns.iter().any(bad) {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `case` arm pattern list `{}` has an empty or malformed pattern \
             (a `case` nested in an arm is not supported)",
            trim_blanks(list)
        )));
    }
    Ok(patterns)
}

fn lower_case_word(word_tok: &str) -> Result<Expr, FrontendError> {
    match tokenize_line(word_tok)?.as_slice() {
        [tok] => lower_raw_token(tok),
        _ => Err(FrontendError::Parse(format!(
            "bashrs-frontend: `case` word `{word_tok}` must be a single token"
        ))),
    }
}
