#!/usr/bin/env bash
# 承诺台账与反注水核对（判定逻辑在 src/bin/check-promises.rs）。
# 本脚本只做转发，保持 Justfile / gates.toml / CI 里的路径写法与其它门禁一致。
#
# 退出码（0=承诺↔证据↔源码/门禁 三方一致或自测全拦住 / 1=核对失败或自测漏拦 /
# 2=输入缺失或格式坏了）见 Rust 源码。
#
# 用法（转发给 Rust bin）：
#   ./scripts/check-promises.sh              # 检查本仓库
#   ./scripts/check-promises.sh --selftest   # 变异样本自测，证明检查器会红
#   ./scripts/check-promises.sh --root DIR   # 指定仓库根（自测/契约测试用）
set -euo pipefail
exec cargo run --quiet --bin check-promises -- "$@"
