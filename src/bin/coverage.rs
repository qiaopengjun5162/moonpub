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
use std::process::{Command, Stdio};

use moonpub::bin_support::{exit_code, find_in_path, project_root, run_inherit};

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

fn run_summary() -> Result<String, i32> {
    let output = match Command::new("cargo")
        .args(["llvm-cov", "report", "--summary-only"])
        .stderr(Stdio::inherit())
        .output()
    {
        Ok(output) => output,
        Err(err) => {
            eprintln!("{err}");
            return Err(127);
        }
    };
    let code = exit_code(&output.status);
    if code != 0 {
        return Err(code);
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    print!("{text}");
    Ok(text)
}

fn header_columns(header: &str) -> Result<Vec<String>, String> {
    const GROUPS: [&str; 4] = ["Regions", "Functions", "Lines", "Branches"];
    let words: Vec<&str> = header.split_whitespace().collect();
    if words.first() != Some(&"Filename") {
        return Err("cargo llvm-cov summary has no Filename header".to_string());
    }
    let mut columns = vec!["Filename".to_string()];
    let mut group: Option<&str> = None;
    let mut i = 1;
    while i < words.len() {
        match words[i] {
            lane @ ("Regions" | "Functions" | "Lines" | "Branches") => {
                group = Some(lane);
                columns.push(lane.to_string());
                i += 1;
            }
            "Missed" => {
                let lane = *words
                    .get(i + 1)
                    .ok_or_else(|| "cargo llvm-cov summary header ends after Missed".to_string())?;
                if !GROUPS.contains(&lane) {
                    return Err(format!("unknown coverage group after Missed: {lane}"));
                }
                columns.push(format!("Missed {lane}"));
                i += 2;
            }
            "Cover" => {
                let lane =
                    group.ok_or_else(|| "Cover column without a coverage group".to_string())?;
                columns.push(format!("{lane} Cover"));
                i += 1;
            }
            "Executed" => {
                columns.push("Functions Cover".to_string());
                i += 1;
            }
            other => return Err(format!("unknown coverage column label: {other}")),
        }
    }
    Ok(columns)
}

fn parse_percent(token: &str) -> Result<f64, String> {
    token
        .trim_end_matches('%')
        .parse::<f64>()
        .map_err(|_| format!("invalid coverage percentage: {token}"))
}

fn line_coverage_from_summary(summary: &str) -> Result<f64, String> {
    let mut lines = summary.lines();
    let header = lines
        .by_ref()
        .find(|line| line.split_whitespace().next() == Some("Filename"))
        .ok_or_else(|| "cargo llvm-cov summary has no Filename header".to_string())?;
    let columns = header_columns(header)?;
    let index = columns
        .iter()
        .position(|column| column == "Lines Cover")
        .ok_or_else(|| "cargo llvm-cov summary has no Lines coverage column".to_string())?;
    let total = lines
        .find(|line| {
            line.strip_prefix("TOTAL")
                .is_some_and(|rest| rest.starts_with([' ', '\t']))
        })
        .ok_or_else(|| "cargo llvm-cov summary has no TOTAL row".to_string())?;
    let fields: Vec<&str> = total.split_whitespace().collect();
    let token = fields
        .get(index)
        .ok_or_else(|| "TOTAL row has no value for Lines coverage column".to_string())?;
    parse_percent(token)
}

fn enforce_floor(summary: &str, floor: &str) -> i32 {
    let actual = match line_coverage_from_summary(summary) {
        Ok(actual) => actual,
        Err(err) => {
            eprintln!("{err}");
            return 1;
        }
    };
    let floor_value = match floor.parse::<f64>() {
        Ok(value) => value,
        Err(_) => {
            eprintln!("invalid COVERAGE_FLOOR: {floor}");
            return 2;
        }
    };
    println!("[gate column: Lines] TOTAL lines coverage: {actual:.2}% (floor {floor}%)");
    if actual < floor_value {
        eprintln!("Coverage floor FAILED (lines {actual:.2}% < {floor}%).");
        return 1;
    }
    println!("Coverage floor OK (lines >= {floor}%).");
    0
}

fn run(args: &[String]) -> i32 {
    if let Err(err) = env::set_current_dir(project_root()) {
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
    let summary = match run_summary() {
        Ok(summary) => summary,
        Err(code) => return code,
    };
    if opts.want_html {
        let code = run_inherit(&["cargo", "llvm-cov", "report", "--html"]);
        if code != 0 {
            return code;
        }
        println!();
        println!("HTML report: target/llvm-cov/html/index.html");
    }
    println!();
    enforce_floor(&summary, &floor)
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

    #[test]
    fn line_coverage_reads_lines_cover_column_by_header_name() {
        let reordered = "\
Filename    Lines    Missed Lines    Cover    Regions    Missed Regions    Cover    Functions    Missed Functions    Executed    Branches    Missed Branches    Cover
----------------------------------------------------------------------------------------------------------------------------------------------------------------
TOTAL       125547   23018           81.67%   152080     29706             80.47%   12943        2826               78.17%      0           0                  -
";
        assert_eq!(line_coverage_from_summary(reordered).unwrap(), 81.67);
    }

    #[test]
    fn line_coverage_rejects_malformed_summaries() {
        let missing_header = "TOTAL 1 2 81.67%\n";
        assert!(
            line_coverage_from_summary(missing_header)
                .unwrap_err()
                .contains("Filename")
        );
        let missing_total = "Filename Lines Missed Lines Cover\n";
        assert!(
            line_coverage_from_summary(missing_total)
                .unwrap_err()
                .contains("TOTAL")
        );
        let bad_percent = "\
Filename Lines Missed Lines Cover
TOTAL 1 2 nope%
";
        assert!(
            line_coverage_from_summary(bad_percent)
                .unwrap_err()
                .contains("invalid coverage percentage")
        );
        let unknown_column = "Filename Mystery\nTOTAL 1\n";
        assert!(
            line_coverage_from_summary(unknown_column)
                .unwrap_err()
                .contains("unknown coverage column label")
        );
    }
}
