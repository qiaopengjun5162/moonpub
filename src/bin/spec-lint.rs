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
//! 路径核验（默认档只提示，`--strict` 计入失败）：
//!   - `broken_paths`：反引号里以 `src/`、`tests/`、`scripts/`、`docs/`、`.github/` 等仓库
//!     目录开头，或精确等于顶层已提交文件（`AGENTS.md` / `Justfile` / `gates.toml` …）
//!     的引用，必须在 `--root`（默认当前目录）下真实存在——把「提到路径」从字符串命中
//!     升级成「指向的路径存在」。
//!
//! 质量提示（只有 `--advice` 才打印，**不阻断**、不改退出码，`--strict` 也不计入失败）：
//!   - `vague_words`：验收条目里出现「尽量 / 适当 / 清晰 / 友好」这类模糊词；
//!   - `unverifiable_items`：验收条目里既没有数字、反引号代码，也没有可核对线索词。
//!
//!   这两项对应幻灯片的「语言模糊」与「验收主观不可验证」坏味道，只提示、不评分。
//!
//! 判定对 CJK 空格注入容错：标题先去掉所有空白再匹配，`## 成 功标 准` 与 `### 不 包 含`
//! 仍能识别（仓库存量规格里已经有一处 `### 不 包含`）。
//!
//! 退出码：0 = 全部规格满足最低结构；1 = 有规格缺必需节，或 `--strict` 下缺建议项 /
//! 引用不存在的仓库路径；2 = 输入错误（目录不存在、目录里没有 `*.md`、未知参数）。
//!
//! 边界：阻断判定只检查节的存在、验收条目形状与仓库路径存在性，不判断规格内容对不对、
//! 验收标准够不够可验证；质量提示只是不阻断的启发式，不是评分器；不解析 Markdown AST，
//! 标题与列表按行匹配，跳过 fenced code block 里的行。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DEFAULT_DIR: &str = "docs/superpowers/specs";
const USAGE: &str = "用法: spec-lint [--dir DIR] [--root DIR] [--strict] [--advice] [--selftest]";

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

/// 反引号里以这些目录前缀开头的引用，按仓库根（`--root`）核验存在性。
const REPO_DIR_PREFIXES: &[&str] = &[
    "src/",
    "tests/",
    "scripts/",
    "docs/",
    ".github/",
    "mcp/",
    "obsidian-plugin/",
];
/// 顶层已提交文件：精确命中才核验（gitignore 的本地配置如 `moonpub.toml` 不在其中）。
const REPO_TOP_LEVEL_FILES: &[&str] = &[
    "AGENTS.md",
    "CLAUDE.md",
    "PROGRESS.md",
    "README.md",
    "README_zh.md",
    "Justfile",
    "Cargo.toml",
    "clean.toml",
    "deny.toml",
    "gates.toml",
    "invariants.toml",
    "promises.tsv",
    "evidence.tsv",
    "evidence.json",
    "_typos.toml",
];
/// 验收条目里的模糊词（幻灯片「语言模糊」坏味道）：只提示，不阻断。
const VAGUE_WORDS: &[&str] = &[
    "尽量",
    "尽可能",
    "适当",
    "合理地",
    "大约",
    "若干",
    "等等",
    "之类",
    "友好",
    "流畅",
    "完善",
    "良好",
    "高效",
    "简洁",
    "清晰",
    "合理",
];
/// 验收条目里至少出现一个才算「可核对线索」的词；数字与反引号代码另算。
const VERIFIABLE_KEYWORDS: &[&str] = &[
    "测试",
    "通过",
    "失败",
    "退出",
    "返回",
    "输出",
    "报错",
    "错误",
    "包含",
    "等于",
    "不变",
    "不改变",
    "禁止",
    "拒绝",
    "必须",
    "记录",
    "覆盖",
    "存在",
    "一致",
    "区分",
    "新增",
    "删除",
    "文件",
    "路径",
    "命令",
    "字段",
    "状态",
    "校验",
    "验证",
    "保留",
];

#[derive(Debug, Clone)]
struct Heading {
    level: usize,
    title: String,
    line: usize,
}

