#!/usr/bin/env bash
# 真机证据 vs xhs 代码：截图比代码老、或者某篇压根没截图，都不算证据。
#
# 2026-12-11 犯过的两个错，这条脚本各管一个：
#   ① 把 19:28 的过程截图当成 19:47 那次修复的证据。→ 比对时间。
#   ② 只看「有一张新截图」就宣布整张表有效。→ 逐篇比对。
# 第 ② 条是第一版漏掉的：note-01 重跑出新鲜截图后，note-02 的旧截图会跟着被判有效，
# 而 note-02 可能一次都没在改后的实现上跑过。判据必须落在**每一篇**上，不能落在
# 「publish-log 里最新那张」上。
#
# 判据（机械的，不做解释）：
#   逐篇：合规包里每个 note-* 目录，都要有 publish-log/<note>.<png|jpg|jpeg>，
#         且 mtime ≥ 最后一次改动 xhs 源码的提交时间。
#   note-01.diag.png 这类过程截图**不算**发布证据（名字不是 <note>.<ext> 就不算）。
#
# 它不判断「哪个结论还算有效」。平台事实（发布页默认停在视频 tab、18 张上限、
# 引导弹窗会遮挡按钮）不会因为后续提交而失效；被后续提交取代的是我们的实现
# （怎么点按钮、怎么填正文、发布判据）。这条分类得人来做，脚本只报时间与覆盖。
#
# 用法：
#   ./scripts/xhs-evidence.sh check --package ~/ObsidianMain/.../xhs
#   ./scripts/xhs-evidence.sh check --package <目录> --log-dir <证据子目录>
#   ./scripts/xhs-evidence.sh selftest        # 也接受 --selftest（与其它门禁脚本一致）
#
# 合规包通常不在本仓库内（在 Obsidian 归档里），所以 check 不能进 `just check`：
# CI 上没有这个目录，跑了也只会是 MISSING。它属于发布前手动跑的第 0 步。
# selftest 用的是临时目录，与合规包无关，所以它进了 `just check`（见 gates.toml）。
#
# 退出码：0 新鲜 / 1 过期 / 2 用法错 / 3 证据缺失
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# 会改变真机行为的源码。**用 glob 而不是硬编码清单**：新增 src/xhs_*.rs 模块时，
# 硬编码清单不会报错，只会静默漏掉，于是新模块改完证据永不失效。
# 这是「声明 ≠ 约束」的又一次复现，所以把清单本身也交出去给 git 算。
CODE_GLOB='src/xhs*.rs'

PACKAGE=""
LOG_DIR="publish-log"

usage() {
  # 故意用 here-doc 而不是 `sed -n '2,26p' 自己`：把用法绑在文件行号上，
  # 改一次文件头就会静默截断用法（第一版就是这么坏的）。
  cat >&2 <<'USAGE'
用法:
  xhs-evidence.sh check --package <合规包目录> [--log-dir <证据子目录>]
  xhs-evidence.sh selftest | --selftest

退出码: 0 新鲜 / 1 过期 / 2 用法错 / 3 证据缺失
USAGE
  exit 2
}

mtime_of() {
  # 跨平台取 epoch 秒。**顺序很重要**：GNU 的 `stat -f %m` 不是取修改时间，
  # 而是打印文件系统信息（多于一行的文本），且退出码是 0。第一版先试 BSD 写法，
  # 结果这台 Mac 上全绿、Ubuntu runner 上把「File: … Blocks: …」当成时间戳，
  # `[ "$t" -ge "$code_time" ]` 直接报 integer expected。
  # 所以先试 GNU 的 -c %Y，只在它不是纯数字时才回退 BSD 的 -f %m。
  local t
  t="$(stat -c %Y "$1" 2>/dev/null || true)"
  case "$t" in
    '' | *[!0-9]*) t="$(stat -f %m "$1" 2>/dev/null || true)" ;;
  esac
  case "$t" in
    '' | *[!0-9]*)
      echo "无法读取 mtime: $1（得到: $t）" >&2
      return 1
      ;;
  esac
  printf '%s' "$t"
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

