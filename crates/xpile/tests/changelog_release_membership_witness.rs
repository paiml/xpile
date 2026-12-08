//! XPILE-RELMEMBER-001 (PMAT-1496) — the released CHANGELOG section credited
//! v0.1.618 with fifteen slices that are not in the v0.1.618 tag.
//!
//! THE DEFECT. The release commit rolled `## [Unreleased]` into
//! `## [0.1.618] - 2026-07-31` and **did not open a replacement**. Work kept
//! merging — the tag was cut at `00:32` and slices landed all morning — and the
//! per-slice CHANGELOG convention kept writing an entry per arc. With no
//! `[Unreleased]` heading, every one of them landed under the only heading
//! available: the section describing a tag that does not contain them.
//!
//! Measured before the fix: `[0.1.618]` on `main` was **8,702 lines** against the
//! tagged section's **7,701**, and **15 of its 96 arc headings** (PMAT-1480
//! through PMAT-1494) cite ids unreachable from `v0.1.618^{commit}`.
//!
//! WHAT WAS *NOT* THE CAUSE, checked before it was asserted: `changelog_freshness`
//! assertion 3 requires an entry for every id whose commit touched **shipped
//! source** (`crates/*/src/**`, `contracts/**.yaml`). **Zero** of the fifteen
//! touched shipped source — they are docs/tests slices under the release freeze —
//! so that gate neither required these entries nor was violated by them. It
//! passes either way. The first draft of this file blamed it; measuring the
//! fifteen commits' touched paths refuted that. **A plausible mechanism is not a
//! cause until the mechanism is measured.**
//!
//! WHY IT MATTERS EVEN THOUGH THE PUBLISHED ARTIFACT IS SAFE. The publish runs
//! from a worktree checked out **at the tag**, so what reaches crates.io is the
//! tagged CHANGELOG and is correct. The damage is on `main` and permanent: the
//! release notes a reader sees on the default branch credit 0.1.618 with work it
//! never contained, and fifteen slices are filed under the wrong release forever
//! once the next roll happens. A release section is the one part of a CHANGELOG
//! that must never move again.
//!
//! THE INVARIANT IS HISTORICALLY CLEAN, WHICH IS WHY IT IS THE RIGHT ONE. Run over
//! every `## [x.y.z]` section back to `[0.1.587]` — roughly thirty sections — the
//! rule finds **zero** violations anywhere except `[0.1.618]`. It is not a new
//! convention being imposed; it is a property the project has always held and
//! only just broke.
//!
//! WHAT THIS FILE PINS.
//!
//! 1. **Every arc heading in a RELEASED section cites an id reachable from that
//!    section's own tag.** Fully derived — no version and no id is written down.
//!    It sharpens by itself: every release adds a section to the corpus.
//! 2. **If anything has merged since the newest tag, an `[Unreleased]` heading
//!    exists.** This is the poka-yoke for the root cause: forgetting to open the
//!    replacement section reds on the *next* merge instead of after fifteen.
//! 3. **`[Unreleased]`, when present, is the leading heading** and holds only
//!    post-tag work — so the fix cannot be undone by filing tagged work there.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

thread_local! {
    static GIT_CALLS: Cell<usize> = const { Cell::new(0) };
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/xpile has a workspace root two levels up")
        .to_path_buf()
}

fn changelog() -> &'static str {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        let p = workspace_root().join("CHANGELOG.md");
        std::fs::read_to_string(&p).expect("CHANGELOG.md is readable")
    })
}

