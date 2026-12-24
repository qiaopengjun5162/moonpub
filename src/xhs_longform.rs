//! 小红书「写长文」发布：把一篇 Markdown 文章导入创作中心的「写长文 →
//! 从文件导入」编辑器，进入发布设置页填标题/描述/话题并点「发布」。
//!
//! 2026-12-22 真机探针（headless 1920×1080 + 真实账号，只到设置页不点发布）验证的流程：
//!
//! 1. `/publish/publish` 点「写长文」tab——页面忽略 JS 合成点击，必须 CDP 可信坐标点击；
//!    同页切到长文入口（新建文章 / 导入公众号文章 / 从文件导入），文件框是隐藏的
//!    `input.file-input`；
//! 2. 用 `DOM.setFileInputFiles` 注入本地 `.md`，页面自动跳到长文编辑器：标题是
//!    `textarea.title-input`（自动取文件名），正文是 `div.tiptap.article-editor`。
//!    导入约 7 秒，本命令轮询等到正文出现再点「下一步」；
//! 3. 「下一步」进入同 URL 的发布设置页：标题 `input[placeholder*="填写标题"]`
//!    （按导入标题预填）、描述是可见且非 `.article-editor` 的 `div.tiptap.ProseMirror`
//!    （计数 0/1000）、底部固定「发布」按钮，内容设置里的「原创声明」默认关；
//! 4. 描述写入：点编辑器 → `Input.insertText(desc)` → 真回车 → `Input.insertText(tags)`；
//!    页面会在 ASCII 标点两侧插空格，回读校验统一去空白后比对；末尾 `#话题` 会弹联想
//!    下拉，发布前移开鼠标 + Esc 关掉；
//! 5. 成功判据沿用 xhs 图文通道的 `classify_publish`（成功文案或 `/publish/success`），
//!    只认正向证据，仍停在发布页一律记为「未确认」并留截图证据。
//!
//! 正文清洗：只导入清洗后的 Markdown 文本——去 frontmatter，把 `:::intro` /
//! `:::callout` / `:::pull-quote` 转成 `>` 引用、`:::key-points` 转成 `**划重点**`、
//! `:::compact-links` 去掉围栏保留列表，并移除图片行（从文件导入不处理本地图片；
//! 移除张数写进报告与警告）。代码块里的 `:::` 原样保留。
//!
//! 默认预演（不打开浏览器、不联网）；`--execute` 才真发，且先过小红书发布台账
//! （同标题+正文指纹去重、滚动 24h 配额，默认 2 篇）。

use std::path::{Path, PathBuf};
use std::time::Duration;

use chromiumoxide::Page;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetContentQuadsParams, GetDocumentParams, Node, NodeId, QuerySelectorParams,
    SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::input::{DispatchKeyEventParams, InsertTextParams};
use chromiumoxide::layout::Point;
use serde::Serialize;

use crate::cdp;
use crate::receipt::{Execution, PublishReceipt};
use crate::xhs::{self, Jitter};
use crate::xhs_ledger::{self, Ledger, LedgerEntry};

pub(crate) const SCHEMA_VERSION: &str = "xhs-longform/v1";
pub(crate) const XHS_LONGFORM_USAGE: &str = "xhs-longform <article.md> [--title <text>] [--desc <text>] [--tags <a,b>] [--ai] [--execute] [--headed] [--temporary-profile]";

const LONG_FORM_TAB_LABEL: &str = "写长文";
const NEXT_LABEL: &str = "下一步";
const PUBLISH_LABEL: &str = "发布";
const IMPORT_INPUT_SELECTOR: &str = "input.file-input";
const DESC_MAX_CHARS: usize = xhs::BODY_MAX_CHARS;

const POLL_MS: u64 = 400;
const TAB_WAIT_MS: u64 = 20_000;
const IMPORT_INPUT_WAIT_MS: u64 = 20_000;
const EDITOR_READY_WAIT_MS: u64 = 45_000;
const SETTINGS_READY_WAIT_MS: u64 = 20_000;
const NEXT_WAIT_MS: u64 = 20_000;
const PUBLISH_BUTTON_WAIT_MS: u64 = 20_000;

/// `xhs-longform` 的输入选项（CLI 解析后原样交进来，默认全部离线）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XhsLongformOptions {
    pub article: PathBuf,
    pub title: Option<String>,
    pub desc: Option<String>,
    pub tags: Option<String>,
    /// 声明文章含 AI 生成内容（`--ai`）；frontmatter `ai_generated: true` 也进同一门禁。
    pub ai_generated: bool,
    pub execute: bool,
    pub headed: bool,
    pub temporary_profile: bool,
}

/// 离线预检产出的发布计划（预演与执行共用）。
#[derive(Debug, Clone, Serialize)]
pub struct XhsLongformPlan {
    pub article: String,
    pub slug: String,
    pub title: String,
    pub title_units: usize,
    pub desc: String,
    pub desc_chars: usize,
    pub tags: Vec<String>,
    pub tags_line: String,
    pub import_file_name: String,
    pub cleaned_chars: usize,
    pub removed_images: usize,
}

/// 浏览器阶段回执：是否已发布 + URL + 证据截图。
#[derive(Debug, Clone, Serialize)]
pub struct XhsLongformReceipt {
    pub title: String,
    pub url_after: String,
    pub screenshot: PathBuf,
    pub published: bool,
}

impl XhsLongformReceipt {
    /// 映射成统一发布台账用的中立回执；已发布才映射到 `Published`。
    pub(crate) fn neutral(&self) -> PublishReceipt {
        let url = (!self.url_after.is_empty()).then(|| self.url_after.clone());
        PublishReceipt {
            platform: "xhs",
            execution: if self.published {
                Execution::Published
            } else {
                Execution::Previewed
            },
            url,
            skipped: None,
            detail: if self.published {
                format!("长文《{}》：已发布", self.title)
            } else {
                format!(
                    "长文《{}》：未确认已发布（截图 {}）",
                    self.title,
                    self.screenshot.display()
                )
            },
        }
    }
}

/// 广告法 `high-risk` 命中（与 `xhs-publish` 共用 `src/copy_risk.rs`），同 `word@origin` 只记一次。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct XhsLongformCopyRiskFinding {
    pub word: String,
    pub origin: String,
}

/// 站外导流 / 联系方式命中，同 `word@origin` 只记一次；预演警告，`--execute` 硬拒。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct XhsLongformDiversionFinding {
    pub word: String,
    pub origin: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct XhsLongformReport {
    pub schema_version: &'static str,
    /// `plan`（预演）或 `execute`（真实浏览器流程）。
    pub mode: &'static str,
    pub plan: XhsLongformPlan,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<XhsLongformReceipt>,
    pub warnings: Vec<String>,
    /// 文章是否声明含 AI 生成内容（`--ai` 或 frontmatter `ai_generated: true`）。
    /// 为真时预演照常返回并警告；`--execute` 在过台账与打开浏览器之前硬拒：
    /// 平台治理公告禁止 AI 生成内容自动发布。
    #[serde(default)]
    pub ai_generated: bool,
    /// 标题 / 描述 / 话题 / 清洗后正文里的 `high-risk` 命中；预演照常返回并警告，
    /// 非空时 `--execute` 在过台账与打开浏览器之前硬拒。
    #[serde(default)]
    pub copy_risk_high: Vec<XhsLongformCopyRiskFinding>,
    /// 标题 / 描述 / 话题 / 清洗后正文里的站外导流与联系方式命中（链接、裸域名、
    /// 微信/二维码/电话等）；预演照常返回并警告，非空时 `--execute` 在过台账与打开浏览器之前硬拒。
    #[serde(default)]
    pub diversion_hits: Vec<XhsLongformDiversionFinding>,
    pub risk_notice: String,
    pub passed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XhsLongformError {
    /// 浏览器打开之前的本地拒绝（读写文章、清洗、标题/描述限制、发布台账）。
    Preflight(String),
    /// 浏览器会话内部失败（导航、导入、填表、点击、超时）。
    Browser(String),
}

impl std::fmt::Display for XhsLongformError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Preflight(message) | Self::Browser(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for XhsLongformError {}

// ── 纯文本处理：清洗 Markdown、标题/描述/话题 ───────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Intro,
    Quote,
    KeyPoints,
    CompactLinks,
    Other,
}

fn is_fence(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("```") || trimmed.starts_with("~~~")
}

fn is_image_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("![") && trimmed.contains("](") && trimmed.ends_with(')')
}

/// 解析一行 `:::` 围栏：`Some(None)` 是闭围栏，`Some(Some(kind))` 是开围栏。
fn parse_block_open(line: &str) -> Option<Option<BlockKind>> {
    let rest = line.trim().strip_prefix(":::")?.trim();
    if rest.is_empty() {
        return Some(None);
    }
    let name = rest.split_whitespace().next().unwrap_or_default();
    Some(Some(match name {
        "intro" => BlockKind::Intro,
        "callout" | "pull-quote" => BlockKind::Quote,
        "key-points" => BlockKind::KeyPoints,
        "compact-links" => BlockKind::CompactLinks,
        _ => BlockKind::Other,
    }))
}

fn push_blank(out: &mut Vec<String>) {
    if !out.is_empty() && out.last().is_some_and(|line| !line.is_empty()) {
        out.push(String::new());
    }
}

fn push_plain_line(out: &mut Vec<String>, trimmed: &str) {
    if trimmed.is_empty() {
        push_blank(out);
    } else {
        out.push(trimmed.to_owned());
    }
}

