#!/usr/bin/env bash
# 验收证据绑快照、改后过期的影子试跑门禁（判定逻辑在 src/bin/acceptance-gate.rs）。
# 只做只读 git 查询与本地证据文件读写，不引入交接系统、不执行候选代码。
#
# 用法：
#   ./scripts/acceptance-gate.sh baseline --protected <path> ... --out <file>
#   ./scripts/acceptance-gate.sh seal --baseline <file> --out <file>
#   ./scripts/acceptance-gate.sh done --baseline <file> --evidence <file>
#
# 退出码（0=放行 / 1=过期或受保护路径被改 / 2=用法或证据不可读）见 Rust 源码。
set -euo pipefail
exec cargo run --quiet --bin acceptance-gate -- "$@"
