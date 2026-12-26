#!/usr/bin/env bash
# 轮询一个 PR 的必需检查，直到全部完成且 mergeStateStatus=CLEAN，或在检查失败时立刻退出。
# 判定与轮询逻辑已迁到 Rust（src/bin/pr-poll.rs）；本脚本只做转发，保持既有调用路径不变。
#
# 用法（转发给 Rust bin）：
#   ./scripts/pr-poll.sh <pr-number> [interval-seconds=20] [max-polls=90]
#   ./scripts/pr-poll.sh 457 5 3
#
# 退出码（0=READY_TO_MERGE / 1=HAS_FAILURE / 2=用法错误、gh 失败或 TIMEOUT_POLL）见 Rust 源码。
set -euo pipefail
exec cargo run --quiet --bin pr-poll -- "$@"
