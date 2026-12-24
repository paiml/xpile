//! POSIX shell frontend for xpile (sh / bash / zsh) — the bashrs merger
//! (see `docs/specifications/sub/bashrs-merger.md`).
//!
//! `parse_and_lower` is a real POSIX-shell line parser. `lowers_input()`
//! is true, and `claims_drift.rs` MEASURES that by running this frontend
//! against a real `.sh` program. It handles:
//!
//!   * The FLAT-command subset — `'…'` / `"…"` quoting, `$VAR`,
//!     `$(…)` and backtick command substitution, pipelines, and
//!     single-value assignment (PMAT-085..092, PMAT-119).
//!   * The full v0.1.0 CONTROL-FLOW surface, single-line and
//!     multi-line, arbitrarily NESTED: `for … in`, `while` / `until`
//!     (PMAT-1268 / 1276 / 1281), `if` / `elif` / `else`
//!     (PMAT-1283 / 1284), and TOP-LEVEL `case` (PMAT-1285). These
//!     lower to `Stmt::ShellLoop` / `Stmt::ShellIf` / `Stmt::ShellCase`
//!     and round-trip byte-identically through `bashrs-backend`.
//!
//! Everything outside that surface REFUSES with a `FrontendError`
//! rather than shredding into barewords — `;&` / `;;&` fall-through and
//! here-documents in every spelling (PMAT-1371 / 1377), and the
//! build-driver dialects below. Conditions and `case` patterns are
//! captured VERBATIM as opaque strings and printed back unchanged; they
//! are not modelled structurally (v0.2.0).
//!
//! ## What is ROUTED but not handled
//!
//! `Makefile`, `Dockerfile` and `*.mk` are matched by the
//! `Frontend::matches_path` override (PMAT-038) and then REFUSED by
//! `parse_and_lower` (PMAT-1420): there is no Makefile dialect and no
//! Dockerfile dialect, and lowering one as shell discards the
//! target/recipe structure. They stay routed here so the refusal can
//! name the missing dialect instead of degrading to "no frontend
//! handles `.mk`", and they are declared in `refused_claims()` so
//! `xpile info` and the book do not print them flush with the three
//! extensions that work.

mod block;
mod case;
mod flat;
mod keywords;
mod pipes;
mod segments;
mod splice;
mod tokenizer;
mod words;

use crate::block::parse_block;
use crate::case::parse_case;
use crate::flat::lower_flat_line;
use crate::keywords::{control_flow_keyword, first_word};
use crate::splice::splice_line_continuations;
#[cfg(test)]
use crate::{
    pipes::line_has_unambiguous_pipe,
    tokenizer::{tokenize_line, RawToken},
    words::{is_posix_identifier, lower_raw_token, lower_token},
};
use std::path::Path;
use xpile_frontend::{Frontend, FrontendError};
use xpile_meta_hir::{Block, Expr, Function, Item, Module, SourceLang, Stmt, Type};
#[cfg(test)]
use xpile_meta_hir::{LoopKind, QuotingStrategy};

/// PMAT-1420: name the BUILD-DRIVER dialect a path claims, if any.
///
/// `matches_path` routes `*.mk` / `Makefile` / `Dockerfile` to this
/// frontend, but there is no Makefile dialect and no Dockerfile
/// dialect — `parse_and_lower` is a POSIX-shell line parser. Routing
/// them and then LOWERING them applies shell semantics to a file that
/// does not have them, which is why this returns the dialect NAME for
/// a refusal rather than a bool: the diagnostic has to say which
/// dialect is missing, not merely that something failed.
///
/// The match set is exactly the set `matches_path` claims — no wider.
/// `Makefile.in` / `Dockerfile.dev` are deliberately NOT claimed by
/// `matches_path` (see `matches_path_rejects_unrelated_files`) and so
/// are deliberately not named here either; widening one without the
/// other would make the two disagree about what this frontend owns.
fn build_driver_dialect(path: &Path) -> Option<&'static str> {
    if path.extension().and_then(|e| e.to_str()) == Some("mk") {
        return Some("Makefile");
    }
    match path.file_name().and_then(|n| n.to_str()) {
        Some("Makefile") => Some("Makefile"),
        Some("Dockerfile") => Some("Dockerfile"),
        _ => None,
    }
}

/// PMAT-1420: the refusal of a path that `build_driver_dialect` names.
fn refuse_build_driver_dialect(path: &Path) -> Result<(), FrontendError> {
    // PMAT-1420: REFUSE the build-driver dialects this frontend
    // ROUTES but does not implement. `sub/bashrs-merger.md`
    // advertised "`Makefile`, `*.mk` → bashrs-frontend (Makefile
    // dialect)"; no such dialect exists, so every recipe line was
    // lowered as a top-level POSIX command and the target/recipe
    // structure — the whole point of a Makefile — was discarded.
    //
    // MEASURED, not asserted (`Makefile` with `all:`/`clean:`/
    // `test:` recipes, exit 0 on BOTH sides, `sh -n` clean):
    //   make            -> prints "building",  out.txt EXISTS
    //   emitted `sh`    -> prints "building"
    //                             + "running-tests", out.txt GONE
    // because the emit runs EVERY recipe unconditionally, in one
    // shell, in file order — including the `clean` target `make`
    // was never asked for. `--target forjar` then wraps that same
    // script in a `type: file` at /usr/local/bin/<n>.sh mode 0755
    // plus a `type: task` that RUNS it. A tab-significant,
    // target-scoped, lazily-expanded language does not become a
    // shell script by being trimmed line-by-line: `$(RM) x` is
    // variable expansion in make and COMMAND SUBSTITUTION in sh.
    //
    // Refusing (PMAT-1371/1377's here-doc precedent) rather than
    // coercing, per PMAT-1395: making shredded output *run* is how
    // a silent wrong answer gets installed. Over-refusal bound is
    // structural, not a guess — `shell_artifact_policy_witness.rs`
    // invariant 1 derives from `git ls-files` that ZERO
    // Makefile/Dockerfile is tracked, so this arm cannot regress a
    // tracked artifact.
    if let Some(dialect) = build_driver_dialect(path) {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: `{}` is a {dialect}, and there is no {dialect} dialect — \
                 this frontend is a POSIX-shell line parser. Lowering it as shell discards \
                 the target/recipe structure and runs every recipe unconditionally (a \
                 `clean:` target executes even when only `all` was requested), so it \
                 REFUSES rather than silently shredding. The {dialect} dialect is v0.2.0 \
                 work; see docs/specifications/sub/bashrs-merger.md.",
            path.display()
        )));
    }
    Ok(())
}

/// Lower the trimmed logical lines of a script, in order.
fn lower_lines(trimmed_lines: &[&str]) -> Result<Vec<Stmt>, FrontendError> {
    let mut trimmed_lines = trimmed_lines.to_vec();
    let mut stmts: Vec<Stmt> = Vec::new();
    let mut i = 0;
    while i < trimmed_lines.len() {
        let line = trimmed_lines[i];
        // Blank lines and comment lines are skipped. So is a shebang: not a
        // command, just an interpreter directive.
        if line.is_empty() || line.starts_with('#') {
            i += 1;
            continue;
        }
        let (stmt, next) = lower_line_at(&mut trimmed_lines, i)?;
        stmts.extend(stmt);
        i = next;
    }
    Ok(stmts)
}

/// The statement that starts at `trimmed_lines[i]`, a line that is
/// neither blank nor a comment, and the index of the line to read next.
fn lower_line_at(
    trimmed_lines: &mut [&str],
    i: usize,
) -> Result<(Option<Stmt>, usize), FrontendError> {
    let line = trimmed_lines[i];
    if matches!(first_word(line), "for" | "while" | "until" | "if") {
        let (block_stmt, close_line, rest) = parse_block(trimmed_lines, i)?;
        trimmed_lines[close_line] = rest;
        return Ok((Some(block_stmt), close_line));
    }
    // PMAT-1285: a top-level `case WORD in … esac`. It needs raw
    // lines (the `;`-segment split would mangle arm `;;`), so it
    // is parsed here rather than through the segment machinery;
    // a `case` nested in a loop/if body is refused downstream.
    if first_word(line) == "case" {
        let (case_stmt, next) = parse_case(trimmed_lines, i)?;
        return Ok((Some(case_stmt), next));
    }
    // PMAT-989: REFUSE the remaining shell control-flow (`case`,
    // and any stray `do`/`done`/`then`/`elif`/`else`/`fi`/`esac`
    // keyword, or a for/while/until/if keyword appearing after a
    // `;` on a compound line rather than at line start) instead
    // of silently shredding it into barewords. `case` (and
    // `elif` chains) are the v0.2.0 job.
    if let Some(kw) = control_flow_keyword(line) {
        return Err(FrontendError::Parse(format!(
            "bashrs-frontend: unsupported shell control-flow (a `case` nested in a \
                     block body, a stray `esac`/`elif`/`then`/`fi`/`do`/`done`, or a \
                     control-flow keyword after a `;` on a compound line) — top-level \
                     `for`/`while`/`until` loops, `if`/`then`/`elif`/`else`, and `case` \
                     are handled, but the rest refuses rather than silently shredding into \
                     barewords. Offending keyword `{kw}` at line `{line}`."
        )));
    }
    // Flat (non-control-flow) command line.
    Ok((lower_flat_line(line)?, i + 1))
}

