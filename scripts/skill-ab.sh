#!/usr/bin/env bash
# 装与不装的 A/B 对照判定（判定逻辑在 src/bin/skill-ab.rs）。
# 只读候选的 skill.json 实测记录，不执行候选技能里的任何命令、不内置规则库。
#
# 用法：
#   ./scripts/skill-ab.sh <skill.json | 目录>
#
# 退出码（0=ACCEPT / 1=REJECT_* / 2=INVALID_AB）见 Rust 源码。
set -euo pipefail
exec cargo run --quiet --bin skill-ab -- "$@"
