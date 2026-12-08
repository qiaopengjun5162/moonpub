#!/usr/bin/env bash
# 验证证据：把「测试数 / 覆盖率」绑定到产生它们的源码，源码一改就自动过期。
#
# 借鉴 assay-research 的一个思想：claim 绑定它证明的那份代码的哈希，代码变了
# claim 自动 stale，不需要谁记得去更新。moonpub 过去把「1274 passed /
# 86.24%」手抄进 PROGRESS.md，代码改了数字还挂在那儿，回答「现在能不能上线」
# 只能临时重跑一遍。这里把数字变成机器生成、可校验的证据。
#
# 证据文件 evidence.json 提交进仓库，含：
#   source_hash    src/**/*.rs 内容的 SHA-256（不含 Cargo.toml，发版只改版本
#                  元数据时不该让证据失效）
#   tests_passed   最近一次全量 nextest 通过的测试数
#   line_coverage  最近一次 coverage.sh 的行覆盖百分比
#   recorded_at / commit  什么时候、哪次提交上录的
#
# 三道闸（check 子命令，全部机械判定、不靠模型）：
#   1. 新鲜度：当前源码哈希 != 证据哈希 → stale，退出 1。改了代码就得重新 record。
#   2. 单调性：新证据的测试数 < 历史最高 → 拒绝（除非显式 --approve-test-drop）。
#      这是「不许悄悄删测试」的机械版，对应 assay 的 monotonicity 检查。
#   3. 下限：行覆盖 < FLOOR（默认 78，与 coverage.sh 同口径）→ 拒绝。
#
# 用法：
#   ./scripts/evidence.sh check                 # 校验现有证据，只读，不跑测试
#   ./scripts/evidence.sh record                # 跑全量门禁并写入新证据
#   ./scripts/evidence.sh record --approve-test-drop "删掉的是过期的 X 测试"
#   ./scripts/evidence.sh show                  # 打印证据摘要
#
# 退出码：0 通过 / 1 证据过期或某闸失败 / 2 用法错 / 3 前置工具缺失
set -euo pipefail

# MOONPUB_EVIDENCE_ROOT 是测试接缝：让契约测试在临时目录里跑三道闸，
# 不碰仓库里真实的 src/ 和 evidence.json。正常使用时不需要设置。
ROOT="${MOONPUB_EVIDENCE_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
cd "$ROOT"

EV="evidence.json"
FLOOR="${COVERAGE_FLOOR:-78}"
MODE=""
APPROVE_DROP=""
DROP_REASON=""

while [ $# -gt 0 ]; do
  case "$1" in
    check | record | show)
      if [ -n "$MODE" ]; then echo "只能给一个子命令" >&2; exit 2; fi
      MODE="$1"
      ;;
    --approve-test-drop)
      shift
      APPROVE_DROP="1"
      DROP_REASON="${1:-}"
      if [ -z "$DROP_REASON" ]; then
        echo "--approve-test-drop 必须写明理由" >&2
        exit 2
      fi
      ;;
    -h | --help)
      sed -n '2,/^set -euo pipefail/p' "${BASH_SOURCE[0]}" | sed '$d' | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "unknown option: $1" >&2
      exit 2
      ;;
  esac
  shift
done

MODE="${MODE:-check}"

# src/**/*.rs 的内容哈希。排序保证与文件系统顺序无关；只算源码不算
# Cargo.toml，因为发版 PR 只改版本元数据，那种改动不该让证据失效。
source_hash() {
  find src -name '*.rs' -type f -print0 \
    | sort -z \
    | xargs -0 shasum -a 256 \
    | shasum -a 256 \
    | cut -d' ' -f1 | tr -d '\n'
}

field() {
  # 从 evidence.json 取一个数字/字符串字段，不引 jq 依赖。
  # 键由脚本自己写，格式固定，这里只做最简单的单行匹配。
  # 找不到（首次录制还没有文件）返回空串，绝不能让 grep 的退出码在 set -e 下
  # 把整个脚本带走——第一次 record 正是文件还不存在的时候。
  local key="$1"
  if [ ! -f "$EV" ]; then
    return 0
  fi
  local got
  # 字符串值里允许冒号（recorded_at 是 ISO 时间戳），只把双引号和逗号当终点。
  # grep 会带上开头的引号，用 tr 统一删掉；sed 只负责砍掉 "key": 前缀。
  got="$(grep -o "\"${key}\"[[:space:]]*:[[:space:]]*\"\{0,1\}[^\",}]*" "$EV" 2>/dev/null \
    | head -1 \
    | sed -E "s/^[^\"]*\"[^\"]*\"[[:space:]]*:[[:space:]]*//" \
    | tr -d '"')" || true
  printf '%s' "$got"
}

if [ "$MODE" != "record" ] && [ ! -f "$EV" ]; then
  echo "没有 $EV。先跑 ./scripts/evidence.sh record" >&2
  exit 1
fi

