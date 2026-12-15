#!/usr/bin/env bash
# 修后真机证据采集：卡片溢出硬停 + 错误归属拆分（台账拒绝 = 本地构建失败）。
#
# 用法（任意目录，脚本自己找仓库根）:
#   BIN=/path/to/moonpub bash writing/assets/2026-12-14-card-fit/collect-evidence.sh
#   BIN 默认 <repo>/target/debug/moonpub；WORK 默认 mktemp -d，产物和日志都落在那里。
#
# 全程只用本地临时台账，不触达任何平台账号：xhs-publish 在开浏览器之前就被拒，
# 因此 `--execute` 也不会真的发布。前提：本机有 Google Chrome，且不能在 sandbox 里跑。
set -uo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$DIR/../../.." && pwd)"
BIN="${BIN:-$ROOT/target/debug/moonpub}"
WORK="${WORK:-$(mktemp -d)}"
OUT="$WORK/evidence"
rm -rf "$OUT"
mkdir -p "$OUT"

run() {
  local name="$1"
  shift
  {
    echo "\$ moonpub $*    # BIN=$BIN"
    "$@" 2>&1
    echo "rc=$?"
  } >"$OUT/$name.txt" 2>&1
  echo "===== $name ====="
  cat "$OUT/$name.txt"
}

cp "$ROOT/smoke/demo-cards.md" "$WORK/" 2>/dev/null
cp "$DIR"/fixtures/*.md "$WORK/"
cd "$WORK" || exit 1

# 1. 短文全链路：张数口径（含封面）+ 实测高度都过
run 01-cards-demo "$BIN" --articles . cards demo-cards.md --png

# 2. 合规包吃卡片图源
run 02-xhs-package "$BIN" xhs-package . --cards demo-cards.cards --out pkg \
  --article demo-cards.md --tags '写作|工具' --allow-terms 微信

# 3. 反例：不带 --execute 时台账根本不参与判定（这就是复现必须带 --execute 的原因）
cp "$DIR/ledger-cap-test.json" ledger.json
export MOONPUB_XHS_LEDGER="$PWD/ledger.json"
export MOONPUB_XHS_DAILY_CAP=1
run 03-publish-no-execute "$BIN" xhs-publish pkg --note note-01

# 4. 台账拒绝 = 预检失败，绝不能顶 browser automation failed 的抬头
run 04-publish-ledger-reject "$BIN" xhs-publish pkg --note note-01 --execute
run 05-publish-ledger-reject-json "$BIN" --json xhs-publish pkg --note note-01 --execute
unset MOONPUB_XHS_LEDGER MOONPUB_XHS_DAILY_CAP

# 5. 真文章某一节按修正后的模型装不下 -> 浏览器实测终审硬错
run 06-cards-deruodian-overflow "$BIN" --articles . cards de-ruodian.md --png

# 6. 上一轮成功的 manifest.json 还留在目录里时，溢出的那一轮必须把它删掉
"$BIN" --articles . cards renxing-cards.md --png >/dev/null 2>&1
cp renxing-cards.cards/manifest.json de-ruodian.cards/manifest.json
{
  echo "\$ moonpub --articles . cards de-ruodian.md --png    # 目录里预置上一轮成功的 manifest.json"
  "$BIN" --articles . cards de-ruodian.md --png 2>&1
  echo "rc=$?"
  echo '$ ls de-ruodian.cards'
  ls de-ruodian.cards
} >"$OUT/07-cards-deruodian-stale-manifest.txt" 2>&1
cat "$OUT/07-cards-deruodian-stale-manifest.txt"

echo
echo "===== 产物尺寸 ====="
file demo-cards.cards/*.png | sed 's/, [0-9]*-bit.*//'
echo "日志与产物在：$WORK"
