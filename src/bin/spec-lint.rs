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
//!   - `goal`：目标 / 背景 / 结论类一节（只认 level ≥ 2 的节标题，H1 是文档标题）；
//!   - `scope`：范围类一节（同样只认 level ≥ 2）；
//!   - `acceptance`：验收标准 / 成功标准 / 测试策略类一节（同样只认 level ≥ 2）；
//!   - `acceptance_items`：验收节里至少有 1 条列表或编号项（能逐条核对，跳过围栏代码块）。
//!
//! 建议项（默认只 warn，`--strict` 才计入失败）：
//!   - `boundary`：明确写出不做什么（Out of Scope / 不包含类标题，或范围节里围栏与行内
//!     代码之外的否定边界句）；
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
//!   - `unverifiable_items`：验收条目里既没有数字、反引号代码，也没有可核对线索词；
//!   - `placeholders`：跳过代码块与行内代码后，整篇仍有 `TODO` / `TBD` / `待定` 等占位符；
//!   - `hollow_risk`：写了风险节，但正文是空的或只有「无 / 暂无 / 低风险」这类敷衍话。
//!
//!   这四项对应幻灯片的「语言模糊」「验收主观不可验证」「风险空白或敷衍」坏味道；
//!   验收条目只扫真正的验收 / 成功标准标题（强键），没有时才回落到测试类标题，避免把
//!   `## Testing Strategy` 的验证步骤编进验收序号。只提示、不评分。
//!
//! 判定对 CJK 空格注入容错：标题先去掉所有空白再匹配，`## 成 功标 准` 与 `### 不 包 含`
//! 仍能识别（仓库存量规格里已经有一处 `### 不 包含`）。
//!
//! 退出码：0 = 全部规格满足最低结构；1 = 有规格缺必需节，或 `--strict` 下缺建议项 /
//! 引用不存在的仓库路径；2 = 输入错误（目录不存在、目录里没有 `*.md`、未知参数）。
//!
//! 边界：阻断判定只检查节的存在、验收条目形状与仓库路径存在性，不判断规格内容对不对、
//! 验收标准够不够可验证；质量提示只是不阻断的启发式，不是评分器；不解析 Markdown AST，
//! 标题（ATX `#` 与 setext `===` / `---` 下划线）与列表按行匹配，跳过 fenced code block
//! 与文档开头的 YAML frontmatter。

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
/// `--advice` 扫验收条目时的强键：真正的验收 / 成功标准标题。
const ACCEPTANCE_STRONG_KEYS: &[&str] = &["acceptance", "成功标准", "验收标准", "验收"];
/// 没有强键标题时才回落的弱键（沿用必需项 `acceptance` 的测试类匹配口径）。
const ACCEPTANCE_WEAK_KEYS: &[&str] = &["testing", "测试"];
/// 占位符残留词（`--advice`）：跳过围栏代码块与行内代码后整篇出现就提示。
const PLACEHOLDER_WORDS: &[&str] = &["TODO", "TBD", "FIXME", "XXX", "待定", "待补充", "待确认"];
/// 风险节标题关键字（`--advice`）：只有存在风险节时才检查是否空壳。
const RISK_HEADING_KEYS: &[&str] = &["risk", "风险"];
/// 风险节正文去掉空白与标点后，只剩这些敷衍短语就判空壳。
const HOLLOW_RISK_PHRASES: &[&str] = &[
    "无",
    "暂无",
    "没有",
    "无风险",
    "低风险",
    "na",
    "none",
    "tbd",
    "todo",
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
    placeholders: Vec<String>,
    hollow_risk: bool,
}