#[derive(Debug, Clone, Default)]
struct Advice {
    vague_words: Vec<String>,
    unverifiable_items: Vec<usize>,
}

impl Advice {
    fn is_empty(&self) -> bool {
        self.vague_words.is_empty() && self.unverifiable_items.is_empty()
    }
}

#[derive(Debug, Clone)]
struct SpecReport {
    file: String,
    missing: Vec<&'static str>,
    warnings: Vec<&'static str>,
    broken_paths: Vec<String>,
    advice: Advice,
}

impl SpecReport {
    fn ok(&self) -> bool {
        self.missing.is_empty()
    }

    fn strict_ok(&self) -> bool {
        self.missing.is_empty() && self.warnings.is_empty() && self.broken_paths.is_empty()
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

/// 一行里的单个反引号内联代码片段（`a` `b` → ["a", "b"]）；落单的反引号忽略。
fn inline_code_spans(line: &str) -> Vec<&str> {
    let mut spans = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('`') {
        let after = &rest[open + 1..];
        match after.find('`') {
            Some(close) => {
                spans.push(&after[..close]);
                rest = &after[close + 1..];
            }
            None => break,
        }
    }
    spans
}

/// 把反引号 token 归一成仓库相对路径；通配 / 占位 / 绝对路径 / 仓库外路径返回 None。
fn repo_path_candidate(token: &str) -> Option<&str> {
    if token.is_empty() || token.chars().any(char::is_whitespace) {
        return None;
    }
    if token.contains(['*', '<', '>', '{', '}', '~', '$', '|']) {
        return None;
    }
    let trimmed = token
        .trim_end_matches([',', '.', ';', ':', '，', '。', '；', '：', '、', '）', ')'])
        .trim_end_matches('/');
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return None;
    }
    let prefixed = REPO_DIR_PREFIXES
        .iter()
        .any(|prefix| trimmed.starts_with(prefix));
    if prefixed || REPO_TOP_LEVEL_FILES.contains(&trimmed) {
        Some(trimmed)
    } else {
        None
    }
}

/// 规格里反引号引用的仓库路径必须在 `root` 下真实存在（跳过 fenced code block）。
fn broken_repo_paths(text: &str, root: &Path) -> Vec<String> {
    let mut broken = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        for token in inline_code_spans(line) {
            let Some(path) = repo_path_candidate(token) else {
                continue;
            };
            if !root.join(path).exists() {
                broken.push(path.to_owned());
            }
        }
    }
    broken.sort();
    broken.dedup();
    broken
}

/// 验收节里的顶层列表项（不缩进），返回 `(行号, 原文行)`。
fn top_level_list_items<'a>(
    lines: &[&'a str],
    headings: &[Heading],
    heading: &Heading,
) -> Vec<(usize, &'a str)> {
    let end = section_end(lines.len(), headings, heading);
    lines[heading.line + 1..end]
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.starts_with([' ', '\t']) && is_list_item(line))
        .map(|(offset, line)| (heading.line + 1 + offset, *line))
        .collect()
}

fn has_verifiable_cue(item: &str) -> bool {
    let body = list_item_body(item);
    body.chars().any(|c| c.is_ascii_digit())
        || body.contains('`')
        || VERIFIABLE_KEYWORDS.iter().any(|key| body.contains(key))
}

/// 去掉列表标记（`- ` / `* ` / `+ ` / `1. ` / `2) `），只看条目正文。
fn list_item_body(line: &str) -> &str {
    let t = line.trim();
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(marker) {
            return rest.trim();
        }
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && digits < t.len() {
        let after = &t[digits..];
        if let Some(rest) = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))
        {
            return rest.trim();
        }
    }
    t
}

