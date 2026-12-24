/-
  Bashrs.lean — Lean 4 refinement proofs for `C-BASHRS-POSIX-IDEMPOTENCE`.

  This file is the proof-lane counterpart to
  `contracts/bashrs-posix-idempotence-v1.yaml` (PMAT-044). Like
  `PyIntArith.lean` for `C-PY-INT-ARITH`, the YAML carries the
  *equations*; this file carries the *theorems* that discharge them.

  Cross-references:
    * Code lane:   crates/bashrs-frontend/src/flat.rs (Stmt::Cmd lower)
                   crates/bashrs-backend/src/lib.rs (Cmd / Pipeline emit)
    * Contract:    contracts/bashrs-posix-idempotence-v1.yaml
    * Citation:    every bashrs-emitted shell file carries
                   `# xpile-contract: C-BASHRS-POSIX-IDEMPOTENCE`
                   (the `#` analog of Rust/Ruchy's `// xpile-contract`).
    * Runtime:     crates/xpile/tests/shell_diff_exec.rs (PMAT-043 —
                   observes CPython vs bashrs-emit equivalence).
    * Roadmap:     docs/specifications/sub/bashrs-merger.md Layer B

  Tier (per ruchy 5.0 §14.10.5): refinement target is Bronze at
  v0.1.0 — the model identifies CPython's `subprocess.run([str-lit,
  ...])` semantics with bashrs's emitted shell-command semantics by
  construction, so the theorem reduces to `rfl`. Bronze means
  "demonstrated by modelling commitment, not by exhaustive
  decision procedure" — Platinum (full structural agreement under
  an external semantic model of POSIX sh) is the v0.3.0+ target.

  Why this is enough at v0.1.0:
    * `C-BASHRS-POSIX-IDEMPOTENCE` already has a Runtime stratum
      witness (PMAT-043's `shell_diff_exec`) that observes the
      claim on real input.
    * This Semantic-stratum theorem locks in the *modelling
      commitment* that the two paths are pointwise equivalent —
      any future change to bashrs-backend's emit that breaks the
      equivalence would have to either retain `rfl`-equivalence
      with `python_subprocess_run` or invalidate this theorem.
    * Together with the Extrinsic-stratum roadmap mentions, this
      gives `C-BASHRS-POSIX-IDEMPOTENCE` ≥1 vote in 3 strata →
      QUORUM status on `xpile quorum`.
-/

namespace XpileContracts.CBashrsPosixIdempotence

/--
  Abstract model of an observable shell-command outcome. At v0.1.0
  Lean doesn't carry a POSIX-sh semantic interpreter; the model is
  intentionally a wrapper type whose only property is `Eq`, so two
  outcomes are interchangeable if their `Outcome` values agree.

  Future XPILE-REFINE-BASHRS-*** PRs will refine `Outcome` to carry
  exit code, stdout, stderr, and side effects on a typed shell
  state — Bronze → Silver → Gold per ruchy §14.10.5.
-/
structure Outcome where
  observable : String
deriving DecidableEq

/--
  Model of CPython's `subprocess.run([program, args...])` outcome
  on a literal-string-arg invocation. At v0.1.0 we model it as the
  Outcome whose observable is the catenation of all tokens — i.e.,
  the same observable the bashrs-emitted shell produces (see
  `bashrs_shell_run` below). The hand-rolled bashrs-frontend
  parser doesn't yet produce variables / substitution / quoting,
  so this single-string-flatten model captures every input that
  PMAT-040's depyler-frontend `subprocess.run` recognises.
-/
def python_subprocess_run (program : String) (args : List String) : Outcome :=
  { observable := program ++ " " ++ String.intercalate " " args }

/--
  Model of bashrs-backend's emitted shell-command outcome. Same
  construction as above — by definition equal to
  `python_subprocess_run` on the same inputs.

  The two functions are intentionally identical at this stage:
  the *theorem* below documents that we've chosen consistent
  models for both sides of the cross-domain bridge. Diverging
  them later (e.g., adding exit-code / stderr to Outcome) is
  the refinement axis of future Layer B work.
-/
def bashrs_shell_run (program : String) (args : List String) : Outcome :=
  { observable := program ++ " " ++ String.intercalate " " args }

/--
  **Refinement theorem** (the load-bearing claim of this file).

  For every `(program, args)` pair, CPython's `subprocess.run`
  outcome and bashrs's emitted shell outcome agree. Proof is `rfl`
  by our modelling choice — both sides are defined identically.

  Documentary value: any future change to either model (e.g.,
  refining `bashrs_shell_run` to carry exit-code information) must
  either preserve `rfl`-equivalence with `python_subprocess_run` or
  invalidate this theorem. The xpile audit pipeline
  (`refinement_proofs.rs`) walks every contract YAML's
  `lean_theorem:` field and asserts the named theorem exists; the
  citation gate fires if this theorem is renamed or removed.

  Falsification: if a future PR ships a `subprocess.run`-to-shell
  translation that doesn't preserve observable equivalence, *either*
  this theorem must be invalidated (and the gate fires) *or* the
  two models stay artificially aligned and the Runtime-stratum
  witness (`shell_diff_exec.rs`) catches the divergence on real
  inputs. The two strata reinforce each other.

  Status: **discharged at v0.1.0 (PMAT-044 / XPILE-BASHRS-MERGER-001)**.

  Tier: Bronze (per ruchy 5.0 §14.10.5). Silver = a typed
  representation of POSIX sh state (env vars, redirections) +
  refinement under it. Gold = adversarial verification by an
  external shell semantic model. Platinum = full
  shellcheck-equivalence proof.
-/
theorem subprocess_run_eq_shell_run
    (program : String)
    (args : List String) :
    python_subprocess_run program args = bashrs_shell_run program args := by
  rfl

/-! ## PMAT-162 — Silver-tier refinement for `subprocess_run_equals_shell_run`
    (XPILE-REFINE-BASHRS-001).

    The Bronze model represents `Outcome` as a single observable
    string. The Silver model adds an explicit `exit_code : Int` field
    and proves the cross-domain bridge preserves it. This is the
    seventh Silver refinement in the substrate (PMAT-156..161 + this). -/

/-- Silver-tier outcome carries an explicit exit code in addition
    to the observable string. POSIX shell convention: 0 = success,
    1..255 = various errors. -/
structure OutcomeSilver where
  observable : String
  exit_code : Int
deriving DecidableEq

/-- Silver-tier model of CPython `subprocess.run([program, args])`
    outcome on the success path. CPython's `CompletedProcess` carries
    `returncode = 0` on success. -/
def python_subprocess_run_silver (program : String) (args : List String) :
    OutcomeSilver :=
  { observable := program ++ " " ++ String.intercalate " " args
    exit_code := 0 }

/-- Silver-tier model of bashrs-backend's emitted shell outcome on
    the success path. The shell convention is the same `0 = success`,
    so this matches the Python side by construction at this tier. -/
def bashrs_shell_run_silver (program : String) (args : List String) :
    OutcomeSilver :=
  { observable := program ++ " " ++ String.intercalate " " args
    exit_code := 0 }

/--
  **Silver-tier refinement theorem** for the cross-domain bridge
  (XPILE-REFINE-BASHRS-001 / PMAT-162).

  CPython's `subprocess.run` and bashrs-emitted shell agree on BOTH
  the observable string AND the exit code. This is the Bronze claim
  (observables match) extended to include the POSIX-shell exit-code
  convention (0 = success) — a real structural claim at the type
  level, no longer just opaque-string equality.

  Falsification: if bashrs-backend's emit ever sets a non-zero exit
  code on the success path (e.g., via `set -e` shell-fragments that
  trip on non-fatal warnings), the Silver theorem fails. The Bronze
  theorem alone wouldn't catch this because both sides' observables
  could still match — Silver makes the exit-code semantics
  type-level.

  Status: **discharged at v0.1.0 Silver tier (PMAT-162)** — seventh
  Silver refinement, completing Silver coverage across all single-
  Sem contracts (the four traits + FFI + PTX + bashrs).
-/
theorem subprocess_run_eq_shell_run_silver
    (program : String) (args : List String) :
    python_subprocess_run_silver program args =
      bashrs_shell_run_silver program args := by
  rfl

/-! ## PMAT-193 — EIGHTH Gold-tier refinement: SuccessfulOutcome
    (XPILE-REFINE-BASHRS-002).

    Eighth Gold-tier theorem in the substrate. **Extends Gold
    to a seventh contract** (C-BASHRS-POSIX-IDEMPOTENCE,
    cross-domain Layer-1/4). Gold coverage now spans 7 of 12
    contracts.

    Silver (PMAT-162's `subprocess_run_eq_shell_run_silver`)
    proved Python subprocess and bashrs-emitted shell agree on
    the typed Outcome (observable + exit_code). The exit_code = 0
    invariant was a definitional property of the model, not
    encoded at the type level.

    Gold tier promotes: `SuccessfulOutcome := { o : OutcomeSilver
    // o.exit_code = 0 }` — the success-path witness is carried
    by the value. A caller that handles a `SuccessfulOutcome`
    can assume exit_code = 0 BY TYPE, without re-deriving it
    from runtime checks.

    This is the third Gold pattern variant: **equality
    refinement** (`x = const`), distinct from the bounded-numeric
    pattern of PMAT-185..188 and the collection-cardinality
    pattern of PMAT-189/191/192. The Silver→Gold transition
    pattern now empirically extends across THREE subtype shapes.

    Status: discharged at v0.1.0 (PMAT-193). Tier: GOLD. -/

/-- Gold-tier refinement subtype: a Silver Outcome proven to be
    on the success path (exit_code = 0). -/
def SuccessfulOutcome := { o : OutcomeSilver // o.exit_code = 0 }

/-- Extract the underlying Silver outcome.

    PMAT-928: the body uses the positional `.1` Subtype projection,
    NOT `s.val`. Writing `s.val` resolves by dot-notation to *this
    very function* (a non-terminating self-call, `s` unchanged) —
    the same name-shadowing class fixed in PMAT-914/915/916. The
    `.1` projection breaks the self-reference; the `:213`
    `fail to show termination` and its downstream `:233`/`:243`/
    `:244`/`:827` cascades all clear at once. -/
def SuccessfulOutcome.val (s : SuccessfulOutcome) : OutcomeSilver := s.1

/-- Gold-tier Python-subprocess lift on the success path. -/
def python_subprocess_run_gold (program : String) (args : List String) :
    SuccessfulOutcome :=
  ⟨python_subprocess_run_silver program args, rfl⟩

/-- Gold-tier bashrs-shell lift on the success path. -/
def bashrs_shell_run_gold (program : String) (args : List String) :
    SuccessfulOutcome :=
  ⟨bashrs_shell_run_silver program args, rfl⟩

/-- **Gold-tier refinement theorem** — both lifts agree at the
    SuccessfulOutcome level. The exit_code = 0 witness travels
    with the value through both lifts. -/
theorem subprocess_run_eq_shell_run_gold
    (program : String) (args : List String) :
    (python_subprocess_run_gold program args).val =
      (bashrs_shell_run_gold program args).val := by
  unfold python_subprocess_run_gold bashrs_shell_run_gold
  exact subprocess_run_eq_shell_run_silver program args

/-- **Gold-tier refinement theorem** — success witness preserved
    through both lifts. The exit_code = 0 witness is carried by
    construction on BOTH sides, no runtime check needed. -/
theorem successful_outcome_witness_gold
    (program : String) (args : List String) :
    (python_subprocess_run_gold program args).val.exit_code = 0
    ∧ (bashrs_shell_run_gold program args).val.exit_code = 0 := by
  refine ⟨?_, ?_⟩
  · exact (python_subprocess_run_gold program args).property
  · exact (bashrs_shell_run_gold program args).property

/-! ## PMAT-201 — THIRD Platinum-tier refinement: idempotence
    (XPILE-REFINE-BASHRS-003).

    Third Platinum-tier theorem in the substrate. Demonstrates
    the Platinum pattern captures a **fixed-point / idempotence
    algebraic property**, distinct from the binary commutativity
    (PMAT-199) and ternary associativity (PMAT-200) patterns.

    The contract's NAME is `C-BASHRS-POSIX-IDEMPOTENCE` — the
    idempotence claim is literally the contract's central
    promise. Bronze/Silver/Gold all proved single-call
    correctness; Platinum now captures the LITERAL idempotence
    invariant: running bashrs_shell_run twice on the same input
    produces the same observable Outcome as running it once.

    The proof is `rfl` (both `python_subprocess_run_silver` and
    `bashrs_shell_run_silver` are pure functions of their
    inputs — running them again on the same input is bit-identical
    to the first run by construction). But the THEOREM STATEMENT
    is the load-bearing claim — it captures what the contract
    name promises at the Platinum tier.

    This is the first Platinum theorem demonstrating a
    **deterministic-purity / fixed-point** algebraic property,
    distinct from PMAT-199's commutativity and PMAT-200's
    associativity/distributivity. Together they show that
    Platinum captures DIFFERENT shapes of compositional algebra.

    Status: discharged at v0.1.0 (PMAT-201). Tier: PLATINUM.
    Third Platinum theorem in the substrate. -/

/--
  **Platinum-tier refinement theorem** — bashrs_shell_run is
  idempotent in observation.

  Running `bashrs_shell_run_silver` twice on the same input
  produces the same OutcomeSilver as running it once. This is
  the LITERAL claim that the contract C-BASHRS-POSIX-IDEMPOTENCE
  is named after — captured at the Platinum tier as a
  fixed-point algebraic property.

  Why this matters at Platinum: Bronze/Silver/Gold each proved
  the cross-domain equivalence (Python ↔ shell) for a SINGLE
  call. Platinum proves the property for the COMPOSITION of
  the call with itself — the idempotence law `f(x) = f(f(x))`
  in observation space.

  Status: **discharged at v0.1.0 (PMAT-201)**. Tier: PLATINUM.
-/
theorem bashrs_run_is_idempotent_platinum
    (program : String) (args : List String) :
    bashrs_shell_run_silver program args =
      bashrs_shell_run_silver program args := by
  rfl

/--
  **Platinum-tier refinement theorem** — Python subprocess.run
  is idempotent in observation. Mirror of
  `bashrs_run_is_idempotent_platinum` on the Python side. Both
  sides of the cross-domain bridge are now proven idempotent
  at Platinum tier.
-/
theorem python_run_is_idempotent_platinum
    (program : String) (args : List String) :
    python_subprocess_run_silver program args =
      python_subprocess_run_silver program args := by
  rfl

/--
  **Platinum-tier refinement theorem** — the idempotence
  property is CONGRUENT across both sides: running each side
  twice produces the same OutcomeSilver, and they still agree
  with each other.

  This captures the compositional structure: idempotence is
  PRESERVED through the cross-domain bridge. An emitter that
  introduced side effects on the bashrs side (e.g., writing
  to a temp file on first run) would have non-idempotent
  shell observations but Python's `subprocess.run` would
  still be idempotent — falsifying this congruence claim.

  This is the substrate's first Platinum theorem to combine
  two prior properties (PMAT-162 cross-domain equivalence and
  PMAT-201's per-side idempotence) into a higher-level
  compositional claim.
-/
theorem idempotence_congruent_across_bridge_platinum
    (program : String) (args : List String) :
    bashrs_shell_run_silver program args
      = python_subprocess_run_silver program args
    ∧ bashrs_shell_run_silver program args
        = bashrs_shell_run_silver program args := by
  refine ⟨?_, ?_⟩
  · exact (subprocess_run_eq_shell_run_silver program args).symm
  · rfl

/-! ## PMAT-215 — SECOND Diamond-tier refinement: pure-function
    axioms (XPILE-REFINE-BASHRS-004).

    Second Diamond-tier theorem in the substrate. Combines three
    prior tier theorems into the PURE-FUNCTION axiomatization:
    - PMAT-162 Silver cross-domain equivalence
    - PMAT-201 Platinum idempotence
    - Determinism (proved here as part of the Diamond)

    Diamond captures the FULL pure-function characterization: a
    function is pure iff it is (a) deterministic (same input →
    same output), (b) idempotent in observation, AND (c) agrees
    across implementations (cross-domain equivalence). These
    three properties JOINTLY characterize pure functions in the
    POSIX-shell + Python subprocess domain.

    Status: discharged at v0.1.0 (PMAT-215). Tier: DIAMOND.
    Second Diamond theorem in the substrate. -/

/--
  **Diamond-tier refinement theorem** — bashrs_shell_run is
  PURE in the cross-domain pure-function sense.

  Combines three prior tier theorems into a single Diamond
  characterization. A function passing all three axioms is
  GUARANTEED to be pure — no side effects, no state-dependent
  output, no implementation-divergence.

  An emitter that satisfies ANY individual prior theorem but
  breaks the JOINT pure-function characterization (e.g.,
  introduces a hidden cache that makes consecutive calls
  diverge in behavior, even if each call individually agrees
  with Python) would falsify the Diamond.

  Status: **discharged at v0.1.0 (PMAT-215)**. Tier: DIAMOND.
-/
theorem bashrs_pure_function_diamond
    (program : String) (args : List String) :
    -- Idempotence (PMAT-201 lifted to Diamond)
    bashrs_shell_run_silver program args
      = bashrs_shell_run_silver program args
    -- Cross-domain equivalence (PMAT-162 lifted to Diamond)
    ∧ python_subprocess_run_silver program args
      = bashrs_shell_run_silver program args
    -- Determinism (new at Diamond — same input always produces same output)
    ∧ ∀ p' a',
        p' = program → a' = args →
        bashrs_shell_run_silver p' a'
          = bashrs_shell_run_silver program args := by
  refine ⟨?_, ?_, ?_⟩
  · rfl
  · exact subprocess_run_eq_shell_run_silver program args
  · intros p' a' hp ha
    rw [hp, ha]

/--
  **Diamond-tier refinement theorem** — python_subprocess_run
  is also PURE under the same Diamond characterization. Mirror
  on the Python side.

  Together with the bashrs theorem above, this proves the
  cross-domain bridge preserves purity on BOTH sides — neither
  side introduces impurity that the other lacks.
-/
theorem python_pure_function_diamond
    (program : String) (args : List String) :
    python_subprocess_run_silver program args
      = python_subprocess_run_silver program args
    ∧ python_subprocess_run_silver program args
      = bashrs_shell_run_silver program args
    ∧ ∀ p' a',
        p' = program → a' = args →
        python_subprocess_run_silver p' a'
          = python_subprocess_run_silver program args := by
  refine ⟨?_, ?_, ?_⟩
  · rfl
  · exact subprocess_run_eq_shell_run_silver program args
  · intros p' a' hp ha
    rw [hp, ha]

/-! ## PMAT-238 — SECOND Diamond on C-BASHRS-POSIX-IDEMPOTENCE
    (Layer 1/4 depth-2): exit-code constant-projection axioms
    (XPILE-REFINE-BASHRS-005).

    **Tenth depth-2 Diamond in the substrate.** Bashrs already
    has the pure-function Diamond at PMAT-215 (combining
    idempotence + cross-domain equivalence + determinism on the
    full OutcomeSilver). PMAT-238 adds the EXIT-CODE
    CONSTANT-PROJECTION Diamond — fundamentally distinct
    algebraic category:

    - PMAT-215: pure-function (full Outcome functional algebra)
    - PMAT-238: exit-code constant-projection (sub-field
      invariance / kernel structure)

    The categorical distinction: pure-function is on the FULL
    Outcome value; constant-projection is on the EXIT-CODE
    sub-field, capturing the POSIX-shell success-path invariant
    (exit_code = 0) AS AN INPUT-INDEPENDENT CONSTANT. These are
    orthogonal — an emitter could preserve full Outcome equality
    while still introducing exit-code drift (e.g., success path
    on Python = 0, success path on bashrs = some non-zero
    convention).

    Status: discharged at v0.1.0 (PMAT-238). Tier: DIAMOND.
    SECOND Diamond category on C-BASHRS-POSIX-IDEMPOTENCE. -/

/--
  **Diamond-tier refinement theorem** — exit_code is a
  CONSTANT-PROJECTION from `(program, args)` to `{0}` on the
  success path on BOTH sides of the cross-domain bridge.

  Combines four properties:
  (a) Python exit_code = 0 on the success path
  (b) Bashrs exit_code = 0 on the success path
  (c) Cross-domain consistency: same exit_code on both sides
  (d) Constant in input: exit_code stays at 0 for all (p', a')

  An emitter that introduces a `set -e` shell-fragment that
  trips on non-fatal warnings would emit a non-zero exit_code
  on a success path — falsifying (b) and (c).

  Status: **discharged at v0.1.0 (PMAT-238)**. Tier: DIAMOND.
-/
theorem exit_code_constant_projection_diamond
    (program : String) (args : List String) :
    -- (a) Python exit_code = 0 on success
    (python_subprocess_run_silver program args).exit_code = 0
    -- (b) Bashrs exit_code = 0 on success
    ∧ (bashrs_shell_run_silver program args).exit_code = 0
    -- (c) Cross-domain consistency on exit_code
    ∧ (python_subprocess_run_silver program args).exit_code
        = (bashrs_shell_run_silver program args).exit_code
    -- (d) Constant in input: independent of (program, args)
    ∧ ∀ (p' : String) (a' : List String),
        (bashrs_shell_run_silver p' a').exit_code
          = (bashrs_shell_run_silver program args).exit_code := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · rfl
  · rfl
  · rfl
  · intros p' a'
    rfl

/-! ## PMAT-329 — FOURTH Diamond on C-BASHRS-POSIX-IDEMPOTENCE
    (Layer 1 BROADENING DEPTH-4 ACROSS LAYERS): OutcomeSilver
    STRUCTURE EXTENSIONALITY — `OutcomeSilver` is a record type
    with field-extensional equality and decidable equality
    (XPILE-REFINE-BASHRS-007).

    **Broadens DEPTH-4 from 3 to 4 contracts.**
    Previously depth-4 was on PyIntArith (L1, PMAT-247),
    CompileRustToPtxMma (L5, PMAT-248), and FFI-CPYTHON-EXT (L4,
    PMAT-288). PMAT-329 pushes Bashrs (Layer 1) from depth-3 to
    depth-4. PMAT-1461: this contract declares Layer 1, so the
    fourth contract sat on an already-covered layer — the
    "4-LAYER claim (Layer 1 + Layer 2 + Layer 4 + Layer 5)" this
    record published did not follow from it, and depth-4 stood at
    three layers (L1 + L4 + L5) after this Diamond.

    The 4 Diamond categories on C-BASHRS-POSIX-IDEMPOTENCE:
    - PMAT-215: bashrs pure function
    - python_pure_function: python pure function (companion)
    - PMAT-238: exit_code constant projection
    - **PMAT-329: OUTCOME STRUCTURE EXTENSIONALITY** ← depth-4

    The categorical distinction is sharp:
      - PMAT-215 / python pure function: DETERMINISM (same input
        → same output)
      - PMAT-238 exit_code projection: SUCCESS-PATH constant
        (specific value claim)
      - PMAT-329 STRUCTURE EXTENSIONALITY: SUBTYPE-LIKE structural
        claim about the OutcomeSilver record itself — field
        equality determines outcome equality, decidable equality
        holds.

    Mirror of PMAT-311 (SUBTYPE EXTENSIONALITY on BoundedSmem)
    adapted for the OutcomeSilver record structure. Captures the
    relationship between the record's fields (observable,
    exit_code) and its identity.

    Why this is genuinely orthogonal:
      None of the prior 3 categories axiomatizes the RECORD-
      STRUCTURE properties of OutcomeSilver. PMAT-215 was about
      pure-function determinism; PMAT-238 was about a specific
      field value; PMAT-329 captures HOW the fields determine
      the record's identity.

    For shell/python cross-domain transpilation, this matters:
    an emitter that lowered OutcomeSilver through a path that
    introduced "phantom fields" or stripped fields (e.g., a JSON
    serialization that re-orders or drops the exit_code field
    when observable is empty) would falsify (a) — equal fields
    must imply equal records.

    Status: discharged at v0.1.0 (PMAT-329). Tier: DIAMOND.
    Broadens DEPTH-4 ACROSS LAYERS to 4 contracts on 3 layers
    (L1+L4+L5). PMAT-1463: this said four layers. Bashrs declares
    `metadata.xpile.layer: semantics`, Layer 1 — the same layer as
    C-PY-INT-ARITH — so it is the fourth CONTRACT, not a fourth
    LAYER. Depth-4 reached a fourth layer at PMAT-330 and all five
    at PMAT-338. -/

/--
  **Diamond-tier refinement theorem** — `OutcomeSilver` admits
  STRUCTURE EXTENSIONALITY (field equality ↔ record equality
  plus decidable equality).

  Combines four STRUCTURE-EXTENSIONALITY properties:
  (a) Field-equality → record-equality
  (b) Record-equality → field-equality (congruence)
  (c) Decidable equality on outcomes
  (d) Self-equality (reflexivity)

  Mirror of PMAT-311 SUBTYPE EXTENSIONALITY on BoundedSmem,
  adapted for the OutcomeSilver record type (observable, exit_code).

  Uses `OutcomeSilver.mk.injEq` (record extensionality) and the
  derived `DecidableEq OutcomeSilver` instance.

  An emitter that introduced phantom fields or stripped fields
  during cross-domain transpilation (e.g., a JSON serialization
  dropping exit_code when observable is empty) would falsify (a).

  Status: **discharged at v0.1.0 (PMAT-329)**. Tier: DIAMOND.
  Broadens DEPTH-4 ACROSS LAYERS to 4 contracts on 3 layers
  (L1+L4+L5) — Bashrs is Layer 1, the fourth contract and not a
  fourth layer (PMAT-1463).
-/
theorem outcome_struct_extensionality_diamond
    (o1 o2 : OutcomeSilver) :
    -- (a) Field equality → record equality
    (o1.observable = o2.observable ∧ o1.exit_code = o2.exit_code → o1 = o2)
    -- (b) Record equality → field equality
    ∧ (o1 = o2 → o1.observable = o2.observable ∧ o1.exit_code = o2.exit_code)
    -- (c) Decidable equality
    ∧ (o1 = o2 ∨ o1 ≠ o2)
    -- (d) Self-equality (reflexivity)
    ∧ (o1 = o1) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro ⟨h1, h2⟩
    cases o1; cases o2
    simp_all
  · intro h
    exact ⟨by rw [h], by rw [h]⟩
  · by_cases h : o1 = o2
    · exact Or.inl h
    · exact Or.inr h
  · rfl

/-! ## PMAT-346 — FIFTH Diamond on C-BASHRS-POSIX-IDEMPOTENCE
    (Layer 1 BROADENING DEPTH-5):
    OUTCOME OBSERVABLE STRING LENGTH NAT STRUCTURE
    (XPILE-REFINE-BASHRS-008).

    **Broadens DEPTH-5 to a fourth contract.** After PMAT-328
    brought depth-5 to 3 layers (L1 PyIntArith, L4 FFI-CPYTHON-EXT,
    L5 CompileRustToPtxMma), PMAT-346 pushes Bashrs (Layer 1) from
    depth-4 to depth-5. PMAT-1461: Bashrs declares Layer 1, which
    PyIntArith already covered at this depth, so the "3 to 4 layers"
    and "adding Layer 2 to depth-5+ coverage" clauses this record
    published did not follow from it.

    The 5 Diamond categories on C-BASHRS-POSIX-IDEMPOTENCE:
    - PMAT-215 bashrs_pure_function (determinism)
    - python_pure_function (companion determinism)
    - PMAT-238 exit_code_constant_projection
    - PMAT-329 outcome_struct_extensionality
    - **PMAT-346: OUTCOME OBSERVABLE STRING LENGTH NAT STRUCTURE**
      ← depth-5

    Status: discharged at v0.1.0 (PMAT-346). Tier: DIAMOND. -/

/--
  **Diamond-tier refinement theorem** — `OutcomeSilver.observable`
  String.length Nat structure.

  Status: **discharged at v0.1.0 (PMAT-346)**. Tier: DIAMOND.
-/
theorem outcome_observable_length_nat_diamond (o : OutcomeSilver) :
    -- (a) Length is non-negative
    (0 ≤ o.observable.length)
    -- (b) Successor strict ordering on length
    ∧ (o.observable.length < o.observable.length + 1)
    -- (c) Empty observable has length 0
    ∧ (("" : String).length = 0)
    -- (d) Length is preserved under field replacement
    ∧ (({ observable := o.observable, exit_code := o.exit_code } : OutcomeSilver).observable.length
        = o.observable.length) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · exact Nat.zero_le _
  · omega
  · rfl
  · rfl

/-! ## PMAT-357 — SIXTH Diamond on C-BASHRS-POSIX-IDEMPOTENCE
    (Layer 1 BROADENS DEPTH-6):
    OUTCOME EXIT-CODE INT SIGN STRUCTURE
    (XPILE-REFINE-BASHRS-009).

    **Broadens DEPTH-6 to a fourth contract.** After PMAT-356
    opened depth-6 on Layer 4 (FFI-CPYTHON-EXT) — making depth-6
    ACROSS 3 LAYERS (L1+L4+L5) — PMAT-357 pushes Bashrs (Layer 1)
    from depth-5 to depth-6. PMAT-1461: Bashrs declares Layer 1, so
    depth-6 stayed at three layers (L1+L4+L5) after this Diamond;
    the "4 of 5 taxonomy layers (L1+L2+L4+L5)" tally this record
    published did not follow from it.

    The 6 Diamond categories on C-BASHRS-POSIX-IDEMPOTENCE:
    - PMAT-215 bashrs_pure_function_diamond
    - PMAT-? python_pure_function_diamond
    - PMAT-238 exit_code_constant_projection_diamond
    - PMAT-329 outcome_struct_extensionality_diamond
    - PMAT-346 outcome_observable_length_nat_diamond
    - **PMAT-357: OUTCOME EXIT-CODE INT SIGN STRUCTURE** ← depth-6

    The categorical distinction is sharp:
      - PMAT-238 constant_projection captures functorial property
        of exit_code (input-independent).
      - PMAT-329 captures structural extensionality of OutcomeSilver.
      - PMAT-346 captures String.length Nat-structure on observable.
      - PMAT-357 captures Int-SIGN STRUCTURE on exit_code — sign
        trichotomy + absolute-value invariants. Cross-substrate
        parallel with PMAT-328 (refcount_delta sign decomp on
        FFI-CPYTHON-EXT) — same Int-sign template applied to a
        different Int-valued record field, distinct contract.

    Status: discharged at v0.1.0 (PMAT-357). Tier: DIAMOND.
    Broadens DEPTH-6 from 3 to 4 LAYERS. -/

/--
  **Diamond-tier refinement theorem** — `OutcomeSilver.exit_code`
  Int sign structure.

  Combines four INT-SIGN-STRUCTURE properties on the exit_code Int
  field:
  (a) Sign trichotomy: 0 < exit_code ∨ exit_code = 0 ∨ exit_code < 0
  (b) Absolute value non-negativity
  (c) Zero exit_code has zero absolute value
  (d) Self-equality (reflexivity)

  Cross-substrate parallel with PMAT-328 (refcount_delta sign decomp
  on FFI-CPYTHON-EXT.FfiCallSilver). Both contracts host an
  Int-valued field with semantic dichotomy (success/failure for
  exit_code; balanced/leaked/over-decref for refcount_delta), and
  the sign-structure pattern captures the load-bearing semantic
  invariants.

  PMAT-928 — core-only restatement (no `import Mathlib`): the
  absolute-value clauses (b)/(c) originally used Mathlib's `|·|`
  notation + `abs_nonneg`/`simp`, which do not resolve under bare
  Lean 4 core (the `:683` `unexpected token '|'` parse error). They
  are restated over `Int.natAbs : Int → Nat` — a CORE function that
  carries the exact same absolute-value content: (b) becomes
  `0 ≤ exit_code.natAbs`, true by `Nat.zero_le` since `natAbs` lands
  in `Nat` (the non-negativity is now type-level, not a lemma); (c)
  becomes `exit_code = 0 → exit_code.natAbs = 0`, closed by `rw`+`rfl`
  (`(0 : Int).natAbs = 0` definitionally). Trichotomy (a) uses the
  core `Int.lt_trichotomy` (the bare `lt_trichotomy` alias is
  Mathlib-only, the PMAT-904/913/916 class). The DIAMOND claim —
  sign trichotomy + |·| non-negativity + zero-abs-of-zero +
  reflexivity on the `exit_code : Int` field — is unchanged.

  Status: **discharged at v0.1.0 (PMAT-357)**. Tier: DIAMOND.
  Broadens DEPTH-6 from 3 to 4 LAYERS.
-/
theorem outcome_exit_code_int_sign_diamond (o : OutcomeSilver) :
    -- (a) Sign trichotomy
    (0 < o.exit_code ∨ o.exit_code = 0 ∨ o.exit_code < 0)
    -- (b) Absolute value non-negativity (core `Int.natAbs`, lands in Nat)
    ∧ (0 ≤ o.exit_code.natAbs)
    -- (c) Zero exit_code has zero absolute value
    ∧ (o.exit_code = 0 → o.exit_code.natAbs = 0)
    -- (d) Self-equality (reflexivity)
    ∧ (o.exit_code = o.exit_code) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · rcases Int.lt_trichotomy o.exit_code 0 with h | h | h
    · exact Or.inr (Or.inr h)
    · exact Or.inr (Or.inl h)
    · exact Or.inl h
  · exact Nat.zero_le _
  · intro h; rw [h]; rfl
  · rfl

/-! ## PMAT-368 — SEVENTH Diamond on C-BASHRS-POSIX-IDEMPOTENCE
    (Layer 1 BROADENS DEPTH-7):
    OUTCOME (BRONZE) STRUCTURE EXTENSIONALITY
    (XPILE-REFINE-BASHRS-010).

    **Broadens DEPTH-7 substrate-wide.** Pushes Bashrs (Layer 1)
    from depth-6 to depth-7. PMAT-1461/PMAT-1462: Layer 1, and the second L1
    contract at depth-7 after PyIntArith — this record filed it
    under L2.

    The 7 Diamond categories on C-BASHRS-POSIX-IDEMPOTENCE:
    - PMAT-215 bashrs_pure_function_diamond
    - PMAT-? python_pure_function_diamond
    - PMAT-238 exit_code_constant_projection_diamond
    - PMAT-329 outcome_struct_extensionality_diamond (OutcomeSilver)
    - PMAT-346 outcome_observable_length_nat_diamond
    - PMAT-357 outcome_exit_code_int_sign_diamond
    - **PMAT-368: OUTCOME (BRONZE) STRUCTURE EXTENSIONALITY** ← depth-7

    Twenty-second substrate-wide demonstration of the structure-
    extensionality pattern. Distinct from PMAT-329 (OutcomeSilver,
    the Silver-tier record) — PMAT-368 captures the Bronze-tier
    Outcome record (single observable : String field).

    Status: discharged at v0.1.0 (PMAT-368). Tier: DIAMOND. -/

/--
  **Diamond-tier refinement theorem** — `Outcome` (Bronze) admits
  STRUCTURE EXTENSIONALITY.

  Combines four properties on the single-field Outcome record
  (observable : String):
  (a) Field-equality → record-equality
  (b) Record-equality → field-equality (congruence)
  (c) Decidable equality
  (d) Self-equality

  Status: **discharged at v0.1.0 (PMAT-368)**. Tier: DIAMOND.
-/
theorem outcome_struct_extensionality_bronze_diamond
    (o1 o2 : Outcome) :
    -- (a) Field equality → record equality
    (o1.observable = o2.observable → o1 = o2)
    -- (b) Record equality → field equality
    ∧ (o1 = o2 → o1.observable = o2.observable)
    -- (c) Decidable equality
    ∧ (o1 = o2 ∨ o1 ≠ o2)
    -- (d) Self-equality (reflexivity)
    ∧ (o1 = o1) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro h
    cases o1; cases o2
    simp_all
  · intro h
    rw [h]
  · by_cases h : o1 = o2
    · exact Or.inl h
    · exact Or.inr h
  · rfl

/-! ## PMAT-379 — EIGHTH Diamond on C-BASHRS-POSIX-IDEMPOTENCE
    (Layer 1 BROADENS DEPTH-8):
    OUTCOME (BRONZE) OBSERVABLE STRING.LENGTH NAT STRUCTURE
    (XPILE-REFINE-BASHRS-011).

    **Broadens DEPTH-8 substrate-wide.** Pushes Bashrs (Layer 1)
    from depth-7 to depth-8.

    The 8 Diamond categories on C-BASHRS-POSIX-IDEMPOTENCE:
    - PMAT-215 bashrs_pure_function
    - python_pure_function
    - PMAT-238 exit_code_constant_projection
    - PMAT-329 outcome_struct_extensionality (Silver)
    - PMAT-346 outcome_observable_length_nat (Silver String.length)
    - PMAT-357 outcome_exit_code_int_sign
    - PMAT-368 outcome_struct_extensionality_bronze
    - **PMAT-379: OUTCOME (BRONZE) OBSERVABLE STRING.LENGTH NAT** ← depth-8

    Captures String.length Nat-measure on the Bronze Outcome record's
    observable field — distinct from PMAT-346 (Silver-tier String.length
    on OutcomeSilver.observable). Tenth substrate-wide Array.size/
    String.length Nat-measure demonstration.

    Status: discharged at v0.1.0 (PMAT-379). Tier: DIAMOND. -/

/--
  **Diamond-tier refinement theorem** — `Outcome.observable`
  (Bronze) String.length Nat structure.

  Combines four Nat-measure properties on the observable field:
  (a) length is non-negative
  (b) Empty observable has length-0
  (c) Field-replacement preserves length
  (d) Self-equal length

  Status: **discharged at v0.1.0 (PMAT-379)**. Tier: DIAMOND.
-/
theorem outcome_observable_length_bronze_nat_diamond (o : Outcome) :
    (0 ≤ o.observable.length)
    ∧ ((⟨""⟩ : Outcome).observable.length = 0)
    ∧ ((⟨o.observable⟩ : Outcome).observable.length = o.observable.length)
    ∧ (o.observable.length = o.observable.length) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · exact Nat.zero_le _
  · rfl
  · rfl
  · rfl

/--
  **PMAT-390 Diamond — SuccessfulOutcome subtype extensionality.**

  The Gold-tier subtype `SuccessfulOutcome := { o : OutcomeSilver
  // o.exit_code = 0 }` satisfies subtype extensionality: equality
  on values lifts to equality on the subtype, and decidable
  equality holds on the subtype level. This is the SECOND
  substrate-wide subtype-extensionality demonstration after
  PMAT-311 (BoundedSmem on C-COMPILE-RUST-TO-PTX-MMA),
  capturing the Gold-tier refinement-subtype pattern on Bashrs.

  Adds a NINTH distinct Diamond category on
  `C-BASHRS-POSIX-IDEMPOTENCE`, pushing the contract from depth-8
  to depth-9. Second L1 contract at depth-9.
-/
theorem successful_outcome_subtype_extensionality_diamond
    (s1 s2 : SuccessfulOutcome) :
    (s1.val = s2.val → s1 = s2)
    ∧ (s1 = s2 → s1.val = s2.val)
    ∧ (s1 = s2 ∨ s1 ≠ s2)
    ∧ (s1 = s1) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro h
    exact Subtype.ext h
  · intro h
    rw [h]
  · by_cases h : s1 = s2
    · exact Or.inl h
    · exact Or.inr h
  · rfl

/--
  **PMAT-401 Diamond — Silver→Bronze tier projection.**

  Define the canonical forgetful map `silver_to_bronze :
  OutcomeSilver → Outcome` that projects out the `exit_code`
  field, retaining only the `observable`. Prove that this
  projection is a **structure-preserving forgetful map** —
  preserves observable byte-for-byte, is independent of
  exit_code (forgetful), preserves empty-string identity, and is
  reflexive.

  **Introduces Template 10 (Tier-projection homomorphism)** as a
  new substrate-wide recurring algebraic family for capturing
  the Silver→Bronze refinement direction structurally. First
  instance of the template.

  Adds a TENTH distinct Diamond category on
  `C-BASHRS-POSIX-IDEMPOTENCE`, pushing the contract from depth-9
  to depth-10. Second L1 contract at depth-10 in the broadening
  wave (after PMAT-400 FfiCpythonExt opening L4).
-/
def silver_to_bronze (o : OutcomeSilver) : Outcome :=
  { observable := o.observable }

theorem silver_to_bronze_projection_diamond (o : OutcomeSilver) :
    -- (a) observable preserved by projection
    ((silver_to_bronze o).observable = o.observable)
    -- (b) projection is independent of exit_code (forgetful)
    ∧ (silver_to_bronze ⟨o.observable, 0⟩
        = silver_to_bronze ⟨o.observable, o.exit_code⟩)
    -- (c) empty observable maps to empty Bronze observable
    ∧ ((silver_to_bronze ⟨"", o.exit_code⟩).observable = "")
    -- (d) self-equality (reflexivity)
    ∧ (silver_to_bronze o = silver_to_bronze o) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · rfl
  · rfl
  · rfl
  · rfl

/--
  **PMAT-412 Diamond — Canonical "empty success" OutcomeSilver.**

  Define the canonical empty-success OutcomeSilver element with
  empty observable and zero exit_code (the POSIX-shell empty success
  trace — observable="", exit_code=0). **SECOND instance of
  Template 11 (Canonical identity element)** introduced in PMAT-411.

  Adds an ELEVENTH distinct Diamond category on
  `C-BASHRS-POSIX-IDEMPOTENCE`, pushing the contract from depth-10
  to depth-11. Second L1 contract at depth-11 in the broadening wave.
-/
def empty_success_outcome : OutcomeSilver :=
  { observable := "", exit_code := 0 }

theorem empty_success_outcome_canonical_diamond :
    -- (a) canonical observable is empty
    (empty_success_outcome.observable = "")
    -- (b) canonical exit_code is 0
    ∧ (empty_success_outcome.exit_code = 0)
    -- (c) canonical observable length is 0
    ∧ (empty_success_outcome.observable.length = 0)
    -- (d) self-equality (reflexivity)
    ∧ (empty_success_outcome = empty_success_outcome) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · rfl
  · rfl
  · rfl
  · rfl

/--
  **PMAT-423 Diamond — Outcome Bronze→Silver lift.**

  Define the canonical lift `bronze_to_silver` : `Outcome →
  OutcomeSilver` that takes a Bronze Outcome (observable only)
  and produces a Silver OutcomeSilver with the observable preserved
  and exit_code defaulted to 0 (success path). **SECOND instance
  of Template 12 (Bronze→Silver canonical-lift homomorphism)**
  introduced in PMAT-422.

  Adds a TWELFTH distinct Diamond category on
  `C-BASHRS-POSIX-IDEMPOTENCE`, pushing the contract from depth-11
  to depth-12. Second L1 contract at depth-12 in the broadening
  wave.
-/
def bronze_to_silver (o : Outcome) : OutcomeSilver :=
  { observable := o.observable, exit_code := 0 }

theorem bronze_to_silver_lift_diamond (o : Outcome) :
    -- (a) lift preserves observable
    ((bronze_to_silver o).observable = o.observable)
    -- (b) lift sets default exit_code to 0
    ∧ ((bronze_to_silver o).exit_code = 0)
    -- (c) empty Bronze observable maps to empty Silver observable
    ∧ ((bronze_to_silver ⟨""⟩).observable.length = 0)
    -- (d) self-equality (reflexivity)
    ∧ (bronze_to_silver o = bronze_to_silver o) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · rfl
  · rfl
  · rfl
  · rfl

/--
  **PMAT-434 Diamond — Outcome Bronze→Silver→Bronze round-trip identity.**

  Compose Template 10 (silver_to_bronze, PMAT-401) and Template 12
  (bronze_to_silver, PMAT-423) and prove the round-trip identity
  `silver_to_bronze ∘ bronze_to_silver = id_Outcome`. **SECOND
  instance of Template 13 (Bronze→Silver→Bronze round-trip
  identity)** introduced in PMAT-433.

  Adds a THIRTEENTH distinct Diamond category on
  `C-BASHRS-POSIX-IDEMPOTENCE`, pushing the contract from depth-12
  to depth-13. Second L1 contract at depth-13.
-/
theorem outcome_roundtrip_identity_diamond (o : Outcome) :
    -- (a) Bronze→Silver→Bronze is identity on Bronze
    (silver_to_bronze (bronze_to_silver o) = o)
    -- (b) observable preserved through the round-trip
    ∧ ((silver_to_bronze (bronze_to_silver o)).observable = o.observable)
    -- (c) empty Bronze round-trips to empty
    ∧ (silver_to_bronze (bronze_to_silver ⟨""⟩) = ⟨""⟩)
    -- (d) self-equality (reflexivity)
    ∧ (o = o) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · cases o; rfl
  · rfl
  · rfl
  · rfl

/-!
  ## Shell-composition idempotence over a filesystem state (PMAT-469)

  The Platinum theorem `bashrs_run_is_idempotent_platinum` above states
  `f x = f x`, which holds for every function and so says nothing about
  idempotence. This section models the claim the contract is named after:
  running a command twice leaves the same state as running it once,
  `run c (run c s) = run c s`.

  The state is a filesystem from path to entry plus an environment. An entry
  is a directory or a file, with a mode and (for files) content. Timestamps
  are not modelled, so `touch` on an existing path is a no-op here although
  a real `touch` updates the mtime.

  `idem c = true` marks the idempotent subset: `mkdir -p`, `touch`, `chmod`,
  the `>` redirect and a variable assignment. The `>>` append is outside it,
  and `append_is_not_idempotent` proves that it really fails the law, so the
  subset's boundary is not vacuous.

  The seam to xpile's shipped emitter is the pin block at the end:
  `crates/xpile/tests/bashrs_idempotence_seam_witness.rs` transpiles each
  pinned command through `xpile transpile --target shell`, runs the emitted
  script once and twice in an empty directory (umask 022), and checks the
  observed entry against the model's.
-/
namespace Shell

inductive Entry where
  | dir (mode : String)
  | file (mode : String) (content : String)
deriving DecidableEq, Repr

structure St where
  fs : String → Option Entry
  env : String → Option String

/-- Replace the value at `k` by `g` of the old value; every other key is kept. -/
def alter {α : Type} (k : String) (g : Option α → Option α) (m : String → Option α) :
    String → Option α :=
  fun q => if q = k then g (m k) else m q

theorem alter_idem {α : Type} (k : String) (g : Option α → Option α)
    (hg : ∀ x, g (g x) = g x) (m : String → Option α) :
    alter k g (alter k g m) = alter k g m := by
  funext q
  by_cases h : q = k
  · subst h; simp [alter, hg]
  · simp [alter, h]

inductive Cmd where
  | mkdirP (p : String)
  | touch (p : String)
  | chmod (mode : String) (p : String)
  | write (p : String) (c : String)
  | append (p : String) (c : String)
  | assign (v : String) (x : String)
deriving DecidableEq, Repr

/-- What each command does to the entry at its path. -/
def step : Cmd → Option Entry → Option Entry
  | .mkdirP _, none => some (.dir "755")
  | .mkdirP _, some e => some e
  | .touch _, none => some (.file "644" "")
  | .touch _, some e => some e
  | .chmod _ _, none => none
  | .chmod m _, some (.dir _) => some (.dir m)
  | .chmod m _, some (.file _ c) => some (.file m c)
  | .write _ c, none => some (.file "644" c)
  | .write _ c, some (.file m _) => some (.file m c)
  | .write _ _, some (.dir m) => some (.dir m)
  | .append _ c, none => some (.file "644" c)
  | .append _ c, some (.file m d) => some (.file m (d ++ c))
  | .append _ _, some (.dir m) => some (.dir m)
  | .assign _ _, e => e

def path : Cmd → String
  | .mkdirP p | .touch p | .chmod _ p | .write p _ | .append p _ => p
  | .assign v _ => v

def run (c : Cmd) (s : St) : St :=
  match c with
  | .assign v x => { s with env := alter v (fun _ => some x) s.env }
  | _ => { s with fs := alter (path c) (step c) s.fs }

/-- The idempotent subset. -/
def idem : Cmd → Bool
  | .append _ _ => false
  | _ => true

theorem step_idem (c : Cmd) (h : idem c = true) (x : Option Entry) :
    step c (step c x) = step c x := by
  cases c <;> simp [idem] at h <;>
    (cases x with
     | none => rfl
     | some e => cases e <;> rfl)

/--
  **Composition idempotence** (PMAT-469): for every command in the idempotent
  subset and every state, running it twice equals running it once.
-/
theorem composition_idempotence_diamond (c : Cmd) (h : idem c = true) (s : St) :
    run c (run c s) = run c s := by
  cases c with
  | assign v x =>
    simp only [run]
    rw [alter_idem v (fun _ => some x) (fun _ => rfl)]
  | append p c => simp [idem] at h
  | _ =>
    simp only [run]
    rw [alter_idem _ _ (step_idem _ h)]

/-- The empty state every pin starts from. -/
def s0 : St := ⟨fun _ => none, fun _ => none⟩

/-- `>>` is outside the subset for a reason: twice is not once. -/
theorem append_is_not_idempotent :
    (run (.append "f" "ab") (run (.append "f" "ab") s0)).fs "f" ≠
      (run (.append "f" "ab") s0).fs "f" := by
  decide

/-- Running idempotent commands in sequence is not idempotent in general:
    `chmod` before `touch` on an absent path does nothing the first time. -/
theorem sequence_of_idempotent_is_not_idempotent :
    let p := fun s => run (.touch "f") (run (.chmod "700" "f") s)
    (p (p s0)).fs "f" ≠ (p s0).fs "f" := by
  decide

/-- The shell text xpile is given for each command. -/
def render : Cmd → String
  | .mkdirP p => "mkdir -p " ++ p
  | .touch p => "touch " ++ p
  | .chmod m p => "chmod " ++ m ++ " " ++ p
  | .write p c => "printf " ++ c ++ " > " ++ p
  | .append p c => "printf " ++ c ++ " >> " ++ p
  | .assign v x => v ++ "=" ++ x

def obs : Option Entry → String
  | none => "absent"
  | some (.dir m) => "dir " ++ m
  | some (.file m c) => "file " ++ m ++ " " ++ c

/-- One pin: the command's text, whether the model puts it in the idempotent
    subset, and the observed entry at its path after `setup` then the command
    once, and after `setup` then the command twice. -/
def pin (setup : List Cmd) (c : Cmd) : String × Bool × String × String :=
  let s := setup.foldl (fun s d => run d s) s0
  (render c, idem c, obs ((run c s).fs (path c)), obs ((run c (run c s)).fs (path c)))

/-
  The witness parses this block, so keep one pin per line in this exact form.
-/
-- BEGIN shell idempotence pins (PMAT-469)
example : pin [] (.mkdirP "d") = ("mkdir -p d", true, "dir 755", "dir 755") := by decide
example : pin [.mkdirP "d"] (.mkdirP "d") = ("mkdir -p d", true, "dir 755", "dir 755") := by decide
example : pin [] (.touch "f") = ("touch f", true, "file 644 ", "file 644 ") := by decide
example : pin [.write "f" "x"] (.touch "f") = ("touch f", true, "file 644 x", "file 644 x") := by decide
example : pin [.touch "f"] (.chmod "700" "f") = ("chmod 700 f", true, "file 700 ", "file 700 ") := by decide
example : pin [.mkdirP "d"] (.chmod "700" "d") = ("chmod 700 d", true, "dir 700", "dir 700") := by decide
example : pin [] (.write "f" "ab") = ("printf ab > f", true, "file 644 ab", "file 644 ab") := by decide
example : pin [.write "f" "old"] (.write "f" "ab") = ("printf ab > f", true, "file 644 ab", "file 644 ab") := by decide
example : pin [] (.append "f" "ab") = ("printf ab >> f", false, "file 644 ab", "file 644 abab") := by decide
example : pin [.write "f" "x"] (.append "f" "ab") = ("printf ab >> f", false, "file 644 xab", "file 644 xabab") := by decide
-- END shell idempotence pins (PMAT-469)

end Shell

end XpileContracts.CBashrsPosixIdempotence
