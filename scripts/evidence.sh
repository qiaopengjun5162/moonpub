#!/usr/bin/env bash
# 验证证据：把「测试数 / 覆盖率」绑定到产生它们的源码，源码一改就自动过期。
#
# 借鉴 assay-research 的一个思想：claim 绑定它证明的那份代码的哈希，代码变了
# claim 自动 stale，不需要谁记得去更新。moonpub 过去把「1274 passed /
# 86.24%」手抄进 PROGRESS.md，代码改了数字还挂在那儿，回答「现在能不能上线」
# 只能临时重跑一遍。这里把数字变成机器生成、可校验的证据。
#
# 证据文件 evidence.json 提交进仓库，含：
#   source_hash    某个提交的 src/**/*.rs 清单的 SHA-256。清单取自
#                  `git ls-tree -r <ref> -- src` 的 blob 行（mode/type/oid/path），
#                  不含 Cargo.toml，发版只改版本元数据时不该让证据失效。
#                  注意它不是「源码字节的 SHA-256」：blob oid 已经是 git 的内容
#                  指纹，对它再取一次 SHA-256 只是为了让同一提交在任何机器上
#                  都能复算出同一个值。
#   tests_passed   最近一次全量 nextest 通过的测试数
#   line_coverage  最近一次 coverage.sh 的行覆盖百分比
#   recorded_at / commit  什么时候、哪次提交上录的
#
# 三道闸（check 子命令，全部机械判定、不靠模型）：
#   1. 新鲜度：被测 ref 的源码哈希 != 证据哈希 → stale，退出 1。改了代码就得重新 record。
#      默认被测 ref 是 HEAD，此时工作区里未提交的 src 改动也算 stale（证据只对
#      提交负责，不对尚未落库的代码负责）；`--at <ref>` 时两侧都从那个 ref 读。
#   2. 单调性：新证据的测试数 < 历史最高 → 拒绝（除非显式 --approve-test-drop）。
#      这是「不许悄悄删测试」的机械版，对应 assay 的 monotonicity 检查。
#   3. 下限：行覆盖 < FLOOR（默认 78，与 coverage.sh 同口径）→ 拒绝。
#
# 用法：
#   ./scripts/evidence.sh check                 # 校验现有证据，只读，不跑测试
#   ./scripts/evidence.sh check --at <ref>      # 问「那个提交（如 PR head）的源码有没有证据」
#   ./scripts/evidence.sh record                # 跑全量门禁并写入新证据
#   ./scripts/evidence.sh record --approve-test-drop "删掉的是过期的 X 测试"
#   ./scripts/evidence.sh show                  # 打印证据摘要
#
# 退出码：0 通过 / 1 证据过期或某闸失败 / 2 用法错
#        / 3 前置工具缺失，或根本无法确定被测 tree（不在 git 仓库、ref 解不开、
#          src 树里一个 .rs 都没有）——最后这档是失败关闭：没有可比的东西时，
#          不许把「两侧都哈希了个空」当成 FRESH。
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
AT=""

while [ $# -gt 0 ]; do
  case "$1" in
    check | record | show)
      if [ -n "$MODE" ]; then echo "只能给一个子命令" >&2; exit 2; fi
      MODE="$1"
      ;;
    --at)
      shift
      AT="${1:-}"
      if [ -z "$AT" ]; then
        echo "--at 需要一个 ref（如 PR head 的 sha）" >&2
        exit 2
      fi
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

# --at <ref>：把「被测对象」整体换到那个提交上——evidence.json 也从该 ref 读。
# 只换哈希一侧不够：那样是「本地的证据」去对「远端的源码」，两侧口径不同，
# 答案必然失真。发版闸要的结论是「这个 PR head 自己带着对得上的证据吗」。
if [ -n "$AT" ]; then
  if [ "$MODE" != "check" ]; then
    echo "--at 只能配 check（record 必须针对脚下这次提交）" >&2
    exit 2
  fi
  if ! git cat-file -e "${AT}^{commit}" 2>/dev/null; then
    echo "--at $AT 不是一个可解析的提交" >&2
    exit 2
  fi
  TMP_EV="$(mktemp "${TMPDIR:-/tmp}/moonpub-evidence-XXXXXX")"
  trap 'rm -f "${TMP_EV:-}"' EXIT
  if ! git show "${AT}:evidence.json" >"$TMP_EV" 2>/dev/null; then
    echo "FAIL: $AT 里没有 ${EV}，那个提交的源码没有证据" >&2
    exit 1
  fi
  EV="$TMP_EV"
