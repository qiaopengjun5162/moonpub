#!/usr/bin/env bash
# 不变量守卫对齐检查：判定逻辑已迁到 Rust（src/bin/check-invariants.rs）。
# 本脚本只做转发，保留 justfile / gates.toml / CI 里既有路径不变。
# 退出码（0=全部对齐 / 1=有红线没被守住 / 2=输入缺失或格式变了）见 Rust 源码。
#
# 用法（转发给 Rust bin）：
#   ./scripts/check-invariants.sh              # 检查本仓库
#   ./scripts/check-invariants.sh --selftest   # 合成仓库自测，证明检查器会红
#   ./scripts/check-invariants.sh --root DIR   # 指定仓库根（自测用）
set -euo pipefail
# 原 Python 版默认 root = Path.cwd()（不是脚本所在目录），这里保持同样的 cwd 语义。
exec cargo run --quiet --bin check-invariants -- "$@"
