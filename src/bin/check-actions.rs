//! GitHub Actions runtime gate — Rust rewrite of scripts/check-actions.sh.
//!
//! Every `uses:` in .github/workflows must be registered in ALLOWED. Node-20
//! actions silently run on Node 24 with only a warning, so a one-time upgrade
//! is not enough — a pinned allowlist makes regressions (and unvetted additions)
//! fail loudly. The allowlist is pinned because a one-time upgrade is not
//! enough: Node-20 actions still run, just with a warning.
//!
//! Every `${{ ... }}` in a workflow must also survive GitHub's expression
//! parser. An empty one (`${{ }}`) written inside a `run:` block kills the
//! **whole file** — the symptom is a run with zero jobs plus `no checks
//! reported` on the PR, i.e. a gate that silently never executes. This rule
//! skips YAML-level comments (stripped before evaluation) but keeps shell
//! comments inside block scalars (they are string data and do get evaluated),
//! because getting that boundary wrong makes the gate fire on harmless prose.
//!
//! This binary never goes online; it only checks registration and file shape.
//!
//! Exit codes mirror the original shell/Python checker:
//!   0 = all registered and every interpolation parseable;
//!   1 = an unregistered/rolled-back action, or a workflow GitHub cannot parse;
//!   2 = bad input.
//! The shell shim execs this binary so CI keeps its existing path.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Each version was vetted against its action.yml `runs.using: node24` (or
/// composite with no nested actions). Rule: pick the LOWEST Node-24 version.
const ALLOWED: &[&str] = &[
    "Swatinem/rust-cache@v2",
    "actions/cache@v5",
    "actions/checkout@v5",
    "actions/download-artifact@v7", // v6 still node20
    "actions/setup-node@v6",        // lowest that no longer auto-enables cache
    "actions/upload-artifact@v6",   // v5 still node20
    "dtolnay/rust-toolchain@master",
    "dtolnay/rust-toolchain@stable",
    "gitleaks/gitleaks-action@v3", // v2 is node20
    "googleapis/release-please-action@v5",
    "orhun/git-cliff-action@v4",
    "softprops/action-gh-release@v3", // v1 node16, v2 node20
    "taiki-e/install-action@nextest",
    "taiki-e/install-action@v2",
];

/// (relative workflow path, 1-based line number, action reference)
type Found = (String, usize, String);

/// (relative workflow path, 1-based line number, why GitHub rejects it)
type Problem = (String, usize, String);

/// Workflow files in the original checker's order (`sorted(*.yml)` then
/// `sorted(*.yaml)`). Both rules must read exactly the same tree: if one of
/// them globbed on its own, a restructured directory could make the other rule
/// silently scan nothing while still printing OK.
fn workflow_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let wf = root.join(".github").join("workflows");
    if !wf.is_dir() {
        return Err(format!("没有 workflow 目录: {}", wf.display()));
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for ext in ["yml", "yaml"] {
        let mut group: Vec<PathBuf> = fs::read_dir(&wf)
            .map_err(|e| format!("读 workflow 目录失败: {e}"))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|x| x.to_str()) == Some(ext))
            .collect();
        group.sort();
        files.extend(group);
    }
    Ok(files)
}

fn rel_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Strip a trailing `@vN` suffix so a rolled-back version can be recognised
/// as "known action, wrong version" rather than "brand-new action".
fn action_base(action: &str) -> &str {
    if let Some(at) = action.rfind('@') {
        let suffix = &action[at + 1..];
        if let Some(d) = suffix.strip_prefix('v')
            && !d.is_empty()
            && d.chars().all(|c| c.is_ascii_digit())
        {
            return &action[..at];
        }
    }
    action
}

/// Equivalent of Python `^\s*(?:-\s*)?uses:\s*(\S+)` applied to a comment-stripped line.
fn parse_uses(line: &str) -> Option<&str> {
    let code = line.split('#').next().unwrap_or(line);
    let s = code.trim_start();
    let s = s.strip_prefix('-').map(str::trim_start).unwrap_or(s);
    let rest = s.strip_prefix("uses:")?.trim_start();
    rest.split_whitespace().next()
}

fn scan(root: &Path) -> Result<Vec<Found>, String> {
    let files = workflow_files(root)?;
    let mut found = Vec::new();
    for path in files {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("读 {} 失败: {e}", path.display()))?;
        for (n, line) in text.lines().enumerate() {
            if let Some(action) = parse_uses(line) {
                found.push((rel_path(root, &path), n + 1, action.to_owned()));
            }
        }
    }
    if found.is_empty() {
        return Err(format!(
            "{} 里一条 uses: 都没找到——文件结构变了，不能判定为通过",
            root.join(".github").join("workflows").display()
        ));
    }
    Ok(found)
}

