#!/usr/bin/env bash
# Markdown lint runner: logic lives in src/bin/lint-docs.rs.
# This script only forwards so CI / justfile / merge-gates keep the existing path.
#
# 用法（转发给 Rust bin）：
#   ./scripts/lint-docs.sh              # lint 已跟踪 + 未跟踪（未 ignore）的 Markdown
#   ./scripts/lint-docs.sh --changed    # 只 lint 相对 BASE_BRANCH（默认 origin/main）改动过的 Markdown
set -euo pipefail
exec cargo run --quiet --bin lint-docs -- "$@"
