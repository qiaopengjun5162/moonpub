//! 抖音「文章」（长图文）发布：把一篇 Markdown 文章填进创作中心的文章编辑器
//! （标题 / 摘要 / 正文与正文插图 / 封面 / 头图 / 话题），默认预演。
//!
//! 2026-12-22 真机探针（独立 profile `~/.config/moonpub/douyin-chrome-profile`，headless
//! 1440×900，真实账号）验证过的页面事实：
//!
//! 1. 文章页是 `https://creator.douyin.com/creator-micro/content/post/article`；
//!    标题 `input[placeholder*='请输入文章标题']`（0/30）、摘要
//!    `input[placeholder*='添加内容摘要']`（0/30）、正文是 tiptap 编辑器
//!    `.tiptap.ProseMirror`（`document.querySelector('.tiptap').editor` 为 tiptap 实例，
//!    节点只有 doc/paragraph/text/listItem/bulletList/orderedList/blockquote/heading/image/
//!    imagePending，mark 只有 bold/italic/warning，没有链接与代码块节点）；正文计数器
//!    0/20000。
//! 2. 标题/摘要用 `HTMLInputElement.prototype.value` 原生 setter 写值并派发
//!    `input`/`change` 事件再 blur，回读 `.value` 校验。正文用
//!    `ed.commands.setContent(html)` 整体写入。
//! 3. 正文图片：先在 HTML 里留 `<p>【MOONPUB_IMG_n】</p>` 占位；填表时删掉占位文字
//!    （光标留在原地），再 CDP 可信点击工具栏里 innerHTML 含 `M3.517 1.167` 的图片图标；
//!    这会弹出「上传图片」弹窗（拖拽区文案「点击上传 或直接将图片文件拖入此区域」），
//!    必须再 CDP 点一次拖拽区，页面的 `input.click()` 才触发 hook（给 input 打
//!    `data-moonpub-file` 标记并挂到 body），随后用 `DOM.setFileInputFiles` 塞本地
//!    卡片图；图片编辑弹窗点「确定」，轮询 `ed.getHTML()` 的 `<img` 数量到位且页面无
//!    「上传图片中」。直接点图标就等 file input 会超时（真机踩过）。
//! 4. 封面：点可见文案「点击上传封面图」→ 文件框 → 封面编辑弹窗点「完成」→ 弹窗关闭且
//!    正文出现「编辑封面」。头图（可选）：点「点击上传图片」→ 文件框 → 图片编辑弹窗点
//!    「确定」→「上传图片中」消失且「点击上传图片」占位消失。
//! 5. 话题：点「点击添加话题」（已有话题时点「修改话题」）打开 `.topicsModal-*` 弹窗，
//!    输入框清空 + focus 后 `Input.insertText(tag)`，候选 `.topicName-*` 必须精确等于
//!    `#tag`（热度是兄弟节点），CDP 点选候选再点 `.confirmButton-*`（禁用时不可点），
//!    最后核对 `.topicSelector` 的已选列表含 `#tag`。最多 5 个。
//! 6. 发布按钮是底部固定栏 class 含 `primary` 且文本精确为「发布」的可见 `<button>`
//!    （页面正文里的「立即发布 / 发布暂存离开」是发布设置文案，不能按文本包含匹配）。
//!    点发布后等待可能出现的二次确认与短信/设备验证（绝不自动喂码），再到内容管理页
//!    用 `douyin_publish::classify_verification` 做现场判定。
//! 7. 配乐：文章页「选择配乐」区块点「选择音乐」打开 `.semi-sidesheet` 抽屉，
//!    搜索框 placeholder 含「搜索」；歌曲卡片里的 `button[class*='apply-btn']`
//!    （文案「使用」）默认 `display:none`，只有 `.card-container-*:hover` 时才出现，
//!    所以必须 CDP 鼠标悬停卡片再点「使用」。选中后抽屉关闭，页面出现「修改音乐」。
//!    默认 `--music auto`：按文章主题生成查询、合并候选，排除动感/节奏/DJ 等不适合
//!    阅读的歌，按「阅读友好关键词 + 高使用人数 + 合适时长」打分选曲；
//!    `--music none` 跳过配乐，配乐失败默认严格报错而不是静默无音乐。
//!
//! 默认预演（不打开浏览器、不联网）；`--execute` 打开浏览器填表并停在发布前；
//! 再加 `--confirm-publish` 才点「发布」。回执按抖音通道红线只记到 `PackageReady`，
//! 永不输出 `Published`——是否真的上线由本人核对后用 `mark-published` 落账。

use std::path::{Path, PathBuf};
use std::time::Duration;

use chromiumoxide::Page;
use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, NodeId, QuerySelectorParams, SetFileInputFilesParams,
};
use chromiumoxide::cdp::browser_protocol::input::InsertTextParams;
use chromiumoxide::layout::Point;
use serde::Serialize;

use crate::cdp;
use crate::douyin_publish::CONTENT_MANAGE_URL;
use crate::receipt::{Execution, PublishReceipt};

pub(crate) const SCHEMA_VERSION: &str = "douyin-article/v1";
pub(crate) const DOUYIN_ARTICLE_USAGE: &str = "douyin-article <article.md> [--title <text>] [--summary <text>] [--tags <a,b>] [--cover <img>] [--head-image <img>] [--music <keywords|auto|none>] [--execute] [--confirm-publish] [--headed]";

const ARTICLE_URL: &str = "https://creator.douyin.com/creator-micro/content/post/article";
const TITLE_MAX_UNITS: usize = 30;
const SUMMARY_MAX_UNITS: usize = 30;
const BODY_MAX_CHARS: usize = 20_000;
const TAGS_MAX: usize = 5;
const POLL_MS: u64 = 400;
const FILE_INPUT_WAIT_MS: u64 = 20_000;
const RISK_NOTICE: &str = "RISK：抖音平台规则与治理公告不鼓励用自动化脚本代替人工发布；本命令只用于发布你自己的真实内容，请低频使用、不要批量或互动。";

/// `douyin-article` 的输入选项（CLI 解析后原样交进来，默认全部离线）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DouyinArticleOptions {
    pub article: PathBuf,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub tags: Option<String>,
    pub cover: Option<PathBuf>,
    pub head_image: Option<PathBuf>,
    pub music: Option<String>,
    pub execute: bool,
    pub confirm_publish: bool,
    pub headed: bool,
}

/// 离线预检产出的填表计划（预演与执行共用）。
#[derive(Debug, Clone, Serialize)]
pub struct DouyinArticlePlan {
    pub article: String,
    pub slug: String,
    pub title: String,
    pub title_units: usize,
    pub summary: String,
    pub summary_units: usize,
    pub tags: Vec<String>,
    pub body_chars: usize,
    pub body_images: usize,
    pub cover: Option<String>,
    pub head_image: Option<String>,
    /// `auto`、`none` 或用户给的搜索关键词。
    pub music: String,
    /// 发布前重扫标题 / 摘要 / 正文 / 话题得到的 `high-risk` 命中；
    /// 非空时 `--execute` 在开浏览器之前硬拒（见 `execute_copy_risk_gate`）。
    pub copy_risk_high: Vec<DouyinArticleCopyRiskFinding>,
    /// 同组字段的站外导流与联系方式命中（与 `xhs-longform` 共用 `src/diversion.rs`）；
    /// 非空时 `--execute` 在文案高危词闸之后、开浏览器之前硬拒。
    #[serde(default)]
    pub diversion_hits: Vec<DouyinArticleDiversionFinding>,
}

/// 广告法高危词命中（`high-risk` 级别）：从标题、摘要、正文与话题重扫合并、
/// 按 `word@origin` 去重后的结果。`notice` 级不进这里（只警告不拒）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DouyinArticleCopyRiskFinding {
    pub word: String,
    pub origin: String,
}

/// 站外导流 / 联系方式命中，与 `xhs-longform` / `xhs-skill-upload` 共用词表。
pub type DouyinArticleDiversionFinding = crate::diversion::DiversionFinding;

/// 实际选中的配乐（浏览器阶段写入回执与 state.json）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MusicPick {
    pub name: String,
    pub author: String,
    pub duration: String,
    pub usage: String,
    pub query: String,
}

/// 浏览器阶段回执：`state` 是现场判定（`filled` / `published` / `reviewing` /
/// `unverified` / `rejected`），后四个来自内容管理页的只读现场观察，不是平台公开证据。
#[derive(Debug, Clone, Serialize)]
pub struct DouyinArticleReceipt {
    pub title: String,
    pub url_before: String,
    pub url_after: String,
    pub screenshot: PathBuf,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub music: Option<MusicPick>,
}

impl DouyinArticleReceipt {
    /// 映射成统一发布台账用的中立回执：抖音通道最高只记 `PackageReady`，永不输出
    /// `Published`（页面点击/内容管理页标题只是现场观察，不能当平台发布证据）。
    pub(crate) fn neutral(&self) -> PublishReceipt {
        let execution = if self.state.is_empty() {
            Execution::Previewed
        } else {
            Execution::PackageReady
        };
        let music_note = self
            .music
            .as_ref()
            .map(|pick| format!(" / 配乐《{}》", pick.name))
            .unwrap_or_default();
        let detail = if self.state == "filled" {
            format!(
                "抖音文章《{}》：已填好标题/摘要/正文/封面/话题{}，停在发布前（截图 {}）",
                self.title,
                music_note,
                self.screenshot.display()
            )
        } else {
            format!(
                "抖音文章《{}》：已点发布，内容管理页现场判定 {}（非平台公开证据，请本人到创作中心/客户端核对；截图 {}）",
                self.title,
                self.state,
                self.screenshot.display()
            )
        };
        PublishReceipt {
            platform: "douyin",
            execution,
            url: None,
            skipped: None,
            detail,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DouyinArticleReport {
    pub schema_version: &'static str,
    /// `plan`（预演）或 `execute`（真实浏览器流程）。
    pub mode: &'static str,
    pub plan: DouyinArticlePlan,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<DouyinArticleReceipt>,
    pub warnings: Vec<String>,
    /// 文章是否声明含 AI 生成内容（frontmatter `ai_generated: true`，AI 写作命令会自 动写入）。
    /// 为真时预演照常返回并警告；`--execute` 在打开浏览器之前硬拒：
    /// 抖音平台规则与治理公告不鼓励自动化替代人工发布 AI 生成内容。
    #[serde(default)]
    pub ai_generated: bool,
    pub risk_notice: String,
    pub passed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DouyinArticleError {
    /// 浏览器打开之前的本地拒绝（读写文章、标题/摘要/话题限制、图片缺失、缺少封面）。
    Preflight(String),
    /// 浏览器会话内部失败（导航、填表、上传、点击、超时）。
    Browser(String),
}

impl std::fmt::Display for DouyinArticleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Preflight(message) | Self::Browser(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for DouyinArticleError {}

// ── 纯文本处理：Markdown → tiptap HTML ──────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum MdBlock {
    Heading(u8, String),
    Paragraph(String),
    List { ordered: bool, items: Vec<String> },
    Quote(Vec<String>),
    Code(Vec<String>),
    Image(String),
}

#[derive(Default)]
struct BlockBuilder {
    blocks: Vec<MdBlock>,
    paragraph: Vec<String>,
    quote: Vec<String>,
    quote_mode: bool,
    list: Option<(bool, Vec<String>)>,
    in_code: bool,
    code: Vec<String>,
}

fn is_fence(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("```") || trimmed.starts_with("~~~")
}

fn is_image_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("![") && trimmed.contains("](") && trimmed.ends_with(')')
}

/// 解析 `:::` 围栏行：`Some(None)` 是闭围栏，`Some(Some(name))` 是开围栏。
fn parse_directive(line: &str) -> Option<Option<String>> {
    let rest = line.trim().strip_prefix(":::")?.trim();
    if rest.is_empty() {
        return Some(None);
    }
    Some(Some(
        rest.split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned(),
    ))
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line[hashes..].strip_prefix(' ')?;
    let text = rest.trim();
    if text.is_empty() {
        return None;
    }
    Some((hashes.clamp(2, 4) as u8, text))
}

fn parse_list_item(line: &str) -> Option<(bool, &str)> {
    for prefix in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            let item = rest.trim();
            if !item.is_empty() {
                return Some((false, item));
            }
        }
    }
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let rest = &line[digits..];
    let item = rest
        .strip_prefix(". ")
        .or_else(|| rest.strip_prefix(") "))?
        .trim();
    (!item.is_empty()).then_some((true, item))
}

/// `![alt](path)` → `path`（取最后一个 `](` 到末尾 `)` 之间）。
fn image_path_of(line: &str) -> String {
    let inner = line.trim();
    let start = inner.rfind("](").map(|i| i + 2).unwrap_or(0);
    let end = inner.len().saturating_sub(1);
    if start > end {
        return String::new();
    }
    inner[start..end].trim().to_owned()
}

impl BlockBuilder {
    fn flush_paragraph(&mut self) {
        if self.paragraph.is_empty() {
            return;
        }
        let text = self.paragraph.join(" ").trim().to_owned();
        self.paragraph.clear();
        if !text.is_empty() {
            self.blocks.push(MdBlock::Paragraph(text));
        }
    }

    fn flush_list(&mut self) {
        if let Some((ordered, items)) = self.list.take()
            && !items.is_empty()
        {
            self.blocks.push(MdBlock::List { ordered, items });
        }
    }

    fn flush_quote(&mut self) {
        if !self.quote.is_empty() {
            let mut paras: Vec<String> = Vec::new();
            let mut current: Vec<&str> = Vec::new();
            for line in &self.quote {
                if line.trim().is_empty() {
                    if !current.is_empty() {
                        paras.push(current.join(" ").trim().to_owned());
                        current.clear();
                    }
                } else {
                    current.push(line.trim());
                }
            }
            if !current.is_empty() {
                paras.push(current.join(" ").trim().to_owned());
            }
            self.quote.clear();
            if !paras.is_empty() {
                self.blocks.push(MdBlock::Quote(paras));
            }
        }
        self.quote_mode = false;
    }

    fn flush(&mut self) {
        self.flush_paragraph();
        self.flush_list();
        self.flush_quote();
    }

    fn push_paragraph_line(&mut self, line: &str) {
        self.flush_list();
        self.flush_quote();
        self.paragraph.push(line.trim().to_owned());
    }
}

fn handle_directive(builder: &mut BlockBuilder, open: Option<String>) {
    match open {
        None => builder.flush(),
        Some(name) => match name.as_str() {
            "intro" | "callout" | "pull-quote" => {
                builder.flush_paragraph();
                builder.flush_list();
                builder.quote_mode = true;
                builder.quote.clear();
            }
            "key-points" => {
                builder.flush();
                builder
                    .blocks
                    .push(MdBlock::Paragraph("**划重点**".to_owned()));
            }
            _ => builder.flush(),
        },
    }
}

fn parse_content_line(builder: &mut BlockBuilder, line: &str) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        if builder.quote_mode {
            builder.quote.push(String::new());
        } else {
            builder.flush_paragraph();
            builder.flush_list();
        }
        return;
    }
    if builder.quote_mode {
        builder.quote.push(trimmed.to_owned());
        return;
    }
    if trimmed == "---" || trimmed == "***" {
        builder.flush();
        return;
    }
    if let Some((level, text)) = parse_heading(trimmed) {
        builder.flush();
        builder
            .blocks
            .push(MdBlock::Heading(level, text.to_owned()));
        return;
    }
    if is_image_line(trimmed) {
        builder.flush();
        builder.blocks.push(MdBlock::Image(image_path_of(trimmed)));
        return;
    }
    if let Some((ordered, item)) = parse_list_item(trimmed) {
        builder.flush_paragraph();
        builder.flush_quote();
        match &mut builder.list {
            Some((kind, items)) if *kind == ordered => items.push(item.to_owned()),
            _ => {
                builder.flush_list();
                builder.list = Some((ordered, vec![item.to_owned()]));
            }
        }
        return;
    }
    builder.push_paragraph_line(trimmed);
}