fn git(args: &[&str]) -> Option<String> {
    GIT_CALLS.with(|c| c.set(c.get() + 1));
    let out = Command::new("git")
        .args(args)
        .current_dir(workspace_root())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `(heading name, section body)` in file order.
fn sections(body: &str) -> Vec<(String, &str)> {
    let marks: Vec<(usize, String)> = body
        .match_indices("\n## [")
        .filter_map(|(i, _)| {
            let rest = &body[i + 5..];
            rest.find(']').map(|e| (i + 1, rest[..e].to_string()))
        })
        .collect();
    let mut out = Vec::new();
    for (n, (start, name)) in marks.iter().enumerate() {
        let end = marks.get(n + 1).map(|(s, _)| *s).unwrap_or(body.len());
        out.push((name.clone(), &body[*start..end]));
    }
    assert!(
        out.len() > 20,
        "only {} `## [...]` sections parsed out of CHANGELOG.md; the heading scanner has gone \
         blind and every assertion below would range over almost nothing",
        out.len()
    );
    out
}

/// The id an arc CLAIMS as its own: the trailing `(PMAT-N)` of a `###` heading.
/// Prose mentions of other ids are references, not membership claims.
fn arc_ids(section_body: &str) -> Vec<String> {
    section_body
        .lines()
        .filter(|l| l.starts_with("### "))
        .filter_map(|l| {
            let t = l.trim_end();
            let close = t.strip_suffix(')')?;
            let open = close.rfind("(PMAT-")?;
            let id = &close[open + 1..];
            id.strip_prefix("PMAT-")
                .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
                .map(|_| id.to_string())
        })
        .collect()
}

struct TagIndex {
    /// `tag_name -> peeled commit SHA`.
    tags: HashMap<String, String>,
    /// Interned PMAT id strings indexed by bit position.
    id_list: Vec<String>,
    /// `commit SHA -> bitset of reachable PMAT id indices`.
    commit_bits: HashMap<String, Vec<u64>>,
}

fn parse_tag_refs(refs_out: &str) -> HashMap<String, String> {
    let mut tags: HashMap<String, String> = HashMap::new();
    for line in refs_out.lines() {
        let Some((sha, refname)) = line.split_once(' ') else {
            continue;
        };
        let Some(rest) = refname.strip_prefix("refs/tags/") else {
            continue;
        };
        if let Some(name) = rest.strip_suffix("^{}") {
            tags.insert(name.to_string(), sha.to_string());
        } else {
            tags.entry(rest.to_string())
                .or_insert_with(|| sha.to_string());
        }
    }
    tags
}

fn merge_parent_bits(parents: &str, commit_bits: &HashMap<String, Vec<u64>>) -> Vec<u64> {
    let mut bits: Vec<u64> = Vec::new();
    for parent in parents.split_whitespace() {
        let Some(pbits) = commit_bits.get(parent) else {
            continue;
        };
        if bits.len() < pbits.len() {
            bits.resize(pbits.len(), 0);
        }
        for (dst, src) in bits.iter_mut().zip(pbits.iter()) {
            *dst |= *src;
        }
    }
    bits
}

fn intern_id(
    id: String,
    id_list: &mut Vec<String>,
    id_to_idx: &mut HashMap<String, usize>,
) -> usize {
    if let Some(&i) = id_to_idx.get(&id) {
        return i;
    }
    let i = id_list.len();
    id_list.push(id.clone());
    id_to_idx.insert(id, i);
    i
}

fn set_msg_ids(
    bits: &mut Vec<u64>,
    msg: &str,
    id_list: &mut Vec<String>,
    id_to_idx: &mut HashMap<String, usize>,
) {
    for id in pmat_ids(msg) {
        let idx = intern_id(id, id_list, id_to_idx);
        let word = idx / 64;
        if bits.len() <= word {
            bits.resize(word + 1, 0);
        }
        bits[word] |= 1u64 << (idx % 64);
    }
}

impl TagIndex {
    fn build() -> Option<Self> {
        let tags = parse_tag_refs(&git(&["show-ref", "--tags", "--dereference"])?);
        if tags.is_empty() {
            return Some(Self {
                tags,
                id_list: Vec::new(),
                commit_bits: HashMap::new(),
            });
        }

        let log_out = git(&[
            "log",
            "--tags",
            "HEAD",
            "--topo-order",
            "--reverse",
            "--format=%x1e%H%x1f%P%x1f%s%n%b",
        ])?;

        let mut id_list: Vec<String> = Vec::new();
        let mut id_to_idx: HashMap<String, usize> = HashMap::new();
        let mut commit_bits: HashMap<String, Vec<u64>> = HashMap::new();

        for rec in log_out.split('\x1e') {
            let rec = rec.trim_start_matches('\n');
            if rec.is_empty() {
                continue;
            }
            let mut parts = rec.splitn(3, '\x1f');
            let (Some(sha), Some(parents)) = (parts.next(), parts.next()) else {
                continue;
            };
            let msg = parts.next().unwrap_or("");
            let mut bits = merge_parent_bits(parents, &commit_bits);
            set_msg_ids(&mut bits, msg, &mut id_list, &mut id_to_idx);
            commit_bits.insert(sha.to_string(), bits);
        }

        Some(Self {
            tags,
            id_list,
            commit_bits,
        })
    }

    fn ids_for_tag(&self, tag: &str) -> Option<BTreeSet<String>> {
        let sha = self.tags.get(tag)?;
        let bits = self.commit_bits.get(sha)?;
        let mut out = BTreeSet::new();
        for (w_idx, &word) in bits.iter().enumerate() {
            let mut w = word;
            while w != 0 {
                let tz = w.trailing_zeros() as usize;
                out.insert(self.id_list[w_idx * 64 + tz].clone());
                w &= w - 1;
            }
        }
        Some(out)
    }
}

fn tag_index() -> Option<&'static TagIndex> {
    static IDX: OnceLock<Option<TagIndex>> = OnceLock::new();
    IDX.get_or_init(TagIndex::build).as_ref()
}

