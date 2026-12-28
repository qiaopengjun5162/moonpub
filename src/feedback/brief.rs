//! `feedback brief`：发布前的数据体检。
//!
//! 把三份本地事实摆在一起：统一发布台账里这篇的发布状态、这篇自己的历史反馈、
//! 以及所有文章在各平台的最新基准；再按平台标题尺子与封面/摘要检查给出可执行
//! 清单。建议全部来自本地数据，不访问平台、不预测流量。

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::article::{
    Frontmatter, article_slug, extract_title_from_body, parse_frontmatter, resolve_article_path,
};
use crate::error::AppError;
use crate::publish_ledger::{Ledger, Platform, PlatformStatus, ledger_path};
use crate::wechat::TITLE_MAX_CHARS;
use crate::xhs::{MAX_TITLE_UNITS, title_len};

use super::lesson::{BriefLesson, lesson_lines, lessons_path, load_lessons, select_for_brief};
use super::report::{PlatformSummary, summarize_platforms};
use super::{
    FeedbackRow, fmt_count, format_rate_bp, json_pretty, load_latest_filtered, metrics_line,
};

#[derive(Debug, Clone, Serialize)]
struct LedgerItem {
    platform: Platform,
    label: &'static str,
    state: &'static str,
    state_text: &'static str,
    url: Option<String>,
    detail: String,
    at_human: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct CheckItem {
    key: &'static str,
    /// `ok` / `warn` / `info`
    status: &'static str,
    message: String,
}

#[derive(Debug, Serialize)]
struct BriefData {
    path: String,
    slug: String,
    title: String,
    article: String,
    platform: Option<Platform>,
    ledger: Vec<LedgerItem>,
    history: Vec<FeedbackRow>,
    benchmarks: Vec<PlatformSummary>,
    /// 发布过程经验回流：本平台优先、通用其次，无适用时为最近参考
    /// （scope=recent）。无 lesson 时为空数组，不冒充有经验。
    lessons: Vec<BriefLesson>,
    lessons_path: String,
    recommended_platform: Option<Platform>,
    checklist: Vec<CheckItem>,
    suggestions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ledger_warning: Option<String>,
}

#[derive(Serialize)]
struct BriefJson<'a> {
    schema: &'static str,
    #[serde(flatten)]
    data: &'a BriefData,
}

pub(crate) fn run_brief(
    articles_dir: &Path,
    article: &Path,
    platform: Option<Platform>,
    json: bool,
) -> Result<String, AppError> {
    let slug = article_slug(article)?;
    let article_path = resolve_article_path(articles_dir, article);
    let raw = fs::read_to_string(&article_path).map_err(|source| AppError::Io {
        path: article_path.clone(),
        source,
    })?;
    let front = parse_frontmatter(&raw);
    let title = article_heading(&front, &raw, &slug);
    let latest: Vec<FeedbackRow> = load_latest_filtered(articles_dir, None)?
        .into_iter()
        .map(FeedbackRow::from_record)
        .collect();
    let (ledger, ledger_warning) = Ledger::load(&ledger_path(articles_dir));
    let ledger_items = ledger_items(&ledger, &slug, platform);
    let history: Vec<FeedbackRow> = latest
        .iter()
        .filter(|row| row.record.slug == slug)
        .cloned()
        .collect();
    let benchmarks = summarize_platforms(&latest);
    let lessons_file = lessons_path(articles_dir);
    let lessons = select_for_brief(&load_lessons(&lessons_file)?, platform);
    let recommended_platform = benchmarks
        .iter()
        .find(|summary| summary.avg_engagement_rate_bp.is_some())
        .map(|summary| summary.platform);
    let mut checklist = title_checks(&title, platform);
    checklist.extend(content_checks(&article_path, &front));
    checklist.extend(ledger_checks(&ledger_items));
    checklist.extend(feedback_checks(
        platform,
        &slug,
        &history,
        &benchmarks,
        &ledger_items,
    ));
    checklist.push(lesson_check(platform, &lessons));
    let suggestions = brief_suggestions(&SuggestInput {
        target: platform,
        slug: &slug,
        title: &title,
        latest: &latest,
        benchmarks: &benchmarks,
        history: &history,
        ledger_items: &ledger_items,
    });
    let data = BriefData {
        path: super::feedback_path(articles_dir).display().to_string(),
        slug,
        title,
        article: article_path.display().to_string(),
        platform,
        ledger: ledger_items,
        history,
        benchmarks,
        lessons,
        lessons_path: lessons_file.display().to_string(),
        recommended_platform,
        checklist,
        suggestions,
        ledger_warning,
    };
    if json {
        let path = super::feedback_path(articles_dir);
        let payload = BriefJson {
            schema: "feedback-brief/v1",
            data: &data,
        };
        return json_pretty(&payload, &path);
    }
    Ok(brief_text(&data))
}

