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
#   要更快就用 --lib（只跑 lib 单测，测试阶段从 30 秒降到 4 秒；src/bin/*.rs 的单测
#   不会跑，改门禁二进制时绝不能用它，否则全表 MISSED 是范围假象）。
#   全量用 --all，那是季度盘点级别的投入，绝不要放进日常流程。
#
# 用法：
#   ./scripts/mutants.sh                     # 只测相对 origin/main 改动的行（差量按 merge-base 取）
#   ./scripts/mutants.sh --base HEAD~3       # 指定比较基点
#   ./scripts/mutants.sh --module cover      # 只测某个模块（src/cover*）
#   ./scripts/mutants.sh --list --module theme   # 只列出变异体，不跑
#   ./scripts/mutants.sh --all               # 全量（100 小时以上，别轻易按）
#   ./scripts/mutants.sh --lib --module cover    # 快速档：只跑单元测试
#   ./scripts/mutants.sh --shard 0/4         # 只跑第 0 片（编号从 0 开始！）
#   ./scripts/mutants.sh --max-mutants 20    # 超过 20 个就按周号自动分片
#   ./scripts/mutants.sh --install           # 版本不符时先装（CI 用）
#   ./scripts/mutants.sh --selftest          # 只验证判读逻辑本身会红（不跑 cargo-mutants）
#   ./scripts/mutants.sh --audit-exclusions  # 只审计 .cargo/mutants.toml 的 exclude_re 还有没有命中
#
# 真实跑之前会自动先做一次 --audit-exclusions（「条目数 + 1」轮 `--list`，不编译）：一条 exclude_re 谁都没匹配上时
# cargo-mutants 一个字都不说，那批本该被排掉的变异体只是静默回到「待跑」，要等小时级
# 跑完才看得见。理由与实测经过见 docs/TEST_COVERAGE_ZH.md「钉死坐标在这份表里已经漂过五次」。
#
# 退出码：0 全被抓住 / 1 有存活（要看），或排除表里有死条目 / 2 用法错 / 3 工具版本不符 /
#         4 没有可测的改动 / 5 工具自身失败 / 6 跑不完整（结论数 < 计划数）
# --selftest 复用同一套码：任一合成场景没按预期变红（或在该绿的时候红了）就返回 1。
set -euo pipefail

# 升级时同步改这里。变异测试的结论依赖工具版本，不同版本的变异算子不一样，
# 不钉死就会出现「上次 12 个存活、这次 20 个」却分不清是代码退步还是算子变了。
PINNED_MUTANTS="27.1.0"

MODE="changed"
BASE="origin/main"
MODULE=""
INSTALL=0
LIST_ONLY=0
SELFTEST=0
AUDIT_ONLY=0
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
    --selftest) SELFTEST=1 ;;
    --audit-exclusions) AUDIT_ONLY=1 ;;
    --lib) TEST_SCOPE="lib" ;;
    --shard) SHARD="${2:?--shard 需要 K/N}"; shift ;;
    --max-mutants) MAX_MUTANTS="${2:?--max-mutants 需要数字}"; shift ;;
    --jobs|-j) JOBS="${2:?--jobs 需要参数}"; shift ;;
    --timeout-multiplier) TIMEOUT_MULTIPLIER="${2:?需要参数}"; shift ;;
    --install) INSTALL=1 ;;
    # 帮助就是文件头的注释，动态取「第一条非注释行为止」，不写死行号：原来写
    # `sed -n '2,24p'`，加一行用法就少印一行（实测已经吞掉了 --shard 之后的三条），
    # 而一份和文件头分叉的帮助比没有帮助更坏——它会让人以为那些参数不存在。
    -h | --help)
      awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "${BASH_SOURCE[0]}"
      exit 0
      ;;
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

# --- 判读逻辑（真实跑与 --selftest 共用同一份代码）---------------------------
# 抽成函数是为了让坏样本能被合成出来喂进去：2026-12-14 修的那道「被打断的跑被判成
# 通过」，当时只在一份真实残留加几份手工目录上验过，结论留在终端输出里，之后没人
# 能重放。挂进 `just check` 的 --selftest 把那次验证变成常驻门禁：删掉核对、把 `<`
# 写成 `>`、或把返回码改成 0，`just fast` 当场红。

# 结论文件的行数；文件不存在记 0。「缺失」与「空」在这里被故意混同——单看这四个
# 文件分不出「跑完且全抓住」和「一条都没跑完」，所以 verdict_from 必须另外核对
# outcomes.json 是否存在、结论数是否够计划数。
_lines() {
  if [ -f "$1" ]; then
    wc -l <"$1" | tr -d ' '
  else
    echo 0
  fi
}

