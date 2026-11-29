#!/usr/bin/env bash
# 依赖巡检：跑 cargo-deny，并把工具版本钉死。
#
# 为什么要钉版本 —— 2026-11-29 实测：
#   同一份 Cargo.lock，CI（cargo-deny 0.22.2）报 `advisories ok`，
#   本机（0.19.0）报 2 条 unmaintained error。
# 根因不是配置写错，而是 cargo-deny 0.22.0 把 `advisories.unmaintained` 的
# 默认 scope 从 `all` 改成了 `workspace`——只查工作区直接依赖。moonpub 的
# unmaintained 风险全部来自传递依赖（resvg → usvg → 字体栈），改默认之后
# 这条门禁对它们**完全不看**，却仍然打印「ok」。
#
# 两道防线：
#   1. deny.toml 显式写 `unmaintained = "all"`，不让上游默认值替我们做决定；
#   2. 本脚本钉死 cargo-deny 版本，让「同一份 Cargo.lock，同一个结论」变成
#      可执行的东西，而不是一句期望。
#
# 用法：
#   ./scripts/supply-chain.sh              # 巡检；版本不符则报错并给出安装命令
#   ./scripts/supply-chain.sh --install    # 巡检；版本不符先装再跑（CI 用）
set -euo pipefail

# 升级时同步改这里和 .github/workflows/daily-health.yml 的缓存 key。
PINNED_CARGO_DENY="0.22.2"

INSTALL=0
for arg in "$@"; do
  case "$arg" in
    --install) INSTALL=1 ;;
    -h|--help) sed -n '2,20p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

current=""
if command -v cargo-deny >/dev/null 2>&1; then
  current="$(cargo-deny --version 2>/dev/null | awk '{print $2}')"
fi

if [ "$current" != "$PINNED_CARGO_DENY" ]; then
  echo "cargo-deny 版本不符：期望 ${PINNED_CARGO_DENY}，当前 ${current:-未安装}" >&2
  if [ "$INSTALL" -eq 1 ]; then
    echo "正在安装 cargo-deny ${PINNED_CARGO_DENY}（首次需编译，约 2-4 分钟）…" >&2
    cargo install cargo-deny --locked --version "$PINNED_CARGO_DENY" --force
    current="$(cargo-deny --version | awk '{print $2}')"
  else
    echo "请先运行：" >&2
    echo "  cargo install cargo-deny --locked --version ${PINNED_CARGO_DENY} --force" >&2
    echo "或者加 --install 让本脚本代劳。" >&2
    exit 3
  fi
fi

echo "cargo-deny ${current}"

# 先把公告库拉到最新，再打印版本。
# 顺序不能反：`advisory-dbs/` 是 check 时才创建的，全新机器上先打印只会什么都
# 看不到——第一版脚本就是这么写的，CI 第一次跑出来那行是空的。
cargo deny fetch db >/dev/null 2>&1 || true

# 打印这次巡检实际用的公告库版本，让「今天检的是哪天的公告」可追溯。
# 这也是 CI 刻意不缓存数据库目录的原因（见 daily-health.yml）：每日巡检若复用
# 几天前的库，新发布的 RUSTSEC 公告就永远不会被发现，而 job 依然显示 success。
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
for db in "$cargo_home"/advisory-dbs/*/; do
  [ -d "$db/.git" ] || continue
  commit="$(git -C "$db" rev-parse --short HEAD 2>/dev/null || true)"
  date="$(git -C "$db" log -1 --format=%cd --date=short 2>/dev/null || true)"
  echo "advisory-db ${date:-未知} (${commit:-未知})"
  break
done

cargo deny check