fn article_heading(front: &Frontmatter, raw: &str, slug: &str) -> String {
    front
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
        .or_else(|| extract_title_from_body(raw))
        .map(|title| title.trim().to_owned())
        .unwrap_or_else(|| slug.to_owned())
}

fn ledger_items(ledger: &Ledger, slug: &str, platform: Option<Platform>) -> Vec<LedgerItem> {
    let mut items = Vec::new();
    for &candidate in Platform::ALL {
        if platform.is_some_and(|target| candidate != target) {
            continue;
        }
        let present = ledger.get(slug, candidate).is_some();
        if platform.is_none() && !present {
            continue;
        }
        let status = PlatformStatus::for_platform(ledger, slug, candidate);
        items.push(LedgerItem {
            platform: candidate,
            label: candidate.label(),
            state: status.state,
            state_text: status.state_text(),
            url: status.url,
            detail: status.detail,
            at_human: status.at_human,
        });
    }
    items
}

fn title_checks(title: &str, platform: Option<Platform>) -> Vec<CheckItem> {
    if title.trim().is_empty() {
        return vec![CheckItem {
            key: "title",
            status: "warn",
            message: "文章没有 title：先在 frontmatter 补一行 title".to_owned(),
        }];
    }
    let units = title_len(title);
    let chars = title.chars().count();
    let (status, message) = match platform {
        Some(Platform::Xhs) if units > MAX_TITLE_UNITS => (
            "warn",
            format!(
                "小红书标题上限 {MAX_TITLE_UNITS} 字，当前 {units} 字（「{title}」）——压缩到上限内再发 xhs"
            ),
        ),
        Some(Platform::Xhs) => (
            "ok",
            format!("小红书标题 {units}/{MAX_TITLE_UNITS} 字，合规"),
        ),
        Some(Platform::Wechat) if chars > TITLE_MAX_CHARS => (
            "warn",
            format!("公众号标题上限 {TITLE_MAX_CHARS} 字，当前 {chars} 字——先压缩标题"),
        ),
        Some(Platform::Wechat) => (
            "ok",
            format!("公众号标题 {chars}/{TITLE_MAX_CHARS} 字，合规"),
        ),
        _ => {
            let over_xhs = units > MAX_TITLE_UNITS;
            let over_wechat = chars > TITLE_MAX_CHARS;
            let status = if over_xhs || over_wechat {
                "warn"
            } else {
                "ok"
            };
            let mut message = format!("标题 {chars} 字（小红书尺子 {units}/{MAX_TITLE_UNITS} 字）");
            if over_xhs {
                message.push_str("；发 xhs 需要压缩标题");
            }
            if over_wechat {
                message.push_str("；超过公众号 64 字上限");
            }
            if !over_xhs && !over_wechat {
                message.push_str("；各平台标题长度都在上限内");
            }
            (status, message)
        }
    };
    vec![CheckItem {
        key: "title",
        status,
        message,
    }]
}

