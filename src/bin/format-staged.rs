//! pre-commit auto-format: format staged Rust/TOML, then re-stage it.
//!
//! Why this exists: `.pre-commit-config.yaml` used to run
//! `cargo fmt --all -- --check`, which only *reports* drift and blocks the
//! commit; nothing fixed the files, so formatting failures kept surfacing
//! in CI instead of being resolved at commit time. This hook runs the
//! formatters in write mode and re-stages exactly the files that were
//! already staged, so a commit either lands formatted or does not land.
//!
//! Safety boundary: a file that is only partially staged (staged and
//! unstaged changes at once) is never auto-formatted or re-staged, because
//! `git add` would silently sweep the unstaged hunks into the commit.
//! Those files block the commit with instructions instead. Files that are
//! not staged at all are left alone: `cargo fmt --all` may rewrite them in
//! the working tree, but they are never added to the index here.

use std::collections::BTreeSet;
use std::env;
use std::process::Command;

use moonpub::bin_support::{find_in_path, git_repo_root, run_inherit};

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    if let Some(root) = git_repo_root()
        && let Err(err) = env::set_current_dir(&root)
    {
        eprintln!("无法切换到仓库根目录 {}: {err}", root.display());
        return 1;
    }
    let staged = match git_names(&["diff", "--cached", "--name-only", "--diff-filter=ACMR"]) {
        Some(names) => names,
        None => return 1,
    };
    let targets = format_targets(&staged);
    if targets.is_empty() {
        return 0;
    }
    let unstaged = match git_names(&["diff", "--name-only"]) {
        Some(names) => names,
        None => return 1,
    };
    let partial = partially_staged(&targets, &unstaged);
    if !partial.is_empty() {
        eprintln!(
            "以下文件只暂存了一部分，pre-commit 不自动格式化（重新暂存会把未暂存的改动一起带进提交）："
        );
        for path in &partial {
            eprintln!("  {path}");
        }
        eprintln!(
            "请先跑 `just fmt`（TOML 再跑 `just taplo-fmt`），确认 diff 后重新 git add 再提交。"
        );
        return 1;
    }
    let toml: Vec<&str> = targets
        .iter()
        .map(String::as_str)
        .filter(|path| path.ends_with(".toml"))
        .collect();
    // Check tool availability before formatting anything: failing halfway
    // would leave formatted-but-unstaged files behind.
    if !toml.is_empty() && find_in_path("taplo").is_none() {
        eprintln!(
            "暂存区有 TOML 改动但找不到 taplo，无法自动格式化；请安装 taplo 后重试，或先跑 `just taplo-fmt`。"
        );
        return 1;
    }
    if targets.iter().any(|path| path.ends_with(".rs")) {
        let code = run_inherit(&["cargo", "fmt", "--all"]);
        if code != 0 {
            return code;
        }
    }
    if !toml.is_empty() {
        let mut argv = vec!["taplo", "fmt", "--option", "reorder_keys=true"];
        argv.extend(toml);
        let code = run_inherit(&argv);
        if code != 0 {
            return code;
        }
    }
    // Re-stage only what was staged before formatting; never widen the commit.
    let mut argv = vec!["git", "add", "--"];
    argv.extend(targets.iter().map(String::as_str));
    let code = run_inherit(&argv);
    if code != 0 {
        return code;
    }
    // Prove the staged tree is now format-clean; a formatter that silently
    // did nothing must fail here, not in CI.
    if targets.iter().any(|path| path.ends_with(".rs")) {
        let code = run_inherit(&["cargo", "fmt", "--all", "--", "--check"]);
        if code != 0 {
            eprintln!("自动格式化后 cargo fmt --check 仍不通过，提交已中止。");
            return code;
        }
    }
    0
}

/// Staged paths this hook formats: Rust and TOML only, mirroring the
/// `cargo-fmt` / `taplo-format` entries in `.pre-commit-config.yaml`.
fn format_targets(staged: &[String]) -> Vec<String> {
    staged
        .iter()
        .filter(|path| path.ends_with(".rs") || path.ends_with(".toml"))
        .cloned()
        .collect()
}

/// Targets that also have unstaged changes; auto-formatting them would
/// either miss the staged copy or sweep unstaged hunks into the commit.
fn partially_staged(targets: &[String], unstaged: &[String]) -> Vec<String> {
    let unstaged: BTreeSet<&str> = unstaged.iter().map(String::as_str).collect();
    targets
        .iter()
        .filter(|path| unstaged.contains(path.as_str()))
        .cloned()
        .collect()
}

fn git_names(args: &[&str]) -> Option<Vec<String>> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        eprint!("{}", String::from_utf8_lossy(&out.stderr));
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn only_rust_and_toml_are_format_targets() {
        let staged = names(&["src/lib.rs", "Cargo.toml", "README.md", "scripts/x.sh"]);
        assert_eq!(
            format_targets(&staged),
            names(&["src/lib.rs", "Cargo.toml"])
        );
    }

    #[test]
    fn partially_staged_targets_block_auto_format() {
        let targets = names(&["src/lib.rs", "Cargo.toml"]);
        let unstaged = names(&["Cargo.toml", "docs/note.md"]);
        assert_eq!(
            partially_staged(&targets, &unstaged),
            names(&["Cargo.toml"])
        );
    }

    #[test]
    fn fully_staged_targets_are_not_partial() {
        let targets = names(&["src/lib.rs"]);
        assert!(partially_staged(&targets, &names(&["src/other.rs"])).is_empty());
        assert!(partially_staged(&targets, &[]).is_empty());
    }
}