is_publish_shot() {
  # `note-01.png` 是发布结果；`note-01.diag.png` 是过程截图，不算。
  [[ "$(basename "$1")" =~ ^note-[0-9]+\.(png|jpg|jpeg)$ ]]
}

# 判定核心。参数显式传入（尤其 code_time），是为了能自测：自测不该伪造一个 git 仓库。
# 输出报告到 stdout，结论与解释到 stderr；返回 0/1/3。
evaluate() {
  local package="$1" log_dir="$2" code_time="$3"
  local logs="$package/$log_dir"

  if [ ! -d "$logs" ]; then
    echo "MISSING: $logs 不存在——没有截图，任何「已验证」都无从复核。" >&2
    return 3
  fi

  local shots=()
  local f
  while IFS= read -r f; do
    shots+=("$f")
  done < <(find "$logs" -maxdepth 1 -type f \( -iname '*.png' -o -iname '*.jpg' -o -iname '*.jpeg' \) | sort)
  if [ "${#shots[@]}" -eq 0 ]; then
    echo "MISSING: $logs 里没有截图（*.png / *.jpg）——无法证明任何一次发布发生过。" >&2
    return 3
  fi

  local notes=()
  local d
  while IFS= read -r d; do
    notes+=("$(basename "$d")")
  done < <(find "$package" -maxdepth 1 -mindepth 1 -type d -name 'note-*' | sort)
  if [ "${#notes[@]}" -eq 0 ]; then
    echo "MISSING: $package 里没有 note-* 目录——没有篇目就没有可核对的对象。" >&2
    return 3
  fi

  echo "证据目录:       $logs"
  echo "xhs 代码改动:   $(fmt_time "$code_time")  ($(git log -1 --format='%h %s' -- "$CODE_GLOB" 2>/dev/null || echo '-'))"
  echo

  local t base
  for f in "${shots[@]}"; do
    t="$(mtime_of "$f")"
    if ! is_publish_shot "$f"; then
      printf '  %-22s %s  %s\n' "$(basename "$f")" "$(fmt_time "$t")" "过程截图（不算发布证据）"
      continue
    fi
    if [ "$t" -ge "$code_time" ]; then
      printf '  %-22s %s  %s\n' "$(basename "$f")" "$(fmt_time "$t")" "≥代码 ✓"
    else
      printf '  %-22s %s  %s\n' "$(basename "$f")" "$(fmt_time "$t")" "早 $(fmt_gap $((code_time - t)))"
    fi
  done
  echo

  # 逐篇核对。这是本次修复的重点：结论落在每一篇上，不落在「最新那张」上。
  local missing=0 stale=0 stale_from=0
  local shot m
  echo "逐篇核对:"
  for m in "${notes[@]}"; do
    shot=""
    local ext
    for ext in png jpg jpeg; do
      if [ -f "$logs/$m.$ext" ]; then
        shot="$logs/$m.$ext"
        break
      fi
    done
    if [ -z "$shot" ]; then
      printf '  %-10s %s\n' "$m" "✗ 没有发布截图（需要 $LOG_DIR/$m.png）"
      missing=$((missing + 1))
      continue
    fi
    t="$(mtime_of "$shot")"
    if [ "$t" -ge "$code_time" ]; then
      printf '  %-10s %-18s %s  %s\n' "$m" "$(basename "$shot")" "$(fmt_time "$t")" "✓"
    else
      printf '  %-10s %-18s %s  %s\n' "$m" "$(basename "$shot")" "$(fmt_time "$t")" "✗ 早 $(fmt_gap $((code_time - t)))"
      stale=$((stale + 1))
      if [ "$stale_from" -eq 0 ] || [ "$t" -lt "$stale_from" ]; then
        stale_from="$t"
      fi
    fi
  done
  echo

  if [ "$missing" -gt 0 ]; then
    echo "MISSING: $missing 篇没有自己的发布截图——「整体有一张新的」不能替它们作证。" >&2
    return 3
  fi
  if [ "$stale" -gt 0 ]; then
    echo "STALE: $stale 篇的截图早于 xhs 代码最后一次改动，这些截图证明不了当前实现。" >&2
    echo >&2
    echo "证据之后有这些 xhs 代码改动（必须重新真机跑一遍才算数）:" >&2
    git log --format='%h %cI %s' -- "$CODE_GLOB" 2>/dev/null | while IFS= read -r line; do
      # 行格式固定为「<sha> <iso> <subject>」。不能在这里加前导缩进：`cut -d' ' -f2`
      # 会把缩进切成空字段，整行被静默跳过，列表变成空的（第一版就踩了这个）。
      local iso et
      iso="$(printf '%s' "$line" | cut -d' ' -f2)"
      [ -n "$iso" ] || continue
      et="$(date -j -f '%Y-%m-%dT%H:%M:%S' "${iso:0:19}" '+%s' 2>/dev/null \
            || date -d "${iso:0:19}" '+%s' 2>/dev/null || echo 0)"
      if [ "$et" -gt "$stale_from" ]; then
        printf '  %s\n' "$line"
      fi
    done
    return 1
  fi

  echo "FRESH: 每篇的截图都不早于 xhs 代码改动，证据对应当前实现。"
  return 0
}

