//! 规范驱动（Spec-Driven Development）最低结构门禁：检查库里跟踪的规格文档是否把
//! 「目标 / 范围 / 可验证验收标准」说清楚，缺必需节即失败。
//!
//! 为什么需要它：`docs/superpowers/specs/*.md` 是设计开工前对需求的规格化记录，但此前
//! 只有自由文本格式，没有任何机器检查「这份规格有没有说清目标、边界和验收」。规范驱动
//! 把「拿一段模糊提示让模型生成」换成「先写清目标、边界、约束与验收标准，再让实现跟上」，
//! 规格本身也得可验证、可追踪、结构化。本工具只守最低结构：
//!
//! 必需项（缺一即退出 1）：
//!   - `title`：至少一个非空 H1 标题；
//!   - `goal`：目标 / 背景 / 结论类一节；
//!   - `scope`：范围类一节；
//!   - `acceptance`：验收标准 / 成功标准 / 测试策略类一节；
//!   - `acceptance_items`：验收节里至少有 1 条列表或编号项（能逐条核对）。
//!
//! 建议项（默认只 warn，`--strict` 才计入失败）：
//!   - `boundary`：明确写出不做什么（Out of Scope / 不包含类标题，或范围节里的否定边界句）；
//!   - `traceability`：提到仓库内路径或命令，把规格接回真实代码。
//!
//! 判定对 CJK 空格注入容错：标题先去掉所有空白再匹配，`## 成 功标 准` 与 `### 不 包 含`
//! 仍能识别（仓库存量规格里已经有一处 `### 不 包含`）。
//!
//! 退出码：0 = 全部规格满足最低结构；1 = 有规格缺必需节，或 `--strict` 下缺建议项；
//! 2 = 输入错误（目录不存在、目录里没有 `*.md`、未知参数）。
//!
//! 边界：只检查节的存在与验收条目形状，不判断规格内容对不对、验收标准够不够可验证；
//! 不解析 Markdown AST，标题与列表按行匹配，跳过 fenced code block 里的行。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DEFAULT_DIR: &str = "docs/superpowers/specs";
const USAGE: &str = "用法: spec-lint [--dir DIR] [--strict] [--selftest]";

const GOAL_KEYS: &[&str] = &["goal", "why", "target", "目标", "背景", "结论"];
const SCOPE_KEYS: &[&str] = &["scope", "范围"];
const ACCEPTANCE_KEYS: &[&str] = &[
    "acceptance",
    "成功标准",
    "验收标准",
    "验收",
    "testing",
    "测试",
];
const BOUNDARY_HEADING_KEYS: &[&str] = &[
    "outofscope",
    "notinscope",
    "nongoal",
    "非目标",
    "不包含",
    "不做",
];
const BOUNDARY_TEXT_KEYS: &[&str] = &[
    "不包含",
    "不修改",
    "不改",
    "不动",
    "不触碰",
    "只覆盖",
    "不做",
    "不影响",
    "不污染",
];
const TRACE_KEYS: &[&str] = &[
    "src/",
    "scripts/",
    "tests/",
    "docs/",
    ".github/",
    "cargo.toml",
    "justfile",
    "readme",
    "agents.md",
    "progress.md",
    "moonpub ",
];

#[derive(Debug, Clone)]
struct Heading {
    level: usize,
    title: String,
    line: usize,
}

#[derive(Debug, Clone)]
struct SpecReport {
    file: String,
    missing: Vec<&'static str>,
    warnings: Vec<&'static str>,
}

impl SpecReport {
    fn ok(&self) -> bool {
        self.missing.is_empty()
    }

    fn strict_ok(&self) -> bool {
        self.missing.is_empty() && self.warnings.is_empty()
    }
}

/// 标题归一化：去掉所有空白（含全角空格）并转小写，让 `成 功标 准` 与 `成功标准` 同形。
fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn matches_any(title: &str, keys: &[&str]) -> bool {
    keys.iter().any(|key| title.contains(key))
}

/// 解析标题行：返回 `(级别, 原文标题)`；`#` 后没有空白的行（如 `#tag`）不算标题。
fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim_start();
    let level = trimmed.bytes().take_while(|b| *b == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    Some((level, rest.trim()))
}

/// 收集标题，跳过 ``` / ~~~ 围起来的代码块（其中的 `# 注释` 不是标题）。
fn collect_headings(lines: &[&str]) -> Vec<Heading> {
    let mut out = Vec::new();
    let mut fenced = false;
    for (line_no, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        if let Some((level, title)) = parse_heading(line) {
            out.push(Heading {
                level,
                title: normalize(title),
                line: line_no,
            });
        }
    }
    out
}

