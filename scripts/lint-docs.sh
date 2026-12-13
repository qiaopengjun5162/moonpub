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

if [[ "${1:-}" == "--changed" ]]; then
  BASE="${BASE_BRANCH:-origin/main}"
  # -z + read -d ''：路径含空格时 `echo | xargs` 会把它切成几个参数，而
  # markdownlint-cli2 对不存在的路径静默跳过——那些文件一次都没被 lint 过。
  # 实测（2026-12-13）：docs/wiki 下 16 个含空格文件零报错，其中一个第 33 行确实
  # 有行尾空格。文件名里的空格和换行必须原样传到 lint。
  LIST="$(mktemp)"
  trap 'rm -f "$LIST"' EXIT
  {
    # -z：路径按 NUL 分隔，不转义也不加引号，中文文件名和空格都原样保留。
    git -c core.quotepath=false diff --name-only -z --diff-filter=AM "$BASE...HEAD"
    # HEAD（不是默认的工作区 vs 暂存区）才能覆盖已 git add 但未 commit 的文件
    git -c core.quotepath=false diff --name-only -z --diff-filter=AM HEAD
  } > "$LIST"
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
  printf '%s\n' "${FILES[@]}" | sort -u
  "${MDLINT[@]}" --no-globs "${FILES[@]}"
else
  echo "Linting all Markdown files..."
  "${MDLINT[@]}"
fi
