//! Pins the header and binary-row layout written by the public
//! `spirv_text_summary`.
//!
//! The version and word-count headers are each checked with two different
//! inputs, the magic line is checked with `SPIRV_MAGIC`, and the row
//! boundary is checked one word on each side of eight.

use xpile_spirv_codegen::{spirv_text_summary, SPIRV_MAGIC, SUMMARY_BINARY_LINE_PREFIX};

/// Return the `;b ` rows of a summary, without the prefix.
fn binary_rows(summary: &str) -> Vec<&str> {
    summary
        .lines()
        .filter_map(|line| line.strip_prefix(SUMMARY_BINARY_LINE_PREFIX))
        .collect()
}

/// Return the first header line that starts with `key`, or fail the test.
fn header_line<'a>(summary: &'a str, key: &str) -> &'a str {
    summary
        .lines()
        .find(|line| line.starts_with(key))
        .unwrap_or_else(|| panic!("no `{key}` line in:\n{summary}"))
}

#[test]
fn version_header_reads_major_and_minor_from_word_one() {
    // Two version words that differ in both fields. The minor 16 sits one
    // step past the 4-bit boundary, so a 4-bit mask fails the second case.
    let cases = [(0x0001_0300_u32, "1.3"), (0x0002_1000_u32, "2.16")];
    for (version_word, expected) in cases {
        let words = [SPIRV_MAGIC, version_word, 0, 1, 0];
        let summary = spirv_text_summary(&words, "");
        assert_eq!(
            header_line(&summary, "; Version:"),
            format!("; Version:   {expected}"),
            "version word {version_word:#010x} must render as {expected}"
        );
    }
}

#[test]
fn words_header_counts_every_word_and_names_the_magic() {
    for len in [5_usize, 12] {
        let mut words = vec![SPIRV_MAGIC, 0x0001_0300, 0, 1];
        words.resize(len, 7);
        let summary = spirv_text_summary(&words, "");
        assert_eq!(
            header_line(&summary, "; Words:"),
            format!("; Words:     {len}"),
            "a {len}-word stream must say so"
        );
        assert_eq!(
            header_line(&summary, "; Magic:"),
            "; Magic:     0x07230203",
            "the magic line must print the first word in eight hex digits"
        );
    }
}

#[test]
fn binary_rows_hold_eight_words_and_start_a_new_row_at_nine() {
    // Eight words fill exactly one row, which is the boundary itself.
    let eight: Vec<u32> = (0..8).map(|i| 0x0100_0000 + i).collect();
    let summary = spirv_text_summary(&eight, "");
    let rows = binary_rows(&summary);
    assert_eq!(rows.len(), 1, "8 words must fill one row:\n{summary}");
    assert_eq!(
        rows[0],
        "01000000 01000001 01000002 01000003 01000004 01000005 01000006 01000007"
    );

    // One word over the boundary opens a second row holding that word alone.
    let nine: Vec<u32> = (0..9).map(|i| 0x0100_0000 + i).collect();
    let summary = spirv_text_summary(&nine, "");
    let rows = binary_rows(&summary);
    assert_eq!(
        rows.len(),
        2,
        "9 words must spill into a second row:\n{summary}"
    );
    assert_eq!(
        rows[0],
        "01000000 01000001 01000002 01000003 01000004 01000005 01000006 01000007"
    );
    assert_eq!(rows[1], "01000008");
}
