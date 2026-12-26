#!/usr/bin/env bash
# 依赖巡检：跑 cargo-deny，并把工具版本钉死（判定逻辑在 src/bin/supply-chain.rs）。
# 本脚本只做转发，保持 daily-health.yml 与本地调用路径不变。
#
# 用法（转发给 Rust bin）：
#   ./scripts/supply-chain.sh              # 巡检；版本不符则报错并给出安装命令
#   ./scripts/supply-chain.sh --install    # 巡检；版本不符先装再跑（CI 用）
#   ./scripts/supply-chain.sh -h|--help    # 查看完整说明
#
# 退出码（0=巡检通过 / 3=cargo-deny 版本不符且未加 --install / 2=未知参数）见 Rust 源码。
set -euo pipefail
exec cargo run --quiet --bin supply-chain -- "$@"
