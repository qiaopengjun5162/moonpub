#!/usr/bin/env bash
# 真机证据 vs xhs 代码：截图比代码老，就不算证据。
#
# 2026-12-11 犯过的错：把 19:28 的截图当成 19:47 那次修复的证据，还写进了文档。
# 那次是人事后翻时间戳才发现的。这里把「翻时间戳」变成一条机械判定，因为下一次
# 不会有人记得去翻。
#
# 判据只有一条，不做解释：
#   publish-log/ 下最新截图的 mtime  vs  src/xhs*.rs 最后一次提交的提交时间
# 截图更老 → STALE，退出 1。
#
# 它不判断「哪个结论还算有效」。平台事实（发布页默认停在视频 tab、18 张上限、
# 引导弹窗会遮挡按钮）不会因为后续提交而失效；被后续提交取代的是我们的实现
# （怎么点按钮、怎么填正文、发布判据）。这条分类得人来做，脚本只报时间。
#
# 用法：
#   ./scripts/xhs-evidence.sh check --package ~/ObsidianMain/.../xhs
#   ./scripts/xhs-evidence.sh check --package <目录> --log-dir <证据子目录>
#
# 合规包通常不在本仓库内（在 Obsidian 归档里），所以本脚本不能进 `just check`：
# CI 上没有这个目录，跑了也只会是 MISSING。它属于发布前手动跑的第 0 步。
#
# 退出码：0 新鲜 / 1 过期 / 2 用法错 / 3 证据缺失
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# 会改变真机行为的源码。只有它们动过才该让证据过期——改文档、改测试夹具
# 不应该逼着人重新扫码发布一次。
CODE_PATHS=(src/xhs.rs src/xhs_ledger.rs)

PACKAGE=""
LOG_DIR="publish-log"

usage() {
  sed -n '2,26p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

mtime_of() {
  # 跨平台取 epoch 秒：macOS 用 -f %m，GNU 用 -c %Y。
  if stat -f %m "$1" 2>/dev/null; then return 0; fi
  stat -c %Y "$1" 2>/dev/null
}

fmt_time() {
  # 跨平台 epoch → 本地 ISO，避免 `date -r` / `date -d` 的方言差异把人带偏。
  local t="$1"
  if date -r "$t" '+%Y-%m-%dT%H:%M:%S' >/dev/null 2>&1; then
    date -r "$t" '+%Y-%m-%dT%H:%M:%S'
  else
    date -d "@$t" '+%Y-%m-%dT%H:%M:%S'
  fi
}

fmt_gap() {
  # 人类可读的差距，用于解释「早了多久」而不是只说「早了」。
  local secs="$1"
  local d=$((secs / 86400)) h=$(((secs % 86400) / 3600)) m=$(((secs % 3600) / 60))
  if [ "$d" -gt 0 ]; then printf '%d天%d小时' "$d" "$h"
  elif [ "$h" -gt 0 ]; then printf '%d小时%d分' "$h" "$m"
  else printf '%d分' "$m"
  fi
}

while [ $# -gt 0 ]; do
  case "$1" in
    check)
      shift
      ;;
    --package)
      PACKAGE="${2:-}"
      [ -n "$PACKAGE" ] || usage
      shift 2
      ;;
    --log-dir)
      LOG_DIR="${2:-}"
      [ -n "$LOG_DIR" ] || usage
      shift 2
      ;;
    -h | --help)
      usage
      ;;
    *)
      echo "未知参数: $1" >&2
      usage
      ;;
  esac
done

[ -n "$PACKAGE" ] || usage

# 允许相对路径与 ~，并把结尾斜杠规范掉，否则后面拼 publish-log 会出双斜杠。
case "$PACKAGE" in
  "~"*) PACKAGE="$HOME${PACKAGE#\~}" ;;
esac
[ -d "$PACKAGE" ] || {
  echo "不是目录: $PACKAGE" >&2
  exit 2
}

LOGS="$PACKAGE/$LOG_DIR"
if [ ! -d "$LOGS" ]; then
  echo "MISSING: $LOGS 不存在——没有截图，任何「已验证」都无从复核。" >&2
  exit 3
fi

# 只认截图。publish-log 里还可能有 diag 日志和 json，它们的时间不代表发布结果。
shots=()
while IFS= read -r f; do
  shots+=("$f")
done < <(find "$LOGS" -maxdepth 1 -type f \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' \) | sort)
if [ "${#shots[@]}" -eq 0 ]; then
  echo "MISSING: $LOGS 里没有截图（*.png / *.jpg）——无法证明任何一次发布发生过。" >&2
  exit 3
fi

newest=0
newest_path=""
for f in "${shots[@]}"; do
  t="$(mtime_of "$f")"
  if [ "$t" -gt "$newest" ]; then
    newest="$t"
    newest_path="$f"
  fi
done

# 代码侧取「最后一次改动任何一行 xhs 源码」的提交时间。故意从严：只改注释也算，
# 因为「只改了注释」正是最容易让人放松警惕的那种改动。
code_time="$(git log -1 --format=%ct -- "${CODE_PATHS[@]}" 2>/dev/null || echo 0)"
[ -n "$code_time" ] || code_time=0
code_head="$(git log -1 --format='%h %s' -- "${CODE_PATHS[@]}" 2>/dev/null || echo '-')"

echo "证据目录:       $LOGS"
echo "xhs 代码改动:   $(fmt_time "$code_time")  ($code_head)"
echo
for f in "${shots[@]}"; do
  t="$(mtime_of "$f")"
  if [ "$t" -ge "$code_time" ]; then
    mark="≥代码 ✓"
  else
    mark="早 $(fmt_gap $((code_time - t)))"
  fi
  printf '  %-22s %s  %s\n' "$(basename "$f")" "$(fmt_time "$t")" "$mark"
done
echo

if [ "$newest" -lt "$code_time" ]; then
  echo "STALE: 最新截图($(fmt_time "$newest")) 早于 xhs 代码最后一次改动。" >&2
  echo "       这些截图证明不了当前实现。" >&2
  echo >&2
  echo "证据之后有这些 xhs 代码改动（必须重新真机跑一遍才算数）:" >&2
  git log --format='%h %cI %s' -- "${CODE_PATHS[@]}" 2>/dev/null | while IFS= read -r line; do
    # 行格式固定为「<sha> <iso> <subject>」。不能在这里加前导缩进：`cut -d' ' -f2`
    # 会把缩进切成空字段，整行被静默跳过，列表变成空的（第一版就踩了这个）。
    iso="$(printf '%s' "$line" | cut -d' ' -f2)"
    [ -n "$iso" ] || continue
    et="$(date -j -f '%Y-%m-%dT%H:%M:%S' "${iso:0:19}" '+%s' 2>/dev/null \
          || date -d "${iso:0:19}" '+%s' 2>/dev/null || echo 0)"
    if [ "$et" -gt "$newest" ]; then
      printf '  %s\n' "$line"
    fi
  done
  exit 1
fi

echo "FRESH: 最新截图($(fmt_time "$newest")) 不早于 xhs 代码改动，证据对应当前实现。"
exit 0
