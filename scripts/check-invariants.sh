#!/usr/bin/env bash
# 不变量与守卫的对齐检查：`invariants.toml` 里每条红线，都必须挂上真实存在的
# 守卫符号，且该守卫所在的门禁挂在 `just check` 的依赖链里。
#
# 为什么需要这道门禁：AGENTS.md 里的红线只是声明。assay 踩过一次真实失真——
# 文档写着「证明 ⊆ 证据有门禁复核」，实际没有任何检查守它，靠的是一句生成顺序
# 注释。把守卫删掉、改名、或从 check 链摘出去，本脚本会红。
#
# 边界：只证明「凭据存在、符号在、门禁挂在 check 上」，证明不了凭据充分。
# 守卫被改成恒真空壳，本脚本抓不到——靠守卫自带的可视自测和变异测试。
# 但「符号在、测试永远不跑」这一档是能机械抓的：守卫函数上的 `#[ignore]`、
# 条件 `#[cfg(...)]` 都会让符号继续存在而断言一次都不执行，见 guarded_attrs。
#
# 用法：
#   ./scripts/check-invariants.sh              # 检查本仓库
#   ./scripts/check-invariants.sh --selftest   # 合成仓库自测，证明检查器会红
#   ./scripts/check-invariants.sh --root DIR   # 指定仓库根（自测用）
# 退出码：0 = 全部对齐；1 = 有红线没被守住；2 = 输入缺失或格式变了。
set -euo pipefail

exec python3 - "$@" <<'PY'
import re
import sys
import tempfile
import tomllib
from pathlib import Path

KNOWN_KEYS = {"id", "title", "kind", "gate", "guard", "also", "why", "review", "max_manual"}


class BadInput(Exception):
    """输入缺失或格式变了：看不懂，不是门禁红。"""


def load_invariants(root: Path):
    path = root / "invariants.toml"
    if not path.is_file():
        raise BadInput(f"找不到 {path}")
    with path.open("rb") as fh:
        data = tomllib.load(fh)
    if "max_manual" not in data:
        raise BadInput("invariants.toml 缺少 max_manual：没有上限，manual 会变成默认状态")
    items = data.get("invariant")
    if not isinstance(items, list) or not items:
        raise BadInput("invariants.toml 里没有 [[invariant]] 条目")
    for it in items:
        unknown = set(it) - KNOWN_KEYS
        if unknown:
            raise BadInput(f"invariant {it.get('id')} 有未知字段 {sorted(unknown)}")
    return data["max_manual"], items


def has_symbol(path: Path, sym: str) -> bool:
    if not path.is_file():
        return False
    text = path.read_text(encoding="utf-8", errors="replace")
    # 整词匹配，避免 `truncation` 命中 `truncations`。
    return re.search(rf"(?<![A-Za-z0-9_]){re.escape(sym)}(?![A-Za-z0-9_])", text) is not None


def guarded_attrs(path: Path, sym: str) -> list[str]:
    """找出 `<sym>` 函数定义紧邻属性里的「永不运行」注解。

    `has_symbol` 只认字面：一个 `#[ignore]` 或条件 `#[cfg(...)]` 的守卫，符号照旧
    在文件里，但断言一次都不执行——凭据行会一直是绿的，红线却已经没人守。这是
    「把守卫改成恒真空壳」里唯一能纯文本判定的那一档。

    只看紧贴在 `fn <sym>(` 上方、连续且不含空行的属性行。注释/空行夹在中间就
    放弃判定：宁可漏报，也不要把「依赖某个 cfg 支持矩阵」的正当写法误判成缺陷。
    误判的代价比漏报高——它会逼人删掉合法的属性去哄脚本。
    """
    if not path.is_file():
        return []
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    pattern = re.compile(rf"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+{re.escape(sym)}\b")
    for i, line in enumerate(lines):
        if not pattern.search(line):
            continue
        attrs: list[str] = []
        j = i - 1
        while j >= 0 and lines[j].strip().startswith("#["):
            attrs.append(lines[j].strip())
            j -= 1
        return [
            a
            for a in attrs
            if "ignore" in a or a.startswith("#[cfg(") or a.startswith("#[cfg_attr(")
        ]
    return []