# 计划条数。只能来自「这一轮打算跑几个」的独立来源，不能来自 outcomes.json：
# 2026-12-14 实测，被 SIGINT 打断的那轮 outcomes.json 写的是 `"total_mutants": 2`
# ——那是已记录的条数而不是计划数，拿它当被减数就永远自洽，门禁成了装饰品。
# `mutants.json` 是工具开跑前写的计划清单（实测与四个 0 字节的 .txt 同一时刻创建），
# 它跟着 `--shard` 走，所以比 `--list` 的总数准；拿不到才退回 --list 的条数。
# 计数按 `"file":` 而不是按 `{`：实测 49 个变异体的那份 JSON 里有 640 个 `{`（每个
# 变异体带十几个嵌套对象），那样估出来的计划数大十几倍，「结论数 < 计划数」就永不
# 成立——一个永不发作的门禁比没有门禁更坏，因为它给出虚假的安全感。
_planned() {
  local dir="$1" fallback="$2" n=0
  if [ -f "$dir/mutants.json" ]; then
    n="$(grep -c '"file":' "$dir/mutants.json" || true)"
  fi
  # 这里写 if 而不是 `[ … ] && n=…`：`set -e` 对 `&&` 链表**非末尾**的命令是豁免的
  # （实测：`set -e; [ -n "" ] && [ 1 -lt 2 ] && y=1` 不会终止脚本），所以上面那种
  # 写法并不会把门禁变成退出码 1——但这条豁免规则很容易记反（本轮就先记反一次），
  # 不依赖它比依赖它便宜。
  if [ "${n:-0}" -gt 0 ]; then
    echo "$n"
  else
    echo "$fallback"
  fi
}

# 输入：产物目录、--list 估出的计划数（mutants.json 缺失时兜底）、cargo-mutants 退出码。
# 输出：人读的结论 + 返回码 0 / 1 / 5 / 6（含义与文件头一致）。
verdict_from() {
  local dir="$1" listed="$2" status="$3"
  local caught missed timed_out unviable accounted planned
  caught="$(_lines "$dir/caught.txt")"
  missed="$(_lines "$dir/missed.txt")"
  timed_out="$(_lines "$dir/timeout.txt")"
  unviable="$(_lines "$dir/unviable.txt")"
  accounted=$((caught + missed + timed_out + unviable))
  planned="$(_planned "$dir" "$listed")"

  # 完成度核对：没这份核对时，一次中断的跑会被判成通过。
  #
  # 2026-12-14 实测：`cargo mutants` 在 Build 阶段被 SIGINT 打断（`ERROR interrupted` /
  # `Error: interrupted`），此时 `mutants.out/` 目录**已经存在**（所以上面那道「没产出
  # 报告就 exit 5」的守卫拦不住），四个 .txt 也都被创建了——但全是 0 字节，
  # `outcomes.json` 根本没写出来。于是计数全是 0，旧脚本遂报「抓住 0 / 存活 0 /
  # 超时 0 / 无法变异 0」并打出「全部被抓住。」退出码 0。空集不是通过，是根本没测。
  # 旧口径「用文件判断而不是退出码」只对了一半：文件是契约，但前提是文件**完整**，
  # 而完整性只能靠「结论条数 == 计划条数」证明，且这两个数必须来自不同阶段。
  if [ ! -f "$dir/outcomes.json" ] || [ "$accounted" -lt "$planned" ]; then
    echo
    echo "跑不完整：计划 $planned 个变异体，四个结论文件加起来只有 $accounted 条"
    if [ ! -f "$dir/outcomes.json" ]; then
      echo "而且 outcomes.json 不存在——它只在跑完时写出，所以这一轮是被打断或工具自己失败了"
    fi
    echo "（cargo-mutants 退出码 ${status}）"
    echo "这种情况旧脚本会报「全部被抓住」：零结论不等于零缺口。"
    echo "明细：$dir/debug.log、$dir/log/"
    return 6
  fi

  # 第二层：退出码非 0、既无存活也无超时，那这个非 0 就不是「测试不够」，是工具自己没跑完。
  # 不并进上面那条是因为 cargo-mutants 在有存活时也返回非 0，两个信号必须分开。
  if [ "$status" -ne 0 ] && [ "$missed" -eq 0 ] && [ "$timed_out" -eq 0 ]; then
    echo
    echo "cargo-mutants 退出码 ${status}，却没写出任何存活或超时——这不是「全被抓住」，"
    echo "是工具自己出错了。看 $dir/debug.log 里的 ERROR 行。"
    return 5
  fi

  echo
  echo "抓住 $caught / 存活 $missed / 超时 $timed_out / 无法变异 $unviable"
  if [ -f "$dir/missed.txt" ]; then
    sed 's/^/  存活: /' "$dir/missed.txt"
  fi

  if [ "$missed" -gt 0 ] || [ "$timed_out" -gt 0 ]; then
    echo
    echo "存活 = 这行代码改错了没有任何测试会红。补测试，或在 .cargo/mutants.toml"
    echo "的 exclude_re 里写明为什么这个变异体不值得测（等价变异 / 只是日志文案）。"
    echo "明细：$dir/missed.txt、$dir/log/"
    return 1
  fi

  echo "全部被抓住。"
  return 0
}

