//! Python 脚本清零守卫：仓库维护的脚本一律用 Rust 实现，禁止新增 `.py`。
//!
//! 红线写在 `AGENTS.md` 的「实现语言铁律」，守卫在这里：
//! - 跟踪文件（`git ls-files '*.py'`）零 `.py`；
//! - 工作区零 `.py`（外部技能包 `.agents/` 与构建/工具目录除外）；
//! - 例外只能走 `EXEMPT_PYTHON_PATHS`，且每条必须有理由与用户确认日期；
//! - 语言铁律必须在 `AGENTS.md` 与 `docs/TASK_BOARD_2026-12_ZH.md` 可检索。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 例外白名单：默认空。每项 `(相对仓库根的路径, 理由, 用户确认日期)`。
pub const EXEMPT_PYTHON_PATHS: &[(&str, &str, &str)] = &[];

const RULE_DOCS: [&str; 2] = ["AGENTS.md", "docs/TASK_BOARD_2026-12_ZH.md"];
const RULE_KEYWORDS: [&str; 5] = [
    "一律用 Rust",
    "禁止新增 Python",
    "万不得已或特殊情况",
    "需用户确认",
    "登记豁免",
];
const SKIP_DIRS: [&str; 5] = [".git", "target", ".agents", ".codeartsdoer", "node_modules"];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 跟踪文件里声明的 `.py`（相对仓库根）。
pub fn tracked_python_files(repo_root: &Path) -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["ls-files", "--", "*.py"])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .map_err(|error| format!("无法执行 git ls-files: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git ls-files 失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

fn is_python_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("py"))
}

fn collect_python_files(dir: &Path, hits: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            let name = entry.file_name();
            let skip = name.to_str().is_some_and(|name| SKIP_DIRS.contains(&name));
            if !skip {
                collect_python_files(&path, hits);
            }
        } else if file_type.is_file() && is_python_file(&path) {
            hits.push(path);
        }
    }
}

/// 工作区里的 `.py`（绝对路径；跳过 `.git` / `target` / `.agents` / `.codeartsdoer` / `node_modules`）。
pub fn workspace_python_files(root: &Path) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    collect_python_files(root, &mut hits);
    hits.sort();
    hits
}

/// 例外条目本身必须写清理由与用户确认日期，空条目不算豁免。
pub fn exempt_entry_violations(entries: &[(&str, &str, &str)]) -> Vec<String> {
    let mut problems = Vec::new();
    for (path, reason, confirmed) in entries {
        if path.trim().is_empty() {
            problems.push("豁免条目缺少路径".to_owned());
        }
        if reason.trim().is_empty() {
            problems.push(format!("豁免条目 {path} 缺少理由"));
        }
        if confirmed.trim().is_empty() {
            problems.push(format!("豁免条目 {path} 缺少用户确认日期"));
        }
    }
    problems
}

