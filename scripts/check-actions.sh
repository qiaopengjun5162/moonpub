#!/usr/bin/env bash
# GitHub Actions 运行时门禁：workflow 里每个 `uses:` 都必须显式登记在允许清单里。
#
# 为什么需要它：2026-12 GitHub 移除 runner 上的 Node.js 20 后，node20 action 会被
# 强制跑在 Node 24 上，只留一行 warning、不失败。这种「看起来还活着」的告警最容易被忽略。
# 更新版本是一次性的，防止倒退才是长期的——所以把「允许的精确版本」写成清单，
# 新增或回退都会在这道门禁上红，逼人去核对新版本的 `runs.using`。
#
# 边界：本脚本**不联网**读第三方 action.yml，因此只保证「出现过的版本都经过人工核对并登记」，
# 不保证清单里的版本永远没被上游改坏。上游 pin 到可复现 SHA 是另一个话题，这里不做。
# 组合式 action 里嵌套的 `uses:` 不在扫描范围（已逐个核对过本仓库用到的那几个，
# 它们只有 shell 步骤，没有嵌套 action）。
#
# 用法：
#   ./scripts/check-actions.sh                 # 检查本仓库
#   ./scripts/check-actions.sh --root DIR      # 指定仓库根（自测用）
#   ./scripts/check-actions.sh --selftest      # 合成 workflow，证明检查器会红
# 退出码：0 = 全部登记；1 = 有未登记/已回退的 action；2 = 输入缺失或格式变了。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

exec python3 - "$ROOT" "$@" <<'PY'
import contextlib
import io
import re
import sys
import tempfile
from pathlib import Path

# 每个版本都核对过 action.yml 的 `runs.using: node24`（或 composite 且无嵌套 action）。
# 原则：选**最低**的 Node 24 版本，减少无关行为变化；不要顺手升级到最新 major。
ALLOWED = {
    "Swatinem/rust-cache@v2",              # node24
    "actions/cache@v5",
    "actions/checkout@v5",
    "actions/download-artifact@v7",        # v6 仍是 node20，v7 才是 node24
    "actions/setup-node@v6",               # v5 也是 node24；v6 是「最低且不再默认开自动缓存」的版本
    "actions/upload-artifact@v6",          # v5 仍是 node20
    "dtolnay/rust-toolchain@master",       # composite，纯 shell
    "dtolnay/rust-toolchain@stable",       # composite，纯 shell
    "gitleaks/gitleaks-action@v3",         # v2 是 node20；v3 对个人或组织用户的输入无变化
    "googleapis/release-please-action@v5",
    "orhun/git-cliff-action@v4",           # composite，纯 shell
    "softprops/action-gh-release@v3",      # v1 是 node16，v2 还是 node20
    "taiki-e/install-action@nextest",      # composite，纯 shell
    "taiki-e/install-action@v2",           # composite，纯 shell
}

USES = re.compile(r"^\s*(?:-\s*)?uses:\s*(\S+)")


def scan(root: Path):
    wf = root / ".github" / "workflows"
    if not wf.is_dir():
        raise ValueError(f"没有 workflow 目录: {wf}")
    found = []
    for path in sorted(wf.glob("*.yml")) + sorted(wf.glob("*.yaml")):
        for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            code = line.split("#", 1)[0]
            m = USES.match(code)
            if m:
                found.append((path.relative_to(root).as_posix(), n, m.group(1)))
    if not found:
        raise ValueError(f"{wf} 里一条 uses: 都没找到——文件结构变了，不能判定为通过")
    return found


def check(root: Path) -> int:
    found = scan(root)
    bad = [(p, n, a) for p, n, a in found if a not in ALLOWED]
    if not bad:
        print(f"[check-actions] OK：{len(found)} 处 uses: 全部登记且为 Node 24/composite")
        return 0
    print("[check-actions] FAIL：以下 action 不在允许清单（可能是回退到 node20，也可能是新增未核对）:", file=sys.stderr)
    for p, n, a in bad:
        print(f"  {p}:{n}  {a}", file=sys.stderr)
        hint = "回退到 node20，改回允许清单里的版本" if re.sub(r"@v\d+$", "", a) in {
            re.sub(r"@v\d+$", "", x) for x in ALLOWED
        } else "新 action，先读它的 action.yml 确认 runs.using 是 node24"
        print(f"      → {hint}；确认后再登记到 scripts/check-actions.sh 的 ALLOWED", file=sys.stderr)
    return 1


def selftest() -> int:
    good = sorted(ALLOWED)[0]
    cases = [
        ("全部登记 → 放行", f"- uses: {good}\n", None, 0),
        ("已知 action 回退旧版本 → 拒绝", "- uses: actions/checkout@v4\n", "actions/checkout@v4", 1),
        ("新 action 未核对 → 拒绝", "- uses: evil/node20-action@v1\n", "evil/node20-action@v1", 1),
        ("没有 uses: → 输入错", "name: empty\n", "一条 uses: 都没找到", 2),
    ]
    failed = 0
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        wf = root / ".github" / "workflows"
        wf.mkdir(parents=True)
        f = wf / "x.yml"
        for desc, body, needle, want in cases:
            f.write_text(body, encoding="utf-8")
            got, buf = 0, io.StringIO()
            try:
                with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(buf):
                    got = check(root)
            except ValueError as e:
                got = 2
                print(e, file=buf)
            out = buf.getvalue()
            ok = got == want and (needle is None or needle in out)
            print(f"  {'OK  ' if ok else 'FAIL'}  {desc}: exit {got}（期望 {want}）")
            if not ok:
                print(f"       {out}")
                failed += 1
    if failed:
        print(f"[check-actions] selftest FAILED：{failed} 个场景没按预期反应", file=sys.stderr)
        return 1
    print("[check-actions] selftest OK：4 个场景全过")
    return 0


def main() -> int:
    args = sys.argv[2:]
    if "--selftest" in args:
        return selftest()
    root = Path(sys.argv[1])
    if "--root" in args:
        i = args.index("--root")
        if i + 1 >= len(args):
            print("--root 缺参数", file=sys.stderr)
            return 2
        root = Path(args[i + 1])
    try:
        return check(root)
    except ValueError as e:
        print(f"[check-actions] 输入错：{e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
PY