# --- exclude_re 审计 --------------------------------------------------------
# cargo-mutants 对「谁都没匹配上」的 exclude_re 不给任一个警告。钉死 `文件:行:列` 的那些
# 尤其危险：上方代码加一行，坐标就静静失配，排除不再生效而表看起来还是完整的。
# 本函数把「每条至少命中 1」变成可机检的门禁。

# 声明「这条排除指向的代码还没进本树」（与坐标漂移不同）：在该条目上方的注释里
# 写 `@mutants-pending`。审计会把它从红降为提示；一旦它开始命中，反过来要求删掉
# 这个标记——两个方向都会红，所以这张豁免名单不会变胖后无人管。
EXRE_PENDING_MARKER='@mutants-pending'

# counts 文件的分隔符只能是非空白字符。用制表符时踩过一次：tab 属于 IFS 空白，
# `IFS=$'\t' read` 会把**前导空字段折叠掉**——`"\t0\tx.rs:1:1: a"` 读出来是
# hits=0 / pending=x.rs:1:1: a / re=空，那一行既不算非数字也不算条目，直接被跳过，
# 于是「探测自己挂了、hits 是空」这种坏形态被判成「0 条，每一条都在匹配」并返回 0。
# 这是本门禁最坏的一种错：表没数到东西，却给出全绿。分隔符换成 0x1f（unit separator），
# 空字段才活得下来，那条场景也确实红了。
AUDIT_SEP=$'\x1f'

# 把 .cargo/mutants.toml 的 exclude_re 解成 `<pending><SEP><regex>` 每行一条。
# 必须同时覆盖单引号与双引号两种 TOML 字串：本仓当前 36 条里有 14 条是双引号，
# 只 `grep "^  '"` 的探测会直接少算这 14 条，并给出一张「全绿」但根本没数完的表。
# 场景「解析两种引号」就是钉这一条的。
_parse_exclude_re() {
  awk -v marker="$EXRE_PENDING_MARKER" -v sep="$AUDIT_SEP" '
    /^exclude_re = \[/ { inarr = 1; pending = 0; next }
    !inarr { next }
    /^\]/ { inarr = 0; next }
    /^[[:space:]]*#/ {
      if (index($0, marker) > 0) pending = 1
      next
    }
    /^[[:space:]]*"/ {
      s = $0; sub(/^[[:space:]]*"/, "", s); sub(/"[[:space:]]*,?[[:space:]]*$/, "", s)
      print pending sep s; pending = 0; next
    }
    /^[[:space:]]*'"'"'/ {
      s = $0; sub(/^[[:space:]]*'"'"'/, "", s); sub(/'"'"'[[:space:]]*,?[[:space:]]*$/, "", s)
      print pending sep s; pending = 0; next
    }
  ' "$1"
}

