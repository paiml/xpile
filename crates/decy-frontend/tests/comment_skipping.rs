//! `CFrontend::parse_and_lower` skips C comments before lexing. A line comment
//! runs to the newline (and the next line is lexed again); a block comment
//! runs to its first `*/`, including across lines. Text inside a comment that
//! the lexer could not read on its own (`@`, `$`) is never lexed.

use decy_frontend::CFrontend;
use std::path::Path;
use xpile_frontend::Frontend;
use xpile_meta_hir::{Expr, Item};

/// Lower `src` and return the integer literal its single function returns.
fn returned_int(src: &str) -> i64 {
    let module = match CFrontend.parse_and_lower(Path::new("comment.c"), src) {
        Ok(module) => module,
        Err(e) => panic!("`{src}` must lower, got {e:?}"),
    };
    let Item::Function(f) = &module.items[0] else {
        unreachable!("the fixture is a single function")
    };
    match &f.body.trailing_return {
        Expr::LitInt(v) => *v,
        other => panic!("`{src}` must return an integer literal, got {other:?}"),
    }
}

#[test]
fn a_line_comment_hides_unlexable_text_and_ends_at_the_newline() {
    assert_eq!(returned_int("int f(void) { // @ $ hidden\n return 7; }"), 7);
    assert_eq!(
        returned_int("int f(void) { // @ $ hidden\n return 11; }"),
        11
    );
}

#[test]
fn a_line_comment_at_end_of_file_is_skipped() {
    assert_eq!(returned_int("int f(void) { return 11; } // tail @ $"), 11);
}

#[test]
fn a_block_comment_hides_unlexable_text() {
    assert_eq!(returned_int("int f(void) { /* @ $ */ return 7; }"), 7);
    assert_eq!(
        returned_int("int f(void) { /* @ */ /* $ */ return 11; }"),
        11
    );
}

#[test]
fn a_block_comment_spans_lines_and_may_contain_stars() {
    let src = "int f(void) { /* a * b\n c ** d\n */ return 11; }";
    assert_eq!(returned_int(src), 11);
}

#[test]
fn an_empty_block_comment_is_skipped() {
    // `/**/`: the closing `*/` starts right after the opener, so the comment
    // has no body text at all.
    assert_eq!(returned_int("int f(void) { /**/ return 7; }"), 7);
}

#[test]
fn the_slash_of_the_opener_does_not_close_the_comment() {
    // `/*/` opens a comment; its `*/` is not a terminator. Only the later
    // `*/` ends it, so the `@` inside stays hidden.
    assert_eq!(returned_int("int f(void) { /*/ @ */ return 7; }"), 7);
    assert_eq!(returned_int("int f(void) { /*/ $ */ return 11; }"), 11);
}
