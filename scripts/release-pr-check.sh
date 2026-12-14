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
#   1. is this really a release PR (only version metadata touched)? And is the
#      verification evidence bound to the PR head's own tree, not to whichever
#      checkout I happen to be standing on?
#   2. did CI actually run - and if it is still held, what is the command?
#   3. is every check green? An empty list is NOT a pass: exit 3.
#   4. are all required contexts present? A missing one blocks the merge with
#      an opaque "base branch policy" error, which tempts people into editing
#      the protection settings instead of making CI run.
#   5. does this release publish anything honest? release-please re-opens a PR
#      whose bump carries no new work (2026-12-13, #349: 189 changelog bullets,
#      184 distinct commits, every one already an ancestor of v0.4.50). CI cannot
#      catch that - a metadata-only PR is green by definition - so it is caught here.
#
# Usage:
#   ./scripts/release-pr-check.sh            # inspect only, never approves
#   ./scripts/release-pr-check.sh --approve  # approve held runs, then wait
#   ./scripts/release-pr-check.sh --pr 243   # inspect a specific PR (debug)
#   ./scripts/release-pr-check.sh --selftest # prove the content judgements go red
#
# Exit codes:
#   0  ready to merge: pure release PR, CI ran and passed
#   1  CI failed
#   2  not a pure release PR: something other than version metadata changed
#   3  not verifiable by a script: runs still held, still running, never ran, the
#      history needed for the content check is not available locally, or the
#      CHANGELOG section the manifest announces is not in the PR head at all
#   4  the release itself is empty or dishonest: nothing new on main since the
#      previous tag, the PR was cut before the newest main, the new CHANGELOG
#      section re-lists commits the previous release already published, or it
#      lists the same piece of work twice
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

# Version from a tree's `.release-please-manifest.json`; empty when absent.
# Parsed with sed because this single-package repo writes exactly one entry,
# and pulling in `jq` here would make the gate depend on a second tool.
manifest_version() {
  git show "$1:.release-please-manifest.json" 2>/dev/null \
    | sed -n 's/.*: *"\([0-9][0-9.]*\)".*/\1/p' | head -1
}

# Would this release publish anything honest?
#
# Four git-only facts, deliberately not read off the PR's diff (GitHub's
# `.base.sha` is frozen at PR creation, so it is not the live base tip):
#   C2 nothing-new  no commit on main between the previous tag and the live base
#                   tip carries a changelog-visible type (see RELEASE_VISIBLE_TYPES).
#   C1 stale-head  the live base tip is not an ancestor of the PR head *and* the
#                  delta holds visible work, i.e. work merged after the PR was cut
#                  would be silently left out.
#   C3 re-listed   the section that is about to be published quotes a commit the
#                  previous release already contained - the changelog would be
#                  claiming old work as new, which is exactly #349's shape.
#   C4 duplicated  the same line appears twice inside the new section. release-please
#                  also writes a bullet for a merge commit, using the PR title, so a
#                  title equal to one of the branch commits' subjects prints the same
#                  sentence twice with two different shas (#343/#345/#351).
#
# C2 is checked first because it is the cheapest and the one that explains the
# 2026-12-13 incident. C3 is checked against the head's own CHANGELOG rather
# than the diff, because hidden section types (`docs`/`chore` are hidden in
# .release-please-config.json) legitimately produce an empty diff.
#
# Conventional-commit types that release-please actually lists in the changelog,
# i.e. the non-`hidden` entries of `.release-please-config.json` (alphabetised
# here so the selftest can diff the two). Anything else — `docs`, `chore`, `test`,
# `ci`, `style`, `build` — neither bumps the version nor moves the release PR head,
# so a release PR may legitimately lag behind main by such commits. Kept as one
# constant because the lag judgement below and the operator hint both need it.
RELEASE_VISIBLE_TYPES='feat|fix|perf|refactor|revert'
# `git revert` writes `Revert "feat: …"` rather than `revert: …`; matching it too
# errs towards a red gate instead of letting real work slip past the lag check.
RELEASE_VISIBLE_SUBJECT="^($RELEASE_VISIBLE_TYPES)(\([^)]*\))?!?:|^Revert \""

