//! 依赖巡检：跑 cargo-deny，并把工具版本钉死。Rust 实现；
//! `scripts/supply-chain.sh` 只做转发，保留既有调用路径与退出码。
//!
//! 为什么要钉版本 —— 2026-11-29 实测：
//!   同一份 Cargo.lock，CI（cargo-deny 0.22.2）报 `advisories ok`，
//!   本机（0.19.0）报 2 条 unmaintained error。
//! 根因不是配置写错，而是 cargo-deny 0.22.0 把 `advisories.unmaintained` 的
//! 默认 scope 从 `all` 改成了 `workspace`——只查工作区直接依赖。
//!
//! 用法：
//!   ./scripts/supply-chain.sh              # 巡检；版本不符则报错并给出安装命令
//!   ./scripts/supply-chain.sh --install    # 巡检；版本不符先装再跑（CI 用）
//!   ./scripts/supply-chain.sh -h|--help    # 打印脚本帮助（与原 bash 版逐行一致）

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

/// 升级时同步改这里和 .github/workflows/daily-health.yml 的缓存 key。
const PINNED_CARGO_DENY: &str = "0.22.2";

/// 原脚本 `-h/--help` 用 `sed -n '2,20p' ... | sed 's/^# \{0,1\}//'` 打印第 2..20 行，
/// 最后一行是 `set -euo pipefail`（原版就会打出来），这里保持逐字一致。
const HELP: &str = r#"依赖巡检：跑 cargo-deny，并把工具版本钉死。

为什么要钉版本 —— 2026-11-29 实测：
  同一份 Cargo.lock，CI（cargo-deny 0.22.2）报 `advisories ok`，
  本机（0.19.0）报 2 条 unmaintained error。
根因不是配置写错，而是 cargo-deny 0.22.0 把 `advisories.unmaintained` 的
默认 scope 从 `all` 改成了 `workspace`——只查工作区直接依赖。moonpub 的
unmaintained 风险全部来自传递依赖（resvg → usvg → 字体栈），改默认之后
这条门禁对它们**完全不看**，却仍然打印「ok」。

两道防线：
  1. deny.toml 显式写 `unmaintained = "all"`，不让上游默认值替我们做决定；
  2. 本脚本钉死 cargo-deny 版本，让「同一份 Cargo.lock，同一个结论」变成
     可执行的东西，而不是一句期望。

用法：
  ./scripts/supply-chain.sh              # 巡检；版本不符则报错并给出安装命令
  ./scripts/supply-chain.sh --install    # 巡检；版本不符先装再跑（CI 用）
set -euo pipefail"#;

#[derive(Debug, PartialEq, Eq)]
enum Cli {
    Run { install: bool },
    Help,
}

fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut install = false;
    for arg in args {
        match arg.as_str() {
            "--install" => install = true,
            "-h" | "--help" => return Ok(Cli::Help),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(Cli::Run { install })
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return 128 + sig;
        }
    }
    1
}

/// 仓库根：与原脚本 `ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"` 同义。
/// 首选从当前可执行文件向上找（cargo run / target/debug 二进制都命中仓库根），
/// 找不到再退回编译期 manifest 目录。
fn repo_root() -> PathBuf {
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

/// 等价于 `cargo-deny --version 2>/dev/null | awk '{print $2}'`。
fn parse_cargo_deny_version(output: &str) -> String {
    output
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect::<Vec<_>>()
        .join("\n")
}

fn detect_current_version() -> Result<String, i32> {
    match Command::new("cargo-deny")
        .arg("--version")
        .stderr(Stdio::null())
        .output()
    {
        Ok(out) => {
            let code = exit_code(out.status);
            if code != 0 {
                return Err(code);
            }
            Ok(parse_cargo_deny_version(&String::from_utf8_lossy(
                &out.stdout,
            )))
        }
        Err(_) => Ok(String::new()),
    }
}

/// 安装之后重新读版本；与脚本一致：stderr 不吞，命令失败按 set -e 退出。
fn detect_version_after_install() -> Result<String, i32> {
    match Command::new("cargo-deny").arg("--version").output() {
        Ok(out) => {
            if !out.stderr.is_empty() {
                eprint!("{}", String::from_utf8_lossy(&out.stderr));
            }
            let code = exit_code(out.status);
            if code != 0 {
                return Err(code);
            }
            Ok(parse_cargo_deny_version(&String::from_utf8_lossy(
                &out.stdout,
            )))
        }
        Err(err) => {
            eprintln!("{err}");
            Err(127)
        }
    }
}

fn current_display(current: &str) -> &str {
    if current.is_empty() {
        "未安装"
    } else {
        current
    }
}

fn run_inherit(argv: &[&str]) -> i32 {
    match Command::new(argv[0]).args(&argv[1..]).status() {
        Ok(status) => exit_code(status),
        Err(err) => {
            eprintln!("{err}");
            127
        }
    }
}

fn install_pinned() -> i32 {
    run_inherit(&[
        "cargo",
        "install",
        "cargo-deny",
        "--locked",
        "--version",
        PINNED_CARGO_DENY,
        "--force",
    ])
}

fn cargo_home() -> PathBuf {
    match env::var_os("CARGO_HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => {
            let mut buf = env::var_os("HOME").unwrap_or_default();
            buf.push("/.cargo");
            PathBuf::from(buf)
        }
    }
}