# ---------------------------------------------------------------- selftest
# 自测造的是临时合规包 + 显式 code_time，不碰真机、不碰 Obsidian。
# 期望值写死，跑不对就红——否则「脚本会报错」这件事本身也只是声明。
selftest() {
  local tmp
  tmp="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$tmp'" EXIT

  local pass=0 fail=0
  local code_time=2000000000 # 2033-05-18，比下面所有 fixture 都新
  local old_stamp=202612111945.57  # 早于 code_time
  local new_stamp=203401010000.00  # 晚于 code_time

  # mk_pkg <dir> <note 名...>：建 note-* 目录
  mk_pkg() {
    local dir="$1"
    shift
    mkdir -p "$dir/publish-log"
    local n
    for n in "$@"; do mkdir -p "$dir/$n"; done
  }
  # mk_shot <path> <stamp>
  mk_shot() {
    printf 'x' >"$1"
    touch -t "$2" "$1"
  }

  # run_case <描述> <期望退出码> <必须出现的字样|-> <package> <log_dir>
  run_case() {
    local desc="$1" want="$2" needle="$3" pkg="$4" logdir="$5"
    local out got=0
    out="$(evaluate "$pkg" "$logdir" "$code_time" 2>&1)" || got=$?
    if [ "$got" -ne "$want" ]; then
      printf '  ✗ %s：期望 exit %s，实际 exit %s\n' "$desc" "$want" "$got"
      printf '%s\n' "$out" | sed 's/^/      /'
      fail=$((fail + 1))
      return
    fi
    if [ "$needle" != "-" ] && ! printf '%s' "$out" | grep -q -- "$needle"; then
      printf '  ✗ %s：exit %s 对了，但输出里没有「%s」\n' "$desc" "$want" "$needle"
      printf '%s\n' "$out" | sed 's/^/      /'
      fail=$((fail + 1))
      return
    fi
    printf '  ✓ %s (exit %s)\n' "$desc" "$want"
    pass=$((pass + 1))
  }

  echo "xhs-evidence selftest"

  # 1) 两篇都有新鲜截图 → FRESH
  local p="$tmp/fresh"
  mk_pkg "$p" note-01 note-02
  mk_shot "$p/publish-log/note-01.png" "$new_stamp"
  mk_shot "$p/publish-log/note-02.png" "$new_stamp"
  # 显式钉住跨平台读时间这件事本身：上一版在 macOS 绿、Ubuntu 红，
  # 因为 GNU stat 的 -f 语义完全不同。断言「读出来必须是纯数字」。
  local mt=""
  mt="$(mtime_of "$p/publish-log/note-01.png")" || true
  case "$mt" in
    '' | *[!0-9]*)
      printf '  ✗ mtime_of 必须返回 epoch 纯数字，实际得到: %s\n' "$mt"
      fail=$((fail + 1))
      ;;
    *) printf '  ✓ mtime_of 返回纯数字 (%s)\n' "$mt" ;;
  esac
  run_case "两篇都新鲜" 0 "FRESH" "$p" publish-log

  # 2) 一篇过期 → STALE，且必须点名那一篇（不能只说「有过期」）
  p="$tmp/stale"
  mk_pkg "$p" note-01 note-02
  mk_shot "$p/publish-log/note-01.png" "$new_stamp"
  mk_shot "$p/publish-log/note-02.png" "$old_stamp"
  run_case "只有 note-02 过期" 1 "note-02" "$p" publish-log

  # 3) 核心回归：note-01 新鲜，note-02 压根没截图 → 不能因为「有一张新的」就 FRESH
  p="$tmp/no-shot"
  mk_pkg "$p" note-01 note-02
  mk_shot "$p/publish-log/note-01.png" "$new_stamp"
  run_case "note-02 没有截图（旧版此处会误判 FRESH）" 3 "note-02" "$p" publish-log

  # 4) 只有过程截图不算：note-02.diag.png 不能顶替 note-02.png
  p="$tmp/diag-only"
  mk_pkg "$p" note-01 note-02
  mk_shot "$p/publish-log/note-01.png" "$new_stamp"
  mk_shot "$p/publish-log/note-02.diag.png" "$new_stamp"
  run_case "note-02 只有 diag 过程截图" 3 "note-02" "$p" publish-log

  # 5) publish-log 目录不在 → 3
  p="$tmp/no-logdir"
  mkdir -p "$p/note-01"
  run_case "没有 publish-log 目录" 3 "MISSING" "$p" publish-log

  # 6) publish-log 空 → 3
  p="$tmp/empty-log"
  mk_pkg "$p" note-01
  run_case "publish-log 是空的" 3 "MISSING" "$p" publish-log

  echo
  if [ "$fail" -gt 0 ]; then
    echo "SELFTEST FAILED: $pass 通过 / $fail 失败" >&2
    exit 1
  fi
  echo "SELFTEST OK: $pass 场景全过"
}

