#!/usr/bin/env bash
# Gate a pending release-please PR before it is merged.
#
# Why this exists: release-please opens its PR with `GITHUB_TOKEN`, and GitHub
# does not start the workflow runs for it until a human approves them - the run
# exists but has **zero jobs**. `gh pr checks` sees nothing to report, prints
# "no checks reported" and exits 1, and nothing else stopped the merge back
# then: `main` had no required checks, so the green Merge button did not look
# at CI either, and neither did `gh pr merge`. Nine releases (v0.4.15 through
# v0.4.23) were merged with zero CI jobs executed; v0.4.24 was the first that
# ran its gate (5 jobs, after approving run 45099669061).
#
# As of 2026-12-12 `main` *does* require those 5 checks, so the merge button
# is no longer a way through. This script is still required, for reasons a
# branch protection rule cannot cover:
#   1. is this really a release PR (only version metadata touched)?
#   2. did CI actually run - and if it is still held, what is the command?
#   3. is every check green? An empty list is NOT a pass: exit 3.
#   4. are all required contexts present? A missing one blocks the merge with
#      an opaque "base branch policy" error, which tempts people into editing
#      the protection settings instead of making CI run.
#
# Usage:
#   ./scripts/release-pr-check.sh            # inspect only, never approves
#   ./scripts/release-pr-check.sh --approve  # approve held runs, then wait
#   ./scripts/release-pr-check.sh --pr 243   # inspect a specific PR (debug)
#
# Exit codes:
#   0  ready to merge: pure release PR, CI ran and passed
#   1  CI failed
#   2  not a pure release PR: something other than version metadata changed
#   3  not verifiable by a script: runs still held, still running, or never ran
#
# Requires `gh` authenticated with write access for --approve.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# The only files a release PR may touch. Kept here as the single source of
# truth: docs/RELEASE_CHECKLIST.md points at this script instead of restating
# the list, so the two cannot drift apart.
ALLOWED_FILES=(
  .release-please-manifest.json
  CHANGELOG.md
  Cargo.toml
  Cargo.lock
  ROADMAP.md
)

POLL_SECONDS="${RELEASE_PR_POLL_SECONDS:-20}"
TIMEOUT_SECONDS="${RELEASE_PR_TIMEOUT_SECONDS:-1800}"

PR=""
DO_APPROVE=0
while [ $# -gt 0 ]; do
  case "$1" in
    --approve) DO_APPROVE=1 ;;
    --pr)
      shift
      PR="${1:-}"
      if [ -z "$PR" ]; then
        echo "--pr needs a PR number" >&2
        exit 64
      fi
      ;;
    -h | --help)
      # Print the header comment (everything before `set -euo pipefail`).
      sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d' | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "unknown option: $1" >&2
      exit 64
      ;;
  esac
  shift
done

if ! command -v gh >/dev/null 2>&1; then
  echo "gh is required: https://cli.github.com" >&2
  exit 1
fi

if [ -z "$PR" ]; then
  PR="$(gh pr list --state open --limit 50 \
    --json number,headRefName \
    --jq '[.[] | select(.headRefName | startswith("release-please--"))] | first | .number // empty')"
  if [ -z "$PR" ]; then
    echo "OK: 没有待合并的发版 PR（head 分支前缀 release-please--），无需检查。"
    exit 0
  fi
fi

# Tab-separated on purpose: the title contains spaces, and plain `read` would
# split on those and silently shift every later field by one.
IFS=$'\t' read -r title head_branch pr_state head_sha < <(
  gh pr view "$PR" --json title,headRefName,state,headRefOid \
    --jq '"\(.title)\t\(.headRefName)\t\(.state)\t\(.headRefOid)"'
)

echo "PR #$PR  $title"
echo "  branch: $head_branch   state: $pr_state"
echo "  head:   $head_sha"

