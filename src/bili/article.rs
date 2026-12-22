//! B 站专栏文章（长文）投稿。
//!
//! 动态只放得下 9 张图和一小段话；读书随笔这种完整长文该走专栏。
//! 这里复用 B 站网页端自己的写接口：先存草稿拿 `aid`，再用它提交审核。
//! 两个接口都要登录态里的 `bili_jct` 当 csrf，且 **默认 dry-run**——
//! 专栏发布后不能在线编辑，手滑一次就得删稿重投。
//!
//! 内容侧只做一件事：把公众号风格的 Markdown 转成朴素 HTML——二级/三级标题、
//! 引用、`:::intro` / `:::callout` / `:::pull-quote` → blockquote、`:::key-points`
//! → 「划重点」+ 列表、无序列表、围栏代码块、行内代码、`<url>` 自动链接。
//! `:::` 围栏行本身不写进正文，图片行整行跳过（本命令不上传图片）并在预演里报张数；
//! 公众号那套 inline 样式、二维码、关注引导都不属于专栏正文，不要带过去。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::AppError;

use super::auth::BiliAccount;
use super::client::{BiliClient, unwrap_envelope};
use super::image_post;

/// 草稿保存与发布接口（B 站创作中心网页自己在用的路径）。
const DRAFT_PATH: &str = "/x/article/creative/draft/addupdate";
const SUBMIT_PATH: &str = "/x/article/creative/article/submit";
/// 创作中心接口要这个 Referer；用首页 Referer 会拿到与原因无关的错误码。
const REFERER: &str = "https://member.bilibili.com/";

/// 标题上限（平台口径：40 字）。
pub(crate) const MAX_TITLE_CHARS: usize = 40;
/// 正文字数下限，低于它平台会拒。
pub(crate) const MIN_BODY_CHARS: usize = 200;
/// 正文字数上限。
pub(crate) const MAX_BODY_CHARS: usize = 20_000;

/// 一次专栏投稿的输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArticlePlan {
    pub title: String,
    pub file: PathBuf,
    /// 分类 ID；由 `category` 字段传递。`tid` 是卡片模板（4=自定义单图卡，5=默认单图，3=三图），不是分类。
    pub category: String,
    /// 封面图片：先传到 B 站 CDN，再同时写进 `banner_url`（头图）与
    /// `image_urls` / `origin_image_urls`（单图卡封面，线上卡片实际展示它）。
    /// 不传时平台走 `tid=5` 生成一张默认 banner（不是真正的封面）。
    pub cover: Option<PathBuf>,
    /// 只存草稿，不提交审核。专栏不可编辑，这是安全的落点。
    pub draft_only: bool,
    pub execute: bool,
    /// 关联文章路径，供统一台账人工入账时引用。
    pub article: Option<PathBuf>,
}

/// 转换后的正文与可见字数。
#[derive(Debug)]
pub struct ArticleBody {
    pub html: String,
    pub chars: usize,
    /// 正文里被跳过的图片行数（本命令不上传图片，和 xhs-longform 的清洗口径一致）。
    pub removed_images: usize,
}

fn api_error(code: i64, message: String) -> AppError {
    AppError::BiliApi {
        code,
        message,
        voucher: false,
    }
}

/// 读源文件并做转换；预演与执行走同一个函数，预演报的错就是真跑会报的错。
pub fn prepare(plan: &ArticlePlan) -> Result<ArticleBody, AppError> {
    let title_chars = plan.title.chars().count();
    if title_chars == 0 || title_chars > MAX_TITLE_CHARS {
        return Err(api_error(
            0,
            format!(
                "title is {title_chars} characters; B 站专栏要求 1..={MAX_TITLE_CHARS}，不替你截断"
            ),
        ));
    }
    let raw = std::fs::read_to_string(&plan.file)
        .map_err(|source| api_error(0, format!("cannot read {}: {source}", plan.file.display())))?;
    let md = strip_frontmatter(&raw);
    let chars = visible_chars(md);
    if !(MIN_BODY_CHARS..=MAX_BODY_CHARS).contains(&chars) {
        return Err(api_error(
            0,
            format!(
                "body is {chars} visible characters; B 站专栏要求 {MIN_BODY_CHARS}..={MAX_BODY_CHARS}；不替你截断"
            ),
        ));
    }
    let (html, removed_images) = render_markdown(md);
    if let Some(cover) = &plan.cover {
        image_post::inspect_article_cover(cover)?;
    }
    Ok(ArticleBody {
        html,
        chars,
        removed_images,
    })
}