/// Wrap the statements of the script at `path` in its `Module`.
fn module_of(path: &Path, stmts: Vec<Stmt>) -> Module {
    // Wrap the parsed command sequence in a synthetic `main`
    // function whose body holds the Stmt::Cmds. The function's
    // return type is `Type::I64` representing the script's exit
    // status; the trailing return literal `0` means "exit 0 by
    // default". This is the simplest meta-HIR shape that lets
    // shell scripts coexist with the existing function-centric
    // Module structure; if Layer B grows a richer `Item` taxonomy
    // (e.g., `Item::ShellScript`), this synthetic wrapper goes
    // away.
    let module_name = path
        .file_stem()
        .or_else(|| path.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let items = if stmts.is_empty() {
        // Empty file → still emit an empty `main` so the module
        // structure stays uniform. bashrs-backend handles both
        // shapes.
        Vec::new()
    } else {
        vec![Item::Function(Function {
            name: "main".to_string(),
            params: Vec::new(),
            return_type: Type::I64,
            body: Block {
                stmts,
                trailing_return: Expr::LitInt(0),
            },
        })]
    };
    Module {
        name: module_name,
        source_lang: SourceLang::Shell,
        items,
        ffi_boundaries: Vec::new(),
    }
}

pub struct BashrsFrontend;

impl Frontend for BashrsFrontend {
    fn name(&self) -> &'static str {
        "bashrs"
    }

    /// Shell-dialect extensions. Extensionless special-named files
    /// (`Makefile`, `Dockerfile`) are handled by the
    /// `matches_path` override below.
    fn extensions(&self) -> &[&'static str] {
        &["sh", "bash", "zsh", "mk"]
    }

    /// PMAT-1433: the three BUILD-DRIVER spellings `build_driver_dialect`
    /// names. They stay CLAIMED (so the refusal can say which dialect is
    /// missing, per PMAT-1420) but they do not lower, and until this method
    /// existed nothing said so: `lowers_input()` is `true` because `.sh`
    /// lowers, so `xpile info` printed `bashrs (sh, bash, zsh, mk)` flush with
    /// the three that work and `book/src/reference/frontends.md` published
    /// `.mk` under "Real POSIX parser".
    ///
    /// This list must equal `build_driver_dialect`'s match set — the witness
    /// checks it by BEHAVIOUR (every spelling here refuses, every other
    /// claimed spelling lowers), so implementing the Makefile dialect reds
    /// until the entry is removed.
    fn refused_claims(&self) -> &[&'static str] {
        &["*.mk", "Makefile", "Dockerfile"]
    }

    /// PMAT-038: extend the default extension-based match with the
    /// extensionless `Makefile` / `Dockerfile` cases. The bashrs
    /// domain is unique in xpile for having canonical filenames
    /// without dotted extensions, so it's the one place we need a
    /// non-default `matches_path`. All other frontends fall through
    /// to the trait's default impl (pure extension match) and behave
    /// unchanged.
    fn matches_path(&self, path: &Path) -> bool {
        // Default behaviour first: extension match against our
        // declared list. Mirrors the trait's default body so future
        // additions to `extensions()` automatically pick up here.
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext_str| self.extensions().contains(&ext_str))
            .unwrap_or(false)
        {
            return true;
        }
        // Then extensionless exact-name match. These are the two
        // canonical filenames the bashrs domain ROUTES per
        // `sub/bashrs-merger.md` Layer A. PMAT-1420: routing them is
        // not the same as handling them — there is no Makefile or
        // Dockerfile dialect, so `parse_and_lower` REFUSES both (and
        // `*.mk`) rather than lowering them as POSIX shell. They stay
        // routed here so the refusal can name the missing dialect
        // instead of degrading to "no frontend handles `.mk`".
        matches!(
            path.file_name().and_then(|n| n.to_str()),
            Some("Makefile") | Some("Dockerfile")
        )
    }

    fn parse_and_lower(&self, path: &Path, source: &str) -> Result<Module, FrontendError> {
        refuse_build_driver_dialect(path)?;
        // PMAT-039: minimum-viable Layer B parser. Each non-empty,
        // non-comment line is split by whitespace; the first token
        // becomes `Stmt::Cmd::program`, the rest become
        // `Stmt::Cmd::args`. This is intentionally NOT a real shell
        // parser — no quoting, no variables, no command substitution,
        // no pipes / redirections / loops. The point is to demonstrate
        // the Layer B IR carries shell semantics end-to-end; the real
        // parser (with the full bashrs corpus and ShellCheck-compatible
        // verifier) folds in at v0.2.0.
        //
        // Shebang lines (`#!/...`) are skipped — they're meta, not a
        // shell statement to execute. Per-line `#` comments are also
        // skipped. Inline `#` comments (e.g., `echo hi  # noisy`) are
        // NOT supported yet — the args would include the `#` token.
        //
        // PMAT-086: POSIX backslash-newline line continuation is
        // handled BEFORE `.lines()` splitting. The splicing happens
        // at the source level, so a multi-line command like
        //     echo \
        //       foo bar
        // is treated as a single logical line `echo foo bar`.
        let spliced = splice_line_continuations(source);
        // PMAT-1268/1276/1281: the TOP level stays line-based (so a
        // top-level `;` keeps its pre-1281 literal-passthrough
        // behaviour and quoted `;` / `$(…)` are unaffected). A
        // `for`/`while`/`until` line routes to `parse_loop`, which
        // collects the loop region and parses it — including
        // arbitrarily NESTED loops — via the recursive segment parser,
        // returning the LINE index just past the matching `done`.
        let trimmed_lines: Vec<&str> = spliced.lines().map(str::trim).collect();
        let stmts = lower_lines(&trimmed_lines)?;
        Ok(module_of(path, stmts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn name_is_bashrs() {
        assert_eq!(BashrsFrontend.name(), "bashrs");
    }

    #[test]
    fn extensions_cover_posix_shell_dialects() {
        let exts = BashrsFrontend.extensions();
        for needle in &["sh", "bash", "zsh", "mk"] {
            assert!(
                exts.contains(needle),
                "BashrsFrontend should recognise `.{needle}`; got {exts:?}"
            );
        }
    }

    #[test]
    fn parse_and_lower_empty_input_yields_empty_items() {
        // Edge case: an empty / whitespace-only file produces no
        // Stmt::Cmd, so we don't synthesise the main function at
        // all. bashrs-backend handles this and emits a well-formed
        // POSIX file with the "(no commands)" diagnostic.
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/empty.sh"), "")
            .expect("empty input");
        assert_eq!(module.name, "empty");
        assert_eq!(module.source_lang, SourceLang::Shell);
        assert!(module.items.is_empty());
    }

    #[test]
    fn parse_and_lower_lowers_each_line_to_stmt_cmd() {
        // PMAT-039 load-bearing: each non-blank, non-comment line
        // becomes one Stmt::Cmd. Order is preserved. Shebang and
        // `#` lines are stripped.
        use xpile_meta_hir::{Item, Stmt};
        let source = "\
#!/bin/sh
# a comment
echo hello world

ls /tmp
# another comment
pwd
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/three_lines.sh"), source)
            .expect("lower three-line script");
        assert_eq!(module.items.len(), 1, "expected one synthesised function");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        assert_eq!(f.name, "main");
        assert_eq!(f.body.stmts.len(), 3, "expected 3 Stmt::Cmd entries");

        // Order matters.
        // PMAT-042: each arg is now an `Expr::LitStr`.
        use xpile_meta_hir::Expr;
        let stmt0 = &f.body.stmts[0];
        let stmt1 = &f.body.stmts[1];
        let stmt2 = &f.body.stmts[2];
        if let Stmt::Cmd { program, args } = stmt0 {
            assert_eq!(program, "echo");
            assert_eq!(
                args,
                &vec![
                    Expr::LitStr("hello".to_string()),
                    Expr::LitStr("world".to_string()),
                ]
            );
        } else {
            panic!("expected Cmd at [0], got {stmt0:?}");
        }
        if let Stmt::Cmd { program, args } = stmt1 {
            assert_eq!(program, "ls");
            assert_eq!(args, &vec![Expr::LitStr("/tmp".to_string())]);
        } else {
            panic!("expected Cmd at [1], got {stmt1:?}");
        }
        if let Stmt::Cmd { program, args } = stmt2 {
            assert_eq!(program, "pwd");
            assert!(args.is_empty());
        } else {
            panic!("expected Cmd at [2], got {stmt2:?}");
        }
    }

    #[test]
    fn parse_and_lower_skips_pure_whitespace_and_comments() {
        // Only blank-or-comment lines → no items.
        let source = "\
#!/bin/sh
# only comments


# trailing
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/comments.sh"), source)
            .expect("lower comments-only script");
        assert!(
            module.items.is_empty(),
            "expected empty items for comments-only script; got {} items",
            module.items.len()
        );
    }

    #[test]
    fn matches_path_accepts_dotted_extensions() {
        // PMAT-038: the override must preserve the default
        // extension-match behaviour for `.sh` / `.bash` / `.zsh` /
        // `.mk`. If anyone tightens the override and accidentally
        // drops one of these, this fires.
        for path in &[
            "/tmp/foo.sh",
            "/tmp/foo.bash",
            "/tmp/foo.zsh",
            "/tmp/foo.mk",
            "/usr/local/bin/script.sh",
        ] {
            assert!(
                BashrsFrontend.matches_path(&PathBuf::from(path)),
                "expected match on {path}"
            );
        }
    }

    #[test]
    fn matches_path_accepts_extensionless_makefile_and_dockerfile() {
        // PMAT-038: the load-bearing claim of the override —
        // extensionless canonical filenames route through
        // bashrs-frontend.
        for path in &[
            "Makefile",
            "Dockerfile",
            "/home/user/project/Makefile",
            "./build/Dockerfile",
        ] {
            assert!(
                BashrsFrontend.matches_path(&PathBuf::from(path)),
                "expected match on {path}"
            );
        }
    }

    #[test]
    fn matches_path_rejects_unrelated_files() {
        // Negative test: ensure the override doesn't grab unrelated
        // files. The .py / .c / .rs cases are the most important
        // because false-positives here would steal dispatch from
        // the python / c / (future) rust frontends.
        for path in &[
            "/tmp/foo.py",
            "/tmp/foo.c",
            "/tmp/foo.rs",
            "/tmp/foo.lean",
            "/tmp/Cargo.toml",
            "/tmp/README.md",
            "/tmp/no_extension_unrelated_name",
            // Substring traps: `Makefile.in` and `Dockerfile.dev`
            // are conventional auxiliary filenames; we don't claim
            // them at v0.1.0 because they typically aren't the
            // canonical syntax bashrs handles.
            "/tmp/Makefile.in",
            "/tmp/Dockerfile.dev",
        ] {
            assert!(
                !BashrsFrontend.matches_path(&PathBuf::from(path)),
                "should NOT match {path}"
            );
        }
    }

    /// PMAT-1420: the routed-but-unimplemented build-driver dialects
    /// REFUSE instead of lowering as POSIX shell.
    #[test]
    fn parse_and_lower_refuses_routed_build_driver_dialects() {
        // Every one of these is claimed by `matches_path` above, so
        // without this arm they reach the shell line parser.
        let cases: &[(&str, &str)] = &[
            ("Makefile", "Makefile"),
            ("/home/user/project/Makefile", "Makefile"),
            ("./build/rules.mk", "Makefile"),
            ("/tmp/foo.mk", "Makefile"),
            ("Dockerfile", "Dockerfile"),
            ("./build/Dockerfile", "Dockerfile"),
        ];
        for (path, dialect) in cases {
            let p = PathBuf::from(path);
            assert!(
                BashrsFrontend.matches_path(&p),
                "precondition: {path} must still ROUTE here (else the refusal is unreachable \
                 and this test proves nothing)"
            );
            let err = BashrsFrontend
                .parse_and_lower(&p, MAKEFILE_SHAPED_SOURCE)
                .expect_err("build-driver dialect must be REFUSED, not lowered as shell");
            let msg = format!("{err:?}");
            assert!(
                msg.contains(&format!("no {dialect} dialect")),
                "refusal must name the missing {dialect} dialect, got: {msg}"
            );
        }
    }

    /// The bytes used above, chosen because they lower CLEANLY as
    /// shell — no quoting, no `$(...)`, no here-doc. If the corpus
    /// refused for one of those unrelated reasons the test above
    /// would pass vacuously.
    const MAKEFILE_SHAPED_SOURCE: &str = "\
all:
\techo building
\ttouch out.txt

clean:
\trm -f out.txt
";

    /// PMAT-1420 ANTI-VACUITY, the load-bearing half: the SAME BYTES
    /// under a `.sh` path still lower to Ok. That is what makes the
    /// refusal above attributable to the DIALECT GUARD rather than to
    /// some unrelated parse failure in the corpus — the discriminator
    /// is the filename and nothing else.
    #[test]
    fn same_bytes_under_a_shell_path_still_lower() {
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/recipe.sh"), MAKEFILE_SHAPED_SOURCE)
            .expect(
                "the refusal must be keyed on the build-driver filename, not on this source \
                 failing to parse — if this errors, the refusal test above is vacuous",
            );
        assert!(
            !module.items.is_empty(),
            "the shell path must actually lower these lines, not yield an empty module"
        );
    }

    /// The guard must not widen past what `matches_path` claims.
    /// `Makefile.in` / `Dockerfile.dev` are explicitly NOT routed here
    /// (`matches_path_rejects_unrelated_files`), so if someone hands
    /// one straight to `parse_and_lower` it keeps its pre-1420
    /// behaviour rather than acquiring a refusal the router disagrees
    /// with.
    #[test]
    fn build_driver_guard_does_not_widen_past_matches_path() {
        for path in &["/tmp/Makefile.in", "/tmp/Dockerfile.dev"] {
            let p = PathBuf::from(path);
            assert!(
                !BashrsFrontend.matches_path(&p),
                "precondition: {path} is not routed here"
            );
            assert!(
                build_driver_dialect(&p).is_none(),
                "{path} must not be claimed by the dialect guard either — the router and the \
                 guard have to agree on what this frontend owns"
            );
        }
    }

    #[test]
    fn parse_and_lower_two_stage_pipeline_produces_stmt_pipeline() {
        // PMAT-041 load-bearing: `cmd1 | cmd2` lowers to Stmt::Pipeline
        // with two Stmt::Cmd stages.
        // PMAT-042: args are Vec<Expr::LitStr>.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let source = "ls /tmp | wc -l\n";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/pipe.sh"), source)
            .expect("parse pipeline");
        assert_eq!(module.items.len(), 1);
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        assert_eq!(f.body.stmts.len(), 1);
        let Stmt::Pipeline { stages } = &f.body.stmts[0] else {
            panic!("expected Pipeline at [0], got {:?}", f.body.stmts[0]);
        };
        assert_eq!(stages.len(), 2);
        if let Stmt::Cmd { program, args } = &stages[0] {
            assert_eq!(program, "ls");
            assert_eq!(args, &vec![Expr::LitStr("/tmp".to_string())]);
        } else {
            panic!("expected Cmd stage [0], got {:?}", stages[0]);
        }
        if let Stmt::Cmd { program, args } = &stages[1] {
            assert_eq!(program, "wc");
            assert_eq!(args, &vec![Expr::LitStr("-l".to_string())]);
        } else {
            panic!("expected Cmd stage [1], got {:?}", stages[1]);
        }
    }

    #[test]
    fn parse_and_lower_three_stage_pipeline() {
        // PMAT-041: extends naturally past 2 stages.
        use xpile_meta_hir::{Item, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/three.sh"),
                "cat foo | grep bar | wc -l\n",
            )
            .expect("parse 3-stage pipeline");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::Pipeline { stages } = &f.body.stmts[0] else {
            panic!("expected Pipeline");
        };
        assert_eq!(stages.len(), 3);
    }

    #[test]
    fn parse_and_lower_rejects_empty_stage() {
        // PMAT-041 negative: `cmd | | cmd`, `| cmd`, `cmd |` all
        // produce empty stages that POSIX sh would reject — we
        // reject them too with a clear diagnostic.
        for source in &["| ls\n", "ls |\n", "ls | | wc\n"] {
            let err = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/bad.sh"), source)
                .expect_err(&format!("should reject empty stage in `{source}`"));
            let msg = format!("{err}");
            assert!(
                msg.contains("empty stage"),
                "error must mention empty stage for `{source}`: {msg}"
            );
        }
    }

    #[test]
    fn parse_and_lower_single_stage_no_pipe_still_emits_cmd() {
        // Regression guard for PMAT-041: a line WITHOUT `|` continues
        // to produce a Stmt::Cmd (not a 1-stage Pipeline). The
        // PMAT-039 behaviour is unchanged.
        use xpile_meta_hir::{Item, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/plain.sh"), "echo hi\n")
            .expect("parse plain cmd");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        assert!(
            matches!(&f.body.stmts[0], Stmt::Cmd { .. }),
            "single-token line must remain a Cmd, not a Pipeline: got {:?}",
            f.body.stmts[0]
        );
    }

    #[test]
    fn lower_token_recognises_dollar_name() {
        // PMAT-045 load-bearing: `$NAME` → Expr::ShellVar.
        use xpile_meta_hir::Expr;
        assert_eq!(lower_token("$HOME"), Expr::ShellVar("HOME".to_string()));
        assert_eq!(lower_token("$USER"), Expr::ShellVar("USER".to_string()));
        assert_eq!(lower_token("$_x"), Expr::ShellVar("_x".to_string()));
        assert_eq!(
            lower_token("$snake_case_var_2"),
            Expr::ShellVar("snake_case_var_2".to_string())
        );
    }

    #[test]
    fn lower_token_recognises_dollar_brace_name() {
        // PMAT-045: `${NAME}` form, same disposition.
        use xpile_meta_hir::Expr;
        assert_eq!(lower_token("${HOME}"), Expr::ShellVar("HOME".to_string()));
        assert_eq!(
            lower_token("${snake_case_var_2}"),
            Expr::ShellVar("snake_case_var_2".to_string())
        );
    }

    #[test]
    fn lower_token_recognises_special_params() {
        // PMAT-055 (replacing the older PMAT-045 negative): the
        // POSIX special parameters now produce `Expr::ShellSpecial`,
        // not `Expr::LitStr`. Each carries the one-char name
        // without the leading `$`.
        use xpile_meta_hir::Expr;
        for (tok, expected_name) in &[
            ("$1", "1"),
            ("$9", "9"),
            ("$0", "0"),
            ("$@", "@"),
            ("$*", "*"),
            ("$#", "#"),
            ("$?", "?"),
            ("$$", "$"),
            ("$!", "!"),
            ("$-", "-"),
        ] {
            assert_eq!(
                lower_token(tok),
                Expr::ShellSpecial(expected_name.to_string()),
                "expected `{tok}` to lower to ShellSpecial(`{expected_name}`)"
            );
        }
    }

    #[test]
    fn lower_token_two_char_after_dollar_falls_through() {
        // PMAT-055: `$10` is POSIX `${1}0` (the digit `1` is the
        // special, `0` is a literal char) — needs braces to mean
        // positional param 10. Without braces, we keep the prior
        // PMAT-045 behaviour: fall through as LitStr.
        use xpile_meta_hir::Expr;
        assert_eq!(lower_token("$10"), Expr::LitStr("$10".to_string()));
    }

    #[test]
    fn lower_token_rejects_malformed_brace_as_litstr() {
        // PMAT-045: `${` without a closing `}` falls through to LitStr.
        // Same for `${INVALID-NAME}` (hyphens aren't POSIX-legal).
        use xpile_meta_hir::Expr;
        for bad in &["${HOME", "${1}", "${ALSO BAD}", "${has-hyphen}"] {
            assert_eq!(
                lower_token(bad),
                Expr::LitStr(bad.to_string()),
                "expected malformed `{bad}` to fall through as LitStr"
            );
        }
    }

    #[test]
    fn lower_token_param_expansion_falls_through_as_litstr() {
        // PMAT-085: POSIX parameter expansion forms (`${VAR:-default}`,
        // `${VAR-default}`, `${VAR:=value}`, `${VAR:?error}`,
        // `${VAR:+alt}`, `${#VAR}`, `${VAR#prefix}`, `${VAR%suffix}`)
        // are preserved verbatim as `Expr::LitStr` at v0.1.0 — the
        // structured `Expr::ParamExpansion { var, op, fallback }`
        // variant is XPILE-BASHRS-PARAM-EXPANSION-001 (v0.2.0+ work).
        //
        // This test locks in the round-trip property: parsing →
        // lowering → backend rendering produces byte-identical output
        // because LitStr arms in render_arg just pass the bytes
        // through unchanged. The substrate quality regime is preserved
        // even at the Bronze-tier "opaque LitStr" representation —
        // information loss is zero on the round trip.
        //
        // Why this matters: real shell idioms like
        // `: "${PORT:=8080}"` (POSIX idempotent default-port pattern)
        // would otherwise either fail or silently mangle. With this
        // test in place, the LitStr passthrough is a documented
        // invariant rather than an emergent behavior.
        use xpile_meta_hir::Expr;
        let param_expansions = &[
            "${VAR:-default}", // use default if unset OR empty
            "${VAR-default}",  // use default if unset (preserves empty)
            "${VAR:=8080}",    // use AND assign default
            "${VAR:?error}",   // error if unset
            "${VAR:+alt}",     // use alt if SET (inverse default)
            "${#VAR}",         // string length
            "${VAR#prefix}",   // strip shortest prefix
            "${VAR##prefix*}", // strip longest prefix
            "${VAR%suffix}",   // strip shortest suffix
            "${VAR%%*suffix}", // strip longest suffix
            "${VAR/old/new}",  // POSIX-ish substitution (bash ext)
            "${VAR:0:3}",      // substring (bash ext)
        ];
        for tok in param_expansions {
            assert_eq!(
                lower_token(tok),
                Expr::LitStr(tok.to_string()),
                "expected param-expansion `{tok}` to round-trip as LitStr at v0.1.0"
            );
        }
    }

    #[test]
    fn lower_token_plain_strings_pass_through_as_litstr() {
        // Regression: non-dollar tokens stay LitStr. Locks in that
        // PMAT-045 doesn't accidentally claim arbitrary input.
        use xpile_meta_hir::Expr;
        for plain in &["foo", "bar.baz", "-l", "/tmp/path", "0", "123abc"] {
            assert_eq!(lower_token(plain), Expr::LitStr(plain.to_string()));
        }
    }

    #[test]
    fn tokenize_line_handles_quoted_strings() {
        // PMAT-049 load-bearing: quoted regions become atomic
        // tokens; embedded whitespace is preserved.
        let toks = tokenize_line("echo \"hello world\" foo").expect("parse");
        assert_eq!(
            toks,
            vec![
                RawToken::Bare("echo".into()),
                RawToken::DoubleQuoted("hello world".into()),
                RawToken::Bare("foo".into()),
            ]
        );

        let toks = tokenize_line("echo 'a b c' done").expect("parse");
        assert_eq!(
            toks,
            vec![
                RawToken::Bare("echo".into()),
                RawToken::SingleQuoted("a b c".into()),
                RawToken::Bare("done".into()),
            ]
        );

        // Mixed quoting.
        let toks = tokenize_line("echo 'sq' \"dq\"").expect("parse");
        assert_eq!(
            toks,
            vec![
                RawToken::Bare("echo".into()),
                RawToken::SingleQuoted("sq".into()),
                RawToken::DoubleQuoted("dq".into()),
            ]
        );
    }

    #[test]
    fn tokenize_line_rejects_unterminated_quotes() {
        // PMAT-049 negative: unterminated quotes are rejected with a
        // precise diagnostic.
        for bad in &[
            "echo \"unterminated",
            "echo 'still hanging",
            "echo \"a\" 'b",
        ] {
            let err = tokenize_line(bad).expect_err(&format!("should reject `{bad}`"));
            let msg = format!("{err}");
            assert!(
                msg.contains("unterminated"),
                "error for `{bad}` should mention unterminated: {msg}"
            );
        }
    }

    #[test]
    fn tokenize_line_rejects_adjacent_quotes() {
        // PMAT-049 negative: string concatenation isn't supported at
        // v0.1.0. `foo"bar"` would produce one token in POSIX sh
        // (`foobar`), but the v0.1.0 tokenizer requires quotes at
        // token boundaries.
        let err = tokenize_line("echo foo\"bar\"").expect_err("should reject adjacent");
        let msg = format!("{err}");
        assert!(
            msg.contains("adjacent") || msg.contains("token boundaries"),
            "error should mention token-boundary requirement: {msg}"
        );
    }

    #[test]
    fn tokenize_line_plain_words_match_split_whitespace() {
        // PMAT-049 regression: pre-PMAT-049 behaviour on
        // quote-free input must be preserved (just barewords).
        let toks = tokenize_line("echo foo bar baz").expect("parse");
        assert_eq!(
            toks,
            vec![
                RawToken::Bare("echo".into()),
                RawToken::Bare("foo".into()),
                RawToken::Bare("bar".into()),
                RawToken::Bare("baz".into()),
            ]
        );
    }

    #[test]
    fn tokenize_line_recognises_command_substitution() {
        // PMAT-050: `$(cmd)` becomes a CommandSubst token.
        let toks = tokenize_line("echo today is $(date)").expect("parse");
        assert_eq!(
            toks,
            vec![
                RawToken::Bare("echo".into()),
                RawToken::Bare("today".into()),
                RawToken::Bare("is".into()),
                RawToken::CommandSubst("date".into()),
            ]
        );

        // Multiple substitutions in one line.
        let toks = tokenize_line("echo $(date +%Y) and $(uname -a)").expect("parse");
        assert_eq!(
            toks,
            vec![
                RawToken::Bare("echo".into()),
                RawToken::CommandSubst("date +%Y".into()),
                RawToken::Bare("and".into()),
                RawToken::CommandSubst("uname -a".into()),
            ]
        );
    }

    #[test]
    fn tokenize_line_double_quote_escapes_do_not_terminate_string() {
        // PMAT-056 load-bearing: `\"` inside double quotes must NOT
        // close the string. The escape is preserved verbatim in the
        // content so the render round-trip emits a valid shell line.
        let toks = tokenize_line("echo \"she said \\\"hi\\\"\"").expect("parse");
        assert_eq!(toks.len(), 2, "expected 2 tokens: {toks:?}");
        match &toks[1] {
            RawToken::DoubleQuoted(s) => {
                assert_eq!(s, "she said \\\"hi\\\"");
            }
            other => panic!("expected DoubleQuoted; got {other:?}"),
        }
    }

    #[test]
    fn tokenize_line_double_quote_preserves_var_expansion() {
        // PMAT-056 regression guard: `"Hi, $NAME"` content stays
        // `Hi, $NAME` (unescaped) so the rendered shell still
        // triggers variable expansion at runtime. If the tokenizer
        // accidentally decoded all escapes, this would break.
        let toks = tokenize_line("echo \"Hi, $NAME\"").expect("parse");
        match &toks[1] {
            RawToken::DoubleQuoted(s) => assert_eq!(s, "Hi, $NAME"),
            other => panic!("expected DoubleQuoted; got {other:?}"),
        }
    }

    #[test]
    fn tokenize_line_double_quote_preserves_escaped_dollar() {
        // PMAT-056: `"\$NAME"` keeps the `\$` form (literal `$NAME`
        // at runtime, no expansion).
        let toks = tokenize_line("echo \"\\$NAME\"").expect("parse");
        match &toks[1] {
            RawToken::DoubleQuoted(s) => assert_eq!(s, "\\$NAME"),
            other => panic!("expected DoubleQuoted; got {other:?}"),
        }
    }

    #[test]
    fn tokenize_line_double_quote_preserves_escaped_backslash() {
        // PMAT-056: `"\\"` content is `\\` (two chars) which renders
        // back as `"\\"` and shell interprets as one `\`.
        let toks = tokenize_line("echo \"a\\\\b\"").expect("parse");
        match &toks[1] {
            RawToken::DoubleQuoted(s) => assert_eq!(s, "a\\\\b"),
            other => panic!("expected DoubleQuoted; got {other:?}"),
        }
    }

    #[test]
    fn tokenize_line_single_quote_does_not_interpret_escapes() {
        // PMAT-056: POSIX says single quotes are fully literal.
        // `'a\b'` content is literally `a\b`. This is the existing
        // single-quote behaviour unchanged — locking it in as a
        // regression guard.
        let toks = tokenize_line("echo 'a\\b\\\"c'").expect("parse");
        match &toks[1] {
            RawToken::SingleQuoted(s) => assert_eq!(s, "a\\b\\\"c"),
            other => panic!("expected SingleQuoted; got {other:?}"),
        }
    }

    #[test]
    fn tokenize_line_strips_inline_comments() {
        // PMAT-054: `#` at a word boundary starts a comment that
        // runs to end-of-line.
        let toks = tokenize_line("echo hi # this is a comment").expect("parse");
        assert_eq!(
            toks,
            vec![RawToken::Bare("echo".into()), RawToken::Bare("hi".into())],
            "expected `# this is a comment` to be stripped"
        );

        // `#` mid-token is NOT a comment — POSIX requires word
        // boundary.
        let toks = tokenize_line("echo a#b # but here it is").expect("parse");
        assert_eq!(
            toks,
            vec![RawToken::Bare("echo".into()), RawToken::Bare("a#b".into()),],
            "expected `a#b` to stay one token; trailing `# but here` stripped"
        );

        // Comment-only line collapses to zero tokens.
        let toks = tokenize_line("# pure comment line").expect("parse");
        assert!(
            toks.is_empty(),
            "expected zero tokens from comment-only line; got {toks:?}"
        );
    }

    #[test]
    fn tokenize_line_preserves_hash_inside_quotes() {
        // PMAT-054 negative: `#` inside `'...'` and `"..."` is
        // literal content, not a comment-start.
        use xpile_meta_hir::QuotingStrategy;
        let toks = tokenize_line("echo 'hash # inside' end").expect("parse");
        assert_eq!(toks.len(), 3, "expected 3 tokens; got {toks:?}");
        match &toks[1] {
            RawToken::SingleQuoted(s) if s == "hash # inside" => (),
            other => panic!("expected SingleQuoted with `hash # inside`, got {other:?}"),
        }
        // Smoke-test it doesn't error on legal but tricky combos.
        let _ = QuotingStrategy::Single; // keep the import used in case
    }

    #[test]
    fn tokenize_line_recognises_backtick_substitution() {
        // PMAT-053: `` `cmd` `` becomes a CommandSubst token —
        // semantically identical to `$(cmd)`.
        let toks = tokenize_line("echo today is `date`").expect("parse");
        assert_eq!(
            toks,
            vec![
                RawToken::Bare("echo".into()),
                RawToken::Bare("today".into()),
                RawToken::Bare("is".into()),
                RawToken::CommandSubst("date".into()),
            ]
        );

        // With args inside the substitution.
        let toks = tokenize_line("echo `uname -a` end").expect("parse");
        assert_eq!(
            toks,
            vec![
                RawToken::Bare("echo".into()),
                RawToken::CommandSubst("uname -a".into()),
                RawToken::Bare("end".into()),
            ]
        );
    }

    #[test]
    fn tokenize_line_rejects_unterminated_backtick_substitution() {
        // PMAT-053 negative: `` `cmd `` without closing backtick.
        let err = tokenize_line("echo `date").expect_err("should reject");
        let msg = format!("{err}");
        assert!(
            msg.contains("unterminated") && msg.contains("backtick"),
            "error should mention unterminated backtick: {msg}"
        );
    }

    #[test]
    fn parse_and_lower_with_backtick_substitution_normalises_to_dollar_paren() {
        // PMAT-053 end-to-end: backtick input lowers to
        // Expr::CommandSubstitution, which renders as `$(cmd)` —
        // the modern POSIX canonical form. So `echo `date`` round-
        // trips as `echo $(date)`.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/bt.sh"), "echo `date`\n")
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
            panic!("expected Cmd");
        };
        assert_eq!(program, "echo");
        assert_eq!(args.len(), 1);
        let Expr::CommandSubstitution(_) = &args[0] else {
            panic!(
                "expected backticks to lower to CommandSubstitution; got {:?}",
                args[0]
            );
        };
    }

    #[test]
    fn tokenize_line_rejects_unterminated_command_substitution() {
        // PMAT-050 negative: `$(cmd` without `)` errors.
        let err = tokenize_line("echo $(date").expect_err("should reject");
        let msg = format!("{err}");
        assert!(
            msg.contains("unterminated") && msg.contains("$("),
            "error should mention unterminated $(...): {msg}"
        );
    }

    #[test]
    fn tokenize_line_rejects_nested_command_substitution() {
        // PMAT-050 negative: `$($(cmd))` rejected at v0.1.0.
        let err = tokenize_line("echo $($(date))").expect_err("should reject nested substitution");
        let msg = format!("{err}");
        assert!(
            msg.contains("nested"),
            "error should mention nesting: {msg}"
        );
    }

    #[test]
    fn lower_raw_token_command_substitution_produces_expr() {
        // PMAT-050 load-bearing: a CommandSubst raw token lowers to
        // Expr::CommandSubstitution(Box<Stmt::Cmd>) with the inner
        // program + args correctly parsed.
        use xpile_meta_hir::{Expr, Stmt};
        let raw = RawToken::CommandSubst("date +%Y".into());
        let expr = lower_raw_token(&raw).expect("lower");
        let Expr::CommandSubstitution(inner) = expr else {
            panic!("expected CommandSubstitution; got {expr:?}");
        };
        let Stmt::Cmd { program, args } = inner.as_ref() else {
            panic!("expected inner Cmd; got {inner:?}");
        };
        assert_eq!(program, "date");
        assert_eq!(args, &vec![Expr::LitStr("+%Y".into())]);
    }

    #[test]
    fn splice_line_continuations_handles_pmat_086_cases() {
        // PMAT-086: backslash-newline splicing semantics.
        //
        // Simple continuation: `\<newline>` removes both, joining
        // the two physical lines into one logical line. Indentation
        // on the next line becomes whitespace within the joined
        // logical line (the bashrs tokenizer's whitespace-aware
        // splitting then re-separates the tokens).
        assert_eq!(splice_line_continuations("foo \\\nbar"), "foo bar");
        assert_eq!(splice_line_continuations("foo \\\n  bar"), "foo   bar");
        assert_eq!(
            splice_line_continuations("echo \\\n  one \\\n  two\n"),
            "echo   one   two\n"
        );

        // Even run of backslashes before newline = all literal, no
        // continuation. `\\<newline>` = literal-backslash followed
        // by newline-ending-the-line.
        assert_eq!(
            splice_line_continuations("printf foo\\\\\n"),
            "printf foo\\\\\n"
        );

        // Odd run > 1: `\\\<newline>` = literal-backslash + line
        // continuation. The first backslash is kept (it's an
        // escaped-backslash literal); the second is the continuation
        // marker (dropped along with the newline).
        assert_eq!(splice_line_continuations("foo\\\\\\\nbar"), "foo\\\\bar");

        // No newline after backslash = backslash is literal.
        assert_eq!(splice_line_continuations("foo \\ bar"), "foo \\ bar");
        assert_eq!(splice_line_continuations("trailing\\"), "trailing\\");

        // No backslash = pass-through.
        assert_eq!(splice_line_continuations(""), "");
        assert_eq!(splice_line_continuations("plain text\n"), "plain text\n");
        assert_eq!(
            splice_line_continuations("multi\nline\nplain"),
            "multi\nline\nplain"
        );
    }

    #[test]
    fn parse_and_lower_handles_pmat_086_line_continuation() {
        // PMAT-086: a multi-line shell command using `\<newline>`
        // splicing is parsed as a single Stmt::Cmd. Real shell
        // scripts use this heavily for long `configure` /
        // `cmake` / `apt-get install` invocations.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let source = "echo \\\n  hello \\\n  world\n";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/cont.sh"), source)
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        assert_eq!(
            f.body.stmts.len(),
            1,
            "expected one Stmt::Cmd after splicing; got {:?}",
            f.body.stmts
        );
        let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
            panic!("expected Stmt::Cmd; got {:?}", f.body.stmts[0]);
        };
        assert_eq!(program, "echo");
        assert_eq!(
            args,
            &vec![Expr::LitStr("hello".into()), Expr::LitStr("world".into()),]
        );
    }

    #[test]
    fn line_has_unambiguous_pipe_distinguishes_pipe_from_or() {
        // PMAT-088: helper that lets parse_and_lower distinguish a
        // real pipeline (`cmd1 | cmd2`) from a short-circuit OR
        // (`cmd1 || cmd2`).
        assert!(line_has_unambiguous_pipe("cat foo | grep bar"));
        assert!(line_has_unambiguous_pipe("a | b | c"));
        assert!(!line_has_unambiguous_pipe("ls || exit 1"));
        assert!(!line_has_unambiguous_pipe("true || false"));
        assert!(!line_has_unambiguous_pipe("a || b || c"));
        // Edge: ill-formed `|||` — no unambiguous single pipe.
        assert!(!line_has_unambiguous_pipe("cmd1 ||| cmd2"));
        // Mixed: contains both `||` AND `|`. The `|` is still
        // unambiguous so we report true (the line is a pipeline
        // *and* has logical-OR; v0.1.0 pipeline parser will then
        // try to split it, which is an acceptable best-effort
        // outcome).
        assert!(line_has_unambiguous_pipe("a | b || c"));
        // No pipes at all.
        assert!(!line_has_unambiguous_pipe("echo hi"));
        assert!(!line_has_unambiguous_pipe(""));
    }

    #[test]
    fn tokenize_line_recognises_arith_expansion_as_bare() {
        // PMAT-090: `$((...))` arithmetic expansion is tokenized
        // as a single Bare token (LitStr-passthrough at v0.1.0).
        // The tokenizer distinguishes `$((` from `$(` by peeking
        // past the first `(`.
        assert_eq!(
            tokenize_line("$((1 + 2))").unwrap(),
            vec![RawToken::Bare("$((1 + 2))".to_string())]
        );
        // Nested parens inside the arithmetic expression are
        // preserved verbatim — paren depth tracking lets
        // `$(((1 + 2) * 3))` parse correctly.
        assert_eq!(
            tokenize_line("$(((1 + 2) * 3))").unwrap(),
            vec![RawToken::Bare("$(((1 + 2) * 3))".to_string())]
        );
        // Mixed with other tokens.
        assert_eq!(
            tokenize_line("echo $((x + 1))").unwrap(),
            vec![
                RawToken::Bare("echo".to_string()),
                RawToken::Bare("$((x + 1))".to_string())
            ]
        );
        // Command substitution `$(date)` still works (regression
        // guard: the `$((` peek must not accidentally consume the
        // single-paren path).
        assert_eq!(
            tokenize_line("$(date)").unwrap(),
            vec![RawToken::CommandSubst("date".to_string())]
        );
    }

    #[test]
    fn parse_and_lower_subshell_round_trips_via_litstr() {
        // PMAT-091: POSIX subshell `(cmd)` round-trip via LitStr
        // passthrough. The parentheses tokenize as standalone Bare
        // tokens (since they're whitespace-separated from the
        // inner command) and lower as LitStr. The result is
        // Stmt::Cmd with program="(" and the inner command +
        // closing `)` as args. The downstream shell at execution
        // time correctly creates a subshell, runs the inner
        // command, and returns to the parent shell.
        //
        // Why this matters: subshells are POSIX-standard for
        // isolating side effects (cd, umask, exports) — the
        // pattern `(cd /tmp && do_stuff)` is common in build
        // scripts and CI pipelines.
        //
        // Distinct from:
        // - PMAT-050 `$(cmd)` command substitution (captures
        //   stdout as a value)
        // - PMAT-090 `$((expr))` arithmetic expansion (evaluates
        //   expr arithmetically)
        // - Bash `((expr))` arithmetic command (NOT covered —
        //   bash extension, not POSIX)
        //
        // Structured representation (`Stmt::Subshell { body }`) is
        // XPILE-BASHRS-SUBSHELL-001 future work. Same v0.1.0
        // invariant pattern as PMAT-085..090.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let cases: &[(&str, &str, &[&str])] = &[
            ("( cd /tmp )\n", "(", &["cd", "/tmp", ")"]),
            ("( cd /tmp && ls )\n", "(", &["cd", "/tmp", "&&", "ls", ")"]),
            ("( exit 1 )\n", "(", &["exit", "1", ")"]),
        ];
        for (source, expected_program, expected_args) in cases {
            let module = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/sub.sh"), source)
                .unwrap_or_else(|e| panic!("parse failed for `{source}`: {e:?}"));
            let Item::Function(f) = &module.items[0] else {
                unreachable!("test fixture has no module constants")
            };
            let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
                panic!(
                    "expected Stmt::Cmd for `{source}`; got {:?}",
                    f.body.stmts[0]
                );
            };
            assert_eq!(program, expected_program);
            let expected_exprs: Vec<Expr> = expected_args
                .iter()
                .map(|s| Expr::LitStr((*s).to_string()))
                .collect();
            assert_eq!(
                args, &expected_exprs,
                "subshell round-trip for `{source}` failed"
            );
        }
    }

    #[test]
    fn parse_and_lower_semicolon_separator_round_trips_via_litstr() {
        // PMAT-119: POSIX `;` statement separator (between
        // commands on the same line) round-trips via LitStr
        // passthrough at v0.1.0. Like redirections, short-circuit
        // operators, and test brackets, the tokens land as
        // ordinary `Expr::LitStr` args; the downstream shell
        // re-interprets `;` as a statement boundary at execution
        // time.
        //
        // Without surrounding spaces (e.g., `cd /tmp;` followed
        // by `ls`), the `;` attaches to the preceding bareword
        // and the round-trip is still semantics-preserving
        // because the downstream shell does its own
        // re-tokenization. With spaces around `;`, the round-
        // trip produces one Stmt::Cmd with `;` as a LitStr arg.
        //
        // Real shell scripts use `;` for compact multi-command
        // lines (`cd /tmp; ls; cd -`). The IR doesn't model the
        // statement-separator structure (that's
        // XPILE-BASHRS-STMT-SEP-001 future work), but the
        // byte-level round-trip preserves shell semantics.
        //
        // Completes the v0.1.0 LitStr-passthrough invariant
        // lock-in series (PMAT-085..091, capstone PMAT-092 plus
        // this one).
        use xpile_meta_hir::{Expr, Item, Stmt};
        let cases: &[(&str, &str, &[&str])] = &[
            ("cd /tmp ; ls\n", "cd", &["/tmp", ";", "ls"]),
            ("echo a ; echo b\n", "echo", &["a", ";", "echo", "b"]),
            (
                "cd / ; ls ; cd -\n",
                "cd",
                &["/", ";", "ls", ";", "cd", "-"],
            ),
        ];
        for (source, expected_program, expected_args) in cases {
            let module = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/semi.sh"), source)
                .unwrap_or_else(|e| panic!("parse failed for `{source}`: {e:?}"));
            let Item::Function(f) = &module.items[0] else {
                unreachable!("test fixture has no module constants")
            };
            let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
                panic!(
                    "expected Stmt::Cmd for `{source}`; got {:?}",
                    f.body.stmts[0]
                );
            };
            assert_eq!(program, expected_program);
            let expected_exprs: Vec<Expr> = expected_args
                .iter()
                .map(|s| Expr::LitStr((*s).to_string()))
                .collect();
            assert_eq!(
                args, &expected_exprs,
                "semicolon-separator round-trip for `{source}` failed"
            );
        }
    }

    #[test]
    fn parse_and_lower_arith_expansion_round_trips_via_litstr() {
        // PMAT-090: end-to-end — `$((...))` arithmetic expansion
        // round-trips through the bashrs pipeline as an
        // `Expr::LitStr` arg. The downstream shell at execution
        // time re-interprets `$((...))` as arithmetic and
        // substitutes the numeric result.
        //
        // The structured representation
        // (`Expr::ArithExpansion { expr }`) is
        // XPILE-BASHRS-ARITH-EXPANSION-001 future work. At v0.1.0
        // the LitStr passthrough preserves shell semantics
        // through the byte-level round-trip. Same v0.1.0 invariant
        // pattern as PMAT-085/086/087/088/089.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let cases: &[(&str, &str, &[&str])] = &[
            ("echo $((1 + 2))\n", "echo", &["$((1 + 2))"]),
            ("echo $((x + 1))\n", "echo", &["$((x + 1))"]),
            ("echo $(((1 + 2) * 3))\n", "echo", &["$(((1 + 2) * 3))"]),
            (
                "result=$((x * y))\n",
                // shell assignment: program="result=$((x * y))"
                // parsed via Stmt::ShellAssign path, not Stmt::Cmd
                "",
                &[],
            ),
        ];
        for (source, expected_program, expected_args) in &cases[..3] {
            let module = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/arith.sh"), source)
                .unwrap_or_else(|e| panic!("parse failed for `{source}`: {e:?}"));
            let Item::Function(f) = &module.items[0] else {
                unreachable!("test fixture has no module constants")
            };
            let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
                panic!(
                    "expected Stmt::Cmd for `{source}`; got {:?}",
                    f.body.stmts[0]
                );
            };
            assert_eq!(program, expected_program);
            let expected_exprs: Vec<Expr> = expected_args
                .iter()
                .map(|s| Expr::LitStr((*s).to_string()))
                .collect();
            assert_eq!(
                args, &expected_exprs,
                "arith-expansion round-trip for `{source}` failed"
            );
        }
        // ShellAssign-shape case: result=$((x * y))
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/a.sh"), "result=$((x * y))\n")
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::ShellAssign { name, value } = &f.body.stmts[0] else {
            panic!(
                "expected Stmt::ShellAssign for `result=...`; got {:?}",
                f.body.stmts[0]
            );
        };
        assert_eq!(name, "result");
        assert_eq!(value, &Expr::LitStr("$((x * y))".to_string()));
    }

    #[test]
    fn parse_and_lower_test_bracket_round_trips_via_litstr() {
        // PMAT-089: POSIX test brackets `[ ... ]` (the `test`
        // command synonym) round-trip via LitStr passthrough.
        // POSIX `[` is literally an executable — `/usr/bin/[` on
        // most systems — so it lowers cleanly to Stmt::Cmd with
        // `program: "["` and the test arguments as LitStr args
        // including the closing `]`.
        //
        // Real shell scripts use `[ ... ]` heavily for file
        // tests, string comparisons, and numeric checks. With
        // this round-trip locked in, those scripts pass through
        // bashrs without semantic loss even though the IR
        // doesn't model the test predicate structurally.
        //
        // Bash's `[[ ... ]]` is intentionally NOT covered here —
        // it's a bash extension (not POSIX), and the conservative
        // v0.1.0 stance is to fall through as args. Structured
        // representation (`Stmt::TestPredicate { negated, args }`)
        // is XPILE-BASHRS-TEST-PREDICATE-001 future work.
        //
        // Same v0.1.0 invariant pattern as PMAT-085/086/087/088.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let cases: &[(&str, &str, &[&str])] = &[
            ("[ -f foo ]\n", "[", &["-f", "foo", "]"]),
            ("[ -d /tmp ]\n", "[", &["-d", "/tmp", "]"]),
            ("[ \"$x\" = abc ]\n", "[", &["\"$x\"", "=", "abc", "]"]),
            ("[ -z \"$VAR\" ]\n", "[", &["-z", "\"$VAR\"", "]"]),
            ("[ $count -gt 0 ]\n", "[", &["$count", "-gt", "0", "]"]),
            ("[ ! -e missing ]\n", "[", &["!", "-e", "missing", "]"]),
        ];
        for (source, expected_program, expected_args) in cases {
            let module = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/t.sh"), source)
                .unwrap_or_else(|e| panic!("parse failed for `{source}`: {e:?}"));
            let Item::Function(f) = &module.items[0] else {
                unreachable!("test fixture has no module constants")
            };
            let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
                panic!(
                    "expected Stmt::Cmd for `{source}`; got {:?}",
                    f.body.stmts[0]
                );
            };
            assert_eq!(program, expected_program);
            // Args come back as a mix of LitStr / QuotedString /
            // ShellVar depending on the token shape. We assemble
            // the expected shape by re-tokenizing each expected
            // arg through `lower_token` so the test stays robust
            // to legitimate IR refinements (e.g., `$x` correctly
            // recognized as ShellVar).
            let expected_exprs: Vec<Expr> = expected_args
                .iter()
                .map(|s| {
                    // Strip surrounding double-quotes for tokens
                    // like `"$x"` — those parse as
                    // Expr::QuotedString. The tokenizer handles
                    // this via tokenize_line, not lower_token, so
                    // we go via the full parse path's expected
                    // shape: a double-quoted token containing a
                    // ShellVar-eligible name lowers to
                    // QuotedString { content: "$x",
                    // quoting: Double }.
                    if let Some(inner) = s.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
                        Expr::QuotedString {
                            content: inner.to_string(),
                            quoting: xpile_meta_hir::QuotingStrategy::Double,
                        }
                    } else if s.starts_with('$') && is_posix_identifier(&s[1..]) {
                        Expr::ShellVar(s[1..].to_string())
                    } else {
                        Expr::LitStr((*s).to_string())
                    }
                })
                .collect();
            assert_eq!(
                args, &expected_exprs,
                "test-bracket round-trip for `{source}` failed"
            );
        }
    }

    #[test]
    fn parse_and_lower_and_or_short_circuit_round_trips_via_litstr() {
        // PMAT-088: POSIX `&&` and `||` short-circuit operators
        // round-trip end-to-end via LitStr passthrough at v0.1.0.
        // Like redirections (PMAT-087), the tokens land as
        // ordinary `Expr::LitStr` args; the downstream shell
        // re-interprets the control flow at execution time.
        //
        // For a real shell line like `make && make install`,
        // bashrs-frontend's whitespace tokenizer splits it into
        // four tokens: ["make", "&&", "make", "install"], so it
        // lowers to Stmt::Cmd { program: "make", args:
        // [LitStr("&&"), LitStr("make"), LitStr("install")] }.
        // When bashrs-backend renders this back to shell, the
        // emitted line is `make && make install` again, and the
        // shell at execution time correctly interprets `&&` as
        // a short-circuit operator splitting two commands.
        //
        // The IR doesn't model the boolean control structure
        // (that's XPILE-BASHRS-LOGICAL-OPS-001 future work),
        // but the byte-level round-trip preserves shell
        // semantics. This is the same v0.1.0 invariant pattern
        // as PMAT-085 (param expansion), PMAT-086 (line
        // continuation), and PMAT-087 (redirection).
        use xpile_meta_hir::{Expr, Item, Stmt};
        let cases: &[(&str, &str, &[&str])] = &[
            ("make && make install\n", "make", &["&&", "make", "install"]),
            ("ls || exit 1\n", "ls", &["||", "exit", "1"]),
            (
                "test -f foo && echo exists || echo missing\n",
                "test",
                &["-f", "foo", "&&", "echo", "exists", "||", "echo", "missing"],
            ),
            ("true && false\n", "true", &["&&", "false"]),
        ];
        for (source, expected_program, expected_args) in cases {
            let module = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/ao.sh"), source)
                .expect("parse");
            let Item::Function(f) = &module.items[0] else {
                unreachable!("test fixture has no module constants")
            };
            let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
                panic!(
                    "expected Stmt::Cmd for `{source}`; got {:?}",
                    f.body.stmts[0]
                );
            };
            assert_eq!(program, expected_program);
            let expected_exprs: Vec<Expr> = expected_args
                .iter()
                .map(|s| Expr::LitStr((*s).to_string()))
                .collect();
            assert_eq!(
                args, &expected_exprs,
                "short-circuit operator preservation for `{source}` failed"
            );
        }
    }

    #[test]
    fn parse_and_lower_redirection_round_trips_via_litstr_args() {
        // PMAT-087: POSIX redirection tokens (`>`, `>>`, `<`, `2>`,
        // `2>>`, `2>&1`, `&>`) round-trip through the v0.1.0
        // bashrs pipeline by virtue of LitStr passthrough — the
        // tokens land as ordinary `Expr::LitStr` args, and the
        // bashrs-backend emits them verbatim. The downstream shell
        // re-parses the redirection at execution time, so semantics
        // are preserved end-to-end *even though* the bashrs IR
        // doesn't model redirection structurally at v0.1.0.
        //
        // Why this matters: real shell scripts use redirections
        // pervasively (`> /dev/null 2>&1` is in basically every
        // script). The IR-faithful structured representation
        // (`Stmt::CmdWithRedirections { command, redirections:
        // Vec<Redirect> }`) is XPILE-BASHRS-REDIRECT-001 future
        // work; at v0.1.0 we lock in that the LitStr passthrough
        // preserves shell semantics through the byte-level
        // round-trip.
        //
        // Pairs with PMAT-085 (param-expansion LitStr passthrough)
        // and PMAT-086 (line-continuation splicing) — together they
        // establish the v0.1.0 "best-effort round-trip" invariant
        // for shell idioms that don't yet have structured IR support.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let cases: &[(&str, &str, &[&str])] = &[
            ("echo hi > foo.txt\n", "echo", &["hi", ">", "foo.txt"]),
            ("echo hi >> log\n", "echo", &["hi", ">>", "log"]),
            ("cat < input.txt\n", "cat", &["<", "input.txt"]),
            ("make 2> errors.log\n", "make", &["2>", "errors.log"]),
            ("make 2>> errors.log\n", "make", &["2>>", "errors.log"]),
            (
                "command > /dev/null 2>&1\n",
                "command",
                &[">", "/dev/null", "2>&1"],
            ),
        ];
        for (source, expected_program, expected_args) in cases {
            let module = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/r.sh"), source)
                .expect("parse");
            let Item::Function(f) = &module.items[0] else {
                unreachable!("test fixture has no module constants")
            };
            let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
                panic!(
                    "expected Stmt::Cmd for `{source}`; got {:?}",
                    f.body.stmts[0]
                );
            };
            assert_eq!(program, expected_program);
            let expected_exprs: Vec<Expr> = expected_args
                .iter()
                .map(|s| Expr::LitStr((*s).to_string()))
                .collect();
            assert_eq!(
                args, &expected_exprs,
                "redirection token preservation for `{source}` failed"
            );
        }
    }

    #[test]
    fn parse_and_lower_simple_shell_assign() {
        // PMAT-051: `LOG=/tmp/foo` produces Stmt::ShellAssign with
        // a LitStr value.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/a.sh"), "LOG=/tmp/build.log\n")
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        assert_eq!(f.body.stmts.len(), 1);
        let Stmt::ShellAssign { name, value } = &f.body.stmts[0] else {
            panic!("expected ShellAssign; got {:?}", f.body.stmts[0]);
        };
        assert_eq!(name, "LOG");
        assert_eq!(value, &Expr::LitStr("/tmp/build.log".into()));
    }

    #[test]
    fn parse_and_lower_shell_assign_with_command_substitution_value() {
        // PMAT-051 + PMAT-050: `TODAY=$(date)` composes ShellAssign
        // with CommandSubstitution.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/a.sh"), "TODAY=$(date)\n")
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::ShellAssign { name, value } = &f.body.stmts[0] else {
            panic!("expected ShellAssign");
        };
        assert_eq!(name, "TODAY");
        let Expr::CommandSubstitution(inner) = value else {
            panic!("expected CommandSubstitution value");
        };
        let Stmt::Cmd { program, args } = inner.as_ref() else {
            panic!("expected inner Cmd");
        };
        assert_eq!(program, "date");
        assert!(args.is_empty());
    }

    #[test]
    fn parse_and_lower_shell_assign_with_quoted_value() {
        // PMAT-051 + PMAT-049: `NAME="Noah Gift"` composes
        // ShellAssign with QuotedString.
        use xpile_meta_hir::{Expr, Item, QuotingStrategy, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/a.sh"), "NAME=\"Noah Gift\"\n")
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::ShellAssign { name, value } = &f.body.stmts[0] else {
            panic!("expected ShellAssign");
        };
        assert_eq!(name, "NAME");
        assert_eq!(
            value,
            &Expr::QuotedString {
                content: "Noah Gift".into(),
                quoting: QuotingStrategy::Double,
            }
        );
    }

    #[test]
    fn parse_and_lower_rejects_var_eq_val_cmd_args_form() {
        // PMAT-051 negative: POSIX's `VAR=val cmd args`
        // (export-for-next-cmd) is rejected at v0.1.0.
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/bad.sh"), "FOO=bar echo hi\n")
            .expect_err("should reject VAR=val cmd args");
        let msg = format!("{err}");
        assert!(
            msg.contains("VAR=val cmd args"),
            "error should explain the unsupported shape: {msg}"
        );
    }

    #[test]
    fn parse_and_lower_with_command_substitution() {
        // PMAT-050 end-to-end: shell input with `$(...)` produces
        // Cmd with CommandSubstitution arg.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/cs.sh"), "echo today is $(date)\n")
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
            panic!("expected Cmd");
        };
        assert_eq!(program, "echo");
        assert_eq!(args.len(), 3);
        assert_eq!(args[0], Expr::LitStr("today".into()));
        assert_eq!(args[1], Expr::LitStr("is".into()));
        let Expr::CommandSubstitution(inner) = &args[2] else {
            panic!("expected CommandSubstitution at args[2]; got {:?}", args[2]);
        };
        let Stmt::Cmd {
            program: ip,
            args: ia,
        } = inner.as_ref()
        else {
            panic!("expected inner Cmd");
        };
        assert_eq!(ip, "date");
        assert!(ia.is_empty());
    }

    #[test]
    fn parse_and_lower_with_quoted_string_arg() {
        // PMAT-049 end-to-end through parse_and_lower: a quoted-arg
        // line produces a Stmt::Cmd with Expr::QuotedString args.
        use xpile_meta_hir::{Expr, Item, QuotingStrategy, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/q.sh"),
                "echo \"hello world\" foo 'bar baz'\n",
            )
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
            panic!("expected Cmd");
        };
        assert_eq!(program, "echo");
        assert_eq!(args.len(), 3);
        assert_eq!(
            args[0],
            Expr::QuotedString {
                content: "hello world".into(),
                quoting: QuotingStrategy::Double,
            }
        );
        assert_eq!(args[1], Expr::LitStr("foo".into()));
        assert_eq!(
            args[2],
            Expr::QuotedString {
                content: "bar baz".into(),
                quoting: QuotingStrategy::Single,
            }
        );
    }

    #[test]
    fn parse_and_lower_with_shell_var_arg() {
        // PMAT-045 end-to-end: a Cmd line with `$NAME` produces a
        // Cmd whose args include an Expr::ShellVar.
        use xpile_meta_hir::{Expr, Item, Stmt};
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/v.sh"), "echo $HOME end\n")
            .expect("parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        let Stmt::Cmd { program, args } = &f.body.stmts[0] else {
            panic!("expected Cmd");
        };
        assert_eq!(program, "echo");
        assert_eq!(args.len(), 2);
        assert_eq!(args[0], Expr::ShellVar("HOME".to_string()));
        assert_eq!(args[1], Expr::LitStr("end".to_string()));
    }

    #[test]
    fn parse_and_lower_composes_all_pmat_085_to_091_idioms() {
        // PMAT-092: capstone — a single shell script exercising
        // every round-trip invariant locked in across PMAT-085
        // through PMAT-091:
        //
        //   * PMAT-085 — `${VAR:-default}` parameter expansion
        //   * PMAT-086 — `\<newline>` line continuation
        //   * PMAT-087 — `>` / `2>&1` redirection
        //   * PMAT-088 — `||` short-circuit (no longer mis-parsed
        //                as `| |`)
        //   * PMAT-089 — `[ -f foo ]` test bracket
        //   * PMAT-090 — `$((x + 1))` arithmetic expansion (no
        //                longer rejected as "nested `$(...)`")
        //   * PMAT-091 — `(cd /tmp && do_stuff)` subshell
        //
        // Why this test exists: each PMAT-085..091 ships its own
        // narrow test, but real shell scripts compose these
        // idioms — and historically composition exposes bugs
        // that narrow tests miss. This composite test parses a
        // 7-line shell input through bashrs-frontend without
        // erroring, exercising every fix shipped in the v0.1.0
        // round-trip lock-in run.
        //
        // Specifically guards against: a future refactor that
        // regresses any one of PMAT-085..091 without tripping
        // its own narrow test (e.g., by introducing a different
        // failure mode that happens to satisfy the narrow
        // assertions). If this composite test breaks, the
        // refactor needs to be re-examined.
        use xpile_meta_hir::Item;
        let source = "\
PORT=${PORT:-8080}\n\
echo starting on port $PORT \\\n  with config /etc/foo\n\
make > build.log 2>&1\n\
test -f /tmp/lock || echo no_lock\n\
[ -d /tmp ] && echo tmp_ok\n\
N=$((counter + 1))\n\
( cd /tmp && ls )\n\
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/composite.sh"), source)
            .expect("composite PMAT-085..091 script must parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        // We expect exactly 7 statements — one per source line.
        // The line-continuation splice (PMAT-086) collapses two
        // physical lines into one logical line, leaving 7 total.
        assert_eq!(
            f.body.stmts.len(),
            7,
            "expected 7 statements after PMAT-086 line-continuation \
             splice; got {} — composite parsing regressed",
            f.body.stmts.len()
        );
    }

    // ----- PMAT-989: control-flow REFUSAL (no silent shredding) -----

    /// PMAT-1268 helper: extract the single `Stmt::ShellLoop` a
    /// for-loop fixture should lower to, asserting the surrounding
    /// module shape (one synthesised `main` holding exactly the loop).
    #[cfg(test)]
    fn only_shell_loop(module: &Module) -> (&LoopKind, &[Stmt]) {
        assert_eq!(module.items.len(), 1, "expected one synthesised function");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("for-loop fixture has no module constants")
        };
        assert_eq!(f.name, "main");
        assert_eq!(
            f.body.stmts.len(),
            1,
            "expected exactly one top-level Stmt::ShellLoop, got {:?}",
            f.body.stmts
        );
        match &f.body.stmts[0] {
            Stmt::ShellLoop { kind, body } => (kind, body.as_slice()),
            other => panic!("expected Stmt::ShellLoop, got {other:?}"),
        }
    }

    #[test]
    fn parse_and_lower_single_line_for_loop() {
        // PMAT-1268: the historical PMAT-989 shred shape
        // (`for i in 1 2 3; do echo $i; done` mislowered into four
        // bareword Cmds) is now PARSED into a real `Stmt::ShellLoop`.
        // The IR (`LoopKind::For`) and bashrs-backend renderer already
        // existed; this is the frontend catching up.
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/loop.sh"),
                "for i in 1 2 3; do echo $i; done\n",
            )
            .expect("single-line for-loop must now parse into a ShellLoop");
        let (kind, body) = only_shell_loop(&module);
        assert_eq!(
            kind,
            &LoopKind::For {
                var: "i".to_string(),
                items: vec![
                    Expr::LitStr("1".to_string()),
                    Expr::LitStr("2".to_string()),
                    Expr::LitStr("3".to_string()),
                ],
            }
        );
        assert_eq!(
            body,
            &[Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::ShellVar("i".to_string())],
            }]
        );
    }

    #[test]
    fn parse_and_lower_multi_line_for_loop_do_on_own_line() {
        // The multi-line shape with `for`, `do`, `done` each on their
        // own physical line — the other historically-shredded form.
        let source = "\
for i in 1 2 3
do
  echo $i
done
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/loop2.sh"), source)
            .expect("multi-line for-loop must parse into a ShellLoop");
        let (kind, body) = only_shell_loop(&module);
        assert_eq!(
            kind,
            &LoopKind::For {
                var: "i".to_string(),
                items: vec![
                    Expr::LitStr("1".to_string()),
                    Expr::LitStr("2".to_string()),
                    Expr::LitStr("3".to_string()),
                ],
            }
        );
        assert_eq!(
            body,
            &[Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::ShellVar("i".to_string())],
            }]
        );
    }

    #[test]
    fn parse_and_lower_for_loop_semicolon_do_multiline_body() {
        // `; do` on the header line, then a multi-command body across
        // physical lines. Verifies body statements accumulate in order
        // and the `do`-remainder path and the newline-body path agree.
        let source = "\
for name in alice bob; do
  echo hi $name
  echo bye $name
done
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/loop3.sh"), source)
            .expect("`; do` + multi-command body must parse");
        let (kind, body) = only_shell_loop(&module);
        assert_eq!(
            kind,
            &LoopKind::For {
                var: "name".to_string(),
                items: vec![
                    Expr::LitStr("alice".to_string()),
                    Expr::LitStr("bob".to_string()),
                ],
            }
        );
        assert_eq!(body.len(), 2, "two body commands expected");
        assert_eq!(
            body[0],
            Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![
                    Expr::LitStr("hi".to_string()),
                    Expr::ShellVar("name".to_string())
                ],
            }
        );
        assert_eq!(
            body[1],
            Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![
                    Expr::LitStr("bye".to_string()),
                    Expr::ShellVar("name".to_string())
                ],
            }
        );
    }

    #[test]
    fn parse_and_lower_for_loop_first_body_cmd_inline_with_do() {
        // Compact one-liner where the first body command rides on the
        // `do` segment (`; do echo $i;`) — the `do`-remainder path.
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/loop4.sh"),
                "for x in a b; do echo $x; echo done_marker; done\n",
            )
            .expect("inline-do-body one-liner must parse");
        let (_, body) = only_shell_loop(&module);
        assert_eq!(body.len(), 2);
        assert_eq!(
            body[0],
            Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::ShellVar("x".to_string())],
            }
        );
        // `done_marker` is a bareword ARG, not the `done` keyword — it
        // must survive as an ordinary Cmd arg (command-position check).
        assert_eq!(
            body[1],
            Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::LitStr("done_marker".to_string())],
            }
        );
    }

    #[test]
    fn parse_and_lower_for_loop_quoted_items() {
        // Items are lowered through the quoting-aware tokenizer, so a
        // quoted multi-word item stays ONE item.
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/loop5.sh"),
                "for w in 'a b' c; do echo $w; done\n",
            )
            .expect("quoted for-items must parse");
        let (kind, _) = only_shell_loop(&module);
        assert_eq!(
            kind,
            &LoopKind::For {
                var: "w".to_string(),
                items: vec![
                    Expr::QuotedString {
                        content: "a b".to_string(),
                        quoting: QuotingStrategy::Single,
                    },
                    Expr::LitStr("c".to_string()),
                ],
            }
        );
    }

    #[test]
    fn parse_and_lower_for_loop_empty_item_list() {
        // POSIX-legal `for x in ; do … done` — an empty item list (the
        // body never runs). We model items as an empty Vec, not a
        // refusal.
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/loop6.sh"),
                "for x in ; do echo $x; done\n",
            )
            .expect("empty item list is legal POSIX");
        let (kind, _) = only_shell_loop(&module);
        assert_eq!(
            kind,
            &LoopKind::For {
                var: "x".to_string(),
                items: vec![],
            }
        );
    }

    #[test]
    fn parse_and_lower_for_loop_composes_with_flat_commands() {
        // A loop surrounded by ordinary flat commands: assignment,
        // then loop, then a trailing command — order preserved.
        let source = "\
GREETING=hi
for n in 1 2; do
  echo $GREETING $n
done
echo after
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/loop7.sh"), source)
            .expect("loop composed with flat commands must parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("no module constants")
        };
        assert_eq!(f.body.stmts.len(), 3, "assign + loop + trailing cmd");
        assert!(matches!(f.body.stmts[0], Stmt::ShellAssign { .. }));
        assert!(matches!(f.body.stmts[1], Stmt::ShellLoop { .. }));
        assert!(matches!(f.body.stmts[2], Stmt::Cmd { .. }));
    }

    #[test]
    fn parse_and_lower_nested_for_loop() {
        // PMAT-1281: a `for` nested inside a `for` body now PARSES into
        // a `ShellLoop` whose body is itself a `ShellLoop` (the backend
        // already renders nested loops recursively). Was refused pre-1281.
        let source = "\
for i in 1 2; do
  for j in a b; do
    echo $i $j
  done
done
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/nested.sh"), source)
            .expect("nested for-loop must parse");
        let (outer_kind, outer_body) = only_shell_loop(&module);
        assert_eq!(
            outer_kind,
            &LoopKind::For {
                var: "i".to_string(),
                items: vec![Expr::LitStr("1".into()), Expr::LitStr("2".into())],
            }
        );
        // The outer body is exactly one statement: the inner loop.
        assert_eq!(outer_body.len(), 1, "outer body is the inner loop");
        let Stmt::ShellLoop {
            kind: inner_kind,
            body: inner_body,
        } = &outer_body[0]
        else {
            panic!("expected a nested ShellLoop, got {:?}", outer_body[0]);
        };
        assert_eq!(
            inner_kind,
            &LoopKind::For {
                var: "j".to_string(),
                items: vec![Expr::LitStr("a".into()), Expr::LitStr("b".into())],
            }
        );
        assert_eq!(
            inner_body,
            &[Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::ShellVar("i".into()), Expr::ShellVar("j".into())],
            }]
        );
    }

    #[test]
    fn parse_and_lower_nested_for_loop_single_line() {
        // The all-on-one-line nesting form:
        // `for i in 1 2; do for j in a b; do echo $i $j; done; done`.
        // Exercises the `do <nested-header>` normalisation + depth-aware
        // `done` matching in `collect_loop_region`.
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/nested1.sh"),
                "for i in 1 2; do for j in a b; do echo $i $j; done; done\n",
            )
            .expect("single-line nested for-loop must parse");
        let (_outer_kind, outer_body) = only_shell_loop(&module);
        assert_eq!(outer_body.len(), 1);
        assert!(
            matches!(&outer_body[0], Stmt::ShellLoop { .. }),
            "outer body must be the inner loop, got {:?}",
            outer_body[0]
        );
    }

    #[test]
    fn parse_and_lower_refuses_unterminated_for_loop() {
        // A `for` header with no matching `done` must refuse, never
        // silently accept a truncated loop.
        let source = "\
for i in 1 2 3; do
  echo $i
";
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/unterm.sh"), source)
            .expect_err("unterminated for-loop must be REFUSED");
        assert!(format!("{err:?}").contains("unterminated"));
    }

    #[test]
    fn parse_and_lower_refuses_for_without_in() {
        // `for x; do … done` iterates the positional params (`$@`) —
        // a distinct semantics we don't model at this slice. Refuse.
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/noin.sh"), "for x; do echo $x; done\n")
            .expect_err("`for x` without `in` must be REFUSED");
        assert!(format!("{err:?}").contains("positional"));
    }

    #[test]
    fn parse_and_lower_refuses_done_with_trailing_content() {
        // `done > file` / `done && x` (redirect or chained command
        // after `done`) is out of slice-1 scope — refuse rather than
        // drop the trailing construct.
        let err = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/trail.sh"),
                "for i in 1 2; do echo $i; done > /dev/null\n",
            )
            .expect_err("trailing content after `done` must be REFUSED");
        assert!(format!("{err:?}").contains("trailing content"));
    }

    #[test]
    fn parse_and_lower_refuses_for_after_semicolon_on_compound_line() {
        // A `for` that appears after a `;` (not at line start) is a
        // compound-command shape the slice-1 parser doesn't assemble —
        // it's caught by the residual control-flow refusal, not shred.
        let err = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/compound.sh"),
                "echo hi; for i in 1 2; do echo $i; done\n",
            )
            .expect_err("a `for` after `;` on a compound line must be REFUSED");
        assert!(format!("{err:?}").contains("control-flow"));
    }

    /// PMAT-1283 helper: the single `Stmt::ShellIf` a fixture lowers to.
    #[cfg(test)]
    fn only_shell_if(module: &Module) -> (&Expr, &[Stmt], &[Stmt]) {
        assert_eq!(module.items.len(), 1);
        let Item::Function(f) = &module.items[0] else {
            unreachable!("no module constants")
        };
        assert_eq!(f.body.stmts.len(), 1, "expected one Stmt::ShellIf");
        match &f.body.stmts[0] {
            Stmt::ShellIf {
                cond,
                then_body,
                else_body,
            } => (cond, then_body.as_slice(), else_body.as_slice()),
            other => panic!("expected Stmt::ShellIf, got {other:?}"),
        }
    }

    #[test]
    fn parse_and_lower_if_then_fi() {
        // PMAT-1283: `if COND; then … fi` now PARSES into a
        // `Stmt::ShellIf` with an empty else-body. The condition is an
        // opaque LitStr (round-trips verbatim). Was refused pre-1283.
        let source = "\
if [ -f /tmp/x ]; then
  echo found
fi
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/cond.sh"), source)
            .expect("if/then/fi must parse");
        let (cond, then_body, else_body) = only_shell_if(&module);
        assert_eq!(cond, &Expr::LitStr("[ -f /tmp/x ]".to_string()));
        assert_eq!(
            then_body,
            &[Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::LitStr("found".to_string())],
            }]
        );
        assert!(else_body.is_empty(), "no else arm");
    }

    #[test]
    fn parse_and_lower_if_then_else_fi() {
        // The `else` arm parses into `else_body`.
        let source = "\
if [ $x -gt 3 ]; then
  echo big
else
  echo small
fi
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/cond2.sh"), source)
            .expect("if/then/else/fi must parse");
        let (cond, then_body, else_body) = only_shell_if(&module);
        assert_eq!(cond, &Expr::LitStr("[ $x -gt 3 ]".to_string()));
        assert_eq!(then_body.len(), 1);
        assert_eq!(else_body.len(), 1);
        assert_eq!(
            else_body[0],
            Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::LitStr("small".to_string())],
            }
        );
    }

    #[test]
    fn parse_and_lower_single_line_if() {
        // The compact one-liner form `if C; then A; else B; fi`.
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/cond3.sh"),
                "if [ $n -eq 0 ]; then echo zero; else echo nonzero; fi\n",
            )
            .expect("single-line if must parse");
        let (_cond, then_body, else_body) = only_shell_if(&module);
        assert_eq!(then_body.len(), 1);
        assert_eq!(else_body.len(), 1);
    }

    #[test]
    fn parse_and_lower_if_nested_in_for_loop() {
        // An `if` inside a `for` body (mixed block nesting).
        let source = "\
for i in 1 2; do
  if [ $i -eq 1 ]; then
    echo one
  fi
done
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/mix.sh"), source)
            .expect("if-in-for must parse");
        let (_kind, body) = only_shell_loop(&module);
        assert_eq!(body.len(), 1);
        assert!(
            matches!(&body[0], Stmt::ShellIf { .. }),
            "loop body must be the if, got {:?}",
            body[0]
        );
    }

    #[test]
    fn parse_and_lower_loop_nested_in_if_branch() {
        // A `for` loop inside an `if` then-branch (the other nesting mix).
        let source = "\
if [ -d /tmp ]; then
  for f in a b; do
    echo $f
  done
fi
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/loopif.sh"), source)
            .expect("loop-in-if must parse");
        let (_cond, then_body, _else) = only_shell_if(&module);
        assert_eq!(then_body.len(), 1);
        assert!(matches!(&then_body[0], Stmt::ShellLoop { .. }));
    }

    #[test]
    fn parse_and_lower_refuses_empty_if_condition() {
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/emptyif.sh"), "if ; then echo x; fi\n")
            .expect_err("empty if condition must be REFUSED");
        assert!(format!("{err:?}").contains("empty condition"));
    }

    #[test]
    fn parse_and_lower_refuses_unterminated_if() {
        let err = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/untermif.sh"),
                "if [ -f /tmp/x ]; then\n  echo hi\n",
            )
            .expect_err("unterminated if must be REFUSED");
        assert!(format!("{err:?}").contains("unterminated"));
    }

    #[test]
    fn parse_and_lower_elif_chain_desugars_to_nested_if() {
        // PMAT-1284: `elif` now PARSES — desugared into a nested
        // `Stmt::ShellIf` in the parent's `else_body`. `if C1; elif C2;
        // fi` → ShellIf{C1, .., else:[ShellIf{C2, .., else:[]}]}.
        let source = "\
if [ $x -eq 1 ]; then
  echo one
elif [ $x -eq 2 ]; then
  echo two
fi
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/elif.sh"), source)
            .expect("elif chain must parse");
        let (cond, then_body, else_body) = only_shell_if(&module);
        assert_eq!(cond, &Expr::LitStr("[ $x -eq 1 ]".to_string()));
        assert_eq!(then_body.len(), 1);
        // else_body is exactly the nested `elif` conditional.
        assert_eq!(else_body.len(), 1);
        let Stmt::ShellIf {
            cond: c2,
            then_body: t2,
            else_body: e2,
        } = &else_body[0]
        else {
            panic!(
                "elif must desugar to a nested ShellIf, got {:?}",
                else_body[0]
            );
        };
        assert_eq!(c2, &Expr::LitStr("[ $x -eq 2 ]".to_string()));
        assert_eq!(
            t2,
            &vec![Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::LitStr("two".to_string())],
            }]
        );
        assert!(
            e2.is_empty(),
            "no final else, so the innermost else is empty"
        );
    }

    #[test]
    fn parse_and_lower_elif_chain_with_final_else() {
        // A 3-way chain ending in `else` nests two deep.
        let source = "\
if [ $x -eq 1 ]; then
  echo one
elif [ $x -eq 2 ]; then
  echo two
else
  echo other
fi
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/elif2.sh"), source)
            .expect("elif+else chain must parse");
        let (_c1, _t1, else1) = only_shell_if(&module);
        // else1 = [ShellIf{C2, .., else:[echo other]}]
        let Stmt::ShellIf { else_body: e2, .. } = &else1[0] else {
            panic!("expected nested elif ShellIf");
        };
        assert_eq!(
            e2,
            &vec![Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::LitStr("other".to_string())],
            }],
            "the final else lands in the innermost else_body"
        );
    }

    #[test]
    fn parse_and_lower_refuses_elif_without_if() {
        // A stray `elif` with no preceding `if` is refused, never shred.
        let err = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/strayelif.sh"),
                "elif [ $x -eq 1 ]; then echo hi; fi\n",
            )
            .expect_err("stray elif must be REFUSED");
        assert!(format!("{err:?}").contains("elif"));
    }

    #[test]
    fn parse_and_lower_single_line_while_loop() {
        // PMAT-1276: `while COND; do … done` now PARSES into a
        // `LoopKind::While`. The condition is captured verbatim as an
        // opaque `Expr::LitStr` (the IR's v0.1.0 posture) — here
        // `[ -f /tmp/x ]`, which round-trips through the backend.
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/w.sh"),
                "while [ -f /tmp/x ]; do echo hi; done\n",
            )
            .expect("single-line while-loop must parse into a ShellLoop");
        let (kind, body) = only_shell_loop(&module);
        assert_eq!(
            kind,
            &LoopKind::While {
                cond: Expr::LitStr("[ -f /tmp/x ]".to_string()),
            }
        );
        assert_eq!(
            body,
            &[Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::LitStr("hi".to_string())],
            }]
        );
    }

    #[test]
    fn parse_and_lower_multi_line_while_loop_do_on_own_line() {
        // The `while` condition holds a `$VAR` ref; it stays LITERAL in
        // the opaque LitStr (the shell expands it at run time), so the
        // whole test predicate round-trips byte-for-byte.
        let source = "\
while [ $i -lt 3 ]
do
  echo $i
done
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/w2.sh"), source)
            .expect("multi-line while-loop must parse");
        let (kind, body) = only_shell_loop(&module);
        assert_eq!(
            kind,
            &LoopKind::While {
                cond: Expr::LitStr("[ $i -lt 3 ]".to_string()),
            }
        );
        assert_eq!(body.len(), 1);
        assert_eq!(
            body[0],
            Stmt::Cmd {
                program: "echo".to_string(),
                args: vec![Expr::ShellVar("i".to_string())],
            }
        );
    }

    #[test]
    fn parse_and_lower_until_loop() {
        // `until COND; do … done` — POSIX's inverted while — parses to
        // `LoopKind::Until` with the same opaque-condition treatment.
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/u.sh"),
                "until [ -e /tmp/done ]; do echo waiting; done\n",
            )
            .expect("until-loop must parse into a ShellLoop");
        let (kind, _) = only_shell_loop(&module);
        assert_eq!(
            kind,
            &LoopKind::Until {
                cond: Expr::LitStr("[ -e /tmp/done ]".to_string()),
            }
        );
    }

    #[test]
    fn parse_and_lower_while_loop_composes_with_flat_commands() {
        // A `while` loop between an assignment and a trailing command —
        // order preserved, condition opaque.
        let source = "\
i=0
while [ $i -lt 2 ]; do
  echo $i
  i=$((i+1))
done
echo after
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/w3.sh"), source)
            .expect("while composed with flat commands must parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("no module constants")
        };
        assert_eq!(f.body.stmts.len(), 3, "assign + while + trailing cmd");
        assert!(matches!(f.body.stmts[0], Stmt::ShellAssign { .. }));
        assert!(matches!(f.body.stmts[1], Stmt::ShellLoop { .. }));
        assert!(matches!(f.body.stmts[2], Stmt::Cmd { .. }));
    }

    #[test]
    fn parse_and_lower_refuses_empty_while_condition() {
        // `while ; do … done` has no condition — refuse rather than
        // build a degenerate loop.
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/we.sh"), "while ; do echo hi; done\n")
            .expect_err("empty while condition must be REFUSED");
        assert!(format!("{err:?}").contains("empty condition"));
    }

    #[test]
    fn parse_and_lower_nested_while_in_for_body() {
        // PMAT-1281: a `while` nested inside a `for` body now parses —
        // mixed loop dialects nest just as same-dialect ones do. The
        // inner while's opaque condition round-trips as a LitStr.
        let source = "\
for i in 1 2; do
  while [ $i -gt 0 ]; do
    echo $i
  done
done
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/nw.sh"), source)
            .expect("nested while-in-for must parse");
        let (_outer_kind, outer_body) = only_shell_loop(&module);
        assert_eq!(outer_body.len(), 1);
        let Stmt::ShellLoop {
            kind: inner_kind, ..
        } = &outer_body[0]
        else {
            panic!("expected nested ShellLoop, got {:?}", outer_body[0]);
        };
        assert_eq!(
            inner_kind,
            &LoopKind::While {
                cond: Expr::LitStr("[ $i -gt 0 ]".to_string()),
            }
        );
    }

    #[test]
    fn parse_and_lower_case_esac() {
        // PMAT-1285: `case WORD in PAT) BODY ;; … esac` now PARSES into
        // a `Stmt::ShellCase`. Multi-pattern arms (`b|c`) and the `*`
        // default are supported. Was refused pre-1285.
        use xpile_meta_hir::CaseArm;
        let source = "\
case $x in
  a) echo aye ;;
  b|c) echo bee-or-cee ;;
  *) echo other ;;
