#!/bin/sh
# readme-shape-falsifier.sh: the two readme-root falsification cases from contracts/readme-root.yaml (xpile#2196).
#
# Usage: readme-shape-falsifier.sh PV_README CONTRACTS_DIR README
#
# Case 0 (baseline): the README as given must pass `pv-readme --check`. A red baseline
#   means the falsifier has nothing to falsify and the run fails.
# Case 1 (unrun claim refused): appending a bash fence whose command no merge-path workflow runs
#   must make the check exit non-zero, naming `readme:verifiedCommand unresolved`. The same command
#   in a `text` fence must pass.
# Case 2 (missing frontmatter refused): removing the `kind:` frontmatter line must make the check
#   exit non-zero.
# Case 3 (bad kind refused): a `kind:` outside the readme:kind enum must be refused naming it.
# Case 4 (unresolved entrypoint refused): an entrypoints path that does not exist must be refused naming it.
# Case 5 (malformed schema_version refused): a schema_version that is not MAJOR.MINOR must be refused.
# Case 6 (no frontmatter refused): a README with no frontmatter block must be refused for its missing kind.
#
# Works on scratch copies only; the README argument is never written to.
# Exit 0 only when every case gives its predicted result.

set -eu

if [ "$#" -ne 3 ]; then
  echo "usage: readme-shape-falsifier.sh PV_README CONTRACTS_DIR README" >&2
  exit 2
fi

PV=$1
CONTRACTS=$2
SRC=$3
WORK=$(mktemp -d)
trap 'rm -rf "${WORK:?}"' EXIT
FAILED=0
UNRUN='falsifier-unrun-command --no-such-flag'
TICK=$(printf '\140\140\140')

# check FILE: runs pv-readme --check, leaves its output in $WORK/out, sets RC.
check() {
  if "$PV" --check --readme "$1" --contracts "$CONTRACTS" > "$WORK/out" 2>&1; then
    RC=0
  else
    RC=$?
  fi
}

# expect NAME WANT_RC FILE: compares the exit status of a check with the predicted one.
expect() {
  check "$3"
  if [ "$RC" -eq "$2" ]; then
    echo "ok   $1 (exit $RC)"
  else
    echo "FAIL $1: want exit $2, got $RC"
    cat "$WORK/out"
    FAILED=1
  fi
}

# Case 0: baseline.
expect baseline 0 "$SRC"

# Case 1: an unrun claim is refused by name, and passes once relabelled `text`.
sed '' "$SRC" > "$WORK/unrun.md"
printf '\n%s\n%s\n%s\n' "${TICK}bash" "$UNRUN" "$TICK" >> "$WORK/unrun.md"
expect unrun-claim-refused 1 "$WORK/unrun.md"
if ! grep -q 'readme:verifiedCommand unresolved' "$WORK/out"; then
  echo "FAIL unrun-claim-refused: refusal does not name readme:verifiedCommand unresolved"
  FAILED=1
fi

sed '' "$SRC" > "$WORK/text.md"
printf '\n%s\n%s\n%s\n' "${TICK}text" "$UNRUN" "$TICK" >> "$WORK/text.md"
expect text-fence-passes 0 "$WORK/text.md"

# Case 2: a README without its `kind:` frontmatter line is refused.
grep -v '^kind:' "$SRC" > "$WORK/nokind.md" || true
expect no-kind-refused 1 "$WORK/nokind.md"

# Case 3: a `kind:` outside the readme-root enum is refused by name.
sed 's/^kind: .*$/kind: application/' "$SRC" > "$WORK/badkind.md"
expect bad-kind-refused 1 "$WORK/badkind.md"
if ! grep -Fq 'readme/kind: "application" is not one of' "$WORK/out"; then
  echo "FAIL bad-kind-refused: refusal does not name the kind enum"
  FAILED=1
fi

# Case 4: an entrypoint path that does not resolve is refused by name.
sed 's#^entrypoints: \[.*\]$#entrypoints: [falsifier/no-such-entry.rs]#' "$SRC" > "$WORK/badentry.md"
expect unresolved-entrypoint-refused 1 "$WORK/badentry.md"
if ! grep -Fq 'readme:entrypoint unresolved: falsifier/no-such-entry.rs' "$WORK/out"; then
  echo "FAIL unresolved-entrypoint-refused: refusal does not name the entrypoint path"
  FAILED=1
fi

# Case 5: a malformed schema_version is refused by its pattern.
sed 's/^schema_version: .*$/schema_version: "one"/' "$SRC" > "$WORK/badschema.md"
expect malformed-schema-version-refused 1 "$WORK/badschema.md"
if ! grep -Fq 'schemaVersion: "one" does not match' "$WORK/out"; then
  echo "FAIL malformed-schema-version-refused: refusal does not name the schema_version pattern"
  FAILED=1
fi

# Case 6: a README with no frontmatter at all is refused for its missing kind, schemaVersion and entrypoint.
# Each of the three has-0-values lines is required, so a README that only lacks its `kind:` line fails here.
sed '1,/^---$/d' "$SRC" > "$WORK/nofront.md"
expect no-frontmatter-refused 1 "$WORK/nofront.md"
if ! grep -Fq 'has 0 value(s) of ont:readme/kind' "$WORK/out"; then
  echo "FAIL no-frontmatter-refused: refusal does not name the missing kind"
  FAILED=1
fi
if ! grep -Fq 'has 0 value(s) of ont:readme/schemaVersion' "$WORK/out"; then
  echo "FAIL no-frontmatter-refused: refusal does not name the missing schemaVersion"
  FAILED=1
fi
if ! grep -Fq 'has 0 value(s) of ont:readme/entrypoint' "$WORK/out"; then
  echo "FAIL no-frontmatter-refused: refusal does not name the missing entrypoint"
  FAILED=1
fi

if [ "$FAILED" -ne 0 ]; then
  echo "readme-shape-falsifier: RED"
  exit 1
fi
echo "readme-shape-falsifier: GREEN"