# Returns 0 ok / 3 unverifiable / 4 empty or dishonest release.
release_content_check() {
  local prev_ref="$1" head_sha="$2" base_sha="$3" new_version="$4"
  local rc=0 sha n=0 relisted="" new_work missed section dup dup_allowed=0

  # 幻影判据与落后判据共用同一份「会不会进 changelog」的语义。旧口径把所有
  # 非 `chore(…): release` 提交都算成新工作，于是「tag 后只多了 docs」会被当成
  # 有内容，而 release-please 根本不会为它 bump，发出来就是一个空版本。发版提交
  # 本身是 chore 型，不需要再单独排除。
  new_work="$(git log --no-merges --format='%s' "$prev_ref..$base_sha" 2>/dev/null \
    | grep -cE "$RELEASE_VISIBLE_SUBJECT" || true)"
  if [ "${new_work:-0}" -eq 0 ]; then
    echo "  content: $prev_ref 之后 main 上没有会进 changelog 的提交——这个版本没有新东西" >&2
    return 4
  fi

  if ! git merge-base --is-ancestor "$base_sha" "$head_sha" 2>/dev/null; then
    # Lag only matters when it drops user-facing work. release-please refuses to
    # recompute the PR for hidden commits (`No user facing commits found … -
    # skipping`), so judging any lag as fatal deadlocks the release: 2026-12-13,
    # #353 exited 4 because main had gained three `docs` commits, while the
    # `chore(evidence)` re-record required to clear its other gate only pushed
    # main further ahead. The release PR touches version metadata only (checked
    # above), so merging it into a newer main cannot overwrite anyone's files.
    if ! git cat-file -e "$head_sha^{commit}" 2>/dev/null; then
      echo "  content: PR head $head_sha 本地取不到，无法判断它落后了 main 多少（先 git fetch origin）" >&2
      return 3
    fi
    missed="$(git log --no-merges --format='%s' "$head_sha..$base_sha" 2>/dev/null \
      | grep -cE "$RELEASE_VISIBLE_SUBJECT" || true)"
    if [ "${missed:-0}" -gt 0 ]; then
      echo "  content: 发版 PR 落后于 main，且漏了 $missed 个 user-facing 提交（$base_sha 不是 $head_sha 的祖先）" >&2
      return 4
    fi
    echo "  content: PR head 落后 main，但差集全是不进 changelog 的 hidden 提交，不阻塞"
  fi

  # The section that is about to be published, extracted once: the re-list scan and
  # the duplicate scan below both read it, so they cannot disagree about where the
  # section ends. An empty extraction is not a pass - it used to fall through as
  # "段内无重列 ✓", which is a permanently true branch whenever the manifest and the
  # CHANGELOG disagree, or CHANGELOG.md is missing from the head entirely.
  section="$(git show "$head_sha:CHANGELOG.md" 2>/dev/null \
    | awk -v want="## [$new_version]" 'index($0, want) == 1 { f = 1; next }
        f && /^## \[/ { exit }
        f { print }' || true)"
  if [ -z "$section" ]; then
    echo "  content: PR head $head_sha 的 CHANGELOG 里没有 $new_version 段，无内容可核（manifest 与 changelog 对不上？）" >&2
    return 3
  fi

  while IFS= read -r sha; do
    [ -z "$sha" ] && continue
    if ! git cat-file -e "$sha^{commit}" 2>/dev/null; then
      echo "  content: changelog 引用的 $sha 本地取不到，无法判断它是否已发布（先 git fetch --tags origin）" >&2
      return 3
    fi
    if git merge-base --is-ancestor "$sha" "$prev_ref" 2>/dev/null; then
      n=$((n + 1))
      relisted="$relisted ${sha:0:7}"
    fi
  done <<<"$(printf '%s\n' "$section" \
    | grep -oE '/commit/[0-9a-f]{40}' | cut -d/ -f3 | sort -u || true)"

  if [ "$n" -gt 0 ]; then
    echo "  content: $new_version 段里有 $n 条提交（${relisted# } …）在 $prev_ref 之前就发过，changelog 在重列历史" >&2
    return 4
  fi

  # 同一条工作被列两遍。两个 sha 都比上一个 tag 新，所以 C3 抓不到；它纯粹是对外
  # release notes 把一件事数成两件。既有记录只把它当「抽 SHA 时的噪声」
  # （docs/ENGINEERING_LESSONS_ZH.md 2026-12-13 ③、docs/RELEASE_CHECKLIST.md 末段），
  # 这里升级成闸。判据只看剥掉尾部链接后的 bullet 文本，不猜 sha 关系：#324 那种
  # PR 标题是 `chore:` 的合并不会重复（hidden 型那条根本不列出）。
  dup="$(printf '%s\n' "$section" \
    | awk '/^[*+-] / {
        s = $0
        while (sub(/ \(\[[^]]*\]\([^)]*\)\)$/, "", s)) { }
        sub(/^[*+ -]+/, "", s)
        if (s != "") print s
      }' \
    | sort | uniq -d || true)"
  if [ -n "$dup" ]; then
    # 默认判红，但留一条显式、会打印出来的放行口子：历史上那些 merge 提交是既成
    # 事实，release-please 每次重算都会把同样的重复再生成一遍，硬卡等于永久拦住发版
    # ——这正是 #357 刚修掉的那类死锁。放行必须带理由写进 PR，不改判据本身。
    if [ "${RELEASE_ALLOW_DUP_BULLETS:-0}" = "1" ]; then
      echo "  content: 段内有重复 bullet，已按 RELEASE_ALLOW_DUP_BULLETS=1 放行（把原因写进 PR）"
      dup_allowed=1
    else
      echo "  content: $new_version 段里同一条工作被列了两遍：$(printf '%s\n' "$dup" | sed -n '1p' | cut -c1-72)" >&2
      echo "  content: 成因通常是 PR 用 merge 合并且标题等于某条分支提交的 subject（单提交 PR 改用 squash 即消除）" >&2
      echo "  content: 确实要发这一版就显式带 RELEASE_ALLOW_DUP_BULLETS=1 复跑，别改判据、别手改发版 PR 的 CHANGELOG" >&2
      return 4
    fi
  fi

  # 放行不能假装「无重复」：上一行已经说过有重复，这里再打✓就是自相矛盾的输出。
  if [ "$dup_allowed" -eq 1 ]; then
    echo "  content: $new_work 个新提交，段内无重列（重复 bullet 已显式放行）✓"
  else
    echo "  content: $new_work 个新提交，段内无重列、无重复 bullet ✓"
  fi
  return "$rc"
}

