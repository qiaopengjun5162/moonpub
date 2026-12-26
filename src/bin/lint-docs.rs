//! Markdown lint runner: Rust implementation of `scripts/lint-docs.sh`.
//!
//! The shell wrapper keeps the historical entry point; all selection logic lives
//! here, matching the original shell semantics:
//!   - default mode lints every tracked Markdown file plus untracked Markdown
//!     files that are not ignored, skipping hidden directories;
//!   - `--changed` lints Markdown changed against `BASE_BRANCH` (default
//!     `origin/main`), current changes against `HEAD`, and untracked Markdown
//!     outside hidden directories;
//!   - git emits NUL-separated paths with `-c core.quotepath=false`, so spaces
//!     and non-ASCII names survive intact;
//!   - `markdownlint-cli2` is preferred when on PATH, otherwise
//!     `npx markdownlint-cli2` is used with `--no-globs`.

use std::collections::BTreeSet;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_BASE: &str = "origin/main";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let changed = args.first().map(String::as_str) == Some("--changed");
    std::process::exit(run(changed));
}

fn run(changed: bool) -> i32 {
    if let Some(root) = repo_root()
        && let Err(err) = env::set_current_dir(&root)
    {
        eprintln!("无法切换到仓库根目录 {}: {err}", root.display());
        return 1;
    }
    if changed { run_changed() } else { run_all() }
}

fn run_changed() -> i32 {
    let base = base_branch();
    let files = match changed_files(&base) {
        Ok(files) => files,
        Err(code) => return code,
    };
    if files.is_empty() {
        println!("No Markdown files changed against {base}.");
        return 0;
    }
    println!("Linting changed Markdown files:");
    for file in &files {
        println!("{file}");
    }
    run_markdownlint(&files)
}

fn run_all() -> i32 {
    let files = match all_files() {
        Ok(files) => files,
        Err(code) => return code,
    };
    if files.is_empty() {
        println!("No Markdown files to lint.");
        return 0;
    }
    println!("Linting all Markdown files...");
    run_markdownlint(&files)
}

fn base_branch() -> String {
    env::var("BASE_BRANCH")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE.to_owned())
}

fn changed_files(base: &str) -> Result<Vec<String>, i32> {
    let range = format!("{base}...HEAD");
    let committed = git_output(&[
        "-c",
        "core.quotepath=false",
        "diff",
        "--name-only",
        "-z",
        "--diff-filter=AM",
        &range,
    ])?;
    let worktree = git_output(&[
        "-c",
        "core.quotepath=false",
        "diff",
        "--name-only",
        "-z",
        "--diff-filter=AM",
        "HEAD",
    ])?;
    let untracked = git_output(&[
        "-c",
        "core.quotepath=false",
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
    ])?;
    Ok(select_changed(&committed, &worktree, &untracked))
}

fn all_files() -> Result<Vec<String>, i32> {
    let tracked = git_output(&["-c", "core.quotepath=false", "ls-files", "-z"])?;
    let untracked = git_output(&[
        "-c",
        "core.quotepath=false",
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
    ])?;
    Ok(select_all(&tracked, &untracked, |path| {
        Path::new(path).is_file()
    }))
}

fn select_changed(committed: &[u8], worktree: &[u8], untracked: &[u8]) -> Vec<String> {
    let mut paths = split_nul(committed);
    paths.extend(split_nul(worktree));
    paths.extend(visible_paths(untracked));
    normalize_markdown(paths)
}

fn select_all(tracked: &[u8], untracked: &[u8], exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut paths: Vec<String> = split_nul(tracked)
        .into_iter()
        .filter(|path| exists(path))
        .collect();
    paths.extend(visible_paths(untracked));
    normalize_markdown(paths)
}

fn visible_paths(bytes: &[u8]) -> Vec<String> {
    split_nul(bytes)
        .into_iter()
        .filter(|path| !is_hidden(path))
        .collect()
}

fn is_hidden(path: &str) -> bool {
    path.starts_with('.') || path.contains("/.")
}

fn normalize_markdown(paths: Vec<String>) -> Vec<String> {
    let unique: BTreeSet<String> = paths
        .into_iter()
        .filter(|path| path.ends_with(".md"))
        .collect();
    unique.into_iter().collect()
}

fn split_nul(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect()
}

fn git_output(args: &[&str]) -> Result<Vec<u8>, i32> {
    match Command::new("git").args(args).output() {
        Ok(out) if out.status.success() => Ok(out.stdout),
        Ok(out) => {
            eprint!("{}", String::from_utf8_lossy(&out.stderr));
            Err(out.status.code().unwrap_or(1))
        }
        Err(err) => {
            eprintln!("git: {err}");
            Err(1)
        }
    }
}

fn repo_root() -> Option<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let root = PathBuf::from(text.trim_end_matches(['\n', '\r']));
    root.is_dir().then_some(root)
}

fn run_markdownlint(files: &[String]) -> i32 {
    let mut cmd = lint_command(files);
    match cmd.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            eprintln!("markdownlint-cli2: {err}");
            1
        }
    }
}

fn lint_command(files: &[String]) -> Command {
    let mut cmd = match find_executable("markdownlint-cli2") {
        Some(bin) => Command::new(bin),
        None => {
            let mut npx = Command::new("npx");
            npx.arg("markdownlint-cli2");
            npx
        }
    };
    cmd.arg("--no-globs");
    cmd.args(files);
    cmd
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.is_file()
            && std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_paths_match_shell_case_patterns() {
        assert!(is_hidden(".qoder/cache.md"));
        assert!(is_hidden(".github/PULL_REQUEST_TEMPLATE.md"));
        assert!(is_hidden("docs/.hidden/guide.md"));
        assert!(!is_hidden("docs/guide.md"));
        assert!(!is_hidden("docs/a.b/guide.md"));
    }

    #[test]
    fn changed_selection_sorts_dedupes_and_keeps_markdown() {
        let committed = b"docs/a.md\0notes.txt\0";
        let worktree = b"docs/b.md\0docs/a.md\0";
        let untracked = b"new.md\0.qoder/cache.md\0dir/.hidden/d.md\0dir/with space/\xe7\xac\x94\xe8\xae\xb0.md\0skip.txt\0";
        let files = select_changed(committed, worktree, untracked);
        assert_eq!(
            files,
            vec![
                "dir/with space/笔记.md".to_owned(),
                "docs/a.md".to_owned(),
                "docs/b.md".to_owned(),
                "new.md".to_owned(),
            ]
        );
    }

    #[test]
    fn changed_selection_returns_empty_without_markdown() {
        assert!(select_changed(b"a.txt\0", b"b.rs\0", b".qoder/c.md\0").is_empty());
    }

    #[test]
    fn all_selection_skips_missing_tracked_and_hidden_untracked() {
        let tracked = b"gone.md\0keep.md\0README.txt\0";
        let untracked = b"new.md\0.hidden/cache.md\0nested/.cache/a.md\0";
        let files = select_all(tracked, untracked, |path| path != "gone.md");
        assert_eq!(files, vec!["keep.md".to_owned(), "new.md".to_owned()]);
    }
}