def parse_check_deps(root: Path) -> list[str]:
    """从 Justfile 取 `check:` 的直接依赖，递归展开到本地 recipe。

    moonpub 的 check 是 `check: fmt taplo-fmt clippy test deny typos`——
    守卫挂在 `test` 上，所以必须展开 `test:` 才知道它跑什么。
    """
    justfile = root / "Justfile"
    if not justfile.is_file():
        raise BadInput(f"找不到 {justfile}")
    recipes: dict[str, list[str]] = {}
    for line in justfile.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^([a-z][a-z0-9_-]*):(?:\s+(.*))?$", line)
        if m:
            recipes[m.group(1)] = (m.group(2) or "").split()
    if "check" not in recipes or not recipes["check"]:
        raise BadInput("Justfile 里 check: 没有依赖：空清单上的「全部通过」是假绿")

    seen: set[str] = set()
    def expand(name: str) -> set[str]:
        if name in seen:
            return set()
        seen.add(name)
        out = {name}
        for dep in recipes.get(name, []):
            if dep in recipes:
                out |= expand(dep)
        return out
    return sorted(expand("check"))


def check(root: Path) -> list[str]:
    problems: list[str] = []
    max_manual, items = load_invariants(root)
    deps = set(parse_check_deps(root))

    ids = [it.get("id") for it in items]
    if any(not isinstance(i, int) for i in ids):
        problems.append("每条 invariant 必须有整数 id")
    elif sorted(ids) != list(range(1, len(ids) + 1)):
        problems.append(f"id 必须连续从 1 开始，实际 {sorted(ids)}")

    manual = 0
    for it in items:
        ident = it.get("id")
        title = it.get("title")
        if not isinstance(title, str) or not title.strip():
            problems.append(f"#{ident} title 为空")

        kind = it.get("kind")
        if kind == "manual":
            manual += 1
            if not it.get("why") or not it.get("review"):
                problems.append(f"#{ident} manual 条目必须写 why 和 review")
            continue
        if kind != "auto":
            problems.append(f"#{ident} kind 只能是 auto/manual，实际 {kind!r}")
            continue

        gate = it.get("gate")
        if not isinstance(gate, str) or not gate:
            problems.append(f"#{ident} 缺少 gate")
        elif gate not in deps:
            problems.append(
                f"#{ident} 的 gate `{gate}` 不在 just check 依赖链里（当前: {sorted(deps)}）"
            )

        guards = [it.get("guard")] + list(it.get("also") or [])
        for spec in guards:
            if not isinstance(spec, str) or "::" not in spec:
                problems.append(f"#{ident} guard 格式必须是 文件::符号，实际 {spec!r}")
                continue
            rel, sym = spec.split("::", 1)
            guard_path = root / rel
            if not guard_path.is_file():
                problems.append(f"#{ident} 守卫文件不存在: {rel}")
            elif not has_symbol(guard_path, sym):
                problems.append(f"#{ident} 守卫符号不在 {rel} 里: {sym}")
            else:
                attrs = guarded_attrs(guard_path, sym)
                if attrs:
                    problems.append(
                        f"#{ident} 守卫 {rel}::{sym} 被注解成永不运行: {' '.join(attrs)}"
                        "（符号还在，断言一次都不跑）"
                    )

    if manual > max_manual:
        problems.append(f"manual 条目 {manual} 条，超过上限 {max_manual}；不能随手升上限")
    return problems


