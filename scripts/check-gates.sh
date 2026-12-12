#!/usr/bin/env bash
# 门禁负向覆盖对账：`gates.toml` 必须和 Justfile 的 `check:` 依赖一一对应，
# 且每道门禁都登记了「怎么证明它会红」。
#
# 为什么需要这道门禁：常规测试证明「正常产物能通过」，但没人故意弄坏门禁时，
# 谁也不知道它到底拦不拦得住东西。assay 的 gate-negative.sh 要求每挂一道门禁
# 就登记覆盖方式，否则对账红。本脚本把这条思想降到 moonpub 的规模。
#
# 边界：只证明「每道门禁声明了覆盖方式、且表与 check 链一致」，不证明覆盖充分。
# 具体有效性由各门禁的 --selftest / 工具性质保证（见 gates.toml 的 why）。
#
# 用法：
# 除了 check 链的双向对账，本脚本还锁定 fast 与 check 的关系（图里 V1 规则包的
# 「单命令验收入口」）：fast 必须是 check 的真子集、必须含 test+invariants
# （防止快速档退化成「只查格式就报绿」的假安全感），且每道门禁用 gates.toml 的
# tier 字段声明属于 fast 还是 full-only。三者构成闭环，任一方漂移即红。
#
# 用法：
#   ./scripts/check-gates.sh              # 检查本仓库
#   ./scripts/check-gates.sh --selftest   # 合成仓库自测，证明检查器会红
#   ./scripts/check-gates.sh --root DIR   # 指定仓库根（自测用）
# 退出码：0 = 对账一致；1 = 有门禁没登记 / 登记不存在 / 覆盖方式不自洽 / fast 链漂移；2 = 输入缺失或格式变了。
set -euo pipefail

exec python3 - "$@" <<'PY'
import re
import sys
import tempfile
import tomllib
from pathlib import Path

KNOWN_KEYS = {"name", "coverage", "script", "why", "tier"}
COVERAGES = {"selftest", "tool", "runner", "manual"}
# tier 默认值是 fast；只有显式标 full 的门禁才被排除在快速档之外。
# 目前唯一的全量专属门禁是 deny：它查 Cargo.lock 的依赖漏洞/许可证，改 src 永远不改变结论。
TIERS = {"fast", "full"}


class BadInput(Exception):
    """输入缺失或格式变了：看不懂，不是门禁红。"""


def load_gates(root: Path):
    path = root / "gates.toml"
    if not path.is_file():
        raise BadInput(f"找不到 {path}")
    with path.open("rb") as fh:
        data = tomllib.load(fh)
    items = data.get("gate")
    if not isinstance(items, list) or not items:
        raise BadInput("gates.toml 里没有 [[gate]] 条目")
    for it in items:
        unknown = set(it) - KNOWN_KEYS
        if unknown:
            raise BadInput(f"gate {it.get('name')} 有未知字段 {sorted(unknown)}")
    return items


def check_deps(root: Path) -> tuple[list[str], list[str], set[str]]:
    """从 Justfile 取 `check:` 与 `fast:` 的直接依赖 recipe 名。"""
    justfile = root / "Justfile"
    if not justfile.is_file():
        raise BadInput(f"找不到 {justfile}")
    recipes: set[str] = set()
    deps: list[str] = []
    fast: list[str] = []
    for line in justfile.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^([a-z][a-z0-9_-]*):(?:\s+(.*))?$", line)
        if not m:
            continue
        name, tail = m.group(1), (m.group(2) or "").strip()
        recipes.add(name)
        if name == "check":
            deps = tail.split() if tail else []
        elif name == "fast":
            fast = tail.split() if tail else []
    if not deps:
        raise BadInput("Justfile 的 `check:` 没有依赖，无从对账")
    if not fast:
        raise BadInput("Justfile 的 `fast:` 没有依赖，快速档无从对账")
    return deps, fast, recipes


