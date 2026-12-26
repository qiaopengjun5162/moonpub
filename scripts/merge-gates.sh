#!/usr/bin/env bash
# One-shot gate battery for a worktree that just merged origin/main.
# 判定与编排逻辑已迁到 Rust（src/bin/merge-gates.rs）；本脚本只做转发，保持既有调用路径不变。
#
# Usage: ./scripts/merge-gates.sh [--fast] [worktree-dir]
#        --fast skips the heavy gates (fmt/clippy/nextest/check-actions) and
#               runs only the cheap, high-signal checks. Use --fast for a quick
#               loop while resolving, then run the full battery once before pushing.
#        (default worktree-dir: current dir)
# Exit: 0 all green, 1 at least one gate failed, 2 bad arguments.
set -euo pipefail
exec cargo run --quiet --bin merge-gates -- "$@"