fn push_quote_line(out: &mut Vec<String>, trimmed: &str) {
    if trimmed.is_empty() {
        if !out.is_empty() {
            out.push(">".to_owned());
        }
    } else {
        out.push(format!("> {trimmed}"));
    }
}

fn push_body_line(out: &mut Vec<String>, line: &str, block: Option<BlockKind>) {
    let trimmed = line.trim_start();
    match block {
        Some(BlockKind::Intro | BlockKind::Quote) => push_quote_line(out, trimmed),
        _ => push_plain_line(out, trimmed),
    }
}

/// 处理 `:::` 围栏行；返回 `true` 表示该行已被消费（不作为正文输出）。
fn handle_directive_line(out: &mut Vec<String>, line: &str, block: &mut Option<BlockKind>) -> bool {
    let Some(open) = parse_block_open(line) else {
        return false;
    };
    match open {
        None => *block = None,
        Some(kind) => {
            if kind == BlockKind::KeyPoints {
                push_blank(out);
                out.push("**划重点**".to_owned());
            }
            *block = Some(kind);
        }
    }
    true
}

/// 把文章正文清洗成适合「从文件导入」的 Markdown；返回 `(清洗文本, 移除图片数)`。
///
/// 规则见模块注释：`:::` 围栏按类型转换/剥离、图片行整行删除、代码块原样保留、
/// 连续空行折叠为 1、末尾只留一个换行。
pub(crate) fn clean_article_markdown(stripped: &str) -> (String, usize) {
    let mut out: Vec<String> = Vec::new();
    let mut removed_images = 0usize;
    let mut in_code = false;
    let mut block: Option<BlockKind> = None;
    for raw in stripped.lines() {
        let line = raw.trim_end();
        if in_code {
            out.push(line.to_owned());
            if is_fence(line) {
                in_code = false;
            }
            continue;
        }
        if is_fence(line) {
            in_code = true;
            out.push(line.to_owned());
            continue;
        }
        if handle_directive_line(&mut out, line, &mut block) {
            continue;
        }
        if is_image_line(line) {
            removed_images += 1;
            continue;
        }
        push_body_line(&mut out, line, block);
    }
    while out.last().is_some_and(|line| line.is_empty()) {
        out.pop();
    }
    let text = if out.is_empty() {
        String::new()
    } else {
        format!("{}\n", out.join("\n"))
    };
    (text, removed_images)
}

/// 清洗后仍残留行首 `:::` 指令（代码块之外）就拒绝导入，避免把围栏原样贴进正文。
fn has_directive_line_outside_code(cleaned: &str) -> bool {
    let mut in_code = false;
    for line in cleaned.lines() {
        if in_code {
            if is_fence(line) {
                in_code = false;
            }
            continue;
        }
        if is_fence(line) {
            in_code = true;
            continue;
        }
        if line.trim_start().starts_with(":::") {
            return true;
        }
    }
    false
}

/// 导入文件名去非法字符（导入后的编辑器标题自动取文件名，所以文件名要和标题一致）。
fn sanitize_import_stem(title: &str) -> String {
    let mut out = String::new();
    for ch in title.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let mut trimmed = out.trim().trim_end_matches('.').trim().to_owned();
    if trimmed.chars().count() > 120 {
        trimmed = trimmed.chars().take(120).collect::<String>();
        trimmed = trimmed.trim_end().to_owned();
    }
    if trimmed.is_empty() {
        return "moonpub-longform".to_owned();
    }
    trimmed
}