impl Advice {
    fn is_empty(&self) -> bool {
        self.vague_words.is_empty()
            && self.unverifiable_items.is_empty()
            && self.placeholders.is_empty()
            && !self.hollow_risk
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

/// setext 标题下划线：整行仅由 `=`（H1）或 `-`（H2）组成；`---` 前面是空行时只是水平线，
/// 由调用方用 `is_setext_title_text` 按「上一行必须是标题文本」过滤。
fn setext_level(line: &str) -> Option<usize> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.bytes().all(|b| b == b'=') {
        return Some(1);
    }
    if trimmed.bytes().all(|b| b == b'-') {
        return Some(2);
    }
    None
}

/// setext 标题上方的文本行：非空、不缩进（4 空格 / Tab 是代码块）、不是 ATX 标题、
/// 列表项、引用块或下划线本身。
fn is_setext_title_text(line: &str) -> bool {
    if line.trim().is_empty() || line.starts_with("    ") || line.starts_with('\t') {
        return false;
    }
    if parse_heading(line).is_some() || setext_level(line).is_some() || is_list_item(line) {
        return false;
    }
    !line.trim_start().starts_with('>')
}

/// 文档以 `---` 开头时的 YAML frontmatter：返回正文起始行下标（无 frontmatter 或未闭合返回 0）。
fn frontmatter_end_line(lines: &[&str]) -> usize {
    if lines.first().map(|line| line.trim()) != Some("---") {
        return 0;
    }
    lines
        .iter()
        .skip(1)
        .position(|line| matches!(line.trim(), "---" | "..."))
        .map(|offset| offset + 2)
        .unwrap_or(0)
}

/// 收集标题（ATX `#` 与 setext `===` / `---` 下划线式），跳过 ``` / ~~~ 围起来的代码块
/// （其中的 `# 注释` 不是标题）与文档开头的 YAML frontmatter；setext 标题的 `line` 记
/// 下划线行号（正文从下一行起），与 `section_end` / `non_fenced_body_lines` 对齐。
fn collect_headings(lines: &[&str]) -> Vec<Heading> {
    let mut out = Vec::new();
    let mut fenced = false;
    let frontmatter_end = frontmatter_end_line(lines);
    let mut idx = 0usize;
    while idx < lines.len() {
        let line = lines[idx];
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            idx += 1;
            continue;
        }
        if fenced || idx < frontmatter_end {
            idx += 1;
            continue;
        }
        if let Some((level, title)) = parse_heading(line) {
            out.push(Heading {
                level,
                title: normalize(title),
                line: idx,
            });
            idx += 1;
            continue;
        }
        let setext = if is_setext_title_text(line) {
            lines.get(idx + 1).and_then(|next| setext_level(next))
        } else {
            None
        };
        if let Some(level) = setext {
            out.push(Heading {
                level,
                title: normalize(line.trim()),
                line: idx + 1,
            });
            idx += 2;
            continue;
        }
        idx += 1;
    }
    out
}

/// 必需项 / 建议项的节标题匹配：只认 level ≥ 2 的节标题，H1 是文档标题。
fn first_matching<'a>(headings: &'a [Heading], keys: &[&str]) -> Option<&'a Heading> {
    headings
        .iter()
        .find(|h| h.level >= 2 && matches_any(&h.title, keys))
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
    non_fenced_body_lines(lines, heading, end).any(|(_, line)| is_list_item(line))
}

/// 边界既可以是 `### Out of Scope` / `### 不包含` 标题，也可以是范围节正文里的否定句。
/// 正文只认围栏代码块与行内代码之外的逐行文本，代码示例里的字眼不算边界。
fn has_boundary(lines: &[&str], headings: &[Heading], scope: Option<&Heading>) -> bool {
    if headings
        .iter()
        .any(|h| h.level >= 2 && matches_any(&h.title, BOUNDARY_HEADING_KEYS))
    {
        return true;
    }
    let Some(scope) = scope else {
        return false;
    };
    let end = section_end(lines.len(), headings, scope);
    non_fenced_body_lines(lines, scope, end).any(|(_, line)| {
        let prose = normalize(&strip_inline_code(line));
        BOUNDARY_TEXT_KEYS.iter().any(|key| prose.contains(key))
    })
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

/// 节正文里围栏代码块之外的行（带全文行号）；围栏里的 `- 项` / `1. 项` 不算列表项。
fn non_fenced_body_lines<'a>(
    lines: &[&'a str],
    heading: &Heading,
    end: usize,
) -> impl Iterator<Item = (usize, &'a str)> {
    let mut fenced = false;
    lines[heading.line + 1..end]
        .iter()
        .enumerate()
        .filter_map(move |(offset, line)| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                fenced = !fenced;
                return None;
            }
            if fenced {
                return None;
            }
            Some((heading.line + 1 + offset, *line))
        })
}

