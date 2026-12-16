#!/usr/bin/env bash
# 已发布 release 资产对账器：判定逻辑已迁到 Rust（src/bin/release-smoke.rs）。
# 本脚本只做转发，保留 CI / justfile 里既有路径不变（与 check-gates.sh 同一形状）。
#
# 它**不联网**：下载由调用方做（CI 用 `gh release download`，人按
# docs/RELEASE_CHECKLIST.md 的「发布后回归」一节）。这样判定逻辑可在无网络、
# 无凭据的环境里被自测矩阵完整跑一遍 —— 也正是 `--selftest` 能进 just check 的原因。
#
# 用法（转发给 Rust bin）：
#   ./scripts/release-smoke.sh --selftest                       # 合成目录证明这把尺会红
#   ./scripts/release-smoke.sh --tag vX.Y.Z --list-assets       # 打印该 tag 应有的资产名
#   ./scripts/release-smoke.sh --tag vX.Y.Z --assets-dir DIR [--version-file FILE]
#
# 退出码：0=全部对上 / 1=有不符 / 2=输入错。
set -euo pipefail
exec cargo run --quiet --bin release-smoke -- "$@"
