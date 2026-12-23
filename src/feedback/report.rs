//! `feedback report`：把最新反馈快照汇总成平台对比、文章榜单和下一轮优化建议。
//!
//! 所有排序与平均都只统计「有值的字段」：观看数未知的记录不参与平均观看和互动率，
//! 缺值不按 0 处理——否则一条没拿到播放量的记录会把整体互动率抬高。

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

use crate::error::AppError;
use crate::publish_ledger::{Ledger, Platform, ledger_path, unix_now};
use crate::receipt::Execution;

use super::{
    FeedbackRecord, FeedbackRow, Window, fmt_count, format_rate_bp, json_pretty,
    load_latest_filtered, load_records, metrics_line,
};

/// 单个平台的汇总。`avg_*` 只对有该字段的记录求平均。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PlatformSummary {
    pub platform: Platform,
    pub label: &'static str,
    pub articles: usize,
    pub total_views: u64,
    pub total_interactions: u64,
    pub avg_views: Option<u64>,
    pub avg_engagement_rate_bp: Option<u64>,
}

/// 统一台账里已发布、但反馈文件里还没有对应快照的条目。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct MissingFeedback {
    pub slug: String,
    pub platform: Platform,
    pub label: &'static str,
}

/// 一个 (slug, platform) 在窗口内的首尾变化。只算两边都有观看数的记录。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct GrowthRow {
    pub slug: String,
    pub platform: Platform,
    pub title: String,
    pub from_views: u64,
    pub to_views: u64,
    pub delta_views: i64,
    pub from_likes: u64,
    pub to_likes: u64,
    pub delta_likes: i64,
    pub snapshots: usize,
    pub span_days: i64,
}

#[derive(Debug, Serialize)]
pub(crate) struct ReportData {
    pub path: String,
    pub records: usize,
    pub platforms: Vec<PlatformSummary>,
    pub top_by_views: Vec<FeedbackRow>,
    pub top_by_engagement: Vec<FeedbackRow>,
    pub missing_feedback: Vec<MissingFeedback>,
    pub suggestions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub growth: Vec<GrowthRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ledger_warning: Option<String>,
}

#[derive(Serialize)]
struct ReportJson<'a> {
    schema: &'static str,
    #[serde(flatten)]
    data: &'a ReportData,
}

pub(crate) fn run_report(
    articles_dir: &Path,
    platform: Option<Platform>,
    top: usize,
    window: Option<Window>,
    json: bool,
) -> Result<String, AppError> {
    let data = build_report(articles_dir, platform, top, window)?;
    let path = super::feedback_path(articles_dir);
    if json {
        let payload = ReportJson {
            schema: "feedback-report/v1",
            data: &data,
        };
        return json_pretty(&payload, &path);
    }
    Ok(report_text(&data, platform))
}

pub(crate) fn build_report(
    articles_dir: &Path,
    platform: Option<Platform>,
    top: usize,
    window: Option<Window>,
) -> Result<ReportData, AppError> {
    let rows: Vec<FeedbackRow> = load_latest_filtered(articles_dir, platform)?
        .into_iter()
        .map(FeedbackRow::from_record)
        .collect();
    let platforms = summarize_platforms(&rows);
    let top_by_views = top_by_views(&rows, top);
    let top_by_engagement = top_by_engagement(&rows, top);
    let (missing_feedback, ledger_warning) = missing_feedback(articles_dir, platform, &rows)?;
    let suggestions = report_suggestions(
        &rows,
        &platforms,
        &top_by_views,
        &top_by_engagement,
        &missing_feedback,
    );
    let growth = match window {
        Some(window) => {
            let all = load_records(&super::feedback_path(articles_dir))?;
            window_growth(&all, window, platform, unix_now())
        }
        None => Vec::new(),
    };
    Ok(ReportData {
        path: super::feedback_path(articles_dir).display().to_string(),
        records: rows.len(),
        platforms,
        top_by_views,
        top_by_engagement,
        missing_feedback,
        suggestions,
        window: window.map(Window::label),
        growth,
        ledger_warning,
    })
}