def check(root: Path) -> list[str]:
    problems: list[str] = []
    gates = load_gates(root)
    deps, fast_deps, recipes = check_deps(root)

    names = [it.get("name") for it in gates]
    # 名字必须是非空字符串、唯一
    seen: set[str] = set()
    for n in names:
        if not isinstance(n, str) or not n:
            problems.append(f"gate 缺少合法 name: {n!r}")
            continue
        if n in seen:
            problems.append(f"gate 名字重复: {n}")
        seen.add(n)

    dep_set = set(deps)
    gate_set = set(n for n in names if isinstance(n, str))
    # 双向对账
    for d in sorted(dep_set - gate_set):
        problems.append(f"`just check` 依赖 `{d}` 没有在 gates.toml 登记覆盖方式")
    for g in sorted(gate_set - dep_set):
        problems.append(f"gates.toml 登记了 `{g}`，但它不在 `just check` 依赖里")

    # ---- fast vs check 关系锁定 ----
    fast_set = set(fast_deps)
    # fast 里出现 check 没有的 recipe：快速档凭空多出一道门禁，check 反而漏了。
    for d in sorted(fast_set - dep_set):
        problems.append(f"`just fast` 依赖 `{d}`，但它不在 `just check` 依赖里")
    # fast 必须含这两道：没有 test 就发现不了行为回归，没有 invariants 就发现不了红线漂移。
    # 这两条把「快速档」钉在真验收上，而不是只查格式的假绿。
    for must in ("test", "invariants"):
        if must not in fast_set:
            problems.append(f"`just fast` 缺少必需门禁 `{must}`（快速档不许退化成只查格式）")
    # tier 与 fast 成员双向一致：标了 fast 的必须在 fast 链，标了 full 的必须不在。
    for it in gates:
        name = it.get("name")
        if not isinstance(name, str) or not name:
            continue
        tier = it.get("tier", "fast")
        if tier not in TIERS:
            problems.append(f"gate `{name}` tier={tier!r} 非法，须是 {sorted(TIERS)}")
            continue
        in_fast = name in fast_set
        if tier == "fast" and not in_fast:
            problems.append(f"gate `{name}` 标 tier=fast，但不在 `just fast` 依赖里")
        if tier == "full" and in_fast:
            problems.append(f"gate `{name}` 标 tier=full（全量专属），却出现在 `just fast` 依赖里")
    # fast 必须是真子集：若与 check 相等，全量档就失去意义（没有任何门禁是 full）。
    if fast_set == dep_set:
        problems.append("`just fast` 与 `just check` 依赖完全相同，全量档失去意义；至少一道门禁应标 tier=full")

    for it in gates:
        name = it.get("name", "?")
        cov = it.get("coverage")
        why = it.get("why", "")
        if cov not in COVERAGES:
            problems.append(f"gate `{name}` coverage={cov!r} 非法，须是 {sorted(COVERAGES)}")
        if not isinstance(why, str) or len(why.strip()) < 8:
            problems.append(f"gate `{name}` 的 why 太短或缺失，必须写清覆盖依据")
        # 名字必须对应一个真实 recipe
        if name in dep_set and name not in recipes:
            problems.append(f"gate `{name}` 在 check 依赖里却不是 Justfile recipe")
        script = it.get("script")
        if cov == "selftest":
            if not script:
                problems.append(f"gate `{name}` coverage=selftest 但没写 script 字段")
            else:
                sp = root / script
                if not sp.is_file():
                    problems.append(f"gate `{name}` 的 script 不存在: {script}")
                elif "--selftest" not in sp.read_text(encoding="utf-8", errors="replace"):
                    problems.append(
                        f"gate `{name}` 声明 selftest 覆盖，但 {script} 里找不到 --selftest 标志"
                    )
        elif script:
            problems.append(
                f"gate `{name}` coverage={cov} 不该带 script 字段（只有 selftest 需要）"
            )
    return problems


def make_repo(root: Path, mutate) -> None:
    """造一份最小合成仓库：Justfile + gates.toml + 一个带 --selftest 的脚本。"""
    root.mkdir(parents=True, exist_ok=True)
    (root / "Justfile").write_text(
        "fmt:\n    echo fmt\nclippy:\n    echo clippy\n"
        "test:\n    cargo nextest\n"
        "deny:\n    cargo deny check\n"
        "invariants:\n    ./scripts/check-invariants.sh\n"
        "fast: fmt clippy test invariants\n"
        "check: fmt clippy test deny invariants\n",
        encoding="utf-8",
    )
    (root / "scripts").mkdir(exist_ok=True)
    (root / "scripts" / "check-invariants.sh").write_text(
        "#!/usr/bin/env bash\n# supports --selftest\necho ok\n", encoding="utf-8"
    )
    gates = [
        '[[gate]]\nname = "fmt"\ncoverage = "tool"\nwhy = "cargo fmt --check 天然对坏输入红"',
        '[[gate]]\nname = "clippy"\ncoverage = "tool"\nwhy = "-D warnings 对任意警告红"',
        '[[gate]]\nname = "test"\ncoverage = "runner"\nwhy = "nextest 断言失败即红"',
        '[[gate]]\nname = "deny"\ncoverage = "tool"\ntier = "full"\nwhy = "cargo deny check 依赖违规即失败，改 src 不改变结论故只进全量"',
        '[[gate]]\nname = "invariants"\ncoverage = "selftest"\nscript = "scripts/check-invariants.sh"\nwhy = "check-invariants --selftest 合成破坏全拒"',
    ]
    (root / "gates.toml").write_text("\n\n".join(gates) + "\n", encoding="utf-8")
    mutate(root)


