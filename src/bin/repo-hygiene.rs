//! `repo-hygiene`：把 git 工作区未提交项分类成可复核的报告（只读）。
//!
//! 不执行 `git add` / `git commit` / `git push`，不写任何文件；不新增 `moonpub`
//! 子命令，因此不动 `src/cli.rs` / `src/help.rs::COMMANDS` / MCP 契约。
//! 退出码：0 = 报告已输出；1 = `--strict` 命中需人工确认项；2 = 输入/环境错误。

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use moonpub::hygiene::{self, CommitGroup, HygieneReport, IgnoreSuggestion, Item};

const HELP: &str = "\
repo-hygiene —— 只读分类 git 工作区未提交项

  --repo <dir>   要检查的 git 仓库（默认当前目录所在仓库根）
  --json         输出 hygiene/v1 JSON
  --strict       存在需人工确认（advice=review）的未提交项时退出 1
  --help, -h     显示本帮助

退出码：0 = 报告已输出；1 = --strict 命中需人工确认项；2 = 输入/环境错误。";

struct Args {
    repo: Option<PathBuf>,
    json: bool,
    strict: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        repo: None,
        json: false,
        strict: false,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--repo" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--repo 后面需要跟目录".to_owned())?;
                parsed.repo = Some(PathBuf::from(value));
            }
            "--json" => parsed.json = true,
            "--strict" => parsed.strict = true,
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok(parsed)
}

fn resolve_repo(arg: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = arg {
        return Ok(path.to_path_buf());
    }
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|error| format!("无法执行 git：{error}"))?;
    if !output.status.success() {
        return Err("当前目录不在 git 仓库内，且未传 --repo".to_owned());
    }
    let root = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if root.is_empty() {
        return Err("git rev-parse --show-toplevel 输出为空".to_owned());
    }
    Ok(PathBuf::from(root))
}

fn print_group(group: &CommitGroup) {
    println!("  {} ({}):", group.name, group.paths.len());
    const PREVIEW: usize = 10;
    for path in group.paths.iter().take(PREVIEW) {
        println!("    {path}");
    }
    if group.paths.len() > PREVIEW {
        println!("    ... 另有 {} 项", group.paths.len() - PREVIEW);
    }
}

fn print_suggestion(suggestion: &IgnoreSuggestion) {
    let state = if suggestion.already_present {
        "present"
    } else {
        "missing"
    };
    println!(
        "  {}  {}  [{}]  {}",
        suggestion.file, suggestion.pattern, state, suggestion.reason
    );
}

fn print_item(item: &Item) {
    let marker = if item.tracked { "tracked" } else { "untracked" };
    println!(
        "  {:<14} {:<12} {:<9} {}  (rule={})",
        item.category.as_str(),
        item.advice.as_str(),
        marker,
        item.path,
        item.rule
    );
}

fn print_text(report: &HygieneReport) {
    println!("repo: {}", report.repo_root);
    println!("branch: {} @ {}", report.branch, report.head);
    println!(
        "modified: {}, untracked: {}, total: {}",
        report.modified,
        report.untracked,
        report.items.len()
    );
    println!("categories:");
    for (name, count) in &report.categories {
        println!("  {name}: {count}");
    }
    println!("commit groups:");
    for group in &report.commit_groups {
        print_group(group);
    }
    println!("ignore suggestions:");
    for suggestion in &report.ignore_suggestions {
        print_suggestion(suggestion);
    }
    println!("items ({}):", report.items.len());
    for item in &report.items {
        print_item(item);
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{HELP}");
        return;
    }
    let parsed = match parse_args(&args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{error}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    let repo = match resolve_repo(parsed.repo.as_deref()) {
        Ok(repo) => repo,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            std::process::exit(2);
        }
    };
    let report = match hygiene::build_report(&repo) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            std::process::exit(2);
        }
    };
    if parsed.json {
        match serde_json::to_string_pretty(&report) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("repo-hygiene：序列化报告失败：{error}");
                std::process::exit(2);
            }
        }
    } else {
        print_text(&report);
    }
    if parsed.strict && hygiene::has_review_items(&report) {
        std::process::exit(1);
    }
}