fn parse_blocks(stripped: &str) -> Vec<MdBlock> {
    let mut builder = BlockBuilder::default();
    for raw in stripped.lines() {
        let line = raw.trim_end();
        if builder.in_code {
            if is_fence(line) {
                builder.in_code = false;
                builder
                    .blocks
                    .push(MdBlock::Code(std::mem::take(&mut builder.code)));
            } else {
                builder.code.push(line.to_owned());
            }
            continue;
        }
        if is_fence(line) {
            builder.flush();
            builder.in_code = true;
            builder.code.clear();
            continue;
        }
        if let Some(open) = parse_directive(line) {
            handle_directive(&mut builder, open);
            continue;
        }
        parse_content_line(&mut builder, line);
    }
    if builder.in_code {
        builder
            .blocks
            .push(MdBlock::Code(std::mem::take(&mut builder.code)));
    }
    builder.flush();
    builder.blocks
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

/// 行内渲染：`**` → `<strong>`、反引号丢弃（编辑器没有代码 mark）、`<https://…>`
/// 只保留 URL 文本、其余 HTML 字符转义。
fn render_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut chars = text.chars().peekable();
    let mut bold = false;
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                out.push_str(if bold { "</strong>" } else { "<strong>" });
                bold = !bold;
            }
            '`' => {}
            '<' => {
                let mut inner = String::new();
                let mut closed = false;
                for nc in chars.by_ref() {
                    if nc == '>' {
                        closed = true;
                        break;
                    }
                    inner.push(nc);
                }
                if closed && (inner.starts_with("http://") || inner.starts_with("https://")) {
                    out.push_str(&escape_html(&inner));
                } else {
                    out.push_str("&lt;");
                    out.push_str(&escape_html(&inner));
                    if closed {
                        out.push_str("&gt;");
                    }
                }
            }
            '&' => out.push_str("&amp;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    if bold {
        out.push_str("</strong>");
    }
    out
}

/// 只用于正文长度估算（去掉 markdown 标记后按字符计）。
fn inline_plain(text: &str) -> String {
    text.replace("**", "")
        .replace('`', "")
        .replace(['<', '>'], "")
}

fn image_token(index: usize) -> String {
    format!("【MOONPUB_IMG_{index}】")
}

struct RenderedBody {
    html: String,
    images: Vec<PathBuf>,
    chars: usize,
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// 把文章里的图片引用解析成本地文件：原路径（绝对 / 相对文章目录）→ 文章目录下
/// `<stem>.cards/<文件名>` → `../ready/<原路径>` 或 `../ready/<stem>.cards/<文件名>`。
fn resolve_body_image(raw: &str, article_dir: &Path, stem: &str) -> Result<PathBuf, String> {
    let raw_path = Path::new(raw);
    let base = raw_path.file_name().unwrap_or_default();
    let cards = format!("{stem}.cards");
    let mut candidates: Vec<PathBuf> = Vec::new();
    if raw_path.is_absolute() {
        candidates.push(raw_path.to_path_buf());
    } else {
        candidates.push(article_dir.join(raw_path));
        candidates.push(article_dir.join(&cards).join(base));
        if let Some(parent) = article_dir.parent() {
            let ready = parent.join("ready");
            candidates.push(ready.join(raw_path));
            candidates.push(ready.join(&cards).join(base));
        }
    }
    if let Some(found) = candidates.iter().find(|p| p.is_file()) {
        return Ok(canonical(found));
    }
    let tried = candidates
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join("、");
    Err(format!("文章图片「{raw}」找不到本地文件；已查找：{tried}"))
}

fn render_body(stripped: &str, article_dir: &Path, stem: &str) -> Result<RenderedBody, String> {
    let blocks = parse_blocks(stripped);
    let mut html = String::new();
    let mut images: Vec<PathBuf> = Vec::new();
    let mut chars = 0usize;
    for block in &blocks {
        render_block(block, article_dir, stem, &mut html, &mut images, &mut chars)?;
    }
    Ok(RenderedBody {
        html,
        images,
        chars,
    })
}

fn render_block(
    block: &MdBlock,
    article_dir: &Path,
    stem: &str,
    html: &mut String,
    images: &mut Vec<PathBuf>,
    chars: &mut usize,
) -> Result<(), String> {
    match block {
        MdBlock::Heading(level, text) => {
            *chars += inline_plain(text).chars().count();
            html.push_str(&format!("<h{level}>{}</h{level}>", render_inline(text)));
        }
        MdBlock::Paragraph(text) => {
            *chars += inline_plain(text).chars().count();
            html.push_str(&format!("<p>{}</p>", render_inline(text)));
        }
        MdBlock::List { ordered, items } => {
            let tag = if *ordered { "ol" } else { "ul" };
            html.push_str(&format!("<{tag}>"));
            for item in items {
                *chars += inline_plain(item).chars().count();
                html.push_str(&format!("<li>{}</li>", render_inline(item)));
            }
            html.push_str(&format!("</{tag}>"));
        }
        MdBlock::Quote(paras) => {
            html.push_str("<blockquote>");
            for para in paras {
                *chars += inline_plain(para).chars().count();
                html.push_str(&format!("<p>{}</p>", render_inline(para)));
            }
            html.push_str("</blockquote>");
        }
        MdBlock::Code(lines) => {
            for line in lines {
                *chars += line.chars().count();
                html.push_str(&format!("<p>{}</p>", escape_html(line)));
            }
        }
        MdBlock::Image(raw) => {
            let path = resolve_body_image(raw, article_dir, stem)?;
            let index = images.len() + 1;
            images.push(path);
            html.push_str(&format!("<p>{}</p>", image_token(index)));
        }
    }
    Ok(())
}

// ── 标题 / 摘要 / 话题 / 封面 / 头图 ─────────────────────────────────────────

fn text_units(text: &str) -> usize {
    text.encode_utf16().count()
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

fn resolve_title(
    opts: &DouyinArticleOptions,
    front: &crate::article::Frontmatter,
    slug: &str,
) -> Result<String, DouyinArticleError> {
    let raw = opts
        .title
        .clone()
        .or_else(|| front.title.clone())
        .unwrap_or_else(|| slug.to_owned());
    let title = raw.trim().to_owned();
    if title.is_empty() {
        return Err(DouyinArticleError::Preflight(
            "标题为空：frontmatter 需要 title，或用 --title 提供".to_owned(),
        ));
    }
    let units = text_units(&title);
    if units > TITLE_MAX_UNITS {
        return Err(DouyinArticleError::Preflight(format!(
            "标题「{title}」按抖音计长 {units} 单位，超过上限 {TITLE_MAX_UNITS}；用 --title 缩短"
        )));
    }
    Ok(title)
}

fn resolve_summary(
    opts: &DouyinArticleOptions,
    front: &crate::article::Frontmatter,
) -> Result<String, DouyinArticleError> {
    let summary = opts
        .summary
        .clone()
        .or_else(|| front.digest.clone())
        .unwrap_or_default()
        .trim()
        .to_owned();
    let units = text_units(&summary);
    if units > SUMMARY_MAX_UNITS {
        return Err(DouyinArticleError::Preflight(format!(
            "摘要「{}」按抖音计长 {units} 单位，超过上限 {SUMMARY_MAX_UNITS}；用 --summary 提供 {SUMMARY_MAX_UNITS} 字以内的摘要（或 --summary \"\" 留空）",
            truncate_chars(&summary, 40)
        )));
    }
    Ok(summary)
}

fn resolve_tags(
    opts: &DouyinArticleOptions,
    front: &crate::article::Frontmatter,
) -> Result<Vec<String>, DouyinArticleError> {
    let tags = parse_tags(opts.tags.as_deref(), &front.tags);
    if tags.len() > TAGS_MAX {
        return Err(DouyinArticleError::Preflight(format!(
            "话题有 {} 个，超过抖音上限 {TAGS_MAX} 个；用 --tags 精简",
            tags.len()
        )));
    }
    Ok(tags)
}

fn resolve_cover(
    opts: &DouyinArticleOptions,
    article_dir: &Path,
    stem: &str,
) -> Result<Option<PathBuf>, DouyinArticleError> {
    if let Some(path) = &opts.cover {
        if !path.is_file() {
            return Err(DouyinArticleError::Preflight(format!(
                "封面文件不存在：{}",
                path.display()
            )));
        }
        return Ok(Some(canonical(path)));
    }
    let mut dirs = vec![article_dir.to_path_buf()];
    if let Some(parent) = article_dir.parent() {
        dirs.push(parent.join("ready"));
    }
    for dir in dirs {
        for ext in ["png", "jpg", "jpeg"] {
            let candidate = dir.join(format!("{stem}.cover.{ext}"));
            if candidate.is_file() {
                return Ok(Some(canonical(&candidate)));
            }
        }
    }
    Ok(None)
}

fn resolve_head(opts: &DouyinArticleOptions) -> Result<Option<PathBuf>, DouyinArticleError> {
    match &opts.head_image {
        Some(path) if path.is_file() => Ok(Some(canonical(path))),
        Some(path) => Err(DouyinArticleError::Preflight(format!(
            "头图文件不存在：{}",
            path.display()
        ))),
        None => Ok(None),
    }
}

// ── 配乐：自动选曲策略（内容相符 + 热门 + 适合阅读）────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
enum MusicChoice {
    None,
    Auto,
    Query(String),
}

#[derive(Debug, Clone)]
struct MusicCandidate {
    name: String,
    author: String,
    duration: String,
    usage: String,
    query: String,
    order: usize,
    usage_count: u64,
    duration_secs: Option<u32>,
}

/// 节奏太强、不适合边看文章边听的曲风关键词（命中即排除）。
const MUSIC_EXCLUDE_KEYWORDS: &[&str] = &[
    "动感",
    "节奏",
    "卡点",
    "dj",
    "说唱",
    "摇滚",
    "鬼畜",
    "搞笑",
    "电音",
    "蹦迪",
    "舞曲",
    "战歌",
    "高燃",
    "激昂",
    "串烧",
    "remix",
    "disco",
    "跑步",
    "运动",
    "健身",
    "广场舞",
    "超燃",
    "燃向",
];

/// 适合阅读伴随的曲名关键词与权重。
const MUSIC_CALM_KEYWORDS: &[(&str, f64)] = &[
    ("钢琴曲", 3.0),
    ("纯音乐", 2.5),
    ("轻音乐", 2.5),
    ("安静", 2.0),
    ("思考", 2.0),
    ("专注", 2.0),
    ("阅读", 2.0),
    ("舒缓", 2.0),
    ("治愈", 2.0),
    ("静谧", 2.0),
    ("静心", 2.0),
    ("温柔", 1.5),
    ("温暖", 1.5),
    ("放松", 1.5),
    ("学习", 1.5),
    ("背景", 1.5),
    ("氛围", 1.0),
    ("工作", 1.0),
    ("时光", 0.5),
];

const MUSIC_PENALTY_KEYWORDS: &[&str] = &["剪辑版", "片段", "铃声", "加速版", "dj版"];

const DEFAULT_MUSIC_QUERIES: &[&str] = &["专注 思考 钢琴曲", "思考 钢琴曲", "专注 纯音乐"];
const DEFAULT_MUSIC_BONUS: &[&str] = &["思考", "安静", "专注", "阅读"];

struct MusicTheme {
    detect: &'static [&'static str],
    queries: &'static [&'static str],
    bonus: &'static [&'static str],
}

const MUSIC_THEMES: &[MusicTheme] = &[
    MusicTheme {
        detect: &[
            "ai",
            "人工智能",
            "大模型",
            "代码",
            "编程",
            "rust",
            "算法",
            "数学",
            "证明",
            "程序",
            "技术",
            "工程",
            "软件",
            "数据",
            "模型",
            "计算",
        ],
        queries: &["专注 思考 钢琴曲", "科技感 纯音乐", "专注 纯音乐"],
        bonus: &["思考", "科技", "未来", "智能", "专注"],
    },
    MusicTheme {
        detect: &[
            "读书", "阅读", "历史", "哲学", "文学", "知识", "学习", "笔记", "书单", "文化",
        ],
        queries: &["安静思考读书", "思考 钢琴曲", "专注 纯音乐"],
        bonus: &["阅读", "书", "时光", "思考", "安静"],
    },
    MusicTheme {
        detect: &[
            "生活", "随笔", "情感", "治愈", "成长", "日常", "温暖", "旅行", "风景", "心情", "关系",
            "情绪",
        ],
        queries: &["治愈 钢琴曲", "温暖 纯音乐", "专注 思考 钢琴曲"],
        bonus: &["治愈", "温暖", "温柔", "时光", "安静", "放松"],
    },
];

fn normalize_music(raw: Option<&str>) -> Result<MusicChoice, DouyinArticleError> {
    let Some(raw) = raw else {
        return Ok(MusicChoice::Auto);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DouyinArticleError::Preflight(
            "--music 需要关键词、auto 或 none（--music none 关闭配乐）".to_owned(),
        ));
    }
    match trimmed.to_lowercase().as_str() {
        "auto" | "自动" => Ok(MusicChoice::Auto),
        "none" | "off" | "no" | "关闭" | "不添加" => Ok(MusicChoice::None),
        _ => Ok(MusicChoice::Query(trimmed.to_owned())),
    }
}

fn music_label(choice: &MusicChoice) -> String {
    match choice {
        MusicChoice::None => "none".to_owned(),
        MusicChoice::Auto => "auto".to_owned(),
        MusicChoice::Query(query) => query.clone(),
    }
}

fn auto_music_queries(text: &str) -> (Vec<String>, Vec<String>) {
    let lower = text.to_lowercase();
    let mut best: Option<(&MusicTheme, usize)> = None;
    for theme in MUSIC_THEMES {
        let hits = theme
            .detect
            .iter()
            .filter(|kw| lower.contains(**kw))
            .count();
        if hits > 0 && best.is_none_or(|(_, best_hits)| hits > best_hits) {
            best = Some((theme, hits));
        }
    }
    let (queries, bonus) = best.map_or(
        (DEFAULT_MUSIC_QUERIES, DEFAULT_MUSIC_BONUS),
        |(theme, _)| (theme.queries, theme.bonus),
    );
    (
        queries.iter().map(|q| (*q).to_owned()).collect(),
        bonus.iter().map(|b| (*b).to_owned()).collect(),
    )
}

fn parse_usage_count(text: &str) -> u64 {
    let Some(start) = text.find(|c: char| c.is_ascii_digit()) else {
        return 0;
    };
    let tail = &text[start..];
    let mut number = String::new();
    let mut seen_dot = false;
    for ch in tail.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
        } else if ch == '.' && !seen_dot && !number.is_empty() {
            seen_dot = true;
            number.push(ch);
        } else {
            break;
        }
    }
    let Ok(value) = number.parse::<f64>() else {
        return 0;
    };
    let after: String = tail[number.len()..].chars().take(3).collect();
    let multiplier = if after.contains('亿') {
        100_000_000.0
    } else if after.contains('万') {
        10_000.0
    } else {
        1.0
    };
    (value * multiplier).round() as u64
}