/// 去掉开头的 `---` frontmatter；正文里若真有分隔线不动它。
fn strip_frontmatter(raw: &str) -> &str {
    let Some(rest) = raw.strip_prefix("---") else {
        return raw;
    };
    let rest = rest
        .strip_prefix('\n')
        .or_else(|| rest.strip_prefix("\r\n"))
        .unwrap_or(rest);
    let mut offset = raw.len() - rest.len();
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\n', '\r']) == "---" {
            return &raw[offset + line.len()..];
        }
        offset += line.len();
    }
    raw
}

/// 统计可见字数：去掉 Markdown 标记与 frontmatter，中文标点照算。
pub(crate) fn visible_chars(md: &str) -> usize {
    let mut out = String::new();
    for line in md.lines() {
        let line = line.trim_start();
        let line = line.strip_prefix("## ").unwrap_or(line);
        let line = line.strip_prefix("> ").unwrap_or(line);
        for ch in line.chars() {
            if ch != '*' && ch != '#' && ch != '`' {
                out.push(ch);
            }
        }
    }
    out.chars().filter(|ch| !ch.is_whitespace()).count()
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// 行内文本：转义 HTML，并把 `<https://…>` 自动链接成 `<a>`。
fn inline_text(text: &str) -> String {
    let escaped = escape_html(text);
    let mut out = String::with_capacity(escaped.len());
    let mut rest = escaped.as_str();
    while let Some(start) = rest.find("&lt;http") {
        let candidate = &rest[start + 4..];
        let Some(end) = candidate.find("&gt;") else {
            break;
        };
        let url = &candidate[..end];
        let valid = (url.starts_with("http://") || url.starts_with("https://"))
            && !url.chars().any(char::is_whitespace);
        if !valid {
            out.push_str(&rest[..start + 4]);
            rest = candidate;
            continue;
        }
        out.push_str(&rest[..start]);
        out.push_str("<a href=\"");
        out.push_str(url);
        out.push_str("\">");
        out.push_str(url);
        out.push_str("</a>");
        rest = &candidate[end + 4..];
    }
    out.push_str(rest);
    out
}

/// 行内渲染：`**加粗**`、`` `行内代码` ``，其余交给 [`inline_text`]。
fn inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let bold = rest.find("**");
        let code = rest.find('`');
        let (cut, take_code) = match (bold, code) {
            (None, None) => {
                out.push_str(&inline_text(rest));
                break;
            }
            (Some(b), None) => (b, false),
            (None, Some(c)) => (c, true),
            (Some(b), Some(c)) => (b.min(c), c < b),
        };
        out.push_str(&inline_text(&rest[..cut]));
        let tail = &rest[cut..];
        if take_code {
            let after = &tail[1..];
            if let Some(end) = after.find('`') {
                out.push_str("<code>");
                out.push_str(&escape_html(&after[..end]));
                out.push_str("</code>");
                rest = &after[end + 1..];
            } else {
                out.push('`');
                rest = after;
            }
            continue;
        }
        let after = &tail[2..];
        if let Some(end) = after.find("**") {
            out.push_str("<strong>");
            out.push_str(&inline_text(&after[..end]));
            out.push_str("</strong>");
            rest = &after[end + 2..];
        } else {
            out.push_str("**");
            rest = after;
        }
    }
    out
}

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

#[derive(Default)]
struct Renderer {
    out: String,
    paragraph: Vec<String>,
    quote: Vec<String>,
    list: Vec<String>,
    code: Vec<String>,
    block: Option<BlockKind>,
    in_code: bool,
    removed_images: usize,
}

