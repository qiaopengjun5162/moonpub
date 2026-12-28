//! 发布后反馈回收与复盘（`moonpub feedback`）。
//!
//! 闭环：发布 → 录入各平台反馈（观看 / 点赞 / 评论 / 收藏 / 分享）→ `report`
//! 复盘 → 下一次发布前用 `brief` 按历史数据做体检和优化建议。数据落在
//! `<articles>/.moonpub/feedback.jsonl`（append-only，每次录入是一条快照），
//! 通过 `(slug, platform)` 与统一发布台账 `publish-ledger.json` 关联。
//! 本模块只读写本地文件，不访问任何平台接口，也不替用户自动发帖。

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::article::{
    article_slug, extract_title_from_body, parse_frontmatter, resolve_article_path,
};
use crate::error::AppError;
use crate::publish_ledger::{self, Ledger, Platform, ledger_path, unix_now};

mod brief;
mod cli;
pub(crate) mod lesson;
mod report;
mod store;
mod sync;

pub(crate) use cli::parse_feedback_command;
pub use lesson::LessonDraft;
pub(crate) use report::{GrowthRow, MissingFeedback, PlatformSummary, ReportData, build_report};
pub use store::FeedbackRecord;
pub(crate) use store::{append_record, feedback_path, latest_records, load_records};

pub(crate) const DEFAULT_LIST_LIMIT: usize = 20;
pub(crate) const DEFAULT_TOP: usize = 5;

/// `feedback add` 的原始参数：路径还没解析，slug / 标题 / 链接都留到执行时补齐。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackDraft {
    pub article: PathBuf,
    pub platform: Platform,
    pub url: Option<String>,
    pub views: Option<u64>,
    pub likes: Option<u64>,
    pub comments: Option<u64>,
    pub collects: Option<u64>,
    pub shares: Option<u64>,
    pub note: String,
}

/// 复盘窗口。只做「最近 N 天」的确定性算术，不预测、不外推。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Days7,
    Days30,
}

