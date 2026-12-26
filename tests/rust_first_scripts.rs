//! 维护脚本 Rust-first 守卫：全仓维护用 shell 脚本只能是转发到 `src/bin/*.rs` 的薄壳。
//!
//! 项目铁律是「仓库维护的脚本/工具一律用 Rust 实现」。历史迁移已经把
//! check-clean / check-gates / check-invariants / xhs-evidence 等判定逻辑搬进
//! Rust，但仍有脚本把新的判定逻辑写回 shell。这条守卫把「只做转发」变成可执行的
//! 检查：非注释代码行只能是固定骨架（set / ROOT / exec cargo run）或转发命令，
//! 出现 if/for/while/函数/命令替换等逻辑即失败。扫描覆盖 `scripts/`、`.githooks/`
//! 及仓库里其他维护用 `.sh`，只跳过历史取证快照 `writing/assets/` 与构建/缓存目录。

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 去掉空行与注释行，保留原始行号，便于报错定位。
fn code_lines(text: &str) -> Vec<(usize, &str)> {
    text.lines()
        .enumerate()
        .map(|(idx, line)| (idx + 1, line.trim()))
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// 薄转发壳允许出现的非注释代码行。所有判定逻辑都应该在 Rust bin 里，
/// 这里只保留路径定位与 exec 转发；不匹配的行一律视为逻辑残留。
fn is_forwarder_line(line: &str) -> bool {
    matches!(
        line,
        "set -euo pipefail" | r#"ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)""#
    ) || line.starts_with("exec cargo run --quiet --bin ")
        || line.starts_with("exec \"$ROOT/scripts/")
        || line.starts_with("exec \"${ROOT}/scripts/")
}

fn forwarder_bin(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("exec cargo run --quiet --bin ")?;
    rest.split_whitespace().next()
}

fn is_excluded_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | ".agents" | ".moonpub" | ".workbuddy-ai" | ".qoder"
    )
}

fn collect_shell_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let rel = dir.strip_prefix(root).unwrap_or(dir);
    if rel.starts_with(Path::new("writing").join("assets")) {
        return;
    }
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
            if name.to_str().is_some_and(is_excluded_dir) {
                continue;
            }
            collect_shell_files(root, &path, out);
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_shell = path.extension().and_then(|ext| ext.to_str()) == Some("sh");
        let in_githooks = rel.starts_with(".githooks");
        let is_hook = in_githooks && !name.ends_with(".sample");
        if is_shell || is_hook {
            out.push(path);
        }
    }
}

fn shell_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_shell_files(root, root, &mut files);
    files.sort();
    files
}

/// 返回一个脚本的问题清单；空清单表示它是合规薄壳。
fn wrapper_problems(text: &str, root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let lines = code_lines(text);
    if lines.is_empty() {
        return vec!["文件没有任何可执行行".to_owned()];
    }
    let mut forwards_to_bin = false;
    for (line_no, line) in lines {
        if !is_forwarder_line(line) {
            problems.push(format!("第 {line_no} 行不是薄转发骨架：{line}"));
        }
        if let Some(bin) = forwarder_bin(line) {
            forwards_to_bin = true;
            let bin_path = root.join("src/bin").join(format!("{bin}.rs"));
            if !bin_path.is_file() {
                problems.push(format!(
                    "第 {line_no} 行转发到 {bin}，但 {} 不存在",
                    bin_path.display()
                ));
            }
        }
    }
    if !forwards_to_bin {
        problems.push("没有任何 exec cargo run --quiet --bin 转发行".to_owned());
    }
    problems
}

#[test]
fn every_shell_script_is_only_a_rust_forwarder() {
    let root = root();
    let files = shell_files(&root);
    assert!(
        files.len() >= 20,
        "只找到 {} 个维护脚本，scripts/ 或 .githooks/ 的扫描路径可能漂了",
        files.len()
    );
    let mut bad = Vec::new();
    for path in &files {
        let Ok(text) = fs::read_to_string(path) else {
            bad.push(format!("{}: 读不动", path.display()));
            continue;
        };
        for problem in wrapper_problems(&text, &root) {
            let rel = path.strip_prefix(&root).unwrap_or(path);
            bad.push(format!("{}: {problem}", rel.display()));
        }
    }
    assert!(
        bad.is_empty(),
        "维护脚本里还有非转发逻辑，应迁进 src/bin/*.rs：\n{}",
        bad.join("\n")
    );
}