impl Renderer {
    fn flush_paragraph(&mut self) {
        if !self.paragraph.is_empty() {
            self.out.push_str("<p>");
            self.out.push_str(&self.paragraph.concat());
            self.out.push_str("</p>");
            self.paragraph.clear();
        }
    }

    fn flush_quote(&mut self) {
        if !self.quote.is_empty() {
            self.out.push_str("<blockquote>");
            for line in self.quote.drain(..) {
                self.out.push_str("<p>");
                self.out.push_str(&line);
                self.out.push_str("</p>");
            }
            self.out.push_str("</blockquote>");
        }
    }

    fn flush_list(&mut self) {
        if !self.list.is_empty() {
            self.out.push_str("<ul>");
            for item in self.list.drain(..) {
                self.out.push_str("<li>");
                self.out.push_str(&item);
                self.out.push_str("</li>");
            }
            self.out.push_str("</ul>");
        }
    }

    fn flush_text(&mut self) {
        self.flush_paragraph();
        self.flush_quote();
        self.flush_list();
    }

    fn flush_code(&mut self) {
        self.out.push_str("<pre><code>");
        self.out.push_str(&escape_html(&self.code.join("\n")));
        self.out.push_str("</code></pre>");
        self.code.clear();
    }

    fn quote_line(&mut self, text: &str) {
        self.flush_paragraph();
        self.flush_list();
        self.quote.push(inline(text));
    }

    fn list_item(&mut self, line: &str) {
        self.flush_paragraph();
        self.flush_quote();
        let item = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line);
        self.list.push(inline(item.trim()));
    }

    fn paragraph_line(&mut self, line: &str) {
        self.flush_quote();
        self.flush_list();
        self.paragraph.push(inline(line));
    }

    fn handle_normal(&mut self, line: &str) {
        if let Some(heading) = line.strip_prefix("## ") {
            self.flush_text();
            self.out.push_str("<h2>");
            self.out.push_str(&inline(heading.trim()));
            self.out.push_str("</h2>");
        } else if let Some(heading) = line.strip_prefix("### ") {
            self.flush_text();
            self.out.push_str("<h3>");
            self.out.push_str(&inline(heading.trim()));
            self.out.push_str("</h3>");
        } else if let Some(text) = line.strip_prefix("> ") {
            self.quote_line(text);
        } else if line == "---" {
            self.flush_text();
            self.out.push_str("<hr>");
        } else if line.starts_with("- ") || line.starts_with("* ") {
            self.list_item(line);
        } else {
            self.paragraph_line(line);
        }
    }

    fn handle(&mut self, raw: &str) {
        let line = raw.trim();
        if self.in_code {
            if is_fence(raw) {
                self.in_code = false;
                self.flush_code();
            } else {
                self.code.push(raw.trim_end().to_owned());
            }
            return;
        }
        if is_fence(raw) {
            self.flush_text();
            self.in_code = true;
            self.code.clear();
            return;
        }
        if let Some(open) = parse_block_open(raw) {
            self.flush_text();
            self.block = open;
            if open == Some(BlockKind::KeyPoints) {
                self.out.push_str("<p><strong>划重点</strong></p>");
            }
            return;
        }
        if is_image_line(raw) {
            self.removed_images += 1;
            return;
        }
        if line.is_empty() {
            // intro / callout 里的空行只分段落，不把同一个引用切碎。
            if !matches!(self.block, Some(BlockKind::Intro | BlockKind::Quote)) {
                self.flush_text();
            }
            return;
        }
        if matches!(self.block, Some(BlockKind::Intro | BlockKind::Quote)) {
            self.quote_line(line);
            return;
        }
        self.handle_normal(line);
    }
}

/// Markdown → 专栏可接受的朴素 HTML；同时返回被跳过的图片行数。
fn render_markdown(md: &str) -> (String, usize) {
    let mut renderer = Renderer::default();
    for line in md.lines() {
        renderer.handle(line);
    }
    renderer.flush_text();
    if renderer.in_code {
        renderer.flush_code();
    }
    (renderer.out, renderer.removed_images)
}