/// 窗口内每个 (slug, platform) 只取首尾两条快照算差。快照不足两条的
/// 明确不算增长——一条快照看不出变化，硬算会等于 0，那是假事实。
fn window_growth(
    records: &[FeedbackRecord],
    window: Window,
    platform: Option<Platform>,
    now: i64,
) -> Vec<GrowthRow> {
    let cutoff = now.saturating_sub(window.days() * 86_400);
    let mut groups: HashMap<(&str, &str), Vec<&FeedbackRecord>> = HashMap::new();
    for record in records {
        if record.recorded_at < cutoff || platform.is_some_and(|p| p != record.platform) {
            continue;
        }
        groups
            .entry((record.slug.as_str(), record.platform.id()))
            .or_default()
            .push(record);
    }
    let mut out: Vec<GrowthRow> = groups
        .into_values()
        .filter_map(|mut group| {
            if group.len() < 2 {
                return None;
            }
            group.sort_by_key(|record| record.recorded_at);
            let first = group[0];
            let last = group[group.len() - 1];
            let from_views = first.views?;
            let to_views = last.views?;
            let from_likes = first.likes.unwrap_or(0);
            let to_likes = last.likes.unwrap_or(0);
            Some(GrowthRow {
                slug: first.slug.clone(),
                platform: first.platform,
                title: last.display_title().to_owned(),
                from_views,
                to_views,
                delta_views: to_views as i64 - from_views as i64,
                from_likes,
                to_likes,
                delta_likes: to_likes as i64 - from_likes as i64,
                snapshots: group.len(),
                span_days: (last.recorded_at - first.recorded_at) / 86_400,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.delta_views
            .cmp(&a.delta_views)
            .then_with(|| a.slug.cmp(&b.slug))
            .then_with(|| a.platform.id().cmp(b.platform.id()))
    });
    out
}

/// 按平台汇总，并按平均互动率降序、总观看降序排列。
pub(crate) fn summarize_platforms(rows: &[FeedbackRow]) -> Vec<PlatformSummary> {
    let mut out = Vec::new();
    for &platform in Platform::ALL {
        let group: Vec<&FeedbackRow> = rows
            .iter()
            .filter(|row| row.record.platform == platform)
            .collect();
        if group.is_empty() {
            continue;
        }
        out.push(platform_summary(platform, &group));
    }
    out.sort_by(|a, b| {
        let ka = (
            a.avg_engagement_rate_bp.is_some(),
            a.avg_engagement_rate_bp.unwrap_or(0),
        );
        let kb = (
            b.avg_engagement_rate_bp.is_some(),
            b.avg_engagement_rate_bp.unwrap_or(0),
        );
        kb.cmp(&ka)
            .then_with(|| b.total_views.cmp(&a.total_views))
            .then_with(|| a.platform.id().cmp(b.platform.id()))
    });
    out
}

fn platform_summary(platform: Platform, group: &[&FeedbackRow]) -> PlatformSummary {
    let views: Vec<u64> = group.iter().filter_map(|row| row.record.views).collect();
    let rates: Vec<u64> = group
        .iter()
        .filter_map(|row| row.engagement_rate_bp)
        .collect();
    PlatformSummary {
        platform,
        label: platform.label(),
        articles: group.len(),
        total_views: views.iter().copied().fold(0u64, u64::saturating_add),
        total_interactions: group
            .iter()
            .map(|row| row.interactions)
            .fold(0u64, u64::saturating_add),
        avg_views: mean(&views),
        avg_engagement_rate_bp: mean(&rates),
    }
}

fn mean(values: &[u64]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let sum: u128 = values.iter().map(|&value| u128::from(value)).sum();
    Some((sum / values.len() as u128) as u64)
}

fn top_by_views(rows: &[FeedbackRow], top: usize) -> Vec<FeedbackRow> {
    let mut ranked: Vec<&FeedbackRow> = rows
        .iter()
        .filter(|row| row.record.views.is_some())
        .collect();
    ranked.sort_by(|a, b| {
        b.record
            .views
            .cmp(&a.record.views)
            .then_with(|| b.interactions.cmp(&a.interactions))
            .then_with(|| a.record.slug.cmp(&b.record.slug))
    });
    ranked.into_iter().take(top).cloned().collect()
}

fn top_by_engagement(rows: &[FeedbackRow], top: usize) -> Vec<FeedbackRow> {
    let mut ranked: Vec<&FeedbackRow> = rows
        .iter()
        .filter(|row| row.engagement_rate_bp.is_some())
        .collect();
    ranked.sort_by(|a, b| {
        b.engagement_rate_bp
            .cmp(&a.engagement_rate_bp)
            .then_with(|| b.interactions.cmp(&a.interactions))
            .then_with(|| a.record.slug.cmp(&b.record.slug))
    });
    ranked.into_iter().take(top).cloned().collect()
}

fn missing_feedback(
    articles_dir: &Path,
    platform: Option<Platform>,
    rows: &[FeedbackRow],
) -> Result<(Vec<MissingFeedback>, Option<String>), AppError> {
    let (ledger, warning) = Ledger::load(&ledger_path(articles_dir));
    let mut missing = Vec::new();
    for record in &ledger.entries {
        if !matches!(record.execution, Execution::Published) {
            continue;
        }
        if platform.is_some_and(|selected| selected != record.platform) {
            continue;
        }
        let has_feedback = rows
            .iter()
            .any(|row| row.record.slug == record.slug && row.record.platform == record.platform);
        if has_feedback {
            continue;
        }
        missing.push(MissingFeedback {
            slug: record.slug.clone(),
            platform: record.platform,
            label: record.platform.label(),
        });
    }
    missing.sort_by(|a, b| {
        a.slug
            .cmp(&b.slug)
            .then_with(|| a.platform.id().cmp(b.platform.id()))
    });
    Ok((missing, warning))
}

fn report_suggestions(
    rows: &[FeedbackRow],
    platforms: &[PlatformSummary],
    top_by_views: &[FeedbackRow],
    top_by_engagement: &[FeedbackRow],
    missing: &[MissingFeedback],
) -> Vec<String> {
    let mut out = Vec::new();
    if rows.is_empty() {
        out.push(
            "还没有任何反馈记录：先跑 `moonpub feedback add <article.md> --platform xhs --views 1200 --likes 30 --comments 5 --collects 8` 录第一批数据"
                .to_owned(),
        );
    }
    if let Some(best) = platforms
        .iter()
        .find(|summary| summary.avg_engagement_rate_bp.is_some())
    {
        out.push(format!(
            "平均互动率最高的平台：{}（{}，{} 篇样本，平均互动率 {}）——下一轮优先把精力放这里",
            best.label,
            best.platform.id(),
            best.articles,
            format_rate_bp(best.avg_engagement_rate_bp)
        ));
    }
    if let Some(top) = top_by_engagement.first() {
        out.push(format!(
            "互动率最高的文章：《{}》（{}，{}）——复用它的标题句式和开头写法",
            top.record.display_title(),
            top.record.platform.label(),
            format_rate_bp(top.engagement_rate_bp)
        ));
    }
    if let Some(top) = top_by_views.first()
        && let Some(views) = top.record.views
    {
        out.push(format!(
            "观看最高的文章：《{}》（{}，观看 {}）——这个选题方向值得继续做",
            top.record.display_title(),
            top.record.platform.label(),
            fmt_count(views)
        ));
    }
    let zero_interaction: Vec<&FeedbackRow> = rows
        .iter()
        .filter(|row| row.record.views.is_some_and(|views| views > 0) && row.interactions == 0)
        .collect();
    if let Some(first) = zero_interaction.first() {
        out.push(format!(
            "有 {} 条记录有观看但 0 互动（如《{}》）：下一轮优先改标题、封面和开头第一段",
            zero_interaction.len(),
            first.record.display_title()
        ));
    }
    if let Some(sample) = missing.first() {
        out.push(format!(
            "有 {} 条已发布记录还没录反馈（如 {} · {}）——先补录再复盘：moonpub feedback add <article.md> --platform {} --views <n> --likes <n>",
            missing.len(),
            sample.slug,
            sample.label,
            sample.platform.id()
        ));
    }
    out
}

fn report_text(data: &ReportData, platform: Option<Platform>) -> String {
    let mut out = String::new();
    out.push_str("反馈复盘报告（feedback report）\n");
    out.push_str("========================================\n");
    let scope = platform
        .map(|p| format!("{}（{}）", p.label(), p.id()))
        .unwrap_or_else(|| "全部平台".to_owned());
    out.push_str(&format!(
        "范围：{scope} · 样本：{} 条最新快照 · 数据：{}\n",
        data.records, data.path
    ));
    if let Some(warning) = &data.ledger_warning {
        out.push_str(&format!("⚠ {warning}\n"));
    }
    out.push_str("\n▎平台汇总（按平均互动率排序）\n");
    if data.platforms.is_empty() {
        out.push_str("  （暂无反馈样本）\n");
    }
    for (index, summary) in data.platforms.iter().enumerate() {
        out.push_str(&format!(
            "  {}. {}（{}）｜{} 篇｜总观看 {}｜总互动 {}｜平均观看 {}｜平均互动率 {}\n",
            index + 1,
            summary.label,
            summary.platform.id(),
            summary.articles,
            fmt_count(summary.total_views),
            fmt_count(summary.total_interactions),
            summary
                .avg_views
                .map(fmt_count)
                .unwrap_or_else(|| "n/a".to_owned()),
            format_rate_bp(summary.avg_engagement_rate_bp),
        ));
    }
    push_top_block(&mut out, "▎观看 Top", &data.top_by_views, |row| {
        row.record
            .views
            .map(|views| format!("观看 {}", fmt_count(views)))
            .unwrap_or_default()
    });
    push_top_block(
        &mut out,
        "▎互动率 Top",
        &data.top_by_engagement,
        |row| format!("互动率 {}", format_rate_bp(row.engagement_rate_bp)),
    );
    if let Some(label) = data.window {
        out.push_str(&format!("\n▎窗口增长（{label}，窗口内首条 → 末条）\n"));
        if data.growth.is_empty() {
            out.push_str("  （样本不足：同一篇在同一平台需要窗口内至少 2 条快照才算增长）\n");
        }
        for row in &data.growth {
            out.push_str(&format!(
                "  - {} · {}（{}）观看 {} → {}（{}）｜点赞 {} → {}（{}）｜{} 条快照 / 跨 {} 天\n",
                row.slug,
                row.title,
                row.platform.label(),
                fmt_count(row.from_views),
                fmt_count(row.to_views),
                signed(row.delta_views),
                fmt_count(row.from_likes),
                fmt_count(row.to_likes),
                signed(row.delta_likes),
                row.snapshots,
                row.span_days
            ));
        }
    }
    out.push_str(&format!(
        "\n▎已发布但还没有反馈（{} 条）\n",
        data.missing_feedback.len()
    ));
    if data.missing_feedback.is_empty() {
        out.push_str("  （无）\n");
    }
    for item in data.missing_feedback.iter().take(10) {
        out.push_str(&format!(
            "  - {} · {}（{}）→ moonpub feedback add {}.md --platform {} --views <n> --likes <n>\n",
            item.slug,
            item.label,
            item.platform.id(),
            item.slug,
            item.platform.id()
        ));
    }
    if data.missing_feedback.len() > 10 {
        out.push_str(&format!(
            "  … 还有 {} 条\n",
            data.missing_feedback.len() - 10
        ));
    }
    out.push_str("\n▎下一轮怎么优化\n");
    if data.suggestions.is_empty() {
        out.push_str("  （暂无建议）\n");
    }
    for (index, suggestion) in data.suggestions.iter().enumerate() {
        out.push_str(&format!("  {}. {suggestion}\n", index + 1));
    }
    out.trim_end().to_owned()
}

fn signed(value: i64) -> String {
    if value > 0 {
        format!("+{value}")
    } else {
        value.to_string()
    }
}

fn push_top_block(
    out: &mut String,
    heading: &str,
    rows: &[FeedbackRow],
    metric: impl Fn(&FeedbackRow) -> String,
) {
    out.push_str(&format!("\n{heading}\n"));
    if rows.is_empty() {
        out.push_str("  （暂无样本）\n");
        return;
    }
    for (index, row) in rows.iter().enumerate() {
        out.push_str(&format!(
            "  {}. 《{}》（{}）{} · {}\n",
            index + 1,
            row.record.display_title(),
            row.record.platform.label(),
            metric(row),
            metrics_line(row)
        ));
        if let Some(url) = &row.record.url {
            out.push_str(&format!("     {url}\n"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::{FeedbackRecord, append_record, feedback_path};
    use crate::publish_ledger::{PublishRecord, ledger_path};
    use crate::test_helpers::temp_root;

    fn record(
        slug: &str,
        platform: Platform,
        views: Option<u64>,
        likes: Option<u64>,
        at: i64,
    ) -> FeedbackRecord {
        FeedbackRecord {
            slug: slug.to_owned(),
            title: format!("标题-{slug}"),
            platform,
            url: None,
            views,
            likes,
            comments: Some(0),
            collects: Some(0),
            shares: None,
            note: String::new(),
            recorded_at: at,
        }
    }

    #[test]
    fn report_ranks_platforms_and_articles_and_skips_missing_values() {
        let root = temp_root("feedback-report").unwrap();
        let path = feedback_path(&root);
        append_record(&path, &record("a", Platform::Xhs, Some(1000), Some(50), 10)).unwrap();
        append_record(&path, &record("b", Platform::Xhs, Some(1000), Some(10), 10)).unwrap();
        append_record(&path, &record("c", Platform::Bili, Some(100), Some(10), 10)).unwrap();
        append_record(&path, &record("d", Platform::Bili, None, Some(5), 10)).unwrap();

        let output = run_report(&root, None, 5, None, false).unwrap();
        assert!(
            output.contains("范围：全部平台 · 样本：4 条最新快照"),
            "{output}"
        );
        assert!(
            output.contains("哔哩哔哩（bili）｜2 篇｜总观看 100"),
            "{output}"
        );
        assert!(output.contains("平均互动率 10.00%"), "{output}");
        assert!(output.contains("平均观看 1,000"), "{output}");
        let top_pos = output.find("《标题-a》").unwrap();
        let second_pos = output.find("《标题-b》").unwrap();
        assert!(top_pos < second_pos, "互动率高的排前面：{output}");
        assert!(!output.contains("n/a%"), "{output}");

        let json = run_report(&root, Some(Platform::Xhs), 1, None, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schema"], "feedback-report/v1");
        assert_eq!(value["records"], 2);
        assert_eq!(value["platforms"].as_array().unwrap().len(), 1);
        assert_eq!(value["top_by_engagement"].as_array().unwrap().len(), 1);
        assert_eq!(value["top_by_views"].as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn report_lists_published_ledger_entries_without_feedback() {
        let root = temp_root("feedback-report-missing").unwrap();
        let path = feedback_path(&root);
        append_record(&path, &record("has", Platform::Xhs, Some(10), Some(1), 10)).unwrap();
        let mut ledger = Ledger::default();
        for (slug, platform, execution) in [
            ("has", Platform::Xhs, Execution::Published),
            ("gap", Platform::Wechat, Execution::Published),
            ("ready", Platform::Wechat, Execution::PackageReady),
        ] {
            ledger.record(PublishRecord {
                slug: slug.to_owned(),
                platform,
                execution,
                url: None,
                detail: String::new(),
                at: 10,
            });
        }
        ledger.save(&ledger_path(&root)).unwrap();

        let data = build_report(&root, None, 5, None).unwrap();
        assert_eq!(
            data.missing_feedback,
            vec![MissingFeedback {
                slug: "gap".to_owned(),
                platform: Platform::Wechat,
                label: "微信公众号",
            }],
            "只有已发布且没反馈的才算缺口"
        );
        assert!(data.suggestions.iter().any(|s| s.contains("还没录反馈")));
        let output = run_report(&root, None, 5, None, false).unwrap();
        assert!(output.contains("已发布但还没有反馈（1 条）"), "{output}");
        assert!(
            output.contains("moonpub feedback add gap.md --platform wechat"),
            "{output}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_report_points_at_feedback_add() {
        let root = temp_root("feedback-report-empty").unwrap();
        let output = run_report(&root, None, 5, None, false).unwrap();
        assert!(output.contains("样本：0 条最新快照"), "{output}");
        assert!(output.contains("feedback add"), "{output}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn window_growth_uses_first_and_last_snapshot_only() {
        let root = temp_root("feedback-window").unwrap();
        let path = feedback_path(&root);
        let now = unix_now();
        append_record(
            &path,
            &record("a", Platform::Xhs, Some(100), Some(10), now - 172_800),
        )
        .unwrap();
        append_record(
            &path,
            &record("a", Platform::Xhs, Some(400), Some(30), now - 86_400),
        )
        .unwrap();
        append_record(&path, &record("a", Platform::Xhs, Some(900), Some(50), now)).unwrap();
        append_record(
            &path,
            &record("b", Platform::Xhs, Some(500), Some(5), now - 800_000),
        )
        .unwrap();
        append_record(
            &path,
            &record("b", Platform::Xhs, Some(600), Some(8), now - 790_000),
        )
        .unwrap();

        let output = run_report(&root, None, 5, Some(Window::Days7), false).unwrap();
        assert!(output.contains("窗口增长（7d"), "{output}");
        assert!(output.contains("观看 100 → 900（+800）"), "{output}");
        assert!(!output.contains("- b ·"), "b 在窗口外，不参与: {output}");
        let json = run_report(&root, None, 5, Some(Window::Days7), true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["window"], "7d");
        assert_eq!(value["growth"][0]["slug"], "a");
        assert_eq!(value["growth"][0]["delta_views"], 800);
        assert_eq!(value["growth"][0]["snapshots"], 3);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn window_growth_never_invents_a_negative_or_zero_from_one_snapshot() {
        let root = temp_root("feedback-window-thin").unwrap();
        let path = feedback_path(&root);
        let now = unix_now();
        append_record(&path, &record("a", Platform::Xhs, Some(100), Some(10), now)).unwrap();
        let output = run_report(&root, None, 5, Some(Window::Days30), false).unwrap();
        assert!(
            output.contains("样本不足"),
            "one snapshot is not growth: {output}"
        );
        assert!(!output.contains("观看 100 → 100"), "{output}");
        std::fs::remove_dir_all(root).unwrap();
    }
}