fn collect_advice(lines: &[&str], headings: &[Heading]) -> Advice {
    // 一份规格可能同时有「测试策略」与「成功标准」两节：取匹配标题里最高的一级，
    // 逐节扫顶层条目（序号跨节连续），避免把同一节重复计两次。
    let ranked: Vec<&Heading> = headings
        .iter()
        .filter(|h| matches_any(&h.title, ACCEPTANCE_KEYS))
        .collect();
    let Some(level) = ranked.iter().map(|h| h.level).min() else {
        return Advice::default();
    };
    let mut vague_words: Vec<String> = Vec::new();
    let mut unverifiable_items: Vec<usize> = Vec::new();
    let mut index = 0usize;
    for heading in ranked.into_iter().filter(|h| h.level == level) {
        for (_, item) in top_level_list_items(lines, headings, heading) {
            index += 1;
            let body = list_item_body(item);
            for word in VAGUE_WORDS {
                if body.contains(word) && !vague_words.iter().any(|seen| seen == word) {
                    vague_words.push((*word).to_owned());
                }
            }
            if !has_verifiable_cue(item) {
                unverifiable_items.push(index);
            }
        }
    }
    Advice {
        vague_words,
        unverifiable_items,
    }
}

fn scan_text(file: &str, text: &str, root: &Path) -> SpecReport {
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
    let broken_paths = broken_repo_paths(text, root);
    let advice = collect_advice(&lines, &headings);

    SpecReport {
        file: file.to_owned(),
        missing,
        warnings,
        broken_paths,
        advice,
    }
}

fn scan_dir(dir: &Path, root: &Path) -> Result<Vec<SpecReport>, String> {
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
        reports.push(scan_text(&name, &text, root));
    }
    Ok(reports)
}

fn exit_code(reports: &[SpecReport], strict: bool) -> u8 {
    let failed = reports
        .iter()
        .any(|r| if strict { !r.strict_ok() } else { !r.ok() });
    u8::from(failed)
}

fn render(dir: &Path, reports: &[SpecReport], strict: bool, advice: bool) -> String {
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
        if !report.broken_paths.is_empty() {
            notes.push(format!(
                "仓库路径不存在 [{}]",
                report.broken_paths.join(", ")
            ));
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
    if advice {
        out.push_str(&render_advice(reports));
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
                "（--strict 把建议项与不存在的仓库路径也计入失败）"
            } else {
                ""
            }
        ));
    }
    out
}

fn render_advice(reports: &[SpecReport]) -> String {
    let hinted: Vec<&SpecReport> = reports
        .iter()
        .filter(|report| !report.advice.is_empty())
        .collect();
    if hinted.is_empty() {
        return String::new();
    }
    let mut out = String::from("[spec-lint] 质量提示（不阻断，不改退出码）：\n");
    for report in hinted {
        let mut parts = Vec::new();
        if !report.advice.vague_words.is_empty() {
            parts.push(format!("模糊词 [{}]", report.advice.vague_words.join(", ")));
        }
        if !report.advice.unverifiable_items.is_empty() {
            let items: Vec<String> = report
                .advice
                .unverifiable_items
                .iter()
                .map(usize::to_string)
                .collect();
            parts.push(format!("验收条目缺可核对线索 [{}]", items.join(", ")));
        }
        out.push_str(&format!("  - {}：{}\n", report.file, parts.join("；")));
    }
    out
}

struct Cli {
    dir: PathBuf,
    root: PathBuf,
    strict: bool,
    advice: bool,
    selftest: bool,
}

fn parse_cli(args: &[String]) -> Result<Cli, String> {
    let mut cli = Cli {
        dir: PathBuf::from(DEFAULT_DIR),
        root: PathBuf::from("."),
        strict: false,
        advice: false,
        selftest: false,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--dir" => {
                let value = iter.next().ok_or("--dir 后面缺目录参数")?;
                cli.dir = PathBuf::from(value);
            }
            "--root" => {
                let value = iter.next().ok_or("--root 后面缺仓库根目录参数")?;
                cli.root = PathBuf::from(value);
            }
            "--strict" => cli.strict = true,
            "--advice" => cli.advice = true,
            "--selftest" => cli.selftest = true,
            other => return Err(format!("未知参数 `{other}`")),
        }
    }
    Ok(cli)
}

