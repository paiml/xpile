//! The TOP-LEVEL `case … esac` statement.

use crate::block::parse_segment_seq;
use crate::keywords::first_word;
use crate::segments::segments_of;
use crate::tokenizer::tokenize_line;
use crate::words::lower_raw_token;
use xpile_frontend::FrontendError;
use xpile_meta_hir::{CaseArm, Expr, Stmt};

/// PMAT-1285: parse a TOP-LEVEL `case WORD in PAT) BODY ;; … esac`
/// beginning at line `start`, returning the built `Stmt::ShellCase` and
/// the index of the LINE just past the matching `esac`.
///
/// SLICE-1 SCOPE (honest boundary): only a TOP-LEVEL `case` — a `case`
/// nested inside a loop / `if` body is refused by `parse_segment_seq`
/// (the `;`-segment split there would mangle the arm `;;` separators).
/// Arm BODIES may themselves contain nested loops / conditionals (they
/// parse through the shared `parse_segment_seq`). The structural splits
/// (`;;` between arms, first `)` ending a pattern list) are not
/// quoting-aware; a `;;` / `)` inside a quoted pattern or a `$(…)`
/// mis-splits, but that degrades to a downstream parse error → clean
/// REFUSE, never a silent shred. `;&` / `;;&` (bash fall-through) is
/// REFUSED (PMAT-1371), not shredded — it is still unmodelled, but the
/// refusal is explicit rather than a bare `&` emitted into the arm body.
pub(crate) fn parse_case(lines: &[&str], start: usize) -> Result<(Stmt, usize), FrontendError> {
    let (region, next) = collect_case_region(lines, start)?;
    let joined = region.join("\n");
    let (word_tok, arms_text) = split_case(&joined)?;
    refuse_fall_through(arms_text)?;
    let word = lower_case_word(word_tok)?;
    let arms = parse_case_arms(arms_text)?;
    Ok((Stmt::ShellCase { word, arms }, next))
}

/// The lines from `start` through the matching `esac`, and the index of
/// the line just past it.
fn collect_case_region<'a, 'l>(
    lines: &'a [&'l str],
    start: usize,
) -> Result<(&'a [&'l str], usize), FrontendError> {
    // Collect region lines [start ..= matching `esac`], case-depth aware
    // (a nested `case` opener raises depth so the OUTER `esac` closes the
    // region; the nested `case` is then refused when its arm body is
    // parsed).
    let mut depth: i32 = 0;
    for (li, line) in lines.iter().enumerate().skip(start) {
        if closes_case_region(line, &mut depth) {
            return Ok((&lines[start..=li], li + 1));
        }
    }
    Err(FrontendError::Parse(format!(
        "bashrs-frontend: unterminated `case` starting at `{}` — no matching `esac`",
        lines[start]
    )))
}