/// Does this line open a YAML block scalar (`run: |`, `if: >-`, `default: |+`)?
/// Returns the key's indent, which is what the block's content must exceed.
fn opens_block_scalar(line: &str) -> Option<usize> {
    let body = line.trim_start();
    if body.is_empty() || body.starts_with('#') {
        return None;
    }
    let head = line.trim_end().trim_end_matches(['-', '+']).trim_end();
    let ch = head.chars().last()?;
    if ch != '|' && ch != '>' {
        return None;
    }
    if !head[..head.len() - ch.len_utf8()].trim_end().ends_with(':') {
        return None;
    }
    Some(line.len() - body.len())
}

/// `(interpolations examined, problems)` for one workflow file.
///
/// Actions evaluates every string value, and a `#` at the start of a line
/// inside a `run:` block is only a shell comment — it is still part of that
/// value and still parsed. A `#` at the YAML level is stripped before
/// evaluation, so flagging it would make this gate fire on harmless prose.
fn expression_problems(rel: &str, text: &str) -> (usize, Vec<Problem>) {
    let mut checked = 0;
    let mut problems: Vec<Problem> = Vec::new();
    let mut block_indent: Option<usize> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let indent = line.len() - line.trim_start().len();
        let in_block = match block_indent {
            Some(key) if line.trim().is_empty() || indent > key => true,
            Some(_) => {
                block_indent = None;
                false
            }
            None => false,
        };
        let scope = if in_block {
            line.to_owned()
        } else if let Some(key) = opens_block_scalar(line) {
            block_indent = Some(key);
            continue;
        } else {
            line.split('#').next().unwrap_or(line).to_owned()
        };
        let mut from = 0;
        while let Some(off) = scope[from..].find("${{") {
            let inner_from = from + off + 3;
            checked += 1;
            let Some(width) = scope[inner_from..].find("}}") else {
                problems.push((
                    rel.to_owned(),
                    n + 1,
                    "插值 `${{` 没有在本行闭合".to_owned(),
                ));
                break;
            };
            if scope[inner_from..inner_from + width].trim().is_empty() {
                problems.push((
                    rel.to_owned(),
                    n + 1,
                    "插值表达式是空的，GitHub 会判整个文件无效".to_owned(),
                ));
            }
            from = inner_from + width + 2;
        }
    }
    (checked, problems)
}

fn expression_findings(root: &Path) -> Result<(usize, Vec<Problem>), String> {
    let mut checked = 0;
    let mut problems = Vec::new();
    for path in workflow_files(root)? {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("读 {} 失败: {e}", path.display()))?;
        let (c, p) = expression_problems(&rel_path(root, &path), &text);
        checked += c;
        problems.extend(p);
    }
    Ok((checked, problems))
}

fn unregistered(found: &[Found]) -> Vec<&Found> {
    found
        .iter()
        .filter(|(_, _, a)| !ALLOWED.contains(&a.as_str()))
        .collect()
}

fn hint(action: &str) -> &'static str {
    let base = action_base(action);
    if ALLOWED.iter().any(|a| action_base(a) == base) {
        "回退到 node20，改回允许清单里的版本"
    } else {
        "新 action，先读它的 action.yml 确认 runs.using 是 node24"
    }
}

/// 把两类缺陷拼成给用户看的行。`check` 只决定退码，这里决定「说不说得清是哪一条」。
///
/// 抽成纯函数的理由（实测 `check` 里 243:8 / 255:8 两条 `delete !` 存活）：段落开关
/// 留在 `check` 里就退化成只能肉眼复查的东西 —— 退码由 `bad.is_empty() && exprs
/// .is_empty()` 决定，把这两个 `!` 拿掉，门禁照样红得正确，却一个字都不告诉用户
/// 是哪个文件哪一行。而指到 `文件:行` 正是这道门禁的全部价值。
fn failure_report(bad: &[Found], exprs: &[Problem]) -> Vec<String> {
    let mut lines = Vec::new();
    if !bad.is_empty() {
        lines.push(
            "[check-actions] FAIL：以下 action 不在允许清单（可能是回退到 node20，也可能是新增未核对）:"
                .to_owned(),
        );
        for (p, n, a) in bad {
            lines.push(format!("  {p}:{n}  {a}"));
            lines.push(format!(
                "      → {}；确认后再登记到 scripts/check-actions.sh 的 ALLOWED",
                hint(a)
            ));
        }
    }
    if !exprs.is_empty() {
        lines.push(
            "[check-actions] FAIL：以下插值 GitHub 解析不了——整个 workflow 不会被调度，".to_owned(),
        );
        lines.push(
            "            现场只有一个 0 个 job 的失败 run（提示 workflow file issue）+ PR 上 no checks reported:"
                .to_owned(),
        );
        for (p, n, m) in exprs {
            lines.push(format!("  {p}:{n}  {m}"));
        }
    }
    lines
}

