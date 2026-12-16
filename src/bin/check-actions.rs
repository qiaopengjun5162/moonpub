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

/// Returns the process exit code; prints to stdout/stderr like the original.
fn check(root: &Path) -> Result<i32, String> {
    let found = scan(root)?;
    let (checked, exprs) = expression_findings(root)?;
    let bad = unregistered(&found);
    if bad.is_empty() && exprs.is_empty() {
        println!(
            "[check-actions] OK：{} 处 uses: 全部登记且为 Node 24/composite，{} 处插值表达式全部可解析",
            found.len(),
            checked
        );
        return Ok(0);
    }
    if !bad.is_empty() {
        eprintln!(
            "[check-actions] FAIL：以下 action 不在允许清单（可能是回退到 node20，也可能是新增未核对）:"
        );
        for (p, n, a) in &bad {
            eprintln!("  {p}:{n}  {a}");
            eprintln!(
                "      → {}；确认后再登记到 scripts/check-actions.sh 的 ALLOWED",
                hint(a)
            );
        }
    }
    if !exprs.is_empty() {
        eprintln!("[check-actions] FAIL：以下插值 GitHub 解析不了——整个 workflow 不会被调度，");
        eprintln!(
            "            现场只有一个 0 个 job 的失败 run（提示 workflow file issue）+ PR 上 no checks reported:"
        );
        for (p, n, m) in &exprs {
            eprintln!("  {p}:{n}  {m}");
        }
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

fn selftest() -> i32 {
    let good = ALLOWED.first().copied().unwrap_or("");
    let cases = scenario_cases(good);
    let cases: &[Scenario] = &cases;

    let mut failed = 0;
    let tmp = tempfile::tempdir().expect("create selftest tempdir");
    for s in cases {
        write_workflow(tmp.path(), &s.body);
        let got = match check(tmp.path()) {
            Ok(code) => code,
            Err(msg) => {
                eprintln!("{msg}");
                2
            }
        };
        let (checked, problems) = expression_findings(tmp.path()).unwrap_or((0, Vec::new()));
        // Recheck by scanning: the messages go to stderr, so assert the right
        // predicate caught it instead of capturing streams.
        let action_ok = s.action.is_none_or(|n| {
            got == 2
                || unregistered(&scan(tmp.path()).unwrap_or_default())
                    .iter()
                    .any(|(_, _, a)| a == n)
        });
        let expr_ok = match s.expr {
            Some(needle) => problems.iter().any(|(_, _, p)| p.contains(needle)),
            None => problems.is_empty(),
        };
        let ok = got == s.want && action_ok && expr_ok;
        println!(
            "  {}  {}: exit {}（期望 {}），插值 {} 处 / 报告 {} 条",
            if ok { "OK  " } else { "FAIL" },
            s.desc,
            got,
            s.want,
            checked,
            problems.len()
        );
        if !ok {
            failed += 1;
        }
    }
    if failed == 0 {
        println!("[check-actions] selftest OK：{} 个场景全过", cases.len());
    } else {
        eprintln!("[check-actions] selftest FAILED：{failed} 个场景没按预期反应");
    }
    i32::from(failed > 0)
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
        assert_eq!(interpolation.len(), 5, "插值那半边的场景数变了");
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
            3,
            "防误伤的绿边界场景三条，少一条判据就能被放宽成处处红"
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
}