fn first_matching<'a>(headings: &'a [Heading], keys: &[&str]) -> Option<&'a Heading> {
    headings.iter().find(|h| matches_any(&h.title, keys))
}

/// 某个标题的节正文范围 `[start, end)`：到下一个级别不高于它的标题之前。
fn section_end(lines_len: usize, headings: &[Heading], heading: &Heading) -> usize {
    headings
        .iter()
        .filter(|h| h.line > heading.line && h.level <= heading.level)
        .map(|h| h.line)
        .next()
        .unwrap_or(lines_len)
}

fn is_list_item(line: &str) -> bool {
    let t = line.trim();
    for marker in ["- ", "* ", "+ "] {
        if t.starts_with(marker) && t.len() > marker.len() {
            return true;
        }
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits >= t.len() {
        return false;
    }
    let after = &t[digits..];
    after.starts_with(". ") || after.starts_with(") ")
}

fn has_acceptance_items(lines: &[&str], headings: &[Heading], heading: &Heading) -> bool {
    let end = section_end(lines.len(), headings, heading);
    lines[heading.line + 1..end].iter().any(|l| is_list_item(l))
}

/// 边界既可以是 `### Out of Scope` / `### 不包含` 标题，也可以是范围节正文里的否定句。
fn has_boundary(lines: &[&str], headings: &[Heading], scope: Option<&Heading>) -> bool {
    if headings
        .iter()
        .any(|h| matches_any(&h.title, BOUNDARY_HEADING_KEYS))
    {
        return true;
    }
    let Some(scope) = scope else {
        return false;
    };
    let end = section_end(lines.len(), headings, scope);
    let body: String = lines[scope.line + 1..end].concat();
    let normalized = normalize(&body);
    BOUNDARY_TEXT_KEYS
        .iter()
        .any(|key| normalized.contains(key))
}

fn has_traceability(text: &str) -> bool {
    let lowered = text.to_lowercase();
    TRACE_KEYS.iter().any(|key| lowered.contains(key))
}

fn scan_text(file: &str, text: &str) -> SpecReport {
    let lines: Vec<&str> = text.lines().collect();
    let headings = collect_headings(&lines);
    let mut missing = Vec::new();
    let mut warnings = Vec::new();

    let title = headings
        .iter()
        .find(|h| h.level == 1 && !h.title.is_empty());
    if title.is_none() {
        missing.push("title");
    }
    if first_matching(&headings, GOAL_KEYS).is_none() {
        missing.push("goal");
    }
    let scope = first_matching(&headings, SCOPE_KEYS);
    if scope.is_none() {
        missing.push("scope");
    }
    let acceptance = first_matching(&headings, ACCEPTANCE_KEYS);
    match acceptance {
        None => missing.push("acceptance"),
        Some(h) if !has_acceptance_items(&lines, &headings, h) => {
            missing.push("acceptance_items");
        }
        Some(_) => {}
    }
    if !has_boundary(&lines, &headings, scope) {
        warnings.push("boundary");
    }
    if !has_traceability(text) {
        warnings.push("traceability");
    }

    SpecReport {
        file: file.to_owned(),
        missing,
        warnings,
    }
}

fn scan_dir(dir: &Path) -> Result<Vec<SpecReport>, String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("读不到规格目录 {}：{e}", dir.display()))?;
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|e| format!("读规格目录 {} 出错：{e}", dir.display()))?
            .path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
            files.push(path);
        }
    }
    files.sort();
    if files.is_empty() {
        return Err(format!(
            "目录 {} 里没有 *.md 规格文档：空目录上的「全部通过」是假绿",
            dir.display()
        ));
    }
    let mut reports = Vec::new();
    for path in files {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("读不动规格 {}：{e}", path.display()))?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("<non-utf8>")
            .to_owned();
        reports.push(scan_text(&name, &text));
    }
    Ok(reports)
}

fn exit_code(reports: &[SpecReport], strict: bool) -> u8 {
    let failed = reports
        .iter()
        .any(|r| if strict { !r.strict_ok() } else { !r.ok() });
    u8::from(failed)
}

