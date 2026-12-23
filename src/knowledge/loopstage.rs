//! 全生命周期闭环：`loop status|review|advice`（design §2.2.3 C，tasks T026–T028）。
//!
//! 口径：
//! - 只读本地事实源：统一发布台账（`publish_ledger`）+ 反馈快照（`feedback`）+
//!   归档清单（`archive::archived_records`）+ vault 教训目录（`directory_map`）。
//! - `status` 的六环节 `LoopStageRecord` 每次实时计算、不落盘，可从事实源复算；
//!   断点 `published_without_feedback`（台账已发布但无反馈）与
//!   `lesson_without_guard`（教训只有文字、没有守卫/测试机制）都带可独立验证证据。
//!   高基数时按 `MAX_ENTRIES` 截断并在结果里标注 `total_breaks` / `truncated`。
//! - `review` 复用 `feedback::build_report`，每条观测记录带 `observed_at`，不可得
//!   字段显式列在 `missing`、不臆测；默认 dry-run 零写，`--write` 才落盘到
//!   `directory_map` 的复盘目录（`30-INDEX/reviews/loop-review-{window}.md`）。
//! - `advice` 只给「建议」/「待观察」候选，绝不宣称已执行；没有可独立验证证据的
//!   候选一律降到 `watch` 并标 `missing_evidence`（不虚报）。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::error::AppError;
use crate::feedback::{
    DEFAULT_TOP, FeedbackRecord, FeedbackRow, GrowthRow, MissingFeedback, PlatformSummary,
    ReportData, Window, build_report, feedback_path, fmt_count, format_rate_bp, latest_records,
    load_records,
};
use crate::publish_ledger::{Ledger, PublishRecord, ledger_path, stamp, unix_now};
use crate::receipt::Execution;
use crate::system::{is_dataless_placeholder, read_dir_skipping};

use super::archive::{self, ArchivedRecord};
use super::cli::RetentionWindow;
use super::directory_map::DirectoryMap;
use super::model::{
    AdviceCandidate, AdviceStatus, ArchiveCategory, Break, Destination, LoopReviewRecord,
    LoopStage, LoopStageRecord,
};

/// 断点/观测记录的截断上限（与 `publish_ledger::MAX_ENTRIES` 同口径）。
pub(crate) const MAX_ENTRIES: usize = 500;
const MAX_DEPTH: usize = 32;
const EVIDENCE_SAMPLE: usize = 5;
const MIN_REFACTOR_SAMPLE: usize = 3;
const REVIEW_SOURCE: &str = "loop-review";
pub(crate) const BREAK_PUBLISHED_WITHOUT_FEEDBACK: &str = "published_without_feedback";
pub(crate) const BREAK_LESSON_WITHOUT_GUARD: &str = "lesson_without_guard";
/// 教训文件里出现任一标记即视为「有机制」（守卫/测试/门禁），不再报断点。
const LESSON_GUARD_MARKERS: [&str; 4] = ["tests/", "invariants.toml", "gates.toml", "守卫"];

/// `loop status` 的结果。
#[derive(Debug)]
pub(crate) struct LoopStatusOutcome {
    pub stages: Vec<LoopStageRecord>,
    pub breaks: Vec<Break>,
    pub total_breaks: usize,
    pub truncated: bool,
    pub ledger_warning: Option<String>,
}

/// `loop review` 的结果：`path` 是（将）写入的复盘文档路径。
#[derive(Debug)]
pub(crate) struct LoopReviewOutcome {
    pub path: PathBuf,
    pub records: Vec<LoopReviewRecord>,
}

/// `loop advice` 的结果：只给候选，不执行。
#[derive(Debug)]
pub(crate) struct LoopAdviceOutcome {
    pub candidates: Vec<AdviceCandidate>,
}

/// 闭环计算用到的本地事实快照（一次性读完，后续纯函数计算）。
#[derive(Debug)]
struct LoopFacts {
    map: DirectoryMap,
    ledger_warning: Option<String>,
    feedback: Vec<FeedbackRecord>,
    published: Vec<PublishRecord>,
    archived: Vec<ArchivedRecord>,
    lessons: Vec<PathBuf>,
}