/// Returns the process exit code; prints to stdout/stderr like the original.
fn check(root: &Path) -> Result<i32, String> {
    let found = scan(root)?;
    let (checked, exprs) = expression_findings(root)?;
    // 收回 owned 副本只为了 `failure_report` 的入参形状是 `&[Found]`：让它去接
    // `&[&Found]` 会把「报告段落开关」和一层借用混进同一处改动，测试也得跟着造
    // `Vec<&Found>`。条目数是个位数，克隆不是热点。
    let bad: Vec<Found> = unregistered(&found).into_iter().cloned().collect();
    if bad.is_empty() && exprs.is_empty() {
        println!(
            "[check-actions] OK：{} 处 uses: 全部登记且为 Node 24/composite，{} 处插值表达式全部可解析",
            found.len(),
            checked
        );
        return Ok(0);
    }
    for line in failure_report(&bad, &exprs) {
        eprintln!("{line}");
    }
    Ok(1)
}

// ---------------------------------------------------------------------------
// Selftest + focused tests on the pure predicates (red/green alone can hide a
// broken predicate when several fire together — see check-gates.rs lesson).
// ---------------------------------------------------------------------------

fn write_workflow(root: &Path, body: &str) {
    let wf = root.join(".github").join("workflows");
    fs::create_dir_all(&wf).expect("create synthetic workflows dir");
    fs::write(wf.join("x.yml"), body).expect("write synthetic workflow");
}

/// One synthetic repository state and how both rules must react to it.
///
/// `expr` is checked against the pure predicate rather than the process output:
/// an exit code of 1 can come from either rule, so without it a red scenario
/// could be satisfied by the wrong one firing.
struct Scenario {
    desc: &'static str,
    body: String,
    want: i32,
    /// action the `uses:` rule must name (None = that rule stays silent)
    action: Option<&'static str>,
    /// substring the interpolation rule must report (None = it reports nothing)
    expr: Option<&'static str>,
}

/// A plain literal so the `${{ }}` inside it survives verbatim (in a `format!`
/// string that pair would collapse to `${ }` and the scenario would test
/// nothing at all — which is exactly how this case first shipped broken).
const YAML_COMMENT_EXAMPLE: &str = "# 举例 ${{ }} 不该被算成缺陷\n";

/// A minimal two-step workflow body: the `uses:` line must stay registered so
/// that in every interpolation scenario a red exit code can only come from the
/// interpolation rule. `tail` is a plain string literal, so `${{ }}` inside it
/// needs no brace escaping.
fn steps(good: &str, tail: &str) -> String {
    format!("jobs:\n  j:\n    steps:\n      - uses: {good}\n{tail}")
}

/// The `uses:` allowlist half of the matrix.
fn allowlist_cases(good: &str) -> Vec<Scenario> {
    vec![
        Scenario {
            desc: "全部登记 → 放行",
            body: format!("- uses: {good}\n"),
            want: 0,
            action: None,
            expr: None,
        },
        Scenario {
            desc: "已知 action 回退旧版本 → 拒绝",
            body: "- uses: actions/checkout@v4\n".to_owned(),
            want: 1,
            action: Some("actions/checkout@v4"),
            expr: None,
        },
        Scenario {
            desc: "新 action 未核对 → 拒绝",
            body: "- uses: evil/node20-action@v1\n".to_owned(),
            want: 1,
            action: Some("evil/node20-action@v1"),
            expr: None,
        },
        Scenario {
            desc: "没有 uses: → 输入错",
            body: "name: empty\n".to_owned(),
            want: 2,
            action: None,
            expr: None,
        },
    ]
}

/// The interpolation half: the two shapes GitHub rejects, plus the three green
/// halves that keep the `#` boundary honest. A green case with no `${{` in it
/// at all would pass vacuously, so `the_scenario_matrix_carries_every_group`
/// asserts every one of them really carries an interpolation to look at.
fn interpolation_cases(good: &str) -> Vec<Scenario> {
    // The real 2026-12-17 shape: a shell comment documenting the syntax inside
    // `run: |`. GitHub still evaluates it.
    vec![
        Scenario {
            desc: "run 块里的空插值 → 拒绝",
            body: steps(
                good,
                "        run: |\n          # 写法是 ${{ }} 这样\n          echo hi\n",
            ),
            want: 1,
            action: None,
            expr: Some("空的"),
        },
        Scenario {
            desc: "run 块里插值未闭合 → 拒绝",
            body: steps(good, "        run: |\n          echo \"${{ matrix.a\"\n"),
            want: 1,
            action: None,
            expr: Some("没有在本行闭合"),
        },
        // Both green halves are load-bearing: without them the rule could be
        // widened until it red-flags every `#`, i.e. a gate nobody can pass.
        Scenario {
            desc: "YAML 注释里的空插值 → 不误伤",
            body: YAML_COMMENT_EXAMPLE.to_owned() + &steps(good, "        run: echo ok\n"),
            want: 0,
            action: None,
            expr: None,
        },
        Scenario {
            desc: "run 块结束后的 YAML 注释 → 不误伤",
            body: steps(
                good,
                "        run: |\n          echo ok\n      # 块已结束：${{ }}\n",
            ),
            want: 0,
            action: None,
            expr: None,
        },
        // 缩进「恰好等于键」的那一档单独有一条：块靠 `indent > key` 结束，写成
        // `>=` 只影响同级行，少了这个形状就两个判据在真实矩阵上完全同输入（实测
        // 161:59 存活）。同级 YAML 注释是真实写法（与上一个键对齐），不是虚构形状。
        Scenario {
            desc: "与块键同缩进的 YAML 注释 → 不误伤",
            body: steps(
                good,
                "        run: |\n          echo ok\n        # 与 run: 同级：${{ }}\n",
            ),
            want: 0,
            action: None,
            expr: None,
        },
        Scenario {
            desc: "正常插值 → 放行",
            body: format!(
                "jobs:\n  j:\n    if: ${{{{ github.ref == 'refs/heads/main' }}}}\n    steps:\n      - uses: {good}\n        run: |\n          echo \"${{{{ runner.os }}}}\"\n"
            ),
            want: 0,
            action: None,
            expr: None,
        },
    ]
}

