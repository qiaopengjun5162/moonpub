#!/usr/bin/env bash
# Conventional Commits checker: logic lives in src/bin/check-commits.rs.
# This script only forwards so CI / justfile / docs keep the existing path.
#
# 用法（转发给 Rust bin）：
#   ./scripts/check-commits.sh [base-branch]            # 默认 origin/main
#   ./scripts/check-commits.sh --message-file <path>    # 校验单个提交信息文件（commit-msg hook 用）
set -euo pipefail
exec cargo run --quiet --bin check-commits -- "$@"