fn content_checks(article_path: &Path, front: &Frontmatter) -> Vec<CheckItem> {
    let mut items = Vec::new();
    match front
        .digest
        .as_deref()
        .map(str::trim)
        .filter(|digest| !digest.is_empty())
    {
        Some(digest) => items.push(CheckItem {
            key: "digest",
            status: "ok",
            message: format!("摘要（digest）{} 字", digest.chars().count()),
        }),
        None => items.push(CheckItem {
            key: "digest",
            status: "info",
            message: "没有 digest：公众号摘要 / 分享卡片描述会回退，建议补一句".to_owned(),
        }),
    }
    match front
        .cover
        .as_deref()
        .map(str::trim)
        .filter(|cover| !cover.is_empty())
    {
        Some(raw) if raw.starts_with("http://") || raw.starts_with("https://") => {
            items.push(CheckItem {
                key: "cover",
                status: "ok",
                message: format!("封面：{raw}"),
            });
        }
        Some(raw) => {
            let path = if Path::new(raw).is_absolute() {
                PathBuf::from(raw)
            } else {
                article_path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(raw)
            };
            let (status, message) = if path.is_file() {
                ("ok", format!("封面文件存在：{}", path.display()))
            } else {
                (
                    "warn",
                    format!("frontmatter 的 cover 指向不存在的文件：{}", path.display()),
                )
            };
            items.push(CheckItem {
                key: "cover",
                status,
                message,
            });
        }
        None => items.push(CheckItem {
            key: "cover",
            status: "info",
            message: "没有 cover：发布前确认封面（内置封面生成或手动指定）".to_owned(),
        }),
    }
    items
}

fn ledger_checks(items: &[LedgerItem]) -> Vec<CheckItem> {
    if items.is_empty() {
        return vec![CheckItem {
            key: "ledger",
            status: "info",
            message: "统一发布台账里还没有这篇的发布记录".to_owned(),
        }];
    }
    items
        .iter()
        .map(|item| {
            let (status, message) = match item.state {
                "published" => {
                    let at = item.at_human.as_deref().unwrap_or("时间未知");
                    (
                        "warn",
                        format!(
                            "已发布到 {}（{at}）——默认拦截重发；确需重发要显式设 MOONPUB_PUBLISH_IGNORE_LEDGER=1",
                            item.label
                        ),
                    )
                }
                "package_ready" => (
                    "warn",
                    format!(
                        "{} 上次停在待人工核实/待发布：{}",
                        item.label,
                        if item.detail.trim().is_empty() {
                            "（无详情）"
                        } else {
                            item.detail.as_str()
                        }
                    ),
                ),
                "previewed" => (
                    "info",
                    format!("{} 上次只跑到预演，还没真正发布", item.label),
                ),
                _ => ("info", format!("{} 还没发过", item.label)),
            };
            CheckItem {
                key: "ledger",
                status,
                message,
            }
        })
        .collect()
}

fn feedback_checks(
    platform: Option<Platform>,
    slug: &str,
    history: &[FeedbackRow],
    benchmarks: &[PlatformSummary],
    ledger_items: &[LedgerItem],
) -> Vec<CheckItem> {
    let mut out = Vec::new();
    if benchmarks.is_empty() {
        out.push(CheckItem {
            key: "baseline",
            status: "info",
            message: "还没有历史反馈样本：发布后先跑 `moonpub feedback add` 录第一批数据"
                .to_owned(),
        });
    }
    if let Some(target) = platform {
        let (status, message) = match benchmarks.iter().find(|summary| summary.platform == target) {
            Some(summary) => (
                "info",
                format!(
                    "{} 历史基准：{} 篇样本，平均观看 {}，平均互动率 {}",
                    target.label(),
                    summary.articles,
                    summary
                        .avg_views
                        .map(fmt_count)
                        .unwrap_or_else(|| "n/a".to_owned()),
                    format_rate_bp(summary.avg_engagement_rate_bp)
                ),
            ),
            None => ("info", format!("{} 还没有历史反馈样本", target.label())),
        };
        out.push(CheckItem {
            key: "baseline",
            status,
            message,
        });
    }
    if !history.is_empty() {
        out.push(CheckItem {
            key: "history",
            status: "info",
            message: format!("这篇已有 {} 条反馈记录，可作为本轮对照", history.len()),
        });
    }
    for item in ledger_items.iter().filter(|item| item.state == "published") {
        let has_feedback = history
            .iter()
            .any(|row| row.record.platform == item.platform);
        if !has_feedback {
            out.push(CheckItem {
                key: "feedback_gap",
                status: "info",
                message: format!(
                    "已发布到 {} 但还没录反馈 → moonpub feedback add {slug}.md --platform {} --views <n> --likes <n>",
                    item.label,
                    item.platform.id()
                ),
            });
        }
    }
    out
}

