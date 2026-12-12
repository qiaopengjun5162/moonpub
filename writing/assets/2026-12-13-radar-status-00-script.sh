#!/usr/bin/env bash
# 验证「0 样本时带出 HTTP 状态码」：403 站点要说清被拦住，200 空壳只给 tip，
# 正常站点不能因为 curl 的 `-w` 尾行而多出脏标题。
set -u

ROOT="/Users/qiaopengjun/Code/Rust/moonpub"
BIN="$ROOT/target/mp-status-build/debug/moonpub"
PROBE="$ROOT/target/status-probe"
mkdir -p "$PROBE/Articles"
: > "$PROBE/moonpub.toml"

run() {
  local name="$1" url="$2"
  echo "=== $name  $url"
  "$BIN" --articles "$PROBE" --config "$PROBE/moonpub.toml" \
    radar scrape --platform "$name" --keyword probe --count 8 --url "$url" 2>&1 | head -6
  echo
}

run tl1 "https://tl1.com/"
run xbangdan "https://xbangdan.com/"
run newsnow "https://newsnow.busiyi.world/"
run aihot "https://aihot.news/"

echo "=== 落盘样本里有没有把状态码当标题 ==="
if [ -f "$PROBE/.moonpub/trends.jsonl" ]; then
  grep -c '"title":"200"' "$PROBE/.moonpub/trends.jsonl" || true
  grep -c '"title":"403"' "$PROBE/.moonpub/trends.jsonl" || true
  wc -l < "$PROBE/.moonpub/trends.jsonl"
else
  echo "（没有 trends.jsonl）"
fi

echo "=== 主工作区是否被污染 ==="
[ -e "$ROOT/.moonpub/trends.jsonl" ] && echo "POLLUTED" || echo "clean"
