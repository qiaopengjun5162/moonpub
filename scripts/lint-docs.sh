#!/usr/bin/env bash
# Lint Markdown files. Default: lint all tracked Markdown files.
# Pass --changed to lint only files changed against origin/main.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

MDLINT="markdownlint-cli2"
if ! command -v "$MDLINT" >/dev/null 2>&1; then
  MDLINT="npx markdownlint-cli2"
fi

if [[ "${1:-}" == "--changed" ]]; then
  BASE="${BASE_BRANCH:-origin/main}"
  CHANGED=$(
    {
      # core.quotepath=false：否则中文文件名会被转义成八进制并加引号，
      # 行尾不再是 .md，下面的 grep 会把它们全部漏掉。
      git -c core.quotepath=false diff --name-only --diff-filter=AM "$BASE...HEAD"
      # HEAD（不是默认的工作区 vs 暂存区）才能覆盖已 git add 但未 commit 的文件
      git -c core.quotepath=false diff --name-only --diff-filter=AM HEAD
      # diff 永远看不见未跟踪文件：新写的 operations / 复盘记录在 git add 之前
      # 一次 lint 都没跑过，正是最容易带着格式问题进提交的那批文档。
      # 只排除隐藏目录（.qoder/ 等工具缓存）——已跟踪文件不受影响，
      # .github/PULL_REQUEST_TEMPLATE.md 这类照常 lint。
      git -c core.quotepath=false ls-files --others --exclude-standard |
        grep -vE '(^|/)\.' || true
    } | grep '\.md$' | sort -u || true
  )
  if [[ -z "$CHANGED" ]]; then
    echo "No Markdown files changed against $BASE."
    exit 0
  fi
  echo "Linting changed Markdown files:"
  echo "$CHANGED"
  echo "$CHANGED" | xargs -r "$MDLINT" --no-globs
else
  # 全量 = 「本仓库该被 lint 的 Markdown」：已跟踪 + 未跟踪且未被 .gitignore 忽略。
  # 不能直接用 markdownlint 自带的 `**/*.md` glob：它不认 .gitignore，会把
  # output/ ready/ drafts/ .workbuddy/memory/ 这些生成物与本机缓存一起扫进来
  # （实测 964 个错误里没有一个来自仓库文档）。跟随 .gitignore 就不必在
  # .markdownlint-cli2.yaml 里再抄一份忽略清单 —— 两份清单迟早分叉。
  ALL=$(
    {
      git -c core.quotepath=false ls-files | while IFS= read -r f; do
        if [[ -f "$f" ]]; then printf '%s\n' "$f"; fi
      done
      git -c core.quotepath=false ls-files --others --exclude-standard |
        grep -vE '(^|/)\.' || true
    } | grep '\.md$' | sort -u || true
  )
  if [[ -z "$ALL" ]]; then
    echo "No Markdown files to lint."
    exit 0
  fi
  echo "Linting all Markdown files..."
  echo "$ALL" | xargs -r "$MDLINT" --no-globs
fi