impl Window {
    pub fn days(self) -> i64 {
        match self {
            Self::Days7 => 7,
            Self::Days30 => 30,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Days7 => "7d",
            Self::Days30 => "30d",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedbackCommand {
    Add(FeedbackDraft),
    List {
        platform: Option<Platform>,
        slug: Option<String>,
        limit: usize,
    },
    Report {
        platform: Option<Platform>,
        top: usize,
        window: Option<Window>,
    },
    Brief {
        article: PathBuf,
        platform: Option<Platform>,
    },
    SyncXhs {
        report: PathBuf,
        apply: bool,
        match_title: bool,
    },
    LessonAdd(LessonDraft),
    LessonList {
        platform: Option<Platform>,
        slug: Option<String>,
        limit: usize,
    },
}

pub(crate) fn run_feedback(
    articles_dir: &Path,
    command: &FeedbackCommand,
    json: bool,
) -> Result<String, AppError> {
    match command {
        FeedbackCommand::Add(draft) => run_add(articles_dir, draft, json),
        FeedbackCommand::List {
            platform,
            slug,
            limit,
        } => run_list(articles_dir, *platform, slug.as_deref(), *limit, json),
        FeedbackCommand::Report {
            platform,
            top,
            window,
        } => report::run_report(articles_dir, *platform, *top, *window, json),
        FeedbackCommand::Brief { article, platform } => {
            brief::run_brief(articles_dir, article, *platform, json)
        }
        FeedbackCommand::SyncXhs {
            report,
            apply,
            match_title,
        } => sync::run_sync(articles_dir, report, *apply, *match_title, json),
        FeedbackCommand::LessonAdd(draft) => lesson::run_lesson_add(articles_dir, draft, json),
        FeedbackCommand::LessonList {
            platform,
            slug,
            limit,
        } => lesson::run_lesson_list(articles_dir, *platform, slug.as_deref(), *limit, json),
    }
}

/// 一条反馈快照 + 派生指标（互动量、互动率），列表与报告共用同一套口径。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct FeedbackRow {
    #[serde(flatten)]
    pub record: FeedbackRecord,
    pub interactions: u64,
    pub engagement_rate_bp: Option<u64>,
}

impl FeedbackRow {
    pub(crate) fn from_record(record: FeedbackRecord) -> Self {
        let interactions = record.interactions();
        let engagement_rate_bp = record.engagement_rate_bp();
        Self {
            record,
            interactions,
            engagement_rate_bp,
        }
    }
}

/// 万分比 → 百分比文本；观看数未知时显示 `n/a`，不编造 0%。
pub(crate) fn format_rate_bp(bp: Option<u64>) -> String {
    match bp {
        Some(bp) => format!("{:.2}%", bp as f64 / 100.0),
        None => "n/a".to_owned(),
    }
}

pub(crate) fn fmt_count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(crate) fn metrics_line(row: &FeedbackRow) -> String {
    let record = &row.record;
    let mut parts = Vec::new();
    for (label, value) in [
        ("views", record.views),
        ("likes", record.likes),
        ("comments", record.comments),
        ("collects", record.collects),
        ("shares", record.shares),
    ] {
        if let Some(value) = value {
            parts.push(format!("{label}={value}"));
        }
    }
    parts.push(format!("互动={}", row.interactions));
    if row.engagement_rate_bp.is_some() {
        parts.push(format!("互动率={}", format_rate_bp(row.engagement_rate_bp)));
    }
    parts.join(" ")
}

/// 读全部快照，每个 `(slug, platform)` 只留最新一条，再按平台过滤。
pub(crate) fn load_latest_filtered(
    articles_dir: &Path,
    platform: Option<Platform>,
) -> Result<Vec<FeedbackRecord>, AppError> {
    let path = feedback_path(articles_dir);
    let all = load_records(&path)?;
    let mut latest = latest_records(&all);
    if let Some(platform) = platform {
        latest.retain(|record| record.platform == platform);
    }
    Ok(latest)
}

pub(crate) fn json_pretty<T: Serialize>(value: &T, path: &Path) -> Result<String, AppError> {
    serde_json::to_string_pretty(value).map_err(|e| AppError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::other(e),
    })
}

pub(crate) fn article_title(
    articles_dir: &Path,
    article: &Path,
    slug: &str,
) -> Result<String, AppError> {
    let path = resolve_article_path(articles_dir, article);
    let raw = fs::read_to_string(&path).map_err(|source| AppError::Io {
        path: path.clone(),
        source,
    })?;
    let front = parse_frontmatter(&raw);
    let title = front
        .title
        .filter(|title| !title.trim().is_empty())
        .or_else(|| extract_title_from_body(&raw))
        .unwrap_or_else(|| slug.to_owned());
    Ok(title.trim().to_owned())
}

fn run_add(articles_dir: &Path, draft: &FeedbackDraft, json: bool) -> Result<String, AppError> {
    let slug = article_slug(&draft.article)?;
    let title = article_title(articles_dir, &draft.article, &slug)?;
    let (ledger, ledger_warning) = Ledger::load(&ledger_path(articles_dir));
    let url = draft.url.clone().or_else(|| {
        ledger
            .get(&slug, draft.platform)
            .and_then(|record| record.url.clone())
    });
    let record = FeedbackRecord {
        slug: slug.clone(),
        title,
        platform: draft.platform,
        url,
        views: draft.views,
        likes: draft.likes,
        comments: draft.comments,
        collects: draft.collects,
        shares: draft.shares,
        note: draft.note.trim().to_owned(),
        recorded_at: unix_now(),
    };
    let path = feedback_path(articles_dir);
    append_record(&path, &record)?;
    let row = FeedbackRow::from_record(record);
    if json {
        let payload = AddJson {
            schema: "feedback-add/v1",
            path: path.display().to_string(),
            ledger_warning: ledger_warning.as_deref(),
            record: &row,
        };
        return json_pretty(&payload, &path);
    }
    let mut out = String::new();
    if let Some(warning) = &ledger_warning {
        out.push_str(&format!("⚠ {warning}\n"));
    }
    out.push_str(&format!(
        "已记录反馈：{} · {}（{}）\n",
        row.record.slug,
        row.record.platform.label(),
        row.record.platform.id()
    ));
    out.push_str(&format!("  {}\n", metrics_line(&row)));
    if let Some(url) = &row.record.url {
        out.push_str(&format!("  链接：{url}\n"));
    }
    if !row.record.note.is_empty() {
        out.push_str(&format!("  备注：{}\n", row.record.note));
    }
    out.push_str(&format!("  文件：{}", path.display()));
    Ok(out)
}

#[derive(Serialize)]
struct AddJson<'a> {
    schema: &'static str,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ledger_warning: Option<&'a str>,
    record: &'a FeedbackRow,
}

