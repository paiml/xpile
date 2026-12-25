# CLI reference

> **Governing contract:** [`C-XPILE-BACKEND-TRAIT`](contracts.md#c-xpile-backend-trait)
> for emit-side dispatch and citation. The invariants it pins:
> `target_ownership` (each `--target` reaches exactly one backend) and
> `compile_contract_citation` (a target-specific construct may not be
> emitted without a Layer-5 citation). It pins nothing about ERROR
> paths — through v0.1.617 this line said it governed them (PMAT-1437).

All commands are subcommands of `xpile`. Run `xpile --help` or
`xpile <cmd> --help` for inline documentation.

## `xpile info` (default)

Lists registered frontends and backends.

```bash
$ xpile info
xpile — polyglot transpile workbench

Code lane:
  frontends (5 registered, 4 lowering):
    - python (py, pyi)
    - c (c, h)
    - ruchy (ruchy)  [routing only — INPUT refuses, no parser]
    - bashrs (sh, bash, zsh, mk)  [claims REFUSED — no parser: *.mk, Makefile, Dockerfile]
    - wasm (wat)
  backends (9):
    - rust → Rust
    - ruchy → Ruchy
    - ptx → Ptx
    - wgsl → Wgsl
    - spirv → Spirv
    - wasm → Wasm
    - lean → Lean
    - bashrs → Shell
    - forjar → ForjarYaml

Proof lane:
  contract_frontends (1):
    - latex ← LatexMath
  contract_backends (2 registered, 0 rendering):
    - lean-theorem → LeanTheorem  [scaffold — fixed `_scaffold` payload, ignores the contract]
    - latex → LatexMath  [scaffold — fixed `_scaffold` payload, ignores the contract]
```

Use this to confirm your install can see every lane. The two count forms are
load-bearing: `frontends (5 registered, 4 lowering)` and `contract_backends
(2 registered, 0 rendering)` mean the registry holds entries that do **not**
do the job their name implies. `ruchy` is registered so a `.ruchy` input gets
a specific refusal rather than a generic one (PMAT-1346), and both proof-lane
contract backends are scaffolds that return a fixed `_scaffold` payload for
every contract (PMAT-1429). The third form, `[claims REFUSED — no parser: …]`,
is the PARTIAL case (PMAT-1433): `bashrs` genuinely lowers `.sh` / `.bash` /
`.zsh`, so it counts among the 4 lowering frontends, but `*.mk`, `Makefile` and
`Dockerfile` are routed only so the refusal can name the missing dialect — they
never lower. Read the extension list as "what reaches this frontend", not "what
it parses"; the bracket is what separates the two. This transcript is
regenerated from the binary and pinned by
`crates/xpile/tests/cli_docs_drift.rs`.

## `xpile transpile`

```bash
xpile transpile [OPTIONS] <INPUT>
```

The main command. The file extension selects the frontend; `--target`
selects the backend.

| Flag | Default | Meaning |
|---|---|---|
| `<INPUT>` | required | path to the source file |
| `--target <T>` | `rust` | one of `rust`, `ruchy`, `ruchy5`, `ptx`, `wgsl`, `spirv`, `wasm`, `lean`, `shell`, `forjar`, or one of the aliases `wat`, `sh`, `bash`, `forjar-yaml` (see [Backends](./backends.md)) |
| `--out <P>` | stdout | output path |
| `--emit-crate <D>` | — | write a buildable Cargo crate instead of printing; `--target rust` only |
| `--contracts <on\|off>` | `on` | emit / suppress the `xpile-contract:` citations |
| `--hardware <H>` | — | hardware profile (`ptx`, `ptx:sm_89`); **required** to reach `--target ptx`, refused on every other target |

Examples:

```bash
xpile transpile factorial.py                     # Python → Rust (default)
xpile transpile factorial.py --target ruchy      # Python → Ruchy
xpile transpile factorial.py --target lean       # Python → Lean 4
xpile transpile script.sh --target shell         # Shell round-trip
xpile transpile factorial.py --out factorial.rs  # Write to a file
```

If a backend cannot lower a particular construct, `transpile` exits
non-zero and writes no artifact; the message names the backend that
refused and the construct it refused. Some messages also name the
governing contract and a better `--target` — the
[shell-roundtrip tutorial](../tutorials/shell-roundtrip.md) shows one
that does — but that is house style, not a guarantee, and most
backends do neither. The counts are measured, and they live in exactly
one place: [Backends → Status](backends.md#status). Through v0.1.617
this paragraph asserted both halves as universal (PMAT-1437,
PMAT-1438).

## `xpile hybrid`

Phases 1–2 of the hybrid flow (§16). Walks a module directory, dispatches
each source file to its frontend, and reconciles the cross-language FFI
boundaries (`FfiManifest::reconcile`) into a manifest. Prints one line per
resolved boundary (symbol, from→to, shim_id); on unresolved boundaries it
prints them and exits non-zero — the `manifest_completeness` gate of
`C-FFI-CPYTHON-EXT`.

```bash
xpile hybrid [OPTIONS] <PATH>
```

`<PATH>` is a directory holding the mixed-language module (e.g. `app.py`
alongside `_core.c`); sources are detected by extension.

| Flag | Meaning |
|---|---|
| `--emit-shims <P>` | Phase 4 — write the reconciled Rust FFI shims (`extern "C"` + safe wrappers) |
| `--emit-workspace <D>` | Phase 5a — emit a buildable Cargo workspace (a `build.rs` that cc-compiles the C side and links the shims) |
| `--verify` | Phases 3+5 — emit to a temp dir, `cargo build`, run the linked artifact, and differential-check its stdout against the CPython reference. Exit 0 on match, non-zero on divergence; graceful-skips at exit 0 when `cc`/`python3`/`cargo` are unavailable |
| `--repair` | Phase 6 — on a build failure or divergence, drive the bounded, fail-closed `xpile-agent` repair loop and re-verify through the same path. Requires `--verify`; fail-closed (non-zero) when no rule applies |

`--verify` is the north-star executing differential: it is the one command
that compares xpile's output against CPython by *running* both, rather than
by comparing text.

## `xpile diamond`

Reports per-contract Diamond-tier coverage. Walks every YAML in
`contracts/` and counts `_diamond`-suffixed `lean_theorem:` references.

```bash
xpile diamond [--contracts-dir <DIR>] [--format <human|json>] [--json]
```

`--json` is an alias for `--format json`. If both are given, `--json` wins
(as with `xpile program comply`), so `--format human --json` prints JSON.

The `--contracts-dir` flag defaults to `./contracts`. If you installed
xpile via `cargo install xpile` and don't have a checkout, point this
at a clone of the repo.

JSON output is consumed by the CI gate at
`crates/xpile/tests/diamond_coverage.rs`. That gate does **not** hold a
universal depth above 1. It holds a depth-13 floor over a *named,
grandfathered* set — the contracts that had already reached it when the
gate was written (PMAT-475) — so a contract joining the substrate today
is checked against depth-1 and nothing deeper. The universal depth over
the whole population is whatever `xpile diamond`'s totals block reports,
and it is set by the shallowest contract, not by the deep core.

See [The Diamond-tier substrate](../concepts/diamond-substrate.md) for
what the numbers mean.

## `xpile quorum`

Reports the §14.4 N-of-M oracle quorum per contract.

```bash
xpile quorum [--contracts-dir <DIR>] [--json]
```

For each contract, tallies votes across the four strata:

- **Semantic** — `lean_theorem:` refs in the contract YAML. On the
  pilot contracts (below), only the refs with a `shipped_binding:`
- **Symbolic** — `kani_harness:` refs in the contract YAML
- **Runtime** — the union of fixtures under `tests/fixtures/`
  mentioning the contract ID and top-level `*.rs` files under each
  `--witness-dir` that mention it *and* carry a runtime-availability
  probe call (naming the ID alone is not execution)
- **Extrinsic** — mentions of the contract ID inside roadmap work items.
  A mention outside every work item (the roadmap preamble) is not a vote

A contract is **QUORUM** when ≥1 vote arrives from ≥3 strata,
**PARTIAL** at 1–2, **UNVERIFIED** at 0. The command's last line is the
live totals — read it there rather than from this page. Not every
contract is at quorum; the PARTIAL count is routinely non-zero as new
contracts land ahead of their Lean or Kani votes.

### Semantic pilot: theorems bound to shipped code (PMAT-2163)

Most `lean_theorem:` refs are about a Lean re-implementation of the
construct, so no edit to xpile could turn one red. A contract whose
`metadata:` says `quorum_semantic: shipped-bound` counts a Semantic vote
only for an obligation with a `shipped_binding:`. That field names a test
that runs xpile's shipped output against pins in the Lean file. A theorem
is bound only if its statement names a model function those pins reach.
`crates/xpile/tests/quorum_semantic_pilot_witness.rs` derives that set
from the Lean source and holds the YAML to it.

"Bound" means the theorem is about a function whose values are checked
against the shipped binary on the pinned inputs. It does not mean the
theorem itself was checked against the binary.

Only these contracts use the rule. The other contracts still count every
`lean_theorem:` ref, and the report's last line says so. This table is
checked against the binary by the same test:

| contract | Semantic (pilot rule) | Semantic (every `lean_theorem:`) |
|---|---|---|
| `C-PY-INT-ARITH` | 3 | 42 |
| `C-BASHRS-POSIX-IDEMPOTENCE` | 1 | 18 |

## `xpile audit`

Reports falsifier F1 (Layer-1 contract citation coverage) for a
corpus. Walks the given path, transpiles every recognised source file,
and reports the % of **the functions that require a citation** which
actually carry one. The denominator is *not* every emitted function: it
is the subset whose `applicable_contracts()` is non-empty
(XPILE-FALSIFY-002 / PMAT-023 narrowed it there precisely because
comparison-only and logical-only functions correctly emit none). The
report prints both numbers on separate lines — `functions emitted` and
`require citation` — and F1 is the second one's coverage. On a corpus
of three functions of which one does arithmetic, it reads:

```text
  functions emitted   : 3
  require citation    : 1
  with citation       : 1
  coverage (F1)       : 100.0%   [OK]
```

Through v0.1.617 this page described the denominator as "emitted
functions", which reads that same output as 33.3%.

```bash
xpile audit <PATH>
```

Drives the `XPILE-FALSIFY-001` metric from the provability roadmap —
the falsifier fires if Layer-1 coverage ever drops below the contracted
threshold.

## `xpile attestations`

Reports the Extrinsic stratum's per-contract attestation counts.
Walks `contracts/*.yaml` to discover the contract ID universe, then
scans `roadmap.yaml` work-item mentions for each ID.

```bash
xpile attestations [--contracts-dir <DIR>] [--roadmap <PATH>]
```

Feeds the §14.4 quorum's Extrinsic-stratum vote tally alongside
Semantic (Lean), Symbolic (Kani), and Runtime (diff_exec).

A contract is attested when at least one work item mentions it. A
contract named only in the roadmap preamble is listed as unattested,
with its mention count (`preamble_only` in `--json`).

## `xpile surface`

```bash
xpile surface [--format <human|json>] [--json]
```

Prints the top-level commands, each with its declared intent and its
arguments. `--format` defaults to `human`; `--json` selects JSON whatever
`--format` says. The JSON carries `"schema": "paiml-surface/v1"`, the tool
name and version, and for each command `name`, `intent`, `about` and `args`.
Each argument has `name`, `long`, `short`, `required`, `default` and
`value_names`.

The intent is one of `ask`, `observe`, `plan`, `act`, `change` or `repair`.
The mapping lives in the `INTENTS` table in `crates/xpile/src/surface.rs`.
The command prints nothing and fails if a top-level command has no entry, an
entry names no command, or an entry is listed twice. `help` and hidden
commands are left out, so `xpile comply` does not appear; `program` does,
with intent `ask`. Only top-level commands are listed, not the subcommands of
`program`.

## `xpile program`

Runs pre-act compliance checks without transpiling or compiling to disk (`xpile comply` uses the default `program` noun).

```bash
xpile program comply [OPTIONS] [TARGET]
```

| Flag | Default | Meaning |
|---|---|---|
| `[TARGET]` | — | source file or directory to check |
| `--target <BACKEND>` | `rust` | backend target to validate constructs against |
| `--hardware <H>` | — | hardware profile (`ptx`, `ptx:sm_89`) for `--target ptx` |
| `--format <human\|json>` | `human` | output format |
| `--json` | — | emit JSON (`paiml-comply/v1`, alias for `--format json`) |
| `--self-test` | — | check a built-in good fixture and a planted-bad fixture for the listed rules only, not every rule, instead of a target; prints a fixed report, writes only to a directory it creates under `TMPDIR` and removes on normal exit, rejects a `[TARGET]` (exit 2), and exits `3` unless the good fixture is clean and each planted fault for the listed rules is reported under its rule, with no other violation |

Exit codes: `0` pass, `1` fail (violations found), `2` no verdict (empty/missing target, bad usage, or a contract corpus on disk with no `docs/roadmaps/roadmap.yaml`), `3` contract or tool broken.

Violation rules: `parse` and `supported_constructs` check the sources. `proof_bindings` reports a required contract that is missing from the corpus, declares no `lean_theorem:` binding (an empty value does not count), or is declared by more than one contract file. `ledger_rows` reports a required contract with no row in the roadmap ledger. A roadmap row counts for an id as a whole token: `-V<n>` names the same contract, and any other suffix (`-2`, `-ARITH`, `-queued`) does not. A target with its own `contracts/` directory requires every contract in it, except one that declares `layer: architectural` under `metadata.xpile` (or a top-level `xpile:` key); the same text inside a `description:` block does not count.

The whole-project rule applies to a directory target only. A file target is checked against the contracts its sources require, so the same project can pass as a file and fail as a directory. An unreadable roadmap ledger is exit `3`; a missing one is exit `2`.

## `xpile help`

```bash
xpile help [SUBCOMMAND]
```

Prints help for a subcommand. Equivalent to `--help`.