/// Every PMAT id reachable from a tag's commit.
fn ids_in_tag(tag: &str) -> Option<BTreeSet<String>> {
    tag_index()?.ids_for_tag(tag)
}

/// Ids in `text` with `grep -oE 'PMAT-[0-9]+'` semantics: `PMAT-` then the
/// longest run of digits, wherever it occurs.
///
/// xpile#2142: this used to split on characters other than alphanumerics and
/// `-`, so an id cited only inside a hyphen-joined token
/// (`quorum-PMAT-2119.json`) was not "in" its tag. That shrank the reachable
/// set and could accuse a correct released section of claiming an arc its tag
/// does not contain. `changelog_freshness.rs` and
/// `release_story_derivation_witness.rs` (#2136) already count this way.
fn pmat_ids(text: &str) -> BTreeSet<String> {
    text.match_indices("PMAT-")
        .filter_map(|(at, _)| {
            let digits: String = text[at + 5..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            (!digits.is_empty()).then(|| format!("PMAT-{digits}"))
        })
        .collect()
}

#[test]
fn pmat_ids_counts_hyphen_joined_citations_like_the_sibling_gates() {
    // `quorum-PMAT-2119.json` and `Refs PMAT-1516)` are real spellings from
    // this repo's history; the rest are synthetic edge cases of the same kind.
    let msg = "docs(audit): quorum-PMAT-2119.json\nRefs PMAT-1516)\nPMAT-2120-done PMAT- PMAT-x";
    let got: Vec<String> = pmat_ids(msg).into_iter().collect();
    assert_eq!(got, ["PMAT-1516", "PMAT-2119", "PMAT-2120"]);
    // RED ARM, committed: the whole-token split this replaced misses the two
    // hyphen-joined ids on the same text, so this message separates them.
    let strict: BTreeSet<&str> = msg
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .filter(|t| {
            t.starts_with("PMAT-") && t.len() > 5 && t[5..].bytes().all(|b| b.is_ascii_digit())
        })
        .collect();
    assert!(
        !strict.contains("PMAT-2119") && !strict.contains("PMAT-2120"),
        "the message no longer separates the two tokenizers: {strict:?}"
    );
}

fn tag_exists(tag: &str) -> bool {
    tag_index()
        .map(|idx| idx.tags.contains_key(tag))
        .unwrap_or(false)
}

#[test]
fn no_released_section_claims_an_arc_that_is_not_in_its_tag() {
    // THE RULE. Derived end to end: no version literal, no id, no count.
    let body = changelog();
    let mut offences: Vec<String> = Vec::new();
    let mut checked_sections = 0usize;
    let mut checked_arcs = 0usize;
    let mut skipped: Vec<String> = Vec::new();

    for (name, sec) in sections(body) {
        if name == "Unreleased" {
            continue;
        }
        let tag = format!("v{name}");
        if !tag_exists(&tag) {
            skipped.push(tag);
            continue;
        }
        let reach = match ids_in_tag(&tag) {
            Some(r) => r,
            None => {
                skipped.push(tag);
                continue;
            }
        };
        checked_sections += 1;
        for id in arc_ids(sec) {
            checked_arcs += 1;
            if !reach.contains(&id) {
                offences.push(format!("[{name}] claims {id}, which is not in {tag}"));
            }
        }
    }

    // NON-VACUITY. Without history (an extracted `.crate`) there is nothing to
    // check; with it, the corpus must be substantial or this rule has gone blind.
    if checked_sections == 0 {
        eprintln!(
            "warning: no release tag is present in this checkout ({} skipped); \
             XPILE-RELMEMBER-001's membership half did not run.",
            skipped.len()
        );
        return;
    }
    assert!(
        checked_sections >= 5 && checked_arcs >= 30,
        "the membership rule ranged over only {checked_sections} section(s) and {checked_arcs} \
         arc heading(s); the `### … (PMAT-N)` convention or the tag naming has changed and this \
         gate has stopped seeing the corpus"
    );

    assert!(
        offences.is_empty(),
        "\na RELEASED CHANGELOG section claims arcs that its own tag does not contain:\n  {}\n\n\
         Checked {checked_arcs} arc headings across {checked_sections} released sections. A \
         released section must never move again, so work merged AFTER a tag belongs under \
         `## [Unreleased]`, not under the section naming that tag. If the release commit rolled \
         `[Unreleased]` away without opening a replacement, open one and re-file these entries — \
         do not delete them.",
        offences.join("\n  ")
    );
}

#[test]
fn an_unreleased_heading_exists_whenever_work_has_merged_since_the_newest_tag() {
    // THE POKA-YOKE FOR THE ROOT CAUSE. The release commit is allowed to leave no
    // `[Unreleased]` — for exactly as long as nothing else has merged. The first
    // commit after the tag makes the section mandatory, so forgetting it reds
    // immediately rather than after fifteen slices.
    let Some(newest) = git(&["describe", "--tags", "--abbrev=0"]).map(|s| s.trim().to_string())
    else {
        eprintln!("warning: no tags in this checkout; the [Unreleased]-presence half did not run.");
        return;
    };
    let Some(since) = git(&["log", "--oneline", &format!("{newest}^{{commit}}..HEAD")]) else {
        eprintln!("warning: `git log` unavailable; the [Unreleased]-presence half did not run.");
        return;
    };
    let n = since.lines().filter(|l| !l.trim().is_empty()).count();
    let has = changelog().contains("\n## [Unreleased]");
    assert!(
        n == 0 || has,
        "{n} commit(s) have merged since {newest} and CHANGELOG.md has no `## [Unreleased]` \
         heading, so every new entry must land under a RELEASED section — which is how \
         `[0.1.618]` came to claim 15 arcs it does not contain (PMAT-1496). Open an \
         `## [Unreleased]` section above the newest release heading."
    );
}

#[test]
fn unreleased_is_the_leading_section_and_holds_only_post_tag_work() {
    let body = changelog();
    let secs = sections(body);
    let Some(pos) = secs.iter().position(|(n, _)| n == "Unreleased") else {
        return; // legitimately absent immediately after a roll
    };
    assert_eq!(
        pos,
        0,
        "`## [Unreleased]` is section {} of the CHANGELOG; it must lead, or a reader takes the \
         release above it as current",
        pos + 1
    );

    // Its arcs must NOT be in the newest tag — otherwise released work is being
    // re-filed as unreleased, which is this fix run backwards.
    let Some(newest) = git(&["describe", "--tags", "--abbrev=0"]).map(|s| s.trim().to_string())
    else {
        return;
    };
    let Some(reach) = ids_in_tag(&newest) else {
        return;
    };
    let leaked: Vec<String> = arc_ids(secs[0].1)
        .into_iter()
        .filter(|id| reach.contains(id))
        .collect();
    assert!(
        leaked.is_empty(),
        "`## [Unreleased]` claims {} arc(s) that ARE in {newest}: {leaked:?}. Released work must \
         stay in its release section.",
        leaked.len()
    );
}

#[test]
fn the_rule_detects_a_constructed_violation() {
    // RED-HALF-IN-GATE. The assertions above pass over a repaired CHANGELOG, which
    // proves nothing about whether they can fail. This runs the detection logic
    // against a synthetic section so the rule can never be silently satisfied by
    // a shape it cannot parse.
    let synthetic = "\n## [9.9.9] - 2099-01-01\n\n\
        ### A real arc that is in the tag (PMAT-0001)\n\nbody\n\n\
        ### An arc merged after the tag (PMAT-9999)\n\nbody\n";
    let ids = arc_ids(synthetic);
    assert_eq!(
        ids,
        vec!["PMAT-0001".to_string(), "PMAT-9999".to_string()],
        "the arc-heading parser did not extract both ids from a well-formed section; the real \
         rule is therefore blind to the same shape"
    );
    let reach: BTreeSet<String> = ["PMAT-0001".to_string()].into_iter().collect();
    let offending: Vec<&String> = ids.iter().filter(|i| !reach.contains(*i)).collect();
    assert_eq!(
        offending.len(),
        1,
        "the membership check did not flag the arc absent from the tag"
    );

    // And a heading with no trailing citation is not a membership claim — the
    // false-positive half. `### Fixed` and `### Added` must not be treated as arcs.
    assert!(
        arc_ids("### Fixed\n### Added\n### Known divergences\n").is_empty(),
        "bare `###` headings are being read as arc membership claims"
    );
}

#[test]
fn membership_scan_uses_o1_git_invocations() {
    let before_build = GIT_CALLS.with(Cell::get);
    let Some(index) = TagIndex::build() else {
        return;
    };
    let build_calls = GIT_CALLS.with(Cell::get) - before_build;
    assert!(
        (1..=2).contains(&build_calls),
        "TagIndex::build invoked git {build_calls} time(s); expected 1..=2 O(1) calls"
    );

    // Warm the shared OnceLock index outside the probe window so test execution
    // order cannot cause double-counting or mask per-tag git calls.
    let _ = tag_exists("__warmup__");

    let before_probe = GIT_CALLS.with(Cell::get);
    let body = changelog();
    let mut probed = 0usize;
    for (name, _) in sections(body).into_iter().take(15) {
        if name == "Unreleased" {
            continue;
        }
        let tag = format!("v{name}");
        if tag_exists(&tag) {
            let ids = ids_in_tag(&tag);
            assert_eq!(ids, index.ids_for_tag(&tag));
            probed += 1;
        }
    }
    let probe_calls = GIT_CALLS.with(Cell::get) - before_probe;
    if probed == 0 {
        return;
    }
    assert_eq!(
        probe_calls, 0,
        "probing {probed} release tags invoked git {probe_calls} time(s); expected 0 after index is built"
    );

    // Equivalence check: DAG-indexed ids_in_tag must match a direct single-tag
    // `git log` bit-for-bit on the newest tag.
    if let Some(newest) = git(&["describe", "--tags", "--abbrev=0"]).map(|s| s.trim().to_string()) {
        let direct = git(&["log", "--format=%s%n%b", &format!("{newest}^{{commit}}")])
            .map(|log| pmat_ids(&log))
            .expect("direct git log for newest tag");
        let indexed = ids_in_tag(&newest).expect("indexed ids for newest tag");
        assert_eq!(
            indexed, direct,
            "DAG-indexed ids_in_tag({newest}) diverged from direct git log"
        );
    }
}
