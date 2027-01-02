#!/usr/bin/env bash
# 静态扫描 MCP 配置文件与 lockfile 中的 23 个已知仿冒包（判定逻辑在 src/bin/mcp-package-audit.rs）。
# 只读文本文件与已安装目录名，绝不启动或导入任何包。
#
# 用法：
#   ./scripts/mcp-package-audit.sh [PATH ...]   # 默认扫当前目录 + 常见 home MCP 配置
#   ./scripts/mcp-package-audit.sh -h|--help
#
# 退出码（0=未命中 / 1=命中仿冒包 / 2=参数错误）见 Rust 源码。
set -euo pipefail
exec cargo run --quiet --bin mcp-package-audit -- "$@"