# 输入：`<hits><SEP><pending><SEP><regex>` 的探测结果文件、基线变异体数。
# 输出：人读的结论 + 返回码 0 / 1 / 5（与文件头一致）。
# 与 verdict_from 一样抽成纯函数：不抽的话「零命中会不会红」只是一个只能靠读代码
# 断言的事实，合成场景喂不进去。
audit_verdict_from() {
  local counts="$1" baseline="${2:-0}"
  local total=0 dead=0 stale=0 alive=0 inflight=0 hits pending re rc=0

  # 基线为 0 不是「全部失效」，是工具本身没跑出东西。两者必须分开：前者该红得
  # 像是工具故障（exit 5），否则一次 `cargo` 报错会被读成「排除表全坏了」。
  case "$baseline" in
    '' | *[!0-9]*) echo "基线计数不是数字（\`${baseline:-空}\`）——探测命令自己失败了，不能拿它下结论。" >&2; return 5 ;;
  esac
  if [ "$baseline" -le 0 ]; then
    echo "基线变异体数为 0：\`cargo mutants --list\` 什么都没列出来。" >&2
    echo "这不等于「所有排除都失效」，而是工具或构建本身坏了；空集不是通过。" >&2
    return 5
  fi

  while IFS="$AUDIT_SEP" read -r hits pending re; do
    # 残缺行不许静默跳过：静默跳过的结果是「表看起来审完了」而实际少审了几条，
    # 与上面那个折叠空字段是同一类假绿。
    if [ -z "$re" ]; then
      echo "counts 有一行残缺（hits=[${hits}] pending=[${pending}] re=[${re}]）——分隔符或探测输出坏了。" >&2
      rc=5
      continue
    fi
    case "$hits" in
      '' | *[!0-9]*)
        echo "条目 「${re}」 的命中数不是数字（\`${hits:-空}\`）——那一次探测没跑成。" >&2
        rc=5
        continue
        ;;
    esac
    total=$((total + 1))
    if [ "$hits" -eq 0 ] && [ "$pending" -eq 1 ]; then
      inflight=$((inflight + 1))
      echo "  在途  hits=0  ${re}（已标 ${EXRE_PENDING_MARKER}）"
    elif [ "$hits" -eq 0 ]; then
      dead=$((dead + 1))
      echo "  死条目  hits=0  ${re}"
    elif [ "$pending" -eq 1 ]; then
      stale=$((stale + 1))
      echo "  过期声明  hits=${hits}  ${re}（代码已在本树，${EXRE_PENDING_MARKER} 该删了）"
    else
      alive=$((alive + 1))
    fi
  done <"$counts"

  if [ "$rc" -ne 0 ]; then
    return 5
  fi

  # 空表不是「全部通过」。`_audit_probe_to` 已经挡过「解析出 0 条」，那是防止上游漏；
  # 这一道挡的是 counts 本身：上游给了条目、下游一条没收到（分隔符不匹配、写文件失败、
  # 全部行残缺），同样是假绿。两道管的是不同的失效点，不能只留一道。
  if [ "$total" -eq 0 ]; then
    echo "审计一条都没数到（counts 为空或全部残缺），不是「所有排除都命中」。" >&2
    return 5
  fi

  echo "exclude_re 审计：${total} 条（基线 ${baseline} 个变异体）——命中 ${alive} / 死条目 ${dead} / 在途 ${inflight} / 过期声明 ${stale}"

  if [ "$dead" -gt 0 ] || [ "$stale" -gt 0 ]; then
    echo
    echo "死条目 = 坐标漂了，排除静静失效：按 \`cargo mutants --list --no-config --file src/<f>.rs\` 的真实"
    echo "输出重钉。过期声明 = 代码已经落地但还挂着 ${EXRE_PENDING_MARKER}：删掉那个标记。"
    echo "两者都不许用「删了这条排除」交差——那等于把别人写下的理由一起删掉。"
    return 1
  fi

  echo "每一条都还在匹配东西。"
  return 0
}

# 真实探测：须 cargo-mutants 已安装。基线用 --no-config，是为了只问「这条正则能不能
# 在源码上匹配到东西」：带着配置探测时，两条重叠的正则会让后一条看起来 0 命中（前一条
# 已经把变异体排掉了），把「重叠」误报成「失效」。
# 拆成「外层负责清理 + 内层负责探测」而不是在外层挂 `trap RETURN`：RETURN 在函数里的
# 继承语义不直观，而本脚本开了 `set -e`，任何一条早退都会跳过手写清理。
AUDIT_TMP=""

# 入口：建临时目录后跑探测，失败也要删干净。只能在 cargo-mutants 版本检查之后调。
audit_main_init() {
  local rc=0
  AUDIT_TMP="$(mktemp -d "${TMPDIR:-/tmp}/moonpub-exre-audit.XXXXXX")"
  _audit_probe_to "$AUDIT_TMP/counts.tsv" || rc=$?
  rm -rf "$AUDIT_TMP" 2>/dev/null || true
  AUDIT_TMP=""
  return "$rc"
}