fn parse_duration_secs(text: &str) -> Option<u32> {
    let parts: Vec<u32> = text
        .trim()
        .split(':')
        .map(|part| part.trim().parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()?;
    match parts.as_slice() {
        [minutes, seconds] => Some(minutes * 60 + seconds),
        [hours, minutes, seconds] => Some(hours * 3600 + minutes * 60 + seconds),
        _ => None,
    }
}

fn music_excluded(name: &str) -> bool {
    let lower = name.to_lowercase();
    MUSIC_EXCLUDE_KEYWORDS
        .iter()
        .any(|keyword| lower.contains(keyword))
}

fn score_music_candidate(candidate: &MusicCandidate, bonus_terms: &[String]) -> f64 {
    let lower = candidate.name.to_lowercase();
    let mut score = if candidate.usage_count > 0 {
        ((candidate.usage_count as f64) + 1.0).log10() * 2.5
    } else {
        0.0
    };
    for (keyword, weight) in MUSIC_CALM_KEYWORDS {
        if lower.contains(keyword) {
            score += weight;
        }
    }
    let bonus_hits = bonus_terms
        .iter()
        .filter(|term| lower.contains(&term.to_lowercase()))
        .count();
    score += bonus_hits.min(2) as f64 * 1.5;
    if let Some(secs) = candidate.duration_secs {
        if (60..=240).contains(&secs) {
            score += 1.0;
        } else if secs < 30 {
            score -= 2.0;
        } else if secs > 360 {
            score -= 1.0;
        }
    }
    for keyword in MUSIC_PENALTY_KEYWORDS {
        if lower.contains(keyword) {
            score -= 2.0;
        }
    }
    score
}

fn pick_best_music(
    candidates: &[MusicCandidate],
    bonus_terms: &[String],
) -> Option<MusicCandidate> {
    let valid: Vec<&MusicCandidate> = candidates
        .iter()
        .filter(|candidate| !music_excluded(&candidate.name))
        .collect();
    if valid.is_empty() {
        return None;
    }
    let max_usage = valid
        .iter()
        .map(|candidate| candidate.usage_count)
        .max()
        .unwrap_or(0);
    let floor = if max_usage >= 100_000 {
        50_000
    } else if max_usage >= 10_000 {
        5_000
    } else {
        0
    };
    let mut pool: Vec<&MusicCandidate> = valid
        .iter()
        .copied()
        .filter(|candidate| candidate.usage_count >= floor)
        .collect();
    if pool.is_empty() {
        pool = valid;
    }
    pool.into_iter()
        .max_by(|a, b| {
            score_music_candidate(a, bonus_terms)
                .partial_cmp(&score_music_candidate(b, bonus_terms))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.order.cmp(&a.order))
        })
        .cloned()
}

impl From<&MusicCandidate> for MusicPick {
    fn from(candidate: &MusicCandidate) -> Self {
        Self {
            name: candidate.name.clone(),
            author: candidate.author.clone(),
            duration: candidate.duration.clone(),
            usage: candidate.usage.clone(),
            query: candidate.query.clone(),
        }
    }
}

#[derive(Debug)]
struct PreparedMusic {
    mode: MusicChoice,
    queries: Vec<String>,
    bonus_terms: Vec<String>,
}

fn prepare_music(
    opts: &DouyinArticleOptions,
    title: &str,
    summary: &str,
    tags: &[String],
    body: &str,
) -> Result<PreparedMusic, DouyinArticleError> {
    let mode = normalize_music(opts.music.as_deref())?;
    if mode == MusicChoice::None {
        return Ok(PreparedMusic {
            mode,
            queries: Vec::new(),
            bonus_terms: Vec::new(),
        });
    }
    let text = format!("{title} {summary} {} {body}", tags.join(" "));
    let (queries, bonus_terms) = auto_music_queries(&text);
    Ok(PreparedMusic {
        mode,
        queries,
        bonus_terms,
    })
}

#[derive(Debug)]
struct PreparedPlan {
    plan: DouyinArticlePlan,
    html: String,
    images: Vec<PathBuf>,
    cover_path: Option<PathBuf>,
    head_path: Option<PathBuf>,
    music_mode: MusicChoice,
    music_queries: Vec<String>,
    music_bonus_terms: Vec<String>,
    warnings: Vec<String>,
    ai_generated: bool,
}

/// 重扫真正要填的标题、摘要、正文（Markdown）与话题，按 `word@origin` 去重合并。
fn collect_copy_risk_high(
    title: &str,
    summary: &str,
    body: &str,
    tags: &[String],
) -> Vec<DouyinArticleCopyRiskFinding> {
    let mut findings: Vec<DouyinArticleCopyRiskFinding> = Vec::new();
    let mut push_hits = |hits: Vec<crate::copy_risk::Hit>| {
        for hit in hits {
            if hit.level == crate::copy_risk::Level::High {
                push_copy_risk_finding(&mut findings, hit.word, hit.origin);
            }
        }
    };
    push_hits(crate::copy_risk::scan_plain(title, "title").hits);
    if !summary.trim().is_empty() {
        push_hits(crate::copy_risk::scan_plain(summary, "summary").hits);
    }
    push_hits(crate::copy_risk::scan_markdown(body).hits);
    for tag in tags {
        push_hits(crate::copy_risk::scan_plain(tag, "tags").hits);
    }
    findings
}

fn push_copy_risk_finding(
    findings: &mut Vec<DouyinArticleCopyRiskFinding>,
    word: String,
    origin: String,
) {
    let finding = DouyinArticleCopyRiskFinding { word, origin };
    if !findings.contains(&finding) {
        findings.push(finding);
    }
}

fn list_copy_risk_findings(findings: &[DouyinArticleCopyRiskFinding]) -> String {
    findings
        .iter()
        .take(5)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect::<Vec<_>>()
        .join("、")
}

/// `--execute` 硬闸：有 `high-risk` 命中就在开浏览器之前拒（`notice` 级只警告）。
fn execute_copy_risk_gate(plan: &DouyinArticlePlan) -> Result<(), String> {
    if plan.copy_risk_high.is_empty() {
        return Ok(());
    }
    Err(format!(
        "文案命中 {} 处广告法高危词（{}）：`douyin-article --execute` 在开浏览器之前拒，\
         请先改标题 / 摘要 / 正文 / 话题再重试。",
        plan.copy_risk_high.len(),
        list_copy_risk_findings(&plan.copy_risk_high)
    ))
}

const DOUYIN_ARTICLE_DIVERSION_SUBJECT: &str = "标题/摘要/正文/话题";
const DOUYIN_ARTICLE_DIVERSION_FIX: &str = "请改标题 / 摘要 / 正文 / 话题，删除外链 / 裸域名 / 联系方式后重试，或人工确认后在抖音创作中心发布";

/// 重扫真正要填的标题 / 摘要 / 正文 / 话题里的站外导流与联系方式。
fn collect_diversion_hits(
    title: &str,
    summary: &str,
    body: &str,
    tags: &[String],
) -> Vec<DouyinArticleDiversionFinding> {
    let mut findings = Vec::new();
    crate::diversion::scan_field(&mut findings, title, "title");
    if !summary.trim().is_empty() {
        crate::diversion::scan_field(&mut findings, summary, "summary");
    }
    crate::diversion::scan_field(&mut findings, body, "body");
    for tag in tags {
        crate::diversion::scan_field(&mut findings, tag, "tags");
    }
    findings
}

/// 一次扫齐文案高危词与站外导流，并把各自的预演警告推进 `warnings`。
fn scan_text_compliance(
    title: &str,
    summary: &str,
    stripped: &str,
    tags: &[String],
    warnings: &mut Vec<String>,
) -> (
    Vec<DouyinArticleCopyRiskFinding>,
    Vec<DouyinArticleDiversionFinding>,
) {
    let copy_risk_high = collect_copy_risk_high(title, summary, stripped, tags);
    if !copy_risk_high.is_empty() {
        warnings.push(format!(
            "广告法高危词命中 {} 处（{}）：--execute 会在开浏览器之前硬拒，请先改标题 / 摘要 / 正文 / 话题",
            copy_risk_high.len(),
            list_copy_risk_findings(&copy_risk_high)
        ));
    }
    let diversion_hits = collect_diversion_hits(title, summary, stripped, tags);
    if !diversion_hits.is_empty() {
        warnings.push(crate::diversion::warning(
            crate::diversion::DIRECT_LANE_PLATFORM_REASON,
            DOUYIN_ARTICLE_DIVERSION_SUBJECT,
            &diversion_hits,
            "请改标题 / 摘要 / 正文 / 话题后重试",
        ));
    }
    (copy_risk_high, diversion_hits)
}

/// `--execute` 前的站外导流硬闸（排在文案高危词闸之后、打开浏览器之前）。
fn execute_diversion_gate(plan: &DouyinArticlePlan) -> Result<(), String> {
    if let Some(reason) = crate::diversion::refusal(
        crate::diversion::DIRECT_LANE_PLATFORM_REASON,
        DOUYIN_ARTICLE_DIVERSION_SUBJECT,
        &plan.diversion_hits,
        DOUYIN_ARTICLE_DIVERSION_FIX,
    ) {
        return Err(reason);
    }
    Ok(())
}

/// 文章声明 AI 生成内容（frontmatter `ai_generated: true`）时的预演警告：
/// 不翻 `passed`，`--execute` 会凭它硬拒。
fn article_ai_generated_warning(ai_generated: bool) -> Option<String> {
    ai_generated.then(|| {
        "文章标记了 AI 生成内容（frontmatter ai_generated: true）：`--execute` 会拒绝；\
         请人工在抖音创作中心发布并勾选平台 AI 声明"
            .to_owned()
    })
}

/// `--execute` 前的 AI 声明硬拒理由；未声明返回 `None`。在打开浏览器之前判。
fn execute_ai_declaration_gate(ai_generated: bool) -> Result<(), String> {
    if !ai_generated {
        return Ok(());
    }
    Err(
        "文章标记了 AI 生成内容（frontmatter ai_generated: true）：`douyin-article --execute` \
         在打开浏览器之前拒；请人工在抖音创作中心发布并勾选平台 AI 声明（若非 AI 生成，\
         请删掉 frontmatter 的 ai_generated: true 后重试）"
            .to_owned(),
    )
}

fn build_plan(opts: &DouyinArticleOptions) -> Result<PreparedPlan, DouyinArticleError> {
    if opts.confirm_publish && !opts.execute {
        return Err(DouyinArticleError::Preflight(
            "--confirm-publish 需要同时给 --execute".to_owned(),
        ));
    }
    let raw = std::fs::read_to_string(&opts.article).map_err(|e| {
        DouyinArticleError::Preflight(format!("读取文章失败（{}）：{e}", opts.article.display()))
    })?;
    let front = crate::article::parse_frontmatter(&raw);
    let ai_generated = front.ai_generated;
    let slug = crate::article::article_slug(&opts.article)
        .map_err(|e| DouyinArticleError::Preflight(format!("解析文章 slug 失败：{e}")))?;
    let title = resolve_title(opts, &front, &slug)?;
    let summary = resolve_summary(opts, &front)?;
    let tags = resolve_tags(opts, &front)?;
    let article_dir = opts
        .article
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let stem = opts
        .article
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_owned)
        .unwrap_or_else(|| slug.clone());
    let stripped = crate::article::strip_frontmatter(&raw);
    let body = render_body(stripped, &article_dir, &stem).map_err(DouyinArticleError::Preflight)?;
    let music = prepare_music(opts, &title, &summary, &tags, stripped)?;
    if body.html.trim().is_empty() {
        return Err(DouyinArticleError::Preflight(
            "文章正文为空（去掉 frontmatter 后没有可填内容）".to_owned(),
        ));
    }
    if body.chars > BODY_MAX_CHARS {
        return Err(DouyinArticleError::Preflight(format!(
            "正文 {} 字符，超过抖音上限 {BODY_MAX_CHARS}；请精简正文",
            body.chars
        )));
    }
    let cover_path = resolve_cover(opts, &article_dir, &stem)?;
    let head_path = resolve_head(opts)?;
    let mut warnings = Vec::new();
    if cover_path.is_none() {
        if opts.execute {
            return Err(DouyinArticleError::Preflight(format!(
                "缺少封面图：抖音文章要求封面；请用 --cover 指定，或生成 {stem}.cover.png（文章目录或 ready/ 下）"
            )));
        }
        warnings.push(format!(
            "未找到封面图（{stem}.cover.png|jpg）：--execute 前需用 --cover 指定或先生成封面"
        ));
    }
    let (copy_risk_high, diversion_hits) =
        scan_text_compliance(&title, &summary, stripped, &tags, &mut warnings);
    if let Some(warning) = article_ai_generated_warning(ai_generated) {
        warnings.push(warning);
    }
    let plan = DouyinArticlePlan {
        article: opts.article.display().to_string(),
        slug,
        title_units: text_units(&title),
        title,
        summary_units: text_units(&summary),
        summary,
        tags,
        body_chars: body.chars,
        body_images: body.images.len(),
        cover: cover_path.as_ref().map(|p| p.display().to_string()),
        head_image: head_path.as_ref().map(|p| p.display().to_string()),
        music: music_label(&music.mode),
        copy_risk_high,
        diversion_hits,
    };
    Ok(PreparedPlan {
        plan,
        html: body.html,
        images: body.images,
        cover_path,
        head_path,
        music_mode: music.mode,
        music_queries: music.queries,
        music_bonus_terms: music.bonus_terms,
        warnings,
        ai_generated,
    })
}

// ── 入口与报告 ───────────────────────────────────────────────────────────────

fn report_from(
    opts: &DouyinArticleOptions,
    prepared: &PreparedPlan,
    receipt: Option<DouyinArticleReceipt>,
    warnings: Vec<String>,
    passed: bool,
) -> DouyinArticleReport {
    DouyinArticleReport {
        schema_version: SCHEMA_VERSION,
        mode: if opts.execute { "execute" } else { "plan" },
        plan: prepared.plan.clone(),
        receipt,
        warnings,
        ai_generated: prepared.ai_generated,
        risk_notice: RISK_NOTICE.to_owned(),
        passed,
    }
}

fn music_plan_text(label: &str) -> String {
    match label {
        "none" => "不添加（--music none）".to_owned(),
        "auto" => {
            "自动选曲（内容相符 + 高使用量热门 + 适合阅读的纯音乐/钢琴曲；--music none 可关闭）"
                .to_owned()
        }
        other => format!("按关键词「{other}」搜索（仍按内容相符/热门/阅读友好打分）"),
    }
}

