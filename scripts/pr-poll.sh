#!/usr/bin/env bash
# 轮询一个 PR 的必需检查，直到全部完成且 mergeStateStatus=CLEAN，或在检查失败时立刻退出。
#
# 为什么固定成仓库脚本：2026-12-16 清理 target/ 时发现 8 份几乎逐字相同的 *-poll.sh
# （其中 7 份把 PR 号写死在文件里，每开一个 PR 就复制一份）。轮询只需要 PR 号做参数，
# 不要再为每个 PR 新建脚本。
#
# 用法：
#   ./scripts/pr-poll.sh <pr-number> [interval-seconds=20] [max-polls=90]
#   ./scripts/pr-poll.sh 457 5 3
#
# 环境：gh 继承调用者环境（代理、keyring 登录等）；脚本只把 GH_PAGER/PAGER 固定为 cat，
# 避免分页器卡住非交互调用。
#
# 退出码：
#   0  所有检查 SUCCESS/SKIPPED、至少 1 个检查、且 mergeStateStatus=CLEAN（输出 READY_TO_MERGE）
#   1  至少一个检查 COMPLETED 且非 SUCCESS/SKIPPED，打印失败明细后输出 HAS_FAILURE
#   2  用法错误、gh 调用失败，或轮询到上限仍未就绪（输出 TIMEOUT_POLL）
#
# 注意：检查数为 0 时即使 mergeStateStatus 显示 CLEAN 也不算通过（release-please PR 在
# workflow 等待人工批准时就是「run 存在但零 job」），脚本会继续轮询直到超时退出 2。
set -u -o pipefail

usage() {
    echo "usage: $0 <pr-number> [interval-seconds=20] [max-polls=90]" >&2
    exit 2
}

pr="${1:-}"
[ -n "${pr}" ] || usage
case "${pr}" in
    *[!0-9]*) echo "pr-number must be digits: ${pr}" >&2; exit 2 ;;
esac
interval="${2:-20}"
max_polls="${3:-90}"
case "${interval}" in
    ''|*[!0-9]*) echo "interval-seconds must be digits: ${interval}" >&2; exit 2 ;;
esac
case "${max_polls}" in
    ''|*[!0-9]*) echo "max-polls must be digits: ${max_polls}" >&2; exit 2 ;;
esac
[ "${interval}" -ge 1 ] || { echo "interval-seconds must be >= 1" >&2; exit 2; }
[ "${max_polls}" -ge 1 ] || { echo "max-polls must be >= 1" >&2; exit 2; }

export GH_PAGER=cat PAGER=cat

i=0
while [ "${i}" -lt "${max_polls}" ]; do
    line="$(gh pr view "${pr}" --json mergeStateStatus,statusCheckRollup \
        --jq '([.statusCheckRollup[] | select((.status//"")=="COMPLETED" and ((.conclusion//"")=="SUCCESS" or (.conclusion//"")=="SKIPPED"))]|length) as $ok | "\(.mergeStateStatus) ok=\($ok)/\(.statusCheckRollup|length)"' 2>&1)"
    rc=$?
    if [ "${rc}" -ne 0 ]; then
        echo "${line}"
        echo "gh pr view failed (exit ${rc})" >&2
        exit 2
    fi
    echo "[$(date +%H:%M:%S)] ${line}"
    case "${line}" in
        CLEAN\ ok=*)
            total="${line##*/}"
            if [ "${total}" -gt 0 ]; then
                echo "READY_TO_MERGE"
                exit 0
            fi
            ;;
    esac
    fails="$(gh pr view "${pr}" --json statusCheckRollup \
        --jq '[.statusCheckRollup[]|select((.status//"")=="COMPLETED" and (.conclusion//"")!="SUCCESS" and (.conclusion//"")!="SKIPPED")]|length' 2>/dev/null || echo 0)"
    if [ "${fails:-0}" != "0" ]; then
        echo "HAS_FAILURE"
        gh pr view "${pr}" --json statusCheckRollup \
            --jq '.statusCheckRollup[]|"\(.name//.context): \(.status) \(.conclusion)"'
        exit 1
    fi
    i=$((i + 1))
    if [ "${i}" -lt "${max_polls}" ]; then
        sleep "${interval}"
    fi
done
echo "TIMEOUT_POLL"
exit 2
