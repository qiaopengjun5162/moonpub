#!/usr/bin/env bash
# 用 HEAD(2b8086f)+本次改动的二进制复测三个新登记平台（走 default_search_url，不传 --url）。
#
# 关键：显式 --config 指向隔离目录里的空 moonpub.toml。否则 resolve_config 在没有
# --config 时会沿 config_anchor_candidates 向上找到仓库根的 moonpub.toml，并用它的
# articles_root 覆盖 --articles —— 样本会被写进主工作区的 .moonpub/trends.jsonl。
set -u

ROOT="/Users/qiaopengjun/Code/Rust/moonpub"
BIN="$ROOT/target/mp-radar-build/debug/moonpub"
PROBE="$ROOT/target/radar-probe3"
mkdir -p "$PROBE/Articles"
: > "$PROBE/moonpub.toml"

probe() {
  local platform="$1" count="${2:-8}"
  local out rc n
  out="$("$BIN" --articles "$PROBE" --config "$PROBE/moonpub.toml" \
    radar scrape --platform "$platform" --keyword probe --count "$count" 2>&1)"
  rc=$?
  n="$(printf '%s\n' "$out" | grep -c '^  · ' || true)"
  printf '=== %s (rc=%s, samples=%s)\n' "$platform" "$rc" "$n"
  printf '%s\n' "$out" | grep '^  · ' | head -8 | cut -c1-70
  if [ "$n" = "0" ]; then
    printf '%s\n' "$out" | head -3 | cut -c1-160
  fi
}

probe aihot
probe github-trending
probe google-trends

printf '=== 主工作区是否被污染 ===\n'
if [ -e "$ROOT/.moonpub/trends.jsonl" ]; then
  printf 'POLLUTED: %s\n' "$ROOT/.moonpub/trends.jsonl"
else
  printf 'clean（主工作区没有 .moonpub/trends.jsonl）\n'
fi
printf '=== 样本落点 ===\n'
ls -l "$PROBE/.moonpub/" 2>/dev/null || printf '（无 .moonpub 目录）\n'
