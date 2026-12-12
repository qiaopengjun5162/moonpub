#!/usr/bin/env bash
# GitHub Actions 运行时门禁：判定逻辑已迁到 Rust（src/bin/check-actions.rs）。
# 本脚本只做转发，保留 CI / justfile / gates.toml 里既有路径不变。
# 第一个位置参数是脚本所在仓库根（对齐原 Python 版的 sys.argv[1]）。
# 退出码（0=全登记 / 1=有未登记或回退 / 2=输入错）见 Rust 源码。
#
# 用法（转发给 Rust bin）：
#   ./scripts/check-actions.sh                 # 检查本仓库
#   ./scripts/check-actions.sh --root DIR      # 指定仓库根（自测用）
#   ./scripts/check-actions.sh --selftest      # 合成 workflow，证明检查器会红
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec cargo run --quiet --bin check-actions -- "$ROOT" "$@"