esac
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/c.sh"), source)
            .expect("case must parse");
        assert_eq!(module.items.len(), 1);
        let Item::Function(f) = &module.items[0] else {
            unreachable!("no module constants")
        };
        assert_eq!(f.body.stmts.len(), 1);
        let Stmt::ShellCase { word, arms } = &f.body.stmts[0] else {
            panic!("expected Stmt::ShellCase, got {:?}", f.body.stmts[0]);
        };
        assert_eq!(word, &Expr::ShellVar("x".to_string()));
        assert_eq!(arms.len(), 3);
        assert_eq!(
            arms[0],
            CaseArm {
                patterns: vec!["a".to_string()],
                body: vec![Stmt::Cmd {
                    program: "echo".to_string(),
                    args: vec![Expr::LitStr("aye".to_string())],
                }],
            }
        );
        // Multi-pattern arm `b|c`.
        assert_eq!(arms[1].patterns, vec!["b".to_string(), "c".to_string()]);
        // Default `*` arm.
        assert_eq!(arms[2].patterns, vec!["*".to_string()]);
    }

    #[test]
    fn parse_and_lower_single_line_case() {
        let module = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/c1.sh"),
                "case $x in a) echo aye ;; *) echo other ;; esac\n",
            )
            .expect("single-line case must parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!()
        };
        let Stmt::ShellCase { arms, .. } = &f.body.stmts[0] else {
            panic!("expected ShellCase");
        };
        assert_eq!(arms.len(), 2);
    }

    #[test]
    fn parse_and_lower_case_arm_with_nested_loop() {
        // An arm body may contain a nested loop (parsed recursively).
        let source = "\
case $y in
  go)
    for i in 1 2; do
      echo $i
    done
    ;;
  *) echo nope ;;
