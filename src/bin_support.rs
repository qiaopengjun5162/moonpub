//! 维护型 `src/bin/*.rs` 共用的路径与进程辅助函数。

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// 当前 git 仓库顶层目录；不在 git 仓库里时返回 `None`。
pub fn git_repo_root() -> Option<PathBuf> {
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

/// MoonPub 仓库根：先从当前可执行文件向上找，再退回编译期 manifest 目录。
pub fn project_root() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            if ancestor.join("Cargo.toml").is_file() && ancestor.join("scripts").is_dir() {
                return ancestor.to_path_buf();
            }
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if manifest.is_dir() {
        return manifest;
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// 与 shell 的退出码口径一致：被信号终止时返回 `128 + signal`。
pub fn exit_code(status: &ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

/// 等价于 `command -v <name>`：按 PATH 顺序找可执行文件。
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    find_in_path_with(name, env::var_os("PATH").as_deref())
}

fn find_in_path_with(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    let path = path?;
    env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

pub fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match fs::metadata(path) {
            Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// 继承当前进程 stdio 运行命令，并把退出状态折算成 shell 退出码。
pub fn run_inherit(argv: &[&str]) -> i32 {
    match Command::new(argv[0]).args(&argv[1..]).status() {
        Ok(status) => exit_code(&status),
        Err(err) => {
            eprintln!("{err}");
            127
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_repo_root_returns_a_directory_with_cargo_manifest() {
        let root = git_repo_root().expect("tests run inside the moonpub git repository");
        assert!(root.join("Cargo.toml").is_file());
        assert!(root.join("scripts").is_dir());
    }

    #[test]
    fn project_root_points_at_the_crate_root() {
        let root = project_root();
        assert!(root.join("Cargo.toml").is_file());
        assert!(root.join("scripts").is_dir());
    }

    #[test]
    fn is_executable_rejects_missing_files_and_directories() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        assert!(!is_executable(&missing));
        assert!(!is_executable(dir.path()));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script = dir.path().join("tool");
            fs::write(&script, b"#!/bin/sh\n").unwrap();
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(is_executable(&script));

            fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(!is_executable(&script));
        }
    }

    #[test]
    fn find_in_path_with_matches_command_v_semantics() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tool = dir.path().join("tool");
            fs::write(&tool, b"#!/bin/sh\n").unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(not(unix))]
        fs::write(dir.path().join("tool"), b"").unwrap();

        let path = env::join_paths([dir.path()]).unwrap();
        assert_eq!(
            find_in_path_with("tool", Some(path.as_os_str())),
            Some(dir.path().join("tool"))
        );
        assert_eq!(find_in_path_with("missing", Some(path.as_os_str())), None);
        assert_eq!(find_in_path_with("tool", None), None);
    }

    #[cfg(unix)]
    #[test]
    fn exit_code_and_run_inherit_preserve_shell_codes() {
        let ok = Command::new("sh").args(["-c", "exit 0"]).status().unwrap();
        assert_eq!(exit_code(&ok), 0);

        let bad = Command::new("sh").args(["-c", "exit 7"]).status().unwrap();
        assert_eq!(exit_code(&bad), 7);
        assert_eq!(run_inherit(&["sh", "-c", "exit 7"]), 7);

        let signaled = Command::new("sh")
            .args(["-c", "kill -TERM $$"])
            .status()
            .unwrap();
        assert_eq!(exit_code(&signaled), 143);
        assert_eq!(run_inherit(&["moonpub-definitely-missing-tool"]), 127);
    }
}
