//! 替代旧 `lines.py`：用 headless Chrome 实测每张卡片 HTML 里各元素占几行，
//! 并把结果直出成 Rust 断言字面量。
//!
//! 量法：元素 `getBoundingClientRect().height / computed line-height`，四舍五入。
//! 不用 `Range.getClientRects().length` —— 2026-12-14 实测它对 `text-align: justify`
//! 的段落虚高（真 2 行报 5 行，真 5 行报 11 行）。
//!
//! 用法：`cargo run --quiet --bin card-fit-lines -- <card.html> ...`
//! 退出码：0 = 全部量完；1 = 有文件测量失败或找不到 Chrome；2 = 用法错。
//! 需要本机 Google Chrome（headless）。

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use moonpub::card_fit::{format_lines_report, measure_html};
use moonpub::system::find_chrome;

const USAGE: &str = "用法: card-fit-lines <card.html> ...\n\
\n\
用 headless Chrome 实测每张卡片 HTML 里各元素的行数，输出 Rust 断言字面量。\n\
探针缺失时输出 over=NONE 并继续后续文件。退出码 0=量完 / 1=测量失败 / 2=用法错。";

enum Cli {
    Help,
    Run(Vec<String>),
    Bad(String),
}

fn parse_args(args: &[String]) -> Cli {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Cli::Help;
    }
    if args.is_empty() {
        return Cli::Bad("缺少卡片 HTML 路径".to_string());
    }
    Cli::Run(args.to_vec())
}

fn usage() -> &'static str {
    USAGE
}

/// 与旧脚本 `Path(arg).resolve().parent.name + "/" + name` 同口径的报告抬头。
fn label_for_path(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let file = resolved
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match resolved
        .parent()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
    {
        Some(parent) => format!("{parent}/{file}"),
        None => file,
    }
}

fn render_report(path: &Path, work_dir: &Path) -> Result<String, String> {
    let data = measure_html(path, work_dir)?;
    Ok(format_lines_report(&label_for_path(path), &data))
}

fn run(paths: &[String]) -> i32 {
    if find_chrome().is_none() {
        eprintln!("未找到 Chrome/Chromium：card-fit-lines 需要本机 Google Chrome（headless）");
        return 1;
    }
    let work_dir = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("创建临时目录失败: {error}");
            return 1;
        }
    };
    let mut failed = false;
    for arg in paths {
        let path = Path::new(arg);
        match render_report(path, work_dir.path()) {
            Ok(report) => println!("{report}"),
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                failed = true;
            }
        }
    }
    if failed { 1 } else { 0 }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&args) {
        Cli::Help => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Cli::Bad(message) => {
            eprintln!("{message}\n{}", usage());
            ExitCode::from(2)
        }
        Cli::Run(paths) => ExitCode::from(run(&paths) as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_fit_lines_usage_names_the_binary_and_exit_codes() {
        let text = usage();
        assert!(text.contains("card-fit-lines <card.html>"));
        assert!(text.contains("退出码 0=量完 / 1=测量失败 / 2=用法错"));
    }

    #[test]
    fn card_fit_lines_parse_args_handles_help_paths_and_empty_input() {
        assert!(matches!(parse_args(&["--help".to_string()]), Cli::Help));
        assert!(matches!(parse_args(&["-h".to_string()]), Cli::Help));
        assert!(
            matches!(parse_args(&[]), Cli::Bad(message) if message.contains("缺少卡片 HTML 路径"))
        );
        match parse_args(&["a.html".to_string(), "b.html".to_string()]) {
            Cli::Run(paths) => assert_eq!(paths, vec!["a.html", "b.html"]),
            _ => panic!("两个路径应当进入执行模式"),
        }
    }

    #[test]
    fn card_fit_lines_label_for_path_uses_parent_dir_and_file_name() {
        assert_eq!(
            label_for_path(Path::new("renxing-cards.cards/02.html")),
            "renxing-cards.cards/02.html"
        );
        assert_eq!(label_for_path(Path::new("02.html")), "02.html");
    }

    #[test]
    fn card_fit_lines_render_report_rejects_html_without_body_close() {
        let dir = tempfile::tempdir().expect("临时目录");
        let html = dir.path().join("no-body.html");
        fs::write(&html, "<html><body><p>没有结束标签").expect("写夹具");
        let error = render_report(&html, dir.path()).expect_err("没有 </body> 必须失败");
        assert!(error.contains("</body>"), "{error}");
    }
}