/// 草稿保存 + 提交审核。调用方已校验过，这里再校一次：谁调用都不绕门禁。
pub fn run(
    client: &BiliClient,
    account: &BiliAccount,
    plan: &ArticlePlan,
) -> Result<Value, AppError> {
    let body = prepare(plan)?;
    let base = client.base();
    let cover_url = match &plan.cover {
        Some(path) => Some(image_post::upload_article_cover(
            client, account, path, base,
        )?),
        None => None,
    };
    let mut common = vec![
        ("title".to_owned(), plan.title.clone()),
        ("content".to_owned(), body.html),
        ("csrf".to_owned(), account.csrf().to_owned()),
        ("list_id".to_owned(), "0".to_owned()),
        ("reprint".to_owned(), "0".to_owned()),
        ("original".to_owned(), "1".to_owned()),
        ("media_id".to_owned(), "0".to_owned()),
        ("spoiler".to_owned(), "0".to_owned()),
        ("save".to_owned(), "0".to_owned()),
        ("pgc_id".to_owned(), "0".to_owned()),
        ("category".to_owned(), plan.category.clone()),
    ];
    match &cover_url {
        Some(url) => {
            // 创作中心 JS（getDraftPostData）的契约：`tid=4` + `image_urls` /
            // `origin_image_urls` 才是单图卡封面；只写 `banner_url` 仅更新头图，
            // 线上卡片仍会用平台默认 banner。
            common.push(("tid".to_owned(), "4".to_owned()));
            common.push(("image_urls".to_owned(), url.clone()));
            common.push(("origin_image_urls".to_owned(), url.clone()));
            common.push(("banner_url".to_owned(), url.clone()));
        }
        None => {
            common.push(("tid".to_owned(), "5".to_owned()));
        }
    }

    let draft_raw = client.post_form_on(&format!("{base}{DRAFT_PATH}"), &common, REFERER)?;
    let draft = unwrap_envelope(&draft_raw)?;
    let aid = draft
        .get("aid")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            draft
                .get("aid")
                .and_then(Value::as_i64)
                .map(|value| value.to_string())
        })
        .ok_or_else(|| {
            api_error(
                0,
                format!("draft response has no data.aid — shape changed: {draft}"),
            )
        })?;

    let mut result = serde_json::json!({
        "draft_aid": aid,
        "edit_url": format!("https://member.bilibili.com/article-text/home?aid={aid}"),
        "category": plan.category,
        "visible_chars": body.chars,
        "cover_url": cover_url,
        "draft_only": plan.draft_only,
    });
    if plan.draft_only {
        return Ok(result);
    }

    common.push(("aid".to_owned(), aid.clone()));
    let submit_raw = client.post_form_on(&format!("{base}{SUBMIT_PATH}"), &common, REFERER)?;
    let submitted = unwrap_envelope(&submit_raw)?;
    let cvid = submitted
        .get("aid")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let state = submitted
        .get("state")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    result["cvid"] = serde_json::json!(cvid);
    result["state"] = serde_json::json!(state);
    result["url"] = serde_json::json!(if cvid > 0 {
        format!("https://www.bilibili.com/read/cv{cvid}")
    } else {
        String::new()
    });
    Ok(result)
}