fi

# 某个提交里 src/**/*.rs 的内容哈希。绑定的是「提交」而不是「我脚下的工作区」。
# 只算源码不算 Cargo.toml，因为发版 PR 只改版本元数据，那种改动不该让证据失效。
#
# 旧实现是 `find src -name '*.rs'`，两个真实失真（都是 2026-12-13 实测）：
#   1. 未跟踪文件会进来——在一个干净且 FRESH 的树上只新增一个不属于任何提交的
#      src/zz_untracked_probe.rs，check 当场变 STALE。证据声称绑定 commit，
#      却把没落库的东西算进了哈希，那个 (hash, commit) 对就从提交里重算不出来。
#   2. 它回答的是「我这个 checkout 的源码」，而 release-pr-check 要的是「这个 PR
#      head 的源码」，两者在本地分支落后于 main 时不等价（见
#      docs/RELEASE_CHECKLIST.md 第 3 步）。换成读 ref 的 tree 后，同一个提交在
#      任何机器、任何工作区状态下都得到同一个哈希。
source_hash() {
  local ref="${1:-HEAD}"
  local listing rows
  # 故意不用 local x="$(...)"：`local` 的退出码会掩盖命令替换的失败，把
  # 「读不到 tree」退化成一个空串静默往下走。
  if ! listing="$(git ls-tree -r "$ref" -- src 2>/dev/null)"; then
    echo "无法读取 $ref 的 src 树（不在 git 仓库里，或该 ref 解不开）" >&2
    exit 3
  fi
  # mode/type/oid/path 整行进哈希，所以重命名与内容变更都会变；排序保证
  # 与 git 的返回顺序无关。
  rows="$(printf '%s\n' "$listing" | awk '$2 == "blob" && $4 ~ /\.rs$/' | sort)" || true
  if [ -z "$rows" ]; then
    # 一个 .rs 都没有时继续往下，会把「空输入的 SHA-256」（e3b0c442…）当成有效
    # 哈希，两侧相同就打 FRESH —— 那是恒真判据。失败关闭，不假装通过。
    echo "$ref 的 src 树里没找到任何 .rs 文件，无法据此判定新鲜度" >&2
    exit 3
  fi
  printf '%s\n' "$rows" | shasum -a 256 | cut -d' ' -f1 | tr -d '\n'
}