_audit_probe_to() {
  local counts="$1" entries="$AUDIT_TMP/entries.tsv" baselist="$AUDIT_TMP/base.txt"
  local base total n=0 hits pending re
  if [ ! -f .cargo/mutants.toml ]; then
    echo "找不到 .cargo/mutants.toml（本脚本必须在仓库根目录跑）" >&2
    return 5
  fi
  _parse_exclude_re .cargo/mutants.toml >"$entries"
  total="$(wc -l <"$entries" | tr -d ' ')"
  if [ "$total" -eq 0 ]; then
    echo "从 .cargo/mutants.toml 解析出 0 条 exclude_re。" >&2
    echo "要么表真是空的，要么解析器跟不上文件格式（两种引号都要覆盖）——后者是假绿。" >&2
    return 5
  fi
  # 先拿工具自己的退出码，再数行：`cmd | grep -c` 的退出码是 grep 的，一条失败命令
  # 会留下 0 行并被当成「命中 0」——空集不是结论（同文件头部那条 CARGO_TARGET_DIR 事故）。
  # 而 `base="$(... | grep -c ...)"` 在计数为 0 时会让赋值语句自己返回 1，配 `set -e` 直接终止。
  if ! cargo mutants --list --no-config >"$baselist" 2>"$AUDIT_TMP/base.err"; then
    echo "基线 \`cargo mutants --list --no-config\` 自己失败了（退出码非 0）：" >&2
    sed 's/^/  | /' "$AUDIT_TMP/base.err" >&2
    return 5
  fi
  base="$(grep -c '^src/' "$baselist" || true)"
  : >"$counts"
  while IFS="$AUDIT_SEP" read -r pending re; do
    n=$((n + 1))
    if ! cargo mutants --list --no-config -E "$re" >"$AUDIT_TMP/l.txt" 2>"$AUDIT_TMP/e.txt"; then
      echo "第 ${n}/${total} 条探测失败（正则本身可能不合法）：${re}" >&2
      sed 's/^/  | /' "$AUDIT_TMP/e.txt" >&2
      return 5
    fi
    hits=$((base - $(grep -c '^src/' "$AUDIT_TMP/l.txt" || true)))
    printf "%s${AUDIT_SEP}%s${AUDIT_SEP}%s\n" "$hits" "$pending" "$re" >>"$counts"
    printf '.'
  done <"$entries"
  echo
  audit_verdict_from "$counts" "$base"
}

# --- --selftest -------------------------------------------------------------
# 每个场景只压一条分支，其余保持正确，这样「哪个场景红」直接指出是哪条核对被改坏。
# 判据是红的**分布**，不是红本身：全红和全不红同样说明自测没在测东西。
ST_TMP=""
ST_FAILS=0
# 场景数只能由跑出来的数量得到，不能写进总结那句里：本文件曾经写死「9 个场景」，
# 加一个场景就要记得改文案，忘改就变成一份会说谎的自测报告。
ST_CASES=0

_st_cleanup() {
  if [ -n "$ST_TMP" ] && [ -d "$ST_TMP" ]; then
    rm -rf "$ST_TMP"
  fi
}

# 造一个恰好含 N 行的结论 .txt（行内容模仿 cargo-mutants 的真实格式，但无人读它）
_st_lines() {
  local path="$1" n="$2" i
  : >"$path"
  for ((i = 1; i <= n; i++)); do
    printf 'src/x.rs:%d:5: replace f -> () with ()\n' "$i" >>"$path"
  done
}

# 造一份含 N 个条目的 mutants.json；键名与真实文件一致，`_planned` 就按 `"file":` 数
_st_json() {
  local path="$1" n="$2" i
  printf '[\n' >"$path"
  for ((i = 1; i <= n; i++)); do
    if [ "$i" -gt 1 ]; then
      printf ',\n' >>"$path"
    fi
    printf '  {"file":"src/x.rs","line":%d,"function":"f","mutation":"replace f -> () with ()"}' "$i" >>"$path"
  done
  printf '\n]\n' >>"$path"
}

# 参数：名称 期望码 listed 工具退出码 有无outcomes mutants.json caught missed timeout unviable
# mutants.json 一栏取数字=写 N 个条目，`no`=根本不写，`empty`=写成空数组。
# 下面所有插值只要紧邻全角标点都写 `${var}` 而不是 `$var`：macOS 自带的 /bin/bash 3.2
# 会把 UTF-8 首字节算进变量名（实测 `/bin/bash -c 'set -u; n=x; echo "$n："'` 报
# `unbound variable` 退出 127），bash 5.x 则正常。不加大括号的话，门禁在**要报错的那一行**
# 自己先崩，把 exit 5/6 变成无人能读的 127——而这条脚本的整个目的就是报出那个码。
_st_case() {
  local name="$1" want="$2" listed="$3" status="$4" outcomes="$5" entries="$6"
  local c="$7" m="$8" t="$9" u="${10}"
  local d="$ST_TMP/$name" got
  mkdir -p "$d"
  _st_lines "$d/caught.txt" "$c"
  _st_lines "$d/missed.txt" "$m"
  _st_lines "$d/timeout.txt" "$t"
  _st_lines "$d/unviable.txt" "$u"
  case "$entries" in
    no) ;;
    empty) printf '[]\n' >"$d/mutants.json" ;;
    *) _st_json "$d/mutants.json" "$entries" ;;
  esac
  if [ "$outcomes" = yes ]; then
    printf '{"total_mutants": %d}\n' "$((c + m + t + u))" >"$d/outcomes.json"
  fi
  got=0
  (verdict_from "$d" "$listed" "$status" >"$d/selftest.out" 2>&1) || got=$?
  ST_CASES=$((ST_CASES + 1))
  if [ "$got" -eq "$want" ]; then
    echo "  ok    $name → $got"
  else
    echo "  FAIL  ${name}：期望 ${want}，实得 ${got}"
    sed 's/^/        | /' "$d/selftest.out"
    ST_FAILS=$((ST_FAILS + 1))
  fi
}

