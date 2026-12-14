#!/usr/bin/env bash
# 三步链耗时复测：每步跑 3 次，逐次记录 wall time 与当时 1 分钟 load，避免拿单点当结论。
# 用法：在仓库根目录跑（下面的相对路径按根目录解析），先 cargo build 出 debug 二进制。
set -uo pipefail
BIN=../../../target/debug/moonpub
[ -x target/debug/moonpub ] || { echo "找不到 target/debug/moonpub：请在仓库根目录先 cargo build" >&2; exit 1; }
[ -f smoke/demo-cards.md ] || { echo "找不到夹具 smoke/demo-cards.md" >&2; exit 1; }
load1() { sysctl -n vm.loadavg | tr -d '{}' | awk '{print $1}'; }
total() { awk '{for(i=2;i<=NF;i++) if($i=="real"||$i=="total"){print $(i-1); exit}}'; }
# /usr/bin/time 在 stdout 被重定向时打 "0.05 real"，在 tty 上打 "... 6.026 total"，两种都认
for rep in 1 2 3; do
  d=smoke/timing4/rep$rep
  rm -rf "$d"; mkdir -p "$d"; cp smoke/demo-cards.md "$d/"
  ( cd "$d"
    T1=$(/usr/bin/time $BIN --articles . cards demo-cards.md --png 2>&1 >/dev/null | total); L1=$(load1)
    T2=$(/usr/bin/time $BIN xhs-package . --cards demo-cards.cards --out pkg --allow-terms 微信 2>&1 >/dev/null | total); L2=$(load1)
    T3=$(/usr/bin/time $BIN xhs-publish pkg --note note-01 2>&1 >/dev/null | total); L3=$(load1)
    S=$(echo "$T1 + $T2 + $T3" | bc)
    echo "rep$rep cards=${T1}s pkg=${T2}s publish=${T3}s sum=${S}s load: before=$(load1) afterCards=$L1 afterPkg=$L2 afterPub=$L3"
  )
  sleep 2
done
