#!/usr/bin/env bash
# 代码形态棘轮：函数长度 / 控制流嵌套 / 参数个数的预算对账（判定逻辑在 src/bin/check-clean.rs）。
# 本脚本只做转发，保持 justfile / gates.toml / CI 里的路径写法与其它门禁一致。
#
# 退出码（0=形态在预算内 / 1=有函数超标没登记或账实不符 / 2=表缺失或读不懂）见 Rust 源码。
#
# 用法（转发给 Rust bin）：
#   ./scripts/check-clean.sh              # 检查本仓库（CI 跑这条）
#   ./scripts/check-clean.sh --selftest   # 合成仓库自测，证明门禁本身会红
#   ./scripts/check-clean.sh --bless      # 按实测重写 clean.toml 的账面数字（拆完代码后跑）
#   ./scripts/check-clean.sh --root DIR   # 指定仓库根（自测用）
set -euo pipefail
exec cargo run --quiet --bin check-clean -- "$@"
