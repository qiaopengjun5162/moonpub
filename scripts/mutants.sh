#!/usr/bin/env bash
# 变异测试工具链：判定与编排逻辑已迁到 Rust（src/bin/mutants.rs）。
# 本脚本只做转发，保留 CI / Justfile / 文档 / 契约测试里既有路径不变（与 release-smoke.sh 同一形状）。
#
# 用法（转发给 Rust bin）：
#   ./scripts/mutants.sh                     # 只测相对 origin/main 改动的行（差量按 merge-base 取）
#   ./scripts/mutants.sh --base HEAD~3       # 指定比较基点
#   ./scripts/mutants.sh --module cover      # 只测某个模块（src/cover*）
#   ./scripts/mutants.sh --list --module theme   # 只列出变异体，不跑
#   ./scripts/mutants.sh --all               # 全量（100 小时以上，别轻易按）
#   ./scripts/mutants.sh --lib --module cover    # 快速档：只跑单元测试
#   ./scripts/mutants.sh --shard 0/4         # 只跑第 0 片（编号从 0 开始！）
#   ./scripts/mutants.sh --max-mutants 20    # 超过 20 个就按周号自动分片
#   ./scripts/mutants.sh --install           # 版本不符时先装（CI 用）
#   ./scripts/mutants.sh --selftest          # 只验证判读逻辑本身会红（不跑 cargo-mutants）
#   ./scripts/mutants.sh --audit-exclusions  # 只审计 .cargo/mutants.toml 的 exclude_re 还有没有命中
#
# 退出码：0 全被抓住 / 1 有存活（要看），或排除表里有死条目 / 2 用法错 / 3 工具版本不符 /
#         4 没有可测的改动 / 5 工具自身失败 / 6 跑不完整（结论数 < 计划数）
# --selftest 复用同一套码：任一合成场景没按预期变红（或在该绿的时候红了）就返回 1。
set -euo pipefail
exec cargo run --quiet --bin mutants -- "$@"