esac
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/c2.sh"), source)
            .expect("case with nested-loop arm must parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!()
        };
        let Stmt::ShellCase { arms, .. } = &f.body.stmts[0] else {
            panic!("expected ShellCase");
        };
        assert_eq!(arms.len(), 2);
        assert_eq!(arms[0].patterns, vec!["go".to_string()]);
        assert!(
            matches!(arms[0].body.as_slice(), [Stmt::ShellLoop { .. }]),
            "first arm body must be the nested loop, got {:?}",
            arms[0].body
        );
    }

    #[test]
    fn parse_and_lower_refuses_unterminated_case() {
        let err = BashrsFrontend
            .parse_and_lower(
                &PathBuf::from("/tmp/uc.sh"),
                "case $x in\n  a) echo aye ;;\n",
            )
            .expect_err("unterminated case must be REFUSED");
        assert!(format!("{err:?}").contains("unterminated"));
    }

    // ---- PMAT-1371: constructs that used to be SHREDDED now REFUSE ----
    //
    // Every one of the five negatives below exited 0 before this slice and
    // produced output that either failed `bash -n` or — worse, for the
    // here-doc pair — passed `bash -n` while executing DIFFERENTLY from the
    // source. The two positives pin the boundary: both were verified working
    // before the guards landed and must stay working, because an
    // over-broad guard here is a capability regression dressed as honesty.

    #[test]
    fn parse_and_lower_refuses_case_semi_amp_fallthrough() {
        // Was: exit 0 emitting a bare `&` inside arm `a`'s body with arm `b`
        // swallowed into it; `bash -n` on the output → rc=2.
        let source = "\
case \"$x\" in
 a) echo A ;&
 b) echo B ;;