/// 人类可读报告（预演与执行共用）。
pub(crate) fn report_text(report: &DouyinArticleReport) -> String {
    let plan = &report.plan;
    let mut out = String::new();
    let mode_label = if report.mode == "execute" {
        "执行（--execute）"
    } else {
        "预演（未打开浏览器、未联网）"
    };
    out.push_str(&format!("抖音文章 · {mode_label}\n"));
    out.push_str(&format!("  文章：{}\n", plan.article));
    out.push_str(&format!(
        "  标题：{}（{}/{} 字）\n",
        plan.title, plan.title_units, TITLE_MAX_UNITS
    ));
    out.push_str(&format!(
        "  摘要：{}（{}/{} 字）\n",
        if plan.summary.is_empty() {
            "（空）"
        } else {
            &plan.summary
        },
        plan.summary_units,
        SUMMARY_MAX_UNITS
    ));
    out.push_str(&format!(
        "  话题：{}（{}/{}）\n",
        if plan.tags.is_empty() {
            "（无）".to_owned()
        } else {
            plan.tags
                .iter()
                .map(|tag| format!("#{tag}"))
                .collect::<Vec<_>>()
                .join(" ")
        },
        plan.tags.len(),
        TAGS_MAX
    ));
    out.push_str(&format!(
        "  正文：{} / {} 字符，含 {} 张图片\n",
        plan.body_chars, BODY_MAX_CHARS, plan.body_images
    ));
    out.push_str(&format!(
        "  封面：{}\n",
        plan.cover.as_deref().unwrap_or("（未找到）")
    ));
    out.push_str(&format!(
        "  头图：{}\n",
        plan.head_image.as_deref().unwrap_or("（未指定）")
    ));
    out.push_str(&format!("  配乐：{}\n", music_plan_text(&plan.music)));
    if let Some(pick) = report
        .receipt
        .as_ref()
        .and_then(|receipt| receipt.music.as_ref())
    {
        let author = if pick.author.is_empty() {
            String::new()
        } else {
            format!(" - {}", pick.author)
        };
        let duration = if pick.duration.is_empty() {
            "时长未知".to_owned()
        } else {
            pick.duration.clone()
        };
        let usage = if pick.usage.is_empty() {
            "使用量未知".to_owned()
        } else {
            pick.usage.clone()
        };
        out.push_str(&format!(
            "  已选配乐：《{}》{author}（{duration}，{usage}；搜索「{}」）\n",
            pick.name, pick.query
        ));
    }
    match &report.receipt {
        Some(receipt) if receipt.state == "filled" => {
            out.push_str(&format!(
                "  填表结果：已填好并停在发布前，请本人核对后手动点「发布」（截图 {}）\n",
                receipt.screenshot.display()
            ));
        }
        Some(receipt) => {
            out.push_str(&format!(
                "  发布结果：已点发布，内容管理页现场判定 {}（非平台公开证据，请本人到创作中心/客户端复核；截图 {}）\n",
                receipt.state,
                receipt.screenshot.display()
            ));
        }
        None => {
            out.push_str(
                "  填表结果：未执行（预演）；确认无误后加 --execute 打开浏览器填表（停在发布前），再加 --confirm-publish 才点「发布」\n",
            );
        }
    }
    for warning in &report.warnings {
        out.push_str(&format!("  ⚠ {warning}\n"));
    }
    out.push_str(&format!("  {}\n", report.risk_notice));
    out.trim_end().to_owned()
}

/// 入口：预演只做本地校验与渲染；`--execute` 打开浏览器填表（默认停在发布前），
/// `--confirm-publish` 才点「发布」并做内容管理页现场判定。
pub fn run_douyin_article(
    opts: &DouyinArticleOptions,
) -> Result<DouyinArticleReport, DouyinArticleError> {
    let prepared = build_plan(opts)?;
    if !opts.execute {
        return Ok(report_from(
            opts,
            &prepared,
            None,
            prepared.warnings.clone(),
            true,
        ));
    }
    execute_ai_declaration_gate(prepared.ai_generated).map_err(DouyinArticleError::Preflight)?;
    execute_copy_risk_gate(&prepared.plan).map_err(DouyinArticleError::Preflight)?;
    execute_diversion_gate(&prepared.plan).map_err(DouyinArticleError::Preflight)?;
    if opts.confirm_publish {
        eprintln!(
            "▶ 打开抖音文章发布页并填表，确认后点「发布」：{}",
            prepared.plan.title
        );
    } else {
        eprintln!(
            "▶ 打开抖音文章发布页并填表（停在发布前）：{}",
            prepared.plan.title
        );
    }
    let receipt =
        cdp::run(run_browser_flow(opts, &prepared)).map_err(DouyinArticleError::Browser)?;
    let mut warnings = prepared.warnings.clone();
    let passed = matches!(receipt.state.as_str(), "filled" | "published" | "reviewing");
    if receipt.state == "reviewing" {
        warnings.push(format!(
            "内容管理页显示「审核中」：请到创作中心/客户端确认最终是否过审（截图 {}）",
            receipt.screenshot.display()
        ));
    }
    if !passed {
        warnings.push(format!(
            "内容管理页没有给出通过/在审的正向证据（state={}）：请到创作中心确认是否已提交，截图见 {}",
            receipt.state,
            receipt.screenshot.display()
        ));
    }
    Ok(report_from(
        opts,
        &prepared,
        Some(receipt),
        warnings,
        passed,
    ))
}

// ── 浏览器流程：JS 模板 ──────────────────────────────────────────────────────

fn js_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
}

async fn eval_str(page: &Page, js: &str) -> String {
    page.evaluate(js)
        .await
        .ok()
        .and_then(|value| value.value().and_then(|v| v.as_str().map(str::to_owned)))
        .unwrap_or_default()
}

async fn eval_json(page: &Page, js: &str) -> serde_json::Value {
    serde_json::from_str(&eval_str(page, js).await).unwrap_or(serde_json::Value::Null)
}

fn point_of(state: &serde_json::Value) -> Option<Point> {
    if state["found"].as_bool() != Some(true) {
        return None;
    }
    Some(Point {
        x: state["x"].as_f64()?,
        y: state["y"].as_f64()?,
    })
}

fn truncate_chars(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

async fn body_snippet(page: &Page, limit: usize) -> String {
    let body = crate::douyin_publish::body_text(page).await;
    let collapsed = body.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, limit)
}

async fn current_url(page: &Page) -> String {
    page.url().await.ok().flatten().unwrap_or_default()
}

/// 上传控件 hook：拦截 `input[type=file].click()`，给输入框打标记挂到 body，
/// 让 Rust 侧能用 `DOM.setFileInputFiles` 注入本地文件。每次点击先清掉旧的标记，
/// 避免第二次上传命中旧的隐藏 input（真机踩过）。
const FILE_HOOK_JS: &str = r#"(() => {
  if (window.__moonpubFileHook) return 'already';
  window.__moonpubFileHook = true;
  const orig = HTMLInputElement.prototype.click;
  HTMLInputElement.prototype.click = function() {
    try {
      if (this.type === 'file') {
        document.querySelectorAll('input[data-moonpub-file]').forEach(e => e.remove());
        this.setAttribute('data-moonpub-file', '1');
        if (!this.isConnected) document.body.appendChild(this);
        return;
      }
    } catch (e) {}
    return orig.apply(this, arguments);
  };
  return 'ok';
})()"#;

const ARTICLE_READY_JS: &str = r#"(() => {
  const title = [...document.querySelectorAll('input')].find(e =>
    (e.getAttribute('placeholder') || '').includes('请输入文章标题') && e.getClientRects().length > 0);
  const body = document.querySelector('.tiptap');
  const editor = !!(body && body.editor);
  return JSON.stringify({ url: location.href, title: !!title, body: !!body, editor });
})()"#;

fn visible_text_point_js(label: &str) -> String {
    format!(
        r#"(() => {{
          const label = {label};
          const squeeze = (s) => (s || '').replace(/\s+/g, '').trim();
          const els = [...document.querySelectorAll('button,span,div')];
          const hits = els.filter(e => squeeze(e.textContent) === label
            && e.getClientRects().length > 0
            && e.getBoundingClientRect().width > 0
            && e.getBoundingClientRect().height > 0);
          if (!hits.length) return JSON.stringify({{found:false}});
          hits.sort((a, b) => {{
            const ra = a.getBoundingClientRect(), rb = b.getBoundingClientRect();
            return ra.width * ra.height - rb.width * rb.height;
          }});
          const el = hits[0];
          try {{ el.scrollIntoView({{block:'center', inline:'center', behavior:'instant'}}); }} catch (e) {{}}
          const r = el.getBoundingClientRect();
          if (r.width <= 0 || r.height <= 0) return JSON.stringify({{found:false}});
          return JSON.stringify({{found:true, x: r.left + r.width / 2, y: r.top + r.height / 2}});
        }})()"#,
        label = js_string(label),
    )
}

fn set_input_value_js(placeholder_part: &str, value: &str) -> String {
    format!(
        r#"(() => {{
          const input = [...document.querySelectorAll('input')].find(e =>
            (e.getAttribute('placeholder') || '').includes({placeholder})
            && e.getClientRects().length > 0);
          if (!input) return 'not-found';
          const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
          setter.call(input, {value});
          input.dispatchEvent(new Event('input', {{bubbles: true}}));
          input.dispatchEvent(new Event('change', {{bubbles: true}}));
          input.blur();
          return input.value === {value} ? 'ok' : 'mismatch:' + input.value;
        }})()"#,
        placeholder = js_string(placeholder_part),
        value = js_string(value),
    )
}

fn set_body_html_js(html: &str) -> String {
    format!(
        r#"(() => {{
          const el = document.querySelector('.tiptap');
          const ed = el && el.editor;
          if (!ed) return 'no-editor';
          ed.commands.setContent({html});
          return 'ok';
        }})()"#,
        html = js_string(html),
    )
}

const BODY_STATE_JS: &str = r#"(() => {
  const el = document.querySelector('.tiptap');
  const ed = el && el.editor;
  if (!ed) return JSON.stringify({editor:false, html:'', imgs:0});
  const html = ed.getHTML() || '';
  return JSON.stringify({editor:true, html, imgs:(html.match(/<img/g) || []).length});
})()"#;

const IMAGE_ICON_POINT_JS: &str = r#"(() => {
  const icons = [...document.querySelectorAll('[class*="menu"] [class*="icon"]')];
  for (const el of icons) {
    if (!(el.innerHTML || '').includes('M3.517 1.167')) continue;
    if (el.getClientRects().length === 0) continue;
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) continue;
    return JSON.stringify({found:true, x: r.left + r.width / 2, y: r.top + r.height / 2});
  }
  return JSON.stringify({found:false});
})()"#;

const UPLOAD_DROPZONE_POINT_JS: &str = r#"(() => {
  const squeeze = (s) => (s || '').replace(/\s+/g, '').trim();
  // 只在「上传图片」弹窗的拖拽区里找：页面上还并行存在「点击上传图片」（头图）
  // 与「点击上传封面图」占位，它们也以「点击上传」开头，不能全局匹配（真机踩过）。
  const drops = [...document.querySelectorAll('div,span,p,label,section')].filter(e => {
    const t = squeeze(e.textContent);
    if (!t.includes('点击上传') || !t.includes('拖入')) return false;
    if (e.getClientRects().length === 0) return false;
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  });
  if (!drops.length) return JSON.stringify({found:false, modal:false});
  drops.sort((a, b) => {
    const ra = a.getBoundingClientRect(), rb = b.getBoundingClientRect();
    return ra.width * ra.height - rb.width * rb.height;
  });
  const scope = drops[0];
  const hits = [...scope.querySelectorAll('div,span,p,a,button,label')].filter(e => {
    const t = squeeze(e.textContent);
    if (!t.startsWith('点击上传') || t.length > 40) return false;
    if (e.getClientRects().length === 0) return false;
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  });
  hits.sort((a, b) => {
    const ra = a.getBoundingClientRect(), rb = b.getBoundingClientRect();
    return ra.width * ra.height - rb.width * rb.height;
  });
  const el = hits[0] || scope;
  const r = el.getBoundingClientRect();
  return JSON.stringify({found:true, modal:true, x: r.left + r.width / 2, y: r.top + r.height / 2});
})()"#;

const COVER_MODAL_JS: &str = r#"(() => {
  const modal = [...document.querySelectorAll('[class*="modalOverlay"]')].find(e =>
    e.getClientRects().length > 0 && (e.innerText || '').includes('编辑封面'));
  return JSON.stringify({open: !!modal});
})()"#;

const TOPIC_STATE_JS: &str = r#"(() => {
  const modal = [...document.querySelectorAll('[class*="topicsModal"]')].find(e => e.getClientRects().length > 0);
  const selector = document.querySelector('[class*="topicSelector"]');
  return JSON.stringify({open: !!modal, selected: selector ? (selector.innerText || '') : ''});
})()"#;

const TOPIC_CONFIRM_POINT_JS: &str = r#"(() => {
  const modal = [...document.querySelectorAll('[class*="topicsModal"]')].find(e => e.getClientRects().length > 0);
  if (!modal) return JSON.stringify({open:false});
  const btn = [...modal.querySelectorAll('button')].find(b =>
    (b.className || '').includes('confirmButton') && b.getClientRects().length > 0);
  if (!btn) return JSON.stringify({open:true, ready:false});
  const disabled = (btn.className || '').includes('disabled') || btn.disabled === true;
  const r = btn.getBoundingClientRect();
  return JSON.stringify({open:true, ready: !disabled, x: r.left + r.width / 2, y: r.top + r.height / 2});
})()"#;

const PUBLISH_BUTTON_POINT_JS: &str = r#"(() => {
  const squeeze = (s) => (s || '').replace(/\s+/g, '');
  const buttons = [...document.querySelectorAll('button')].filter(b =>
    squeeze(b.textContent) === '发布'
    && (b.className || '').includes('primary')
    && b.getClientRects().length > 0
    && !b.disabled);
  if (!buttons.length) return JSON.stringify({found:false});
  buttons.sort((a, b) => {
    const ra = a.getBoundingClientRect(), rb = b.getBoundingClientRect();
    return ra.width * ra.height - rb.width * rb.height;
  });
  const el = buttons[0];
  try { el.scrollIntoView({block:'center', inline:'center', behavior:'instant'}); } catch (e) {}
  const r = el.getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return JSON.stringify({found:false});
  return JSON.stringify({found:true, x: r.left + r.width / 2, y: r.top + r.height / 2});
})()"#;

const FORM_READBACK_JS: &str = r#"(() => {
  const visible = (e) => !!e && e.getClientRects().length > 0;
  const inputBy = (part) => [...document.querySelectorAll('input')].find(e =>
    (e.getAttribute('placeholder') || '').includes(part) && visible(e));
  const title = inputBy('请输入文章标题');
  const summary = inputBy('添加内容摘要');
  const el = document.querySelector('.tiptap');
  const ed = el && el.editor;
  const html = ed ? (ed.getHTML() || '') : '';
  const selector = document.querySelector('[class*="topicSelector"]');
  const body = document.body ? (document.body.innerText || '') : '';
  return JSON.stringify({
    title_found: !!title,
    title: title ? (title.value || '') : '',
    summary_found: !!summary,
    summary: summary ? (summary.value || '') : '',
    html,
    imgs: (html.match(/<img/g) || []).length,
    token: html.includes('【MOONPUB_IMG_'),
    topics: selector ? (selector.innerText || '') : '',
    has_edit_cover: body.includes('编辑封面'),
    has_head_placeholder: body.includes('点击上传图片'),
    music_edit: body.includes('修改音乐'),
    music_placeholder: body.includes('点击添加合适作品风格音乐'),
  });
})()"#;

const MUSIC_DRAWER_OPEN_JS: &str = r#"(() => {
  const vis = (e) => !!e && e.getClientRects().length > 0;
  const drawer = [...document.querySelectorAll('[class*="semi-sidesheet"]')].find(e =>
    vis(e) && (e.innerText || '').includes('音乐'));
  return JSON.stringify({open: !!drawer});
})()"#;

