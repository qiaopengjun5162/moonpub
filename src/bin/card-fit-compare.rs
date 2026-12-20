//! 替代旧 `compare.py`：把 `card_html::wrapped_lines` 的模型预测逐条对到
//! Chrome 实测行数上，直出 Rust 断言字面量。
//!
//! 用法：`cargo run --quiet --bin card-fit-compare -- <card.html> ... [--strict]`
//! 默认与旧脚本一致：有不一致只打印，退出码 0；`--strict` 时有不一致退出码 1。
//! 退出码：0 = 完成；1 = 测量失败或 `--strict` 下有不一致；2 = 用法错。

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use moonpub::card_fit::{compare_section, measure_html};
use moonpub::system::find_chrome;

const USAGE: &str = "用法: card-fit-compare <card.html> ... [--strict]\n\
\n\
用现行 wrapped_lines 模型预测每张卡片 HTML 各元素行数，与 Chrome 实测逐条对账。\n\
默认退出码 0（仅报告）；--strict 时不一致退出码 1。退出码 2=用法错。";

struct Options {
    strict: bool,
    paths: Vec<String>,
}

enum Cli {
    Help,
    Run(Options),
    Bad(String),
}

fn parse_args(args: &[String]) -> Cli {
    let mut strict = false;
    let mut paths = Vec::new();
    let mut help = false;
    for arg in args {
        match arg.as_str() {
            "--help" | "-h" => help = true,
            "--strict" => strict = true,
            other if other.starts_with('-') => return Cli::Bad(format!("未知参数 {other}")),
            other => paths.push(other.to_string()),
        }
    }
    if help {
        return Cli::Help;
    }
    if paths.is_empty() {
        return Cli::Bad("缺少卡片 HTML 路径".to_string());
    }
    Cli::Run(Options { strict, paths })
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

fn render_section(path: &Path, work_dir: &Path) -> Result<(String, usize), String> {
    let data = measure_html(path, work_dir)?;
    Ok(compare_section(&label_for_path(path), &data))
}

fn summary_line(total_bad: usize) -> String {
    format!("\n# 不一致元素数: {total_bad}")
}

fn run(options: &Options) -> i32 {
    if find_chrome().is_none() {
        eprintln!("未找到 Chrome/Chromium：card-fit-compare 需要本机 Google Chrome（headless）");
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
    let mut total_bad = 0usize;
    for arg in &options.paths {
        let path = Path::new(arg);
        match render_section(path, work_dir.path()) {
            Ok((section, bad)) => {
                println!("{section}");
                total_bad += bad;
            }
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                failed = true;
            }
        }
    }
    println!("{}", summary_line(total_bad));
    if failed || (options.strict && total_bad > 0) {
        1
    } else {
        0
    }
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
        Cli::Run(options) => ExitCode::from(run(&options) as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moonpub::card_fit::{ProbeData, ProbeElement, compare_predictions};

    fn element(text: &str, font: f64, lines: usize) -> ProbeElement {
        ProbeElement {
            tag: "p".to_string(),
            text: text.to_string(),
            font,
            line_height: (font * 1.6 * 10.0).round() / 10.0,
            height: 112.23,
            lines,
            rects: lines,
        }
    }

    #[test]
    fn card_fit_compare_usage_is_printed_for_help() {
        let text = usage();
        assert!(text.contains("card-fit-compare <card.html> ... [--strict]"));
        assert!(text.contains("--strict 时不一致退出码 1"));
    }

    #[test]
    fn card_fit_compare_parse_args_handles_flags_and_rejects_unknown() {
        assert!(matches!(parse_args(&["--help".to_string()]), Cli::Help));
        assert!(
            matches!(parse_args(&[]), Cli::Bad(message) if message.contains("缺少卡片 HTML 路径"))
        );
        assert!(
            matches!(parse_args(&["--bogus".to_string()]), Cli::Bad(message) if message.contains("未知参数 --bogus"))
        );
        match parse_args(&[
            "a.html".to_string(),
            "--strict".to_string(),
            "b.html".to_string(),
        ]) {
            Cli::Run(options) => {
                assert!(options.strict);
                assert_eq!(options.paths, vec!["a.html", "b.html"]);
            }
            _ => panic!("路径与 --strict 应进入执行模式"),
        }
    }

    #[test]
    fn card_fit_compare_uses_current_width_model_not_the_retired_fit_py_ruler() {
        // 20 个 `→` @44px：旧 fit.py 把 `→` 当 0.55em（总宽 11em <= 19.09em）算 1 行；
        // 现行模型把它当 1em（20em > 19.09em）算 2 行。实测 2 行时必须判 OK。
        let text = "→".repeat(20);
        let matching = ProbeData {
            over: Some(0),
            main: Some(791.77),
            els: vec![element(&text, 44.0, 2)],
            error: None,
        };
        let (section, bad) = compare_section("cards/01.html", &matching);
        assert_eq!(bad, 0, "{section}");
        assert!(
            section.contains("  OK   p real=2 pred=2 font=44 len=20"),
            "{section}"
        );

        let (report, bad) = compare_predictions("cards/01.html", &matching);
        assert_eq!(bad, 0, "{report}");
        assert!(report.contains("pred=2"), "{report}");
        assert!(report.ends_with("# 不一致元素数: 0\n"), "{report}");
    }

    #[test]
    fn card_fit_compare_counts_prediction_diffs_and_summary_uses_the_total() {
        let data = ProbeData {
            over: Some(0),
            main: Some(791.77),
            els: vec![
                element("→".repeat(20).as_str(), 44.0, 1),
                element("0".repeat(31).as_str(), 44.0, 1),
            ],
            error: None,
        };
        let (section, bad) = compare_section("cards/01.html", &data);
        assert_eq!(bad, 2, "{section}");
        assert!(
            section.contains("  DIFF  p real=1 pred=2 font=44 len=20"),
            "{section}"
        );
        assert!(!section.contains("# 不一致元素数"), "{section}");
        assert_eq!(summary_line(bad), "\n# 不一致元素数: 2");
    }

    #[test]
    fn card_fit_compare_render_section_rejects_html_without_body_close() {
        let dir = tempfile::tempdir().expect("临时目录");
        let html = dir.path().join("no-body.html");
        fs::write(&html, "<html><body><p>没有结束标签").expect("写夹具");
        let error = render_section(&html, dir.path()).expect_err("没有 </body> 必须失败");
        assert!(error.contains("</body>"), "{error}");
    }

    #[test]
    fn card_fit_compare_label_for_path_uses_parent_dir_and_file_name() {
        assert_eq!(
            label_for_path(Path::new("renxing-cards.cards/02.html")),
            "renxing-cards.cards/02.html"
        );
        assert_eq!(label_for_path(Path::new("02.html")), "02.html");
    }
}
