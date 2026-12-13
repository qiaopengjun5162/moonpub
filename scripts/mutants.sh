#!/usr/bin/env bash
# 变异测试：往源码里注入微小故障，看测试集能不能抓住。
#
# 覆盖率回答「这行代码被执行过吗」，变异测试回答「这行代码改错了会有人发现吗」。
# 两者差得很远：一个断言写成 `assert!(true)` 也能把行覆盖率刷到 100%，但把被它
# 「覆盖」的那行代码取反，测试照样全绿——这就是假覆盖。变异测试专治这个：
# 它把 `==` 改成 `!=`、把 `+` 改成 `-`、把返回值换成 `String::new()`，然后跑一遍
# 测试。测试红了叫「抓住」，绿着叫「存活」，存活即意味着那段逻辑没有任何测试在管。
#
# 为什么要挑范围（实测数字，2026-11-29 本机）：
#   每个变异体 = 一次重编译 + 一次全量测试，约 100 秒（构建占大头，链接 8 个测试
#   二进制）。全项目约 4200 个变异体 → 100 小时以上。而且并行会把这台机器打满，
#   wall time 基本等于串行，加 -j 不会变快。
#   所以默认只测「这次改动的行」（--in-diff），一次几十个、一小时量级；
#   要更快就用 --lib（只跑单元测试，测试阶段从 30 秒降到 4 秒）。
#   全量用 --all，那是季度盘点级别的投入，绝不要放进日常流程。
#
# 用法：
#   ./scripts/mutants.sh                     # 只测相对 origin/main 改动的行
#   ./scripts/mutants.sh --base HEAD~3       # 指定比较基点
#   ./scripts/mutants.sh --module cover      # 只测某个模块（src/cover*）
#   ./scripts/mutants.sh --list --module theme   # 只列出变异体，不跑
#   ./scripts/mutants.sh --all               # 全量（100 小时以上，别轻易按）
#   ./scripts/mutants.sh --lib --module cover    # 快速档：只跑单元测试
#   ./scripts/mutants.sh --shard 0/4         # 只跑第 0 片（编号从 0 开始！）
#   ./scripts/mutants.sh --max-mutants 20    # 超过 20 个就按周号自动分片
#   ./scripts/mutants.sh --install           # 版本不符时先装（CI 用）
#
# 退出码：0 全被抓住 / 1 有存活（要看） / 2 用法错 / 3 工具版本不符 /
#         4 没有可测的改动 / 5 工具自身失败
set -euo pipefail

# 升级时同步改这里。变异测试的结论依赖工具版本，不同版本的变异算子不一样，
# 不钉死就会出现「上次 12 个存活、这次 20 个」却分不清是代码退步还是算子变了。
PINNED_MUTANTS="27.1.0"

MODE="changed"
BASE="origin/main"
MODULE=""
INSTALL=0
LIST_ONLY=0
TEST_SCOPE="full"
SHARD=""
MAX_MUTANTS=0
JOBS="$(sysctl -n hw.ncpu 2>/dev/null || nproc 2>/dev/null || echo 4)"
TIMEOUT_MULTIPLIER=""

while [ $# -gt 0 ]; do
  case "$1" in
    --changed) MODE="changed" ;;
    --all) MODE="all" ;;
    --base) BASE="${2:?--base 需要参数}"; shift ;;
    --module) MODULE="${2:?--module 需要参数}"; MODULE="${MODULE#src/}"; MODULE="${MODULE%.rs}"; shift ;;
    --list) LIST_ONLY=1 ;;
    --lib) TEST_SCOPE="lib" ;;
    --shard) SHARD="${2:?--shard 需要 K/N}"; shift ;;
    --max-mutants) MAX_MUTANTS="${2:?--max-mutants 需要数字}"; shift ;;
    --jobs|-j) JOBS="${2:?--jobs 需要参数}"; shift ;;
    --timeout-multiplier) TIMEOUT_MULTIPLIER="${2:?需要参数}"; shift ;;
    --install) INSTALL=1 ;;
    -h|--help) sed -n '2,24p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

# 每个 job 都是一个独立 cargo 进程（各自重编译 + 跑全量测试），给太多会互相拖垮：
# 实测 8 路并行时单条慢测试从 6 秒涨到 22 秒，超时阈值直接被顶穿，把「测试抓住
# 了变异体」误报成 Timeout。4 路是这台机器上的实测拐点。
if [ "$JOBS" -gt 4 ]; then
  JOBS=4
fi