fn render(dir: &Path, reports: &[SpecReport], strict: bool) -> String {
    let mut out = format!(
        "[spec-lint] {} 份规格文档（{}）\n",
        reports.len(),
        dir.display()
    );
    for report in reports {
        let mut notes = Vec::new();
        if !report.missing.is_empty() {
            notes.push(format!("缺必需节 [{}]", report.missing.join(", ")));
        }
        if !report.warnings.is_empty() {
            notes.push(format!("建议补 [{}]", report.warnings.join(", ")));
        }
        let tag = if report.ok() { "OK" } else { "FAIL" };
        if notes.is_empty() {
            out.push_str(&format!("  [{tag}] {}\n", report.file));
        } else {
            out.push_str(&format!(
                "  [{tag}] {}：{}\n",
                report.file,
                notes.join("；")
            ));
        }
    }
    let failed: Vec<&SpecReport> = reports
        .iter()
        .filter(|r| if strict { !r.strict_ok() } else { !r.ok() })
        .collect();
    if failed.is_empty() {
        let warn_count: usize = reports.iter().map(|r| r.warnings.len()).sum();
        out.push_str(&format!(
            "[spec-lint] OK：{} 份全部满足最低结构（{warn_count} 条建议）\n",
            reports.len()
        ));
    } else {
        out.push_str(&format!(
            "[spec-lint] FAIL：{}/{} 份不满足最低结构{}\n",
            failed.len(),
            reports.len(),
            if strict {
                "（--strict 把建议项也计入失败）"
            } else {
                ""
            }
        ));
    }
    out
}

struct Cli {
    dir: PathBuf,
    strict: bool,
    selftest: bool,
}

fn parse_cli(args: &[String]) -> Result<Cli, String> {
    let mut cli = Cli {
        dir: PathBuf::from(DEFAULT_DIR),
        strict: false,
        selftest: false,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dir" => {
                let value = iter.next().ok_or("--dir 后面缺目录参数")?;
                cli.dir = PathBuf::from(value);
            }
            "--strict" => cli.strict = true,
            "--selftest" => cli.selftest = true,
            other => return Err(format!("未知参数 `{other}`")),
        }
    }
    Ok(cli)
}

fn run(cli: &Cli) -> Result<u8, String> {
    let reports = scan_dir(&cli.dir)?;
    print!("{}", render(&cli.dir, &reports, cli.strict));
    Ok(exit_code(&reports, cli.strict))
}

// ---------------------------------------------------------------------------
// 自测：用合成规格文档证明判定既会红也会绿，而不是恒绿或恒红。
// ---------------------------------------------------------------------------

const GOOD_SPEC: &str = "# 示例设计\n\n## Goal\n\n为演示命令补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖新分支。\n2. 全量门禁通过。\n";

fn write_fixture(root: &Path, name: &str, files: &[(&str, &str)]) -> Result<PathBuf, String> {
    let dir = root.join(name);
    fs::create_dir_all(&dir).map_err(|e| format!("建自测目录 {} 失败：{e}", dir.display()))?;
    for (file, body) in files {
        fs::write(dir.join(file), body).map_err(|e| format!("写自测样本 {file} 失败：{e}"))?;
    }
    Ok(dir)
}

fn expect(
    label: &str,
    dir: &Path,
    strict: bool,
    want_code: u8,
    want_missing: &[&str],
    want_warnings: &[&str],
) -> Result<(), String> {
    let reports = scan_dir(dir)?;
    let got = exit_code(&reports, strict);
    if got != want_code {
        return Err(format!(
            "{label}：期望退出码 {want_code}，实际 {got}（{reports:?}）"
        ));
    }
    let first = &reports[0];
    if first.missing != want_missing {
        return Err(format!(
            "{label}：期望缺必需节 {want_missing:?}，实际 {:?}",
            first.missing
        ));
    }
    if first.warnings != want_warnings {
        return Err(format!(
            "{label}：期望建议项 {want_warnings:?}，实际 {:?}",
            first.warnings
        ));
    }
    Ok(())
}

