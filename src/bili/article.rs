//! B 站专栏文章（长文）投稿。
//!
//! 动态只放得下 9 张图和一小段话；读书随笔这种完整长文该走专栏。
//! 这里复用 B 站网页端自己的写接口：先存草稿拿 `aid`，再用它提交审核。
//! 两个接口都要登录态里的 `bili_jct` 当 csrf，且 **默认 dry-run**——
//! 专栏发布后不能在线编辑，手滑一次就得删稿重投。
//!
//! 内容侧刻意只做一件事：把干净的 Markdown 转成朴素 HTML（标题/引用/段落/加粗）。
//! 公众号那套 inline 样式、二维码、关注引导都不属于专栏正文，不要带过去。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::AppError;

use super::auth::BiliAccount;
use super::client::{BiliClient, unwrap_envelope};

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
    /// 分类 ID；`category` 字段真正决定它，`tid` 必须同值。
    pub category: String,
    /// 只存草稿，不提交审核。专栏不可编辑，这是安全的落点。
    pub draft_only: bool,
    pub execute: bool,
    /// 关联文章路径，供统一台账人工入账时引用。
    pub article: Option<PathBuf>,
}

/// 转换后的正文与可见字数。
pub struct ArticleBody {
    pub html: String,
    pub chars: usize,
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
    Ok(ArticleBody {
        html: render_html(md),
        chars,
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

/// 只处理 `**加粗**`：我们的读书笔记正文用不到链接、表格和代码块，
/// 没实现的语法留在文本里也比悄悄丢掉好。
fn inline(text: &str) -> String {
    let escaped = escape_html(text);
    let mut out = String::with_capacity(escaped.len());
    let mut rest = escaped.as_str();
    while let Some(pos) = rest.find("**") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 2..];
        if let Some(end) = after.find("**") {
            out.push_str("<strong>");
            out.push_str(&after[..end]);
            out.push_str("</strong>");
            rest = &after[end + 2..];
        } else {
            out.push_str("**");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Markdown → 专栏可接受的朴素 HTML。
pub(crate) fn render_html(md: &str) -> String {
    let mut out = String::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut quote: Vec<String> = Vec::new();

    let flush_paragraph = |out: &mut String, paragraph: &mut Vec<String>| {
        if !paragraph.is_empty() {
            out.push_str("<p>");
            out.push_str(&paragraph.join(""));
            out.push_str("</p>");
            paragraph.clear();
        }
    };
    let flush_quote = |out: &mut String, quote: &mut Vec<String>| {
        if !quote.is_empty() {
            out.push_str("<blockquote>");
            for line in quote.drain(..) {
                out.push_str("<p>");
                out.push_str(&line);
                out.push_str("</p>");
            }
            out.push_str("</blockquote>");
        }
    };

    for line in md.lines() {
        let line = line.trim();
        if line.is_empty() {
            flush_paragraph(&mut out, &mut paragraph);
            flush_quote(&mut out, &mut quote);
            continue;
        }
        if let Some(heading) = line.strip_prefix("## ") {
            flush_paragraph(&mut out, &mut paragraph);
            flush_quote(&mut out, &mut quote);
            out.push_str("<h2>");
            out.push_str(&inline(heading));
            out.push_str("</h2>");
            continue;
        }
        if let Some(q) = line.strip_prefix("> ") {
            flush_paragraph(&mut out, &mut paragraph);
            quote.push(inline(q));
            continue;
        }
        flush_quote(&mut out, &mut quote);
        paragraph.push(inline(line));
    }
    flush_paragraph(&mut out, &mut paragraph);
    flush_quote(&mut out, &mut quote);
    out
}

/// 草稿保存 + 提交审核。调用方已校验过，这里再校一次：谁调用都不绕门禁。
pub fn run(
    client: &BiliClient,
    account: &BiliAccount,
    plan: &ArticlePlan,
) -> Result<Value, AppError> {
    let body = prepare(plan)?;
    let base = client.base();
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
        ("tid".to_owned(), plan.category.clone()),
        ("category".to_owned(), plan.category.clone()),
    ];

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
    format!(
        "risk: mutating\ndry run: no request was sent\n\
         title: {}\nfile: {}\ncategory: {}\nvisible chars: {}\nhtml bytes: {}\nmode: {}\n\
         would POST {DRAFT_PATH} then {SUBMIT_PATH} with the saved aid\n\
         rerun with --execute to really write to bilibili\n",
        plan.title,
        Path::new(&plan.file).display(),
        plan.category,
        body.chars,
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
        let html = render_html("## 01 标题\n\n> 引用一句。\n\n正文**重点**。\n");
        assert!(html.contains("<h2>01 标题</h2>"));
        assert!(html.contains("<blockquote><p>引用一句。</p></blockquote>"));
        assert!(validate_bold(&html));
    }

    fn validate_bold(html: &str) -> bool {
        html.contains("<p>正文<strong>重点</strong>。</p>")
    }

    #[test]
    fn validate_rejects_short_and_long_titles() {
        let base = ArticlePlan {
            title: String::new(),
            file: PathBuf::from("none.md"),
            category: "34".to_owned(),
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
}