const MUSIC_FOCUS_JS: &str = r#"(() => {
  const vis = (e) => !!e && e.getClientRects().length > 0;
  const squeeze = (s) => (s || '').replace(/\s+/g, '');
  const sheets = [...document.querySelectorAll('[class*="semi-sidesheet"]')].filter(vis);
  const root = sheets.length ? sheets[0] : document;
  const input = [...root.querySelectorAll('input')].find(e =>
    squeeze(e.getAttribute('placeholder') || '').includes('搜索') && vis(e));
  if (!input) return 'no-input';
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
  setter.call(input, '');
  input.dispatchEvent(new Event('input', {bubbles: true}));
  input.focus();
  return 'ok';
})()"#;

const MUSIC_SEARCH_VALUE_JS: &str = r#"(() => {
  const vis = (e) => !!e && e.getClientRects().length > 0;
  const squeeze = (s) => (s || '').replace(/\s+/g, '');
  const sheets = [...document.querySelectorAll('[class*="semi-sidesheet"]')].filter(vis);
  const root = sheets.length ? sheets[0] : document;
  const input = [...root.querySelectorAll('input')].find(e =>
    squeeze(e.getAttribute('placeholder') || '').includes('搜索') && vis(e));
  return input ? (input.value || '') : '';
})()"#;

const MUSIC_CARDS_JS: &str = r#"(() => {
  const vis = (e) => !!e && e.getClientRects().length > 0;
  const sheets = [...document.querySelectorAll('[class*="semi-sidesheet"]')].filter(vis);
  const root = sheets.length ? sheets[0] : document;
  const out = [];
  const seen = new Set();
  for (const nm of root.querySelectorAll('[class*="song-name-"]')) {
    if (!vis(nm)) continue;
    const name = (nm.textContent || '').trim();
    if (!name) continue;
    let card = nm.closest('[class*="card-container-"]');
    let probe = nm.parentElement;
    while (probe && probe !== root && probe !== document.body) {
      if (probe.querySelector("button[class*='apply-btn']")) { card = probe; break; }
      probe = probe.parentElement;
    }
    if (!card || seen.has(card)) continue;
    seen.add(card);
    const au = card.querySelector('[class*="song-author"]');
    const du = card.querySelector('[class*="song-duration"]');
    const uc = card.querySelector('[class*="user-count"]');
    out.push({
      name,
      author: au ? (au.textContent || '').trim() : '',
      duration: du ? (du.textContent || '').trim() : '',
      usage: uc ? (uc.textContent || '').trim() : '',
    });
  }
  return JSON.stringify(out);
})()"#;

const MUSIC_APPLY_POINT_JS: &str = r#"(() => {
  const card = document.querySelector('[data-moonpub-music-pick="1"]');
  if (!card) return JSON.stringify({found: false});
  const buttons = [...card.querySelectorAll("button[class*='apply-btn']")].filter(btn => {
    const r = btn.getBoundingClientRect();
    return btn.getClientRects().length > 0 && r.width > 0 && r.height > 0;
  });
  if (!buttons.length) return JSON.stringify({found: false});
  const btn = buttons[0];
  try { btn.scrollIntoView({block:'center', inline:'center', behavior:'instant'}); } catch (e) {}
  const r = btn.getBoundingClientRect();
  return JSON.stringify({found: true, x: r.left + r.width / 2, y: r.top + r.height / 2});
})()"#;

fn music_card_point_js(name: &str, author: &str) -> String {
    format!(
        r#"(() => {{
          const vis = (e) => !!e && e.getClientRects().length > 0;
          const targetName = {name};
          const targetAuthor = {author};
          document.querySelectorAll('[data-moonpub-music-pick]').forEach(e => e.removeAttribute('data-moonpub-music-pick'));
          const sheets = [...document.querySelectorAll('[class*="semi-sidesheet"]')].filter(vis);
          const root = sheets.length ? sheets[0] : document;
          let hit = null;
          for (const nm of root.querySelectorAll('[class*="song-name-"]')) {{
            if (!vis(nm)) continue;
            if ((nm.textContent || '').trim() !== targetName) continue;
            let card = nm.parentElement;
            while (card && card !== root && card !== document.body
                   && !card.querySelector("button[class*='apply-btn']")) {{
              card = card.parentElement;
            }}
            if (!card || card === document.body || card === root) continue;
            const au = card.querySelector('[class*="song-author"]');
            const gotAuthor = au ? (au.textContent || '').trim() : '';
            if (targetAuthor && gotAuthor !== targetAuthor) continue;
            hit = card;
            break;
          }}
          if (!hit) return JSON.stringify({{found: false}});
          hit.setAttribute('data-moonpub-music-pick', '1');
          try {{ hit.scrollIntoView({{block:'center', inline:'center', behavior:'instant'}}); }} catch (e) {{}}
          const r = hit.getBoundingClientRect();
          if (r.width <= 0 || r.height <= 0) return JSON.stringify({{found: false}});
          return JSON.stringify({{found: true, x: r.left + r.width / 2, y: r.top + Math.min(r.height / 2, 24)}});
        }})()"#,
        name = js_string(name),
        author = js_string(author),
    )
}

fn music_applied_js(name: &str) -> String {
    format!(
        r#"(() => {{
          const vis = (e) => !!e && e.getClientRects().length > 0;
          const body = document.body ? (document.body.innerText || '') : '';
          const drawer = [...document.querySelectorAll('[class*="semi-sidesheet"]')].some(e =>
            vis(e) && (e.innerText || '').includes('选择音乐'));
          return JSON.stringify({{
            drawer: !!drawer,
            edit_music: body.includes('修改音乐'),
            song: body.includes({name}),
            placeholder: body.includes('点击添加合适作品风格音乐'),
          }});
        }})()"#,
        name = js_string(name),
    )
}

fn delete_token_js(token: &str) -> String {
    format!(
        r#"(() => {{
          const el = document.querySelector('.tiptap');
          const ed = el && el.editor;
          if (!ed) return 'no-editor';
          const token = {token};
          let range = null;
          ed.state.doc.descendants((node, pos) => {{
            if (range || !node.isText || !node.text) return;
            const idx = node.text.indexOf(token);
            if (idx >= 0) range = {{ from: pos + idx, to: pos + idx + token.length }};
          }});
          if (!range) return 'no-token';
          const view = ed.view;
          // 不能用 ed.chain().focus()：focus 命令把 view.focus() 排到 rAF，会在
          // deleteRange 之后把选区重置回旧位置（真机表现：图片全插到文末，还会把
          // 上一张选中的图片替换掉）。这里同步 focus 并自建事务，删完把光标钉在删掉的位置。
          view.focus();
          const tr = ed.state.tr.delete(range.from, range.to);
          view.dispatch(tr);
          // 上一步若是图片节点选区（NodeSelection），不能拿旧选区构造器建文本选区；
          // 直接用 tiptap 的 setTextSelection 在新 doc 上把光标钉到删掉的位置。
          if (!ed.commands.setTextSelection(range.from)) return 'sel-set-failed';
          const at = ed.state.selection.from;
          if (Math.abs(at - range.from) > 2) return 'sel-mismatch:' + at + '/' + range.from;
          return 'ok';
        }})()"#,
        token = js_string(token),
    )
}

fn topic_candidate_point_js(tag: &str) -> String {
    format!(
        r#"(() => {{
          const target = {target};
          const squeeze = (s) => (s || '').replace(/\s+/g, '').trim();
          const names = [...document.querySelectorAll('[class*="topicName-"]')]
            .filter(e => e.getClientRects().length > 0);
          const seen = names.map(e => squeeze(e.textContent));
          const hit = names[seen.indexOf(target)];
          if (!hit) return JSON.stringify({{found:false, names: seen.slice(0, 8)}});
          const item = hit.closest('[class*="dropdownItem-"]') || hit;
          const r = item.getBoundingClientRect();
          if (r.width <= 0 || r.height <= 0) {{
            return JSON.stringify({{found:false, names: seen.slice(0, 8)}});
          }}
          return JSON.stringify({{found:true, x: r.left + r.width / 2, y: r.top + r.height / 2}});
        }})()"#,
        target = js_string(&format!("#{tag}")),
    )
}

const TOPIC_FOCUS_JS: &str = r#"(() => {
  const modal = [...document.querySelectorAll('[class*="topicsModal"]')].find(e => e.getClientRects().length > 0);
  if (!modal) return 'no-modal';
  const input = [...modal.querySelectorAll('input')].find(e =>
    (e.getAttribute('placeholder') || '').includes('话题') && e.getClientRects().length > 0);
  if (!input) return 'no-input';
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
  setter.call(input, '');
  input.dispatchEvent(new Event('input', {bubbles: true}));
  input.focus();
  return 'ok';
})()"#;

// ── 浏览器流程：基础动作 ─────────────────────────────────────────────────────

async fn wait_article_ready(page: &Page) -> Result<(), String> {
    for _ in 0..30 {
        if article_ready_state(page).await {
            return Ok(());
        }
        cdp::sleep_ms(1_000).await;
    }
    Err(format!(
        "抖音文章发布页 30s 内未就绪（标题框或正文编辑器未出现）；当前 URL {}；页面片段：{}",
        current_url(page).await,
        body_snippet(page, 160).await
    ))
}

async fn article_ready_state(page: &Page) -> bool {
    let state = eval_json(page, ARTICLE_READY_JS).await;
    state["title"].as_bool() == Some(true)
        && state["body"].as_bool() == Some(true)
        && state["editor"].as_bool() == Some(true)
}

async fn open_article_page(
    opts: &DouyinArticleOptions,
) -> Result<(chromiumoxide::Browser, Page), String> {
    let (browser, page) = crate::douyin_publish::open_page(opts.headed).await?;
    let _ = page.goto(ARTICLE_URL).await;
    // 文章页 SPA 鉴权 + 渲染要几秒，先轮询就绪；就绪本身就是已登录的最强信号，
    // 不能只看固定 4s 时的正文关键词（登录框可能一闪而过，真机踩过）。
    let mut ready = false;
    for _ in 0..20 {
        cdp::sleep_ms(1_000).await;
        if article_ready_state(&page).await {
            ready = true;
            break;
        }
    }
    if !ready && !crate::douyin_publish::douyin_logged_in(&page).await {
        if !opts.headed {
            return Err(format!(
                "未检测到抖音登录态：headless 模式无法扫码，请先运行 `moonpub douyin-article <article.md> --execute --headed` 登录一次；当前 URL {}；页面片段：{}",
                current_url(&page).await,
                body_snippet(&page, 160).await
            ));
        }
        println!("▶ 请在打开的浏览器里扫码登录抖音创作者中心…");
        let waited = crate::douyin_publish::wait_logged_in(&page, cdp::login_wait_secs()).await;
        if waited.is_empty() {
            return Err(cdp::login_timeout_message(cdp::login_wait_secs()));
        }
        let _ = page.goto(ARTICLE_URL).await;
    }
    wait_article_ready(&page).await?;
    Ok((browser, page))
}

async fn click_text_exact(page: &Page, label: &str, timeout_ms: u64) -> Result<(), String> {
    let js = visible_text_point_js(label);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Some(point) = point_of(&eval_json(page, &js).await) {
            page.click(point)
                .await
                .map_err(|e| format!("点击「{label}」失败：{e}"))?;
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "等待「{label}」可点击元素超时（{timeout_ms}ms）；页面片段：{}",
                body_snippet(page, 160).await
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

async fn click_text_any(page: &Page, labels: &[&str], timeout_ms: u64) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        for label in labels {
            if let Some(point) = point_of(&eval_json(page, &visible_text_point_js(label)).await) {
                page.click(point)
                    .await
                    .map_err(|e| format!("点击「{label}」失败：{e}"))?;
                return Ok(());
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "等待 {} 任一可点击元素超时（{timeout_ms}ms）；页面片段：{}",
                labels.join(" / "),
                body_snippet(page, 160).await
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

async fn find_file_input(page: &Page) -> Result<Option<NodeId>, String> {
    let doc = page
        .execute(GetDocumentParams::builder().depth(0).pierce(true).build())
        .await
        .map_err(|e| format!("DOM.getDocument 失败：{e}"))?;
    let root = doc.result.root.node_id;
    let query = page
        .execute(QuerySelectorParams::new(root, "input[data-moonpub-file]"))
        .await
        .map_err(|e| format!("查询文件上传控件失败：{e}"))?;
    let id = query.result.node_id;
    let is_null = serde_json::to_value(id).ok().and_then(|v| v.as_u64()) == Some(0);
    Ok(if is_null { None } else { Some(id) })
}

async fn attach_file(page: &Page, path: &Path, timeout_ms: u64) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Some(node_id) = find_file_input(page).await? {
            let files = vec![path.to_string_lossy().into_owned()];
            let params = SetFileInputFilesParams::builder()
                .files(files)
                .node_id(node_id)
                .build()
                .map_err(|e| format!("构造设置文件参数失败：{e}"))?;
            page.execute(params)
                .await
                .map_err(|e| format!("注入文件失败（{}）：{e}", path.display()))?;
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "等待文件上传控件超时（{timeout_ms}ms，页面 hook 未捕获到 file input）；页面片段：{}",
                body_snippet(page, 160).await
            ));
        }
        cdp::sleep_ms(200).await;
    }
}

/// 等可见文案精确等于 `label` 的元素出现并由 CDP 点击（用于图片编辑/封面弹窗的「确定」「完成」）。
async fn click_text_when_ready(page: &Page, label: &str, timeout_ms: u64) -> bool {
    let js = visible_text_point_js(label);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Some(point) = point_of(&eval_json(page, &js).await)
            && page.click(point).await.is_ok()
        {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

// ── 浏览器流程：填表 ─────────────────────────────────────────────────────────

async fn set_body_html(page: &Page, html: &str) -> Result<(), String> {
    let result = eval_str(page, &set_body_html_js(html)).await;
    if result != "ok" {
        return Err(format!("正文编辑器未就绪，setContent 失败：{result}"));
    }
    let state = eval_json(page, BODY_STATE_JS).await;
    let got = state["html"].as_str().unwrap_or_default();
    if got.trim().is_empty() {
        return Err("正文 setContent 后编辑器 HTML 为空".to_owned());
    }
    Ok(())
}

async fn wait_body_images(page: &Page, expected: usize, timeout_secs: u64) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let state = eval_json(page, BODY_STATE_JS).await;
        let imgs = state["imgs"].as_u64().unwrap_or(0) as usize;
        let body = crate::douyin_publish::body_text(page).await;
        let uploading = body.contains("上传图片中");
        if imgs >= expected && !uploading {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "正文第 {expected} 张图片插入超时（当前 <img> {imgs} 个，上传中={uploading}）；页面片段：{}",
                body_snippet(page, 160).await
            ));
        }
        cdp::sleep_ms(1_000).await;
    }
}