/// 验收节里的顶层列表项（不缩进、跳过围栏代码块），返回 `(行号, 原文行)`。
fn top_level_list_items<'a>(
    lines: &[&'a str],
    headings: &[Heading],
    heading: &Heading,
) -> Vec<(usize, &'a str)> {
    let end = section_end(lines.len(), headings, heading);
    non_fenced_body_lines(lines, heading, end)
        .filter(|(_, line)| !line.starts_with([' ', '\t']) && is_list_item(line))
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

/// 验收条目扫描范围：优先真正的验收 / 成功标准标题（强键），没有时才回落到测试类标题；
/// 只看 level ≥ 2 的节标题（H1 是文档标题，`# 强键验收样本` 不该把全文当验收节）；
/// 同一级别可能有多个标题，逐个取避免漏掉真正的验收节。
fn acceptance_advice_headings<'a>(headings: &'a [Heading]) -> Vec<&'a Heading> {
    let pick = |keys: &[&str]| -> Vec<&'a Heading> {
        let ranked: Vec<&'a Heading> = headings
            .iter()
            .filter(|h| h.level >= 2 && matches_any(&h.title, keys))
            .collect();
        let Some(level) = ranked.iter().map(|h| h.level).min() else {
            return Vec::new();
        };
        ranked.into_iter().filter(|h| h.level == level).collect()
    };
    let strong = pick(ACCEPTANCE_STRONG_KEYS);
    if strong.is_empty() {
        pick(ACCEPTANCE_WEAK_KEYS)
    } else {
        strong
    }
}