fn parse_tags(raw: Option<&str>, front: &[String]) -> Vec<String> {
    let items: Vec<String> = match raw {
        Some(raw) => raw
            .split([',', '，', ';', '；', ' ', '\t', '\n'])
            .map(|part| part.trim().trim_start_matches('#').trim().to_owned())
            .collect(),
        None => front
            .iter()
            .map(|tag| tag.trim().trim_start_matches('#').trim().to_owned())
            .collect(),
    };
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !item.is_empty() && !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn tags_line(tags: &[String]) -> String {
    tags.iter()
        .map(|tag| format!("#{tag}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn text_units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// 描述 + 话题合计字符（页面按 `value.length` 计；两者都在时中间有两个换行）。
fn desc_total_chars(desc: &str, tags_line: &str) -> usize {
    match (desc.is_empty(), tags_line.is_empty()) {
        (true, true) => 0,
        (true, false) => text_units(tags_line),
        (false, true) => text_units(desc),
        (false, false) => text_units(desc) + 2 + text_units(tags_line),
    }
}

fn squash_ws(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// 描述编辑器回读校验：页面会在 ASCII 标点两侧插空格（实测 `25% ，100`），
/// 所以统一去空白后做包含判；话题按词逐个检查。
pub(crate) fn description_readback_ok(readback: &str, desc: &str, tags_line: &str) -> bool {
    let got = squash_ws(readback);
    if got.is_empty() {
        return false;
    }
    let desc_ok = desc.is_empty() || got.contains(&squash_ws(desc));
    let tags_ok = tags_line
        .split_whitespace()
        .filter(|tag| !tag.is_empty())
        .all(|tag| got.contains(&squash_ws(tag)));
    desc_ok && tags_ok
}

/// 编辑器正文就绪的下限：导入的正文长度里至少出现 1/3（夹在 30..=300），
/// 防止只渲染了标题或头两行就误判「导入完成」。
fn editor_min_len(expected_chars: usize) -> usize {
    (expected_chars / 3)
        .clamp(30, 300)
        .min(expected_chars.max(1))
}

fn resolve_title(
    opts: &XhsLongformOptions,
    front: &crate::article::Frontmatter,
    slug: &str,
) -> Result<String, XhsLongformError> {
    let raw = opts
        .title
        .clone()
        .or_else(|| front.title.clone())
        .unwrap_or_else(|| slug.to_owned());
    let title = raw.trim().to_owned();
    if title.is_empty() {
        return Err(XhsLongformError::Preflight(
            "标题为空：frontmatter 需要 title，或用 --title 提供".to_owned(),
        ));
    }
    Ok(title)
}

struct PreparedPlan {
    plan: XhsLongformPlan,
    cleaned: String,
    ai_generated: bool,
    copy_risk_high: Vec<XhsLongformCopyRiskFinding>,
    diversion_hits: Vec<XhsLongformDiversionFinding>,
}

/// 同一处 `word@origin` 只记一次；标题 / 描述与正文各自扫描，origin 已能区分。
fn push_longform_copy_risk_finding(
    findings: &mut Vec<XhsLongformCopyRiskFinding>,
    word: String,
    origin: String,
) {
    let finding = XhsLongformCopyRiskFinding { word, origin };
    if !findings.contains(&finding) {
        findings.push(finding);
    }
}

fn collect_longform_high_risk(
    findings: &mut Vec<XhsLongformCopyRiskFinding>,
    report: crate::copy_risk::CopyRiskReport,
) {
    for hit in report.hits {
        if hit.level == crate::copy_risk::Level::High {
            push_longform_copy_risk_finding(findings, hit.word, hit.origin);
        }
    }
}

/// 重扫真正要发出去的文字：标题 / 非空描述 / 每个话题走 `scan_plain`，清洗后的正文
/// （也就是导入编辑器的同一份 Markdown）走 `scan_markdown`；只收 `Level::High`。
fn scan_longform_copy_risk(
    title: &str,
    desc: &str,
    tags: &[String],
    cleaned: &str,
) -> Vec<XhsLongformCopyRiskFinding> {
    let mut findings = Vec::new();
    collect_longform_high_risk(&mut findings, crate::copy_risk::scan_plain(title, "title"));
    if !desc.is_empty() {
        collect_longform_high_risk(&mut findings, crate::copy_risk::scan_plain(desc, "desc"));
    }
    for tag in tags {
        collect_longform_high_risk(&mut findings, crate::copy_risk::scan_plain(tag, "tags"));
    }
    collect_longform_high_risk(&mut findings, crate::copy_risk::scan_markdown(cleaned));
    findings
}

/// 最多列 5 条 `word@origin`，超出只报总数。
fn list_longform_copy_risk_findings(findings: &[XhsLongformCopyRiskFinding]) -> String {
    const MAX_LISTED: usize = 5;
    let listed: Vec<String> = findings
        .iter()
        .take(MAX_LISTED)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect();
    if findings.len() > MAX_LISTED {
        format!("{} 等 {} 处", listed.join("、"), findings.len())
    } else {
        listed.join("、")
    }
}

/// 预演警告：不翻 `passed`（预演是改文案前的唯一参照），但 `--execute` 会凭它硬拒。
fn longform_copy_risk_warning(findings: &[XhsLongformCopyRiskFinding]) -> String {
    format!(
        "文章命中广告法高危词（high-risk）{} 处：{}；`--execute` 会拒绝，请改文案后重试",
        findings.len(),
        list_longform_copy_risk_findings(findings)
    )
}

/// `--execute` 前的硬拒理由；干净返回 `None`。在过台账与碰浏览器之前判。
fn longform_copy_risk_refusal(findings: &[XhsLongformCopyRiskFinding]) -> Option<String> {
    if findings.is_empty() {
        return None;
    }
    Some(format!(
        "文章命中广告法高危词（high-risk）{} 处：{}；小红书对绝对化用语、承诺效果类文案有处罚先例，\
         拒绝 --execute；请改标题 / 描述 / 话题 / 正文后重试，或人工确认后在小红书 App 内发布",
        findings.len(),
        list_longform_copy_risk_findings(findings)
    ))
}

/// 长文的站外导流与联系方式红线词。长文是整篇文章，不能直接套 `xhs_package::FORBIDDEN`
/// （它还含地域隐私词与「公众号」这类主题词），这里只收在任何语境下都属导流或
/// 联系方式的词，再加共享的裸域名检测（`crate::bare_domains`）。
const LONGFORM_DIVERSION_TERMS: &[&str] = &[
    "扫码",
    "加我",
    "加微信",
    "微信号",
    "私聊",
    "私信",
    "二维码",
    "vx",
    "http://",
    "https://",
    "www.",
    "电话",
    "手机号",
    "+86",
];

fn push_longform_diversion_finding(
    findings: &mut Vec<XhsLongformDiversionFinding>,
    word: String,
    origin: String,
) {
    let finding = XhsLongformDiversionFinding { word, origin };
    if !findings.contains(&finding) {
        findings.push(finding);
    }
}

/// 扫一个字段：导流词大小写不敏感 + 裸域名（`github.com` 也算，与 `xhs-package` 同尺）。
fn scan_field_diversion(findings: &mut Vec<XhsLongformDiversionFinding>, text: &str, origin: &str) {
    let lower = text.to_lowercase();
    for term in LONGFORM_DIVERSION_TERMS {
        if lower.contains(&term.to_lowercase()) {
            push_longform_diversion_finding(findings, (*term).to_owned(), origin.to_owned());
        }
    }
    for hit in crate::bare_domains::bare_domain_hits(text) {
        push_longform_diversion_finding(findings, hit, origin.to_owned());
    }
}

/// 重扫真正要发出去的文字（与 `copy_risk` 同一组字段：标题 / 非空描述 / 每个话题 /
/// 清洗后的正文），origin 分别为 `title` / `desc` / `tags` / `body`。
fn scan_longform_diversion(
    title: &str,
    desc: &str,
    tags: &[String],
    cleaned: &str,
) -> Vec<XhsLongformDiversionFinding> {
    let mut findings = Vec::new();
    scan_field_diversion(&mut findings, title, "title");
    if !desc.is_empty() {
        scan_field_diversion(&mut findings, desc, "desc");
    }
    for tag in tags {
        scan_field_diversion(&mut findings, tag, "tags");
    }
    scan_field_diversion(&mut findings, cleaned, "body");
    findings
}

/// 最多列 5 条 `word@origin`，超出只报总数。
fn list_longform_diversion_findings(findings: &[XhsLongformDiversionFinding]) -> String {
    const MAX_LISTED: usize = 5;
    let listed: Vec<String> = findings
        .iter()
        .take(MAX_LISTED)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect();
    if findings.len() > MAX_LISTED {
        format!("{} 等 {} 处", listed.join("、"), findings.len())
    } else {
        listed.join("、")
    }
}

/// 预演警告：不翻 `passed`，但 `--execute` 会凭它硬拒。
fn longform_diversion_warning(findings: &[XhsLongformDiversionFinding]) -> String {
    format!(
        "文章命中站外导流或联系方式 {} 处：{}；小红书对站外导流（微信/二维码/外链/电话）有违规判定先例，\
         `--execute` 会拒绝，请删除或改用平台内表达后重试",
        findings.len(),
        list_longform_diversion_findings(findings)
    )
}

/// `--execute` 前的站外导流硬拒理由；干净返回 `None`。在过台账与碰浏览器之前判。
fn longform_diversion_refusal(findings: &[XhsLongformDiversionFinding]) -> Option<String> {
    if findings.is_empty() {
        return None;
    }
    Some(format!(
        "文章命中站外导流或联系方式 {} 处：{}；小红书对站外导流（微信/二维码/外链/电话）有违规判定先例，\
         拒绝 --execute；请删除外链/裸域名/联系方式后改标题 / 描述 / 话题 / 正文重试，或人工确认后在小红书 App 内发布",
        findings.len(),
        list_longform_diversion_findings(findings)
    ))
}

/// 声明 AI 生成内容时的预演警告：不翻 `passed`，但 `--execute` 会凭它硬拒。
fn longform_ai_generated_warning(ai_generated: bool) -> Option<String> {
    ai_generated.then(|| {
        "文章标记了 AI 生成内容（--ai 或 frontmatter ai_generated: true）：平台治理公告禁止 \
         AI 生成内容自动发布，`--execute` 会拒绝；请人工在小红书 App 内发布并勾选平台 AI 声明"
            .to_owned()
    })
}

/// `--execute` 前的 AI 声明硬拒理由；未声明返回 `None`。在过台账与碰浏览器之前判。
fn longform_ai_generated_refusal(ai_generated: bool) -> Option<String> {
    ai_generated.then(|| {
        "文章标记了 AI 生成内容（--ai 或 frontmatter ai_generated: true）：小红书治理公告禁止 \
         AI 生成内容自动发布，拒绝 --execute；请人工在小红书 App 内发布并勾选「AI 生成内容」声明"
            .to_owned()
    })
}

fn build_plan(opts: &XhsLongformOptions) -> Result<PreparedPlan, XhsLongformError> {
    let raw = std::fs::read_to_string(&opts.article).map_err(|e| {
        XhsLongformError::Preflight(format!("读取文章失败（{}）：{e}", opts.article.display()))
    })?;
    let front = crate::article::parse_frontmatter(&raw);
    let ai_generated = opts.ai_generated || front.ai_generated;
    let slug = crate::article::article_slug(&opts.article)
        .map_err(|e| XhsLongformError::Preflight(format!("解析文章 slug 失败：{e}")))?;
    let title = resolve_title(opts, &front, &slug)?;
    let title_units = xhs::title_len(&title);
    if title_units > xhs::MAX_TITLE_UNITS {
        return Err(XhsLongformError::Preflight(format!(
            "标题「{title}」按小红书计长 {title_units} 单位，超过上限 {}；用 --title 缩短",
            xhs::MAX_TITLE_UNITS
        )));
    }
    let desc = opts
        .desc
        .clone()
        .or_else(|| front.digest.clone())
        .unwrap_or_default()
        .trim()
        .to_owned();
    let tags = parse_tags(opts.tags.as_deref(), &front.tags);
    let tags_line = tags_line(&tags);
    let desc_chars = desc_total_chars(&desc, &tags_line);
    if desc.is_empty() && tags_line.is_empty() {
        return Err(XhsLongformError::Preflight(
            "描述与话题都为空：frontmatter 需要 digest/tags，或用 --desc / --tags 提供".to_owned(),
        ));
    }
    if desc_chars > DESC_MAX_CHARS {
        return Err(XhsLongformError::Preflight(format!(
            "描述+话题合计 {desc_chars} 字符，超过小红书上限 {DESC_MAX_CHARS}；用 --desc / --tags 缩短"
        )));
    }
    let stripped = crate::article::strip_frontmatter(&raw);
    let (cleaned, removed_images) = clean_article_markdown(stripped);
    if cleaned.is_empty() {
        return Err(XhsLongformError::Preflight(
            "文章正文为空（去掉 frontmatter 后没有可导入内容）".to_owned(),
        ));
    }
    if has_directive_line_outside_code(&cleaned) {
        return Err(XhsLongformError::Preflight(
            "清洗后正文仍残留 ::: 指令行，拒绝导入".to_owned(),
        ));
    }
    let copy_risk_high = scan_longform_copy_risk(&title, &desc, &tags, &cleaned);
    let diversion_hits = scan_longform_diversion(&title, &desc, &tags, &cleaned);
    let stem = sanitize_import_stem(&title);
    let plan = XhsLongformPlan {
        article: opts.article.display().to_string(),
        slug,
        title,
        title_units,
        desc,
        desc_chars,
        tags,
        tags_line,
        import_file_name: format!("{stem}.md"),
        cleaned_chars: cleaned.chars().count(),
        removed_images,
    };
    Ok(PreparedPlan {
        plan,
        cleaned,
        ai_generated,
        copy_risk_high,
        diversion_hits,
    })
}

// ── 小红书发布台账（同标题+正文指纹去重 + 滚动 24h 配额） ─────────────────────

fn check_longform_ledger(
    plan: &XhsLongformPlan,
    cleaned: &str,
    warnings: &mut Vec<String>,
) -> Result<String, XhsLongformError> {
    let fingerprint = xhs_ledger::fingerprint(&plan.title, cleaned, &[]);
    let (ledger, warning) = Ledger::load(&xhs_ledger::ledger_path());
    if let Some(warning) = warning {
        warnings.push(warning);
    }
    if xhs_ledger::ignore_ledger() {
        warnings.push(format!(
            "{} 已设置：跳过小红书发布台账检查",
            xhs_ledger::IGNORE_ENV
        ));
        return Ok(fingerprint);
    }
    let now = xhs_ledger::unix_now();
    if let Some(reason) = ledger.decide(&fingerprint, None, now, xhs_ledger::daily_cap()) {
        return Err(XhsLongformError::Preflight(format!(
            "小红书发布台账拦下（{}）：{}",
            reason.code(),
            reason.text()
        )));
    }
    Ok(fingerprint)
}

fn record_longform_ledger(
    plan: &XhsLongformPlan,
    fingerprint: &str,
    url: &str,
    warnings: &mut Vec<String>,
) {
    let path = xhs_ledger::ledger_path();
    let (mut ledger, warning) = Ledger::load(&path);
    if let Some(warning) = warning {
        warnings.push(warning);
    }
    ledger.record(LedgerEntry {
        fingerprint: fingerprint.to_owned(),
        source_fingerprint: None,
        note: format!("longform-{}", plan.slug),
        title: plan.title.clone(),
        url: url.to_owned(),
        at: xhs_ledger::unix_now(),
    });
    if let Err(error) = ledger.save(&path) {
        warnings.push(format!(
            "小红书发布台账写入失败（{error}）；下次可能重复发布，请手动检查 {}",
            path.display()
        ));
    }
}

// ── 入口与报告 ───────────────────────────────────────────────────────────────

fn report_from(
    opts: &XhsLongformOptions,
    prepared: &PreparedPlan,
    receipt: Option<XhsLongformReceipt>,
    warnings: Vec<String>,
    passed: bool,
) -> XhsLongformReport {
    XhsLongformReport {
        schema_version: SCHEMA_VERSION,
        mode: if opts.execute { "execute" } else { "plan" },
        plan: prepared.plan.clone(),
        receipt,
        warnings,
        ai_generated: prepared.ai_generated,
        copy_risk_high: prepared.copy_risk_high.clone(),
        diversion_hits: prepared.diversion_hits.clone(),
        risk_notice: xhs::RISK_NOTICE.to_owned(),
        passed,
    }
}

/// 人类可读报告（预演与执行共用）。
pub(crate) fn report_text(report: &XhsLongformReport) -> String {
    let plan = &report.plan;
    let mut out = String::new();
    let mode_label = if report.mode == "execute" {
        "执行（--execute）"
    } else {
        "预演（未打开浏览器、未联网）"
    };
    out.push_str(&format!("小红书写长文 · {mode_label}\n"));
    out.push_str(&format!("  文章：{}\n", plan.article));
    out.push_str(&format!(
        "  标题：{}（{}/{} 单位）\n",
        plan.title,
        plan.title_units,
        xhs::MAX_TITLE_UNITS
    ));
    out.push_str(&format!(
        "  描述：{}（含话题合计 {}/{} 字符）\n",
        if plan.desc.is_empty() {
            "（空）"
        } else {
            &plan.desc
        },
        plan.desc_chars,
        DESC_MAX_CHARS
    ));
    out.push_str(&format!(
        "  话题：{}\n",
        if plan.tags_line.is_empty() {
            "（无）".to_owned()
        } else {
            plan.tags_line.clone()
        }
    ));
    out.push_str(&format!(
        "  导入文件：{}（清洗后 {} 字符，移除 {} 张图片）\n",
        plan.import_file_name, plan.cleaned_chars, plan.removed_images
    ));
    match &report.receipt {
        Some(receipt) if receipt.published => {
            out.push_str(&format!("  发布结果：已发布（{}）\n", receipt.url_after));
            out.push_str(&format!("  证据截图：{}\n", receipt.screenshot.display()));
        }
        Some(receipt) => {
            out.push_str(&format!(
                "  发布结果：未确认已发布，请到创作中心核对（截图 {}）\n",
                receipt.screenshot.display()
            ));
        }
        None => {
            out.push_str(
                "  发布结果：未执行（预演）；确认无误后加 --execute 真正导入并点击「发布」\n",
            );
        }
    }
    for warning in &report.warnings {
        out.push_str(&format!("  ⚠ {warning}\n"));
    }
    out.push_str(&format!("  {}\n", report.risk_notice));
    out.trim_end().to_owned()
}

/// 入口：预演只做本地校验与清洗；`--execute` 先过广告法高危词闸与台账，再打开浏览器导入并发布。
pub fn run_xhs_longform(opts: &XhsLongformOptions) -> Result<XhsLongformReport, XhsLongformError> {
    let prepared = build_plan(opts)?;
    let mut warnings = Vec::new();
    if prepared.plan.removed_images > 0 {
        warnings.push(format!(
            "正文里的 {} 张图片没有导入：本命令只导入清洗后的 Markdown 文本，请 到编辑器里手动补图",
            prepared.plan.removed_images
        ));
    }
    if let Some(warning) = longform_ai_generated_warning(prepared.ai_generated) {
        warnings.push(warning);
    }
    if !prepared.copy_risk_high.is_empty() {
        warnings.push(longform_copy_risk_warning(&prepared.copy_risk_high));
    }
    if !prepared.diversion_hits.is_empty() {
        warnings.push(longform_diversion_warning(&prepared.diversion_hits));
    }
    if !opts.execute {
        return Ok(report_from(opts, &prepared, None, warnings, true));
    }
    if let Some(reason) = longform_ai_generated_refusal(prepared.ai_generated) {
        return Err(XhsLongformError::Preflight(reason));
    }
    if let Some(reason) = longform_copy_risk_refusal(&prepared.copy_risk_high) {
        return Err(XhsLongformError::Preflight(reason));
    }
    if let Some(reason) = longform_diversion_refusal(&prepared.diversion_hits) {
        return Err(XhsLongformError::Preflight(reason));
    }
    let fingerprint = check_longform_ledger(&prepared.plan, &prepared.cleaned, &mut warnings)?;
    eprintln!("▶ 打开小红书「写长文」并导入：{}", prepared.plan.title);
    let receipt = cdp::run(run_browser_flow(opts, &prepared)).map_err(XhsLongformError::Browser)?;
    if receipt.published {
        record_longform_ledger(
            &prepared.plan,
            &fingerprint,
            &receipt.url_after,
            &mut warnings,
        );
    } else {
        warnings.push(format!(
            "平台没有给出发布成功的正向证据：请到创作中心确认是否已发布，截图见 {}",
            receipt.screenshot.display()
        ));
    }
    let passed = receipt.published;
    Ok(report_from(
        opts,
        &prepared,
        Some(receipt),
        warnings,
        passed,
    ))
}

// ── 浏览器流程 ───────────────────────────────────────────────────────────────

struct ImportFile {
    dir: PathBuf,
    path: PathBuf,
}

impl ImportFile {
    fn write(file_name: &str, content: &str) -> Result<Self, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "moonpub-xhs-longform-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("创建长文导入临时目录失败（{}）：{e}", dir.display()))?;
        let path = dir.join(file_name);
        std::fs::write(&path, content)
            .map_err(|e| format!("写长文导入文件失败（{}）：{e}", path.display()))?;
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        Ok(Self { dir, path })
    }

    fn absolute_path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ImportFile {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

async fn eval_str(page: &Page, js: &str) -> String {
    page.evaluate(js)
        .await
        .ok()
        .and_then(|value| value.value().and_then(|v| v.as_str().map(str::to_owned)))
        .unwrap_or_default()
}

fn parse_state(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).unwrap_or(serde_json::Value::Null)
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

async fn body_snippet(page: &Page, limit: usize) -> String {
    let body = eval_str(page, "document.body ? document.body.innerText : ''").await;
    truncate_chars(&collapse_ws(&body), limit)
}

async fn current_url(page: &Page) -> String {
    page.url().await.ok().flatten().unwrap_or_default()
}

fn js_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
}

/// 找页面上文案精确等于 `label` 的可见元素（递归 shadow DOM），返回滚动到视口
/// 中央后的中心坐标；不调 `.click()`，点击由 Rust 侧发 CDP 可信鼠标事件。
fn visible_text_point_js(label: &str) -> String {
    format!(
        r#"(() => {{
          const roots = [];
          const walk = (r) => {{ roots.push(r); let a; try {{ a = r.querySelectorAll('*'); }} catch(e){{ return; }}
            for (let i=0;i<a.length;i++) if (a[i].shadowRoot) walk(a[i].shadowRoot); }};
          walk(document);
          let best = null; let bestArea = 0;
          for (const r of roots) {{
            let all; try {{ all = r.querySelectorAll('span,div,button,li'); }} catch(e){{ continue; }}
            for (const el of all) {{
              if ((el.textContent || '').trim() !== {label}) continue;
              if (el.getClientRects().length === 0) continue;
              const rc = el.getBoundingClientRect();
              if (rc.width <= 0 || rc.height <= 0) continue;
              const area = rc.width * rc.height;
              if (area > bestArea) {{ bestArea = area; best = el; }}
            }}
          }}
          if (!best) return JSON.stringify({{found:false}});
          try {{ best.scrollIntoView({{block:'center', inline:'center', behavior:'instant'}}); }} catch(e) {{}}
          const r = best.getBoundingClientRect();
          if (r.width <= 0 || r.height <= 0) return JSON.stringify({{found:false}});
          return JSON.stringify({{found:true, x: r.left + r.width/2, y: r.top + r.height/2}});
        }})()"#,
        label = js_string(label),
    )
}

async fn click_visible_text(
    page: &Page,
    label: &str,
    timeout_ms: u64,
    jitter: &mut Jitter,
) -> Result<(), String> {
    let js = visible_text_point_js(label);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let state = parse_state(&eval_str(page, &js).await);
        if state["found"].as_bool() == Some(true)
            && let (Some(x), Some(y)) = (state["x"].as_f64(), state["y"].as_f64())
            && xhs::human_click_point(page, Point { x, y }, jitter).await
        {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            let snippet = body_snippet(page, 160).await;
            return Err(format!(
                "等待「{label}」可点击元素超时（{timeout_ms}ms）；页面片段：{snippet}"
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

async fn find_import_input(page: &Page) -> Result<Option<NodeId>, String> {
    let doc = page
        .execute(GetDocumentParams::builder().depth(0).pierce(true).build())
        .await
        .map_err(|e| format!("DOM.getDocument 失败：{e}"))?;
    let root = doc.result.root.node_id;
    let query = page
        .execute(QuerySelectorParams::new(root, IMPORT_INPUT_SELECTOR))
        .await
        .map_err(|e| format!("查询 {IMPORT_INPUT_SELECTOR} 失败：{e}"))?;
    let id = query.result.node_id;
    let is_null = serde_json::to_value(id).ok().and_then(|v| v.as_u64()) == Some(0);
    Ok(if is_null { None } else { Some(id) })
}

async fn attach_import_markdown(page: &Page, path: &Path) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(IMPORT_INPUT_WAIT_MS);
    loop {
        if let Some(node_id) = find_import_input(page).await? {
            let files = vec![path.to_string_lossy().into_owned()];
            let params = SetFileInputFilesParams::builder()
                .files(files)
                .node_id(node_id)
                .build()
                .map_err(|e| format!("构造 SetFileInputFiles 参数失败：{e}"))?;
            page.execute(params)
                .await
                .map_err(|e| format!("注入导入文件失败：{e}"))?;
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            let snippet = body_snippet(page, 160).await;
            return Err(format!(
                "「写长文」入口页没有出现 {IMPORT_INPUT_SELECTOR}（{IMPORT_INPUT_WAIT_MS}ms）；页面片段：{snippet}"
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

const EDITOR_STATE_JS: &str = r#"(() => {
  const title = document.querySelector('textarea.title-input');
  const editor = document.querySelector('div.tiptap.article-editor, div.ProseMirror.article-editor, div.article-editor');
  const text = editor ? (editor.innerText || '') : '';
  return JSON.stringify({
    url: location.href,
    title_found: !!title,
    title: title ? (title.value || '') : '',
    editor_found: !!editor,
    text_len: text.length,
    has_block_marker: /(^|\n)\s*:::(intro|callout|pull-quote|key-points|compact-links)/.test(text),
    text_head: text.slice(0, 120),
  });
})()"#;

async fn wait_editor_ready(page: &Page, expected_chars: usize) -> Result<(), String> {
    let min_len = editor_min_len(expected_chars);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(EDITOR_READY_WAIT_MS);
    loop {
        let state = parse_state(&eval_str(page, EDITOR_STATE_JS).await);
        let len = state["text_len"].as_u64().unwrap_or(0) as usize;
        if state["editor_found"].as_bool() == Some(true) {
            if state["has_block_marker"].as_bool() == Some(true) {
                let head = state["text_head"].as_str().unwrap_or_default();
                return Err(format!(
                    "导入后的正文仍带 ::: 指令残留（编辑器 {len} 字符）；正文开头：{head}"
                ));
            }
            if len >= min_len {
                return Ok(());
            }
        }
        if tokio::time::Instant::now() >= deadline {
            let url = state["url"].as_str().unwrap_or_default();
            let snippet = body_snippet(page, 160).await;
            return Err(format!(
                "等待长文编辑器就绪超时（{EDITOR_READY_WAIT_MS}ms，正文 {len} 字符，期望至少 {min_len}）；当前 {url}；页面片段：{snippet}"
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

async fn open_longform_editor(
    page: &Page,
    path: &Path,
    expected_chars: usize,
    jitter: &mut Jitter,
) -> Result<(), String> {
    xhs::goto_publish(page).await;
    xhs::wait_publish_page_ready(page).await;
    click_visible_text(page, LONG_FORM_TAB_LABEL, TAB_WAIT_MS, jitter).await?;
    attach_import_markdown(page, path).await?;
    wait_editor_ready(page, expected_chars).await
}

const SETTINGS_STATE_JS: &str = r#"(() => {
  const state = { url: location.href };
  const titleInput = [...document.querySelectorAll('input')].find(e =>
    (e.getAttribute('placeholder') || '').includes('填写标题') && e.getClientRects().length > 0);
  state.title_found = !!titleInput;
  state.title_value = titleInput ? (titleInput.value || '') : '';
  const descEditor = [...document.querySelectorAll('div.tiptap.ProseMirror')]
    .find(e => e.getClientRects().length > 0 && !e.classList.contains('article-editor'));
  state.desc_found = !!descEditor;
  state.desc_text = descEditor ? (descEditor.innerText || '') : '';
  return JSON.stringify(state);
})()"#;

const TITLE_INPUT_JS: &str = r#"(() => {
  const el = [...document.querySelectorAll('input')]
    .find(e => (e.getAttribute('placeholder') || '').includes('填写标题') && e.getClientRects().length > 0);
  if (!el) return JSON.stringify({found:false});
  el.scrollIntoView({block:'center', behavior:'instant'});
  const r = el.getBoundingClientRect();
  return JSON.stringify({found:true, value: el.value || '', x: r.left + r.width/2, y: r.top + r.height/2});
})()"#;

const DESC_EDITOR_JS: &str = r#"(() => {
  const el = [...document.querySelectorAll('div.tiptap.ProseMirror')]
    .find(e => e.getClientRects().length > 0 && !e.classList.contains('article-editor'));
  if (!el) return JSON.stringify({found:false});
  el.scrollIntoView({block:'center', behavior:'instant'});
  const r = el.getBoundingClientRect();
  return JSON.stringify({found:true, x: r.left + r.width/2, y: r.top + r.height/2});
})()"#;

fn title_setter_js(title: &str) -> String {
    format!(
        r#"(() => {{
          const el = [...document.querySelectorAll('input')]
            .find(e => (e.getAttribute('placeholder') || '').includes('填写标题') && e.getClientRects().length > 0);
          if (!el) return false;
          const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
          el.focus();
          setter.call(el, {title});
          el.dispatchEvent(new Event('input', {{ bubbles: true }}));
          el.dispatchEvent(new Event('change', {{ bubbles: true }}));
          el.blur();
          return true;
        }})()"#,
        title = js_string(title),
    )
}

async fn press_select_all(page: &Page) -> Result<(), String> {
    let raw = serde_json::json!({
        "type": "rawKeyDown",
        "key": "a",
        "code": "KeyA",
        "commands": ["selectAll"],
        "windowsVirtualKeyCode": 65,
    });
    let params: DispatchKeyEventParams =
        serde_json::from_value(raw).map_err(|e| format!("构造全选键事件失败：{e}"))?;
    page.execute(params)
        .await
        .map_err(|e| format!("发送全选键失败：{e}"))?;
    Ok(())
}

async fn press_escape(page: &Page) -> Result<(), String> {
    for kind in ["rawKeyDown", "keyUp"] {
        let raw = serde_json::json!({
            "type": kind,
            "key": "Escape",
            "code": "Escape",
            "windowsVirtualKeyCode": 27,
            "nativeVirtualKeyCode": 27,
        });
        let params: DispatchKeyEventParams =
            serde_json::from_value(raw).map_err(|e| format!("构造 Esc 键事件失败：{e}"))?;
        page.execute(params)
            .await
            .map_err(|e| format!("发送 Esc 键失败：{e}"))?;
    }
    Ok(())
}

async fn wait_settings_ready(page: &Page) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(SETTINGS_READY_WAIT_MS);
    loop {
        let state = parse_state(&eval_str(page, SETTINGS_STATE_JS).await);
        if state["title_found"].as_bool() == Some(true)
            && state["desc_found"].as_bool() == Some(true)
        {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            let snippet = body_snippet(page, 160).await;
            return Err(format!(
                "等待长文发布设置页超时（{SETTINGS_READY_WAIT_MS}ms，title={} desc={}）；页面片段：{snippet}",
                state["title_found"], state["desc_found"]
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

async fn ensure_title(page: &Page, title: &str) -> Result<(), String> {
    let state = parse_state(&eval_str(page, SETTINGS_STATE_JS).await);
    if state["title_value"].as_str() == Some(title) {
        return Ok(());
    }
    let _ = eval_str(page, &title_setter_js(title)).await;
    cdp::sleep_ms(300).await;
    let after = parse_state(&eval_str(page, SETTINGS_STATE_JS).await);
    if after["title_value"].as_str() == Some(title) {
        return Ok(());
    }
    // 兜底：点标题框 → 全选 → 输入。导入标题一般已预填正确，只有被截断/改写才走到这里。
    let raw = eval_str(page, TITLE_INPUT_JS).await;
    let coords = parse_state(&raw);
    if let (Some(x), Some(y)) = (coords["x"].as_f64(), coords["y"].as_f64()) {
        let _ = page.click(Point { x, y }).await;
        cdp::sleep_ms(300).await;
        press_select_all(page).await?;
        cdp::sleep_ms(200).await;
        page.execute(InsertTextParams::new(title))
            .await
            .map_err(|e| format!("输入标题失败：{e}"))?;
        cdp::sleep_ms(400).await;
    }
    let final_state = parse_state(&eval_str(page, SETTINGS_STATE_JS).await);
    if final_state["title_value"].as_str() == Some(title) {
        return Ok(());
    }
    Err(format!(
        "标题写入后回读不一致：期望「{title}」，实际「{}」",
        final_state["title_value"].as_str().unwrap_or_default()
    ))
}

async fn dismiss_topic_popup(page: &Page) {
    let _ = page.move_mouse(Point { x: 24.0, y: 24.0 }).await;
    let _ = press_escape(page).await;
    cdp::sleep_ms(400).await;
}

async fn fill_description(page: &Page, desc: &str, tags_line: &str) -> Result<(), String> {
    if desc.is_empty() && tags_line.is_empty() {
        return Ok(());
    }
    let raw = eval_str(page, DESC_EDITOR_JS).await;
    let state = parse_state(&raw);
    let x = state["x"]
        .as_f64()
        .ok_or_else(|| format!("找不到长文描述编辑器（{raw}）"))?;
    let y = state["y"]
        .as_f64()
        .ok_or_else(|| format!("描述编辑器没有坐标（{raw}）"))?;
    page.click(Point { x, y })
        .await
        .map_err(|e| format!("点击描述编辑器失败：{e}"))?;
    cdp::sleep_ms(400).await;
    if !desc.is_empty() {
        page.execute(InsertTextParams::new(desc))
            .await
            .map_err(|e| format!("写入描述失败：{e}"))?;
        cdp::sleep_ms(300).await;
    }
    if !tags_line.is_empty() {
        if !desc.is_empty() {
            xhs::press_enter(page).await?;
            cdp::sleep_ms(250).await;
        }
        page.execute(InsertTextParams::new(tags_line))
            .await
            .map_err(|e| format!("写入话题失败：{e}"))?;
        cdp::sleep_ms(600).await;
    }
    dismiss_topic_popup(page).await;
    let after = parse_state(&eval_str(page, SETTINGS_STATE_JS).await);
    let readback = after["desc_text"].as_str().unwrap_or_default();
    if !description_readback_ok(readback, desc, tags_line) {
        return Err(format!(
            "描述/话题写入后回读不一致：期望 desc「{}」tags「{tags_line}」，实际前 200 字「{}」",
            truncate_chars(desc, 60),
            truncate_chars(&collapse_ws(readback), 200)
        ));
    }
    Ok(())
}

async fn close_stuck_modal(page: &Page, jitter: &mut Jitter) {
    let raw = eval_str(
        page,
        "(() => { const m = [...document.querySelectorAll('.d-modal-mask .d-modal, .d-modal')].find(x => x.getClientRects().length > 0 && x.getBoundingClientRect().width > 0); if (!m) return ''; const close = m.querySelector('.d-modal-close, [class*=close]'); const r = close && close.getClientRects().length > 0 ? close.getBoundingClientRect() : null; return JSON.stringify({text: (m.innerText || '').slice(0, 80), cx: r ? r.left + r.width/2 : null, cy: r ? r.top + r.height/2 : null}); })()",
    )
    .await;
    let state = parse_state(&raw);
    let Some(text) = state["text"].as_str() else {
        return;
    };
    eprintln!("  ⚠ 发布设置页仍有弹窗未关闭：{}", collapse_ws(text));
    if let (Some(x), Some(y)) = (state["cx"].as_f64(), state["cy"].as_f64()) {
        let _ = xhs::human_click_point(page, Point { x, y }, jitter).await;
        cdp::sleep_ms(400).await;
    }
    let _ = page.move_mouse(Point { x: 24.0, y: 24.0 }).await;
    let _ = press_escape(page).await;
    cdp::sleep_ms(300).await;
}

async fn prepare_longform_publish(page: &Page, jitter: &mut Jitter) {
    xhs::prepare_before_publish(page, jitter).await;
    close_stuck_modal(page, jitter).await;
}

fn dom_attr<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    node.attributes
        .as_deref()?
        .as_chunks::<2>()
        .0
        .iter()
        .find(|pair| pair[0].eq_ignore_ascii_case(key))
        .map(|pair| pair[1].as_str())
}

fn node_text_squashed(node: &Node) -> String {
    fn walk(node: &Node, out: &mut String) {
        if node.node_type == 3 {
            out.push_str(&node.node_value);
            return;
        }
        for child in node.children.iter().flatten() {
            walk(child, out);
        }
        for shadow in node.shadow_roots.iter().flatten() {
            walk(shadow, out);
        }
    }
    let mut raw = String::new();
    walk(node, &mut raw);
    raw.chars().filter(|c| !c.is_whitespace()).collect()
}

fn collect_publish_button_nodes(node: &Node, out: &mut Vec<NodeId>) {
    if node.node_type == 1 {
        let aria = dom_attr(node, "aria-label");
        let is_button = node.local_name.eq_ignore_ascii_case("button")
            || dom_attr(node, "role").is_some_and(|role| role.eq_ignore_ascii_case("button"))
            || aria == Some(PUBLISH_LABEL);
        if is_button && (node_text_squashed(node) == PUBLISH_LABEL || aria == Some(PUBLISH_LABEL)) {
            out.push(node.node_id);
        }
    }
    for child in node.children.iter().flatten() {
        collect_publish_button_nodes(child, out);
    }
    for shadow in node.shadow_roots.iter().flatten() {
        collect_publish_button_nodes(shadow, out);
    }
    if let Some(content) = node.content_document.as_deref() {
        collect_publish_button_nodes(content, out);
    }
    if let Some(template) = node.template_content.as_deref() {
        collect_publish_button_nodes(template, out);
    }
}

/// 从 `DOM.getContentQuads` 的四边形算中心点与面积；零面积（未渲染）返回 `None`。
fn quad_center(pts: &[f64]) -> Option<Point> {
    if pts.len() < 8 {
        return None;
    }
    let (x1, y1, x2, y2, x3, y3, x4, y4) = (
        pts[0], pts[1], pts[2], pts[3], pts[4], pts[5], pts[6], pts[7],
    );
    let area =
        ((x1 * y2 - x2 * y1) + (x2 * y3 - x3 * y2) + (x3 * y4 - x4 * y3) + (x4 * y1 - x1 * y4))
            .abs()
            / 2.0;
    if area <= 1.0 {
        return None;
    }
    Some(Point {
        x: (x1 + x2 + x3 + x4) / 4.0,
        y: (y1 + y2 + y3 + y4) / 4.0,
    })
}

/// 在（含 closed shadow root 的）整棵 DOM 里找可见的「发布」按钮并返回视口坐标。
///
/// 2026-12-22 真机确认：长文发布设置页的底部操作栏是 `<xhs-publish-btn>` 自定义元素，
/// 可见的「发布」按钮在它的 **closed shadow root** 里：`document.querySelectorAll` 看不见，
/// `elementFromPoint` 只返回宿主，JS 也拿不到 `shadowRoot`；页面上另一个含「发布」的
/// `<button>` 属于已隐藏的编辑步骤（宽高为 0）。所以必须用 CDP `DOM.getDocument(pierce=true)`
/// 穿透 shadow root 找节点，再用 `DOM.getContentQuads` 拿视口坐标，点击仍由 Rust 侧
/// 发 CDP 可信鼠标事件。
async fn find_visible_publish_point(page: &Page) -> Result<Option<Point>, String> {
    let doc = page
        .execute(GetDocumentParams::builder().depth(-1).pierce(true).build())
        .await
        .map_err(|e| format!("DOM.getDocument（穿透 shadow DOM）失败：{e}"))?;
    let mut buttons = Vec::new();
    collect_publish_button_nodes(&doc.result.root, &mut buttons);
    for node_id in buttons {
        let Ok(quads) = page
            .execute(GetContentQuadsParams::builder().node_id(node_id).build())
            .await
        else {
            continue;
        };
        for quad in &quads.result.quads {
            if let Some(point) = quad_center(quad.inner()) {
                return Ok(Some(point));
            }
        }
    }
    Ok(None)
}

async fn click_longform_publish(page: &Page, jitter: &mut Jitter) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(PUBLISH_BUTTON_WAIT_MS);
    let point = loop {
        if let Some(point) = find_visible_publish_point(page).await? {
            break point;
        }
        if tokio::time::Instant::now() >= deadline {
            let snippet = body_snippet(page, 160).await;
            return Err(format!(
                "等待长文发布设置页的「{PUBLISH_LABEL}」按钮超时（{PUBLISH_BUTTON_WAIT_MS}ms，已穿透 shadow DOM 搜索）；页面片段：{snippet}"
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    };
    if xhs::human_click_point(page, point, jitter).await {
        return Ok(());
    }
    if xhs::find_and_human_click(page, xhs::PUBLISH_XPATH, jitter).await {
        return Ok(());
    }
    Err("长文发布按钮点击失败（缓动点击与 XPath 兜底都没点中）".to_owned())
}

fn outcome_label(outcome: xhs::PublishOutcome) -> &'static str {
    match outcome {
        xhs::PublishOutcome::Succeeded => "succeeded",
        xhs::PublishOutcome::LoginExpired => "login_expired",
        xhs::PublishOutcome::Unconfirmed => "unconfirmed",
    }
}

fn evidence_dir(opts: &XhsLongformOptions) -> PathBuf {
    opts.article
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("publish-log")
        .join("xhs-longform")
}

/// 写证据：`<文章目录>/publish-log/xhs-longform/<slug>.png` 与 `<slug>.state.json`。
async fn write_evidence(
    page: &Page,
    opts: &XhsLongformOptions,
    plan: &XhsLongformPlan,
    url_before: &str,
    url_after: &str,
    outcome: xhs::PublishOutcome,
) -> Result<PathBuf, String> {
    let dir = evidence_dir(opts);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("创建证据目录失败（{}）：{e}", dir.display()))?;
    let png = dir.join(format!("{}.png", plan.slug));
    cdp::shot(page, &png).await;
    let state = serde_json::json!({
        "schema_version": SCHEMA_VERSION,
        "article": plan.article,
        "slug": plan.slug,
        "title": plan.title,
        "desc_chars": plan.desc_chars,
        "tags": plan.tags,
        "cleaned_chars": plan.cleaned_chars,
        "removed_images": plan.removed_images,
        "url_before": url_before,
        "url_after": url_after,
        "outcome": outcome_label(outcome),
        "published": outcome == xhs::PublishOutcome::Succeeded,
        "screenshot": png.display().to_string(),
    });
    let raw = serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?;
    let state_path = dir.join(format!("{}.state.json", plan.slug));
    std::fs::write(&state_path, raw)
        .map_err(|e| format!("写长文证据状态失败（{}）：{e}", state_path.display()))?;
    Ok(png)
}

async fn run_browser_flow(
    opts: &XhsLongformOptions,
    prepared: &PreparedPlan,
) -> Result<XhsLongformReceipt, String> {
    let mut guard = xhs::open_browser(opts.headed, opts.temporary_profile).await?;
    xhs::ensure_login(&mut guard, opts.headed).await?;
    let page = guard.page.clone();
    let mut jitter = Jitter::from_time();
    run_publish_flow(&page, opts, &prepared.plan, &prepared.cleaned, &mut jitter).await
}

async fn run_publish_flow(
    page: &Page,
    opts: &XhsLongformOptions,
    plan: &XhsLongformPlan,
    cleaned: &str,
    jitter: &mut Jitter,
) -> Result<XhsLongformReceipt, String> {
    let import = ImportFile::write(&plan.import_file_name, cleaned)?;
    open_longform_editor(page, import.absolute_path(), plan.cleaned_chars, jitter).await?;
    drop(import);
    click_visible_text(page, NEXT_LABEL, NEXT_WAIT_MS, jitter).await?;
    wait_settings_ready(page).await?;
    ensure_title(page, &plan.title).await?;
    fill_description(page, &plan.desc, &plan.tags_line).await?;
    prepare_longform_publish(page, jitter).await;
    let url_before = current_url(page).await;
    if let Err(error) = click_longform_publish(page, jitter).await {
        let failed = evidence_dir(opts).join(format!("{}.failed.png", plan.slug));
        if let Some(parent) = failed.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        cdp::shot(page, &failed).await;
        return Err(format!("{error}；现场截图：{}", failed.display()));
    }
    let (outcome, url_after) = xhs::wait_for_publish_outcome(page, &url_before, jitter).await;
    let screenshot = write_evidence(page, opts, plan, &url_before, &url_after, outcome).await?;
    if outcome == xhs::PublishOutcome::LoginExpired {
        return Err(format!(
            "点击发布后被踢回登录页（登录态失效）；证据截图：{}",
            screenshot.display()
        ));
    }
    Ok(XhsLongformReceipt {
        title: plan.title.clone(),
        url_after,
        screenshot,
        published: outcome == xhs::PublishOutcome::Succeeded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_article(name: &str, content: &str) -> (PathBuf, PathBuf) {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "moonpub-xhs-longform-test-{}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join(name);
        std::fs::write(&path, content).expect("write temp article");
        (dir, path)
    }

    fn opts(article: PathBuf) -> XhsLongformOptions {
        XhsLongformOptions {
            article,
            title: None,
            desc: None,
            tags: None,
            ai_generated: false,
            execute: false,
            headed: false,
            temporary_profile: false,
        }
    }

    #[test]
    fn clean_markdown_turns_directives_into_plain_markdown() {
        let md = ":::intro\n第一段。\n\n第二段。\n:::\n\n## 标题\n\n:::callout\n金句。\n:::\n\n:::key-points\n- 一\n- 二\n:::\n\n:::compact-links\n- 链接\n:::\n\n![图](a.png)\n\n正文\n\n\n结尾\n";
        let (cleaned, images) = clean_article_markdown(md);
        assert_eq!(images, 1);
        assert_eq!(
            cleaned,
            "> 第一段。\n>\n> 第二段。\n\n## 标题\n\n> 金句。\n\n**划重点**\n- 一\n- 二\n\n- 链接\n\n正文\n\n结尾\n"
        );
        assert!(!has_directive_line_outside_code(&cleaned));
    }

    #[test]
    fn clean_markdown_keeps_directives_inside_code_fences() {
        let md = "```rust\nfn main() {}\n// :::intro\n```\n\n![真实图片](x.png)\n";
        let (cleaned, images) = clean_article_markdown(md);
        assert_eq!(images, 1);
        assert!(cleaned.contains("// :::intro"));
        assert!(!has_directive_line_outside_code(&cleaned));
        let empty = clean_article_markdown("\n\n");
        assert_eq!(empty, (String::new(), 0));
    }

    #[test]
    fn sanitize_import_stem_strips_illegal_path_chars() {
        assert_eq!(sanitize_import_stem("AI/写代码:太快?*"), "AI_写代码_太快__");
        assert_eq!(sanitize_import_stem("  标题... "), "标题");
        assert_eq!(sanitize_import_stem("   "), "moonpub-longform");
    }

    #[test]
    fn parse_tags_dedupes_and_drops_hashes() {
        let tags = parse_tags(Some("#AI编程, Rust，#形式化验证 Rust;  #AI编程"), &[]);
        assert_eq!(tags, vec!["AI编程", "Rust", "形式化验证"]);
        let from_front = parse_tags(None, &["AI".into(), "#形式化验证".into(), "AI".into()]);
        assert_eq!(from_front, vec!["AI", "形式化验证"]);
        assert_eq!(tags_line(&from_front), "#AI #形式化验证");
    }

    #[test]
    fn desc_total_chars_matches_page_counter() {
        assert_eq!(desc_total_chars("", ""), 0);
        assert_eq!(desc_total_chars("abc", ""), 3);
        assert_eq!(desc_total_chars("", "#AI"), 3);
        assert_eq!(desc_total_chars("你好", "#AI"), 2 + 2 + 3);
    }

    #[test]
    fn description_readback_tolerates_inserted_spaces() {
        let desc = "通过 98%，生产流量只对 25%";
        let tags = "#AI编程 #Rust";
        let readback = "通过 98% ，生产流量只对 25% \n\n # AI编程 # Rust";
        assert!(description_readback_ok(readback, desc, tags));
        assert!(!description_readback_ok("只有一半内容", desc, tags));
        assert!(!description_readback_ok("", desc, tags));
        assert!(description_readback_ok("只有话题 #AI编程 #Rust", "", tags));
        assert!(!description_readback_ok("只有话题 #AI编程", "", tags));
    }

    #[test]
    fn editor_min_len_stays_bounded() {
        assert_eq!(editor_min_len(0), 1);
        assert_eq!(editor_min_len(10), 10);
        assert_eq!(editor_min_len(90), 30);
        assert_eq!(editor_min_len(900), 300);
        assert_eq!(editor_min_len(3000), 300);
    }

    #[test]
    fn quad_center_returns_midpoint_and_rejects_zero_area() {
        let point = quad_center(&[10.0, 20.0, 110.0, 20.0, 110.0, 60.0, 10.0, 60.0])
            .expect("矩形四边形应该有中心点");
        assert!((point.x - 60.0).abs() < 1e-9);
        assert!((point.y - 40.0).abs() < 1e-9);
        assert!(quad_center(&[0.0, 0.0]).is_none(), "不足 8 个数应返回 None");
        assert!(
            quad_center(&[5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0]).is_none(),
            "零面积（隐藏元素）必须被拒"
        );
        assert!(
            quad_center(&[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]).is_none(),
            "面积 ≤1 视为未渲染"
        );
    }

    #[test]
    fn build_plan_uses_frontmatter_defaults_and_validates_limits() {
        let (dir, path) = temp_article(
            "article.md",
            "---\ntitle: \"标题\"\ndigest: \"摘要\"\ntags: [AI, Rust]\n---\n\n正文\n",
        );
        let prepared = build_plan(&opts(path.clone())).expect("plan should succeed");
        assert_eq!(prepared.plan.title, "标题");
        assert_eq!(prepared.plan.desc, "摘要");
        assert_eq!(prepared.plan.tags, vec!["AI", "Rust"]);
        assert_eq!(prepared.plan.import_file_name, "标题.md");
        assert_eq!(prepared.plan.slug, "article");

        let mut too_long = opts(path.clone());
        too_long.title = Some("一".repeat(21));
        assert!(matches!(
            build_plan(&too_long),
            Err(XhsLongformError::Preflight(message)) if message.contains("超过上限")
        ));

        let mut too_much_desc = opts(path);
        too_much_desc.desc = Some("字".repeat(1001));
        assert!(matches!(
            build_plan(&too_much_desc),
            Err(XhsLongformError::Preflight(message)) if message.contains("超过小红书上限")
        ));

        let missing = opts(dir.join("nope.md"));
        assert!(matches!(
            build_plan(&missing),
            Err(XhsLongformError::Preflight(message)) if message.contains("读取文章失败")
        ));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn build_plan_requires_desc_or_tags() {
        let (dir, path) = temp_article("plain.md", "---\ntitle: \"标题\"\n---\n\n正文\n");
        assert!(matches!(
            build_plan(&opts(path)),
            Err(XhsLongformError::Preflight(message)) if message.contains("描述与话题都为空")
        ));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn neutral_receipt_maps_published_and_unconfirmed() {
        let published = XhsLongformReceipt {
            title: "标题".into(),
            url_after: "https://creator.xiaohongshu.com/publish/success".into(),
            screenshot: PathBuf::from("/tmp/a.png"),
            published: true,
        };
        let neutral = published.neutral();
        assert_eq!(neutral.platform, "xhs");
        assert_eq!(neutral.execution, Execution::Published);
        assert_eq!(
            neutral.url.as_deref(),
            Some("https://creator.xiaohongshu.com/publish/success")
        );
        assert!(neutral.detail.contains("已发布"));

        let unconfirmed = XhsLongformReceipt {
            published: false,
            url_after: String::new(),
            ..published.clone()
        };
        let neutral = unconfirmed.neutral();
        assert_eq!(neutral.execution, Execution::Previewed);
        assert_eq!(neutral.url, None);
        assert!(neutral.detail.contains("未确认"));
    }

    #[test]
    fn report_text_mentions_plan_receipt_and_warnings() {
        let (dir, path) = temp_article(
            "report.md",
            "---\ntitle: \"标题\"\ndigest: \"摘要\"\n---\n\n正文\n\n![图](a.png)\n",
        );
        let report = run_xhs_longform(&opts(path)).expect("preview report");
        let text = report_text(&report);
        assert!(text.contains("预演"));
        assert!(text.contains("标题：标题"));
        assert!(text.contains("移除 1 张图片"));
        assert!(text.contains("未执行"));
        assert!(text.contains(&report.risk_notice));
        assert!(report.passed);
        assert_eq!(report.schema_version, SCHEMA_VERSION);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn scan_longform_copy_risk_covers_title_desc_tags_and_cleaned_body_only_high_levels() {
        let findings = scan_longform_copy_risk(
            "行业第一的写作法",
            "这是最好的季节",
            &["最佳工具".to_owned()],
            "正文开头。\n\n这里写了最佳实践。\n\n```\n行业第一\n```\n",
        );
        assert_eq!(
            findings,
            vec![
                XhsLongformCopyRiskFinding {
                    word: "第一".into(),
                    origin: "title".into(),
                },
                XhsLongformCopyRiskFinding {
                    word: "最佳".into(),
                    origin: "tags".into(),
                },
                XhsLongformCopyRiskFinding {
                    word: "最佳".into(),
                    origin: "body:L3".into(),
                },
            ],
            "标题 / 话题 / 正文各扫一遍，notice 级（最好）与围栏代码块不算"
        );
    }

    #[test]
    fn build_plan_collects_high_risk_and_preview_warns_without_refusing() {
        let (dir, path) = temp_article(
            "risky.md",
            "---\ntitle: \"行业第一的写作法\"\ndigest: \"一份实战清单\"\n---\n\n正文里的最佳实践。\n",
        );
        let prepared = build_plan(&opts(path.clone())).expect("plan should succeed");
        assert!(
            prepared
                .copy_risk_high
                .iter()
                .any(|f| f.word == "第一" && f.origin == "title"),
            "{:?}",
            prepared.copy_risk_high
        );
        assert!(
            prepared
                .copy_risk_high
                .iter()
                .any(|f| f.word == "最佳" && f.origin.starts_with("body:")),
            "{:?}",
            prepared.copy_risk_high
        );

        let report = run_xhs_longform(&opts(path)).expect("preview must still succeed");
        assert!(report.passed);
        assert_eq!(report.copy_risk_high, prepared.copy_risk_high);
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("广告法高危词") && w.contains("--execute")),
            "{:?}",
            report.warnings
        );
        let json = serde_json::to_value(&report).expect("report serializes");
        assert_eq!(
            json["copy_risk_high"].as_array().map(Vec::len),
            Some(prepared.copy_risk_high.len())
        );
        let text = report_text(&report);
        assert!(text.contains("广告法高危词"), "{text}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn execute_refuses_high_risk_before_ledger_or_browser() {
        let (dir, path) = temp_article(
            "risky-exec.md",
            "---\ntitle: \"行业第一的写作法\"\ndigest: \"一份实战清单\"\n---\n\n正文。\n",
        );
        let mut run = opts(path);
        run.execute = true;
        let err = run_xhs_longform(&run).expect_err("high-risk copy must refuse --execute");
        assert!(
            matches!(&err, XhsLongformError::Preflight(message)
                if message.contains("广告法高危词")
                    && message.contains("--execute")
                    && message.contains("第一@title")),
            "{err:?}"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn notice_level_words_do_not_enter_longform_copy_risk() {
        let findings = scan_longform_copy_risk("最好的季节", "最大的一步", &[], "这是最美的风景。");
        assert!(findings.is_empty(), "{findings:?}");
        assert!(longform_copy_risk_refusal(&findings).is_none());
    }

    #[test]
    fn ai_declaration_flag_warns_on_preview_and_refuses_execute_before_ledger_or_browser() {
        let (dir, path) = temp_article(
            "ai-flag.md",
            "---\ntitle: \"一篇普通文章\"\ndigest: \"一份实战清单\"\n---\n\n正文。\n",
        );
        let mut preview = opts(path.clone());
        preview.ai_generated = true;
        let report = run_xhs_longform(&preview).expect("preview must still succeed");
        assert!(report.passed);
        assert!(report.ai_generated);
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("AI 生成内容") && w.contains("--execute")),
            "{:?}",
            report.warnings
        );
        let json = serde_json::to_value(&report).expect("report serializes");
        assert_eq!(json["ai_generated"], true);
        assert!(report_text(&report).contains("AI 生成内容"));

        let mut run = opts(path);
        run.ai_generated = true;
        run.execute = true;
        let err = run_xhs_longform(&run).expect_err("declared AI content must refuse --execute");
        assert!(
            matches!(&err, XhsLongformError::Preflight(message)
                if message.contains("AI 生成内容") && message.contains("--execute")),
            "{err:?}"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn frontmatter_ai_declaration_drives_the_same_gate_for_both_lanes() {
        let (dir, path) = temp_article(
            "ai-front.md",
            "---\ntitle: \"一篇普通文章\"\ndigest: \"一份实战清单\"\nai_generated: true\n---\n\n正文。\n",
        );
        let report = run_xhs_longform(&opts(path.clone())).expect("preview must still succeed");
        assert!(report.passed);
        assert!(report.ai_generated, "frontmatter 声明应进入报告与门禁");

        let mut run = opts(path);
        run.execute = true;
        let err =
            run_xhs_longform(&run).expect_err("frontmatter declaration must refuse --execute");
        assert!(
            matches!(&err, XhsLongformError::Preflight(message)
                if message.contains("AI 生成内容") && message.contains("--execute")),
            "{err:?}"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn ai_refusal_takes_precedence_over_copy_risk_refusal() {
        let (dir, path) = temp_article(
            "ai-risky.md",
            "---\ntitle: \"行业第一的写作法\"\ndigest: \"一份实战清单\"\n---\n\n正文。\n",
        );
        let mut run = opts(path);
        run.ai_generated = true;
        run.execute = true;
        let err = run_xhs_longform(&run).expect_err("both gates hit");
        assert!(
            matches!(&err, XhsLongformError::Preflight(message)
                if message.contains("AI 生成内容") && !message.contains("广告法高危词")),
            "{err:?}"
        );
        assert!(longform_ai_generated_refusal(false).is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn scan_longform_diversion_covers_every_field_and_bare_domains() {
        let findings = scan_longform_diversion(
            "加微信领资料",
            "仓库 github.com/qiaopengjun5162/ferry",
            &["扫码".to_owned()],
            "正文见 https://example.com ，电话联系。\n\nnote.md 与 01.mp4，版本 v1.0。\n",
        );
        let words: Vec<&str> = findings.iter().map(|f| f.word.as_str()).collect();
        assert!(words.contains(&"加微信"), "{findings:?}");
        assert!(
            findings
                .iter()
                .any(|f| f.word == "站外域名（github.com）" && f.origin == "desc"),
            "{findings:?}"
        );
        assert!(
            findings
                .iter()
                .any(|f| f.word == "扫码" && f.origin == "tags")
        );
        assert!(
            findings
                .iter()
                .any(|f| f.word == "https://" && f.origin == "body")
        );
        assert!(
            findings
                .iter()
                .any(|f| f.word == "电话" && f.origin == "body")
        );
        assert!(
            !words
                .iter()
                .any(|w| w.contains(".md") || w.contains(".mp4")),
            "文件名与技术写法不该误报：{findings:?}"
        );
        assert_eq!(
            findings.iter().filter(|f| f.word == "加微信").count(),
            1,
            "同一处 word@origin 只记一次"
        );
    }

    #[test]
    fn diversion_hits_warn_on_preview_and_refuse_execute_before_ledger_or_browser() {
        let (dir, path) = temp_article(
            "diversion.md",
            "---\ntitle: \"一篇普通文章\"\ndigest: \"一份实战清单\"\n---\n\n正文。\n\n仓库：github.com/qiaopengjun5162/ferry\n",
        );
        let report = run_xhs_longform(&opts(path.clone())).expect("preview must still succeed");
        assert!(report.passed);
        assert_eq!(
            report.diversion_hits.len(),
            1,
            "{:?}",
            report.diversion_hits
        );
        assert_eq!(report.diversion_hits[0].word, "站外域名（github.com）");
        assert_eq!(report.diversion_hits[0].origin, "body");
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("站外导流") && w.contains("--execute")),
            "{:?}",
            report.warnings
        );
        let json = serde_json::to_value(&report).expect("report serializes");
        assert_eq!(json["diversion_hits"].as_array().map(Vec::len), Some(1));
        assert!(report_text(&report).contains("站外导流"));

        let mut run = opts(path);
        run.execute = true;
        let err = run_xhs_longform(&run).expect_err("diversion hits must refuse --execute");
        assert!(
            matches!(&err, XhsLongformError::Preflight(message)
                if message.contains("站外导流")
                    && message.contains("--execute")
                    && message.contains("站外域名（github.com）@body")),
            "{err:?}"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn clean_longform_body_has_no_diversion_hits() {
        let findings = scan_longform_diversion(
            "一篇普通文章",
            "一份实战清单",
            &["AI编程".to_owned()],
            "今天记录一个普通想法。\n\n正文。\n",
        );
        assert!(findings.is_empty(), "{findings:?}");
        assert!(longform_diversion_refusal(&findings).is_none());
    }
}
