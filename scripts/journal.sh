#!/usr/bin/env bash
# Journal skeleton generator / lister: logic lives in src/bin/journal.rs.
# This script only forwards so writing/PROTOCOL.md and existing muscle memory keep the path.
#
# 用法（转发给 Rust bin）：
#   ./scripts/journal.sh "短标题"    # 新建今天的记录
#   ./scripts/journal.sh --list      # 列出已有记录
set -euo pipefail
exec cargo run --quiet --bin journal -- "$@"
