#!/bin/sh
# readme-shape-falsifier — prove `pv-readme --check` can FAIL (xpile#2196, master xpile#2193).
#
# A check never shown capable of failing is not evidence. Case 0 grades the README
# (must pass); cases 1, 3, 4 and 5 plant one defect each in a copy and require exit 1
# naming that defect; case 2 plants the same unrun command as case 1 in a `text`
# fence, which must pass: a claim is decided by its fence's label.
#
# Run from the repository root:  sh tests/readme-shape-falsifier.sh [README]
#   README defaults to README.md. The argument exists so a conforming copy can be
#   graded before the README itself lands (xpile#2195); CI runs it with no argument.
# Exit: 0 every case behaved; 1 a case did not; 2 it could not measure.
set -u

readme=${1:-README.md}
command -v pv-readme >/dev/null 2>&1 || {
    echo "NO-GO readme-shape-falsifier: pv-readme is not installed" >&2
    exit 2
}
[ -f "$readme" ] && [ -f contracts/readme-root.yaml ] || {
    echo "NO-GO readme-shape-falsifier: run from the repository root, README present" >&2
    exit 2
}

work="${TMPDIR:-/tmp}/readme-shape-falsifier.$$"
rm -rf "$work"
mkdir -p "$work" || exit 2
trap 'rm -rf "$work"' EXIT
trap 'rm -rf "$work"; exit 2' INT TERM
failed=0
cases=0

# expect <want-rc> <needle-or-empty> <label> <file>
# A refusal must also name the planted defect: a bare exit 1 from a checker that
# refuses everything would otherwise pass every refusal case.
expect() {
    want=$1
    needle=$2
    label=$3
    file=$4
    cases=$((cases + 1))
    pv-readme --check --readme "$file" --contracts contracts >"$work/out" 2>&1
    got=$?
    if [ "$got" -ne "$want" ]; then
        echo "FAIL  $label: exit $got, want $want"
        head -n 5 "$work/out"
        failed=$((failed + 1))
        return
    fi
    if [ -n "$needle" ] && ! grep -qF -- "$needle" "$work/out"; then
        echo "FAIL  $label: exit $got but the output does not name '$needle'"
        head -n 5 "$work/out"
        failed=$((failed + 1))
        return
    fi
    echo "ok    $label (exit $got)"
}

# plant <src> <dst> <prefix> <replacement>: copy src to dst, replacing every line that
# starts with prefix by replacement; an empty replacement drops the line.
plant() {
    : >"$2"
    while IFS= read -r line || [ -n "$line" ]; do
        case $line in
            "$3"*)
                if [ -n "$4" ]; then printf '%s\n' "$4" >>"$2"; fi
                ;;
            *) printf '%s\n' "$line" >>"$2" ;;
        esac
    done <"$1"
}

# changed <a> <b>: refuse to measure a plant that changed nothing.
changed() {
    cmp -s "$1" "$2" && {
        echo "NO-GO readme-shape-falsifier: the plant for $2 changed nothing" >&2
        exit 2
    }
    return 0
}

# 0. The committed README passes. Without this, the refusals prove nothing.
expect 0 "" "the README conforms to readme-root" "$readme"
[ "$failed" -eq 0 ] || {
    echo "NO-GO readme-shape-falsifier: the README does not conform; the refusals prove nothing" >&2
    exit 2
}

# 1. A bash fence whose command no merge-path workflow runs.
cp "$readme" "$work/unrun.md"
printf '\n```bash\nxpile-readme-falsifier-never-run --planted\n```\n' >>"$work/unrun.md"
expect 1 "readme:verifiedCommand unresolved: xpile-readme-falsifier-never-run --planted" \
    "an unrun bash claim is refused by name" "$work/unrun.md"

# 2. The same command in a text fence is illustration, not a claim.
cp "$readme" "$work/text.md"
printf '\n```text\nxpile-readme-falsifier-never-run --planted\n```\n' >>"$work/text.md"
expect 0 "" "the same command in a text fence passes" "$work/text.md"

# 3. Frontmatter without `kind:`.
plant "$readme" "$work/planted-3.md" "kind:" ""
changed "$readme" "$work/planted-3.md"
expect 1 "readme:kind" "a README without kind: is refused" "$work/planted-3.md"

# 4. An entrypoint that does not exist.
plant "$readme" "$work/noentry.md" "entrypoints:" "entrypoints: [crates/xpile/src/readme-falsifier-absent.rs]"
changed "$readme" "$work/noentry.md"
expect 1 "readme-falsifier-absent" "an entrypoint that does not exist is refused" "$work/noentry.md"

# 5. A schema_version that is not MAJOR.MINOR.
plant "$readme" "$work/badschema.md" "schema_version:" "schema_version: \"one\""
changed "$readme" "$work/badschema.md"
expect 1 "schemaVersion" "a malformed schema_version is refused" "$work/badschema.md"

echo "readme-shape-falsifier: $cases case(s) run, $failed failed"
[ "$cases" -eq 6 ] || {
    echo "NO-GO readme-shape-falsifier: ran $cases case(s), want 6" >&2
    exit 2
}
[ "$failed" -eq 0 ]