/// 去掉一行里成对反引号围住的行内代码（示例 `TODO` 不算占位符残留）。
fn strip_inline_code(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('`') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('`') {
            Some(close) => rest = &after[close + 1..],
            None => {
                rest = after;
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// 一行是否出现占位符：ASCII 词按词边界、不区分大小写；中文词直接包含。
fn placeholder_in_line(line: &str, word: &str) -> bool {
    if !word.is_ascii() {
        return line.contains(word);
    }
    let lowered = line.to_lowercase();
    let needle = word.to_lowercase();
    lowered.match_indices(&needle).any(|(idx, _)| {
        let before = lowered[..idx].chars().next_back();
        let after = lowered[idx + needle.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_alphanumeric())
            && !after.is_some_and(|c| c.is_ascii_alphanumeric())
    })
}

/// 整篇规格里的占位符残留（跳过围栏代码块与行内代码），按词表顺序去重。
fn placeholder_hits(text: &str) -> Vec<String> {
    let mut found: Vec<&'static str> = Vec::new();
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
        let visible = strip_inline_code(line);
        for word in PLACEHOLDER_WORDS {
            if !found.contains(word) && placeholder_in_line(&visible, word) {
                found.push(word);
            }
        }
    }
    found.into_iter().map(str::to_owned).collect()
}

/// 风险节正文去掉空白与标点后，只剩「无 / 暂无 / 低风险」这类敷衍短语就判空壳。
fn risk_has_substance(body: &str) -> bool {
    let cleaned: String = body
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    let mut rest = cleaned.as_str();
    while let Some(phrase) = HOLLOW_RISK_PHRASES
        .iter()
        .copied()
        .find(|phrase| rest.starts_with(*phrase))
    {
        rest = &rest[phrase.len()..];
    }
    rest.chars().count() >= 4
}

/// 存在风险节（取最高一级的风险节标题，忽略 H1 文档标题）且每个都被判成空壳时提示；
/// 没写风险节不提示。
fn hollow_risk_section(lines: &[&str], headings: &[Heading]) -> bool {
    let ranked: Vec<&Heading> = headings
        .iter()
        .filter(|h| h.level >= 2 && matches_any(&h.title, RISK_HEADING_KEYS))
        .collect();
    let Some(level) = ranked.iter().map(|h| h.level).min() else {
        return false;
    };
    ranked
        .into_iter()
        .filter(|h| h.level == level)
        .all(|heading| {
            let end = section_end(lines.len(), headings, heading);
            let body = lines[heading.line + 1..end]
                .iter()
                .filter(|line| parse_heading(line).is_none())
                .fold(String::new(), |mut acc, line| {
                    acc.push_str(line);
                    acc.push('\n');
                    acc
                });
            !risk_has_substance(&body)
        })
}

fn collect_advice(lines: &[&str], headings: &[Heading], text: &str) -> Advice {
    let mut vague_words: Vec<String> = Vec::new();
    let mut unverifiable_items: Vec<usize> = Vec::new();
    let mut index = 0usize;
    for heading in acceptance_advice_headings(headings) {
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
        placeholders: placeholder_hits(text),
        hollow_risk: hollow_risk_section(lines, headings),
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
    let advice = collect_advice(&lines, &headings, text);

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
        if !report.advice.placeholders.is_empty() {
            parts.push(format!(
                "占位符残留 [{}]",
                report.advice.placeholders.join(", ")
            ));
        }
        if report.advice.hollow_risk {
            parts.push("风险节为空或敷衍".to_owned());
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
    passed += selftest_advice_extended_cases(root)?;
    passed += selftest_section_guard_cases(root)?;
    passed += selftest_setext_boundary_cases(root)?;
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

fn selftest_advice_extended_cases(root: &Path) -> Result<usize, String> {
    let mut passed = 0usize;

    // 验收条目强键优先：Testing Strategy 的列表不算验收条目序号与模糊词。
    let strong = "# 强键验收样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Testing Strategy\n\n1. 跑格式化检查。\n2. 跑风格检查。\n\n## Acceptance Criteria\n\n1. 界面清晰。\n2. `src/demo.rs` 有单测覆盖。\n";
    let dir = write_fixture(root, "advice-strong-acceptance", &[("spec.md", strong)])?;
    let reports = scan_dir(&dir, root)?;
    let advice = &reports[0].advice;
    if advice.vague_words != vec!["清晰".to_owned()] {
        return Err(format!(
            "强键验收模糊词期望 [清晰]，实际 {:?}",
            advice.vague_words
        ));
    }
    if advice.unverifiable_items != vec![1] {
        return Err(format!(
            "强键验收缺可核对线索期望 [1]，实际 {:?}",
            advice.unverifiable_items
        ));
    }
    passed += 1;

    // 占位符残留：围栏代码块与行内代码里的 TODO / 待定不算残留。
    let placeholders = "# 占位符样本\n\n## Goal\n\nTODO 补齐输出，方案待定。\n\n行内示例 `TODO` 与 `待定` 不算。\n\n```text\nTODO 与 待定 在代码块里\n```\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖。\n";
    let dir = write_fixture(root, "advice-placeholders", &[("spec.md", placeholders)])?;
    let reports = scan_dir(&dir, root)?;
    let want = vec!["TODO".to_owned(), "待定".to_owned()];
    if reports[0].advice.placeholders != want {
        return Err(format!(
            "占位符残留期望 {want:?}，实际 {:?}",
            reports[0].advice.placeholders
        ));
    }
    if reports[0].advice.hollow_risk {
        return Err("没有风险节不该报风险节空壳".to_owned());
    }
    passed += 1;

    // 风险节只写「暂无」必须判空壳。
    let hollow = "# 风险空壳样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Risks\n\n暂无。\n\n## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖。\n";
    let hollow_dir = write_fixture(root, "advice-hollow-risk", &[("spec.md", hollow)])?;
    let hollow_reports = scan_dir(&hollow_dir, root)?;
    if !hollow_reports[0].advice.hollow_risk {
        return Err("风险节只写「暂无」必须被判为空壳".to_owned());
    }
    passed += 1;

    // 写实的风险节不提示；空壳样本只提示不阻断 --strict。
    let solid = "# 风险写实样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Risks And Mitigations\n\n### 风险 1：发布链路回退\n\n改动不触碰发布命令，回滚只需还原单个开关。\n\n## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖。\n";
    let solid_dir = write_fixture(root, "advice-solid-risk", &[("spec.md", solid)])?;
    let solid_reports = scan_dir(&solid_dir, root)?;
    if solid_reports[0].advice.hollow_risk {
        return Err("有实质内容的风险节不该被判成空壳".to_owned());
    }
    let quiet = render(&solid_dir, &solid_reports, true, true);
    if quiet.contains("质量提示") {
        return Err(format!("写实样本不该有质量提示：{quiet}"));
    }
    if exit_code(&hollow_reports, true) != 0 {
        return Err("风险节空壳只提示，不该阻断 --strict".to_owned());
    }
    let hollow_rendered = render(&hollow_dir, &hollow_reports, true, true);
    if !hollow_rendered.contains("风险节为空或敷衍") {
        return Err(format!("--advice 没打印风险节空壳提示：{hollow_rendered}"));
    }
    passed += 1;
    Ok(passed)
}

/// 结构判定的收紧：H1 文档标题不充当必需节 / 边界标题，围栏里的列表项不算验收条目。
fn selftest_section_guard_cases(root: &Path) -> Result<usize, String> {
    let mut passed = 0usize;

    let h1_only = "# 目标与范围与验收\n\n只有文档标题，没有节标题。\n";
    let dir = write_fixture(root, "h1-only", &[("spec.md", h1_only)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "H1 文档标题不能充当目标 / 范围 / 验收节",
            strict: false,
            code: 1,
            missing: &["goal", "scope", "acceptance"],
            warnings: &["boundary", "traceability"],
        },
    )?;
    passed += 1;

    let h1_boundary = "# 不包含\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n覆盖命令行入口。\n\n## 成功标准\n\n1. 全量门禁通过。\n";
    let dir = write_fixture(root, "h1-boundary", &[("spec.md", h1_boundary)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "H1 文档标题不能充当边界节",
            strict: false,
            code: 0,
            missing: &[],
            warnings: &["boundary", "traceability"],
        },
    )?;
    passed += 1;

    let fenced_items = "# 围栏验收样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Acceptance Criteria\n\n```text\n1. 围栏里的条目不是验收项\n- 也不是\n```\n";
    let dir = write_fixture(root, "fenced-acceptance", &[("spec.md", fenced_items)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "围栏代码块里的列表项不算验收条目",
            strict: false,
            code: 1,
            missing: &["acceptance_items"],
            warnings: &[],
        },
    )?;
    passed += 1;

    Ok(passed)
}

fn selftest_setext_boundary_cases(root: &Path) -> Result<usize, String> {
    let mut passed = 0usize;

    let setext = "Spec 标题\n==========\n\nGoal\n----\n\n补齐输出。\n\nScope\n-----\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\nAcceptance Criteria\n-------------------\n\n1. `src/demo.rs` 有单测覆盖。\n";
    let dir = write_fixture(root, "setext-sections", &[("spec.md", setext)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "setext 下划线式标题满足必需节",
            strict: false,
            code: 0,
            missing: &[],
            warnings: &[],
        },
    )?;
    passed += 1;

    let fenced_boundary = "# 围栏边界样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n\n```text\n不包含：这行在围栏代码块里\n```\n\n示例里的 `不包含` 只是演示。\n\n## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖。\n";
    let dir = write_fixture(root, "fenced-boundary", &[("spec.md", fenced_boundary)])?;
    expect(
        &dir,
        root,
        &ExpectCase {
            label: "围栏与行内代码里的不包含不算边界",
            strict: false,
            code: 0,
            missing: &[],
            warnings: &["boundary"],
        },
    )?;
    passed += 1;

    Ok(passed)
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

    #[test]
    fn advice_prefers_acceptance_heading_over_testing_strategy() {
        let text = "# T\n\n## Goal\n\nx\n\n## Scope\n\nOut of Scope：不改。\n\n## Testing Strategy\n\n1. 跑格式化检查。\n2. 跑风格检查。\n\n## Acceptance Criteria\n\n1. 界面清晰。\n2. `src/demo.rs` 有测试。\n";
        let report = scan_text("x.md", text, Path::new("."));
        assert_eq!(report.advice.vague_words, vec!["清晰".to_owned()]);
        assert_eq!(report.advice.unverifiable_items, vec![1]);
    }

    #[test]
    fn h1_title_never_acts_as_acceptance_or_risk_section() {
        let text = "# 验收风险样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n\n## Acceptance Criteria\n\n1. 界面清晰。\n";
        let report = scan_text("x.md", text, Path::new("."));
        assert_eq!(report.advice.vague_words, vec!["清晰".to_owned()]);
        assert_eq!(report.advice.unverifiable_items, vec![1]);
        assert!(!report.advice.hollow_risk);
    }

    #[test]
    fn h1_never_satisfies_required_sections_or_boundary() {
        let h1_only = "# 目标与范围与验收\n\n只有文档标题。\n";
        let report = scan_text("x.md", h1_only, Path::new("."));
        assert_eq!(report.missing, vec!["goal", "scope", "acceptance"]);
        assert_eq!(report.warnings, vec!["boundary", "traceability"]);

        let h1_boundary =
            "# 不包含\n\n## Goal\n\nx\n\n## Scope\n\n覆盖入口。\n\n## 成功标准\n\n1. 通过。\n";
        let report = scan_text("x.md", h1_boundary, Path::new("."));
        assert!(report.missing.is_empty());
        assert_eq!(report.warnings, vec!["boundary", "traceability"]);
    }

    #[test]
    fn fenced_list_items_do_not_satisfy_acceptance_items() {
        let text = "# T\n\n## Goal\n\nx\n\n## Scope\n\nOut of Scope：不改。\n\n## Acceptance Criteria\n\n```text\n1. 围栏里的条目\n```\n";
        let report = scan_text("x.md", text, Path::new("."));
        assert_eq!(report.missing, vec!["acceptance_items"]);
        assert!(report.advice.unverifiable_items.is_empty());
    }

    #[test]
    fn placeholders_ignore_inline_code_and_fences() {
        let text = "# T\n\n## Goal\n\nTODO 与待定。\n\n`TODO` 与 `待定` 是示例。\n\n```text\nFIXME 在代码块里\n```\n";
        let report = scan_text("x.md", text, Path::new("."));
        assert_eq!(
            report.advice.placeholders,
            vec!["TODO".to_owned(), "待定".to_owned()]
        );
        assert!(!report.advice.hollow_risk);
    }

    #[test]
    fn hollow_risk_only_flags_empty_or_dismissive_section() {
        let dismissive = "# T\n\n## Risks\n\n暂无。\n";
        assert!(
            scan_text("x.md", dismissive, Path::new("."))
                .advice
                .hollow_risk
        );
        let solid = "# T\n\n## Risks\n\n发布前先跑离线合规包，回滚只需恢复原开关。\n";
        assert!(!scan_text("x.md", solid, Path::new(".")).advice.hollow_risk);
        let none = "# T\n\n## Goal\n\n没有风险节。\n";
        assert!(!scan_text("x.md", none, Path::new(".")).advice.hollow_risk);
    }

    #[test]
    fn setext_headings_satisfy_required_sections() {
        let text = "Spec 标题\n==========\n\nGoal\n----\n\n补齐输出。\n\nScope\n-----\n\nOut of Scope：不改。\n\nAcceptance Criteria\n-------------------\n\n1. `src/demo.rs` 有单测覆盖。\n";
        let report = scan_text("x.md", text, Path::new("."));
        assert!(report.missing.is_empty());
        assert!(!report.warnings.contains(&"boundary"));
    }

    #[test]
    fn thematic_break_and_frontmatter_do_not_create_headings() {
        let lines = vec![
            "---",
            "title: 示例",
            "---",
            "",
            "Scope",
            "-----",
            "",
            "---",
            "",
            "```text",
            "Fake",
            "====",
            "```",
        ];
        let headings = collect_headings(&lines);
        let titles: Vec<&str> = headings.iter().map(|h| h.title.as_str()).collect();
        assert_eq!(titles, vec!["scope"]);
        assert_eq!(headings[0].level, 2);
        assert_eq!(headings[0].line, 5);

        let empty = vec!["text", "", "---", ""];
        assert!(collect_headings(&empty).is_empty());
        let list = vec!["- item", "---"];
        assert!(collect_headings(&list).is_empty());
    }

    #[test]
    fn boundary_words_in_fence_or_inline_code_do_not_count() {
        let text = "# T\n\n## Goal\n\nx\n\n## Scope\n\n- 改 `src/demo.rs`\n\n```text\n不包含：围栏示例\n```\n\n`不包含` 只是行内示例。\n\n## Acceptance Criteria\n\n1. 通过。\n";
        let report = scan_text("x.md", text, Path::new("."));
        assert!(report.warnings.contains(&"boundary"));

        let real = "# T\n\n## Goal\n\nx\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Acceptance Criteria\n\n1. 通过。\n";
        let report = scan_text("x.md", real, Path::new("."));
        assert!(!report.warnings.contains(&"boundary"));
    }
}