esac
";
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/fa.sh"), source)
            .expect_err("`;&` fall-through must be REFUSED, not shredded");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("fall-through") && msg.contains(";&"),
            "refusal must name the fall-through operator, got: {msg}"
        );
    }

    #[test]
    fn parse_and_lower_refuses_case_semi_semi_amp_fallthrough() {
        // `;;&` takes a DIFFERENT shred path from `;&` — the `;;` split
        // consumes its own separator and leaves the stray `&` glued to the
        // next arm's PATTERN slot — so it needs its own witness. The guard
        // must also report the `;;&` spelling, not `;&`.
        let source = "\
case \"$x\" in
 a) echo A ;;&
 b) echo B ;;
esac
";
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/fb.sh"), source)
            .expect_err("`;;&` fall-through must be REFUSED, not shredded");
        let msg = format!("{err:?}");
        assert!(
            msg.contains(";;&"),
            "refusal must name the `;;&` spelling specifically, got: {msg}"
        );
    }

    #[test]
    fn parse_and_lower_refuses_heredoc() {
        // THE WORST SHAPE: this used to exit 0 and emit a script that
        // passes `bash -n` but whose here-doc body had "  keep  me"
        // collapsed to "keep me" and the blank line deleted. A silent
        // semantic divergence no downstream check catches.
        let source = "\
cat <<EOF
  keep  me

after blank
EOF
";
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/hd.sh"), source)
            .expect_err("here-doc must be REFUSED, not silently reflowed");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("here-document"),
            "refusal must name the here-document, got: {msg}"
        );
    }

    #[test]
    fn parse_and_lower_refuses_heredoc_in_loop_body() {
        // The nested path reaches `lower_flat_line` through
        // `parse_segment_seq` rather than the top-level walk, so it is a
        // genuinely distinct route. Before the guard, the backend's
        // `indent_body` tab-prefixed the `EOF` terminator, producing
        // "here-document delimited by end-of-file" — a different failure
        // from the top-level case, which is why both are witnessed.
        let source = "\
for i in a b; do
 cat <<EOF
 hi
EOF
done
";
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/hdl.sh"), source)
            .expect_err("here-doc in a loop body must be REFUSED");
        assert!(format!("{err:?}").contains("here-document"));
    }

    #[test]
    fn parse_and_lower_refuses_heredoc_attached_and_fd_prefixed_spellings() {
        // PMAT-1377 — THE HOLE PMAT-1371 LEFT. Its guard matched a `Bare`
        // token that STARTS WITH `<<`, i.e. only the space-separated
        // `cat <<EOF`. The v0.1.0 tokenizer splits on WHITESPACE alone and
        // does not split an operator off a word, so anything glued to the
        // operator hid it inside a longer token and sailed past.
        //
        // Every spelling below exited 0 before this fix. The flat ones
        // reproduced PMAT-1371's exact headline defect — `bash -n` CLEAN on
        // the emitted script, which then ran DIFFERENTLY (a body of
        // "  keep  me" / "" / "after blank" came back as "keep me" /
        // "after blank"). The nested ones were worse: `indent_body`
        // tab-prefixed the terminator, so the emitted script did not parse.
        for (label, source) in [
            ("attached", "cat<<EOF\n  keep  me\n\nafter blank\nEOF\n"),
            ("fd 0", "cat 0<<EOF\n  keep  me\nEOF\n"),
            ("fd 1", "cat 1<<EOF\nx\nEOF\n"),
            ("attached tab-strip", "cat<<-EOF\n\tx\n\tEOF\n"),
            (
                "attached in a for body",
                "for f in a b; do\n cat<<EOF\n x y\nEOF\ndone\n",
            ),
            (
                "fd-prefixed in an if body",
                "if true; then\n cat 0<<EOF\n x y\nEOF\nfi\n",
            ),
        ] {
            let err = match BashrsFrontend.parse_and_lower(&PathBuf::from("/tmp/hdx.sh"), source) {
                Err(e) => e,
                Ok(m) => panic!(
                    "`{label}` here-doc spelling was ACCEPTED and lowered to {} item(s) — \
                     the PMAT-1371 guard has a hole again",
                    m.items.len()
                ),
            };
            let msg = format!("{err:?}");
            assert!(
                msg.contains("here-document"),
                "`{label}` must refuse AS A HERE-DOCUMENT (a generic parse failure would \
                 not tell the user what to do), got: {msg}"
            );
        }
    }

    #[test]
    fn parse_and_lower_arith_shift_is_not_a_heredoc() {
        // PMAT-1377, the RED half of the widening. PMAT-090 captures a whole
        // `$((…))` arithmetic expansion as ONE `Bare` token, so widening the
        // scan from `starts_with("<<")` to `contains("<<")` put every LEFT
        // SHIFT in the blast radius. `$((` is exempted before the scan, and
        // these must keep lowering.
        //
        // The ASSIGNMENT form reaches the guard by a DIFFERENT route: the
        // full-line tokenize trips the "adjacent to a bareword" rule, the
        // guard fails open, and the assignment branch handles it from
        // `value_part` alone — so it is pinned separately rather than
        // assumed to follow from the command form.
        use xpile_meta_hir::Item;
        for (label, source) in [
            ("spaced shift", "echo $((1 << 2))\n"),
            ("tight shift", "echo $((1<<2))\n"),
            ("right shift", "echo $((8 >> 1))\n"),
            ("assignment-form shift", "x=$((1<<2))\necho $x\n"),
            ("escaped angles", "echo a\\<\\<b\n"),
            ("single-quoted", "echo 'a << b'\n"),
        ] {
            let module = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/ok.sh"), source)
                .unwrap_or_else(|e| {
                    panic!("`{label}` is NOT a here-document and must still LOWER, got: {e:?}")
                });
            assert!(
                matches!(module.items.first(), Some(Item::Function(_))),
                "`{label}` must lower to a function, got: {:?}",
                module.items
            );
        }
    }

    #[test]
    fn parse_and_lower_refuses_bare_ampersand() {
        // Was: emitted verbatim → `bash -n` rc=2.
        let source = "echo a\n&\necho b\n";
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/amp.sh"), source)
            .expect_err("a bare `&` in command position must be REFUSED");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("command position"),
            "refusal must name the command-position boundary, got: {msg}"
        );
    }

    #[test]
    fn parse_and_lower_case_arm_trailing_background_ampersand_still_ok() {
        // POSITIVE non-regression. A TRAILING `&` is POSIX
        // background-execution and round-trips correctly; only `&` in
        // COMMAND position is the fall-through shred. Refusing `&`
        // generally would have broken this working construct.
        use xpile_meta_hir::Item;
        let source = "\
case \"$x\" in
 a) sleep 0 & ;;
 *) echo d ;;