# 外部 CARGO_TARGET_DIR + 并行 = 假阴性，而且是「门禁自己算错」那一种。
# copy 模式给每个变异体 reflink 一份源码树，但产物全写进同一个 target dir：job A 刚
# 编出的 moonpub 比 job B 刚改写的源文件更新，cargo 按 mtime 判 fresh，直接跳过重
# 编译——变异根本没进二进制，跑的是别的 job 留下的旧产物，结论却被记成「存活」。
# 2026-12-13 实测：那一轮 54 份日志只有 15 份真的重编译，12 条「存活」里 8 条是假的。
# 单条 MISSED 可不可信，看它自己的日志里有没有 `Compiling <crate>`；理由见
# docs/ENGINEERING_LESSONS_ZH.md 「变异测试报的『存活』可能是门禁自己的假阴性」。
if [ -n "${CARGO_TARGET_DIR:-}" ] && [ "$JOBS" -gt 1 ]; then
  echo "检测到外部 CARGO_TARGET_DIR：并行 job 共享同一份产物会让变异体跳过重编译（假阴性），JOBS 由 $JOBS 降到 1" >&2
  JOBS=1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# --- 工具与前置 ---------------------------------------------------------------
# 注意：cargo-mutants 是 cargo 子命令，`cargo-mutants --version` 会以「不认识
# --version」退出 1，必须走 `cargo mutants --version`。第一版脚本在这里直接
# 调用，配合 set -e 表现为「什么都不打印就退出 1」。
current=""
if command -v cargo-mutants >/dev/null 2>&1; then
  current="$(cargo mutants --version 2>/dev/null | awk '{print $2}' || true)"
fi
if [ "$current" != "$PINNED_MUTANTS" ]; then
  echo "cargo-mutants 版本不符：期望 ${PINNED_MUTANTS}，当前 ${current:-未安装}" >&2
  if [ "$INSTALL" -eq 1 ]; then
    echo "正在安装 cargo-mutants ${PINNED_MUTANTS}（需编译，约 3-6 分钟）…" >&2
    cargo install cargo-mutants --locked --version "$PINNED_MUTANTS" --force
    current="$(cargo mutants --version | awk '{print $2}')"
  else
    echo "请先运行：" >&2
    echo "  cargo install cargo-mutants --locked --version ${PINNED_MUTANTS} --force" >&2
    echo "或者加 --install 让本脚本代劳。" >&2
    exit 3
  fi
fi

# 项目约定用 nextest（见 AGENTS.md），不是 cargo test。
if ! command -v cargo-nextest >/dev/null 2>&1 && ! cargo nextest --version >/dev/null 2>&1; then
  echo "缺 cargo-nextest：cargo install cargo-nextest --locked" >&2
  exit 3
fi

echo "cargo-mutants ${current}"

# --- 组装参数 -----------------------------------------------------------------
args=(--test-tool nextest --jobs "$JOBS")
# 超时口径放在 .cargo/mutants.toml 里（multiplier + 下限两个旋钮一起看才有意义），
# 命令行只在显式指定时覆盖，免得配置文件里的设置变成没人读的死配置。
if [ -n "$TIMEOUT_MULTIPLIER" ]; then
  args+=(--timeout-multiplier "$TIMEOUT_MULTIPLIER")
fi

# 模块先校验，越界了立刻报——别让它跑到「没有改动」那一步才退出，
# 那样用户看到的是「没什么可测」，完全掩盖了「你模块名打错了」。
if [ -n "$MODULE" ]; then
  if [ ! -e "src/${MODULE}.rs" ] && [ ! -d "src/${MODULE}" ]; then
    echo "找不到模块 src/${MODULE}.rs 或 src/${MODULE}/" >&2
    exit 2
  fi
  echo "范围：src/${MODULE}"
  args+=(--file "src/${MODULE}.rs")
  # 目录形式的模块（cover/、markdown/、protocol/）要一起带上子文件。
  if [ -d "src/${MODULE}" ]; then
    args+=(--file "src/${MODULE}/**/*.rs")
  fi
fi

case "$MODE" in
  all)
    echo "模式：全量（约 4200 个变异体，实测每个约 100 秒 → 100 小时以上）"
    ;;
  changed)
    # 指定了模块就以模块为范围：此时再按改动行过滤，只会得到「模块里什么都没改」
    # 这种和用户意图无关的结果。
    if [ -n "$MODULE" ]; then
      echo "模式：模块"
    else
      if ! git rev-parse --verify --quiet "$BASE" >/dev/null; then
        echo "基点 \`$BASE\` 不存在；先 git fetch，或用 --base <ref> 指定。" >&2
        exit 2
      fi
      # 不用 `mktemp -t name`：GNU coreutils 的 -t 要求模板里至少有 3 个 X，
      # 写成 `-t moonpub-mutants-diff` 在 ubuntu runner 上直接报
      # 「too few X's in template」——macOS 的 BSD 版则照常工作，本地测不出来。
      diff_file="$(mktemp "${TMPDIR:-/tmp}/moonpub-mutants-diff.XXXXXX")"
      trap 'rm -f "$diff_file"' EXIT
      git diff --no-color --unified=0 "$BASE" HEAD -- 'src/*.rs' 'src/**/*.rs' >"$diff_file"
      if [ ! -s "$diff_file" ]; then
        echo "相对 $BASE 没有 src 代码改动，没有可测的变异体。" >&2
        exit 4
      fi
      changed_lines="$(grep -c '^@@' "$diff_file" || true)"
      echo "模式：改动行（$BASE..HEAD，$changed_lines 个改动块）"
      args+=(--in-diff "$diff_file")
    fi
    ;;