fn exempt_paths<'a>(entries: &'a [(&'a str, &'a str, &'a str)]) -> Vec<&'a str> {
    entries.iter().map(|(path, _, _)| *path).collect()
}

fn offending_python_paths(
    paths: impl IntoIterator<Item = String>,
    entries: &[(&str, &str, &str)],
) -> Vec<String> {
    let exempt = exempt_paths(entries);
    paths
        .into_iter()
        .filter(|path| !exempt.contains(&path.as_str()))
        .collect()
}

/// 语言铁律规则文档必须可检索，缺文件或缺关键词都算违规。
pub fn language_rule_docs_violations(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for doc in RULE_DOCS {
        let Ok(text) = fs::read_to_string(root.join(doc)) else {
            problems.push(format!("{doc} 缺失或不可读"));
            continue;
        };
        for keyword in RULE_KEYWORDS {
            if !text.contains(keyword) {
                problems.push(format!("{doc} 缺少语言铁律关键词「{keyword}」"));
            }
        }
    }
    problems
}

#[test]
fn no_tracked_python_files() {
    let tracked = tracked_python_files(&repo_root()).expect("git ls-files 必须可用");
    let offenders = offending_python_paths(tracked, EXEMPT_PYTHON_PATHS);
    assert!(
        offenders.is_empty(),
        "仓库仍跟踪 Python 脚本（改用 Rust 实现或登记豁免）: {offenders:?}"
    );
}

#[test]
fn no_workspace_python_files_except_external_skills() {
    let root = repo_root();
    let paths = workspace_python_files(&root)
        .into_iter()
        .map(|path| relative(&root, &path));
    let offenders = offending_python_paths(paths, EXEMPT_PYTHON_PATHS);
    assert!(
        offenders.is_empty(),
        "工作区存在 Python 脚本（改用 Rust 实现或登记豁免）: {offenders:?}"
    );
}

#[test]
fn exempt_entries_are_justified() {
    let problems = exempt_entry_violations(EXEMPT_PYTHON_PATHS);
    assert!(problems.is_empty(), "豁免条目不完整: {problems:?}");
}

#[test]
fn language_rule_is_documented() {
    let problems = language_rule_docs_violations(&repo_root());
    assert!(problems.is_empty(), "语言铁律文档未同步: {problems:?}");
}

#[test]
fn tracked_python_files_reads_a_real_git_sandbox() {
    let sandbox = tempfile::tempdir().expect("tempdir");
    let dir = sandbox.path();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("HOME", dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-q"]);
    assert!(tracked_python_files(dir).expect("empty sandbox").is_empty());
    fs::write(dir.join("x.py"), "print('x')\n").expect("write x.py");
    git(&["add", "x.py"]);
    let tracked = tracked_python_files(dir).expect("sandbox with x.py");
    assert_eq!(tracked, vec!["x.py".to_owned()]);
}

#[test]
fn workspace_python_files_skips_external_skill_directories() {
    let sandbox = tempfile::tempdir().expect("tempdir");
    let root = sandbox.path();
    let files = [
        "writing/a.py",
        ".agents/skills/b.py",
        ".codeartsdoer/c.py",
        "target/d.py",
        "node_modules/e.py",
        "src/NotPY.PY",
    ];
    for rel in files {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, "").expect("write");
    }
    let hits: Vec<String> = workspace_python_files(root)
        .into_iter()
        .map(|path| relative(root, &path))
        .collect();
    assert!(hits.contains(&"writing/a.py".to_owned()), "{hits:?}");
    assert!(hits.contains(&"src/NotPY.PY".to_owned()), "{hits:?}");
    for skipped in [
        ".agents/skills/b.py",
        ".codeartsdoer/c.py",
        "target/d.py",
        "node_modules/e.py",
    ] {
        assert!(
            !hits.contains(&skipped.to_owned()),
            "{skipped} 不应命中: {hits:?}"
        );
    }
}

#[test]
fn exempt_entries_need_reason_and_confirmation() {
    assert!(exempt_entry_violations(&[]).is_empty());
    let valid = [("writing/ok.py", "外部工具只能用它", "2026-12-20")];
    assert!(exempt_entry_violations(&valid).is_empty());
    let missing_reason = [("writing/ok.py", "", "2026-12-20")];
    assert!(!exempt_entry_violations(&missing_reason).is_empty());
    let missing_confirmed = [("writing/ok.py", "外部工具只能用它", " ")];
    assert!(!exempt_entry_violations(&missing_confirmed).is_empty());
    let paths = ["writing/a.py".to_owned(), "writing/ok.py".to_owned()];
    assert_eq!(
        offending_python_paths(paths, &valid),
        vec!["writing/a.py".to_owned()]
    );
}

#[test]
fn language_rule_docs_violations_reports_missing_files_and_keywords() {
    let sandbox = tempfile::tempdir().expect("tempdir");
    let root = sandbox.path();
    let missing = language_rule_docs_violations(root);
    assert!(
        missing.iter().any(|problem| problem.contains("AGENTS.md")),
        "{missing:?}"
    );
    assert!(
        missing.iter().any(|problem| problem.contains("TASK_BOARD")),
        "{missing:?}"
    );
    fs::write(root.join("AGENTS.md"), RULE_KEYWORDS.join("\n")).expect("write AGENTS.md");
    fs::create_dir_all(root.join("docs")).expect("mkdir docs");
    fs::write(root.join("docs/TASK_BOARD_2026-12_ZH.md"), "一律用 Rust").expect("write TASK_BOARD");
    let partial = language_rule_docs_violations(root);
    assert!(
        partial.iter().any(|problem| problem.contains("TASK_BOARD")),
        "{partial:?}"
    );
    fs::write(
        root.join("docs/TASK_BOARD_2026-12_ZH.md"),
        RULE_KEYWORDS.join("\n"),
    )
    .expect("write TASK_BOARD");
    assert!(language_rule_docs_violations(root).is_empty());
}
