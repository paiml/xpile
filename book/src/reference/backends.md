# Backends

> **Governing contract:** [`C-XPILE-BACKEND-TRAIT`](contracts.md#c-xpile-backend-trait)
> — Layer 3 (architectural), code lane, kind: pattern. Every backend
> implements this trait. The invariants it pins: `target_ownership`,
> `lower_idempotency`, `target_consistency`, `compile_contract_citation`,
> `frame_lower_is_pure` (plus thirteen Diamond refinements over the same
> records). Every one of them is a property of the SUCCESS path — the
> contract says nothing at all about what a REFUSAL message contains.
> Through v0.1.617 this blockquote claimed it pinned "error paths must
> name the governing contract" and a "target-suggestion message"; it
> pins neither, and five of the nine backends do neither. See the
> measured table below and PMAT-1437.

A backend reads a `xpile_meta_hir::Module` and emits an artifact in some target
language. Backends never see other backends; they all read from
meta-HIR.

## Status

`xpile info` prints this table live from the `Target` enum the CLI
actually dispatches through — prefer it to this page.

**`Name` and `--target` are two different strings, and for one backend
they differ.** `Name` is the registry key `xpile info` prints on the
left of the arrow; `--target` is what you pass on the command line, and
what `parse_target` accepts. They coincide for eight of the nine
backends. They do **not** for the shell backend: `xpile info` prints
`- bashrs → Shell`, and the flag is `--target shell`. Through
v0.1.617 this column published `bashrs`, which the CLI rejects outright
(`unknown target`) — see PMAT-1430.

| Backend | Name | `--target` | Status | Crate |
|---|---|---|---|---|
| Rust    | `rust` | `rust` | ✅ **Real emission** (Python-floor semantics, `.checked_*()` for `C-PY-INT-ARITH`) | `xpile-rust-codegen` |
| Ruchy   | `ruchy` | `ruchy`, `ruchy5` | ✅ **Real emission** (same overflow semantics; [how far it gets](#how-far-the-ruchy-lane-actually-gets); [`ruchy5`](#the-ruchy-5-writer)) | `xpile-ruchy-codegen`, `xpile-ruchy5-codegen` |
| Lean 4  | `lean` | `lean` | ✅ **Real emission** (`def`, `Int.fdiv`/`Int.fmod`; `Int` is unbounded) | `xpile-lean-codegen` |
| Shell   | `bashrs` | `shell` | ✅ **Real emission** (round-trip with bashrs-frontend) | `bashrs-backend` |
| WASM    | `wasm` | `wasm` | ✅ **Real emission** (WebAssembly text; assembled and executed in CI) | `xpile-wasm-codegen` |
| PTX     | `ptx` | `ptx` | ✅ **Real emission** — `--hardware ptx:<sm_XX>` is **required** to reach it | `xpile-ptx-codegen` |
| WGSL    | `wgsl` | `wgsl` | ✅ **Real emission** (scalar subset) | `xpile-wgsl-codegen` |
| SPIR-V  | `spirv` | `spirv` | ✅ **Real emission** (scalar subset) | `xpile-spirv-codegen` |
| forjar  | `forjar` | `forjar` | ✅ **Real emission** from **shell-origin** modules; refuses Python-origin input with a reason | `xpile-forjar-codegen` |

`--target` also accepts the aliases `wat` (→ `wasm`), `sh` / `bash`
(→ `shell`) and `forjar-yaml` (→ `forjar`). All four resolve to the
canonical target in the table above and are otherwise indistinguishable
from it. `xpile transpile --help` and the `unknown target` refusal both
name the ten canonical spellings AND the four aliases; through
PMAT-1435 they named only the nine, so this sentence was the only place
in the repo that said so.

The proof lane registers two contract backends, `lean-theorem` and
`latex`. Both are **scaffolds**: each returns a fixed `_scaffold`
payload that no field of the contract can influence, so neither
actually renders contract YAML today. `xpile info` reports them as
`contract_backends (2 registered, 0 rendering)` and tags each one;
`crates/xpile/tests/proof_lane_scaffold_witness.rs` measures the
contract-independence rather than asserting it. Real rendering is
v0.2.0 work — see PMAT-1429.

A ✅ here means "emits for its supported subset", not "emits for every
program" — each backend refuses constructs outside its subset rather
than emitting something wrong. **That refusal, and its exit status, is
the guarantee. What the refusal MESSAGE contains is not.**

Through v0.1.617 this paragraph said the message names "the governing
contract and, where one exists, a better `--target`". It usually names
neither. The table below is **measured**, not asserted:
`crates/xpile/tests/backend_refusal_disclosure_witness.rs`
(XPILE-BACKENDREFUSE-001) runs a fixed seven-program corpus against
every registered backend, keeps the failures that reached that
backend's own `lower()`, and re-derives these counts on every run. It
compares them by **equality** — improving a message reds the gate and
this table has to move with it.

<!-- XPILE-BACKENDREFUSE-001:BEGIN -->
| Backend | refusals probed | naming a contract ID | suggesting a `--target` |
|---|---|---|---|
| `bashrs` | 6 | 0 | 0 |
| `forjar` | 6 | 0 | 0 |
| `lean` | 4 | 1 | 4 |
| `ptx` | 6 | 0 | 0 |
| `ruchy` | 2 | 1 | 1 |
| `rust` | 1 | 1 | 1 |
| `spirv` | 7 | 0 | 0 |
| `wasm` | 2 | 1 | 1 |
| `wgsl` | 7 | 0 | 0 |
<!-- XPILE-BACKENDREFUSE-001:END -->

Read it as a property of that corpus, not a verdict on each backend: a
single probe samples one of a backend's many refusal messages. What it
does establish is that the old universal claim was false — 4 of 41
probed refusals named a contract ID, 7 named a better `--target`, and
`ptx`, `wgsl`, `spirv`, `bashrs` and `forjar` did neither in any of
theirs. Every message *does* name the backend that refused and what it
refused. The `ruchy` row has `ruchy5` too, without what its source check refuses. See the
[shell round-trip tutorial](../tutorials/shell-roundtrip.md) for a
worked example.

## Rust backend — what's emitted

The Rust backend produces:

- `pub fn` declarations with typed parameters and typed returns
- All binary + unary operators using Python semantics:
  - `//` → `checked_div` + a floor correction (subtract 1 when the remainder
    is non-zero and its sign differs from the divisor's)
  - `%` → `checked_rem` + a floor correction (add the divisor under the same
    condition), so the result takes the **divisor's** sign as CPython does
  - neither uses `div_euclid` / `rem_euclid`: PMAT-538 removed those in
    v0.1.237 because they only match Python for a *positive* divisor
    (`7 % -3` is `-2` in Python but `1` under `rem_euclid`)
  - `*`, `+`, `-` → `checked_mul`, `checked_add`, `checked_sub`
- `.expect("…contract C-PY-INT-ARITH slow path…")` on every arithmetic
  wrap — the panic text **names the contract**
- A `// xpile-contract: <ID>` citation above each emitted function
  **whose body uses a construct a contract governs** — not above every
  function. `applicable_contracts()` is empty for comparison-only,
  logical-only, constant-only and call-only bodies, and those emit no
  citation line at all (see [frontends](frontends.md#python-frontend--whats-supported)).
  Through v0.1.617 this bullet stated it unconditionally.

The semantics-preserving choice of `checked_div_euclid` over the
sloppy `/` operator is what discharges Layer-1 of `C-PY-INT-ARITH`:
Python `7 // -2 == -4`, not `-3`. The Rust default would be wrong; the
backend's choice is **right by construction**.

## Lean 4 backend — what's emitted

The Lean backend produces:

- `def` declarations with `Int`/`Nat`/typed parameters
- `Int.fdiv` and `Int.fmod` for `//` and `%`
- a `/-- xpile-contract: <ID>[, <ID>]* -/` docstring above each emitted
  definition (one comma-separated docstring, because Lean permits at
  most one per declaration). Through v0.1.617 this was an
  `@[xpile_contract "<ID>"]` attribute, which no Lean prelude registers
  and which therefore made the default emit unparseable — PMAT-1405
  replaced it, and `crates/xpile/tests/lean_default_emit_witness.rs`
  now runs `lean` on the default emit rather than asserting about it.

Because Lean's `Int` is unbounded, `C-PY-INT-ARITH` is satisfied **by
construction** — no overflow checks are needed. The emitted Lean is
typically the most concise emit xpile produces.

## Shell backend — what's emitted

The bashrs backend produces:

- A `#!/bin/sh` shebang (normalised to the supported POSIX dialect)
- A `# xpile-bashrs-backend (v0.1.0 ...)` provenance comment
- A `# xpile-contract: C-BASHRS-POSIX-IDEMPOTENCE` citation
- One emitted `Cmd` statement per source command

See [shell-roundtrip tutorial](../tutorials/shell-roundtrip.md) for
real output.

## Calling a backend as a library

```rust
use xpile_backend::{Backend, BackendConfig, Profile, Target};
use xpile_rust_codegen::RustBackend;

let config = BackendConfig {
    target: Target::Rust,
    profile: Profile::RustOut,
    hardware: None,
    emit_contracts: true,
};
let backend = RustBackend;
let artifact = backend.lower(&module, &config)?;
// `artifact` is a `xpile_backend::Artifact`; `artifact.primary` is the
// emitted Rust source.
```

The `Backend` trait surface is intentionally minimal — see
[Adding a backend](../contributing/adding-a-backend.md) for the full
implementation guide.

### How far the Ruchy lane actually gets

`✅ Real emission` above means xpile emits a `.ruchy` artifact for every input
in its subset — and it does, for all of them. It does **not** mean the artifact
survives the Ruchy toolchain. Measured over the repo's own
`crates/xpile/tests/oracle_fixtures/*.py` with `ruchy` v4.2.1:

<!-- XPILE-RUCHYCONF-001:BEGIN -->
| stage | fixtures |
|---|---|
| `xpile transpile … --target ruchy` emits | 39 of 39 |
| `ruchy check` (parse) accepts | 18 of 39 |
| `ruchy transpile` produces Rust | 16 of 39 |
| `rustc` compiles that Rust | 8 of 39 |
<!-- XPILE-RUCHYCONF-001:END -->

So **"compiles to Rust" holds for 8 of 39**, and 21 emitted artifacts do not
parse as Ruchy at all (`Expected RightBrace, found Let`). Through v0.1.617 the
Status cell said `compiles to Rust` with no qualifier and the README diagram
said `full emission (compiles to Rust)` — both read as a property of the lane
rather than of a minority of it (PMAT-1440 established the `✅` itself is
honest; this is the parenthetical beside it).

The counts are re-derived by
`crates/xpile/tests/ruchy_conformance_witness.rs` (XPILE-RUCHYCONF-001) from
the live fixture directory, with no denominator written down anywhere — so a
39th fixture cannot silently make this table stale, which is how the sibling
figures in `ruchy_exec_witness.rs` came to read `38`.

⚠️ **CI cannot check the numbers.** `ruchy` is not installed in any workflow,
so the four counts are verified only where the toolchain is present; the
*wording* rule below them is checked everywhere. That split is stated here
rather than left to be discovered.

### The Ruchy 5 writer

`--target ruchy5` accepts a Python module of functions, after `from __future__` imports if any.
Parameters and results have the type `int`, `float` or `bool`; a parameter can be a `list` of one of them, which is only read:
`xs[0]`, `xs[-1]`, `len(xs)`, `for x in xs`, and `xs[i]` in `for i in range(len(xs))`. The body assigns names (`=`, `+=`,
`-=`, `*=`, `x: int = 1`, `x = y = 1`, `x, y = y, x`), may hold `pass`, `if`, `elif`, `else`, an early
`return`, `while` and `for i in range(...)` with the step 1 or -1, and returns a value on every way through it.
Expressions are names, numbers, `True`, `False`, `+ - * // %`, `/` with a float, negation, a comparison of two values, `not`,
`and` / `or` of `bool`, `x if p else y`, `bool(x)`, `round(n)` of an `int`, `abs`, and `min` / `max` of two or more; both sides of an operator have one type, except an `int` beside a `float` in arithmetic.

[Python to Ruchy 5, form by form](ruchy5.md) shows each form with its text.

A function can call another one of the file. Recursion is refused: CPython stops it at a depth of 1000 calls.
A name that Ruchy 5 does not take is changed: `total` is written `total_`, and `N` is written `v_N`.

Everything else is refused by name and no file is written: any other import or call, a parameter default,
a missing type, an encoding line (`coding:` or `coding=` in line 1 or 2, also for UTF-8), a returned float
literal of 2^53 or more, and a name that is not ASCII, starts with `__`, or is `abs`, `bool`, `round`, `len`, `min`, `max`, `range`, `list`, `int` or `float`. `xpile program comply` refuses the same.

`xpile audit` does not measure this spelling. Comments are not kept. Under `-> float`, `return 3` is
written `3.0`. An integer result outside 64 bits stops the written program; CPython goes on.

`crates/xpile/tests/ruchy5_written.txt` lists the samples written, and a test holds it exact.
`ruchy` 5.21.0 accepts each (`ruchy check`). `crates/xpile/tests/ruchy5_parity/` runs programs on edge values and
random ones under CPython, as xpile's Rust, and as Ruchy 5 both interpreted and compiled. The one known
difference is listed in [Python to Ruchy 5, form by form](ruchy5.md#known-differences).
`pairs.txt` there holds Python programs beside Ruchy written by hand: `ruchy ir` prints one typed form for both.
CI runs both on every pull request, in `workspace-test`.

## Error handling

When a backend cannot lower a particular construct it fails — non-zero,
with no artifact — and the message names the backend that refused and
the construct it refused (`Stmt::Cmd`, `Expr::AwaitYield`, etc.).
**That is the whole of what holds for every backend.**

Naming the governing contract and suggesting a better `--target` are
worth doing and are what the best messages do, but they are **house
style, not an invariant** — see the [measured table](#status) above:
4 of 41 probed refusals name a contract ID, 7 name a `--target`, and
`ptx`, `wgsl`, `spirv`, `bashrs` and `forjar` do neither in any of
theirs.

Nor does the contract require them. `C-XPILE-BACKEND-TRAIT`'s
`compile_contract_citation` equation quantifies over
`ir_constructs(Artifact.primary)` — the **emitted** artifact — so it
constrains the success path only; `refus`, `suggest` and `error path`
occur zero times in its 776 lines.

Through v0.1.617 this section published the contract and target halves
as a numbered `must` and attributed them to that same equation "in
action". PMAT-1437 corrected the page header and the guarantee
paragraph and left this section standing 100 lines below the table that
refutes it — the same claim, in a different grammatical mood, in the
same file. PMAT-1438 is the rest of that class.