def selftest() -> int:
    """用合成仓库验证：10 种破坏都必须被拒绝，健康仓库必须通过。"""
    base = tomllib.loads((
        'max_manual = 2\n'
        '\n[[invariant]]\n'
        'id = 1\n'
        'title = "x"\n'
        'kind = "auto"\n'
        'gate = "test"\n'
        'guard = "tests/g.rs::guards_it"\n'
        '\n[[invariant]]\n'
        'id = 2\n'
        'title = "y"\n'
        'kind = "manual"\n'
        'why = "w"\n'
        'review = "r"\n'
    ))

    def make_repo(d, mutate):
        (d / "tests").mkdir(exist_ok=True)
        (d / "tests" / "g.rs").write_text("#[test]\nfn guards_it() {}\n", encoding="utf-8")
        (d / "Justfile").write_text("check: test fmt\ntest:\n    cargo nextest\nfmt:\n    cargo fmt\n", encoding="utf-8")
        data = {k: (v[:] if isinstance(v, list) else v) for k, v in base.items()}
        mutate(data, d)
        with (d / "invariants.toml").open("wb") as fh:
            tomllib_dumps(data, fh)

    scenarios = [
        ("健康仓库", lambda data, d: None, False),
        ("守卫文件不存在", lambda data, d: (d / "tests" / "g.rs").unlink(), True),
        ("守卫符号被改名", lambda data, d: (d / "tests" / "g.rs").write_text("fn other() {}", encoding="utf-8"), True),
        ("gate 摘出 check 链", lambda data, d: data.__setitem__("invariant", [{**data["invariant"][0], "gate": "deny"}, data["invariant"][1]]), True),
        ("id 不连续", lambda data, d: data["invariant"][1].__setitem__("id", 3), True),
        ("title 为空", lambda data, d: data["invariant"][0].__setitem__("title", ""), True),
        ("unknown 字段", lambda data, d: data["invariant"][0].__setitem__("typo", 1), True),
        ("manual 超上限", lambda data, d: data.__setitem__("max_manual", 0), True),
        ("check 依赖为空", lambda data, d: (d / "Justfile").write_text("check:\n", encoding="utf-8"), True),
        ("守卫被 #[ignore]", lambda data, d: (d / "tests" / "g.rs").write_text("#[test]\n#[ignore]\nfn guards_it() {}\n", encoding="utf-8"), True),
        ("守卫被条件 #[cfg]", lambda data, d: (d / "tests" / "g.rs").write_text("#[test]\n#[cfg(feature = \"slow\")]\nfn guards_it() {}\n", encoding="utf-8"), True),
    ]

    failed = 0
    with tempfile.TemporaryDirectory() as tmp:
        for i, (name, mutate, should_fail) in enumerate(scenarios):
            d = Path(tmp) / f"case{i}"
            d.mkdir()
            make_repo(d, mutate)
            # 门禁红（problems 非空）和输入错误（BadInput，exit 2）都算「被拒绝」。
            # 两者退出码不同：前者是红线没守住，后者是脚本看不懂格式。
            try:
                problems = check(d)
                rejected = bool(problems)
                detail = problems
            except BadInput as e:
                rejected = True
                detail = [f"BadInput: {e}"]
            ok = rejected == should_fail
            print(f"  {'OK ' if ok else 'BAD'} {name}: {'拒绝' if rejected else '放行'}")
            if not ok:
                failed += 1
                print(f"      detail={detail}")
    if failed:
        print(f"自测失败：{failed} 个场景未按预期反应")
        return 1
    print(f"自测通过：{len(scenarios)} 个场景全部按预期反应")
    return 0


def tomllib_dumps(data, fh):
    """极简 TOML 序列化，只覆盖自测用到的类型（str/int/list of dict）。"""
    scalars = []
    tables = []
    for k, v in data.items():
        if isinstance(v, list):
            for item in v:
                lines = []
                for ik, iv in item.items():
                    if isinstance(iv, str):
                        lines.append(f'{ik} = "{iv}"')
                    else:
                        lines.append(f"{ik} = {iv}")
                tables.append("[[invariant]]\n" + "\n".join(lines))
        elif isinstance(v, str):
            scalars.append(f'{k} = "{v}"')
        else:
            scalars.append(f"{k} = {v}")
    fh.write(("\n".join(scalars) + "\n\n" + "\n\n".join(tables) + "\n").encode("utf-8"))


def main() -> int:
    args = sys.argv[1:]
    if args == ["--selftest"]:
        return selftest()
    root = Path.cwd()
    if len(args) == 2 and args[0] == "--root":
        root = Path(args[1])
    elif args:
        print(f"用法: {sys.argv[0]} [--selftest | --root DIR]", file=sys.stderr)
        return 2
    try:
        problems = check(root)
    except BadInput as e:
        print(f"输入错误: {e}", file=sys.stderr)
        return 2
    if problems:
        print("不变量守卫未对齐：")
        for p in problems:
            print(f"  - {p}")
        return 1
    max_manual, items = load_invariants(root)
    auto = sum(1 for it in items if it.get("kind") == "auto")
    manual = sum(1 for it in items if it.get("kind") == "manual")
    print(f"不变量守卫对齐：{len(items)} 条（auto {auto} / manual {manual}，上限 {max_manual}）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
PY