/// 经验回流的检查清单条目：有适用规范就提示逐条核对；只有最近参考
/// （其他平台）时明说不适用本平台；一条都没有时明说暂无并给录入命令，
/// 不冒充已有经验。
fn lesson_check(platform: Option<Platform>, lessons: &[BriefLesson]) -> CheckItem {
    if lessons.is_empty() {
        return CheckItem {
            key: "lessons",
            status: "info",
            message: "还没有发布过程经验：发布后用 `moonpub feedback lesson add --platform <id> --changed <改了什么> --why <为什么> --outcome <结果或待观察> --next <下次规范>` 记一条，下次 brief 自动回流"
                .to_owned(),
        };
    }
    if lessons.iter().all(|lesson| lesson.scope == "recent") {
        let target = platform.map(|p| p.label()).unwrap_or("目标平台");
        return CheckItem {
            key: "lessons",
            status: "info",
            message: format!(
                "{target} 还没有适用的发布经验规范；下方 {} 条是最近的其他平台经验，仅作参考",
                lessons.len()
            ),
        };
    }
    let platform_count = lessons.iter().filter(|l| l.scope == "platform").count();
    let general_count = lessons.iter().filter(|l| l.scope == "general").count();
    CheckItem {
        key: "lessons",
        status: "info",
        message: format!(
            "已回流 {} 条发布经验规范（本平台 {platform_count} 条、通用 {general_count} 条）：发布前逐条核对「下次规范」",
            lessons.len()
        ),
    }
}

struct SuggestInput<'a> {
    target: Option<Platform>,
    slug: &'a str,
    title: &'a str,
    latest: &'a [FeedbackRow],
    benchmarks: &'a [PlatformSummary],
    history: &'a [FeedbackRow],
    ledger_items: &'a [LedgerItem],
}

fn brief_suggestions(input: &SuggestInput<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let best = input
        .benchmarks
        .iter()
        .find(|summary| summary.avg_engagement_rate_bp.is_some());
    if let Some(best) = best {
        let rate = format_rate_bp(best.avg_engagement_rate_bp);
        out.push(format!(
            "按历史数据，下一轮优先发 {}（{}，{} 篇样本，平均互动率 {}）",
            best.label,
            best.platform.id(),
            best.articles,
            rate
        ));
        if let Some(target) = input.target
            && target != best.platform
        {
            let line = match input
                .benchmarks
                .iter()
                .find(|summary| summary.platform == target)
            {
                Some(summary) => format!(
                    "目标平台 {} 平均互动率 {}（{} 篇样本），低于 {} 的 {}——精力有限时先发 {}，或按清单优化后再发 {}",
                    target.label(),
                    format_rate_bp(summary.avg_engagement_rate_bp),
                    summary.articles,
                    best.label,
                    rate,
                    best.label,
                    target.label()
                ),
                None => format!(
                    "目标平台 {} 还没有历史数据，{} 是目前唯一有样本的平台",
                    target.label(),
                    best.label
                ),
            };
            out.push(line);
        }
    }
    if let Some(top) = top_reference_row(input.latest, input.target) {
        out.push(format!(
            "参考你互动率最高的《{}》（{}，{}）的标题句式和开头写法",
            top.record.display_title(),
            top.record.platform.label(),
            format_rate_bp(top.engagement_rate_bp)
        ));
    }
    push_title_advice(&mut out, input.title, input.target);
    if let Some(target) = input.target
        && let Some(summary) = input
            .benchmarks
            .iter()
            .find(|summary| summary.platform == target)
    {
        out.push(format!(
            "发布后对照：{} 平均观看 {}、平均互动率 {}——24 小时后录一次反馈看是否过线",
            target.label(),
            summary
                .avg_views
                .map(fmt_count)
                .unwrap_or_else(|| "n/a".to_owned()),
            format_rate_bp(summary.avg_engagement_rate_bp)
        ));
    }
    let published: Vec<Platform> = input
        .ledger_items
        .iter()
        .filter(|item| item.state == "published")
        .map(|item| item.platform)
        .collect();
    if !published.is_empty() {
        let labels: Vec<&str> = published.iter().map(|p| p.label()).collect();
        let rest: Vec<&str> = Platform::ALL
            .iter()
            .filter(|platform| !published.contains(platform))
            .map(|platform| platform.label())
            .collect();
        out.push(format!(
            "已发布平台不重复发：{}；未覆盖的平台：{}",
            labels.join(" / "),
            if rest.is_empty() {
                "无".to_owned()
            } else {
                rest.join(" / ")
            }
        ));
    }
    if input.history.is_empty() {
        let platform = input.target.map(|p| p.id()).unwrap_or("xhs");
        out.push(format!(
            "这篇还没有历史反馈：发布后 24 小时先录一次：moonpub feedback add {}.md --platform {platform} --views <n> --likes <n>",
            input.slug
        ));
    }
    out
}