fn collect_facts(articles_dir: &Path) -> Result<LoopFacts, AppError> {
    let map = DirectoryMap::from_env(articles_dir)?;
    let (ledger, ledger_warning) = Ledger::load(&ledger_path(articles_dir));
    let records = load_records(&feedback_path(articles_dir))?;
    let feedback = latest_records(&records);
    let published: Vec<PublishRecord> = ledger
        .entries
        .into_iter()
        .filter(|record| matches!(record.execution, Execution::Published))
        .collect();
    let archived = archive::archived_records(&map.vault_root)?;
    let mut lessons = Vec::new();
    let lessons_dir = map
        .vault_root
        .join(map.target_dir(ArchiveCategory::Lesson, ""));
    list_markdown(&lessons_dir, 0, &mut lessons);
    lessons.sort();
    Ok(LoopFacts {
        map,
        ledger_warning,
        feedback,
        published,
        archived,
        lessons,
    })
}

fn list_markdown(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let (entries, _skipped) = read_dir_skipping(dir, is_dataless_placeholder);
    for path in entries {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            list_markdown(&path, depth + 1, out);
        } else if meta.is_file() && is_markdown(&path) {
            out.push(path);
        }
    }
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn count_markdown(dir: &Path) -> usize {
    let mut files = Vec::new();
    list_markdown(dir, 0, &mut files);
    files.len()
}

fn slash_rel(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn mtime_or_now(path: &Path, now: i64) -> u64 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or_else(|| now.max(0) as u64)
}

/// 台账里 `Published` 但反馈最新快照里没有对应 `(slug, platform)` 的条目。
/// 有反馈无发布不算断点（反馈可以独立于台账存在）。
fn published_without_feedback_breaks(facts: &LoopFacts) -> Vec<Break> {
    let seen: BTreeSet<(&str, &str)> = facts
        .feedback
        .iter()
        .map(|record| (record.slug.as_str(), record.platform.id()))
        .collect();
    let mut breaks: Vec<Break> = facts
        .published
        .iter()
        .filter(|record| !seen.contains(&(record.slug.as_str(), record.platform.id())))
        .map(|record| Break {
            kind: BREAK_PUBLISHED_WITHOUT_FEEDBACK.to_owned(),
            slug: record.slug.clone(),
            platform: record.platform.id().to_owned(),
            observed_at: record.at.max(0) as u64,
        })
        .collect();
    breaks.sort_by(|a, b| {
        a.slug
            .cmp(&b.slug)
            .then_with(|| a.platform.cmp(&b.platform))
    });
    breaks.dedup_by(|a, b| a.slug == b.slug && a.platform == b.platform);
    breaks
}

/// 教训清单里没有出现守卫/测试/门禁标记的文件：只有文字、没有机制。
fn lesson_without_guard_breaks(facts: &LoopFacts, now: i64) -> Result<Vec<Break>, AppError> {
    let mut breaks = Vec::new();
    for path in &facts.lessons {
        let raw = fs::read_to_string(path).map_err(|source| AppError::Io {
            path: path.clone(),
            source,
        })?;
        if LESSON_GUARD_MARKERS
            .iter()
            .any(|marker| raw.contains(marker))
        {
            continue;
        }
        breaks.push(Break {
            kind: BREAK_LESSON_WITHOUT_GUARD.to_owned(),
            slug: slash_rel(&facts.map.vault_root, path),
            platform: "vault".to_owned(),
            observed_at: mtime_or_now(path, now),
        });
    }
    breaks.sort_by(|a, b| a.slug.cmp(&b.slug));
    Ok(breaks)
}

fn load_open_breaks(articles_dir: &Path) -> Result<(LoopFacts, Vec<Break>), AppError> {
    let facts = collect_facts(articles_dir)?;
    let mut breaks = published_without_feedback_breaks(&facts);
    breaks.extend(lesson_without_guard_breaks(&facts, unix_now())?);
    breaks.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.slug.cmp(&b.slug))
            .then_with(|| a.platform.cmp(&b.platform))
    });
    Ok((facts, breaks))
}

