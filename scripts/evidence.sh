#!/usr/bin/env bash
# 验证证据新鲜度判定器：判定逻辑已迁到 Rust（src/bin/evidence.rs）。
# 本脚本只做转发，保留 CI / release-pr-check / 文档里既有路径不变。
# 用法、三道闸口径与退出码见 `./scripts/evidence.sh --help` 或 Rust 源码顶部注释。
set -euo pipefail
exec cargo run --quiet --bin evidence -- "$@"