fn push_title_advice(out: &mut Vec<String>, title: &str, target: Option<Platform>) {
    let units = title_len(title);
    let chars = title.chars().count();
    if target.is_none_or(|p| p == Platform::Xhs) && units > MAX_TITLE_UNITS {
        out.push(format!(
            "把标题压到 {MAX_TITLE_UNITS} 字以内再发小红书（当前 {units} 字）"
        ));
    }
    if target.is_none_or(|p| p == Platform::Wechat) && chars > TITLE_MAX_CHARS {
        out.push(format!(
            "公众号标题上限 {TITLE_MAX_CHARS} 字（当前 {chars} 字），先压缩标题"
        ));
    }
}

fn top_reference_row(latest: &[FeedbackRow], target: Option<Platform>) -> Option<&FeedbackRow> {
    if let Some(target) = target
        && let Some(row) = best_rate_row(latest, Some(target))
    {
        return Some(row);
    }
    best_rate_row(latest, None)
}

fn best_rate_row(latest: &[FeedbackRow], platform: Option<Platform>) -> Option<&FeedbackRow> {
    let mut rows: Vec<&FeedbackRow> = latest
        .iter()
        .filter(|row| row.engagement_rate_bp.is_some())
        .filter(|row| platform.is_none_or(|p| row.record.platform == p))
        .collect();
    rows.sort_by(|a, b| {
        b.engagement_rate_bp
            .cmp(&a.engagement_rate_bp)
            .then_with(|| b.interactions.cmp(&a.interactions))
            .then_with(|| a.record.slug.cmp(&b.record.slug))
    });
    rows.first().copied()
}

fn brief_lessons_text(lessons: &[BriefLesson]) -> String {
    let mut out = format!("\n▎发布经验回流（{} 条）\n", lessons.len());
    if lessons.is_empty() {
        out.push_str(
            "  （暂无发布过程经验；发布后用 `moonpub feedback lesson add` 记四要素，下次 brief 自动带出）\n",
        );
    }
    for lesson in lessons {
        let scope = match lesson.scope {
            "platform" => "本平台",
            "general" => "通用",
            _ => "最近参考·其他平台",
        };
        let slug = lesson
            .record
            .slug
            .as_deref()
            .map(|slug| format!(" · {slug}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "  - [{}·{}]{}\n",
            lesson.record.platform_id(),
            scope,
            slug
        ));
        out.push_str(&lesson_lines(&lesson.record, "    "));
        out.push('\n');
    }
    out
}

