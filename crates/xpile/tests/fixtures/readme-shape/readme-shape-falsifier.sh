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

if [ "$FAILED" -ne 0 ]; then
  echo "readme-shape-falsifier: RED"
  exit 1
fi
echo "readme-shape-falsifier: GREEN"
