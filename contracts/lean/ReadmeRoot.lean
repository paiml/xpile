/-
  ReadmeRoot.lean — Lean 4 refinement proof for `C-README-ROOT`.

  Proof-lane counterpart to `contracts/readme-root.yaml` (xpile#2194, master
  xpile#2193; Diamond equation added under xpile#2200 after a two-lane quorum,
  opus + haiku, verdict A). The YAML grades README.md as a `readme:Readme`
  node; its one runtime rule is `claim_resolves`: every command of every
  claim fence must, once normalised, equal a `run:` line of a merge-path
  workflow step, and one that does not is refused BY NAME.

  This file models that rule over `List String` with an arbitrary
  normaliser `norm` (the shape's whitespace/case rules are an input, not a
  constant, so the theorem holds for any normaliser the checker uses) and
  proves BOTH directions, plus the by-name refusal:

    * soundness   — the refusal list is empty iff every claim resolves;
    * refusal     — a claim is in the refusal list iff it is a claim and its
                    normal form is in no run line (so an unrun claim is
                    reported, and a run claim is never reported).

  Core-only, import-free, no `sorry`, no `axiom`, no `native_decide`.

  Tier: Diamond shape, depth-1 (one equation), the same floor every contract
  in the substrate carries (`diamond_coverage.rs`).
-/

namespace XpileContracts.CReadmeRoot

/-- The claims whose normal form is in no merge-path `run:` line: exactly what
    `pv-readme --check` refuses by name (`readme:verifiedCommand unresolved`). -/
def unresolved (norm : String → String) (runLines claims : List String) : List String :=
  claims.filter (fun c => !(runLines.contains (norm c)))

/-- `claim_resolves_diamond` — the tier-defining equation of C-README-ROOT.
    (a) the refusal list is empty iff every claim resolves;
    (b) a command is refused iff it is a claim whose normal form no run line has. -/
theorem claim_resolves_diamond (norm : String → String) (runLines claims : List String) :
    (unresolved norm runLines claims = [] ↔ ∀ c ∈ claims, norm c ∈ runLines) ∧
    (∀ c, c ∈ unresolved norm runLines claims ↔ (c ∈ claims ∧ norm c ∉ runLines)) := by
  constructor
  · constructor
    · intro h c hc
      by_cases hm : norm c ∈ runLines
      · exact hm
      · exfalso
        have hmem : c ∈ unresolved norm runLines claims := by
          unfold unresolved
          rw [List.mem_filter]
          refine ⟨hc, ?_⟩
          simp [hm]
        rw [h] at hmem
        exact List.not_mem_nil c hmem
    · intro h
      cases hl : unresolved norm runLines claims with
      | nil => rfl
      | cons x xs =>
        exfalso
        have hx : x ∈ unresolved norm runLines claims := by
          rw [hl]; exact List.mem_cons_self x xs
        unfold unresolved at hx
        rw [List.mem_filter] at hx
        have := h x hx.1
        simp [this] at hx
  · intro c
    unfold unresolved
    rw [List.mem_filter]
    constructor
    · intro ⟨hc, hb⟩
      refine ⟨hc, ?_⟩
      intro hin
      simp [hin] at hb
    · intro ⟨hc, hn⟩
      refine ⟨hc, ?_⟩
      simp [hn]

end XpileContracts.CReadmeRoot