# ---------------------------------------------------------------- 入口
MODE=""
while [ $# -gt 0 ]; do
  case "$1" in
    check)
      MODE="check"
      shift
      ;;
    selftest | --selftest)
      MODE="selftest"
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

case "$MODE" in
  selftest)
    selftest
    exit 0
    ;;
  check) ;;
  *) usage ;;
esac

[ -n "$PACKAGE" ] || usage

# 允许相对路径与 ~，并把结尾斜杠规范掉，否则后面拼 publish-log 会出双斜杠。
case "$PACKAGE" in
  "~"*) PACKAGE="$HOME${PACKAGE#\~}" ;;
esac
PACKAGE="${PACKAGE%/}"
[ -d "$PACKAGE" ] || {
  echo "不是目录: $PACKAGE" >&2
  exit 2
}

# 代码覆盖面先自证：glob 一个文件都没匹配到，说明目录结构变了，此时任何
# 「FRESH」都是假的（code_time 会是 0，所有截图都「不早于」0）。
code_files="$(git ls-files -- "$CODE_GLOB" 2>/dev/null || true)"
if [ -z "$code_files" ]; then
  echo "用法错: git ls-files '$CODE_GLOB' 一个文件都没匹配到，无法确定代码时间。" >&2
  exit 2
fi
echo "代码覆盖范围:   $(printf '%s ' $code_files)(glob '$CODE_GLOB')"

# 代码侧取「最后一次改动任何一行 xhs 源码」的提交时间。故意从严：只改注释也算，
# 因为「只改了注释」正是最容易让人放松警惕的那种改动。
code_time="$(git log -1 --format=%ct -- "$CODE_GLOB" 2>/dev/null || echo 0)"
[ -n "$code_time" ] || code_time=0

got=0
evaluate "$PACKAGE" "$LOG_DIR" "$code_time" || got=$?
exit "$got"
