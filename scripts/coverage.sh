#!/usr/bin/env bash
# Measure line coverage and enforce the documented floor（判定逻辑在 src/bin/coverage.rs）。
# 本脚本只做转发，保持 CI 与本地调用路径不变。
#
# Usage（转发给 Rust bin）：
#   ./scripts/coverage.sh                  # clean, measure, report, enforce floor
#   ./scripts/coverage.sh --report         # reuse the last run, no re-execution
#   ./scripts/coverage.sh --html           # also write target/llvm-cov/html
#   ./scripts/coverage.sh --keep-artifacts # skip the clean step (faster, may over-count)
#
# 退出码：0=达到行覆盖下限 / 1=缺 cargo-llvm-cov / 2=未知参数（测量失败透传工具退出码）。
set -euo pipefail
exec cargo run --quiet --bin coverage -- "$@"