fn run(cli: &Cli) -> Result<u8, String> {
    let reports = scan_dir(&cli.dir, &cli.root)?;
    print!("{}", render(&cli.dir, &reports, cli.strict, cli.advice));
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

struct ExpectCase<'a> {
    label: &'a str,
    strict: bool,
    code: u8,
    missing: &'a [&'a str],
    warnings: &'a [&'a str],
}

fn expect(dir: &Path, root: &Path, case: &ExpectCase<'_>) -> Result<(), String> {
    let reports = scan_dir(dir, root)?;
    let got = exit_code(&reports, case.strict);
    if got != case.code {
        return Err(format!(
            "{}：期望退出码 {}，实际 {got}（{reports:?}）",
            case.label, case.code
        ));
    }
    let first = &reports[0];
    if first.missing != case.missing {
        return Err(format!(
            "{}：期望缺必需节 {:?}，实际 {:?}",
            case.label, case.missing, first.missing
        ));
    }
    if first.warnings != case.warnings {
        return Err(format!(
            "{}：期望建议项 {:?}，实际 {:?}",
            case.label, case.warnings, first.warnings
        ));
    }
    Ok(())
}

fn write_probe(root: &Path, rel: &str) -> Result<(), String> {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("建自测探针目录失败：{e}"))?;
    }
    fs::write(&path, "// selftest probe\n").map_err(|e| format!("写自测探针失败：{e}"))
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
    // 合成样本反复引用 `src/demo.rs`：先把这个探针放进自测根，路径核验才只看
    // 「引用存在 / 不存在」这一件事，不会因为探针缺席把全部样本判成路径缺失。
    write_probe(root, "src/demo.rs")?;
    let mut passed = 0usize;
    passed += selftest_structure_cases(root)?;
    passed += selftest_acceptance_cases(root)?;
    passed += selftest_warning_cases(root)?;
    passed += selftest_path_cases(root)?;
    passed += selftest_advice_cases(root)?;
    passed += selftest_input_cases(root)?;
    println!("[selftest] OK：{passed} 个场景全过");
    Ok(0)
}

fn selftest_structure_cases(root: &Path) -> Result<usize, String> {
    let mut passed = 0usize;
    let good = write_fixture(root, "good", &[("spec.md", GOOD_SPEC)])?;
    expect(
        &good,
        root,
        &ExpectCase {
            label: "合规样本必须放行",
            strict: false,
            code: 0,
            missing: &[],
            warnings: &[],
        },
    )?;
    passed += 1;

    let no_title = GOOD_SPEC.replacen("# 示例设计\n", "", 1);
    let dir = write_fixture(root, "no-title", &[("spec.md", &no_title)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "缺 H1 标题必须红",
            strict: false,
            code: 1,
            missing: &["title"],
            warnings: &[],
        },
    )?;
    passed += 1;

    let no_goal = GOOD_SPEC.replace("## Goal\n\n为演示命令补齐输出。\n\n", "");
    let dir = write_fixture(root, "no-goal", &[("spec.md", &no_goal)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "缺目标节必须红",
            strict: false,
            code: 1,
            missing: &["goal"],
            warnings: &[],
        },
    )?;
    passed += 1;

    let no_scope = GOOD_SPEC.replace(
        "## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n",
        "",
    );
    let dir = write_fixture(root, "no-scope", &[("spec.md", &no_scope)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "缺范围节必须红",
            strict: false,
            code: 1,
            missing: &["scope"],
            warnings: &["boundary"],
        },
    )?;
    passed += 1;
    Ok(passed)
}