# --- 1. is it really a release PR? -----------------------------------------
extra=""
while IFS= read -r path; do
  [ -z "$path" ] && continue
  found=0
  for allowed in "${ALLOWED_FILES[@]}"; do
    if [ "$path" = "$allowed" ]; then
      found=1
      break
    fi
  done
  if [ "$found" -eq 0 ]; then
    extra="$extra $path"
  fi
done <<<"$(gh pr diff "$PR" --name-only)"

if [ -n "$extra" ]; then
  echo "FAIL: 这不是纯版本 PR，除版本元数据外还改了:$extra" >&2
  echo "      发版 PR 只应动 ${ALLOWED_FILES[*]}" >&2
  exit 2
fi
echo "  files: 只改版本元数据 ✓"

# --- 1b. is the verification evidence fresh for the code being released? ---
# 发版 PR 只改版本元数据，源码哈希不该变；若 evidence.json 与当前源码不匹配，
# 说明有人改了源码却没重录证据，或证据文件本身被手改过。两种都不能发版。
if [ -f "$ROOT/scripts/evidence.sh" ]; then
  if ! "$ROOT/scripts/evidence.sh" check; then
    echo "FAIL: 验证证据过期。先跑 ./scripts/evidence.sh record 重录，再发版。" >&2
    exit 1
  fi
fi

# --- 2. did CI actually run? ------------------------------------------------
# Held runs live outside the check rollup, so look at the runs of *this commit*.
# `--branch` would be wrong here: every release-please PR shares the same head
# branch name (`release-please--branches--main--components--<pkg>`), so it also
# returns the held runs of every earlier release.
#
# Nor can we filter server-side by head SHA: for `pull_request` runs the
# `head_sha` parameter of `/actions/runs` (which `gh run list --commit` uses)
# compares against the PR's merge-commit head, so it answers "0 runs" even when
# the run's own `head_sha` equals the PR head. 2026-11-30 on #279: run
# 46356770692 had `head_sha == 4aa3445` yet `?head_sha=4aa3445` reported
# `total_count: 0`, and the gate told us "CI 从未跑过" while a held run was
# right there. So pull the newest page and match the SHA ourselves.
repo_slug="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
held_ids=""
held_lines=""
while IFS=$'\t' read -r run_id workflow status conclusion; do
  [ -z "$run_id" ] && continue
  if [ "$conclusion" = "action_required" ] || [ "$status" = "waiting" ]; then
    held_ids="$held_ids $run_id"
    held_lines="$held_lines
  - $workflow  (run $run_id)"
  fi
done <<<"$(gh api "repos/$repo_slug/actions/runs?per_page=100" \
  --jq ".workflow_runs[] | select(.head_sha == \"$head_sha\")
        | \"\(.id)\t\(.name)\t\(.status)\t\(.conclusion)\"" \
  2>/dev/null || true)"

if [ -n "$held_ids" ]; then
  count=$(echo "$held_ids" | wc -w | tr -d ' ')
  echo "  runs: $count 个被 GitHub 扣住（action_required），CI 从未执行：$held_lines"
  if [ "$DO_APPROVE" -eq 0 ]; then
    echo
    echo "需要人工批准（GitHub 对 bot 创建的 PR 默认要求批准）。任选其一：" >&2
    echo "  ./scripts/release-pr-check.sh --approve" >&2
    for id in $held_ids; do
      echo "  gh api -X POST repos/$repo_slug/actions/runs/$id/approve" >&2
    done
    echo
    echo "注意：这些 run 不会出现在 \`gh pr checks\` 里，那里只给一行 no checks reported（退出码 1）。" >&2
    exit 3
  fi
  for id in $held_ids; do
    echo "  approving run $id ..."
    if ! gh api -X POST "repos/$repo_slug/actions/runs/$id/approve" >/dev/null 2>&1; then
      echo "  ✗ 批准 run $id 失败：token 需要仓库 write 权限（Actions: write）。" >&2
      exit 3
    fi
  done
  echo "  已批准，等待完成（超时 ${TIMEOUT_SECONDS}s）..."
  for id in $held_ids; do
    gh run watch "$id" --interval "$POLL_SECONDS" --exit-status >/dev/null || true
  done