/// Account for the `case` / `esac` words of one line; true at the `esac`
/// that brings the depth back to 0.
fn closes_case_region(line: &str, depth: &mut i32) -> bool {
    for part in line.split([';', '&', '|']) {
        match first_word(part.trim()) {
            "case" => *depth += 1,
            "esac" => {
                *depth -= 1;
                if *depth == 0 {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Split the region text `case WORD in <arms> esac` into the word token
/// and the arms text.
fn split_case(joined: &str) -> Result<(&str, &str), FrontendError> {
    // Region text: `case WORD in <arms> esac`. Strip the `case` head and
    // the `esac` tail; split off the header `WORD in`.
    let rest = joined
        .trim_start()
        .strip_prefix("case")
        .expect("caller dispatched on first_word == \"case\"")
        .trim_start();
    // WORD is the first whitespace-delimited token; `in` must follow.
    let word_tok = rest.split_whitespace().next().unwrap_or("");
    if word_tok.is_empty() {
        return Err(FrontendError::Parse(
            "bashrs-frontend: `case` has no word to match; write `case WORD in … esac`".to_string(),
        ));
    }
    let after_word = rest[word_tok.len()..].trim_start();
    let arms_and_esac = match after_word.strip_prefix("in") {
        Some(a) if a.is_empty() || a.starts_with(char::is_whitespace) => a.trim_start(),
        _ => {
            return Err(FrontendError::Parse(format!(
                "bashrs-frontend: `case {word_tok}` must be followed by `in`"
            )));
        }
    };
    let arms_text = match arms_and_esac.trim_end().strip_suffix("esac") {
        Some(a) => a.trim_end(),
        None => {
            return Err(FrontendError::Parse(
                "bashrs-frontend: malformed `case` — `esac` terminator not found where expected"
                    .to_string(),
            ));
        }
    };
    Ok((word_tok, arms_text))
}

fn refuse_fall_through(arms_text: &str) -> Result<(), FrontendError> {
    // PMAT-1371: REFUSE bash's fall-through arm terminators `;&` and `;;&`
    // rather than shredding them. This guard MUST run BEFORE the `;;` split
    // below: that split consumes the `;;` of `;;&` and leaves a bare `&`
    // glued to the NEXT arm's pattern, so a guard placed after it would see
    // only the `;&` form. Before this refusal both forms exited 0 and emitted
    // a bare `&` as a command (arm `a) echo A ;& b) echo B ;;` swallowed arm
    // `b` into arm `a`'s body); `bash -n` on the output failed with
    // "syntax error near unexpected token `&'".
    //
    // ONE `find(";&")` catches BOTH forms because `;;&` contains `;&` at
    // offset 1. A `;&` inside a quoted pattern or body does not reach here:
    // the (deliberately non-quoting-aware) `;`-segment split already refuses
    // such an arm downstream, so this guard widens no refusal surface.
    if let Some(off) = arms_text.find(";&") {
        let form = if arms_text[..off].ends_with(';') {
            ";;&"
        } else {
            ";&"
        };
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: bash `case` fall-through `{form}` is not modelled (v0.2.0); \
             refusing rather than shredding it into barewords. Terminate the arm with `;;`."
        )));
    }
    Ok(())
}

fn lower_case_word(word_tok: &str) -> Result<Expr, FrontendError> {
    // The matched word, lowered through the quoting-aware tokenizer
    // (so `$x` → `ShellVar`, `"$x"` → a QuotedString, …). Exactly one
    // token is expected.
    let word_tokens = tokenize_line(word_tok)?;
    let word = match word_tokens.as_slice() {
        [tok] => lower_raw_token(tok)?,
        _ => {
            return Err(FrontendError::Parse(format!(
                "bashrs-frontend: `case` word `{word_tok}` must be a single token"
            )));
        }
    };
    Ok(word)
}

fn parse_case_arms(arms_text: &str) -> Result<Vec<CaseArm>, FrontendError> {
    // Arms: split on `;;`; each chunk is `PAT1|PAT2) BODY`.
    let mut arms: Vec<CaseArm> = Vec::new();
    for chunk in arms_text.split(";;") {
        let chunk = chunk.trim();
        if chunk.is_empty() {
            continue;
        }
        arms.push(parse_case_arm(chunk)?);
    }
    if arms.is_empty() {
        return Err(FrontendError::Parse(
            "bashrs-frontend: `case … in … esac` has no arms".to_string(),
        ));
    }
    Ok(arms)
}

/// One trimmed, non-empty arm chunk.
fn parse_case_arm(chunk: &str) -> Result<CaseArm, FrontendError> {
    let Some(paren) = chunk.find(')') else {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `case` arm `{chunk}` has no `)` after its pattern list"
        )));
    };
    let pat_part = chunk[..paren].trim();
    let body_text = chunk[paren + 1..].trim();
    if pat_part.is_empty() {
        return Err(FrontendError::Parse(
            "bashrs-frontend: `case` arm has an empty pattern list before `)`".to_string(),
        ));
    }
    let patterns: Vec<String> = pat_part
        .split('|')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if patterns.is_empty() {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `case` arm pattern list `{pat_part}` is empty"
        )));
    }
    // Arm body — parsed through the shared recursive segment parser
    // (so a nested loop / conditional in the arm composes; a nested
    // `case` refuses).
    let (body, _end, _term) = parse_segment_seq(&segments_of(body_text)?, 0, &[])?;
    Ok(CaseArm { patterns, body })
}
