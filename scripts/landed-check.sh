#!/usr/bin/env bash
# 分支落地判据：判定逻辑全在 Rust（src/bin/landed-check.rs），本脚本只做转发。
# 退出码（0=没有真积压 / 1=至少一个分支有 main 里不存在的内容 / 2=看不懂输入）见 Rust 源码。
#
# 用法（转发给 Rust bin）：
#   ./scripts/landed-check.sh                    # 对账本地分支 vs origin/main
#   ./scripts/landed-check.sh --selftest         # 合成仓库自测，证明判据会红
#   ./scripts/landed-check.sh --base main        # 换基准分支
#   ./scripts/landed-check.sh --json             # 机器可读输出
#
# 注意：它不进 `just check` 链（是仓库巡检，不是红线门禁），所以 `gates.toml` 不登记它。
set -euo pipefail
exec cargo run --quiet --bin landed-check -- "$@"