/// `loop status`：六环节实时计算 + 断点清单。
pub(crate) fn loop_status(articles_dir: &Path) -> Result<LoopStatusOutcome, AppError> {
    let (facts, mut breaks) = load_open_breaks(articles_dir)?;
    let total_breaks = breaks.len();
    let truncated = total_breaks > MAX_ENTRIES;
    breaks.truncate(MAX_ENTRIES);
    let stages = stage_records(articles_dir, &facts, &breaks);
    Ok(LoopStatusOutcome {
        stages,
        breaks,
        total_breaks,
        truncated,
        ledger_warning: facts.ledger_warning.clone(),
    })
}

fn stage_records(articles_dir: &Path, facts: &LoopFacts, breaks: &[Break]) -> Vec<LoopStageRecord> {
    let inbox = count_markdown(&articles_dir.join("Inbox"));
    let reviews_dir = facts
        .map
        .vault_root
        .join(facts.map.target_dir(ArchiveCategory::Review, ""));
    let reviews = count_markdown(&reviews_dir);
    let candidates = advice_candidates(facts, breaks);
    let suggested = candidates
        .iter()
        .filter(|candidate| candidate.status == AdviceStatus::Suggested)
        .count();
    let watch = candidates
        .iter()
        .filter(|candidate| candidate.status == AdviceStatus::Watch)
        .count();
    vec![
        LoopStageRecord {
            stage: LoopStage::Input,
            artifact: format!("Inbox: {inbox} markdown file(s)"),
            destination: Destination::Vault,
            broken: inbox == 0,
            refs: vec![vec!["Inbox".to_owned(), inbox.to_string()]],
            evidence: format!("Inbox={inbox}"),
        },
        LoopStageRecord {
            stage: LoopStage::Output,
            artifact: format!("{} published record(s)", facts.published.len()),
            destination: Destination::Git,
            broken: facts.published.is_empty(),
            refs: published_refs(&facts.published),
            evidence: format!("ledger: published={}", facts.published.len()),
        },
        LoopStageRecord {
            stage: LoopStage::Archive,
            artifact: format!("{} archived entry(ies)", facts.archived.len()),
            destination: Destination::Vault,
            broken: facts.archived.is_empty(),
            refs: archived_refs(&facts.archived),
            evidence: format!("manifest: archived={}", facts.archived.len()),
        },
        LoopStageRecord {
            stage: LoopStage::Review,
            artifact: format!(
                "{} feedback record(s), {reviews} review file(s)",
                facts.feedback.len()
            ),
            destination: Destination::Vault,
            broken: facts.feedback.is_empty() && reviews == 0,
            refs: feedback_refs(&facts.feedback),
            evidence: format!("feedback: latest={}", facts.feedback.len()),
        },
        LoopStageRecord {
            stage: LoopStage::Optimize,
            artifact: format!("{suggested} suggested candidate(s)"),
            destination: Destination::Git,
            broken: suggested == 0,
            refs: candidate_refs(&candidates),
            evidence: format!("advice: suggested={suggested}, watch={watch}"),
        },
        LoopStageRecord {
            stage: LoopStage::Refactor,
            artifact: format!("{watch} candidate(s) awaiting human decision"),
            destination: Destination::Git,
            broken: false,
            refs: Vec::new(),
            evidence: "human decision required: candidates are suggestions, never executed"
                .to_owned(),
        },
    ]
}

fn published_refs(published: &[PublishRecord]) -> Vec<Vec<String>> {
    let unique: BTreeSet<(String, String)> = published
        .iter()
        .map(|record| (record.slug.clone(), record.platform.id().to_owned()))
        .collect();
    unique
        .into_iter()
        .take(EVIDENCE_SAMPLE)
        .map(|(slug, platform)| vec![slug, platform])
        .collect()
}

fn archived_refs(archived: &[ArchivedRecord]) -> Vec<Vec<String>> {
    archived
        .iter()
        .take(EVIDENCE_SAMPLE)
        .map(|record| vec![record.source_path.clone(), record.target.clone()])
        .collect()
}

fn feedback_refs(feedback: &[FeedbackRecord]) -> Vec<Vec<String>> {
    let unique: BTreeSet<(String, String)> = feedback
        .iter()
        .map(|record| (record.slug.clone(), record.platform.id().to_owned()))
        .collect();
    unique
        .into_iter()
        .take(EVIDENCE_SAMPLE)
        .map(|(slug, platform)| vec![slug, platform])
        .collect()
}