def selftest() -> int:
    # (名字, 破坏函数, 期望：True=应红)
    cases = [
        ("基线应绿", lambda r: None, False),
        ("check 依赖少登记一道", lambda r: (r / "gates.toml").write_text(
            (r / "gates.toml").read_text().replace(
                '[[gate]]\nname = "clippy"\ncoverage = "tool"\nwhy = "-D warnings 对任意警告红"\n\n', ""
            ), encoding="utf-8"), True),
        ("登记了不在 check 里的门禁", lambda r: (r / "gates.toml").write_text(
            (r / "gates.toml").read_text() + '\n[[gate]]\nname = "ghost"\ncoverage = "tool"\nwhy = "这个门禁根本不存在于 check 链"\n', encoding="utf-8"), True),
        ("coverage 非法", lambda r: (r / "gates.toml").write_text(
            (r / "gates.toml").read_text().replace('coverage = "tool"', 'coverage = "bogus"', 1), encoding="utf-8"), True),
        ("selftest 但脚本没有 --selftest 标志", lambda r: (r / "scripts" / "check-invariants.sh").write_text(
            "#!/usr/bin/env bash\necho ok\n", encoding="utf-8"), True),
        ("selftest 但缺 script 字段", lambda r: (r / "gates.toml").write_text(
            (r / "gates.toml").read_text().replace('script = "scripts/check-invariants.sh"\n', ""), encoding="utf-8"), True),
        ("tool 却带 script 字段", lambda r: (r / "gates.toml").write_text(
            (r / "gates.toml").read_text().replace(
                'name = "fmt"\ncoverage = "tool"', 'name = "fmt"\ncoverage = "tool"\nscript = "scripts/check-invariants.sh"', 1), encoding="utf-8"), True),
        ("why 太短", lambda r: (r / "gates.toml").write_text(
            (r / "gates.toml").read_text().replace('why = "cargo fmt --check 天然对坏输入红"', 'why = "x"', 1), encoding="utf-8"), True),
        ("fast 少了 test（退化成只查格式）", lambda r: (r / "Justfile").write_text(
            (r / "Justfile").read_text().replace("fast: fmt clippy test invariants", "fast: fmt clippy invariants"), encoding="utf-8"), True),
        ("fast 少了 invariants", lambda r: (r / "Justfile").write_text(
            (r / "Justfile").read_text().replace("fast: fmt clippy test invariants", "fast: fmt clippy test"), encoding="utf-8"), True),
        ("fast 混入 check 没有的门禁", lambda r: (r / "Justfile").write_text(
            (r / "Justfile").read_text().replace("fast: fmt clippy test invariants", "fast: fmt clippy test invariants ghost"), encoding="utf-8"), True),
        ("full 门禁被塞进 fast", lambda r: (r / "Justfile").write_text(
            (r / "Justfile").read_text().replace("fast: fmt clippy test invariants", "fast: fmt clippy test deny invariants"), encoding="utf-8"), True),
        ("deny 改标 fast（导致 fast==check）", lambda r: (r / "gates.toml").write_text(
            (r / "gates.toml").read_text().replace('name = "deny"\ncoverage = "tool"\ntier = "full"', 'name = "deny"\ncoverage = "tool"', 1), encoding="utf-8"), True),
        ("tier 值非法", lambda r: (r / "gates.toml").write_text(
            (r / "gates.toml").read_text().replace('tier = "full"', 'tier = "bogus"', 1), encoding="utf-8"), True),
    ]
    failed = 0
    with tempfile.TemporaryDirectory() as tmp:
        for i, (name, mutate, should_be_red) in enumerate(cases):
            d = Path(tmp) / f"case{i}"
            make_repo(d, mutate)
            problems = check(d)
            got_red = bool(problems)
            ok = got_red == should_be_red
            print(f"  {'OK ' if ok else 'BAD'} {name}: {'红' if got_red else '绿'}")
            if not ok:
                failed += 1
                print(f"      problems={problems}")
    return 1 if failed else 0


def main() -> int:
    args = sys.argv[1:]
    if "--selftest" in args:
        return selftest()
    root = Path.cwd()
    if "--root" in args:
        idx = args.index("--root")
        if idx + 1 >= len(args):
            raise BadInput("--root 需要一个目录参数")
        root = Path(args[idx + 1])
    try:
        problems = check(root)
    except BadInput as exc:
        print(f"[check-gates] 输入问题：{exc}", file=sys.stderr)
        return 2
    if problems:
        print(f"[check-gates] 发现 {len(problems)} 处门禁对账问题：", file=sys.stderr)
        for p in problems:
            print(f"  - {p}", file=sys.stderr)
        return 1
    print(f"[check-gates] OK：{len(load_gates(root))} 道门禁与 check 链一致、均有覆盖方式")
    return 0


if __name__ == "__main__":
    sys.exit(main())
PY