fn scenario_cases(good: &str) -> Vec<Scenario> {
    let mut cases = allowlist_cases(good);
    cases.extend(interpolation_cases(good));
    cases
}

/// 一条场景到底算不算过：退码对齐 **且** 两条规则各自「点名 / 沉默」。
///
/// 抽出来是为了能被喂错答案。只在真实矩阵上跑 `selftest` 时，把 `got == 2` 之类反向
/// 写法、或把两个合取放宽成析取，都不会让任何东西变红（实测 `selftest` 内部存活 8 条），
/// 因为真实矩阵里根本不存在「红对了，但是被另一条规则冒充的」这种形状。
/// 判据是：`want == 1` 且点名了 action 的场景，必须真的在 `uses:` 清单里看见它，
/// 而不是靠插值规则的红凑够退码。
///
/// 这里刻意**不**给「退码 2 时免掉点名」开洞：矩阵里唯一 `want: 2` 的场景本来就没有
/// action 可点名（`action: None`），那个洞在真实输入下永不触发，只会变成变异体的藏身处。
/// 将来真要加「输入错但仍要点名」的场景，让它在这里红一次再说。
fn scenario_passes(s: &Scenario, got: i32, found: &[Found], problems: &[Problem]) -> bool {
    let action_ok = s
        .action
        .is_none_or(|n| unregistered(found).iter().any(|(_, _, a)| a == n));
    let expr_ok = match s.expr {
        Some(needle) => problems.iter().any(|(_, _, p)| p.contains(needle)),
        None => problems.is_empty(),
    };
    got == s.want && action_ok && expr_ok
}

/// 跑一张场景表，返回 `(没按预期反应的条数, 逐条输出行)`。
///
/// 场景表是入参而不是写死在这里：这样测试才能递进一条被改坏的期望，证明计数真的会动。
fn run_matrix(cases: &[Scenario]) -> (usize, Vec<String>) {
    let mut failed = 0;
    let mut lines: Vec<String> = Vec::new();
    let tmp = tempfile::tempdir().expect("create selftest tempdir");
    for s in cases {
        write_workflow(tmp.path(), &s.body);
        let got = match check(tmp.path()) {
            Ok(code) => code,
            Err(msg) => {
                lines.push(msg);
                2
            }
        };
        let (checked, problems) = expression_findings(tmp.path()).unwrap_or((0, Vec::new()));
        let found = scan(tmp.path()).unwrap_or_default();
        // Recheck by scanning: the messages go to stderr, so assert the right
        // predicate caught it instead of capturing streams.
        let ok = scenario_passes(s, got, &found, &problems);
        lines.push(format!(
            "  {}  {}: exit {}（期望 {}），插值 {} 处 / 报告 {} 条",
            if ok { "OK  " } else { "FAIL" },
            s.desc,
            got,
            s.want,
            checked,
            problems.len()
        ));
        if !ok {
            failed += 1;
        }
    }
    (failed, lines)
}

/// 失败条数到进程退码的换算。单独成一个函数，是为了让「有失败却返回 0」这类
/// 反向错误可断言（实测 `selftest` 里 `failed > 0` 改成 `failed < 0` 无人发现）。
fn selftest_code(failed: usize) -> i32 {
    i32::from(failed > 0)
}