fn selftest_acceptance_cases(root: &Path) -> Result<usize, String> {
    let mut passed = 0usize;
    let no_acceptance = GOOD_SPEC.replace(
        "## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖新分支。\n2. 全量门禁通过。\n",
        "",
    );
    let dir = write_fixture(root, "no-acceptance", &[("spec.md", &no_acceptance)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "缺验收节必须红",
            strict: false,
            code: 1,
            missing: &["acceptance"],
            warnings: &[],
        },
    )?;
    passed += 1;

    let hollow = GOOD_SPEC.replace(
        "1. `src/demo.rs` 有单测覆盖新分支。\n2. 全量门禁通过。\n",
        "待补充。\n",
    );
    let dir = write_fixture(root, "hollow-acceptance", &[("spec.md", &hollow)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "验收节没有可核对条目必须红",
            strict: false,
            code: 1,
            missing: &["acceptance_items"],
            warnings: &[],
        },
    )?;
    passed += 1;

    let spaced = "# 空格注入样本\n\n## 目 标\n\n补齐输出。\n\n## 范 围\n\n- 只改 `src/demo.rs`\n\n### 不 包 含\n\n- 不改发布链路\n\n## 成 功标 准\n\n1. 全量门禁通过。\n";
    let dir = write_fixture(root, "spaced-headings", &[("spec.md", spaced)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "被注入空格的标题仍要识别",
            strict: false,
            code: 0,
            missing: &[],
            warnings: &[],
        },
    )?;
    passed += 1;

    let negated = "# 否定句边界样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n只覆盖 `src/demo.rs` 的渲染，不修改微信 API 链路。\n\n## 成功标准\n\n1. 全量门禁通过。\n";
    let dir = write_fixture(root, "negated-boundary", &[("spec.md", negated)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "范围节里的否定边界句满足建议项",
            strict: false,
            code: 0,
            missing: &[],
            warnings: &[],
        },
    )?;
    passed += 1;
    Ok(passed)
}

fn selftest_warning_cases(root: &Path) -> Result<usize, String> {
    let mut passed = 0usize;
    let warn_only = "# 无边界样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n覆盖命令行入口。\n\n## 成功标准\n\n1. 全量门禁通过。\n";
    let dir = write_fixture(root, "warn-only", &[("spec.md", warn_only)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "缺建议项默认放行",
            strict: false,
            code: 0,
            missing: &[],
            warnings: &["boundary", "traceability"],
        },
    )?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "--strict 下缺建议项必须红",
            strict: true,
            code: 1,
            missing: &[],
            warnings: &["boundary", "traceability"],
        },
    )?;
    passed += 1;
    Ok(passed)
}

fn selftest_path_cases(root: &Path) -> Result<usize, String> {
    let mut passed = 0usize;
    let ghost_spec = GOOD_SPEC.replace("src/demo.rs", "src/missing.rs");
    let ghost = write_fixture(root, "ghost-path", &[("spec.md", &ghost_spec)])?;
    let reports = scan_dir(&ghost, root)?;
    let want = vec!["src/missing.rs".to_owned()];
    if reports[0].broken_paths != want {
        return Err(format!(
            "引用不存在的仓库路径必须点名：期望 {want:?}，实际 {:?}",
            reports[0].broken_paths
        ));
    }
    expect(
        &ghost,
        root,
        &ExpectCase {
            label: "引用不存在的仓库路径默认档只提示",
            strict: false,
            code: 0,
            missing: &[],
            warnings: &[],
        },
    )?;
    expect(
        &ghost,
        root,
        &ExpectCase {
            label: "--strict 下引用不存在的仓库路径必须红",
            strict: true,
            code: 1,
            missing: &[],
            warnings: &[],
        },
    )?;
    passed += 1;

    let resolved_root = root.join("resolved-root");
    write_probe(&resolved_root, "src/missing.rs")?;
    expect(
        &ghost,
        &resolved_root,
        &ExpectCase {
            label: "仓库路径真实存在时 --strict 放行",
            strict: true,
            code: 0,
            missing: &[],
            warnings: &[],
        },
    )?;
    passed += 1;

    let glob_spec = GOOD_SPEC.replace(
        "- Out of Scope：不改发布链路\n",
        "- Out of Scope：不改发布链路，示例 `src/*.rs` 与 `Inbox/Feishu/` 不核验\n",
    );
    let glob = write_fixture(root, "glob-path", &[("spec.md", &glob_spec)])?;
    let reports = scan_dir(&glob, root)?;
    if !reports[0].broken_paths.is_empty() {
        return Err(format!(
            "通配符与仓库外路径不该被当成仓库路径：{:?}",
            reports[0].broken_paths
        ));
    }
    passed += 1;
    Ok(passed)
}