# Prove the four judgements actually go red, on a synthetic repo. Same discipline
# as check-gates.sh / check-invariants.sh: a gate nobody has seen fail is a guess.
run_selftest() {
  local tmp repo sha1 base0 main1 main2 main3 bogus phantom relst good unknown docs_only hidden_tip visible merged branch_commit cfg rc failures=0
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/release-pr-selftest.XXXXXX")"
  repo="$tmp/repo"
  mkdir -p "$repo"

  expect() { # $1 want  $2 desc  $3.. release_content_check args
    local want="$1" desc="$2"
    shift 2
    rc=0
    release_content_check "$@" >/dev/null 2>&1 || rc=$?
    if [ "$rc" -eq "$want" ]; then
      echo "  ✓ $desc → exit $rc"
    else
      echo "  ✗ ${desc}：期望 ${want}，实际 $rc" >&2
      failures=$((failures + 1))
    fi
  }

  (
    cd "$repo" || exit 1
    git init -q .
    git config user.email selftest@example.invalid
    git config user.name selftest
    git config commit.gpgsign false
    git checkout -qb main

    # v0.1.0 已发布：sha1 进 changelog，manifest=0.1.0，tag 落在发版提交上。
    echo hi > README.md
    git add -A
    git commit -qm 'feat: one'
    sha1=$(git rev-parse HEAD)
    {
      printf '# Changelog\n\n'
      printf '## [0.1.0](https://github.com/o/r/compare) (x)\n\n### Features\n\n'
      printf '* one ([%s](https://github.com/o/r/commit/%s))\n' "${sha1:0:7}" "$sha1"
    } > CHANGELOG.md
    printf '{\n  ".": "0.1.0"\n}\n' > .release-please-manifest.json
    git add -A
    git commit -qm 'chore(main): release 0.1.0'
    git tag v0.1.0
    base0=$(git rev-parse HEAD)

    # mk_release <version> <sha...>: 在当前 HEAD 上写一个 release-please 形状的发版提交。
    # 通过全局 sha1 复用 0.1.0 段（子函数看得到调用者的 local，bash 是动态作用域）。
    mk_release() {
      local v="$1"
      shift
      {
        printf '# Changelog\n\n'
        printf '## [%s](https://github.com/o/r/compare) (x)\n\n### Features\n\n' "$v"
        local s
        for s in "$@"; do
          printf '* entry ([%s](https://github.com/o/r/commit/%s))\n' "${s:0:7}" "$s"
        done
        printf '\n## [0.1.0](https://github.com/o/r/compare) (x)\n\n### Features\n\n'
        printf '* one ([%s](https://github.com/o/r/commit/%s))\n' "${sha1:0:7}" "$sha1"
      } > CHANGELOG.md
      printf '{\n  ".": "%s"\n}\n' "$v" > .release-please-manifest.json
      git add -A
      git commit -qm "chore(main): release $v"
      git rev-parse HEAD
    }

    # 场景 1 幻影：PR head 从 base0 分叉，main 没动（base0 就是 v0.1.0），
    # 段里只重列 sha1。发版提交必须建在 detached HEAD 上——真实场景里它是
    # release-please 自己的分支，不在 main 上。
    git checkout -q --detach "$base0"
    phantom=$(mk_release 0.1.1 "$sha1")

    # 场景 2 落后：main 上又合了一个真提交，PR head 还停在旧基线上。
    git checkout -q main
    echo fix >> README.md
    git add -A
    git commit -qm 'fix: two'
    main1=$(git rev-parse HEAD)

    # 场景 3 重列：PR 重新基于 main1 算过，有新提交，但段里仍混着 sha1。
    git checkout -q --detach "$main1"
    relst=$(mk_release 0.1.1 "$sha1" "$main1")

    # 场景 4 正常：段里只有真新提交。
    git checkout -q --detach "$main1"
    good=$(mk_release 0.1.1 "$main1")

    # 场景 5 不可判：段里引用了本地不存在的 sha（模拟 fetch 不全）。
    bogus=$(printf 'dead%.0s' 1 2 3 4 5 6 7 8 9 10)
    bogus="${bogus:0:40}"
    git checkout -q --detach "$main1"
    unknown=$(mk_release 0.1.1 "$bogus")

    # 场景 6 hidden-only 落后：good 的 PR head 建在 main1 上，main 之后又多了一个
    # docs 提交。release-please 不会为 docs 把 head 推上来，所以这种落后不阻塞；
    # 判红就会死锁（0.4.52 实测卡在 #353 上）。
    git checkout -q main
    echo note >> README.md
    git add -A
    git commit -qm 'docs: note'
    main2=$(git rev-parse HEAD)

    # 场景 7 hidden-only 幻影：main 上只多了 docs 提交，而 PR head 是在它们之前算的，
    # 段里一个 bullet 都没有。这是真正该拦的空版本，但只能被幻影判据拦住：落后
    # 判据已收窄（差集全 hidden），重列判据也抓不到（段是空的）。
    git checkout -q --detach "$base0"
    echo note > NOTES.md
    git add -A
    git commit -qm 'docs: silent'
    hidden_tip=$(git rev-parse HEAD)
    git checkout -q --detach "$base0"
    docs_only=$(mk_release 0.1.1)

    # 场景 8 重复 bullet：#343 / #345 / #351 的真实形状——分支一条 feat，main 上留下
    # 一个标题等于该 subject 的 merge 提交，release-please 两条都列成一样的文字。
    # 前三道判据在这里全绿（段里有可见提交、head 就建在 base 上、两个 sha 都不是
    # v0.1.0 的祖先），所以只有重复判据会红——它就是这条判据的唯一守门人。
    git checkout -q main
    git checkout -qb single-feat
    echo twice > TWICE.md
    git add -A
    git commit -qm 'feat: landed twice'
    branch_commit=$(git rev-parse HEAD)
    git checkout -q main
    git merge --no-ff -q -m 'Merge pull request #999 from o/single-feat' "$branch_commit"
    main3=$(git rev-parse HEAD)
    git checkout -q --detach "$main3"
    merged=$(mk_release 0.1.2 "$main3" "$branch_commit")

    expect 4 '幻影：v0.1.0 之后 main 上没有新提交' v0.1.0 "$phantom" "$base0" 0.1.1
    expect 4 '落后：PR head 漏了最新 main 上的 fix' v0.1.0 "$phantom" "$main1" 0.1.1
    expect 4 '重列：段里混入已发布提交' v0.1.0 "$relst" "$main1" 0.1.1
    expect 0 '正常：段里只有新提交' v0.1.0 "$good" "$main1" 0.1.1
    expect 3 '不可判：段里引用本地取不到的 sha' v0.1.0 "$unknown" "$main1" 0.1.1
    expect 0 '落后但差集全为 hidden：不阻塞' v0.1.0 "$good" "$main2" 0.1.1
    expect 4 '幻影：tag 后只多 docs 且段里没 bullet' v0.1.0 "$docs_only" "$hidden_tip" 0.1.1
    expect 4 '重复 bullet：merge 提交与分支提交同 subject' v0.1.0 "$merged" "$main3" 0.1.2
    expect 3 '不可判：head 里没有 manifest 宣称的那个版本段' v0.1.0 "$good" "$main1" 0.9.9

    # 放行口子也必须验证：它是同一条判据的另一侧，不跑一下就不知道真能放行。
    # 历史里的 merge 提交是既成事实，release-please 每次重算都会把重复再生成一遍，
    # 没有这条口子闸就会变成 #357 刚拆掉的那类死锁。
    RELEASE_ALLOW_DUP_BULLETS=1 expect 0 '重复但显式放行：RELEASE_ALLOW_DUP_BULLETS=1' v0.1.0 "$merged" "$main3" 0.1.2

    # 白名单必须与 config 同源：有人把某个 type 改成 hidden，判据得跟着变，否则
    # 「谁会进 changelog」就有两份真源，而这两份只在发版时才互相打脸。
    # 只认同时带 "section" 的行：extra-files 的 `{ "type": "generic", … }` 不是
    # changelog 条目（第一版只过滤 "type" 就把 generic 提了出来）。如果将来
    # config 改成每个键一行的排版，这里会解析出空集从而报红，不会静默放行。
    cfg="$ROOT/.release-please-config.json"
    visible="$(awk '
        /"type"[[:space:]]*:/ && /"section"[[:space:]]*:/ {
          t = $0
          sub(/.*"type"[[:space:]]*:[[:space:]]*"/, "", t)
          sub(/".*/, "", t)
          types[++n] = t
          if ($0 ~ /"hidden"[[:space:]]*:[[:space:]]*true/) hid[t] = 1
        }
        END { for (i = 1; i <= n; i++) if (!hid[types[i]]) print types[i] }
      ' "$cfg" 2>/dev/null | sort -u | paste -sd'|' -)"
    if [ "$visible" != "$RELEASE_VISIBLE_TYPES" ]; then
      echo "  ✗ 白名单与 $cfg 漂移：脚本 '$RELEASE_VISIBLE_TYPES' / config '${visible:-未解析出任何类型}'" >&2
      failures=$((failures + 1))
    else
      echo "  ✓ 白名单与 config 的非 hidden 类型一致（${RELEASE_VISIBLE_TYPES}）"
    fi

    echo "$failures" > "$tmp/failures"
  ) || {
    echo "FAIL: selftest 的子进程异常退出（合成仓库没建起来？）" >&2
    exit 1
  }

  # 子 shell 里的 local 传不回来，计数只能走文件；读不到就当失败，别默认 0。
  failures="$(cat "$tmp/failures" 2>/dev/null || echo 9)"
  rm -rf "$tmp"
  if [ "$failures" -ne 0 ]; then
    echo "FAIL: 内容判据 selftest 有 $failures 个场景不符合预期" >&2
    exit 1
  fi
  echo "OK: selftest 10 个场景全部按预期（4/4/4/0/3/0/4/4/3/0），白名单与 config 同源。"
}

PR=""
DO_APPROVE=0
RUN_SELFTEST=0
while [ $# -gt 0 ]; do
  case "$1" in
    --approve) DO_APPROVE=1 ;;
    --selftest) RUN_SELFTEST=1 ;;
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

# Selftest needs git only - run it before the gh requirement so it stays usable
# on a machine without GitHub credentials.
if [ "$RUN_SELFTEST" -eq 1 ]; then
  run_selftest
  exit 0
fi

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
# 发版 PR 只改版本元数据，源码哈希不该变；若证据与源码不匹配，说明有人改了
# 源码却没重录证据，或证据文件本身被手改过。两种都不能发版。
#
# 必须问在 PR head 上，不能问在脚下这片工作区上。旧写法 `evidence.sh check`（无
# --at）读的是本地 HEAD，于是它回答的是“我这个 checkout 有没有证据”：本地
# 分支落后于 main 时，它会对一个源码完全没证据的 PR head 打 FRESH（口径写在
# docs/RELEASE_CHECKLIST.md 第 3 步，本轮把它从“文档提醒”变成机械判定）。
if [ -f "$ROOT/scripts/evidence.sh" ]; then
  if ! git cat-file -e "${head_sha}^{commit}" 2>/dev/null; then
    echo "FAIL: 本地解不开 PR head ${head_sha}，因而无法判断它的源码有没有证据（先 git fetch origin）。" >&2
    echo "      这里不能退回“看本地工作区的哈希”——那正是本地树新鲜而 PR head 过期的失真源头。" >&2
    exit 3
  fi
  if ! "$ROOT/scripts/evidence.sh" check --at "$head_sha"; then
    echo "FAIL: PR head $head_sha 的源码没有对应的验证证据。先跑 ./scripts/evidence.sh record 重录，再发版。" >&2
    exit 1
  fi
fi

# --- 1c. does this release publish anything honest? -----------------------
# 2026-12-13 的 #349：CHANGELOG 新增段 189 条 bullet、184 个去重 sha，逐个
# `git merge-base --is-ancestor <sha> v0.4.50` 全部为真——这个版本净新增 0，却把
# 上一版已发布的条目重列了一遍。它 CI 全绿、只改版本元数据，前面几道闸全部放行，
# 因为没有任何一道看「内容」。这里补上，并且三条判据全部走 git，不信 PR 记录。
#
# 必须自己 fetch：`gh` 报的 `.base.sha` 在 PR 创建后就冻结了（实测 #349 在 main 已
# 推进到 833bf7c 之后仍返回 2d0f068），而 PR head 在一个本地未必有的分支上。
base_branch="$(gh pr view "$PR" --json baseRefName --jq .baseRefName)"
fetch_ok=1
git fetch -q origin --tags "refs/heads/$base_branch:refs/remotes/origin/$base_branch" || fetch_ok=0
git fetch -q origin "+refs/heads/$head_branch:refs/remotes/origin/$head_branch" || fetch_ok=0
if [ "$fetch_ok" -eq 0 ]; then
  echo "FAIL: 抓不到 origin/$base_branch 或 origin/${head_branch}，内容判据无法进行。不猜，当人工处理。" >&2
  exit 3
fi
live_base="$(git rev-parse refs/remotes/origin/$base_branch)"
live_head="$(git rev-parse refs/remotes/origin/$head_branch)"
if [ "$live_head" != "$head_sha" ]; then
  echo "FAIL: $head_branch 的 tip 是 ${live_head}，已经不是这个 PR 记录的 head ${head_sha}。" >&2
  echo "      说明分支刚被推过，结论对不上产物；重跑一次本脚本。" >&2
  exit 3
fi

prev_version="$(manifest_version "$live_base")"
new_version="$(manifest_version "$live_head")"
prev_ref="refs/tags/v$prev_version"
if [ -z "$prev_version" ] || [ -z "$new_version" ]; then
  echo "FAIL: 读不出上一个/新版本号（.release-please-manifest.json），无法定位比较基准。" >&2
  exit 3
fi
if ! git rev-parse -q --verify "$prev_ref^{commit}" >/dev/null; then
  echo "FAIL: 本地没有 tag v${prev_version}（main 上 manifest 写的当前版本）。" >&2
  echo "      先 git fetch --tags origin；仍缺就是上一个版本没打 tag，那是发版事故，不是这个 PR 的问题。" >&2
  exit 3
fi

content_rc=0
release_content_check "$prev_ref" "$live_head" "$live_base" "$new_version" || content_rc=$?
if [ "$content_rc" -ne 0 ]; then
  echo "FAIL: 发版内容判据不过（exit ${content_rc}，见上一行）。" >&2
  visible_hint="$(printf '%s' "$RELEASE_VISIBLE_TYPES" | tr '|' '/')"
  echo "      自愈路径：往 main 合一个 user-facing 提交（${visible_hint}），" >&2
  echo "      release-please 才会以已存在的 tag 为锚点重算这个 PR（#342 就是这么变成干净的 0.4.49 的）。" >&2
  echo "      docs / chore 不算 user-facing：推上去只会看到「No user facing commits found … - skipping」，" >&2
  echo "      PR 原样不动（2026-12-13 在 run 49078338749 上实测）。不要手改发版 PR 的 CHANGELOG。" >&2
  echo "      但只差这类 hidden 提交的落后已经不判红（selftest 场景 6）：那种漂移不丢任何" >&2
  echo "      会进 changelog 的工作，发版 PR 本来也追不上它。" >&2
  exit "$content_rc"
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
