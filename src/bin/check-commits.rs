//! Conventional Commits checker: Rust implementation of `scripts/check-commits.sh`
//! and the `.githooks/commit-msg` hook.
//!
//! Usage:
//!   check-commits [base-branch]        # default origin/main
//!   check-commits --message-file PATH  # validate one commit-message file
//!
//! The accepted grammar mirrors the historical POSIX ERE:
//! `^(build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test)(\(.+\))?!?: .+`

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const ALLOWED_TYPES: &[&str] = &[
    "build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test",
];
const DEFAULT_BASE: &str = "origin/main";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    std::process::exit(run(&args));
}

fn run(args: &[String]) -> i32 {
    if args.first().map(String::as_str) == Some("--message-file") {
        return check_message_file(args.get(1).map(String::as_str));
    }
    if let Some(root) = repo_root() {
        let _ = env::set_current_dir(root);
    }
    let base = args.first().map(String::as_str).unwrap_or(DEFAULT_BASE);
    check_range(base)
}

fn check_range(base: &str) -> i32 {
    let commits = list_commits(base);
    if commits.is_empty() {
        println!("No commits to check between {base} and HEAD.");
        return 0;
    }
    let mut invalid = false;
    for commit in &commits {
        let msg = match commit_subject(commit) {
            Ok(msg) => msg,
            Err(code) => return code,
        };
        if !is_conventional(&msg) {
            eprintln!("Invalid commit message at {commit}: {msg}");
            invalid = true;
        }
    }
    if invalid {
        eprintln!();
        eprintln!("Commit messages must follow Conventional Commits.");
        eprintln!("Allowed types: {}", allowed_types_text());
        return 1;
    }
    println!("All commits follow Conventional Commits.");
    0
}

fn list_commits(base: &str) -> Vec<String> {
    let range = format!("{base}..HEAD");
    let out = Command::new("git")
        .args(["rev-list", "--no-merges", &range])
        .output();
    match out {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn commit_subject(commit: &str) -> Result<String, i32> {
    let out = Command::new("git")
        .args(["log", "-1", "--format=%s", commit])
        .output();
    match out {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout)
            .trim_end_matches(['\n', '\r'])
            .to_owned()),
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

fn check_message_file(path: Option<&str>) -> i32 {
    let Some(path) = path else {
        eprintln!("用法: check-commits --message-file <path>");
        return 1;
    };
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("无法读取提交信息文件 {path}: {err}");
            return 1;
        }
    };
    let msg = first_line(&text);
    if is_conventional(msg) {
        return 0;
    }
    eprintln!("Invalid commit message: {msg}");
    eprintln!("Commit message must follow Conventional Commits.");
    eprintln!("Allowed types: {}", allowed_types_text());
    eprintln!("Examples:");
    eprintln!("  feat: add wechat-health command");
    eprintln!("  fix(push): retry cover upload on timeout");
    eprintln!("  docs: update onboarding guide");
    1
}

fn allowed_types_text() -> String {
    ALLOWED_TYPES.join(" ")
}

fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or("")
}

fn is_conventional(msg: &str) -> bool {
    let Some(rest) = strip_type(msg) else {
        return false;
    };
    valid_rest(rest)
}

fn strip_type(msg: &str) -> Option<&str> {
    ALLOWED_TYPES.iter().find_map(|kind| msg.strip_prefix(kind))
}

/// Mirrors `(\(.+\))?!?: .+` after the type prefix.
fn valid_rest(rest: &str) -> bool {
    if valid_after_type(rest) {
        return true;
    }
    let Some(body_and_tail) = rest.strip_prefix('(') else {
        return false;
    };
    body_and_tail
        .match_indices(')')
        .any(|(idx, _)| idx >= 1 && valid_after_type(&body_and_tail[idx + 1..]))
}

fn valid_after_type(rest: &str) -> bool {
    let rest = rest.strip_prefix('!').unwrap_or(rest);
    let Some(tail) = rest.strip_prefix(": ") else {
        return false;
    };
    !tail.is_empty()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_conventional_messages() {
        for msg in [
            "feat: add wechat-health command",
            "fix(push): retry cover upload on timeout",
            "docs: update onboarding guide",
            "feat!: breaking change",
            "feat(api)!: breaking change",
            "build: compile",
            "chore: tidy",
            "ci: workflow",
            "perf: speed",
            "refactor: split",
            "revert: undo",
            "style: format",
            "test: cover",
            "feat(scope): body: with colon",
            "feat:  two spaces",
            "feat(a(b)c): nested parens in scope",
        ] {
            assert!(is_conventional(msg), "should accept: {msg:?}");
        }
    }

    #[test]
    fn rejects_non_conventional_messages() {
        for msg in [
            "",
            "feat:",
            "feat: ",
            "feat:x",
            "feat : x",
            "feat(): x",
            "feat(a: x",
            "unknown: x",
            "Feat: x",
            "feat(scope):",
            "fix(scope)!: ",
            "feat(scope)! : x",
            "merge: x",
            "feature: x",
            "feat",
        ] {
            assert!(!is_conventional(msg), "should reject: {msg:?}");
        }
    }

    #[test]
    fn first_line_matches_head_n1() {
        assert_eq!(first_line("feat: x\n\nbody"), "feat: x");
        assert_eq!(first_line("feat: x"), "feat: x");
        assert_eq!(first_line(""), "");
    }

    #[test]
    fn allowed_types_match_release_please_list() {
        assert_eq!(
            allowed_types_text(),
            "build chore ci docs feat fix perf refactor revert style test"
        );
    }
}