fn selftest() -> Result<u8, String> {
    let root =
        std::env::temp_dir().join(format!("moonpub-spec-lint-selftest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).map_err(|e| format!("建自测根目录失败：{e}"))?;

    let result = selftest_cases(&root);
    let _ = fs::remove_dir_all(&root);
    result
}

fn selftest_cases(root: &Path) -> Result<u8, String> {
    let mut passed = 0usize;
    let good = write_fixture(root, "good", &[("spec.md", GOOD_SPEC)])?;
    expect("合规样本必须放行", &good, false, 0, &[], &[])?;
    passed += 1;

    let no_title = GOOD_SPEC.replacen("# 示例设计\n", "", 1);
    let dir = write_fixture(root, "no-title", &[("spec.md", &no_title)])?;
    expect("缺 H1 标题必须红", &dir, false, 1, &["title"], &[])?;
    passed += 1;

    let no_goal = GOOD_SPEC.replace("## Goal\n\n为演示命令补齐输出。\n\n", "");
    let dir = write_fixture(root, "no-goal", &[("spec.md", &no_goal)])?;
    expect("缺目标节必须红", &dir, false, 1, &["goal"], &[])?;
    passed += 1;

    let no_scope = GOOD_SPEC.replace(
        "## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n",
        "",
    );
    let dir = write_fixture(root, "no-scope", &[("spec.md", &no_scope)])?;
    expect("缺范围节必须红", &dir, false, 1, &["scope"], &["boundary"])?;
    passed += 1;

    let no_acceptance = GOOD_SPEC.replace(
        "## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖新分支。\n2. 全量门禁通过。\n",
        "",
    );
    let dir = write_fixture(root, "no-acceptance", &[("spec.md", &no_acceptance)])?;
    expect("缺验收节必须红", &dir, false, 1, &["acceptance"], &[])?;
    passed += 1;

    let hollow = GOOD_SPEC.replace(
        "1. `src/demo.rs` 有单测覆盖新分支。\n2. 全量门禁通过。\n",
        "待补充。\n",
    );
    let dir = write_fixture(root, "hollow-acceptance", &[("spec.md", &hollow)])?;
    expect(
        "验收节没有可核对条目必须红",
        &dir,
        false,
        1,
        &["acceptance_items"],
        &[],
    )?;
    passed += 1;

    let spaced = "# 空格注入样本\n\n## 目 标\n\n补齐输出。\n\n## 范 围\n\n- 只改 `src/demo.rs`\n\n### 不 包 含\n\n- 不改发布链路\n\n## 成 功标 准\n\n1. 全量门禁通过。\n";
    let dir = write_fixture(root, "spaced-headings", &[("spec.md", spaced)])?;
    expect("被注入空格的标题仍要识别", &dir, false, 0, &[], &[])?;
    passed += 1;

    let negated = "# 否定句边界样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n只覆盖 `src/demo.rs` 的渲染，不修改微信 API 链路。\n\n## 成功标准\n\n1. 全量门禁通过。\n";
    let dir = write_fixture(root, "negated-boundary", &[("spec.md", negated)])?;
    expect("范围节里的否定边界句满足建议项", &dir, false, 0, &[], &[])?;
    passed += 1;

    let warn_only = "# 无边界样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n覆盖命令行入口。\n\n## 成功标准\n\n1. 全量门禁通过。\n";
    let dir = write_fixture(root, "warn-only", &[("spec.md", warn_only)])?;
    expect(
        "缺建议项默认放行",
        &dir,
        false,
        0,
        &[],
        &["boundary", "traceability"],
    )?;
    expect(
        "--strict 下缺建议项必须红",
        &dir,
        true,
        1,
        &[],
        &["boundary", "traceability"],
    )?;
    passed += 1;

    let missing_dir = root.join("does-not-exist");
    if scan_dir(&missing_dir).is_ok() {
        return Err("不存在的目录必须报输入错".to_owned());
    }
    let empty = write_fixture(root, "empty", &[])?;
    if scan_dir(&empty).is_ok() {
        return Err("空目录必须报输入错（空清单上的全部通过是假绿）".to_owned());
    }
    passed += 1;

    println!("[selftest] OK：{passed} 个场景全过");
    Ok(0)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse_cli(&args) {
        Ok(cli) => cli,
        Err(msg) => {
            eprintln!("[spec-lint] 输入错：{msg}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if cli.selftest {
        return match selftest() {
            Ok(code) => ExitCode::from(code),
            Err(msg) => {
                eprintln!("[selftest] FAIL：{msg}");
                ExitCode::from(1)
            }
        };
    }
    match run(&cli) {
        Ok(code) => ExitCode::from(code),
        Err(msg) => {
            eprintln!("[spec-lint] 输入错：{msg}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_heading_requires_space_after_hashes() {
        assert_eq!(parse_heading("## Goal"), Some((2, "Goal")));
        assert_eq!(parse_heading("### 不 包含"), Some((3, "不 包含")));
        assert_eq!(parse_heading("#tag"), None);
        assert_eq!(parse_heading("   plain text"), None);
    }

    #[test]
    fn collect_headings_skips_fenced_code_blocks() {
        let lines = vec!["# Title", "```bash", "# not a heading", "```", "## Goal"];
        let headings = collect_headings(&lines);
        let titles: Vec<&str> = headings.iter().map(|h| h.title.as_str()).collect();
        assert_eq!(titles, vec!["title", "goal"]);
    }

    #[test]
    fn list_items_accept_bullets_and_numbers() {
        assert!(is_list_item("- item"));
        assert!(is_list_item("  1. numbered"));
        assert!(is_list_item("2) numbered"));
        assert!(!is_list_item("-"));
        assert!(!is_list_item("1."));
        assert!(!is_list_item("plain sentence"));
    }

    #[test]
    fn scan_text_reports_missing_sections() {
        let report = scan_text("x.md", "## 背景\n\n只有背景，没有范围和验收。\n");
        assert_eq!(report.missing, vec!["title", "scope", "acceptance"]);
    }
}