fn candidate_refs(candidates: &[AdviceCandidate]) -> Vec<Vec<String>> {
    candidates
        .iter()
        .take(EVIDENCE_SAMPLE)
        .map(|candidate| vec![candidate.id.clone(), candidate.status.id().to_owned()])
        .collect()
}

fn breaks_of<'a>(breaks: &'a [Break], kind: &str) -> Vec<&'a Break> {
    breaks.iter().filter(|entry| entry.kind == kind).collect()
}

/// 优化/重构候选：有可独立验证证据的列 `suggested`，没有的降 `watch` 并标
/// `missing_evidence`；候选只是建议，从不自动执行。
fn advice_candidates(facts: &LoopFacts, breaks: &[Break]) -> Vec<AdviceCandidate> {
    let mut candidates = Vec::new();
    let gaps = breaks_of(breaks, BREAK_PUBLISHED_WITHOUT_FEEDBACK);
    if let Some(first) = gaps.first() {
        candidates.push(AdviceCandidate {
            id: "feedback-gap".to_owned(),
            summary: format!(
                "为 {} 条已发布记录补录反馈（如 {} · {}）——先补数据再谈优化",
                gaps.len(),
                first.slug,
                first.platform
            ),
            evidence: gaps
                .iter()
                .take(EVIDENCE_SAMPLE)
                .map(|entry| format!("ledger:{}:{}", entry.slug, entry.platform))
                .collect(),
            missing_evidence: false,
            status: AdviceStatus::Suggested,
        });
    }
    let unguarded = breaks_of(breaks, BREAK_LESSON_WITHOUT_GUARD);
    if let Some(first) = unguarded.first() {
        candidates.push(AdviceCandidate {
            id: "lesson-guard".to_owned(),
            summary: format!(
                "为 {} 条只有文字没有机制的教训补守卫/测试（如 {}）",
                unguarded.len(),
                first.slug
            ),
            evidence: unguarded
                .iter()
                .take(EVIDENCE_SAMPLE)
                .map(|entry| entry.slug.clone())
                .collect(),
            missing_evidence: false,
            status: AdviceStatus::Suggested,
        });
    }
    if facts.feedback.len() < MIN_REFACTOR_SAMPLE {
        candidates.push(AdviceCandidate {
            id: "refactor-sample".to_owned(),
            summary: format!(
                "反馈样本仅 {} 条（少于 {MIN_REFACTOR_SAMPLE}），暂不提出重构建议；先积累并录入反馈",
                facts.feedback.len()
            ),
            evidence: Vec::new(),
            missing_evidence: true,
            status: AdviceStatus::Watch,
        });
    }
    candidates
}

/// `loop advice`：基于断点与样本量产候选，全部标「建议」/「待观察」。
pub(crate) fn loop_advice(articles_dir: &Path) -> Result<LoopAdviceOutcome, AppError> {
    let (facts, breaks) = load_open_breaks(articles_dir)?;
    let candidates = advice_candidates(&facts, &breaks);
    Ok(LoopAdviceOutcome { candidates })
}

/// `loop review`：复用 `feedback::build_report` 并补充窗口内逐条 `observed_at`/`missing`；
/// 默认 dry-run 零写，`write=true` 才把复盘 markdown 落盘到复盘目录。
pub(crate) fn loop_review(
    articles_dir: &Path,
    window: RetentionWindow,
    write: bool,
) -> Result<LoopReviewOutcome, AppError> {
    let now = unix_now();
    let facts = collect_facts(articles_dir)?;
    let window_fb = match window {
        RetentionWindow::Days7 => Window::Days7,
        RetentionWindow::Days30 => Window::Days30,
    };
    let report = build_report(articles_dir, None, DEFAULT_TOP, Some(window_fb))?;
    let records = review_records(&facts, window.days(), now);
    let path = facts
        .map
        .vault_root
        .join(facts.map.target_dir(ArchiveCategory::Review, ""))
        .join(format!("loop-review-{}.md", window.as_str()));
    if write {
        let markdown = render_review_markdown(window, &records, &report, now);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| AppError::Io {
                path: path.clone(),
                source,
            })?;
        }
        fs::write(&path, markdown).map_err(|source| AppError::Io {
            path: path.clone(),
            source,
        })?;
    }
    Ok(LoopReviewOutcome { path, records })
}