# exclude_re 审计的判读场景。参数：名称 期望码 基线计数 ，之后是若干条 `hits|pending|regex`。
# 只喂 audit_verdict_from，不碰 cargo-mutants：自测要能在没装工具的机器上跑（CI 的 test job 就是）。
# 写文件时必须用真分隔符 AUDIT_SEP，不能图便宜用 tab：上面那个折叠空字段的洞，
# 如果自测也用 tab 造样本，就只会证明「读写两边约定一致」而证不了约定本身是对的。
_at_case() {
  local name="$1" want="$2" baseline="$3"
  shift 3
  local d="$ST_TMP/$name" got line h p r
  mkdir -p "$d"
  : >"$d/counts.tsv"
  for line in "$@"; do
    IFS='|' read -r h p r <<<"$line"
    printf "%s${AUDIT_SEP}%s${AUDIT_SEP}%s\n" "$h" "$p" "$r" >>"$d/counts.tsv"
  done
  got=0
  (audit_verdict_from "$d/counts.tsv" "$baseline" >"$d/selftest.out" 2>&1) || got=$?
  ST_CASES=$((ST_CASES + 1))
  if [ "$got" -eq "$want" ]; then
    echo "  ok    $name → $got"
  else
    echo "  FAIL  ${name}：期望 ${want}，实得 ${got}"
    sed 's/^/        | /' "$d/selftest.out"
    ST_FAILS=$((ST_FAILS + 1))
  fi
}

# 解析器场景：喂一份合成的 exclude_re，比对 _parse_exclude_re 的输出（分隔符换成 `|`）。
# 这里验证的不是判读，是「表有没有被数完」：只认一种引号的解析器会少算那批双引号条目，
# 然后给出一张全绿但不完整的表——那种错在真实跑上看不出来，只能在这里抓。
_at_parse_case() {
  local name="$1" want="$2"
  local d="$ST_TMP/$name" got
  mkdir -p "$d"
  cat >"$d/mutants.toml" <<'STEOF'
exclude_globs = ["src/property_tests.rs"]
exclude_re = [
  # 双引号一条
  "a.rs:1:1: replace [+] with [-] in f",
  # 单引号一条，上方声明了在途
  # @mutants-pending 那条代码还没进本树
  'b\.rs:2:2: delete ! in g',
]
minimum_test_timeout = 120.0
STEOF
  got="$(_parse_exclude_re "$d/mutants.toml" | tr "$AUDIT_SEP" '|')"
  ST_CASES=$((ST_CASES + 1))
  if [ "$got" = "$want" ]; then
    echo "  ok    $name"
  else
    echo "  FAIL  ${name}：解析结果不符预期"
    echo "        期望 | ${want}"
    echo "        实得 | ${got}"
    ST_FAILS=$((ST_FAILS + 1))
  fi
}

