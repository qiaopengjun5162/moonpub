#!/usr/bin/env bash
# 用代理（Clash Verge 127.0.0.1:7890）重测 12 个站点：直连 vs 走代理。
#
# 判据不是 HTTP 200，而是「真实二进制能不能抽出真实标题」。
# 二进制：target/mp-proxy-build/debug/moonpub（HEAD + 本次 scrape.rs 改动）。
# 隔离：显式 --config 指向探针目录里的空 moonpub.toml，否则 resolve_config 会沿
# anchor 向上命中仓库根配置，把样本写进主工作区。
set -u

ROOT="/Users/qiaopengjun/Code/Rust/moonpub"
BIN="$ROOT/target/mp-proxy-build/debug/moonpub"
PROBE="$ROOT/target/proxy-probe"
PROXY="http://127.0.0.1:7890"
mkdir -p "$PROBE/Articles"
: > "$PROBE/moonpub.toml"

# 站点清单（来自推文原文，URL 原样）
sites=(
  "aihot|https://aihot.news/"
  "tophub|https://tophub.today/"
  "newsnow|https://newsnow.busiyi.world/"
  "bluev|https://bluev.fun/viral"
  "sopilot|https://sopilot.net/zh/rank"
  "xhunt|https://trends.xhunt.ai/zh/kol"
  "tl1|https://tl1.com/"
  "xbangdan|https://xbangdan.com/"
  "xfeed|https://xfeed.ai/"
  "gtrends|https://trends.google.com/trending/rss?geo=US"
  "tiktok|https://ads.tiktok.com/creative/creativeCenter"
  "github|https://github.com/trending"
)

run_one() {
  local name="$1" url="$2" mode="$3" out rc n
  if [ "$mode" = "proxy" ]; then
    out="$(HTTPS_PROXY="$PROXY" ALL_PROXY="$PROXY" "$BIN" --articles "$PROBE" \
      --config "$PROBE/moonpub.toml" radar scrape --platform "$name" \
      --keyword probe --count 8 --url "$url" 2>&1)"
  else
    out="$(env -u HTTPS_PROXY -u ALL_PROXY -u HTTP_PROXY -u http_proxy -u https_proxy -u all_proxy \
      "$BIN" --articles "$PROBE" --config "$PROBE/moonpub.toml" radar scrape \
      --platform "$name" --keyword probe --count 8 --url "$url" 2>&1)"
  fi
  rc=$?
  n="$(printf '%s\n' "$out" | grep -c '^  · ' || true)"
  printf '%-9s %-6s rc=%s samples=%s\n' "$name" "$mode" "$rc" "$n"
  printf '%s\n' "$out" | grep '^  · ' | head -3 | cut -c1-60 | sed 's/^/    /'
  if [ "$n" = "0" ]; then
    printf '%s\n' "$out" | head -2 | cut -c1-120 | sed 's/^/    ! /'
  fi
}

for entry in "${sites[@]}"; do
  name="${entry%%|*}"
  url="${entry#*|}"
  run_one "$name" "$url" direct
  run_one "$name" "$url" proxy
  echo
done

printf '=== 主工作区是否被污染 ===\n'
if [ -e "$ROOT/.moonpub/trends.jsonl" ]; then
  printf 'POLLUTED: %s\n' "$ROOT/.moonpub/trends.jsonl"
else
  printf 'clean\n'
fi
