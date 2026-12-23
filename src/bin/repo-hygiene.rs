//! `repo-hygiene`：把 git 工作区未提交项分类成可复核的报告（默认只读）。
//!
//! 默认不写任何文件；只有显式 `--apply` 才把缺失的 ignore 规则幂等追加到
//! 仓库根 `.gitignore` 与 `writing/articles/.gitignore` 的 marker 块。
//! 不执行 `git add` / `git commit` / `git push`，不触碰 vault；不新增 `moonpub`
//! 子命令，因此不动 `src/cli.rs` / `src/help.rs::COMMANDS` / MCP 契约。
//! 退出码：0 = 报告已输出/变更已完成；1 = `--strict` 命中需人工确认项；2 = 输入/环境/写入错误。

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use moonpub::hygiene::{
    self, CommitGroup, HygieneReport, IgnoreApplyOutcome, IgnorePlan, IgnoreSuggestion, Item,
};

const HELP: &str = "\
repo-hygiene —— 只读分类 git 工作区未提交项

  --repo <dir>   要检查的 git 仓库（默认当前目录所在仓库根）
  --json         输出 hygiene/v1 JSON
  --strict       存在需人工确认（advice=review）的未提交项时退出 1
  --apply        把缺失的 ignore 规则幂等追加到 .gitignore / writing/articles/.gitignore
  --help, -h     显示本帮助

不带 --apply 时不写任何文件；--apply 只接受 git 仓库根，且只写上述两个 .gitignore。
退出码：0 = 报告已输出/变更已完成；1 = --strict 命中需人工确认项；2 = 输入/环境/写入错误。";

struct Args {
    repo: Option<PathBuf>,
    json: bool,
    strict: bool,
    apply: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        repo: None,
        json: false,
        strict: false,
        apply: false,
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
            "--apply" => parsed.apply = true,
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

fn print_apply_plan(plan: &[IgnorePlan]) {
    let mut any = false;
    for entry in plan {
        if entry.missing.is_empty() {
            println!("  {}  up to date", entry.file);
            continue;
        }
        any = true;
        println!("  {}  (+{} lines)", entry.file, entry.missing.len());
        for pattern in &entry.missing {
            println!("+ {pattern}");
        }
    }
    if !any {
        println!("nothing to apply");
    }
}

fn print_apply_outcomes(outcomes: &[IgnoreApplyOutcome]) {
    let mut total = 0usize;
    for outcome in outcomes {
        if outcome.appended.is_empty() {
            println!("  {}  unchanged", outcome.file);
            continue;
        }
        total += outcome.appended.len();
        println!(
            "  {}  appended {} line(s)",
            outcome.file,
            outcome.appended.len()
        );
    }
    println!("apply summary: {total} line(s) appended");
}

fn run_apply(repo: &Path, json: bool) -> i32 {
    let plan = match hygiene::ignore_apply_plan(repo) {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            return 2;
        }
    };
    if !json {
        print_apply_plan(&plan);
    }
    let outcomes = match hygiene::apply_ignore_plan(repo) {
        Ok(outcomes) => outcomes,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            return 2;
        }
    };
    if json {
        let payload = serde_json::json!({
            "schema": hygiene::SCHEMA,
            "apply": outcomes,
        });
        match serde_json::to_string_pretty(&payload) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("repo-hygiene：序列化结果失败：{error}");
                return 2;
            }
        }
    } else {
        print_apply_outcomes(&outcomes);
    }
    0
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
    if parsed.apply {
        std::process::exit(run_apply(&repo, parsed.json));
    }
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