fn selftest_advice_cases(root: &Path) -> Result<usize, String> {
    let spec = "# 质量提示样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Acceptance Criteria\n\n1. 界面尽量清晰友好。\n2. `src/demo.rs` 有单测覆盖。\n3. 用户觉得好用。\n";
    let dir = write_fixture(root, "advice", &[("spec.md", spec)])?;
    let reports = scan_dir(&dir, root)?;
    let advice = &reports[0].advice;
    let want_words = vec!["尽量".to_owned(), "友好".to_owned(), "清晰".to_owned()];
    if advice.vague_words != want_words {
        return Err(format!(
            "验收条目模糊词期望 {want_words:?}，实际 {:?}",
            advice.vague_words
        ));
    }
    if advice.unverifiable_items != vec![1, 3] {
        return Err(format!(
            "验收条目可核对线索期望 [1, 3]，实际 {:?}",
            advice.unverifiable_items
        ));
    }
    // 质量提示不阻断：--strict 不改退出码（边界与仓库路径都满足）。
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "质量提示不阻断 --strict",
            strict: true,
            code: 0,
            missing: &[],
            warnings: &[],
        },
    )?;
    let rendered = render(&dir, &reports, true, true);
    if !rendered.contains("质量提示") || !rendered.contains("验收条目缺可核对线索") {
        return Err(format!("--advice 没有打印质量提示：{rendered}"));
    }
    let quiet = render(&dir, &reports, true, false);
    if quiet.contains("质量提示") {
        return Err(format!("未开 --advice 不该打印质量提示：{quiet}"));
    }
    Ok(1)
}

fn selftest_input_cases(root: &Path) -> Result<usize, String> {
    let missing_dir = root.join("does-not-exist");
    if scan_dir(&missing_dir, root).is_ok() {
        return Err("不存在的目录必须报输入错".to_owned());
    }
    let empty = write_fixture(root, "empty", &[])?;
    if scan_dir(&empty, root).is_ok() {
        return Err("空目录必须报输入错（空清单上的全部通过是假绿）".to_owned());
    }
    Ok(1)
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
        let report = scan_text(
            "x.md",
            "## 背景\n\n只有背景，没有范围和验收。\n",
            Path::new("."),
        );
        assert_eq!(report.missing, vec!["title", "scope", "acceptance"]);
    }

    #[test]
    fn repo_path_candidate_keeps_repo_paths_and_drops_placeholders() {
        assert_eq!(repo_path_candidate("src/demo.rs"), Some("src/demo.rs"));
        assert_eq!(repo_path_candidate("src/radar/"), Some("src/radar"));
        assert_eq!(repo_path_candidate("AGENTS.md"), Some("AGENTS.md"));
        assert_eq!(repo_path_candidate("src/a.rs，"), Some("src/a.rs"));
        assert_eq!(repo_path_candidate("Inbox/Feishu/"), None);
        assert_eq!(repo_path_candidate("~/.config/moonpub/session.json"), None);
        assert_eq!(repo_path_candidate("src/*.rs"), None);
        assert_eq!(repo_path_candidate("src/a b.rs"), None);
    }

    #[test]
    fn inline_code_spans_pairs_backticks_per_line() {
        assert_eq!(
            inline_code_spans("改 `src/a.rs` 与 `tests/b.rs`"),
            vec!["src/a.rs", "tests/b.rs"]
        );
        assert_eq!(inline_code_spans("bad `unclosed"), Vec::<&str>::new());
    }

    #[test]
    fn advice_flags_vague_and_unverifiable_items() {
        let text = "# T\n\n## Goal\n\nx\n\n## Scope\n\nx\n\n## Acceptance Criteria\n\n1. 尽量稳定。\n2. `src/demo.rs` 有测试。\n";
        let report = scan_text("x.md", text, Path::new("."));
        assert_eq!(report.advice.vague_words, vec!["尽量".to_owned()]);
        assert_eq!(report.advice.unverifiable_items, vec![1]);
    }
}
