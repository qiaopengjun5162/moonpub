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
use super::{CopyRiskFinding, collect_high_copy_risk, list_copy_risk_findings};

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
    /// 标题与正文里的广告法高危词（`high-risk`）：`--execute` 据此在存草稿之前硬拒。
    pub copy_risk_high: Vec<CopyRiskFinding>,
    /// 标题与正文里的站外导流与联系方式命中（与 `xhs-longform` 共用 `src/diversion.rs`）：
    /// `--execute` 在文案高危词闸之后、存草稿之前硬拒。
    pub diversion_hits: Vec<crate::diversion::DiversionFinding>,
    /// 源文件是否声明含 AI 生成内容（frontmatter `ai_generated: true`，AI 写作命令会自动写入）。
    /// 为真时预演照常出计划并打印警告；`--execute` 在存草稿之前硬拒。
    pub ai_generated: bool,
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
    // `--file` 是投稿正文；`--article` 是可选的统一台账文章，两者任一声明 AI 生成都进同一道闸。
    let ai_generated = crate::article::parse_frontmatter(&raw).ai_generated
        || plan
            .article
            .as_deref()
            .is_some_and(crate::article::article_ai_generated);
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
    let mut copy_risk_high = Vec::new();
    collect_high_copy_risk(
        &mut copy_risk_high,
        &crate::copy_risk::scan_plain(plan.title.trim(), "title").hits,
    );
    collect_high_copy_risk(
        &mut copy_risk_high,
        &crate::copy_risk::scan_markdown(md).hits,
    );
    let mut diversion_hits = Vec::new();
    crate::diversion::scan_field(&mut diversion_hits, plan.title.trim(), "title");
    crate::diversion::scan_field(&mut diversion_hits, md, "body");
    Ok(ArticleBody {
        html: render_html(md),
        chars,
        copy_risk_high,
        diversion_hits,
        ai_generated,
    })
}

/// 源文件声明 AI 生成内容（frontmatter `ai_generated: true`）时的预演警告：
/// 预演照常出计划，`--execute` 会在存草稿之前拒。
pub fn ai_declaration_warning(ai_generated: bool) -> Option<String> {
    ai_generated.then(|| {
        "源文件标记了 AI 生成内容（frontmatter ai_generated: true）：`bili article --execute` 会在存草稿之前拒；\
         请人工在 B 站创作中心发布并勾选平台 AI 声明"
            .to_owned()
    })
}

/// `--execute` 硬闸：源文件 frontmatter 声明 `ai_generated: true` 就在存草稿之前拒
/// （排在文案高危词拒绝之前；`--draft-only` 同样拒，存草稿也是写平台）。
pub fn execute_ai_declaration_gate(body: &ArticleBody) -> Result<(), AppError> {
    if !body.ai_generated {
        return Ok(());
    }
    Err(api_error(
        0,
        "源文件标记了 AI 生成内容（frontmatter ai_generated: true）：`bili article --execute` \
         在存草稿之前拒；请人工在 B 站创作中心发布并勾选平台 AI 声明（若非 AI 生成，\
         请删掉 frontmatter 的 ai_generated: true 后重试）"
            .to_owned(),
    ))
}

/// `--execute` 硬闸：标题/正文有 `high-risk` 命中就在存草稿之前拒（`notice` 级只警告）。
pub fn execute_copy_risk_gate(body: &ArticleBody) -> Result<(), AppError> {
    if body.copy_risk_high.is_empty() {
        return Ok(());
    }
    Err(api_error(
        0,
        format!(
            "标题/正文命中 {} 处广告法高危词（{}）：`bili article --execute` 在存草稿之前拒，\
             请先改文案后再重试（`notice` 级只警告不拒）。",
            body.copy_risk_high.len(),
            list_copy_risk_findings(&body.copy_risk_high)
        ),
    ))
}

const BILI_ARTICLE_DIVERSION_SUBJECT: &str = "标题/正文";
const BILI_ARTICLE_DIVERSION_FIX: &str =
    "请改标题 / 正文，删除外链 / 裸域名 / 联系方式后重试，或人工确认后在 B 站创作中心发布";