esac

# `--lib` 只构建并运行 lib 单测。实测：测试阶段从 30-60 秒降到 4 秒，但构建仍要
# 60-90 秒，所以整体只快约 20%，不是「快一半」。代价是**只有集成测试能抓住的
# 变异体会存活**，所以快速档适合改完逻辑立刻自查，不能当成「这条门禁通过了」。
test_args=()
if [ "$TEST_SCOPE" = "lib" ]; then
  echo "测试范围：只跑单元测试（--lib，快但漏集成测试）"
  test_args=(--lib)
fi

if [ "$LIST_ONLY" -eq 1 ]; then
  cargo mutants "${args[@]}" --list
  exit 0
fi

# --- 跑 -----------------------------------------------------------------------
# 先说清楚要花多久：每个变异体 = 一次重编译 + 一次全量测试，实测约 100 秒/个，
# 而且并行会把这台机器打满，wall time 约等于串行。不预先报数字，用户只会以为
# 命令卡死然后 Ctrl-C。
mutant_count="$(cargo mutants "${args[@]}" --list 2>/dev/null | grep -c '^src/' || true)"
if [ "${mutant_count:-0}" -eq 0 ]; then
  echo "这个范围里没有可测的变异体。" >&2
  exit 4
fi
# 每个约 100 秒（构建占大头），--lib 只省测试阶段那 30 秒。
seconds_each=100
if [ "$TEST_SCOPE" = "lib" ]; then
  seconds_each=80
fi
# 单片上限：超过就按周号切一片。这一步是为了让「每周定时跑」的成本可预测——
# 一周的改动可能是 40 个变异体，也可能是 400 个，不设上限的定时任务迟早超时。
if [ -z "$SHARD" ] && [ "$MAX_MUTANTS" -gt 0 ] && [ "$mutant_count" -gt "$MAX_MUTANTS" ]; then
  shards=$(( (mutant_count + MAX_MUTANTS - 1) / MAX_MUTANTS ))
  # 分片编号从 0 开始：`--shard N/N` 是空片，`1/4` 会漏掉第一片（实测过）。
  shard=$(( $(date +%V | sed 's/^0//') % shards ))
  SHARD="${shard}/${shards}"
  echo "变异体 ${mutant_count} 个 > 单片上限 ${MAX_MUTANTS}，本次只跑分片 ${SHARD}（按周号轮换）"
  # 预估要按「这一片实际要跑几个」算，不能拿总数算——否则会报出几倍于实际的时长。
  mutant_count=$(( (mutant_count + shards - 1) / shards ))
fi
if [ -n "$SHARD" ]; then
  args+=(--shard "$SHARD")
fi

per_minute=$(( (mutant_count * seconds_each + 59) / 60 ))
echo "变异体 ${mutant_count} 个，预计 ${per_minute} 分钟左右（首次跑要额外几分钟构建依赖；要中途停：Ctrl-C）"

# 测试范围参数必须放在 `--` 之后，且只在这一步追加：`--list` 不接受测试参数。
if [ ${#test_args[@]} -gt 0 ]; then
  args+=(-- "${test_args[@]}")
fi

# cargo-mutants 把结论写在 mutants.out/：caught.txt / missed.txt / timeout.txt /
# unviable.txt。用文件判断而不是退出码——它的退出码语义改过，文件才是契约。
rm -rf mutants.out
set +e
cargo mutants "${args[@]}"
tool_status=$?
set -e

if [ ! -d mutants.out ]; then
  echo "cargo-mutants 没有产出报告（退出码 $tool_status），先看它自己的报错。" >&2
  exit 5
fi

count() { [ -f "mutants.out/$1" ] && wc -l <"mutants.out/$1" | tr -d ' ' || echo 0; }
caught="$(count caught.txt)"
missed="$(count missed.txt)"
timed_out="$(count timeout.txt)"
unviable="$(count unviable.txt)"

echo
echo "抓住 $caught / 存活 $missed / 超时 $timed_out / 无法变异 $unviable"
[ -f mutants.out/missed.txt ] && sed 's/^/  存活: /' mutants.out/missed.txt

if [ "$missed" -gt 0 ] || [ "$timed_out" -gt 0 ]; then
  echo
  echo "存活 = 这行代码改错了没有任何测试会红。补测试，或在 .cargo/mutants.toml"
  echo "的 exclude_re 里写明为什么这个变异体不值得测（等价变异 / 只是日志文案）。"
  echo "明细：mutants.out/missed.txt、mutants.out/log/"
  exit 1
fi

echo "全部被抓住。"
exit 0