async fn insert_body_image(
    page: &Page,
    expected: usize,
    token: &str,
    path: &Path,
) -> Result<(), String> {
    let prep = eval_str(page, &delete_token_js(token)).await;
    if prep != "ok" {
        return Err(format!(
            "正文里找不到图片占位 {token}（{prep}），第 {expected} 张图片无法定位"
        ));
    }
    let icon = eval_json(page, IMAGE_ICON_POINT_JS).await;
    let Some(point) = point_of(&icon) else {
        return Err(
            "layout-changed：文章编辑器工具栏找不到图片图标（M3.517 1.167），停止盲点".to_owned(),
        );
    };
    page.click(point)
        .await
        .map_err(|e| format!("点击图片工具图标失败：{e}"))?;
    // 真机：点图片图标会弹出「上传图片」弹窗，必须再点拖拽区才会触发 input.click()。
    // 上一张图编辑弹窗未完全关闭时点击会被遮罩吃掉，这里也带上弹窗是否出现做诊断。
    let deadline = tokio::time::Instant::now() + Duration::from_millis(8_000);
    loop {
        let state = eval_json(page, UPLOAD_DROPZONE_POINT_JS).await;
        if let Some(drop) = point_of(&state) {
            page.click(drop)
                .await
                .map_err(|e| format!("点击「上传图片」弹窗的上传区域失败：{e}"))?;
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "点击图片图标后 8s 内没出现「上传图片」弹窗的拖拽区（弹窗={}）；页面片段：{}",
                state["modal"],
                body_snippet(page, 160).await
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
    cdp::sleep_ms(800).await;
    attach_file(page, path, FILE_INPUT_WAIT_MS).await?;
    cdp::sleep_ms(2_500).await;
    let _ = click_text_when_ready(page, "确定", 15_000).await;
    wait_body_images(page, expected, 60).await
}

async fn upload_cover(page: &Page, path: &Path) -> Result<(), String> {
    click_text_exact(page, "点击上传封面图", 10_000).await?;
    attach_file(page, path, FILE_INPUT_WAIT_MS).await?;
    cdp::sleep_ms(2_500).await;
    if !click_text_when_ready(page, "完成", 20_000).await {
        return Err(format!(
            "封面上传后 20s 内没等到封面编辑弹窗的「完成」；页面片段：{}",
            body_snippet(page, 160).await
        ));
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let state = eval_json(page, COVER_MODAL_JS).await;
        if state["open"].as_bool() != Some(true) {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("点「完成」后封面编辑弹窗仍未关闭".to_owned());
        }
        cdp::sleep_ms(POLL_MS).await;
    }
    cdp::sleep_ms(1_500).await;
    let body = crate::douyin_publish::body_text(page).await;
    if !body.contains("编辑封面") {
        return Err(format!(
            "封面上传后页面未出现「编辑封面」（可能上传失败）；页面片段：{}",
            body_snippet(page, 160).await
        ));
    }
    Ok(())
}

async fn wait_head_done(page: &Page, timeout_secs: u64) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let body = crate::douyin_publish::body_text(page).await;
        let uploading = body.contains("上传图片中");
        let placeholder = body.contains("点击上传图片");
        if !uploading && !placeholder {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "文章头图上传超时（{timeout_secs}s）：上传中={uploading}，占位仍在={placeholder}；页面片段：{}",
                body_snippet(page, 160).await
            ));
        }
        cdp::sleep_ms(1_000).await;
    }
}

async fn upload_head(page: &Page, path: &Path) -> Result<(), String> {
    click_text_exact(page, "点击上传图片", 10_000).await?;
    attach_file(page, path, FILE_INPUT_WAIT_MS).await?;
    cdp::sleep_ms(2_500).await;
    if !click_text_when_ready(page, "确定", 15_000).await {
        return Err(format!(
            "头图上传后 15s 内没等到图片编辑弹窗的「确定」；页面片段：{}",
            body_snippet(page, 160).await
        ));
    }
    wait_head_done(page, 60).await
}

