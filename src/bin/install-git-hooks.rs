//! Install project git hooks: Rust implementation of `scripts/install-git-hooks.sh`.
//!
//! Locates the git hooks directory via `git rev-parse --git-common-dir` (falling
//! back to `--git-dir`), creates it, and copies every hook in `.githooks/`
//! (`pre-commit` auto-formats staged Rust/TOML, `commit-msg` validates the
//! Conventional Commits message) there.

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

use moonpub::bin_support::git_repo_root;

/// Hooks installed into `.git/hooks`, in install order. `pre-commit` must be
/// here, not only in `.pre-commit-config.yaml`: that config does nothing
/// until someone separately runs `pre-commit install`, which no documented
/// setup step did, so formatting drift reached CI instead of being fixed
/// at commit time.
const HOOKS: [&str; 2] = ["pre-commit", "commit-msg"];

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
    let git_dir = match resolve_git_dir() {
        Some(dir) => dir,
        None => return 1,
    };
    let hooks_dir = hooks_dir_for(&git_dir);
    if let Err(err) = fs::create_dir_all(&hooks_dir) {
        eprintln!("无法创建 hooks 目录 {hooks_dir}: {err}");
        return 1;
    }
    for hook in HOOKS {
        let source = Path::new(".githooks").join(hook);
        let destination = Path::new(&hooks_dir).join(hook);
        if let Err(err) = copy_hook(&source, &destination) {
            eprintln!(
                "无法复制 {} 到 {}: {err}",
                source.display(),
                destination.display()
            );
            return 1;
        }
        println!("{} -> {}", source.display(), destination.display());
    }
    println!("Git hooks installed to {hooks_dir}");
    0
}

fn copy_hook(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::copy(source, destination)?;
    // Set the executable bit explicitly instead of copying the source mode:
    // a hook file that arrived without it (e.g. pushed through the GitHub
    // API, which cannot set file modes) would install as a non-executable
    // file that git silently ignores.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(destination, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn resolve_git_dir() -> Option<String> {
    let common = rev_parse("--git-common-dir", false);
    let fallback = if common.is_some() {
        None
    } else {
        rev_parse("--git-dir", true)
    };
    pick_git_dir(common, fallback)
}

fn pick_git_dir(common: Option<String>, fallback: Option<String>) -> Option<String> {
    common.or(fallback)
}

fn rev_parse(arg: &str, show_stderr: bool) -> Option<String> {
    let out = Command::new("git").args(["rev-parse", arg]).output().ok()?;
    if !out.status.success() {
        if show_stderr {
            eprint!("{}", String::from_utf8_lossy(&out.stderr));
        }
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let dir = text.trim_end_matches(['\n', '\r']);
    (!dir.is_empty()).then(|| dir.to_owned())
}

fn hooks_dir_for(git_dir: &str) -> String {
    format!("{git_dir}/hooks")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_common_git_dir_and_falls_back() {
        assert_eq!(
            pick_git_dir(Some(".git".to_owned()), Some("other".to_owned())).as_deref(),
            Some(".git")
        );
        assert_eq!(
            pick_git_dir(None, Some(".git".to_owned())).as_deref(),
            Some(".git")
        );
        assert_eq!(pick_git_dir(None, None), None);
    }

    #[test]
    fn installs_pre_commit_and_commit_msg() {
        assert_eq!(HOOKS, ["pre-commit", "commit-msg"]);
    }

    #[test]
    fn hooks_dir_is_git_dir_plus_hooks() {
        assert_eq!(hooks_dir_for(".git"), ".git/hooks");
        assert_eq!(hooks_dir_for("/repo/.git"), "/repo/.git/hooks");
    }
}