/// 窗口内反馈最新快照 + 窗口内已发布但无反馈的记录；缺字段写 `missing`，不臆测。
fn review_records(facts: &LoopFacts, days: i64, now: i64) -> Vec<LoopReviewRecord> {
    let cutoff = now.saturating_sub(days * 86_400);
    let mut seen: BTreeSet<(String, &'static str)> = BTreeSet::new();
    let mut records = Vec::new();
    for record in &facts.feedback {
        if record.recorded_at < cutoff {
            continue;
        }
        seen.insert((record.slug.clone(), record.platform.id()));
        records.push(LoopReviewRecord {
            slug: record.slug.clone(),
            platform: record.platform.id().to_owned(),
            observed_at: record.recorded_at.max(0) as u64,
            missing: missing_metrics(record),
        });
    }
    for record in &facts.published {
        if record.at < cutoff {
            continue;
        }
        if !seen.insert((record.slug.clone(), record.platform.id())) {
            continue;
        }
        records.push(LoopReviewRecord {
            slug: record.slug.clone(),
            platform: record.platform.id().to_owned(),
            observed_at: record.at.max(0) as u64,
            missing: vec!["feedback".to_owned()],
        });
    }
    records.sort_by(|a, b| {
        b.observed_at
            .cmp(&a.observed_at)
            .then_with(|| a.slug.cmp(&b.slug))
            .then_with(|| a.platform.cmp(&b.platform))
    });
    records.truncate(MAX_ENTRIES);
    records
}

fn missing_metrics(record: &FeedbackRecord) -> Vec<String> {
    let mut missing = Vec::new();
    for (name, value) in [
        ("views", record.views),
        ("likes", record.likes),
        ("comments", record.comments),
        ("collects", record.collects),
        ("shares", record.shares),
    ] {
        if value.is_none() {
            missing.push(name.to_owned());
        }
    }
    missing
}

fn render_review_markdown(
    window: RetentionWindow,
    records: &[LoopReviewRecord],
    report: &ReportData,
    now: i64,
) -> String {
    let win = window.as_str();
    let created = stamp(now);
    let created_date = created.split_whitespace().next().unwrap_or("");
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("category: 复盘\n");
    out.push_str(&format!("source: {REVIEW_SOURCE}\n"));
    out.push_str(&format!("external_id: loop-review-{win}\n"));
    out.push_str(&format!("source_ref: moonpub loop review --window {win}\n"));
    out.push_str(&format!("created: {created_date}\n"));
    out.push_str("lifecycle: 工作\n");
    out.push_str("---\n\n");
    out.push_str(&format!("# 发布反馈复盘（{win}）\n\n"));
    out.push_str(&format!("- 生成时间 observed_at={created}\n"));
    out.push_str(&format!("- 数据来源：{}\n", report.path));
    out.push_str(&format!("- 窗口：{win} · 快照 {} 条\n", report.records));
    if let Some(warning) = &report.ledger_warning {
        out.push_str(&format!("- 台账警告：{warning}\n"));
    }
    push_platform_section(&mut out, &report.platforms);
    push_records_section(&mut out, records);
    push_top_section(
        &mut out,
        "观看 Top",
        &report.top_by_views,
        |row| match row.record.views {
            Some(views) => format!("观看 {}", fmt_count(views)),
            None => "观看 n/a".to_owned(),
        },
    );
    push_top_section(&mut out, "互动率 Top", &report.top_by_engagement, |row| {
        format!("互动率 {}", format_rate_bp(row.engagement_rate_bp))
    });
    push_growth_section(&mut out, &report.growth);
    push_missing_section(&mut out, &report.missing_feedback);
    push_suggestions_section(&mut out, &report.suggestions);
    out
}

fn push_platform_section(out: &mut String, platforms: &[PlatformSummary]) {
    out.push_str("\n## 平台汇总\n\n");
    if platforms.is_empty() {
        out.push_str("（窗口内暂无反馈样本）\n");
        return;
    }
    out.push_str("| platform | 篇 | 总观看 | 总互动 | 平均观看 | 平均互动率 |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for summary in platforms {
        out.push_str(&format!(
            "| {}（{}） | {} | {} | {} | {} | {} |\n",
            summary.label,
            summary.platform.id(),
            summary.articles,
            fmt_count(summary.total_views),
            fmt_count(summary.total_interactions),
            summary
                .avg_views
                .map(fmt_count)
                .unwrap_or_else(|| "n/a".to_owned()),
            format_rate_bp(summary.avg_engagement_rate_bp)
        ));
    }
}

fn push_records_section(out: &mut String, records: &[LoopReviewRecord]) {
    out.push_str("\n## 观测记录（每条带 observed_at 与 missing）\n\n");
    if records.is_empty() {
        out.push_str("（窗口内没有可观测的反馈或发布记录）\n");
        return;
    }
    out.push_str("| slug | platform | observed_at | missing |\n");
    out.push_str("| --- | --- | --- | --- |\n");
    for record in records {
        let missing = if record.missing.is_empty() {
            "—".to_owned()
        } else {
            record.missing.join(", ")
        };
        let observed = i64::try_from(record.observed_at).unwrap_or(0);
        out.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            record.slug,
            record.platform,
            stamp(observed),
            missing
        ));
    }
}

