#!/usr/bin/env bash
# 复核「模型 == Chrome 实测」：两份真卡片集逐元素对账 + 逐张实测溢出像素。
#
# 用法（任意目录）:
#   BIN=/path/to/moonpub bash writing/assets/2026-12-14-card-fit/verify-fit.sh
#   BIN 默认 <repo>/target/debug/moonpub；WORK 默认 mktemp -d。
#
# 期望结论（2026-12-14 实测）：两组各 13 个元素、`# 不一致元素数: 0`（合计 26）；
# renxing-cards 7 张全 over=0；de-ruodian 只有 04 over=170（那节故意写到 386 字）。
set -uo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$DIR/../../.." && pwd)"
BIN="${BIN:-$ROOT/target/debug/moonpub}"
WORK="${WORK:-$(mktemp -d)}"
OUT="$WORK/evidence"
mkdir -p "$OUT"


cp "$DIR"/fixtures/*.md "$WORK/"
cd "$WORK" || exit 1

echo "===== A. renxing-cards.md（7 张，全装得下的那份真文章） ====="
"$BIN" --articles . cards renxing-cards.md --png 2>&1 | tee "$OUT/08-cards-renxing.txt"
cargo run --quiet --manifest-path "$ROOT/Cargo.toml" --bin card-fit-compare -- \
  renxing-cards.cards/*.html 2>&1 | tee "$OUT/09-compare-renxing.txt" | tail -5

echo
echo "===== B. de-ruodian.md（5 张，第 4 节 386 字 = 装不下的那份） ====="
"$BIN" --articles . cards de-ruodian.md --png 2>&1 | tee "$OUT/06-cards-deruodian-overflow.txt"
cargo run --quiet --manifest-path "$ROOT/Cargo.toml" --bin card-fit-compare -- \
  de-ruodian.cards/*.html 2>&1 | tee "$OUT/10-compare-deruodian.txt" | tail -5

echo
echo "===== C. 逐张实测溢出像素（终审判据） ====="
cargo run --quiet --manifest-path "$ROOT/Cargo.toml" --bin card-fit-lines -- \
  renxing-cards.cards/*.html de-ruodian.cards/*.html 2>&1 |
  grep -E '^## ' | tee "$OUT/11-measured-overflow.txt"

echo
echo "日志与产物在：$WORK"