/// 预演输出：不打印正文全文（可能很长），但把接口、字数、分类说清楚。
pub fn render_plan(plan: &ArticlePlan, body: &ArticleBody) -> String {
    let mode = if plan.draft_only {
        "draft only (no submit)"
    } else {
        "draft + submit for review"
    };
    let cover = match &plan.cover {
        Some(path) => format!(
            "{} (uploaded to CDN as biz=article, then sent as banner_url + image_urls/origin_image_urls with tid=4 single-image card)",
            path.display()
        ),
        None => {
            "(none) — tid=5, bilibili will use a default banner; pass --cover <image> to upload one"
                .to_owned()
        }
    };
    format!(
        "risk: mutating\ndry run: no request was sent\n\
         title: {}
file: {}
category: {}
cover: {}
visible chars: {}
images skipped: {} (local images are not uploaded)
html bytes: {}
mode: {}
\
         would POST {DRAFT_PATH} then {SUBMIT_PATH} with the saved aid\n\
         rerun with --execute to really write to bilibili\n",
        plan.title,
        Path::new(&plan.file).display(),
        plan.category,
        cover,
        body.chars,
        body.removed_images,
        body.html.len(),
        mode,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_and_visible_chars_ignore_metadata() {
        let raw = "---\ntitle: x\n---\n\n## 第一章\n\n正文**加粗**测试。\n";
        let md = strip_frontmatter(raw);
        assert!(md.starts_with("\n## 第一章"));
        assert_eq!(visible_chars(md), 10);
    }

    #[test]
    fn render_html_keeps_headings_quotes_and_bold() {
        let (html, skipped) = render_markdown("## 01 标题\n\n> 引用一句。\n\n正文**重点**。\n");
        assert_eq!(skipped, 0);
        assert!(html.contains("<h2>01 标题</h2>"));
        assert!(html.contains("<blockquote><p>引用一句。</p></blockquote>"));
        assert!(html.contains("<p>正文<strong>重点</strong>。</p>"));
    }

    #[test]
    fn render_markdown_turns_directives_and_lists_into_blocks() {
        let md = ":::intro\n一句引言。\n:::\n\n- 要点一\n- 要点二\n\n:::key-points\n\n- 重点\n\n:::\n\n:::callout\n提醒。\n:::\n\n---\n\n正文。\n";
        let (html, skipped) = render_markdown(md);
        assert_eq!(skipped, 0);
        assert!(html.contains("<blockquote><p>一句引言。</p></blockquote>"));
        assert!(html.contains("<ul><li>要点一</li><li>要点二</li></ul>"));
        assert!(html.contains("<p><strong>划重点</strong></p><ul><li>重点</li></ul>"));
        assert!(html.contains("<blockquote><p>提醒。</p></blockquote>"));
        assert!(html.contains("<hr>"));
        assert!(!html.contains(":::"), "围栏行不能漏进正文: {html}");
    }

    #[test]
    fn render_markdown_handles_code_images_links_and_inline_code() {
        let md = "```rust\nlet ok = a < b && c;\n```\n\n![配图](cards/01.png)\n\n参考 <https://example.com/a> 与 `spec`。\n";
        let (html, skipped) = render_markdown(md);
        assert_eq!(skipped, 1);
        assert!(html.contains("<pre><code>let ok = a &lt; b &amp;&amp; c;</code></pre>"));
        assert!(html.contains("<a href=\"https://example.com/a\">https://example.com/a</a>"));
        assert!(html.contains("<code>spec</code>"));
        assert!(!html.contains("cards/01.png"), "图片行整行跳过: {html}");
        assert!(!html.contains("**"));
    }

    #[test]
    fn render_markdown_keeps_compact_links_as_list_items() {
        let md = ":::compact-links\n\n- 01 | 参考 | <https://example.com/x>\n- 02 | 另一条 | <https://example.com/y>\n\n:::\n";
        let (html, _) = render_markdown(md);
        assert!(html.contains(
            "<ul><li>01 | 参考 | <a href=\"https://example.com/x\">https://example.com/x</a></li>"
        ));
        assert!(html.contains(
            "<li>02 | 另一条 | <a href=\"https://example.com/y\">https://example.com/y</a></li>"
        ));
    }

    #[test]
    fn validate_rejects_short_and_long_titles() {
        let base = ArticlePlan {
            title: String::new(),
            file: PathBuf::from("none.md"),
            category: "34".to_owned(),
            cover: None,
            draft_only: true,
            execute: false,
            article: None,
        };
        let mut short = base.clone();
        short.title = "短".to_owned();
        assert!(prepare(&short).is_err());
        let mut long = base;
        long.title = "字".repeat(MAX_TITLE_CHARS + 1);
        assert!(prepare(&long).is_err());
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moonpub-bili-article-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        dir
    }

    fn article_file(name: &str) -> PathBuf {
        let path = temp_dir().join(name);
        let body = format!("## 标题\n\n{}", "正".repeat(MIN_BODY_CHARS + 10));
        std::fs::write(&path, body).expect("写测试文章");
        path
    }

    fn cover_png(name: &str, width: u32, height: u32) -> PathBuf {
        let path = temp_dir().join(name);
        let img = image::RgbImage::from_pixel(width, height, image::Rgb([10, 20, 30]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .expect("编码 png");
        std::fs::write(&path, buf.into_inner()).expect("写封面");
        path
    }

    fn plan_for(file: PathBuf) -> ArticlePlan {
        ArticlePlan {
            title: "测试专栏".to_owned(),
            file,
            category: "26".to_owned(),
            cover: None,
            draft_only: false,
            execute: true,
            article: None,
        }
    }

    fn account() -> BiliAccount {
        BiliAccount::from_cookie("SESSDATA=sess-secret; bili_jct=csrf-token; DedeUserID=42")
            .expect("测试凭据")
    }

    #[test]
    fn render_plan_shows_the_cover_choice() {
        let file = article_file("plan-cover.md");
        let body = prepare(&plan_for(file.clone())).expect("正文应通过");
        let text = render_plan(&plan_for(file.clone()), &body);
        assert!(text.contains("cover: (none)"), "{text}");
        assert!(text.contains("--cover"), "{text}");

        let mut with_cover = plan_for(file);
        with_cover.cover = Some(PathBuf::from("c.png"));
        let text = render_plan(&with_cover, &body);
        assert!(text.contains("cover: c.png"), "{text}");
        assert!(text.contains("banner_url"), "{text}");
    }

    #[test]
    fn prepare_rejects_a_cover_below_the_editor_minimum() {
        let tiny = cover_png("tiny-cover.png", 600, 400);
        let mut plan = plan_for(article_file("tiny-cover.md"));
        plan.cover = Some(tiny);
        let err = prepare(&plan).expect_err("封面尺寸不足必须拒");
        assert!(err.to_string().contains("600x400"), "{err}");
        assert!(err.to_string().contains("640x360"), "{err}");
    }

    #[test]
    fn prepare_accepts_a_cover_at_the_editor_minimum() {
        let cover = cover_png("ok-cover.png", 640, 360);
        let mut plan = plan_for(article_file("ok-cover.md"));
        plan.cover = Some(cover);
        prepare(&plan).expect("640x360 封面应通过");
    }

    // ── 端到端（本地 mock）────────────────────────────────────────────────

    const UPLOAD_BODY: &str = r#"{"code":0,"message":"0","ttl":1,"data":{
        "image_url":"https://i0.hdslb.com/bfs/article/cover.png",
        "image_width":900,"image_height":500,"img_size":50.7}}"#;
    const DRAFT_BODY: &str = r#"{"code":0,"message":"0","ttl":1,"data":{"aid":383341}}"#;
    const SUBMIT_BODY: &str =
        r#"{"code":0,"message":"0","ttl":1,"data":{"aid":54503596,"state":-2}}"#;

    fn mock(
        bodies: Vec<&'static str>,
    ) -> (
        String,
        std::thread::JoinHandle<()>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};
        use std::thread;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&log);
        let handle = thread::spawn(move || {
            for body in bodies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut raw = Vec::new();
                let mut chunk = [0_u8; 4096];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&chunk[..n]);
                            let text = String::from_utf8_lossy(&raw).into_owned();
                            let Some(headers_end) = text.find("\r\n\r\n") else {
                                continue;
                            };
                            let length = text
                                .split("\r\n")
                                .find_map(|line| {
                                    let (name, value) = line.split_once(':')?;
                                    name.eq_ignore_ascii_case("content-length")
                                        .then(|| value.trim().parse::<usize>().ok())?
                                })
                                .unwrap_or(0);
                            if raw.len() >= headers_end + 4 + length {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                sink.lock()
                    .expect("lock")
                    .push(String::from_utf8_lossy(&raw).into_owned());
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (base, handle, log)
    }

    /// mock 线程等 `n` 个请求：`join` 等不到「请求少了」的情况，会被记成超时。
    fn wait_for_requests(
        log: &std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        n: usize,
    ) -> Vec<String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let got = log.lock().expect("lock").clone();
            if got.len() >= n {
                return got;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "等 {n} 个请求超时，只到了 {} 个：{:?}",
                got.len(),
                got
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// 带封面时三步：先传封面拿 CDN URL，再把 `banner_url` 与单图卡字段
    /// （`tid=4` + `image_urls` / `origin_image_urls`）随草稿与提交一起发出去。
    #[test]
    fn execute_uploads_cover_and_sends_banner_url() {
        let mut plan = plan_for(article_file("cover-e2e.md"));
        plan.cover = Some(cover_png("cover-e2e.png", 900, 500));
        let (base, handle, log) = mock(vec![UPLOAD_BODY, DRAFT_BODY, SUBMIT_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));

        let data = run(&client, &account(), &plan).expect("应提交成功");
        let requests = wait_for_requests(&log, 3);
        handle.join().expect("mock 线程");

        assert_eq!(
            data["cover_url"],
            "https://i0.hdslb.com/bfs/article/cover.png"
        );
        assert_eq!(data["cvid"], 54503596);

        let upload = &requests[0];
        assert!(
            upload.starts_with("POST /x/dynamic/feed/draw/upload_bfs"),
            "{upload}"
        );
        assert!(
            upload.contains("name=\"biz\"\r\n\r\narticle"),
            "封面必须以 biz=article 上传: {upload}"
        );

        let url = "https%3A%2F%2Fi0.hdslb.com%2Fbfs%2Farticle%2Fcover.png";
        let draft = &requests[1];
        assert!(
            draft.starts_with("POST /x/article/creative/draft/addupdate"),
            "{draft}"
        );
        let submit = &requests[2];
        assert!(
            submit.starts_with("POST /x/article/creative/article/submit"),
            "{submit}"
        );
        assert!(submit.contains("aid=383341"), "{submit}");
        for (name, request) in [("草稿", draft), ("提交", submit)] {
            assert!(
                request.contains(&format!("banner_url={url}")),
                "{name}要带 banner_url: {request}"
            );
            assert!(
                request.contains(&format!("image_urls={url}")),
                "{name}要带单图卡封面 image_urls: {request}"
            );
            assert!(
                request.contains(&format!("origin_image_urls={url}")),
                "{name}要带单图卡封面 origin_image_urls: {request}"
            );
            assert!(
                request.contains("tid=4"),
                "{name}要用 tid=4 单图卡: {request}"
            );
            assert!(
                !request.contains("tid=26"),
                "{name}不能把分类写进 tid: {request}"
            );
            assert!(
                request.contains("category=26"),
                "{name}要保留分类: {request}"
            );
        }
    }

    /// 不传封面时不发上传请求，也不发一个空 `banner_url`（空值会被当成没传）。
    #[test]
    fn a_plan_without_cover_skips_the_upload_and_banner_url() {
        let plan = plan_for(article_file("no-cover-e2e.md"));
        let (base, handle, log) = mock(vec![DRAFT_BODY, SUBMIT_BODY]);
        let client = BiliClient::with_base(&base, Some(account()));

        let data = run(&client, &account(), &plan).expect("应提交成功");
        let requests = wait_for_requests(&log, 2);
        handle.join().expect("mock 线程");

        assert!(data["cover_url"].is_null(), "{data}");
        assert_eq!(requests.len(), 2, "无封面应当只有 2 步");
        assert!(requests[0].starts_with("POST /x/article/creative/draft/addupdate"));
        for request in &requests {
            assert!(!request.contains("banner_url"), "{}", request);
            assert!(!request.contains("image_urls"), "{}", request);
            assert!(request.contains("tid=5"), "{}", request);
            assert!(request.contains("category=26"), "{}", request);
        }
    }
}
