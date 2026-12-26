//! Measure line coverage and enforce the documented floor.
//! Rust implementation of scripts/coverage.sh; the shell script only forwards.
//!
//! Usage:
//!   ./scripts/coverage.sh                  # clean, measure, report, enforce floor
//!   ./scripts/coverage.sh --report         # reuse the last run, no re-execution
//!   ./scripts/coverage.sh --html           # also write target/llvm-cov/html
//!   ./scripts/coverage.sh --keep-artifacts # skip the clean step (faster, may over-count)
//!
//! The floor exists so the verifiable part of the codebase cannot silently rot.
//! It is deliberately below the measured value: raise it when coverage rises,
//! never lower it to make a red build green.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Run,
    Report,
}

#[derive(Debug, PartialEq, Eq)]
struct Options {
    mode: Mode,
    want_html: bool,
    keep_artifacts: bool,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options {
        mode: Mode::Run,
        want_html: false,
        keep_artifacts: false,
    };
    for arg in args {
        match arg.as_str() {
            "--report" => opts.mode = Mode::Report,
            "--html" => opts.want_html = true,
            "--keep-artifacts" => opts.keep_artifacts = true,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(opts)
}

fn resolve_floor(value: Option<&str>) -> String {
    match value {
        Some(v) if !v.is_empty() => v.to_owned(),
        _ => "78".to_owned(),
    }
}

fn floor_from_env() -> String {
    let value = env::var("COVERAGE_FLOOR").ok();
    resolve_floor(value.as_deref())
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

fn is_executable_file(path: &Path) -> bool {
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

/// 等价于 `command -v <name>`：按 PATH 顺序找可执行文件。
fn find_in_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    for dir in env::split_paths(&paths) {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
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

fn run_measure(keep_artifacts: bool) -> i32 {
    if !keep_artifacts {
        // 先清掉上一次的插桩产物，避免已改名/拆分模块的旧 .profraw 被合并进报告。
        let code = run_inherit(&["cargo", "llvm-cov", "clean", "--workspace"]);
        if code != 0 {
            return code;
        }
    }
    if find_in_path("cargo-nextest").is_some() {
        run_inherit(&["cargo", "llvm-cov", "nextest", "--no-report"])
    } else {
        run_inherit(&["cargo", "llvm-cov", "--no-report", "--no-fail-fast"])
    }
}

fn run_floor_check(floor: &str) -> i32 {
    // 只吞 stdout：失败时的诊断信息留在 stderr，与脚本 `>/dev/null` 一致。
    let status = match Command::new("cargo")
        .args([
            "llvm-cov",
            "report",
            "--summary-only",
            "--fail-under-lines",
            floor,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(status) => status,
        Err(err) => {
            eprintln!("{err}");
            return 127;
        }
    };
    exit_code(status)
}

fn run(args: &[String]) -> i32 {
    if let Err(err) = env::set_current_dir(repo_root()) {
        eprintln!("{err}");
        return 1;
    }
    let floor = floor_from_env();
    // 与原脚本顺序一致：先查工具，再解析参数。
    if find_in_path("cargo-llvm-cov").is_none() {
        eprintln!("cargo-llvm-cov is required: cargo install cargo-llvm-cov --locked");
        return 1;
    }
    let opts = match parse_args(args) {
        Ok(opts) => opts,
        Err(msg) => {
            eprintln!("{msg}");
            return 2;
        }
    };
    if opts.mode == Mode::Run {
        let code = run_measure(opts.keep_artifacts);
        if code != 0 {
            return code;
        }
    }
    println!();
    println!("== Per-file line coverage ==");
    let code = run_inherit(&["cargo", "llvm-cov", "report", "--summary-only"]);
    if code != 0 {
        return code;
    }
    if opts.want_html {
        let code = run_inherit(&["cargo", "llvm-cov", "report", "--html"]);
        if code != 0 {
            return code;
        }
        println!();
        println!("HTML report: target/llvm-cov/html/index.html");
    }
    println!();
    let code = run_floor_check(&floor);
    if code != 0 {
        return code;
    }
    println!("Coverage floor OK (lines >= {floor}%).");
    0
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    std::process::exit(run(&args));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parse_args_defaults_and_flags() {
        assert_eq!(
            parse_args(&[]).unwrap(),
            Options {
                mode: Mode::Run,
                want_html: false,
                keep_artifacts: false
            }
        );
        assert_eq!(parse_args(&args(&["--report"])).unwrap().mode, Mode::Report);
        let opts = parse_args(&args(&["--html", "--keep-artifacts"])).unwrap();
        assert!(opts.want_html);
        assert!(opts.keep_artifacts);
        assert_eq!(opts.mode, Mode::Run);
        // --report 之后再给 --html 仍保持 report 模式。
        let opts = parse_args(&args(&["--report", "--html"])).unwrap();
        assert_eq!(opts.mode, Mode::Report);
        assert!(opts.want_html);
    }

    #[test]
    fn parse_args_rejects_unknown_with_exact_message() {
        assert_eq!(
            parse_args(&args(&["--bogus"])).unwrap_err(),
            "unknown argument: --bogus"
        );
        assert_eq!(
            parse_args(&args(&["--report", "extra"])).unwrap_err(),
            "unknown argument: extra"
        );
        // --help 不在原脚本支持列表里，同样是 unknown argument（rc2）。
        assert_eq!(
            parse_args(&args(&["--help"])).unwrap_err(),
            "unknown argument: --help"
        );
    }

    #[test]
    fn floor_defaults_to_78_and_respects_env_value() {
        assert_eq!(resolve_floor(None), "78");
        assert_eq!(resolve_floor(Some("")), "78");
        assert_eq!(resolve_floor(Some("82")), "82");
        assert_eq!(resolve_floor(Some("80.5")), "80.5");
    }
}