fn git_output(db: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(db).args(args);
    match cmd.output() {
        Ok(out) if exit_code(out.status) == 0 => String::from_utf8_lossy(&out.stdout)
            .trim_end_matches('\n')
            .to_owned(),
        _ => String::new(),
    }
}

fn or_unknown(value: &str) -> &str {
    if value.is_empty() { "未知" } else { value }
}

fn format_advisory_line(date: &str, commit: &str) -> String {
    format!("advisory-db {} ({})", or_unknown(date), or_unknown(commit))
}

fn print_advisory_db(cargo_home: &Path) {
    let root = cargo_home.join("advisory-dbs");
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    for db in dirs {
        if !db.join(".git").is_dir() {
            continue;
        }
        let commit = git_output(&db, &["rev-parse", "--short", "HEAD"]);
        let date = git_output(&db, &["log", "-1", "--format=%cd", "--date=short"]);
        println!("{}", format_advisory_line(&date, &commit));
        break;
    }
}

fn run(install: bool) -> i32 {
    if let Err(err) = env::set_current_dir(repo_root()) {
        eprintln!("{err}");
        return 1;
    }
    let mut current = match detect_current_version() {
        Ok(version) => version,
        Err(code) => return code,
    };
    if current != PINNED_CARGO_DENY {
        eprintln!(
            "cargo-deny 版本不符：期望 {PINNED_CARGO_DENY}，当前 {}",
            current_display(&current)
        );
        if install {
            eprintln!("正在安装 cargo-deny {PINNED_CARGO_DENY}（首次需编译，约 2-4 分钟）…");
            let code = install_pinned();
            if code != 0 {
                return code;
            }
            current = match detect_version_after_install() {
                Ok(version) => version,
                Err(code) => return code,
            };
        } else {
            eprintln!("请先运行：");
            eprintln!("  cargo install cargo-deny --locked --version {PINNED_CARGO_DENY} --force");
            eprintln!("或者加 --install 让本脚本代劳。");
            return 3;
        }
    }
    println!("cargo-deny {current}");
    // 先把公告库拉到最新，再打印版本；顺序不能反（advisory-dbs/ 是 check 时才创建的）。
    let _ = Command::new("cargo")
        .args(["deny", "fetch", "db"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    print_advisory_db(&cargo_home());
    run_inherit(&["cargo", "deny", "check"])
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(Cli::Help) => {
            println!("{HELP}");
            std::process::exit(0);
        }
        Ok(Cli::Run { install }) => std::process::exit(run(install)),
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parse_args_supports_install_and_help() {
        assert_eq!(parse_args(&[]).unwrap(), Cli::Run { install: false });
        assert_eq!(
            parse_args(&args(&["--install"])).unwrap(),
            Cli::Run { install: true }
        );
        assert_eq!(parse_args(&args(&["-h"])).unwrap(), Cli::Help);
        assert_eq!(parse_args(&args(&["--help"])).unwrap(), Cli::Help);
        assert_eq!(
            parse_args(&args(&["--install", "--help"])).unwrap(),
            Cli::Help
        );
        assert_eq!(
            parse_args(&args(&["--bogus"])).unwrap_err(),
            "unknown argument: --bogus"
        );
        // 循环遇到未知参数立刻失败，与脚本的 case + exit 2 一致。
        assert_eq!(
            parse_args(&args(&["--bogus", "--help"])).unwrap_err(),
            "unknown argument: --bogus"
        );
    }

    #[test]
    fn parse_version_takes_second_awk_field() {
        assert_eq!(parse_cargo_deny_version("cargo-deny 0.22.2\n"), "0.22.2");
        assert_eq!(parse_cargo_deny_version("cargo-deny 0.22.2"), "0.22.2");
        assert_eq!(parse_cargo_deny_version(""), "");
        assert_eq!(parse_cargo_deny_version("cargo-deny\n"), "");
    }

    #[test]
    fn current_display_falls_back_to_not_installed() {
        assert_eq!(current_display(""), "未安装");
        assert_eq!(current_display("0.19.0"), "0.19.0");
    }

    #[test]
    fn advisory_line_uses_unknown_placeholders() {
        assert_eq!(format_advisory_line("", ""), "advisory-db 未知 (未知)");
        assert_eq!(
            format_advisory_line("2026-11-29", "abc1234"),
            "advisory-db 2026-11-29 (abc1234)"
        );
        assert_eq!(
            format_advisory_line("2026-11-29", ""),
            "advisory-db 2026-11-29 (未知)"
        );
    }

    #[test]
    fn help_keeps_original_usage_lines() {
        assert!(HELP.contains("./scripts/supply-chain.sh --install"));
        assert!(HELP.starts_with("依赖巡检：跑 cargo-deny"));
    }
}