fn push_top_section(
    out: &mut String,
    heading: &str,
    rows: &[FeedbackRow],
    metric: impl Fn(&FeedbackRow) -> String,
) {
    out.push_str(&format!("\n## {heading}\n\n"));
    if rows.is_empty() {
        out.push_str("（样本不足，暂不排名）\n");
        return;
    }
    for (index, row) in rows.iter().enumerate() {
        out.push_str(&format!(
            "{}. 《{}》（{}，{}）— {}\n",
            index + 1,
            row.record.display_title(),
            row.record.platform.label(),
            row.record.slug,
            metric(row)
        ));
    }
}

fn push_growth_section(out: &mut String, growth: &[GrowthRow]) {
    out.push_str("\n## 窗口增长（首尾快照差）\n\n");
    if growth.is_empty() {
        out.push_str("（窗口内没有至少两条快照的记录，看不出增长就不编）\n");
        return;
    }
    out.push_str("| slug | platform | 观看变化 | 点赞变化 | 快照 | 跨度（天） |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for row in growth {
        out.push_str(&format!(
            "| {} | {} | {} → {} ({:+}) | {} → {} ({:+}) | {} | {} |\n",
            row.slug,
            row.platform.id(),
            fmt_count(row.from_views),
            fmt_count(row.to_views),
            row.delta_views,
            fmt_count(row.from_likes),
            fmt_count(row.to_likes),
            row.delta_likes,
            row.snapshots,
            row.span_days
        ));
    }
}

fn push_missing_section(out: &mut String, missing: &[MissingFeedback]) {
    out.push_str("\n## 已发布无反馈\n\n");
    if missing.is_empty() {
        out.push_str("（已发布记录均有 feedback）\n");
        return;
    }
    for item in missing {
        out.push_str(&format!(
            "- {} · {}（{}）\n",
            item.slug,
            item.label,
            item.platform.id()
        ));
    }
}

