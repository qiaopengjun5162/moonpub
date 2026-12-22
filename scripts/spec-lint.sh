#!/usr/bin/env bash
# 规范驱动最低结构门禁：规格文档是否说清目标 / 范围 / 可验证验收标准（判定逻辑在 src/bin/spec-lint.rs）。
# 本脚本只做转发，保持 justfile / gates.toml / CI 里的路径写法与其它门禁一致。
#
# 退出码（0=全部规格满足最低结构 / 1=有规格缺必需节或 --strict 下缺建议项或引用不存在的仓库路径 / 2=输入错）见 Rust 源码。
#
# 用法（转发给 Rust bin）：
#   ./scripts/spec-lint.sh                 # 检查本仓库 docs/superpowers/specs
#   ./scripts/spec-lint.sh --selftest      # 合成规格，证明判定既会红也会绿
#   ./scripts/spec-lint.sh --strict        # 建议项与不存在的仓库路径也计入失败
#   ./scripts/spec-lint.sh --advice        # 额外打印质量提示（模糊词 / 验收缺可核对线索 / 占位符残留 / 风险节空壳，不阻断、不改退出码）
#   ./scripts/spec-lint.sh --dir DIR       # 指定规格目录
#   ./scripts/spec-lint.sh --root DIR      # 指定仓库根目录（默认当前目录，用于核验反引号里的仓库路径是否存在）
set -euo pipefail
exec cargo run --quiet --bin spec-lint -- "$@"