fi

# --- 3. tally the checks ----------------------------------------------------
wait_for_checks() {
  local deadline=$((SECONDS + TIMEOUT_SECONDS))
  while :; do
    local pending=0
    while IFS=$'\t' read -r _name state; do
      [ -z "$state" ] && continue
      case "$state" in
        PENDING | QUEUED | IN_PROGRESS) pending=$((pending + 1)) ;;
      esac
    done <<<"$(gh pr checks "$PR" --json name,state \
      --jq '.[] | "\(.name)\t\(.state)"' 2>/dev/null || true)"
    if [ "$pending" -eq 0 ] || [ "$SECONDS" -ge "$deadline" ]; then
      return 0
    fi
    sleep "$POLL_SECONDS"
  done
}

wait_for_checks

passed=0
failed=0
pending=0
failed_lines=""
while IFS=$'\t' read -r name state; do
  [ -z "$state" ] && continue
  case "$state" in
    SUCCESS | SKIPPED | NEUTRAL) passed=$((passed + 1)) ;;
    PENDING | QUEUED | IN_PROGRESS) pending=$((pending + 1)) ;;
    *)
      failed=$((failed + 1))
      failed_lines="$failed_lines
  ✗ $name  $state"
      ;;
  esac
done <<<"$(gh pr checks "$PR" --json name,state \
  --jq '.[] | "\(.name)\t\(.state)"' 2>/dev/null || true)"

if [ "$failed" -gt 0 ]; then
  echo "FAIL: $failed 个检查失败$failed_lines" >&2
  exit 1
fi

if [ "$pending" -gt 0 ]; then
  echo "WAIT: 还有 $pending 个检查在跑，等完再看。" >&2
  exit 3
fi

if [ "$passed" -eq 0 ]; then
  echo "FAIL: 这个 PR 一个检查都没有——CI 从未跑过，不能当成通过。" >&2
  echo "      先确认 build.yml 是否被触发；必要时重新 push 一次让 workflow 起来。" >&2
  exit 3
fi

echo "  checks: $passed 个全部通过 ✓"

# --- 4. are the branch-protection required contexts all present? ------------
# `main` requires 5 named contexts. If one of them never ran, every check that
# *did* run can be green while GitHub still refuses the merge with a "base
# branch policy" error - and the tempting fix for that error is to weaken the
# protection settings, which is exactly the failure mode the protection was
# added to stop. So fail here, loudly, with the missing names.
#
# The list is read from GitHub rather than hardcoded in this file: a hardcoded
# copy would drift the moment someone changes the settings, and this script
# would then either approve a PR GitHub rejects or demand a check nobody wants.
# No protection configured (HTTP 404) yields an empty string and skips the check.
required_contexts="$(gh api "repos/$repo_slug/branches/main/protection" \
  --jq '.required_status_checks.contexts[]?' 2>/dev/null || true)"
if [ -n "$required_contexts" ]; then
  present_names="$(gh pr checks "$PR" --json name --jq '.[].name' 2>/dev/null || true)"
  missing=""
  while IFS= read -r need; do
    [ -z "$need" ] && continue
    if ! printf '%s\n' "$present_names" | grep -Fxq "$need"; then
      missing="$missing $need"
    fi
  done <<<"$required_contexts"
  if [ -n "$missing" ]; then
    echo "FAIL: main 的必绿检查没齐，缺:$missing" >&2
    echo "      保护已开启，缺任一项 GitHub 都会拒绝合并，报 base branch policy。" >&2
    echo "      先让 build.yml 在这条 PR 上跑完；不要为了合进去去改分支保护设置。" >&2
    exit 3
  fi
  echo "  required: $(printf '%s\n' "$required_contexts" | wc -l | tr -d ' ') 个必绿检查都在 ✓"
fi

echo "OK: 可以合并（gh pr merge $PR --squash）。"