async fn pick_topic_candidate(page: &Page, tag: &str) -> Result<(), String> {
    cdp::sleep_ms(1_500).await;
    let js = topic_candidate_point_js(tag);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(8_000);
    let mut last_names = String::new();
    loop {
        let state = eval_json(page, &js).await;
        if let Some(point) = point_of(&state) {
            page.click(point)
                .await
                .map_err(|e| format!("点击话题候选 #{tag} 失败：{e}"))?;
            return Ok(());
        }
        if let Some(names) = state["names"].as_array() {
            last_names = names
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join(" ");
        }
        if tokio::time::Instant::now() >= deadline {
            let seen = if last_names.is_empty() {
                "（无候选）".to_owned()
            } else {
                last_names
            };
            return Err(format!(
                "抖音话题候选里没有精确的 #{tag}（候选：{seen}）；话题必须是平台真实标签，用 --tags 换已有话题"
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

fn topic_selected_has(selected: &str, tag: &str) -> bool {
    let expected = format!("#{tag}");
    selected.split_whitespace().any(|token| token == expected)
}

async fn confirm_topic(page: &Page, tag: &str) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(8_000);
    loop {
        let state = eval_json(page, TOPIC_CONFIRM_POINT_JS).await;
        if state["open"].as_bool() == Some(true)
            && state["ready"].as_bool() == Some(true)
            && let (Some(x), Some(y)) = (state["x"].as_f64(), state["y"].as_f64())
        {
            page.click(Point { x, y })
                .await
                .map_err(|e| format!("点击话题「确认添加」失败：{e}"))?;
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!("话题弹窗的「确认添加」按钮一直不可点击（#{tag}）"));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
    cdp::sleep_ms(800).await;
    let state = eval_json(page, TOPIC_STATE_JS).await;
    let selected = state["selected"].as_str().unwrap_or_default();
    if state["open"].as_bool() == Some(true) || !topic_selected_has(selected, tag) {
        return Err(format!(
            "话题 #{tag} 确认后未写入已选列表（弹窗开={}，已选：{}）",
            state["open"],
            truncate_chars(&selected.replace('\n', " "), 80)
        ));
    }
    Ok(())
}

async fn add_topic(page: &Page, tag: &str) -> Result<(), String> {
    let state = eval_json(page, TOPIC_STATE_JS).await;
    if state["open"].as_bool() != Some(true) {
        // 无话题时是「点击添加话题」，已有话题时是「修改话题」；`topicSelector` 的
        // innerText 在空态也会带占位文案与 0/5，不能拿它判空，两个入口一起找最稳。
        click_text_any(page, &["点击添加话题", "修改话题"], 10_000).await?;
        cdp::sleep_ms(600).await;
    }
    let focus = eval_str(page, TOPIC_FOCUS_JS).await;
    if focus != "ok" {
        return Err(format!("话题弹窗输入框未就绪（{focus}），无法添加 #{tag}"));
    }
    page.execute(InsertTextParams::new(tag.to_owned()))
        .await
        .map_err(|e| format!("输入话题 #{tag} 失败：{e}"))?;
    pick_topic_candidate(page, tag).await?;
    cdp::sleep_ms(800).await;
    confirm_topic(page, tag).await
}

// ── 浏览器流程：配乐 ─────────────────────────────────────────────────────────

async fn ensure_music_drawer(page: &Page) -> Result<(), String> {
    let open = eval_json(page, MUSIC_DRAWER_OPEN_JS).await["open"].as_bool() == Some(true);
    if !open {
        click_text_any(page, &["选择音乐", "修改音乐"], 10_000).await?;
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        if eval_str(page, MUSIC_FOCUS_JS).await == "ok" {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "抖音「选择音乐」抽屉 10s 内未出现搜索框；页面片段：{}",
                body_snippet(page, 160).await
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

async fn search_music(page: &Page, query: &str) -> Result<(), String> {
    let focus = eval_str(page, MUSIC_FOCUS_JS).await;
    if focus != "ok" {
        return Err(format!("音乐搜索框未就绪（{focus}），无法搜索「{query}」"));
    }
    cdp::sleep_ms(500).await;
    let _ = eval_str(page, MUSIC_FOCUS_JS).await;
    page.execute(InsertTextParams::new(query.to_owned()))
        .await
        .map_err(|e| format!("输入音乐搜索词「{query}」失败：{e}"))?;
    cdp::sleep_ms(3_000).await;
    let value = eval_str(page, MUSIC_SEARCH_VALUE_JS).await;
    if !value.contains(query) {
        return Err(format!(
            "音乐搜索框回读不一致：期望含「{query}」，实际「{value}」"
        ));
    }
    Ok(())
}

async fn fetch_music_cards(page: &Page) -> Vec<serde_json::Value> {
    let raw = eval_str(page, MUSIC_CARDS_JS).await;
    serde_json::from_str::<Vec<serde_json::Value>>(&raw).unwrap_or_default()
}

async fn gather_music_candidates(
    page: &Page,
    queries: &[String],
) -> Result<Vec<MusicCandidate>, String> {
    let mut out = Vec::new();
    let mut order = 0usize;
    for query in queries {
        search_music(page, query).await?;
        for card in fetch_music_cards(page).await {
            let name = card["name"].as_str().unwrap_or_default().trim().to_owned();
            if name.is_empty() {
                continue;
            }
            let duration = card["duration"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned();
            let usage = card["usage"].as_str().unwrap_or_default().trim().to_owned();
            out.push(MusicCandidate {
                name,
                author: card["author"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                duration_secs: parse_duration_secs(&duration),
                duration,
                usage_count: parse_usage_count(&usage),
                usage,
                query: query.clone(),
                order,
            });
            order += 1;
        }
    }
    Ok(out)
}

async fn wait_music_apply_point(page: &Page, timeout_ms: u64) -> Option<Point> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Some(point) = point_of(&eval_json(page, MUSIC_APPLY_POINT_JS).await) {
            return Some(point);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        cdp::sleep_ms(200).await;
    }
}

async fn wait_music_applied(page: &Page, name: &str, timeout_ms: u64) -> bool {
    let js = music_applied_js(name);
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let state = eval_json(page, &js).await;
        let done = state["edit_music"].as_bool() == Some(true)
            && state["song"].as_bool() == Some(true)
            && state["placeholder"].as_bool() != Some(true)
            && state["drawer"].as_bool() != Some(true);
        if done {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

async fn apply_music_pick(page: &Page, pick: &MusicPick) -> Result<(), String> {
    let js = music_card_point_js(&pick.name, &pick.author);
    let mut last_card = serde_json::Value::Null;
    for attempt in 0..3 {
        last_card = eval_json(page, &js).await;
        if let Some(point) = point_of(&last_card) {
            page.move_mouse(point)
                .await
                .map_err(|e| format!("悬停音乐卡片《{}》失败：{e}", pick.name))?;
            cdp::sleep_ms(900).await;
            if let Some(btn) = wait_music_apply_point(page, 2_500).await {
                page.click(btn)
                    .await
                    .map_err(|e| format!("点击配乐《{}》的「使用」失败：{e}", pick.name))?;
                if wait_music_applied(page, &pick.name, 8_000).await {
                    return Ok(());
                }
            }
        }
        if attempt < 2 {
            cdp::sleep_ms(800).await;
        }
    }
    Err(format!(
        "音乐抽屉里无法应用《{}》（作者 {}；卡片定位={last_card}）；页面片段：{}",
        pick.name,
        pick.author,
        body_snippet(page, 160).await
    ))
}

async fn gather_and_pick(
    page: &Page,
    queries: &[String],
    bonus_terms: &[String],
) -> Result<Option<MusicCandidate>, String> {
    let candidates = gather_music_candidates(page, queries).await?;
    Ok(pick_best_music(&candidates, bonus_terms))
}

async fn select_music(page: &Page, prepared: &PreparedPlan) -> Result<MusicPick, String> {
    ensure_music_drawer(page).await?;
    let candidate = match &prepared.music_mode {
        MusicChoice::Query(query) => {
            let explicit = gather_and_pick(
                page,
                std::slice::from_ref(query),
                &prepared.music_bonus_terms,
            )
            .await?;
            match explicit {
                Some(pick) => pick,
                None => gather_and_pick(page, &prepared.music_queries, &prepared.music_bonus_terms)
                    .await?
                    .ok_or_else(|| {
                        format!("音乐抽屉按「{query}」及自动备选词都没有可用候选（可能页面改版）")
                    })?,
            }
        }
        _ => gather_and_pick(page, &prepared.music_queries, &prepared.music_bonus_terms)
            .await?
            .ok_or_else(|| {
                format!(
                    "音乐抽屉搜索「{}」没有可用候选（可能页面改版）",
                    prepared.music_queries.join(" / ")
                )
            })?,
    };
    // 选中的歌可能来自先前的查询，重新搜一次确保列表里能定位到它再悬停点「使用」。
    search_music(page, &candidate.query).await?;
    let pick = MusicPick::from(&candidate);
    apply_music_pick(page, &pick).await?;
    Ok(pick)
}

async fn verify_form(
    page: &Page,
    prepared: &PreparedPlan,
    music: Option<&MusicPick>,
) -> Result<(), String> {
    let plan = &prepared.plan;
    let state = eval_json(page, FORM_READBACK_JS).await;
    let got_title = state["title"].as_str().unwrap_or_default();
    if state["title_found"].as_bool() != Some(true) || got_title != plan.title {
        return Err(format!(
            "标题回读不一致：期望「{}」，实际「{got_title}」",
            plan.title
        ));
    }
    let got_summary = state["summary"].as_str().unwrap_or_default();
    if (state["summary_found"].as_bool() == Some(true) || !plan.summary.is_empty())
        && got_summary != plan.summary
    {
        return Err(format!(
            "摘要回读不一致：期望「{}」，实际「{got_summary}」",
            plan.summary
        ));
    }
    let imgs = state["imgs"].as_u64().unwrap_or(0) as usize;
    if state["token"].as_bool() == Some(true) || imgs != prepared.images.len() {
        return Err(format!(
            "正文图片核对失败：期望 {} 张且无占位残留，实际 {imgs} 张（占位={}）",
            prepared.images.len(),
            state["token"]
        ));
    }
    if prepared.cover_path.is_some() && state["has_edit_cover"].as_bool() != Some(true) {
        return Err("封面核对失败：页面没有出现「编辑封面」（封面上传可能未生效）".to_owned());
    }
    if prepared.head_path.is_some() && state["has_head_placeholder"].as_bool() == Some(true) {
        return Err("文章头图核对失败：页面仍显示「点击上传图片」占位".to_owned());
    }
    let topics = state["topics"].as_str().unwrap_or_default();
    for tag in &plan.tags {
        if !topic_selected_has(topics, tag) {
            return Err(format!(
                "话题核对失败：已选列表里没有 #{}（当前：{}）",
                tag,
                truncate_chars(&topics.replace('\n', " "), 80)
            ));
        }
    }
    if let Some(pick) = music {
        let body = crate::douyin_publish::body_text(page).await;
        let placeholder = body.contains("点击添加合适作品风格音乐");
        if state["music_edit"].as_bool() != Some(true) || !body.contains(&pick.name) || placeholder
        {
            return Err(format!(
                "配乐核对失败：页面未显示已选配乐《{}》（修改音乐={}，占位仍在={placeholder}）",
                pick.name, state["music_edit"]
            ));
        }
    }
    Ok(())
}

async fn fill_form(page: &Page, prepared: &PreparedPlan) -> Result<Option<MusicPick>, String> {
    let plan = &prepared.plan;
    let _ = eval_str(page, FILE_HOOK_JS).await;
    let result = eval_str(page, &set_input_value_js("请输入文章标题", &plan.title)).await;
    if result != "ok" {
        return Err(format!("写入标题失败：{result}"));
    }
    cdp::sleep_ms(300).await;
    if !plan.summary.is_empty() {
        let result = eval_str(page, &set_input_value_js("添加内容摘要", &plan.summary)).await;
        if result != "ok" {
            return Err(format!("写入摘要失败：{result}"));
        }
        cdp::sleep_ms(300).await;
    }
    set_body_html(page, &prepared.html).await?;
    for (index, path) in prepared.images.iter().enumerate() {
        let token = image_token(index + 1);
        insert_body_image(page, index + 1, &token, path).await?;
    }
    if let Some(cover) = &prepared.cover_path {
        upload_cover(page, cover).await?;
    }
    if let Some(head) = &prepared.head_path {
        upload_head(page, head).await?;
    }
    for tag in &plan.tags {
        add_topic(page, tag).await?;
    }
    let music = if prepared.music_mode == MusicChoice::None {
        None
    } else {
        Some(select_music(page, prepared).await?)
    };
    verify_form(page, prepared, music.as_ref()).await?;
    Ok(music)
}

// ── 浏览器流程：发布与证据 ───────────────────────────────────────────────────

async fn click_publish_button(page: &Page, timeout_ms: u64) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let state = eval_json(page, PUBLISH_BUTTON_POINT_JS).await;
        if let Some(point) = point_of(&state) {
            page.click(point)
                .await
                .map_err(|e| format!("点击「发布」按钮失败：{e}"))?;
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "等待可见的「发布」主按钮超时（{timeout_ms}ms）；页面片段：{}",
                body_snippet(page, 160).await
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

fn evidence_dir(opts: &DouyinArticleOptions) -> PathBuf {
    opts.article
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("publish-log")
        .join("douyin-article")
}

async fn write_evidence(
    page: &Page,
    opts: &DouyinArticleOptions,
    plan: &DouyinArticlePlan,
    urls: (&str, &str),
    state: &str,
    music: Option<&MusicPick>,
) -> Result<PathBuf, String> {
    let dir = evidence_dir(opts);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("创建证据目录失败（{}）：{e}", dir.display()))?;
    let png = dir.join(format!("{}.png", plan.slug));
    cdp::shot(page, &png).await;
    let state_json = serde_json::json!({
        "schema_version": SCHEMA_VERSION,
        "article": plan.article,
        "slug": plan.slug,
        "title": plan.title,
        "title_units": plan.title_units,
        "summary": plan.summary,
        "summary_units": plan.summary_units,
        "tags": plan.tags,
        "body_chars": plan.body_chars,
        "body_images": plan.body_images,
        "cover": plan.cover,
        "head_image": plan.head_image,
        "music": plan.music,
        "music_pick": music,
        "url_before": urls.0,
        "url_after": urls.1,
        "state": state,
        "screenshot": png.display().to_string(),
    });
    let raw = serde_json::to_string_pretty(&state_json).map_err(|e| e.to_string())?;
    let state_path = dir.join(format!("{}.state.json", plan.slug));
    std::fs::write(&state_path, raw)
        .map_err(|e| format!("写文章证据状态失败（{}）：{e}", state_path.display()))?;
    Ok(png)
}

async fn with_failure_shot(
    page: &Page,
    opts: &DouyinArticleOptions,
    plan: &DouyinArticlePlan,
    error: &str,
) -> String {
    let failed = evidence_dir(opts).join(format!("{}.failed.png", plan.slug));
    if let Some(parent) = failed.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    cdp::shot(page, &failed).await;
    format!("{error}；现场截图：{}", failed.display())
}

async fn publish_and_verify(
    page: &Page,
    opts: &DouyinArticleOptions,
    plan: &DouyinArticlePlan,
    music: Option<&MusicPick>,
) -> Result<DouyinArticleReceipt, String> {
    let url_before = current_url(page).await;
    if let Err(error) = click_publish_button(page, 20_000).await {
        return Err(with_failure_shot(page, opts, plan, &error).await);
    }
    cdp::sleep_ms(2_000).await;
    // 二次确认弹窗（若出现）；没出现不算错。
    let _ = click_text_any(page, &["确认发布", "确定发布"], 3_000).await;
    if let Err(error) = crate::douyin_publish::wait_for_manual_verification(page).await {
        return Err(with_failure_shot(page, opts, plan, &error).await);
    }
    cdp::sleep_ms(5_000).await;
    let url_after = current_url(page).await;
    let _ = page.goto(CONTENT_MANAGE_URL).await;
    cdp::sleep_ms(5_000).await;
    let body = crate::douyin_publish::body_text(page).await;
    let state = if current_url(page).await.contains("content/manage") {
        crate::douyin_publish::classify_verification(&plan.title, &body)
    } else {
        "unverified".to_owned()
    };
    let screenshot =
        write_evidence(page, opts, plan, (&url_before, &url_after), &state, music).await?;
    Ok(DouyinArticleReceipt {
        title: plan.title.clone(),
        url_before,
        url_after,
        screenshot,
        state,
        music: music.cloned(),
    })
}

async fn run_browser_flow(
    opts: &DouyinArticleOptions,
    prepared: &PreparedPlan,
) -> Result<DouyinArticleReceipt, String> {
    let (browser, page) = open_article_page(opts).await?;
    let _keep_browser = browser;
    let music = match fill_form(&page, prepared).await {
        Ok(music) => music,
        Err(error) => return Err(with_failure_shot(&page, opts, &prepared.plan, &error).await),
    };
    let url = current_url(&page).await;
    if !opts.confirm_publish {
        let screenshot = write_evidence(
            &page,
            opts,
            &prepared.plan,
            (&url, &url),
            "filled",
            music.as_ref(),
        )
        .await?;
        return Ok(DouyinArticleReceipt {
            title: prepared.plan.title.clone(),
            url_before: url.clone(),
            url_after: url,
            screenshot,
            state: "filled".to_owned(),
            music,
        });
    }
    publish_and_verify(&page, opts, &prepared.plan, music.as_ref()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "moonpub-douyin-article-test-{tag}-{}-{seq}",
            std::process::id()
        ));
        fresh_temp_dir(&dir)
    }

    /// pid 会被操作系统复用，而不少旧测试不清理临时目录：只 `create_dir_all` 会把
    /// 上一轮同 pid+seq 写下的 `<stem>.cover.png` 留进来，让 `cover.is_none()` 偶发失败。
    fn fresh_temp_dir(dir: &Path) -> PathBuf {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).expect("create temp dir");
        dir.to_path_buf()
    }

    fn temp_article(tag: &str, name: &str, content: &str) -> (PathBuf, PathBuf) {
        let dir = temp_dir(tag);
        let path = dir.join(name);
        std::fs::write(&path, content).expect("write temp article");
        (dir, path)
    }

    #[test]
    fn temp_dir_removes_stale_files_from_reused_pid_and_seq() {
        let root = std::env::temp_dir().join(format!(
            "moonpub-douyin-article-test-stale-unit-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("demo.cover.png"), b"stale-cover").unwrap();
        let dir = fresh_temp_dir(&root);
        assert_eq!(dir, root);
        assert!(
            !dir.join("demo.cover.png").exists(),
            "复用 pid+seq 的旧目录里的封面残留必须先清掉"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    fn opts(article: PathBuf) -> DouyinArticleOptions {
        DouyinArticleOptions {
            article,
            title: None,
            summary: None,
            tags: None,
            cover: None,
            head_image: None,
            music: None,
            execute: false,
            confirm_publish: false,
            headed: false,
        }
    }

    fn music_candidate(
        order: usize,
        name: &str,
        author: &str,
        duration: &str,
        usage: &str,
        query: &str,
    ) -> MusicCandidate {
        MusicCandidate {
            name: name.to_owned(),
            author: author.to_owned(),
            duration: duration.to_owned(),
            usage: usage.to_owned(),
            query: query.to_owned(),
            order,
            usage_count: parse_usage_count(usage),
            duration_secs: parse_duration_secs(duration),
        }
    }

    #[test]
    fn parse_tags_dedupes_and_drops_hashes() {
        let tags = parse_tags(Some("#AI编程, Rust，#形式化验证 Rust;  #AI编程"), &[]);
        assert_eq!(tags, vec!["AI编程", "Rust", "形式化验证"]);
        let from_front = parse_tags(None, &["AI".into(), "#形式化验证".into(), "AI".into()]);
        assert_eq!(from_front, vec!["AI", "形式化验证"]);
    }

    #[test]
    fn text_units_counts_utf16() {
        assert_eq!(text_units(""), 0);
        assert_eq!(text_units("abc"), 3);
        assert_eq!(text_units("中文"), 2);
        // 非 BMP 字符按 UTF-16 计 2 单位（抖音计数口径未知时的保守上界）。
        assert_eq!(text_units("a😀"), 3);
    }

    #[test]
    fn render_inline_handles_bold_code_urls_and_html() {
        assert_eq!(
            render_inline("**粗** `code` <https://a.com/?x=1&y=2> & <x>"),
            "<strong>粗</strong> code https://a.com/?x=1&amp;y=2 &amp; &lt;x&gt;"
        );
        assert_eq!(render_inline("**未闭合"), "<strong>未闭合</strong>");
        assert_eq!(render_inline("普通 a > b"), "普通 a &gt; b");
    }

    #[test]
    fn image_path_of_takes_last_bracket_pair() {
        assert_eq!(image_path_of("![卡片](cards/01.png)"), "cards/01.png");
        assert_eq!(image_path_of("![a]b](x/y z.png)"), "x/y z.png");
    }

    #[test]
    fn parse_blocks_and_render_body_handles_directives_lists_code_and_images() {
        let (dir, _) = temp_article("render", "demo.md", "");
        std::fs::create_dir_all(dir.join("cards")).unwrap();
        std::fs::write(dir.join("cards/01.png"), b"png").unwrap();
        let md = concat!(
            "## 标题\n\n",
            ":::intro\n第一段。\n\n第二段。\n:::\n\n",
            ":::callout\n金句。\n:::\n\n",
            ":::key-points\n- 一\n- 二\n:::\n\n",
            ":::compact-links\n- <https://a.com>\n:::\n\n",
            "---\n\n",
            "```rust\nif a < b { }\n```\n\n",
            "![卡片](cards/01.png)\n\n",
            "结尾 **粗体**。\n"
        );
        let body = render_body(md, &dir, "demo").expect("render body");
        assert_eq!(
            body.html,
            concat!(
                "<h2>标题</h2>",
                "<blockquote><p>第一段。</p><p>第二段。</p></blockquote>",
                "<blockquote><p>金句。</p></blockquote>",
                "<p><strong>划重点</strong></p>",
                "<ul><li>一</li><li>二</li></ul>",
                "<ul><li>https://a.com</li></ul>",
                "<p>if a &lt; b { }</p>",
                "<p>【MOONPUB_IMG_1】</p>",
                "<p>结尾 <strong>粗体</strong>。</p>"
            )
        );
        assert_eq!(body.images.len(), 1);
        assert_eq!(body.images[0], canonical(&dir.join("cards/01.png")));
        assert!(body.chars > 0);
    }

    #[test]
    fn resolve_body_image_falls_back_to_cards_and_ready_dirs() {
        let root = temp_dir("images");
        let published = root.join("published");
        let ready = root.join("ready");
        std::fs::create_dir_all(published.join("demo.cards")).unwrap();
        std::fs::create_dir_all(ready.join("demo.cards")).unwrap();
        std::fs::write(published.join("demo.cards/02.png"), b"a").unwrap();
        std::fs::write(ready.join("demo.cards/03.png"), b"b").unwrap();

        // 文章目录下 {stem}.cards/<文件名> 回退。
        let found = resolve_body_image("missing/02.png", &published, "demo").unwrap();
        assert_eq!(found, canonical(&published.join("demo.cards/02.png")));
        // 上级 ready/ 里 {stem}.cards/<文件名> 回退（卡片生成在 ready、文章在 published）。
        let found = resolve_body_image("demo.cards/03.png", &published, "demo").unwrap();
        assert_eq!(found, canonical(&ready.join("demo.cards/03.png")));
        // 找不到时报错列出查找路径。
        let err = resolve_body_image("missing/nope.png", &published, "demo").unwrap_err();
        assert!(
            err.contains("missing/nope.png") && err.contains("已查找"),
            "{err}"
        );
    }

    #[test]
    fn build_plan_uses_frontmatter_and_warns_when_cover_missing() {
        let (dir, article) = temp_article(
            "plan",
            "demo.md",
            "---\ntitle: \"短标题\"\ndigest: \"二十字以内摘要\"\ntags: [AI, Rust]\n---\n正文一段。\n",
        );
        let prepared = build_plan(&opts(article.clone())).expect("plan");
        assert_eq!(prepared.plan.title, "短标题");
        assert_eq!(prepared.plan.title_units, 3);
        assert_eq!(prepared.plan.summary, "二十字以内摘要");
        assert_eq!(prepared.plan.tags, vec!["AI", "Rust"]);
        assert_eq!(prepared.plan.body_images, 0);
        assert_eq!(prepared.plan.body_chars, 5);
        assert!(prepared.plan.cover.is_none());
        assert!(prepared.warnings.iter().any(|w| w.contains("未找到封面图")));
        assert!(prepared.html.contains("<p>正文一段。</p>"));

        // 预演可无封面；--execute 必须要有封面。
        std::fs::write(dir.join("demo.cover.png"), b"png").unwrap();
        let with_cover = build_plan(&opts(article.clone())).expect("plan with cover");
        assert!(with_cover.plan.cover.is_some());
        let mut exec = opts(article);
        exec.execute = true;
        assert!(build_plan(&exec).is_ok());
    }

    #[test]
    fn build_plan_rescans_copy_and_gates_execute() {
        let (_dir, article) = temp_article(
            "risk",
            "demo.md",
            "---\ntitle: \"最佳方案\"\ndigest: \"行业第一的摘要\"\ntags: [AI, 顶级工具]\n---\n正文提到独家玩法。\n\n```rust\n// 第一版，最佳\n```\n",
        );
        let prepared = build_plan(&opts(article)).expect("plan");
        assert_eq!(
            prepared.plan.copy_risk_high,
            vec![
                DouyinArticleCopyRiskFinding {
                    word: "最佳".to_owned(),
                    origin: "title".to_owned(),
                },
                DouyinArticleCopyRiskFinding {
                    word: "第一".to_owned(),
                    origin: "summary".to_owned(),
                },
                DouyinArticleCopyRiskFinding {
                    word: "独家".to_owned(),
                    origin: "body:L1".to_owned(),
                },
                DouyinArticleCopyRiskFinding {
                    word: "顶级".to_owned(),
                    origin: "tags".to_owned(),
                },
            ],
            "标题 / 摘要 / 话题 / 正文都要扫，围栏代码里的不算：{:?}",
            prepared.plan.copy_risk_high
        );
        assert!(
            prepared
                .warnings
                .iter()
                .any(|w| w.contains("广告法高危词命中") && w.contains("最佳@title")),
            "预演要提示命中：{:?}",
            prepared.warnings
        );
        let err = execute_copy_risk_gate(&prepared.plan).unwrap_err();
        assert!(
            err.contains("最佳@title") && err.contains("独家@body:L1"),
            "拒绝信息要列出命中：{err}"
        );

        // 干净文案放行；notice 级（最好）不进硬拒名单。
        let (_clean_dir, clean) = temp_article(
            "risk-clean",
            "demo.md",
            "---\ntitle: \"干净标题\"\ndigest: \"干净摘要\"\ntags: [AI]\n---\n最好用的工具评测。\n",
        );
        let prepared = build_plan(&opts(clean)).expect("clean plan");
        assert!(prepared.plan.copy_risk_high.is_empty());
        assert!(
            execute_copy_risk_gate(&prepared.plan).is_ok(),
            "notice 级只警告不拒"
        );
        assert!(
            !prepared
                .warnings
                .iter()
                .any(|w| w.contains("广告法高危词命中")),
            "无高危命中就不该加警告：{:?}",
            prepared.warnings
        );
    }

    #[test]
    fn frontmatter_ai_declaration_warns_on_preview_and_refuses_execute_before_browser() {
        let (dir, article) = temp_article(
            "ai",
            "demo.md",
            "---\ntitle: \"短标题\"\ndigest: \"二十字以内摘要\"\nai_generated: true\n---\n正文一段。\n",
        );
        let prepared = build_plan(&opts(article.clone())).expect("plan");
        assert!(prepared.ai_generated, "frontmatter 声明应进入门禁");
        assert!(
            prepared
                .warnings
                .iter()
                .any(|w| w.contains("AI 生成内容") && w.contains("--execute")),
            "预演要提示 AI 声明：{:?}",
            prepared.warnings
        );
        let report =
            run_douyin_article(&opts(article.clone())).expect("preview must still succeed");
        assert!(report.passed);
        assert!(report.ai_generated);
        let json = serde_json::to_value(&report).expect("report serializes");
        assert_eq!(json["ai_generated"], true);

        let mut run = opts(article);
        run.execute = true;
        std::fs::write(dir.join("demo.cover.png"), b"png").unwrap();
        let err = run_douyin_article(&run).expect_err("declared AI content must refuse --execute");
        assert!(
            matches!(&err, DouyinArticleError::Preflight(message)
                if message.contains("AI 生成内容") && message.contains("--execute")),
            "{err:?}"
        );
        assert!(execute_ai_declaration_gate(false).is_ok());
        assert!(article_ai_generated_warning(false).is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn ai_refusal_takes_precedence_over_copy_risk_refusal() {
        let (dir, article) = temp_article(
            "ai-risky",
            "demo.md",
            "---\ntitle: \"最佳方案\"\nai_generated: true\n---\n正文一段。\n",
        );
        let mut run = opts(article);
        run.execute = true;
        std::fs::write(dir.join("demo.cover.png"), b"png").unwrap();
        let err = run_douyin_article(&run).expect_err("both gates hit");
        assert!(
            matches!(&err, DouyinArticleError::Preflight(message)
                if message.contains("AI 生成内容") && !message.contains("广告法")),
            "{err:?}"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn diversion_hits_warn_on_preview_and_refuse_execute_before_browser() {
        let (dir, article) = temp_article(
            "diversion",
            "demo.md",
            "---\ntitle: \"资料包\"\ndigest: \"想要私聊我\"\ntags: [工具, 加微信]\n---\n见 github.com/demo 与正文详情。\n",
        );
        std::fs::write(dir.join("demo.cover.png"), b"png").unwrap();
        let report = run_douyin_article(&opts(article.clone())).expect("preview must not refuse");
        assert!(report.passed);
        assert_eq!(
            report.plan.diversion_hits,
            vec![
                DouyinArticleDiversionFinding {
                    word: "私聊".to_owned(),
                    origin: "summary".to_owned(),
                },
                DouyinArticleDiversionFinding {
                    word: "站外域名（github.com）".to_owned(),
                    origin: "body".to_owned(),
                },
                DouyinArticleDiversionFinding {
                    word: "加微信".to_owned(),
                    origin: "tags".to_owned(),
                },
            ]
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("站外导流") && w.contains("--execute")),
            "{:?}",
            report.warnings
        );
        let json = serde_json::to_value(&report).expect("report serializes");
        assert_eq!(
            json["plan"]["diversion_hits"].as_array().map(Vec::len),
            Some(3)
        );

        let mut run = opts(article);
        run.execute = true;
        let err = run_douyin_article(&run).expect_err("diversion hits must refuse --execute");
        assert!(
            matches!(&err, DouyinArticleError::Preflight(message)
                if message.contains("站外导流") && message.contains("拒绝 --execute") && message.contains("私聊@summary")),
            "{err:?}"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn copy_risk_refusal_takes_precedence_over_diversion_refusal() {
        let (dir, article) = temp_article(
            "diversion-risk",
            "demo.md",
            "---\ntitle: \"最佳方案\"\n---\n全网第一的教程，想拿请私聊我。\n",
        );
        let mut run = opts(article);
        run.execute = true;
        std::fs::write(dir.join("demo.cover.png"), b"png").unwrap();
        let err = run_douyin_article(&run).expect_err("both gates hit");
        assert!(
            matches!(&err, DouyinArticleError::Preflight(message)
                if message.contains("广告法") && !message.contains("站外导流")),
            "{err:?}"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn build_plan_enforces_platform_limits() {
        let (_dir, article) =
            temp_article("limits", "demo.md", "---\ntitle: \"短标题\"\n---\n正文。\n");
        let mut long_title = opts(article.clone());
        long_title.title = Some("一".repeat(31));
        let err = build_plan(&long_title).unwrap_err();
        assert!(matches!(err, DouyinArticleError::Preflight(_)));
        assert!(err.to_string().contains("超过上限 30"), "{err}");

        let mut long_summary = opts(article.clone());
        long_summary.summary = Some("a".repeat(31));
        let err = build_plan(&long_summary).unwrap_err();
        assert!(err.to_string().contains("摘要") && err.to_string().contains("超过上限 30"));

        let mut too_many_tags = opts(article.clone());
        too_many_tags.tags = Some("a,b,c,d,e,f".to_owned());
        let err = build_plan(&too_many_tags).unwrap_err();
        assert!(err.to_string().contains("超过抖音上限 5"));

        let mut exec_no_cover = opts(article);
        exec_no_cover.execute = true;
        let err = build_plan(&exec_no_cover).unwrap_err();
        assert!(err.to_string().contains("缺少封面图"), "{err}");

        let mut confirm_only = opts(PathBuf::from("/nonexistent/x.md"));
        confirm_only.confirm_publish = true;
        let err = build_plan(&confirm_only).unwrap_err();
        assert!(err.to_string().contains("需要同时给 --execute"));

        let err = build_plan(&opts(PathBuf::from("/nonexistent/x.md"))).unwrap_err();
        assert!(err.to_string().contains("读取文章失败"));
    }

    #[test]
    fn neutral_receipt_never_claims_published() {
        let receipt = |state: &str| DouyinArticleReceipt {
            title: "测试标题".to_owned(),
            url_before: "https://creator.douyin.com/creator-micro/content/post/article".to_owned(),
            url_after: "https://creator.douyin.com/creator-micro/content/manage".to_owned(),
            screenshot: PathBuf::from("/tmp/shot.png"),
            state: state.to_owned(),
            music: None,
        };
        let filled = receipt("filled").neutral();
        assert_eq!(filled.platform, "douyin");
        assert_eq!(filled.execution, Execution::PackageReady);
        assert!(filled.url.is_none());
        assert!(filled.detail.contains("停在发布前"));
        assert!(filled.detail.contains("/tmp/shot.png"));
        let with_music = DouyinArticleReceipt {
            music: Some(MusicPick {
                name: "安静思考 钢琴曲".to_owned(),
                author: "龙小彤".to_owned(),
                duration: "02:00".to_owned(),
                usage: "260.2万人使用".to_owned(),
                query: "专注 思考 钢琴曲".to_owned(),
            }),
            ..DouyinArticleReceipt {
                title: "测试标题".to_owned(),
                url_before: String::new(),
                url_after: String::new(),
                screenshot: PathBuf::from("/tmp/shot.png"),
                state: "filled".to_owned(),
                music: None,
            }
        }
        .neutral();
        assert!(with_music.detail.contains("配乐《安静思考 钢琴曲》"));
        for state in ["published", "reviewing", "unverified", "rejected"] {
            let neutral = receipt(state).neutral();
            assert_ne!(neutral.execution, Execution::Published);
            assert_eq!(neutral.execution, Execution::PackageReady);
            assert!(neutral.detail.contains("非平台公开证据"));
            assert!(neutral.detail.contains(state));
        }
        let empty = receipt("").neutral();
        assert_eq!(empty.execution, Execution::Previewed);
    }

    #[test]
    fn report_text_states_preview_and_filled_modes() {
        let (_dir, article) =
            temp_article("report", "demo.md", "---\ntitle: \"短标题\"\n---\n正文。\n");
        let prepared = build_plan(&opts(article)).expect("plan");
        let preview = report_from(
            &opts(PathBuf::from("demo.md")),
            &prepared,
            None,
            prepared.warnings.clone(),
            true,
        );
        let text = report_text(&preview);
        assert!(text.contains("预演（未打开浏览器、未联网）"), "{text}");
        assert!(text.contains("未执行（预演）"));
        assert!(text.contains("RISK"));
        assert!(text.contains("正文：3 / 20000 字符，含 0 张图片"));
        assert!(text.contains("配乐：自动选曲"), "{text}");

        let executed = report_from(
            &DouyinArticleOptions {
                execute: true,
                ..opts(PathBuf::from("demo.md"))
            },
            &prepared,
            Some(DouyinArticleReceipt {
                title: "短标题".to_owned(),
                url_before: String::new(),
                url_after: String::new(),
                screenshot: PathBuf::from("/tmp/shot.png"),
                state: "filled".to_owned(),
                music: Some(MusicPick {
                    name: "安静思考 钢琴曲".to_owned(),
                    author: "龙小彤".to_owned(),
                    duration: "02:00".to_owned(),
                    usage: "260.2万人使用".to_owned(),
                    query: "专注 思考 钢琴曲".to_owned(),
                }),
            }),
            vec![],
            true,
        );
        let text = report_text(&executed);
        assert!(text.contains("执行（--execute）"));
        assert!(text.contains("停在发布前"), "{text}");
        assert!(
            text.contains("已选配乐：《安静思考 钢琴曲》 - 龙小彤（02:00，260.2万人使用；搜索「专注 思考 钢琴曲」）"),
            "{text}"
        );
    }

    #[test]
    fn normalize_music_handles_auto_none_and_keyword() {
        assert_eq!(normalize_music(None).unwrap(), MusicChoice::Auto);
        assert_eq!(normalize_music(Some("auto")).unwrap(), MusicChoice::Auto);
        assert_eq!(normalize_music(Some("自动")).unwrap(), MusicChoice::Auto);
        for raw in ["none", "off", "NO", "关闭", "不添加"] {
            assert_eq!(
                normalize_music(Some(raw)).unwrap(),
                MusicChoice::None,
                "{raw}"
            );
        }
        assert_eq!(
            normalize_music(Some(" 治愈 钢琴曲 ")).unwrap(),
            MusicChoice::Query("治愈 钢琴曲".to_owned())
        );
        let err = normalize_music(Some("   ")).unwrap_err();
        assert!(err.to_string().contains("--music 需要关键词、auto 或 none"));
    }

    #[test]
    fn parse_usage_and_duration_handles_douyin_formats() {
        assert_eq!(parse_usage_count("260.2万人使用"), 2_602_000);
        assert_eq!(parse_usage_count("282.5万人使用"), 2_825_000);
        assert_eq!(parse_usage_count("2246人使用"), 2246);
        assert_eq!(parse_usage_count("1.2亿人使用"), 120_000_000);
        assert_eq!(parse_usage_count(""), 0);
        assert_eq!(parse_duration_secs("02:00"), Some(120));
        assert_eq!(parse_duration_secs("01:47"), Some(107));
        assert_eq!(parse_duration_secs("1:02:03"), Some(3723));
        assert_eq!(parse_duration_secs("bad"), None);
    }

    #[test]
    fn auto_music_queries_follow_article_theme() {
        let (tech_queries, tech_bonus) = auto_music_queries("AI写代码太快之后数学证明突然值钱了");
        assert!(tech_queries.contains(&"专注 思考 钢琴曲".to_owned()));
        assert!(tech_queries.contains(&"科技感 纯音乐".to_owned()));
        assert!(tech_bonus.contains(&"思考".to_owned()));

        let (reading_queries, _) = auto_music_queries("一篇关于读书笔记和历史文化的文章");
        assert!(reading_queries.contains(&"安静思考读书".to_owned()));

        let (life_queries, life_bonus) = auto_music_queries("生活随笔：治愈与温暖日常");
        assert!(life_queries.contains(&"治愈 钢琴曲".to_owned()));
        assert!(life_bonus.contains(&"治愈".to_owned()));

        let (default_queries, _) = auto_music_queries("zzzz");
        assert_eq!(default_queries.len(), DEFAULT_MUSIC_QUERIES.len());
    }

    #[test]
    fn pick_best_music_prefers_popular_calm_songs_and_filters_excluded() {
        let bonus = vec!["思考".to_owned(), "科技".to_owned()];
        let pool = vec![
            music_candidate(
                0,
                "动感科技",
                "Kasol",
                "02:00",
                "500万人使用",
                "专注 思考 钢琴曲",
            ),
            music_candidate(
                1,
                "因为专注所以专业",
                "某作者",
                "01:20",
                "989.3万人使用",
                "专注 思考 钢琴曲",
            ),
            music_candidate(
                2,
                "安静思考 钢琴曲",
                "龙小彤",
                "02:00",
                "260.2万人使用",
                "专注 思考 钢琴曲",
            ),
            music_candidate(
                3,
                "科技感BGM",
                "某作者",
                "00:45",
                "2246人使用",
                "专注 思考 钢琴曲",
            ),
            music_candidate(
                4,
                "安静思考 钢琴曲（剪辑版）",
                "龙小彤",
                "00:20",
                "260.2万人使用",
                "专注 思考 钢琴曲",
            ),
        ];
        let pick = pick_best_music(&pool, &bonus).expect("pick");
        assert_eq!(pick.name, "安静思考 钢琴曲");
        assert_eq!(pick.author, "龙小彤");
        assert_eq!(pick.usage_count, 2_602_000);

        // 全部是动感/节奏类时宁可不选，也不把不适合阅读的歌塞给文章。
        let excluded = vec![
            music_candidate(0, "动感DJ舞曲", "x", "02:00", "500万人使用", "q"),
            music_candidate(1, "节奏卡点战歌", "y", "02:00", "500万人使用", "q"),
        ];
        assert!(pick_best_music(&excluded, &bonus).is_none());
    }

    #[test]
    fn build_plan_defaults_to_auto_music_and_respects_cli_modes() {
        let (_dir, article) = temp_article(
            "music-plan",
            "demo.md",
            "---\ntitle: \"AI写代码太快\"\n---\n数学证明突然值钱了。\n",
        );
        let prepared = build_plan(&opts(article.clone())).expect("plan");
        assert_eq!(prepared.plan.music, "auto");
        assert_eq!(prepared.music_mode, MusicChoice::Auto);
        assert!(!prepared.music_queries.is_empty());

        let mut none = opts(article.clone());
        none.music = Some("none".to_owned());
        let prepared = build_plan(&none).expect("plan none");
        assert_eq!(prepared.plan.music, "none");
        assert_eq!(prepared.music_mode, MusicChoice::None);
        assert!(prepared.music_queries.is_empty());

        let mut query = opts(article);
        query.music = Some("治愈 钢琴曲".to_owned());
        let prepared = build_plan(&query).expect("plan query");
        assert_eq!(prepared.plan.music, "治愈 钢琴曲");
        assert_eq!(
            prepared.music_mode,
            MusicChoice::Query("治愈 钢琴曲".to_owned())
        );
        assert!(!prepared.music_queries.is_empty());
    }

    #[test]
    fn topic_selected_has_matches_exact_hashtag_tokens() {
        let selected = "#AI\n1/5\n修改话题";
        assert!(topic_selected_has(selected, "AI"));
        assert!(!topic_selected_has(selected, "A"));
        assert!(!topic_selected_has("#AI编程\n1/5", "AI"));
        assert!(topic_selected_has("#AI #Rust\n2/5", "Rust"));
    }
}