selftest_main() {
  ST_TMP="$(mktemp -d "${TMPDIR:-/tmp}/moonpub-mutants-selftest.XXXXXX")"
  trap '_st_cleanup' EXIT
  ST_FAILS=0

  # 两个「不许误报」的场景：完整跑必须 0，有存活/超时必须是 1 而不是 6。
  _st_case complete_all_caught 0 3 0 yes 3 3 0 0 0
  _st_case missed_blocks 1 2 1 yes 2 1 1 0 0
  _st_case timeout_blocks 1 2 1 yes 2 1 0 1 0
  # 跑完整了但工具自己非 0、又没有存活与超时：这是工具故障，不是「全被抓住」。
  _st_case tool_failed_without_verdict 5 2 3 yes 2 2 0 0 0
  # 真实中断残留的形状：7 个计划、只记下 2 条结论，outcomes.json 反而存在。
  _st_case partial_accounting 6 7 130 yes 7 1 0 0 1
  # 结论数恰好等于计划数、但没有 outcomes.json：这条只能靠「存在性」拦住。
  _st_case missing_outcomes_json 6 1 0 no 1 1 0 0 0
  # 四个 .txt 全空 + 计划清单还在：旧脚本在这里报「全部被抓住」。
  _st_case zero_conclusions 6 7 2 no 7 0 0 0 0
  # 计划清单缺失 → 退回 --list 的数；若兜底失效，accounted=1 < planned=0 就不成立。
  _st_case planned_falls_back_to_list 6 5 0 yes no 1 0 0 0
  # 计划清单存在但是空数组 → 计数为 0，仍须退回 --list，不能把计划当成 0。
  _st_case empty_plan_json_uses_fallback 6 4 0 yes empty 2 0 0 0

  # --- exclude_re 审计 ----------------------------------------------------
  # 同一个思路：零命中必须当场红，而不是等下一次小时级变异测试。四个形态各压一条分支：
  # 全命中必须绿（不许误报）、零命中未声明必须红、零命中但声明了在途必须绿、
  # 声明了在途却已经开始命中必须红（否则这张豁免名单只会越积越厚）。
  _at_case audit_all_alive 0 100 '3|0|x.rs:1:1: a' '1|0|y\.rs:2:2: b'
  _at_case audit_dead_entry_blocks 1 100 '3|0|x.rs:1:1: a' '0|0|y\.rs:2:2: b'
  _at_case audit_declared_pending_passes 0 100 '3|0|x.rs:1:1: a' '0|1|y\.rs:2:2: b'
  _at_case audit_stale_pending_blocks 1 100 '2|1|y\.rs:2:2: b'
  # 基线为 0：这不是「所有排除都失效」，是工具自己没跑出东西。空集不是通过，
  # 也不能算失败在排除表上——两种红的成因不同，退出码必须分开。
  _at_case audit_zero_baseline_is_tool_failure 5 0 '0|0|x.rs:1:1: a'
  # 命中数不是数字（探测那一步本身挂了）：不能当成 0，也不能当成命中。
  _at_case audit_nonnumeric_hits_is_tool_failure 5 100 '|0|x.rs:1:1: a'
  # counts 为空：上游递了条目、这里一条没收到（分隔符不匹配、追加写失败、整行残缺）。
  # 旧写法会走到「0 条 / 每一条都还在匹配东西」并退 0——审计什么都没干却报绿。
  _at_case audit_empty_counts_is_not_pass 5 100
  # 残缺行（regex 缺了）：必须算工具故障，不能像旧代码那样 `continue` 静默跳过。
  _at_case audit_truncated_row_is_tool_failure 5 100 '3|0|x.rs:1:1: a' '2|0|'
  # 解析器必须同时看见两种引号，并且不把 `@mutants-pending` 那行注释当成条目：
  # 只认单引号的解析器会得到 1 条，这张表就会以「全绿」的形式少算一截。
  # 期望是两行（一行一条），用 $'\n' 写换行而不是分隔符：上面的 tr 只换 AUDIT_SEP，不换行。
  _at_parse_case audit_parses_both_quote_styles $'0|a.rs:1:1: replace [+] with [-] in f\n1|b\\.rs:2:2: delete ! in g'

  if [ "$ST_FAILS" -gt 0 ]; then
    echo
    echo "--selftest 失败：${ST_FAILS} 个场景不符合预期。"
    echo "verdict_from 与 audit_verdict_from 是 just check 里 mutants-selftest 那道门禁的全部内容，"
    echo "它们悄悄失效比没有这道门禁更坏。合成场景留在 ${ST_TMP} 供复查。"
    return 1
  fi

  rm -rf "$ST_TMP"
  ST_TMP=""
  echo "--selftest：${ST_CASES} 个场景全部符合预期（跑不完整与零命中排除都会变红，完整跑与在途声明不误报）。"
  return 0
}

# --selftest 必须在工具版本检查**之前**分派：自测的是判读逻辑，和装没装 cargo-mutants
# 无关。放在后面会让没装工具的机器（含 CI 的 test job）连这道门禁都跑不起来。
if [ "$SELFTEST" -eq 1 ]; then
  rc=0
  selftest_main || rc=$?
  exit "$rc"
fi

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

# --audit-exclusions 要跳完整个差量计算与分片逻辑，只回答一个问题：「这张表还在匹配东西吗」。
# 它依赖 cargo-mutants，所以必须放在版本检查之后（与 --selftest 相反）。
if [ "$AUDIT_ONLY" -eq 1 ]; then
  rc=0
  audit_main_init || rc=$?
  exit "$rc"
