#!/usr/bin/env bash
# One-shot gate battery for a worktree that just merged origin/main.
#
# Why this exists: PR #401 and #408 passed local `just check` and then went red in
# CI because the clean.toml ratchet was not re-measured. `just check` now includes
# check-clean.sh via the `clean` dependency, but this script still pins the whole
# gate list so it is run from memory instead of a remembered checklist.
#
# Usage: ./scripts/merge-gates.sh [--fast] [worktree-dir]
#        --fast skips the heavy gates (fmt/clippy/nextest/check-actions) and
#               runs only the cheap, high-signal checks. Borrowed from the
#               LayerFS rust workflow: do not shrink the build, shrink the
#               RUN scope — use --fast for a quick loop while resolving, then
#               run the full battery once before pushing.
#        (default worktree-dir: current dir)
# Exit: 0 all green, 1 at least one gate failed, 2 bad arguments.

set -uo pipefail

DIR="."
FAST=0
DIR_SET=0
for arg in "$@"; do
    case "$arg" in
        --fast) FAST=1 ;;
        *)
            if [ "$DIR_SET" -eq 1 ]; then
                echo "error: more than one worktree-dir given" >&2
                exit 2
            fi
            DIR="$arg"
            DIR_SET=1
            ;;
    esac
done
if [ ! -d "$DIR" ] || [ ! -f "$DIR/Cargo.toml" ]; then
    echo "error: '$DIR' is not a moonpub worktree (no Cargo.toml)" >&2
    exit 2
fi
cd "$DIR" || exit 2

pass=0
fail=0
warn=0

run() {
    label="$1"
    shift
    printf '%-30s' "$label"
    output="$("$@" 2>&1 </dev/null)"
    rc=$?
    if [ "$rc" -eq 0 ]; then
        printf 'PASS\n'
        pass=$((pass + 1))
    else
        printf 'FAIL (exit %s)\n' "$rc"
        fail=$((fail + 1))
        printf '%s\n' "$output" | tail -25 | sed 's/^/    /'
    fi
}

# A gate script missing means this is a stale worktree (e.g. the shared
# workspace snapshot predates check-clean.sh). Do NOT report that as a pass,
# and do NOT let it silently count as a CI-equivalent green.
run_script() {
    label="$1"
    script="$2"
    if [ ! -x "$script" ]; then
        printf '%-30s' "$label"
        printf 'SKIP (%s missing — merge origin/main first)\n' "$script"
        warn=$((warn + 1))
        return
    fi
    run "$label" "$script"
}

echo "merge-gates: $(pwd)  [$( [ "$FAST" -eq 1 ] && echo fast || echo full )]"
echo "--- unmerged files (must be empty) ---"
unmerged="$(git ls-files -u)"
if [ -n "$unmerged" ]; then
    printf '%s\n' "$unmerged"
    fail=$((fail + 1))
else
    echo "PASS"
    pass=$((pass + 1))
fi

echo "--- conflict markers (must be absent) ---"
markers="$(git grep -n -E '^(<<<<<<<|=======|>>>>>>>)' -- '*.rs' '*.toml' '*.md' 2>/dev/null || true)"
if [ -n "$markers" ]; then
    printf '%s\n' "$markers" | head -20
    fail=$((fail + 1))
else
    echo "PASS"
    pass=$((pass + 1))
fi

echo "--- gates ---"
if [ "$FAST" -eq 0 ]; then
    run "fmt"                 cargo fmt --all -- --check
    run "clippy"              cargo clippy --all-targets --all-features --tests --benches -- -D warnings
    run "nextest (all)"       cargo nextest run --all-features
else
    printf '%-30s' "fmt/clippy/nextest"
    printf 'SKIP (--fast; run full battery before pushing)\n'
    warn=$((warn + 1))
fi
run_script "check-invariants"    ./scripts/check-invariants.sh
run_script "check-gates"         ./scripts/check-gates.sh
run_script "check-clean (CI!)"   ./scripts/check-clean.sh
if [ "$FAST" -eq 0 ]; then
    run_script "check-actions"       ./scripts/check-actions.sh
else
    printf '%-30s' "check-actions"
    printf 'SKIP (--fast)\n'
    warn=$((warn + 1))
fi
run "git diff --check"    git diff --check

# lint-docs is informational when markdownlint-cli2 is not installed in this
# environment; never let a missing local tool block an otherwise green merge.
printf '%-30s' "lint-docs --changed"
if [ ! -x ./scripts/lint-docs.sh ]; then
    printf 'SKIP (script missing — merge origin/main first)\n'
    warn=$((warn + 1))
else
    lint_out="$(./scripts/lint-docs.sh --changed 2>&1 </dev/null)"
    lint_rc=$?
    if [ "$lint_rc" -eq 0 ]; then
        printf 'PASS\n'
        pass=$((pass + 1))
    elif printf '%s' "$lint_out" | grep -qi 'markdownlint-cli2.*not found\|markdownlint-cli2: No such file or directory\|command not found\|npx.*ERR'; then
        printf 'WARN (markdownlint unavailable)\n'
        warn=$((warn + 1))
    else
        printf 'FAIL (exit %s)\n' "$lint_rc"
        fail=$((fail + 1))
        printf '%s\n' "$lint_out" | tail -25 | sed 's/^/    /'
    fi
fi

echo "--- result: $pass passed, $fail failed, $warn warned ---"
if [ "$fail" -gt 0 ]; then
    echo "NOT READY TO PUSH. Fix the failures above; re-measure ratchets on the merge tree, never --bless."
    exit 1
fi
echo "All gating checks green. Remember to re-check remote head before pushing (concurrent sessions)."
exit 0