# 工作区里被跟踪的 src 是否已与 HEAD 分叉（改动、新增、删除都算）。
# 返回 0 = 脏。不用 git status --porcelain，它对未跟踪文件的口径不是这里要的。
src_dirty() {
  if [ -n "$AT" ]; then
    return 1
  fi
  ! git diff --quiet HEAD -- src 2>/dev/null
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
  echo "没有 ${EV}。先跑 ./scripts/evidence.sh record" >&2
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
    # 先问「工作区是不是在骗我」：默认模式下证据只对 HEAD 负责，未提交的 src
    # 改动没有对应的测试与覆盖率，不能因为哈希是从 HEAD 算的就报 FRESH。
    if src_dirty; then
      echo "STALE: 工作区的 src/**.rs 与 HEAD 不匹配，未提交的改动没有任何证据覆盖它。" >&2
      echo "  先提交再 check；只想核对已提交状态用 --at <ref>。" >&2
      exit 1
    fi
    current="$(source_hash "${AT:-HEAD}")"
    if [ -z "$current" ]; then
      # set -e 通常已经把 source_hash 的 exit 3 带下来了；这行是防有人把它改成
      # `local x="$(source_hash)"` 那种会吞退出码的写法。
      echo "无法判定新鲜度：源码哈希为空（原因见上面的 stderr）" >&2
      exit 3
    fi
    recorded="$(field source_hash)"
    if [ "$current" != "$recorded" ]; then
      echo "STALE: ${AT:-HEAD} 的源码已变，证据是针对旧代码的。" >&2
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
      echo "FAIL: 测试数从 $peak 掉到 ${passed}，且没有豁免记录。" >&2
      echo "  删测试要用 record --approve-test-drop 写明理由。" >&2
      exit 1
    fi

    # 闸 3：覆盖率下限，口径与 coverage.sh 的 Lines 列一致。
    if [ -n "$cov" ] && awk -v c="$cov" -v f="$FLOOR" 'BEGIN { exit !(c < f) }'; then
      echo "FAIL: 行覆盖 $cov% 低于下限 $FLOOR%。" >&2
      exit 1
    fi

    echo "FRESH: 证据对应 ${AT:-HEAD} 的源码，$passed 测试通过，行覆盖 $cov%（下限 $FLOOR%）。"
    exit 0
    ;;

  record)
    for tool in cargo cargo-nextest shasum git; do
      if ! command -v "$tool" >/dev/null 2>&1; then
        echo "$tool 缺失" >&2
        exit 3
      fi
    done

    # 脏树判断必须排在跑测试之前：nextest + 覆盖率要几分钟，先把这笔算力花完
    # 再拒绝，等于让人跑到最后一步才知道要先提交。
    if src_dirty; then
      echo "FAIL: 工作区的 src/**.rs 与 HEAD 不匹配，证据只能绑定已提交的源码。" >&2
      echo "  先提交本轮 src 改动再 record（未跟踪的 .rs 不影响，它不进任何提交）。" >&2
      exit 1
    fi

    echo "== 1/3 全量测试 =="
    # 不能让它裸奔：`test_out="$(...)"` 在 set -e 下会把非零退出码直接变成脚本退出，
    # 而命令替换里的输出一个字都留不下来。2026-12-13 真撞过——一次全量测试里的 flake
    # 让 record 只留下一行 "1/3"（rc=100），没人知道是哪个测试红了。先接住、再判、再打。
    if ! test_out="$(cargo nextest run --all-features 2>&1)"; then
      printf '%s\n' "$test_out" | tail -40
      echo "FAIL: 全量测试没通过，拒绝写证据（上面是 nextest 的结尾输出）。" >&2
      exit 1
    fi
    echo "$test_out" | tail -4
    # nextest 的汇总行形如：Summary [  22.7s] 1280 tests run: 1280 passed, 0 failed
    passed="$(echo "$test_out" | grep -oE '[0-9]+ passed' | tail -1 | grep -oE '[0-9]+')"
    if [ -z "$passed" ]; then
      echo "无法从 nextest 输出解析通过数，拒绝写证据。" >&2
      exit 3
    fi

    echo "== 2/3 覆盖率 =="
    # 同一个坑的第二个位置：这条不在命令替换里，非零退出时 set -e 直接掐掉脚本，
    # 连后面那句「无法解析 Total 行」都到不了，屏幕上只剩一行 "2/3"。
    if ! cov_out="$(./scripts/coverage.sh 2>&1)"; then
      printf '%s\n' "$cov_out" | tail -40
      echo "FAIL: 覆盖率脚本没跑成，拒绝写证据（上面是它的结尾输出）。" >&2
      exit 1
    fi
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
        echo "FAIL: 测试数从 $old_peak 掉到 ${passed}。" >&2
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

    hash="$(source_hash HEAD)"
    if [ -z "$hash" ]; then
      echo "FAIL: 源码哈希为空，拒绝写证据。" >&2
      exit 3
    fi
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
    echo "  测试通过: ${passed}（峰值 ${peak}）"
    echo "  行覆盖:   $cov%"
    ./scripts/evidence.sh show
    ;;
esac