fi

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
        echo "基点 \`${BASE}\` 不存在；先 git fetch，或用 --base <ref> 指定。" >&2
        exit 2
      fi
      # 差量从 merge-base 取，不直接从 ${BASE} 取。两点写法（`git diff $BASE HEAD`）
      # 在 $BASE 被并行会话推进过之后，会把**别人改动的反向**当成我的改动：实测在
      # 落后两个 PR 的分支上 `git diff --numstat origin/main HEAD -- 'src/**/*.rs'`
      # 报 +168/-3702，而那条分支对 src 一行未改（同一 HEAD 按 merge-base 算是
      # +0/-0）。反向块描述的是 HEAD 工作树里根本不存在的行，cargo-mutants 解析
      # --in-diff 时会当场 `ERROR Diff content doesn't match source file`——看起来像
      # 脚本坏了，其实是喂进去的差量无效。$BASE 本来就是祖先时 merge-base 就等于
      # $BASE，行为一字不变。
      merge_base="$(git merge-base "$BASE" HEAD 2>/dev/null || true)"
      if [ -z "$merge_base" ]; then
        echo "\`${BASE}\` 与 HEAD 没有共同祖先，取不出差量；用 --base 指定真正的分支基点。" >&2
        exit 2
      fi
      if ! git merge-base --is-ancestor "$BASE" HEAD; then
        echo "提示：\`${BASE}\` 不是 HEAD 的祖先（分支落后，或本分支已被 squash 合并）；差量按共同祖先 $(git rev-parse --short "$merge_base") 取。"
      fi
      # 不用 `mktemp -t name`：GNU coreutils 的 -t 要求模板里至少有 3 个 X，
      # 写成 `-t moonpub-mutants-diff` 在 ubuntu runner 上直接报
      # 「too few X's in template」——macOS 的 BSD 版则照常工作，本地测不出来。
      diff_file="$(mktemp "${TMPDIR:-/tmp}/moonpub-mutants-diff.XXXXXX")"
      trap 'rm -f "$diff_file"' EXIT
      git diff --no-color --unified=0 "$merge_base" HEAD -- 'src/*.rs' 'src/**/*.rs' >"$diff_file"
      if [ ! -s "$diff_file" ]; then
        echo "相对 $(git rev-parse --short "$merge_base") 没有 src 代码改动，没有可测的变异体。" >&2
        exit 4
      fi
      changed_lines="$(grep -c '^@@' "$diff_file" || true)"
      echo "模式：改动行（$(git rev-parse --short "$merge_base")..HEAD，$changed_lines 个改动块）"
      args+=(--in-diff "$diff_file")
    fi
    ;;
esac

# `--lib` 只构建并运行 lib 单测。实测：测试阶段从 30-60 秒降到 4 秒，但构建仍要
# 60-90 秒，所以整体只快约 20%，不是「快一半」。代价是**只有集成测试能抓住的
# 变异体会存活**，所以快速档适合改完逻辑立刻自查，不能当成「这条门禁通过了」。
# 更坑的一条（2026-12-16 实测）：`--lib` 传给 cargo 的是 `--lib`，它选的是**库 target
# 的单测**，`src/bin/*.rs` 里的 `#[cfg(test)]` 根本不跑。于是改门禁二进制（check-gates /
# check-clean / landed-check 等）时用 `--lib`，整个改动会全表 MISSED——那不是测试缺口，
# 是范围假象（本轮第一轮 34 个全 MISSED 才看出来）。改 src/bin 一律不带 `--lib`。
test_args=()
if [ "$TEST_SCOPE" = "lib" ]; then
  echo "测试范围：只跑单元测试（--lib，快但漏集成测试）"
  test_args=(--lib)
fi

if [ "$LIST_ONLY" -eq 1 ]; then
  cargo mutants "${args[@]}" --list
  exit 0
fi

# --- 预检：排除表还在匹配东西吗 ------------------------------------------------
# 花几小时跑之前先花 37 轮 `--list` 的成本（基线一轮 + 每条排除一轮，只生成清单不编译；墙钟随负载从半分钟到一分半，别按秒数承诺）。不在这里拦住的话，
# 一条漂了的坐标只会表现为「今天怎么多了 8 个 Timeout」，而那正好是没人重查的形状。
# 放在 LIST_ONLY 之后：--list 是探索用的快命令，不该被这轮探测拖住。
rc=0
audit_main_init || rc=$?
if [ "$rc" -ne 0 ]; then
  exit "$rc"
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
  echo "cargo-mutants 没有产出报告（退出码 ${tool_status}），先看它自己的报错。" >&2
  exit 5
fi

# 判读全部在 verdict_from 里（和 --selftest 共用同一份代码），这里只把真实跑的
# 三个输入递进去：产物目录、--list 的计划数、工具自己的退出码。
# 旧写法在这里直接写 exit，于是那段逻辑没法被合成场景喂——门禁自己会不会红就成了
# 一个只能靠人复审代码断言的事实。exit 6 / exit 5 那两轮真红，救回来的只有
# 「先把判定抽成函数」这一步。
rc=0
verdict_from mutants.out "$mutant_count" "$tool_status" || rc=$?
exit "$rc"