esac
";
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/bg.sh"), source)
            .expect("`cmd &` background execution must still LOWER");
        assert!(
            matches!(module.items.first(), Some(Item::Function(_))),
            "background-`&` case must lower to a function, got: {:?}",
            module.items
        );
    }

    #[test]
    fn parse_and_lower_double_quoted_heredoc_operator_still_ok() {
        // POSITIVE non-regression, and the reason the here-doc guard is
        // TOKEN-level: `<<` inside a double-quoted string is ordinary text
        // and round-trips today. A `line.contains("<<")` guard would
        // regress it — the exact inverse of the `;&` guard, where naive
        // matching is safe.
        use xpile_meta_hir::Item;
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/qq.sh"), "echo \"p << q\"\n")
            .expect("`<<` inside double quotes must still LOWER");
        assert!(
            matches!(module.items.first(), Some(Item::Function(_))),
            "quoted `<<` must lower to a function, got: {:?}",
            module.items
        );
    }

    #[test]
    fn parse_and_lower_refuses_case_nested_in_loop() {
        // A `case` inside a loop body is out of slice-1 scope (the
        // `;`-segment split would mangle the arm `;;`). Refuse.
        let source = "\
for i in 1 2; do
  case $i in
    1) echo one ;;
  esac
done
";
        let err = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/cnl.sh"), source)
            .expect_err("case-in-loop must be REFUSED at this slice");
        let msg = format!("{err:?}");
        assert!(msg.contains("case"));
        // The refusal must state the TRUE boundary — top-level `case` IS
        // supported (PMAT-1285); a flat "not supported" would de-lie the
        // shipped capability (PMAT-1287 skeptic finding).
        assert!(
            msg.contains("top-level only"),
            "case-in-loop refusal must name the real boundary, got: {msg}"
        );
    }

    #[test]
    fn control_flow_keywords_only_fire_in_command_position() {
        // Guard against over-rejection: control-flow keywords used as
        // ARGUMENTS (not at a command position) must still parse as a
        // flat command. `grep -w done file` and `echo if then` are
        // ordinary commands whose args merely happen to spell
        // keywords; they must NOT be refused.
        use xpile_meta_hir::Item;
        for ok in &["grep -w done file\n", "echo if then else\n", "ls for\n"] {
            let module = BashrsFrontend
                .parse_and_lower(&PathBuf::from("/tmp/ok.sh"), ok)
                .unwrap_or_else(|e| {
                    panic!("flat command with keyword-as-arg must parse: {ok:?} -> {e:?}")
                });
            let Item::Function(f) = &module.items[0] else {
                unreachable!("test fixture has no module constants")
            };
            assert_eq!(
                f.body.stmts.len(),
                1,
                "keyword-as-argument line `{ok}` should be one flat Cmd"
            );
        }
    }

    #[test]
    fn flat_command_subset_still_parses_after_pmat_989() {
        // Regression: the control-flow refusal MUST NOT disturb the
        // existing flat-command subset. A plain script still lowers
        // to one Cmd per line.
        use xpile_meta_hir::Item;
        let module = BashrsFrontend
            .parse_and_lower(&PathBuf::from("/tmp/flat.sh"), "echo hello\nls /tmp\npwd\n")
            .expect("flat commands must still parse");
        let Item::Function(f) = &module.items[0] else {
            unreachable!("test fixture has no module constants")
        };
        assert_eq!(f.body.stmts.len(), 3);
    }
}
