#!/usr/bin/env bash
# Gate a pending release-please PR before it is merged: 判定逻辑已迁到 Rust
# （src/bin/release-pr-check.rs），本脚本只做转发，保留文档与既有调用路径。
# 行为、CLI、输出与退出码与原 shell 版一致；判定细节与 selftest 见 Rust 源码。
set -euo pipefail
exec cargo run --quiet --bin release-pr-check -- "$@"