fn run_list(
    articles_dir: &Path,
    platform: Option<Platform>,
    slug: Option<&str>,
    limit: usize,
    json: bool,
) -> Result<String, AppError> {
    let needle = slug.map(str::to_lowercase);
    let mut rows: Vec<FeedbackRow> = load_latest_filtered(articles_dir, platform)?
        .into_iter()
        .filter(|record| {
            needle
                .as_deref()
                .is_none_or(|needle| record.slug.to_lowercase().contains(needle))
        })
        .map(FeedbackRow::from_record)
        .collect();
    rows.sort_by(|a, b| {
        b.record
            .recorded_at
            .cmp(&a.record.recorded_at)
            .then_with(|| a.record.slug.cmp(&b.record.slug))
            .then_with(|| a.record.platform.id().cmp(b.record.platform.id()))
    });
    let total = rows.len();
    rows.truncate(limit);
    let path = feedback_path(articles_dir);
    if json {
        let payload = ListJson {
            schema: "feedback-list/v1",
            path: path.display().to_string(),
            total,
            records: &rows,
        };
        return json_pretty(&payload, &path);
    }
    let mut out = format!("feedback · {total} 条最新反馈");
    if total > rows.len() {
        out.push_str(&format!("（显示前 {} 条）", rows.len()));
    }
    out.push('\n');
    if rows.is_empty() {
        out.push_str(
            "  （暂无记录；先用 `moonpub feedback add <article.md> --platform <id> --views <n> --likes <n>` 录一条）",
        );
        return Ok(out.trim_end().to_owned());
    }
    for row in &rows {
        out.push_str(&format!(
            "- [{}] {}（{}）\n",
            row.record.platform.id(),
            row.record.display_title(),
            row.record.slug
        ));
        out.push_str(&format!("  {}\n", metrics_line(row)));
        out.push_str(&format!(
            "  记录于 {}\n",
            publish_ledger::stamp(row.record.recorded_at)
        ));
        if let Some(url) = &row.record.url {
            out.push_str(&format!("  {url}\n"));
        }
        if !row.record.note.is_empty() {
            out.push_str(&format!("  备注：{}\n", row.record.note));
        }
    }
    Ok(out.trim_end().to_owned())
}

