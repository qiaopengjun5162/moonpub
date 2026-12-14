#!/usr/bin/env bash
# Lint Markdown files. Default: lint all tracked Markdown files.
# Pass --changed to lint only files changed against origin/main.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# 数组而不是字符串：回退到 npx 时命令名是两个词，带引号的 "$MDLINT" 会被当成
# 一个不存在的可执行文件。
if command -v markdownlint-cli2 >/dev/null 2>&1; then
  MDLINT=(markdownlint-cli2)
else
  MDLINT=(npx markdownlint-cli2)
fi

# 两条分支都走 NUL 分隔的清单，理由有两个，缺一不可：
#   ① `echo | xargs` 会把含空格的路径切成几个参数，而 markdownlint-cli2 对不存在
#      的路径静默跳过——那些文件一次都没被 lint 过。实测（2026-12-13）：docs/wiki
#      下 16 个含空格文件零报错，其中一个第 33 行确实有行尾空格。
#   ② `-z` 同时让 git 不转义中文文件名（`core.quotepath=false` 是同一目的的旧写法），
#      否则八进制转义后的行尾不再是 `.md`，过滤会把它们全部漏掉。
if [[ "${1:-}" == "--changed" ]]; then
  BASE="${BASE_BRANCH:-origin/main}"
  LIST="$(mktemp)"
  trap 'rm -f "$LIST"' EXIT
  {
    git -c core.quotepath=false diff --name-only -z --diff-filter=AM "$BASE...HEAD"
    # HEAD（不是默认的工作区 vs 暂存区）才能覆盖已 git add 但未 commit 的文件
    git -c core.quotepath=false diff --name-only -z --diff-filter=AM HEAD
  } > "$LIST"
  # diff 永远看不见未跟踪文件：新写的 operations / 复盘记录在 git add 之前
  # 一次 lint 都没跑过，正是最容易带着格式问题进提交的那批文档。
  # 只排除隐藏目录（.qoder/ 等工具缓存）——已跟踪文件不走这条判断，
  # .github/PULL_REQUEST_TEMPLATE.md 这类照常 lint。
  while IFS= read -r -d '' path; do
    case "$path" in .* | */.*) continue ;; esac
    printf '%s\0' "$path" >> "$LIST"
  done < <(git -c core.quotepath=false ls-files --others --exclude-standard -z)
  if [[ -s "$LIST" ]]; then
    sort -z -u -o "$LIST" "$LIST"
  fi
  FILES=()
  while IFS= read -r -d '' path; do
    if [[ "$path" == *.md ]]; then
      FILES+=("$path")
    fi
  done < "$LIST"
  if [[ ${#FILES[@]} -eq 0 ]]; then
    echo "No Markdown files changed against $BASE."
    exit 0
  fi
  echo "Linting changed Markdown files:"
  printf '%s\n' "${FILES[@]}"
  "${MDLINT[@]}" --no-globs "${FILES[@]}"
else
  # 全量 = 「本仓库该被 lint 的 Markdown」：已跟踪 + 未跟踪且未被 .gitignore 忽略。
  # 不能直接用 markdownlint 自带的 `**/*.md` glob：它不认 .gitignore，会把
  # output/ ready/ drafts/ .workbuddy/memory/ 这些生成物与本机缓存一起扫进来
  # （实测 964 个错误里没有一个来自仓库文档）。跟随 .gitignore 就不必在
  # .markdownlint-cli2.yaml 里再抄一份忽略清单 —— 两份清单迟早分叉。
  LIST="$(mktemp)"
  trap 'rm -f "$LIST"' EXIT
  while IFS= read -r -d '' path; do
    if [[ -f "$path" ]]; then
      printf '%s\0' "$path" >> "$LIST"
    fi
  done < <(git -c core.quotepath=false ls-files -z)
  while IFS= read -r -d '' path; do
    case "$path" in .* | */.*) continue ;; esac
    printf '%s\0' "$path" >> "$LIST"
  done < <(git -c core.quotepath=false ls-files --others --exclude-standard -z)
  if [[ -s "$LIST" ]]; then
    sort -z -u -o "$LIST" "$LIST"
  fi
  FILES=()
  while IFS= read -r -d '' path; do
    if [[ "$path" == *.md ]]; then
      FILES+=("$path")
    fi
  done < "$LIST"
  if [[ ${#FILES[@]} -eq 0 ]]; then
    echo "No Markdown files to lint."
    exit 0
  fi
  echo "Linting all Markdown files..."
  "${MDLINT[@]}" --no-globs "${FILES[@]}"
fi
