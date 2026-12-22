#!/usr/bin/env bash
# 门禁对账检查器：判定逻辑已迁到 Rust（src/bin/check-gates.rs）。
# 本脚本只做转发，保留 CI / justfile 里既有路径不变。
# 判定细节与退出码（0=一致 / 1=门禁红 / 2=输入缺失或格式变了）见 Rust 源码。
#
# 用法（转发给 Rust bin）：
#   ./scripts/check-gates.sh                # 检查本仓库（含 gates.lock 语义指纹对账）
#   ./scripts/check-gates.sh --selftest     # 合成仓库自测，证明检查器会红
#   ./scripts/check-gates.sh --freeze       # 审查后重新冻结 gates.lock
#   ./scripts/check-gates.sh --root DIR     # 指定仓库根（自测用）
set -euo pipefail
exec cargo run --quiet --bin check-gates -- "$@"