#[derive(Serialize)]
struct ListJson<'a> {
    schema: &'static str,
    path: String,
    total: usize,
    records: &'a [FeedbackRow],
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::publish_ledger::{PublishRecord, stamp};
    use crate::receipt::Execution;
    use crate::test_helpers::{create_file, temp_root};

    fn draft(article: &str, platform: Platform) -> FeedbackDraft {
        FeedbackDraft {
            article: PathBuf::from(article),
            platform,
            url: None,
            views: Some(1200),
            likes: Some(30),
            comments: Some(5),
            collects: Some(8),
            shares: None,
            note: "评论在问教程".to_owned(),
        }
    }

    fn add_article(root: &Path, slug: &str, title: &str) -> PathBuf {
        let article = root.join(format!("{slug}.md"));
        create_file(&article, &format!("---\ntitle: {title}\n---\n\n正文\n")).unwrap();
        article
    }

    #[test]
    fn add_records_title_metrics_and_falls_back_to_ledger_url() {
        let root = temp_root("feedback-add").unwrap();
        add_article(&root, "demo", "演示标题");
        let mut ledger = Ledger::default();
        ledger.record(PublishRecord {
            slug: "demo".to_owned(),
            platform: Platform::Xhs,
            execution: Execution::Published,
            url: Some("https://xhs.example/1".to_owned()),
            detail: "published".to_owned(),
            at: 1_700_000_000,
        });
        ledger.save(&ledger_path(&root)).unwrap();

        let output = run_add(&root, &draft("demo.md", Platform::Xhs), false).unwrap();
        assert!(output.contains("已记录反馈：demo"), "{output}");
        assert!(output.contains("views=1200"), "{output}");
        assert!(output.contains("互动=43"), "{output}");
        assert!(output.contains("互动率=3.58%"), "{output}");
        assert!(output.contains("https://xhs.example/1"), "{output}");

        let records = load_records(&feedback_path(&root)).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].title, "演示标题");
        assert_eq!(records[0].url.as_deref(), Some("https://xhs.example/1"));
        assert_eq!(records[0].recorded_at, unix_now());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn add_missing_article_is_an_error_and_writes_nothing() {
        let root = temp_root("feedback-add-missing").unwrap();
        let err = run_add(&root, &draft("nope.md", Platform::Xhs), false).unwrap_err();
        assert!(err.to_string().contains("nope.md"), "{err}");
        assert!(load_records(&feedback_path(&root)).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn add_json_emits_structured_record_with_derived_metrics() {
        let root = temp_root("feedback-add-json").unwrap();
        add_article(&root, "demo", "演示标题");
        let output = run_add(&root, &draft("demo.md", Platform::Bili), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["schema"], "feedback-add/v1");
        assert_eq!(value["record"]["slug"], "demo");
        assert_eq!(value["record"]["platform"], "bili");
        assert_eq!(value["record"]["interactions"], 43);
        assert_eq!(value["record"]["engagement_rate_bp"], 358);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn list_collapses_snapshots_filters_and_orders_newest_first() {
        let root = temp_root("feedback-list").unwrap();
        add_article(&root, "alpha", "甲");
        add_article(&root, "beta", "乙");
        let path = feedback_path(&root);
        for (slug, platform, views, at) in [
            ("alpha", Platform::Xhs, 100, 10),
            ("beta", Platform::Bili, 200, 20),
            ("alpha", Platform::Xhs, 400, 30),
        ] {
            let record = FeedbackRecord {
                slug: slug.to_owned(),
                title: slug.to_owned(),
                platform,
                url: None,
                views: Some(views),
                likes: Some(4),
                comments: None,
                collects: None,
                shares: None,
                note: String::new(),
                recorded_at: at,
            };
            append_record(&path, &record).unwrap();
        }

        let output = run_list(&root, None, None, 10, false).unwrap();
        assert!(output.contains("feedback · 2 条最新反馈"), "{output}");
        let alpha_pos = output.find("alpha").unwrap();
        let beta_pos = output.find("beta").unwrap();
        assert!(alpha_pos < beta_pos, "最新的快照排最前：{output}");
        assert!(output.contains("views=400"), "同篇同平台取最新：{output}");
        assert!(!output.contains("views=100"), "{output}");

        let filtered = run_list(&root, Some(Platform::Bili), Some("BET"), 10, false).unwrap();
        assert!(filtered.contains("beta"), "{filtered}");
        assert!(!filtered.contains("alpha"), "{filtered}");

        let limited = run_list(&root, None, None, 1, false).unwrap();
        assert!(limited.contains("显示前 1 条"), "{limited}");

        let json = run_list(&root, Some(Platform::Xhs), None, 10, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schema"], "feedback-list/v1");
        assert_eq!(value["total"], 1);
        assert_eq!(value["records"][0]["views"], 400);
        assert_eq!(value["records"][0]["engagement_rate_bp"], 100);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn list_without_records_prints_the_add_hint() {
        let root = temp_root("feedback-empty").unwrap();
        let output = run_list(&root, None, None, 10, false).unwrap();
        assert!(output.contains("暂无记录"), "{output}");
        assert!(output.contains("feedback add"), "{output}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rate_and_count_formatting_is_deterministic() {
        assert_eq!(format_rate_bp(Some(358)), "3.58%");
        assert_eq!(format_rate_bp(Some(0)), "0.00%");
        assert_eq!(format_rate_bp(None), "n/a");
        assert_eq!(fmt_count(0), "0");
        assert_eq!(fmt_count(999), "999");
        assert_eq!(fmt_count(1200), "1,200");
        assert_eq!(fmt_count(1_234_567), "1,234,567");
    }

    #[test]
    fn stamp_is_used_for_display_timestamps() {
        assert_eq!(stamp(0), "1970-01-01 00:00 UTC");
    }
}
