#!/usr/bin/env bash
# 真机证据新鲜度判定器：判定逻辑已迁到 Rust（src/bin/xhs-evidence.rs）。
# 本脚本只做转发，保留 CI / justfile / 文档 / 契约测试里既有路径不变。
# 与 shell 版逐字节等价（真实合规包 stdout/stderr + 退出码 0/1/2/3 均核对过）。
# 判定细节与 selftest 见 Rust 源码。
#
# 用法（转发给 Rust bin；两个判据正交，别混用）：
#   ./scripts/xhs-evidence.sh published --package <合规包目录> [--log-dir <证据子目录>]
#       哪几篇发过——不依赖 git，可对 Obsidian 归档直接跑；exit 0=有 / 4=无
#   ./scripts/xhs-evidence.sh check --package <合规包目录> [--log-dir <证据子目录>]
#       证据是否覆盖当前代码——依赖 git，须在仓库内跑
#   ./scripts/xhs-evidence.sh selftest        # 也接受 --selftest
set -euo pipefail
exec cargo run --quiet --bin xhs-evidence -- "$@"