/// 分类器必须真的能分辨薄壳与逻辑脚本，否则守卫只是恒绿空壳。
#[test]
fn classifier_rejects_logic_and_accepts_forwarder() {
    let root = root();
    let wrapper = r#"#!/usr/bin/env bash
# 判定逻辑在 src/bin/check-clean.rs。
set -euo pipefail
exec cargo run --quiet --bin check-clean -- "$@"
"#;
    assert!(wrapper_problems(wrapper, &root).is_empty());

    let logic = r#"#!/usr/bin/env bash
set -euo pipefail
if [ "$1" = "x" ]; then
  echo logic
fi
"#;
    let problems = wrapper_problems(logic, &root);
    assert!(
        problems.iter().any(|p| p.contains("不是薄转发骨架")),
        "含 if 分支的脚本应被判违规：{problems:?}"
    );

    let missing_bin = "set -euo pipefail\nexec cargo run --quiet --bin no-such-bin -- \"$@\"\n";
    let problems = wrapper_problems(missing_bin, &root);
    assert!(
        problems.iter().any(|p| p.contains("不存在")),
        "转发到不存在 Rust bin 应报错：{problems:?}"
    );
}

/// 扫描器必须真的覆盖 `scripts/` 之外的新 shell 脚本，同时不把历史快照当维护脚本。
#[test]
fn scanner_finds_shell_scripts_outside_scripts_dir_and_skips_history() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    for rel in [
        "scripts",
        "tools",
        ".githooks",
        "writing/assets",
        "target",
        "node_modules/pkg",
    ] {
        fs::create_dir_all(root.join(rel)).expect("mkdir");
    }
    fs::write(
        root.join("scripts/ok.sh"),
        "set -euo pipefail\nexec cargo run --quiet --bin ok -- \"$@\"\n",
    )
    .unwrap();
    fs::write(
        root.join("tools/rogue.sh"),
        "set -euo pipefail\nif true; then echo logic; fi\n",
    )
    .unwrap();
    fs::write(
        root.join(".githooks/commit-msg"),
        "set -euo pipefail\nexec cargo run --quiet --bin check-commits -- \"$@\"\n",
    )
    .unwrap();
    fs::write(root.join(".githooks/pre-commit.sample"), "echo sample\n").unwrap();
    fs::write(root.join("writing/assets/old.sh"), "echo history\n").unwrap();
    fs::write(root.join("target/scratch.sh"), "echo cache\n").unwrap();
    fs::write(root.join("node_modules/pkg/build.sh"), "echo dep\n").unwrap();

    let files: Vec<String> = shell_files(root)
        .into_iter()
        .map(|path| {
            path.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert!(files.contains(&"scripts/ok.sh".to_owned()), "{files:?}");
    assert!(files.contains(&"tools/rogue.sh".to_owned()), "{files:?}");
    assert!(
        files.contains(&".githooks/commit-msg".to_owned()),
        "{files:?}"
    );
    assert!(
        files.iter().all(|path| !path.contains("writing/assets")),
        "历史取证快照不该被当维护脚本：{files:?}"
    );
    assert!(
        files.iter().all(|path| !path.starts_with("target/")),
        "target/ 构建缓存不该进扫描：{files:?}"
    );
    assert!(
        files.iter().all(|path| !path.starts_with("node_modules/")),
        "node_modules 不该进扫描：{files:?}"
    );
    assert!(
        files.iter().all(|path| !path.ends_with(".sample")),
        "样例 hook 不该当真实 hook：{files:?}"
    );

    let rogue = fs::read_to_string(root.join("tools/rogue.sh")).unwrap();
    let problems = wrapper_problems(&rogue, root);
    assert!(
        problems.iter().any(|p| p.contains("不是薄转发骨架")),
        "scripts/ 之外的 shell 逻辑也必须被分类器拒绝：{problems:?}"
    );
}