fn selftest() -> i32 {
    let good = ALLOWED.first().copied().unwrap_or("");
    let cases = scenario_cases(good);
    let (failed, lines) = run_matrix(&cases);
    for line in &lines {
        println!("{line}");
    }
    if failed == 0 {
        println!("[check-actions] selftest OK：{} 个场景全过", cases.len());
    } else {
        eprintln!("[check-actions] selftest FAILED：{failed} 个场景没按预期反应");
    }
    selftest_code(failed)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--selftest") {
        std::process::exit(selftest());
    }
    // The shim passes the repository root as the first positional argument,
    // matching the original script's `sys.argv[1]`. --root overrides it.
    let mut root = args.first().cloned().unwrap_or_else(|| ".".to_owned());
    if let Some(idx) = args.iter().position(|a| a == "--root") {
        match args.get(idx + 1) {
            Some(p) => root = p.clone(),
            None => {
                eprintln!("--root 缺参数");
                std::process::exit(2);
            }
        }
    }
    match check(Path::new(&root)) {
        Ok(code) => std::process::exit(code),
        Err(msg) => {
            eprintln!("[check-actions] 输入错：{msg}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_uses_matches_original_regex() {
        assert_eq!(
            parse_uses("- uses: actions/checkout@v5"),
            Some("actions/checkout@v5")
        );
        assert_eq!(parse_uses("  uses: foo/bar@v1"), Some("foo/bar@v1"));
        assert_eq!(parse_uses("    - uses: x/y@z  # note"), Some("x/y@z"));
        assert_eq!(parse_uses("  - name: uses: not-a-step"), None);
        assert_eq!(parse_uses("run: echo uses: foo"), None);
        assert_eq!(parse_uses("# - uses: commented@v1"), None);
    }

    #[test]
    fn action_base_strips_only_v_number() {
        assert_eq!(action_base("actions/checkout@v4"), "actions/checkout");
        assert_eq!(action_base("actions/checkout@v5"), "actions/checkout");
        assert_eq!(
            action_base("dtolnay/rust-toolchain@stable"),
            "dtolnay/rust-toolchain@stable"
        );
        assert_eq!(
            action_base("taiki-e/install-action@nextest"),
            "taiki-e/install-action@nextest"
        );
        assert_eq!(action_base("foo/bar@main"), "foo/bar@main");
    }

    #[test]
    fn hint_distinguishes_rollback_from_new_action() {
        assert!(hint("actions/checkout@v4").contains("回退到 node20"));
        assert!(hint("evil/node20-action@v1").contains("新 action"));
    }

    #[test]
    fn baseline_and_regression_scenarios() {
        let tmp = tempfile::tempdir().unwrap();
        write_workflow(tmp.path(), "- uses: actions/checkout@v5\n");
        assert_eq!(check(tmp.path()).unwrap(), 0);
        assert!(unregistered(&scan(tmp.path()).unwrap()).is_empty());

        write_workflow(tmp.path(), "- uses: actions/checkout@v4\n");
        assert_eq!(check(tmp.path()).unwrap(), 1);
        let found = scan(tmp.path()).unwrap();
        let bad = unregistered(&found);
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].2, "actions/checkout@v4");
        assert!(hint(&bad[0].2).contains("回退到 node20"));

        write_workflow(tmp.path(), "- uses: evil/node20-action@v1\n");
        assert_eq!(check(tmp.path()).unwrap(), 1);
        let found = scan(tmp.path()).unwrap();
        let bad = unregistered(&found);
        assert_eq!(bad[0].2, "evil/node20-action@v1");
        assert!(hint(&bad[0].2).contains("新 action"));
    }

    #[test]
    fn no_uses_is_bad_input() {
        let tmp = tempfile::tempdir().unwrap();
        write_workflow(tmp.path(), "name: empty\n");
        let err = scan(tmp.path()).unwrap_err();
        assert!(err.contains("一条 uses: 都没找到"), "{err}");
    }

    #[test]
    fn selftest_scenarios_all_pass() {
        assert_eq!(selftest(), 0);
    }

    /// The matrix is itself a guard. `selftest_scenarios_all_pass` only proves
    /// that the scenarios which *exist* behave as declared, so a scenario
    /// silently dropped — or a green case whose body lost its `${{` — would
    /// shrink the evidence without turning anything red.
    #[test]
    fn the_scenario_matrix_carries_every_group() {
        let good = ALLOWED.first().copied().unwrap_or("");
        let allowlist = allowlist_cases(good);
        let interpolation = interpolation_cases(good);
        let all = scenario_cases(good);

        assert_eq!(allowlist.len(), 4, "uses: 那半边的场景数变了");
        assert_eq!(interpolation.len(), 6, "插值那半边的场景数变了");
        assert_eq!(all.len(), allowlist.len() + interpolation.len());

        // 三种退码都还得有场景：绿 1 / 红 2 / 输入错 1
        assert_eq!(allowlist.iter().filter(|s| s.want == 0).count(), 1);
        assert_eq!(allowlist.iter().filter(|s| s.want == 1).count(), 2);
        assert_eq!(allowlist.iter().filter(|s| s.want == 2).count(), 1);
        assert!(
            allowlist.iter().all(|s| s.want != 1 || s.action.is_some()),
            "红场景必须点名是哪个 action，否则另一条规则的红可以冒充它"
        );

        assert_eq!(
            interpolation.iter().filter(|s| s.want == 1).count(),
            2,
            "GitHub 拒绝的形状就两种：空插值、未闭合"
        );
        assert_eq!(
            interpolation.iter().filter(|s| s.want == 0).count(),
            4,
            "防误伤的绿边界场景四条（YAML 注释、块结束后的注释、与键同缩进的注释、正常插值），少一条判据就能被放宽成处处红"
        );
        assert!(
            interpolation
                .iter()
                .all(|s| s.expr.is_some() == (s.want == 1)),
            "红场景要带 expr 断言，绿场景不能带"
        );
        // Vacuity guard: a green interpolation case whose body no longer carries
        // an interpolation asserts nothing about the `#` boundary it names.
        for s in &interpolation {
            assert!(
                s.body.contains("${{"),
                "插值场景「{}」的 body 里没有插值可看，等于没测",
                s.desc
            );
        }

        let mut descs: Vec<&str> = all.iter().map(|s| s.desc).collect();
        descs.sort_unstable();
        let n = descs.len();
        descs.dedup();
        assert_eq!(descs.len(), n, "场景描述重复：有一条被复制粘贴顶替了");
    }

    #[test]
    fn block_scalar_detection_ignores_lookalikes() {
        assert_eq!(opens_block_scalar("        run: |"), Some(8));
        assert_eq!(opens_block_scalar("      - run: >-"), Some(6));
        assert_eq!(opens_block_scalar("          # 注释里有个 run: |"), None);
        assert_eq!(opens_block_scalar("        name: a | b"), None);
        assert_eq!(opens_block_scalar("        run: echo a | b"), None);
        assert_eq!(opens_block_scalar("      if: x && y"), None);
    }

    #[test]
    fn interpolations_inside_a_run_block_are_scanned() {
        let body = steps(
            "actions/checkout@v5",
            "        run: |\n          # 说明 ${{ }}\n          echo \"${{ matrix.a\"\n",
        );
        let (checked, problems) = expression_problems("x.yml", &body);
        assert_eq!(checked, 2, "两条都得数到：{problems:?}");
        assert_eq!(problems.len(), 2, "{problems:?}");
        // 行号必须指到 run 块里那两条（第 6、第 7 行），不能指到 run: | 本身
        assert_eq!(problems[0].1, 6, "{problems:?}");
        assert_eq!(problems[1].1, 7, "{problems:?}");
        assert!(problems[0].2.contains("空的"), "{}", problems[0].2);
        assert!(
            problems[1].2.contains("没有在本行闭合"),
            "{}",
            problems[1].2
        );
    }

    #[test]
    fn yaml_level_comments_are_not_evaluated() {
        let body = "# 举例 ${{ }}\njobs:\n  j:\n    steps:\n      - uses: x/y@v1  # 也是 ${{ }}\n        if: ${{ needs.a.outputs.b }}\n";
        let (checked, problems) = expression_problems("x.yml", body);
        assert_eq!(problems, Vec::new(), "YAML 注释不该被判无效");
        assert_eq!(checked, 1, "只有 if: 那行算一次插值");
    }

    #[test]
    fn block_scalar_ends_when_a_line_dedents() {
        let body = "jobs:\n  j:\n    steps:\n      - uses: actions/checkout@v5\n        run: |\n          echo ok\n      # 块已结束：${{ }}\n      - run: |\n          echo \"${{ }}\"\n";
        let (checked, problems) = expression_problems("x.yml", body);
        assert_eq!(checked, 1, "第 7 行在块外，不该被数进来");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].1, 9, "{problems:?}");
    }

    #[test]
    fn ordinary_expressions_are_left_alone() {
        let body = "jobs:\n  j:\n    if: ${{ github.ref == 'refs/heads/main' }}\n    env:\n      T: ${{ secrets.GITHUB_TOKEN }}\n    steps:\n      - run: >-\n          echo ${{ matrix.os }}\n";
        let (checked, problems) = expression_problems("y.yml", body);
        assert_eq!(checked, 3, "三处都该扫到");
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn the_real_repository_scans_many_expressions_and_reports_nothing() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let (checked, problems) = expression_findings(root).expect("real repo workflows");
        assert!(
            checked >= 20,
            "真实仓库只数到 {checked} 处插值——判据可能已经不工作了"
        );
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn both_rules_report_the_same_workflow_file() {
        // 两条规则必须走同一套文件发现逻辑：一个扫得到而另一个扫不到，
        // 就是「一边红一边默」的假绿形状。
        let tmp = tempfile::tempdir().unwrap();
        write_workflow(
            tmp.path(),
            "- uses: actions/checkout@v4\n        run: |\n          echo \"${{ }}\"\n",
        );
        let found = scan(tmp.path()).unwrap();
        let bad = unregistered(&found);
        let (_, problems) = expression_findings(tmp.path()).unwrap();
        assert_eq!(bad.len(), 1, "uses 规则应报一条");
        assert_eq!(problems.len(), 1, "插值规则应报一条");
        assert_eq!(bad[0].0, problems[0].0, "两条规则指向了不同文件");
        assert_eq!(check(tmp.path()).unwrap(), 1);
    }

    /// 两条规则共用的文件发现逻辑：必须**只**收 `*.yml` 然 `*.yaml`，而且两组
    /// 按原检查器的顺序。扩展名比较反过来写（`==`→`!=`）在本仓现有测试上看不
    /// 出差别：目录里只有 `.yml` 时，“不是 yaml”恰好还是全部文件。而一旦漏扫
    /// 一类扩展名，两条规则就会「一边红一边默」。
    #[test]
    fn workflow_files_takes_exactly_yaml_files_grouped_by_extension() {
        let tmp = tempfile::tempdir().unwrap();
        let wf = tmp.path().join(".github").join("workflows");
        fs::create_dir_all(&wf).unwrap();
        for name in ["b.yaml", "a.yml", "c.yml", "notes.md", "d.yml.bak"] {
            fs::write(wf.join(name), "- uses: actions/checkout@v5\n").unwrap();
        }
        let got: Vec<String> = workflow_files(tmp.path())
            .unwrap()
            .iter()
            .map(|p| {
                p.file_name()
                    .expect("file name")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(
            got,
            ["a.yml", "c.yml", "b.yaml"],
            "先 *.yml 后 *.yaml，其它扩展名一个都不能收"
        );
    }

    /// 门禁产出的价信就是 `文件:行`。两条规则只互比相对位置不够：同一个错两边
    /// 错得一样就仍是「相等」（实测 rel_path 整体换成空串或 `"xyzzy"` 都存活）。
    #[test]
    fn reports_name_the_workflow_path_and_the_line() {
        let tmp = tempfile::tempdir().unwrap();
        write_workflow(
            tmp.path(),
            "name: x\njobs:\n  j:\n    steps:\n      - uses: actions/checkout@v4\n",
        );
        let found = scan(tmp.path()).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, ".github/workflows/x.yml", "{found:?}");
        assert_eq!(
            found[0].1, 5,
            "行号是 1-based，指到 uses: 那一行：{found:?}"
        );

        write_workflow(
            tmp.path(),
            "- uses: actions/checkout@v5\n        run: |\n          echo \"${{ }}\"\n",
        );
        let (_, problems) = expression_findings(tmp.path()).unwrap();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].0, ".github/workflows/x.yml", "{problems:?}");
        assert_eq!(
            problems[0].1, 3,
            "指到 run 块里那一行，不是 `run: |` 本身：{problems:?}"
        );
    }

    /// 退码对了还得「说清是哪一条」。段落开关留在 `check` 里时没有任何测试能
    /// 拿到它（实测 `delete ! in check` 两条存活），所以判据抽成 `failure_report`。
    #[test]
    fn failure_report_points_at_the_offender_and_keeps_the_other_section_quiet() {
        let bad = vec![("a.yml".to_owned(), 7usize, "actions/checkout@v4".to_owned())];
        let report = failure_report(&bad, &[]);
        assert!(
            report
                .iter()
                .any(|l| l.contains("a.yml:7") && l.contains("actions/checkout@v4")),
            "{report:?}"
        );
        assert!(
            report.iter().any(|l| l.contains("回退到 node20")),
            "{report:?}"
        );
        assert!(
            !report.iter().any(|l| l.contains("插值")),
            "没有插值缺陷也不抢那段说明：{report:?}"
        );

        let exprs = vec![(
            "b.yml".to_owned(),
            3usize,
            "插值表达式是空的，GitHub 会判整个文件无效".to_owned(),
        )];
        let report = failure_report(&[], &exprs);
        assert!(report.iter().any(|l| l.contains("b.yml:3")), "{report:?}");
        assert!(
            !report.iter().any(|l| l.contains("允许清单")),
            "action 清单没问题也不抢那段说明：{report:?}"
        );
    }

    /// 自测判据的反向用例：每一条「放宽」都必须至少被一个场景接住。
    #[test]
    fn scenario_passes_rejects_each_way_of_being_wrong() {
        let found = vec![("x.yml".to_owned(), 1usize, "evil/x@v1".to_owned())];
        let empty: Vec<Found> = Vec::new();
        let none: Vec<Problem> = Vec::new();
        let red = Scenario {
            desc: "红场景点名 action",
            body: String::new(),
            want: 1,
            action: Some("evil/x@v1"),
            expr: None,
        };
        assert!(scenario_passes(&red, 1, &found, &none));
        assert!(
            !scenario_passes(&red, 0, &found, &none),
            "退码不对还判通过：合取被放宽成析取了"
        );
        assert!(
            !scenario_passes(&red, 1, &empty, &none),
            "退码由另一条规则凑上也算点名成功"
        );
        assert!(
            !scenario_passes(&red, 2, &found, &none),
            "退码 2（输入错）却把要退 1 的场景判过：got 与 want 的合取被放宽了"
        );

        let green = Scenario {
            desc: "绿场景",
            body: String::new(),
            want: 0,
            action: None,
            expr: None,
        };
        assert!(scenario_passes(&green, 0, &empty, &none));
        let stray = vec![("x.yml".to_owned(), 3usize, "插值表达式是空的".to_owned())];
        assert!(
            !scenario_passes(&green, 0, &empty, &stray),
            "绿场景里冒出报告还判通过"
        );

        let needle = Scenario {
            desc: "要报未闭合",
            body: String::new(),
            want: 1,
            action: None,
            expr: Some("没有在本行闭合"),
        };
        assert!(
            !scenario_passes(&needle, 1, &empty, &none),
            "说好了要报未闭合却一条都没报"
        );
        assert!(
            !scenario_passes(&needle, 1, &empty, &stray),
            "报的不是预期的那条也算中"
        );
    }

    /// 计数必须真的会动。只在真实矩阵上跑时，全表都是绿的，`failed` 怎么算都是 0。
    #[test]
    fn run_matrix_counts_exactly_the_failing_scenarios() {
        let good = ALLOWED.first().copied().unwrap_or("");
        let (failed, lines) = run_matrix(&scenario_cases(good));
        assert_eq!(failed, 0, "真实矩阵本该全过：{lines:?}");

        let cases = vec![
            Scenario {
                desc: "该过的过",
                body: format!("- uses: {good}\n"),
                want: 0,
                action: None,
                expr: None,
            },
            Scenario {
                desc: "退码写反",
                body: format!("- uses: {good}\n"),
                want: 1,
                action: None,
                expr: None,
            },
            Scenario {
                desc: "点名写错",
                body: "- uses: evil/y@v1\n".to_owned(),
                want: 1,
                action: Some("other/z@v9"),
                expr: None,
            },
        ];
        let (failed, lines) = run_matrix(&cases);
        assert_eq!(failed, 2, "三条里恰好该红后两条：{lines:?}");
        assert_eq!(lines.len(), cases.len(), "每条场景都得留下一行输出");
    }

    /// 退码换算本身也得分向可断，否则 `failed > 0` 写成 `failed < 0` 也能全绿退出。
    #[test]
    fn selftest_code_only_returns_zero_when_nothing_failed() {
        assert_eq!(selftest_code(0), 0);
        assert_eq!(selftest_code(1), 1);
        assert_eq!(selftest_code(9), 1, "多条失败也只要求非零，但绝不能回 0");
    }

    /// 两条 `exclude_re` 的前提（见 `.cargo/mutants.toml` 的 check-actions 段）。
    ///
    /// 它们排掉的是游标前进量 `from = inner_from + width + 2` 上的两个变异体，而「可以排」
    /// 靠的是两个具体事实，不是「补测试太麻烦」：
    ///
    /// - `195:39`（`width + 2` → `width - 2`）**是等价变异**：回退落点与真实落点之间那 2
    ///   个字节正是收尾的 `}}`，而 `${{` 不可能从 `}` 起匹配，所以两种写法找到的下一条
    ///   完全相同。前提一旦不再成立（比如将来改成跳过 3 个字节），下面那条相邻插值的
    ///   计数断言先红，排除就该跟着删。
    /// - `195:31`（`inner_from + width` → `inner_from - width`）**不是等价变异**，是永不
    ///   返回：真实 `run:` 块里插值往往在行内很深处，`inner_from > width` 时游标直接倒退，
    ///   同一轮 `find("${{")` 又命中同一个起点。第一轮实测它被记成 Timeout
    ///   （1 秒编译 + 304 秒测试 SIGTERM）。
    #[test]
    fn excluded_cursor_advances_keep_their_premises() {
        // 收尾的两个字节就是 `}}`：回退 2 格得到的窗口以 `}}` 开头，里面不可能起一个新的
        // `${{`，前进度写成 `+ 2` 还是 `- 2` 都不改变下一条的位置。
        let one = r#"echo "${{ a }}"#;
        let inner = one.find("${{").expect("有插值") + 3;
        let width = one[inner..].find("}}").expect("同一行闭合");
        assert_eq!(&one[inner + width..inner + width + 2], "}}");
        assert!(
            !one[inner + width - 2..].contains("${{"),
            "回退落点里若还能看见 `${{`，那 `+2 → -2` 就不是等价变异"
        );

        // 相邻两个插值各计一次、不重复也不漏 —— 这是「前进量算错会当场被看见」的证据。
        let (checked, problems) = expression_problems("x.yml", r#"echo "${{ a }}${{ b }}"#);
        assert_eq!(checked, 2, "相邻插值必须各数一次：{checked}");
        assert!(problems.is_empty(), "{problems:?}");

        // 倒退的机制本身（取真实 `run:` 块里的常见形状：插值在行内很深处、正文很短）：
        // `inner_from > width` 时 `inner_from - width` 仍是合法下标，而倒退后的窗口里还含
        // 同一个 `${{` —— 两个条件同时成立才会死循环，少一个这条排除就得重看。（反过来说：
        // 插值靠得很前、正文很长时它会改成 underflow panic，那一轮仍会被报成 caught。）
        let deep = format!("{}${{{{ a }}}}", " ".repeat(40));
        let inner = deep.find("${{").expect("有插值") + 3;
        let width = deep[inner..].find("}}").expect("同一行闭合");
        assert!(
            inner > width,
            "`inner_from - width` 仍在前进 → 那不是死循环，排除要删"
        );
        assert!(
            deep[inner - width..].contains("${{"),
            "倒退后没重新命中同一个 `${{` → 不会死循环，排除要删"
        );
    }
}
