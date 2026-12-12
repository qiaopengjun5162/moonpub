//! GitHub Actions runtime gate — Rust rewrite of scripts/check-actions.sh.
//!
//! Every `uses:` in .github/workflows must be registered in ALLOWED. Node-20
//! actions silently run on Node 24 with only a warning, so a one-time upgrade
//! is not enough — a pinned allowlist makes regressions (and unvetted additions)
//! fail loudly. This binary never goes online; it only checks registration.
//!
//! Exit codes mirror the original shell/Python checker:
//!   0 = all registered; 1 = an unregistered/rolled-back action; 2 = bad input.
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
    let wf = root.join(".github").join("workflows");
    if !wf.is_dir() {
        return Err(format!("没有 workflow 目录: {}", wf.display()));
    }
    let mut files: Vec<PathBuf> = Vec::new();
    // Python does sorted(glob("*.yml")) + sorted(glob("*.yaml")); keep that order.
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
    let mut found = Vec::new();
    for path in files {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("读 {} 失败: {e}", path.display()))?;
        for (n, line) in text.lines().enumerate() {
            if let Some(action) = parse_uses(line) {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                found.push((rel, n + 1, action.to_owned()));
            }
        }
    }
    if found.is_empty() {
        return Err(format!(
            "{} 里一条 uses: 都没找到——文件结构变了，不能判定为通过",
            wf.display()
        ));
    }
    Ok(found)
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
    let bad = unregistered(&found);
    if bad.is_empty() {
        println!(
            "[check-actions] OK：{} 处 uses: 全部登记且为 Node 24/composite",
            found.len()
        );
        return Ok(0);
    }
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

fn selftest() -> i32 {
    let good = ALLOWED.first().copied().unwrap_or("");
    let cases: &[(&str, &str, Option<&str>, i32)] = &[
        ("全部登记 → 放行", &format!("- uses: {good}\n"), None, 0),
        (
            "已知 action 回退旧版本 → 拒绝",
            "- uses: actions/checkout@v4\n",
            Some("actions/checkout@v4"),
            1,
        ),
        (
            "新 action 未核对 → 拒绝",
            "- uses: evil/node20-action@v1\n",
            Some("evil/node20-action@v1"),
            1,
        ),
        (
            "没有 uses: → 输入错",
            "name: empty\n",
            Some("一条 uses: 都没找到"),
            2,
        ),
    ];

    let mut failed = 0;
    let tmp = tempfile::tempdir().expect("create selftest tempdir");
    for (desc, body, needle, want) in cases {
        write_workflow(tmp.path(), body);
        let got = match check(tmp.path()) {
            Ok(code) => code,
            Err(msg) => {
                eprintln!("{msg}");
                2
            }
        };
        let ok = got == *want
            && needle.is_none_or(|n| {
                // Recheck by scanning: the message for bad actions is on stderr,
                // so assert the action was actually caught instead of capturing streams.
                unregistered(&scan(tmp.path()).unwrap_or_default())
                    .iter()
                    .any(|(_, _, a)| a == n)
                    || got == 2
            });
        println!(
            "  {}  {}: exit {}（期望 {}）",
            if ok { "OK  " } else { "FAIL" },
            desc,
            got,
            want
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
}