fn push_suggestions_section(out: &mut String, suggestions: &[String]) {
    out.push_str("\n## 下一轮怎么优化\n\n");
    if suggestions.is_empty() {
        out.push_str("（暂无优化建议，先补足反馈样本）\n");
        return;
    }
    for suggestion in suggestions {
        out.push_str(&format!("- {suggestion}\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::append_record;
    use crate::publish_ledger::Platform;

    struct Fixture {
        _tmp: tempfile::TempDir,
        articles: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let tmp = tempfile::tempdir().expect("tempdir");
            let articles = tmp.path().join("workspace");
            fs::create_dir_all(&articles).expect("create workspace");
            Self {
                _tmp: tmp,
                articles,
            }
        }

        fn write(&self, rel: &str, body: &str) -> PathBuf {
            let path = self.articles.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create fixture dir");
            }
            fs::write(&path, body).expect("write fixture");
            path
        }

        fn publish(&self, slug: &str, platform: Platform, at: i64) {
            let path = ledger_path(&self.articles);
            let (mut ledger, _) = Ledger::load(&path);
            ledger.record(PublishRecord {
                slug: slug.to_owned(),
                platform,
                execution: Execution::Published,
                url: None,
                detail: "published".to_owned(),
                at,
            });
            ledger.save(&path).expect("save ledger");
        }

        fn add_feedback(
            &self,
            slug: &str,
            platform: Platform,
            views: Option<u64>,
            likes: Option<u64>,
            at: i64,
        ) {
            append_record(
                &feedback_path(&self.articles),
                &FeedbackRecord {
                    slug: slug.to_owned(),
                    title: format!("标题 {slug}"),
                    platform,
                    url: None,
                    views,
                    likes,
                    comments: None,
                    collects: None,
                    shares: None,
                    note: String::new(),
                    recorded_at: at,
                },
            )
            .expect("append feedback");
        }
    }

    #[test]
    fn status_reports_published_without_feedback_and_ignores_feedback_without_publish() {
        let fx = Fixture::new();
        fx.write("Inbox/idea.md", "# idea\n");
        let now = unix_now();
        fx.publish("gap", Platform::Wechat, now - 100);
        fx.publish("has", Platform::Xhs, now - 50);
        fx.add_feedback("has", Platform::Xhs, Some(100), Some(5), now - 40);
        fx.add_feedback("orphan", Platform::Bili, Some(10), Some(1), now - 30);

        let outcome = loop_status(&fx.articles).expect("status");
        assert_eq!(outcome.total_breaks, 1, "{:?}", outcome.breaks);
        assert!(!outcome.truncated);
        let gap = &outcome.breaks[0];
        assert_eq!(gap.kind, BREAK_PUBLISHED_WITHOUT_FEEDBACK);
        assert_eq!(gap.slug, "gap");
        assert_eq!(gap.platform, "wechat");
        assert_eq!(gap.observed_at, (now - 100) as u64);

        let stages: Vec<LoopStage> = outcome.stages.iter().map(|stage| stage.stage).collect();
        assert_eq!(
            stages,
            vec![
                LoopStage::Input,
                LoopStage::Output,
                LoopStage::Archive,
                LoopStage::Review,
                LoopStage::Optimize,
                LoopStage::Refactor,
            ]
        );
        assert!(!outcome.stages[0].broken, "Inbox 有文件，输入不断链");
        assert!(!outcome.stages[1].broken, "台账有已发布，输出不断链");
        assert!(outcome.stages[2].broken, "没有归档清单，存档断链");
        assert!(!outcome.stages[3].broken, "有反馈快照，总结经验不断链");
        assert!(!outcome.stages[4].broken, "有 feedback-gap 建议候选");
        assert!(!outcome.stages[5].broken, "重构环节永远等人工判断");
        assert!(
            outcome.ledger_warning.is_none(),
            "{:?}",
            outcome.ledger_warning
        );
    }

    #[test]
    fn review_is_honest_and_dry_run_writes_nothing_until_write_flag() {
        let fx = Fixture::new();
        let now = unix_now();
        fx.publish("partial", Platform::Wechat, now - 10);
        fx.publish("gap", Platform::Wechat, now - 20);
        fx.add_feedback("partial", Platform::Wechat, Some(50), None, now - 5);

        let dry = loop_review(&fx.articles, RetentionWindow::Days7, false).expect("dry review");
        assert!(
            !dry.path.exists(),
            "dry-run 不得写入复盘文件：{:?}",
            dry.path
        );
        assert!(
            dry.path.ends_with("30-INDEX/reviews/loop-review-7d.md"),
            "{:?}",
            dry.path
        );
        assert!(
            !fx.articles.join("30-INDEX/reviews").exists(),
            "dry-run 不得创建目录"
        );
        let partial = dry
            .records
            .iter()
            .find(|record| record.slug == "partial")
            .expect("partial record");
        assert_eq!(partial.observed_at, (now - 5) as u64);
        assert_eq!(
            partial.missing,
            vec![
                "likes".to_owned(),
                "comments".to_owned(),
                "collects".to_owned(),
                "shares".to_owned(),
            ]
        );
        let gap = dry
            .records
            .iter()
            .find(|record| record.slug == "gap")
            .expect("gap record");
        assert_eq!(gap.missing, vec!["feedback".to_owned()]);
        assert_eq!(gap.observed_at, (now - 20) as u64);

        let written =
            loop_review(&fx.articles, RetentionWindow::Days7, true).expect("write review");
        assert!(written.path.is_file(), "{:?}", written.path);
        let body = fs::read_to_string(&written.path).expect("read review");
        assert!(body.contains("category: 复盘"), "{body}");
        assert!(body.contains("source: loop-review"), "{body}");
        assert!(body.contains("external_id: loop-review-7d"), "{body}");
        assert!(body.contains("lifecycle: 工作"), "{body}");
        assert!(body.contains("observed_at"), "{body}");
        assert!(body.contains("| partial | wechat |"), "{body}");
        assert!(body.contains("likes, comments, collects, shares"), "{body}");
        assert!(body.contains("| gap | wechat |"), "{body}");
        assert!(body.contains("| feedback |"), "{body}");
    }

    #[test]
    fn advice_grades_suggested_versus_watch_and_only_grounded_lessons_are_suggested() {
        let fx = Fixture::new();
        let empty = loop_advice(&fx.articles).expect("advice");
        assert_eq!(empty.candidates.len(), 1, "{:?}", empty.candidates);
        let sample = &empty.candidates[0];
        assert_eq!(sample.id, "refactor-sample");
        assert_eq!(sample.status, AdviceStatus::Watch);
        assert!(sample.missing_evidence);
        assert!(sample.evidence.is_empty());

        let now = unix_now();
        fx.publish("gap", Platform::Wechat, now - 10);
        fx.write(
            "30-INDEX/lessons/only-words.md",
            "# 教训\n\n只是文字，没有机制。\n",
        );
        fx.write(
            "30-INDEX/lessons/guarded.md",
            "# 教训\n\n守卫：tests/knowledge_contract.rs 钉住。\n",
        );

        let outcome = loop_advice(&fx.articles).expect("advice with breaks");
        let gap = outcome
            .candidates
            .iter()
            .find(|candidate| candidate.id == "feedback-gap")
            .expect("feedback-gap candidate");
        assert_eq!(gap.status, AdviceStatus::Suggested);
        assert!(!gap.missing_evidence);
        assert_eq!(gap.evidence, vec!["ledger:gap:wechat".to_owned()]);
        let lesson = outcome
            .candidates
            .iter()
            .find(|candidate| candidate.id == "lesson-guard")
            .expect("lesson-guard candidate");
        assert_eq!(lesson.status, AdviceStatus::Suggested);
        assert!(!lesson.missing_evidence);
        assert_eq!(
            lesson.evidence,
            vec!["30-INDEX/lessons/only-words.md".to_owned()]
        );

        let status = loop_status(&fx.articles).expect("status");
        let lesson_breaks: Vec<&Break> = status
            .breaks
            .iter()
            .filter(|gap| gap.kind == BREAK_LESSON_WITHOUT_GUARD)
            .collect();
        assert_eq!(lesson_breaks.len(), 1, "{:?}", status.breaks);
        assert_eq!(lesson_breaks[0].slug, "30-INDEX/lessons/only-words.md");
        assert_eq!(lesson_breaks[0].platform, "vault");
        assert!(lesson_breaks[0].observed_at > 0);
    }

    #[test]
    fn review_window_excludes_snapshots_older_than_the_window() {
        let fx = Fixture::new();
        let now = unix_now();
        fx.publish("recent", Platform::Xhs, now - 60);
        fx.publish("stale", Platform::Xhs, now - 40 * 86_400);
        fx.add_feedback("recent", Platform::Xhs, Some(10), Some(1), now - 30);
        fx.add_feedback("stale", Platform::Xhs, Some(9), Some(1), now - 40 * 86_400);

        let week = loop_review(&fx.articles, RetentionWindow::Days7, false).expect("week review");
        assert!(
            week.records.iter().all(|record| record.slug == "recent"),
            "{:?}",
            week.records
        );
        let month = loop_review(&fx.articles, RetentionWindow::Days30, false).expect("month");
        assert!(
            month.records.iter().all(|record| record.slug == "recent"),
            "40 天前的快照连 30d 窗口也不该进来：{:?}",
            month.records
        );
    }

    #[test]
    fn corrupt_archive_manifest_fails_closed() {
        let fx = Fixture::new();
        fx.write("_archive_manifest.json", "{bad json");
        let err = loop_status(&fx.articles).expect_err("损坏清单必须拒绝");
        assert!(matches!(err, AppError::BuildFailed { .. }), "{err:?}");
    }
}