/// `--execute` 硬闸：标题/正文有站外导流或联系方式命中就在存草稿之前拒
/// （排在文案高危词拒绝之后；`--draft-only` 同样拒，存草稿也是写平台）。
pub fn execute_diversion_gate(body: &ArticleBody) -> Result<(), AppError> {
    if let Some(reason) = crate::diversion::refusal(
        crate::diversion::DIRECT_LANE_PLATFORM_REASON,
        BILI_ARTICLE_DIVERSION_SUBJECT,
        &body.diversion_hits,
        BILI_ARTICLE_DIVERSION_FIX,
    ) {
        return Err(api_error(0, reason));
    }
    Ok(())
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
    // AI 声明硬闸与广告法高危词硬闸同样放进入口：谁调用 `run` 都绕不过；
    // AI 拒绝排在文案高危词拒绝之前（与小红书长文 / 抖音文章一致）。
    execute_ai_declaration_gate(&body)?;
    execute_copy_risk_gate(&body)?;
    execute_diversion_gate(&body)?;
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
    let mut out = String::from("risk: mutating\n");
    out.push_str("dry run: no request was sent\n");
    out.push_str(&format!("title: {}\n", plan.title));
    out.push_str(&format!("file: {}\n", Path::new(&plan.file).display()));
    out.push_str(&format!("category: {}\n", plan.category));
    out.push_str(&format!("visible chars: {}\n", body.chars));
    out.push_str(&format!("html bytes: {}\n", body.html.len()));
    out.push_str(&format!("mode: {mode}\n"));
    if let Some(warning) = ai_declaration_warning(body.ai_generated) {
        out.push_str(&format!("warning: {warning}\n"));
    }
    if !body.copy_risk_high.is_empty() {
        out.push_str(&format!(
            "warning: 标题/正文命中 {} 处广告法高危词（{}）；`bili article --execute` 会在存草稿之前拒（`notice` 级只警告）。\n",
            body.copy_risk_high.len(),
            list_copy_risk_findings(&body.copy_risk_high)
        ));
    }
    if !body.diversion_hits.is_empty() {
        out.push_str(&format!(
            "warning: {}\n",
            crate::diversion::warning(
                crate::diversion::DIRECT_LANE_PLATFORM_REASON,
                BILI_ARTICLE_DIVERSION_SUBJECT,
                &body.diversion_hits,
                "请改标题 / 正文后重试",
            )
        ));
    }
    out.push_str(&format!(
        "would POST {DRAFT_PATH} then {SUBMIT_PATH} with the saved aid\n"
    ));
    out.push_str("rerun with --execute to really write to bilibili\n");
    out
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

    /// 标题与正文里的广告法高危词在预演就扫出并写入 `copy_risk_high`，
    /// 执行硬闸据此拒绝；`notice` 级只警告不拒。
    #[test]
    fn prepare_rescans_title_and_body_for_high_risk_copy() {
        let path = std::env::temp_dir().join(format!(
            "moonpub-bili-article-risk-{}.md",
            std::process::id()
        ));
        let body = format!(
            "## 第一章\n\n{}行业第一的方案。\n",
            "这是一段用于凑足可见字数的正文。".repeat(20)
        );
        std::fs::write(&path, &body).expect("写临时文章");
        let mut plan = ArticlePlan {
            title: "最佳方案".to_owned(),
            file: path.clone(),
            category: "34".to_owned(),
            draft_only: true,
            execute: false,
            article: None,
        };
        let prepared = prepare(&plan).expect("正文长度合格");
        assert_eq!(
            prepared.copy_risk_high,
            vec![
                CopyRiskFinding {
                    word: "最佳".to_owned(),
                    origin: "title".to_owned(),
                },
                CopyRiskFinding {
                    word: "第一".to_owned(),
                    origin: "body:L3".to_owned(),
                },
            ],
            "标题与正文里的高危词都要扫出来：{:?}",
            prepared.copy_risk_high
        );
        let text = render_plan(&plan, &prepared);
        assert!(text.contains("广告法高危词"), "{text}");
        assert!(
            text.contains("最佳@title") && text.contains("第一@body:L3"),
            "{text}"
        );
        let err = execute_copy_risk_gate(&prepared).expect_err("高危词必须硬拒");
        assert!(err.to_string().contains("广告法高危词"), "{err}");

        // 「最好」是 notice 级：不进硬拒名单，也不硬拒。
        plan.title = "这是最好的做法".to_owned();
        let notice_body = format!(
            "## 第一章\n\n{}\n",
            "这是一段用于凑足可见字数的正文。".repeat(20)
        );
        std::fs::write(&path, notice_body).expect("写临时文章");
        let prepared = prepare(&plan).expect("正文长度合格");
        assert!(prepared.copy_risk_high.is_empty(), "notice 不该进硬拒名单");
        assert!(!render_plan(&plan, &prepared).contains("广告法高危词"));
        assert!(execute_copy_risk_gate(&prepared).is_ok());

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn diversion_hits_warn_on_preview_and_refuse_execute_before_save() {
        let path = std::env::temp_dir().join(format!(
            "moonpub-bili-article-diversion-{}.md",
            std::process::id()
        ));
        let body = format!(
            "## 第一章\n\n想拿模板请加微信或私聊，网址 github.com/demo。{}\n",
            "这是一段用于凑足可见字数的正文。".repeat(20)
        );
        std::fs::write(&path, body).expect("写临时文章");
        let plan = ArticlePlan {
            title: "加群资料".to_owned(),
            file: path.clone(),
            category: "34".to_owned(),
            draft_only: true,
            execute: false,
            article: None,
        };
        let prepared = prepare(&plan).expect("正文长度合格");
        assert_eq!(
            prepared.diversion_hits,
            vec![
                crate::diversion::DiversionFinding {
                    word: "加微信".to_owned(),
                    origin: "body".to_owned(),
                },
                crate::diversion::DiversionFinding {
                    word: "私聊".to_owned(),
                    origin: "body".to_owned(),
                },
                crate::diversion::DiversionFinding {
                    word: "站外域名（github.com）".to_owned(),
                    origin: "body".to_owned(),
                },
            ]
        );
        let text = render_plan(&plan, &prepared);
        assert!(
            text.contains("站外导流") && text.contains("加微信@body"),
            "{text}"
        );
        let err = execute_diversion_gate(&prepared).expect_err("导流命中必须硬拒");
        assert!(err.to_string().contains("站外导流"), "{err}");

        // 干净正文放行。
        let clean = format!(
            "## 第一章\n\n{}\n",
            "这是一段干净且用于凑足可见字数的正文。".repeat(20)
        );
        std::fs::write(&path, clean).expect("重写干净正文");
        let clean_prepared = prepare(&plan).expect("干净正文合格");
        assert!(clean_prepared.diversion_hits.is_empty());
        assert!(execute_diversion_gate(&clean_prepared).is_ok());
        assert!(!render_plan(&plan, &clean_prepared).contains("站外导流"));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn copy_risk_refusal_takes_precedence_over_diversion_refusal() {
        let path = std::env::temp_dir().join(format!(
            "moonpub-bili-article-diversion-risk-{}.md",
            std::process::id()
        ));
        let body = format!(
            "## 第一章\n\n全网第一的教程，加微信领取。{}\n",
            "这是一段用于凑足可见字数的正文。".repeat(20)
        );
        std::fs::write(&path, body).expect("写临时文章");
        let plan = ArticlePlan {
            title: "最佳方案".to_owned(),
            file: path.clone(),
            category: "34".to_owned(),
            draft_only: true,
            execute: true,
            article: None,
        };
        let prepared = prepare(&plan).expect("正文长度合格");
        assert!(execute_copy_risk_gate(&prepared).is_err());
        assert!(execute_diversion_gate(&prepared).is_err());
        let _ = std::fs::remove_file(&path);
    }

    /// 源文件 frontmatter `ai_generated: true`（AI 写作命令自动写入）预演照常出计划并警告，
    /// `--execute` 在存草稿之前硬拒，且 AI 拒绝排在文案高危词拒绝之前；`false` 不误判。
    #[test]
    fn frontmatter_ai_declaration_warns_on_preview_and_refuses_execute_before_copy_risk() {
        let path =
            std::env::temp_dir().join(format!("moonpub-bili-article-ai-{}.md", std::process::id()));
        let body = format!(
            "---\ntitle: 最佳方案\nai_generated: true\n---\n\n## 第一章\n\n{}行业第一的方案。\n",
            "这是一段用于凑足可见字数的正文。".repeat(20)
        );
        std::fs::write(&path, &body).expect("写临时文章");
        let plan = ArticlePlan {
            title: "最佳方案".to_owned(),
            file: path.clone(),
            category: "34".to_owned(),
            draft_only: false,
            execute: false,
            article: None,
        };
        let prepared = prepare(&plan).expect("正文长度合格");
        assert!(prepared.ai_generated, "frontmatter 声明应进入门禁");
        assert!(
            !prepared.copy_risk_high.is_empty(),
            "同一篇文的高危词仍要扫出来"
        );
        let text = render_plan(&plan, &prepared);
        assert!(text.contains("AI 生成内容"), "{text}");
        assert!(text.contains("广告法高危词"), "{text}");
        let err = execute_ai_declaration_gate(&prepared).expect_err("AI 声明必须硬拒");
        assert!(err.to_string().contains("AI 生成内容"), "{err}");
        assert!(
            !err.to_string().contains("广告法"),
            "AI 拒绝必须排在文案高危词拒绝之前：{err}"
        );
        assert!(ai_declaration_warning(false).is_none());

        // `ai_generated: false` 不误判：AI 闸放行，同一篇文随后仍被文案高危词闸拦住。
        let plain = format!(
            "---\ntitle: 最佳方案\nai_generated: false\n---\n\n## 第一章\n\n{}行业第一的方案。\n",
            "这是一段用于凑足可见字数的正文。".repeat(20)
        );
        std::fs::write(&path, &plain).expect("写临时文章");
        let prepared = prepare(&plan).expect("正文长度合格");
        assert!(!prepared.ai_generated, "false 不能当成已声明");
        assert!(!render_plan(&plan, &prepared).contains("AI 生成内容"));
        assert!(execute_ai_declaration_gate(&prepared).is_ok());
        let copy_err = execute_copy_risk_gate(&prepared).expect_err("高危词仍须硬拒");
        assert!(copy_err.to_string().contains("广告法高危词"), "{copy_err}");

        let _ = std::fs::remove_file(&path);
    }

    /// `--file` 是无 frontmatter 的干净正文时，`--article` 指向的原文章 frontmatter
    /// 同样能触发 AI 声明门禁（台账文章与投稿正文任一声明即生效）。
    #[test]
    fn linked_article_frontmatter_also_triggers_ai_declaration() {
        let dir = tempfile::tempdir().unwrap();
        let body_path = dir.path().join("clean-body.md");
        let article_path = dir.path().join("source.md");
        let body = format!(
            "## 第一章\n\n{}\n",
            "这是一段用于凑足可见字数的正文。".repeat(20)
        );
        std::fs::write(&body_path, &body).unwrap();
        std::fs::write(
            &article_path,
            "---\ntitle: 原文章\nai_generated: true\n---\n\n正文。\n",
        )
        .unwrap();
        let plan = ArticlePlan {
            title: "普通标题".to_owned(),
            file: body_path,
            category: "34".to_owned(),
            draft_only: false,
            execute: true,
            article: Some(article_path),
        };
        let prepared = prepare(&plan).unwrap();
        assert!(prepared.ai_generated);
        let err = execute_ai_declaration_gate(&prepared).unwrap_err();
        assert!(err.to_string().contains("AI 生成内容"), "{err}");
    }
}