case "$MODE" in
  show)
    echo "证据记录：$EV"
    echo "  源码哈希:   $(field source_hash)"
    echo "  测试通过:   $(field tests_passed)"
    echo "  行覆盖:     $(field line_coverage)%"
    echo "  历史峰值:   $(field peak_tests)"
    echo "  提交:       $(field commit)"
    echo "  录制时间:   $(field recorded_at)"
    if [ -n "$(field drop_reason)" ]; then
      echo "  降测试豁免: $(field drop_reason)"
    fi
    exit 0
    ;;

  check)
    current="$(source_hash)"
    recorded="$(field source_hash)"
    if [ "$current" != "$recorded" ]; then
      echo "STALE: 源码已变，证据是针对旧代码的。" >&2
      echo "  当前:   $current" >&2
      echo "  证据:   $recorded" >&2
      echo "  跑 ./scripts/evidence.sh record 重录证据。" >&2
      exit 1
    fi

    peak="$(field peak_tests)"
    passed="$(field tests_passed)"
    cov="$(field line_coverage)"

    # 闸 2：当前记录里的测试数不得低于峰值。record 时已挡过，这里再挡一次，
    # 防止有人手改 evidence.json 把数字改小。
    if [ -n "$peak" ] && [ -n "$passed" ] && [ "$passed" -lt "$peak" ]; then
      echo "FAIL: 测试数从 $peak 掉到 $passed，且没有豁免记录。" >&2
      echo "  删测试要用 record --approve-test-drop 写明理由。" >&2
      exit 1
    fi

    # 闸 3：覆盖率下限，口径与 coverage.sh 的 Lines 列一致。
    if [ -n "$cov" ] && awk -v c="$cov" -v f="$FLOOR" 'BEGIN { exit !(c < f) }'; then
      echo "FAIL: 行覆盖 $cov% 低于下限 $FLOOR%。" >&2
      exit 1
    fi

    echo "FRESH: 证据对应当前源码，$passed 测试通过，行覆盖 $cov%（下限 $FLOOR%）。"
    exit 0
    ;;

  record)
    for tool in cargo cargo-nextest shasum; do
      if ! command -v "$tool" >/dev/null 2>&1; then
        echo "$tool 缺失" >&2
        exit 3
      fi
    done

    echo "== 1/3 全量测试 =="
    test_out="$(cargo nextest run --all-features 2>&1)"
    echo "$test_out" | tail -4
    # nextest 的汇总行形如：Summary [  22.7s] 1280 tests run: 1280 passed, 0 failed
    passed="$(echo "$test_out" | grep -oE '[0-9]+ passed' | tail -1 | grep -oE '[0-9]+')"
    if [ -z "$passed" ]; then
      echo "无法从 nextest 输出解析通过数，拒绝写证据。" >&2
      exit 3
    fi

    echo "== 2/3 覆盖率 =="
    ./scripts/coverage.sh >/dev/null 2>&1
    # llvm-cov 一行给 Regions / Functions / Lines 三列百分比，门禁只认 Lines。
    # TOTAL 行按空白切：字段 10 是 Lines（4=Regions, 7=Functions, 10=Lines）。
    cov="$(./scripts/coverage.sh --report 2>&1 | awk '/^TOTAL[[:space:]]/ {print $10}' | tr -d '%')"
    if [ -z "$cov" ]; then
      echo "无法从覆盖率报告解析 Total 行，拒绝写证据。" >&2
      exit 3
    fi

    # 闸 2：单调性。峰值取「旧峰值」与「本次通过数」的较大者；本次低于旧峰值
    # 而没有豁免就拒绝写入。
    old_peak="$(field peak_tests)"
    peak="$passed"
    if [ -n "$old_peak" ] && [ "$old_peak" -gt "$peak" ]; then
      if [ "$APPROVE_DROP" != "1" ]; then
        echo "FAIL: 测试数从 $old_peak 掉到 $passed。" >&2
        echo "  若确属清理过期测试，用 --approve-test-drop 写明理由重跑。" >&2
        exit 1
      fi
      peak="$old_peak"
    fi

    # 闸 3：覆盖率下限。
    if awk -v c="$cov" -v f="$FLOOR" 'BEGIN { exit !(c < f) }'; then
      echo "FAIL: 行覆盖 $cov% 低于下限 $FLOOR%，拒绝写证据。" >&2
      exit 1
    fi

    hash="$(source_hash)"
    now="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
    commit="$(git rev-parse --short HEAD)"

    # 先写临时文件再原子替换：中途失败不能留下半份证据。
    tmp="${EV}.tmp.$$"
    {
      echo '{'
      echo "  \"schema\": 1,"
      echo "  \"source_hash\": \"$hash\","
      echo "  \"tests_passed\": $passed,"
      echo "  \"peak_tests\": $peak,"
      echo "  \"line_coverage\": $cov,"
      echo "  \"floor\": $FLOOR,"
      echo "  \"recorded_at\": \"$now\","
      echo "  \"commit\": \"$commit\","
      echo "  \"drop_reason\": \"$DROP_REASON\""
      echo '}'
    } > "$tmp"
    mv "$tmp" "$EV"

    echo "== 3/3 已写入 $EV =="
    echo "  源码哈希: $hash"
    echo "  测试通过: $passed（峰值 $peak）"
    echo "  行覆盖:   $cov%"
    ./scripts/evidence.sh show
    ;;
esac