fn brief_text(data: &BriefData) -> String {
    let mut out = String::new();
    out.push_str("发布前数据体检（feedback brief）\n");
    out.push_str("========================================\n");
    out.push_str(&format!("文章：{}（{}）\n", data.title, data.slug));
    out.push_str(&format!("文件：{}\n", data.article));
    let scope = data
        .platform
        .map(|p| format!("{}（{}）", p.label(), p.id()))
        .unwrap_or_else(|| "全部平台".to_owned());
    out.push_str(&format!("目标平台：{scope}\n"));
    if let Some(warning) = &data.ledger_warning {
        out.push_str(&format!("⚠ {warning}\n"));
    }
    out.push_str("\n▎统一台账\n");
    if data.ledger.is_empty() {
        out.push_str("  （还没有这篇的发布记录）\n");
    }
    for item in &data.ledger {
        let at = item
            .at_human
            .as_deref()
            .map(|s| format!(" · {s}"))
            .unwrap_or_default();
        let url = item
            .url
            .as_deref()
            .map(|u| format!(" · {u}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "  - {}（{}）：{}{}{}\n",
            item.label,
            item.platform.id(),
            item.state_text,
            at,
            url
        ));
    }
    out.push_str(&format!("\n▎本篇历史反馈（{} 条）\n", data.history.len()));
    if data.history.is_empty() {
        out.push_str("  （暂无）\n");
    }
    for row in &data.history {
        out.push_str(&format!(
            "  - [{}] {} · {}\n",
            row.record.platform.id(),
            row.record.display_title(),
            metrics_line(row)
        ));
    }
    out.push_str("\n▎平台基准（最新反馈快照）\n");
    if data.benchmarks.is_empty() {
        out.push_str("  （还没有任何反馈样本）\n");
    }
    for (index, summary) in data.benchmarks.iter().enumerate() {
        out.push_str(&format!(
            "  {}. {}（{}）｜{} 篇｜平均观看 {}｜平均互动率 {}\n",
            index + 1,
            summary.label,
            summary.platform.id(),
            summary.articles,
            summary
                .avg_views
                .map(fmt_count)
                .unwrap_or_else(|| "n/a".to_owned()),
            format_rate_bp(summary.avg_engagement_rate_bp)
        ));
    }
    if let Some(best) = data.recommended_platform {
        out.push_str(&format!(
            "  推荐发布平台：{}（{}）\n",
            best.label(),
            best.id()
        ));
    }
    out.push_str(&brief_lessons_text(&data.lessons));
    out.push_str("\n▎发布前检查清单\n");
    for item in &data.checklist {
        out.push_str(&format!(
            "  [{}] {}：{}\n",
            item.status, item.key, item.message
        ));
    }
    out.push_str("\n▎优化建议\n");
    if data.suggestions.is_empty() {
        out.push_str("  （暂无）\n");
    }
    for (index, suggestion) in data.suggestions.iter().enumerate() {
        out.push_str(&format!("  {}. {suggestion}\n", index + 1));
    }
    out.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::{FeedbackRecord, append_record, feedback_path};
    use crate::publish_ledger::{PublishRecord, ledger_path};
    use crate::receipt::Execution;
    use crate::test_helpers::{create_file, temp_root};

    fn record(slug: &str, platform: Platform, views: u64, likes: u64) -> FeedbackRecord {
        FeedbackRecord {
            slug: slug.to_owned(),
            title: format!("标题-{slug}"),
            platform,
            url: None,
            views: Some(views),
            likes: Some(likes),
            comments: Some(0),
            collects: Some(0),
            shares: None,
            note: String::new(),
            recorded_at: 10,
        }
    }

    #[test]
    fn brief_flags_overlong_xhs_title_and_uses_platform_benchmarks() {
        let root = temp_root("feedback-brief-xhs").unwrap();
        let article = root.join("demo.md");
        create_file(
            &article,
            "---\ntitle: 这是一个非常非常非常非常长的小红书标题超过二十字\n---\n\n正文\n",
        )
        .unwrap();
        append_record(
            &feedback_path(&root),
            &record("demo", Platform::Xhs, 400, 20),
        )
        .unwrap();
        append_record(
            &feedback_path(&root),
            &record("other", Platform::Bili, 900, 90),
        )
        .unwrap();
        append_record(
            &feedback_path(&root),
            &record("other2", Platform::Bili, 1100, 110),
        )
        .unwrap();

        let output = run_brief(&root, Path::new("demo.md"), Some(Platform::Xhs), false).unwrap();
        assert!(output.contains("目标平台：小红书（xhs）"), "{output}");
        assert!(output.contains("[warn] title"), "{output}");
        assert!(output.contains("当前"), "{output}");
        assert!(output.contains("[info] baseline"), "{output}");
        assert!(output.contains("小红书 历史基准"), "{output}");
        assert!(
            output.contains("推荐发布平台：哔哩哔哩（bili）"),
            "{output}"
        );
        assert!(output.contains("[info] history"), "{output}");
        assert!(!output.contains("已发布平台不重复发"), "{output}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn brief_reports_ledger_conflicts_missing_feedback_and_json() {
        let root = temp_root("feedback-brief-ledger").unwrap();
        let article = root.join("demo.md");
        create_file(
            &article,
            "---\ntitle: 合规标题\ndigest: 一句摘要\ncover: missing.png\n---\n\n正文\n",
        )
        .unwrap();
        let mut ledger = Ledger::default();
        ledger.record(PublishRecord {
            slug: "demo".to_owned(),
            platform: Platform::Wechat,
            execution: Execution::Published,
            url: Some("https://mp.example/1".to_owned()),
            detail: "人工标记".to_owned(),
            at: 1_700_000_000,
        });
        ledger.record(PublishRecord {
            slug: "demo".to_owned(),
            platform: Platform::Xhs,
            execution: Execution::PackageReady,
            url: None,
            detail: "包已就绪".to_owned(),
            at: 1_700_000_000,
        });
        ledger.save(&ledger_path(&root)).unwrap();

        let output = run_brief(&root, Path::new("demo.md"), None, false).unwrap();
        assert!(output.contains("已发布到 微信公众号"), "{output}");
        assert!(
            output.contains("MOONPUB_PUBLISH_IGNORE_LEDGER=1"),
            "{output}"
        );
        assert!(
            output.contains("小红书 上次停在待人工核实/待发布"),
            "{output}"
        );
        assert!(output.contains("cover 指向不存在的文件"), "{output}");
        assert!(output.contains("feedback_gap"), "{output}");
        assert!(
            output.contains("已发布平台不重复发：微信公众号"),
            "{output}"
        );

        let json = run_brief(&root, Path::new("demo.md"), Some(Platform::Xhs), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schema"], "feedback-brief/v1");
        assert_eq!(value["slug"], "demo");
        assert_eq!(value["platform"], "xhs");
        assert_eq!(value["ledger"].as_array().unwrap().len(), 1);
        assert_eq!(value["ledger"][0]["state"], "package_ready");
        assert!(
            value["checklist"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["key"] == "baseline")
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn brief_without_any_data_still_gives_actionable_checklist() {
        let root = temp_root("feedback-brief-empty").unwrap();
        let article = root.join("demo.md");
        create_file(
            &article,
            "---\ntitle: 合规标题\ndigest: 摘要\ncover: https://img.example/c.png\n---\n\n正文\n",
        )
        .unwrap();
        let output = run_brief(&root, Path::new("demo.md"), None, false).unwrap();
        assert!(output.contains("[ok] title"), "{output}");
        assert!(output.contains("[ok] digest"), "{output}");
        assert!(output.contains("[ok] cover"), "{output}");
        assert!(output.contains("还没有历史反馈样本"), "{output}");
        assert!(output.contains("这篇还没有历史反馈"), "{output}");
        assert!(output.contains("feedback add demo.md"), "{output}");
        std::fs::remove_dir_all(root).unwrap();
    }

    fn lesson_record(
        platform: Option<Platform>,
        next_rule: &str,
        at: i64,
    ) -> crate::feedback::lesson::LessonRecord {
        crate::feedback::lesson::LessonRecord {
            slug: Some("old-post".to_owned()),
            title: String::new(),
            platform,
            changed: "漏配音乐删掉重发".to_owned(),
            why: "平台规则".to_owned(),
            why_kind: Some("rule".to_owned()),
            outcome: "重发后正常".to_owned(),
            next_rule: next_rule.to_owned(),
            recorded_at: at,
        }
    }

    #[test]
    fn brief_reflows_platform_lessons_before_general_ones() {
        use crate::feedback::lesson::{append_lesson, lessons_path};
        let root = temp_root("feedback-brief-lessons").unwrap();
        create_file(
            &root.join("demo.md"),
            "---\ntitle: 合规标题\ndigest: 摘要\n---\n\n正文\n",
        )
        .unwrap();
        let path = lessons_path(&root);
        append_lesson(
            &path,
            &lesson_record(Some(Platform::Xhs), "小红书标题压到 20 字内", 30),
        )
        .unwrap();
        append_lesson(&path, &lesson_record(None, "AI 声明逐平台核查", 20)).unwrap();
        append_lesson(
            &path,
            &lesson_record(Some(Platform::Douyin), "抖音图文发布前必须配热门音乐", 10),
        )
        .unwrap();

        let output = run_brief(&root, Path::new("demo.md"), Some(Platform::Douyin), false).unwrap();
        assert!(output.contains("▎发布经验回流（2 条）"), "{output}");
        assert!(
            output.contains("下次规范：抖音图文发布前必须配热门音乐"),
            "{output}"
        );
        assert!(output.contains("[douyin·本平台]"), "{output}");
        assert!(output.contains("[all·通用]"), "{output}");
        assert!(
            !output.contains("小红书标题压到"),
            "其他平台规范不混入适用回流：{output}"
        );
        assert!(
            output.find("抖音图文").unwrap() < output.find("AI 声明").unwrap(),
            "本平台在通用之前：{output}"
        );
        assert!(output.contains("[info] lessons"), "{output}");
        assert!(output.contains("本平台 1 条、通用 1 条"), "{output}");

        let json = run_brief(&root, Path::new("demo.md"), Some(Platform::Douyin), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let lessons = value["lessons"].as_array().unwrap();
        assert_eq!(lessons.len(), 2);
        assert_eq!(lessons[0]["scope"], "platform");
        assert_eq!(lessons[0]["platform"], "douyin");
        assert_eq!(lessons[0]["next_rule"], "抖音图文发布前必须配热门音乐");
        assert_eq!(lessons[0]["changed"], "漏配音乐删掉重发");
        assert_eq!(lessons[1]["scope"], "general");
        assert!(lessons[1]["platform"].is_null());
        assert!(
            value["lessons_path"]
                .as_str()
                .unwrap()
                .ends_with("publish-lessons.jsonl")
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn brief_without_lessons_degrades_honestly_and_recent_is_labeled() {
        use crate::feedback::lesson::{append_lesson, lessons_path};
        let root = temp_root("feedback-brief-no-lessons").unwrap();
        create_file(
            &root.join("demo.md"),
            "---\ntitle: 合规标题\ndigest: 摘要\n---\n\n正文\n",
        )
        .unwrap();
        // 无 lesson：不报错、空数组、明说暂无，不冒充有经验。
        let output = run_brief(&root, Path::new("demo.md"), Some(Platform::Douyin), false).unwrap();
        assert!(output.contains("▎发布经验回流（0 条）"), "{output}");
        assert!(output.contains("暂无发布过程经验"), "{output}");
        assert!(output.contains("还没有发布过程经验"), "{output}");
        let json = run_brief(&root, Path::new("demo.md"), Some(Platform::Douyin), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["lessons"].as_array().unwrap().len(), 0);

        // 只有其他平台经验：作为最近参考带出并明确标注，不冒充本平台规范。
        append_lesson(
            &lessons_path(&root),
            &lesson_record(Some(Platform::Xhs), "小红书标题压到 20 字内", 10),
        )
        .unwrap();
        let output = run_brief(&root, Path::new("demo.md"), Some(Platform::Douyin), false).unwrap();
        assert!(output.contains("[xhs·最近参考·其他平台]"), "{output}");
        assert!(output.contains("仅作参考"), "{output}");
        let json = run_brief(&root, Path::new("demo.md"), Some(Platform::Douyin), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["lessons"][0]["scope"], "recent");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn brief_missing_article_is_an_error() {
        let root = temp_root("feedback-brief-missing").unwrap();
        let err = run_brief(&root, Path::new("nope.md"), None, false).unwrap_err();
        assert!(err.to_string().contains("nope.md"), "{err}");
        std::fs::remove_dir_all(root).unwrap();
    }
}
