//! `feedback sync-xhs`：把 `xhs-analyze --json` 的只读报告搬进反馈台账。
//!
//! 边界：只读报告文件 + 本地台账，不开浏览器、不写平台。拆出来的理由是
//! `xhs-analyze` 已经能拿到指标，`feedback add` 已经能记账，中间这一段此前
//! 靠人肉抄数字 —— 本模块只做确定性的对齐与搬运，不做任何判断性预测。
//!
//! 对齐规则：统一台账里 xhs 回执 URL 的 note id 是强键，精确相等才认；
//! 标题归一化只在显式 `--match-title` 时兜底，且结果会 printed 出来给人看。
//! 两种都没对上的笔记一律报出、不写。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::article::{extract_title_from_body, parse_frontmatter};
use crate::error::AppError;
use crate::publish_ledger::{self, Ledger, Platform, ledger_path, unix_now};
use crate::xhs_analyze::NoteRow;

use super::{FeedbackRecord, append_record, feedback_path, json_pretty, load_records};

/// 只取报告里的 `notes`。`AccountReport` 的 `mode` 是 `&'static str`，
/// 整份反序列化会踩生命周期；其余字段（summary / top_by_* / notice）本命令用不上。
#[derive(Debug, Deserialize)]
struct ReportEnvelope {
    #[serde(default)]
    notes: Vec<NoteRow>,
}

/// 发布回执 URL → note id。只认两种 xhs 路径，别的形状不猜。
fn note_id_from_url(url: &str) -> Option<String> {
    let path = url.split_once("xiaohongshu.com")?.1;
    let path = path.split(['?', '#']).next()?;
    let id = path
        .strip_prefix("/explore/")
        .or_else(|| path.strip_prefix("/discovery/item/"))?
        .trim_matches('/');
    (!id.is_empty()).then(|| id.to_owned())
}

/// 标题归一化：字母数字与 CJK 保留，其余当分隔符，ASCII 转小写。
/// 只用于兜底匹配的相等判定，不用于展示。
fn normalize_title(title: &str) -> String {
    let mut out = String::new();
    for ch in title.chars() {
        if ch.is_alphanumeric() {
            out.extend(ch.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_owned()
}

/// 台账里的 xhs 已发布记录 → (note id, slug)。
fn ledger_note_index(ledger: &Ledger) -> HashMap<String, String> {
    let mut index = HashMap::new();
    for record in &ledger.entries {
        if record.platform != Platform::Xhs {
            continue;
        }
        let Some(url) = &record.url else {
            continue;
        };
        if let Some(id) = note_id_from_url(url) {
            index.insert(id, record.slug.clone());
        }
    }
    index
}

/// slug → 归一化文章标题。读不到文章文件时退化为 slug 本身，不猜第二个标题。
fn ledger_title_index(articles_dir: &Path, ledger: &Ledger) -> HashMap<String, String> {
    let mut index = HashMap::new();
    for record in &ledger.entries {
        if record.platform != Platform::Xhs || index.contains_key(&record.slug) {
            continue;
        }
        let path = articles_dir.join(format!("{}.md", record.slug));
        let title = fs::read_to_string(&path)
            .ok()
            .map(|raw| {
                let front = parse_frontmatter(&raw);
                front
                    .title
                    .filter(|title| !title.trim().is_empty())
                    .or_else(|| extract_title_from_body(&raw))
                    .unwrap_or_else(|| record.slug.clone())
                    .trim()
                    .to_owned()
            })
            .unwrap_or_else(|| record.slug.clone());
        index.insert(record.slug.clone(), normalize_title(&title));
    }
    index
}

/// 一条待写入的快照计划。`matched_by` 明说对齐依据，方便人复核。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SyncPlan {
    pub slug: String,
    pub title: String,
    pub note_id: String,
    pub matched_by: &'static str,
    pub views: u64,
    pub likes: u64,
    pub comments: u64,
    pub collects: u64,
    pub shares: u64,
}

/// 把报告里的笔记对到文章。强键优先；标题兜底只在开关打开时参与。
fn match_notes(
    rows: &[NoteRow],
    by_note: &HashMap<String, String>,
    by_title: &HashMap<String, String>,
    match_title: bool,
) -> (Vec<SyncPlan>, Vec<String>) {
    let mut plans = Vec::new();
    let mut unmatched = Vec::new();
    for row in rows {
        let by_id = by_note.get(&row.id).cloned();
        let by_heading = if by_id.is_none() && match_title {
            let needle = normalize_title(&row.title);
            (!needle.is_empty())
                .then(|| {
                    by_title
                        .iter()
                        .find(|(_, title)| **title == needle)
                        .map(|(slug, _)| slug.clone())
                })
                .flatten()
        } else {
            None
        };
        let Some((slug, matched_by)) = by_id
            .map(|slug| (slug, "ledger_note_id"))
            .or_else(|| by_heading.map(|slug| (slug, "title")))
        else {
            unmatched.push(format!("{}（{}）", row.id, row.title));
            continue;
        };
        plans.push(SyncPlan {
            slug,
            title: row.title.clone(),
            note_id: row.id.clone(),
            matched_by,
            views: row.view_count,
            likes: row.likes,
            comments: row.comments_count,
            collects: row.collected_count,
            shares: row.shared_count,
        });
    }
    (plans, unmatched)
}

/// 同日同 (slug, platform) 已有快照就跳过：一天一条，跨天再追加，增长才算得出来。
fn without_same_day(
    plans: Vec<SyncPlan>,
    records: &[FeedbackRecord],
    now: i64,
) -> (Vec<SyncPlan>, Vec<String>) {
    let today = publish_ledger::stamp(now);
    let today = &today[..10];
    let seen: HashSet<&str> = records
        .iter()
        .filter(|record| {
            record.platform == Platform::Xhs
                && publish_ledger::stamp(record.recorded_at).starts_with(today)
        })
        .map(|record| record.slug.as_str())
        .collect();
    let mut kept = Vec::new();
    let mut skipped = Vec::new();
    for plan in plans {
        if seen.contains(plan.slug.as_str()) {
            skipped.push(plan.slug);
        } else {
            kept.push(plan);
        }
    }
    (kept, skipped)
}

fn record_from_plan(plan: &SyncPlan, url: Option<String>, now: i64) -> FeedbackRecord {
    FeedbackRecord {
        slug: plan.slug.clone(),
        title: plan.title.clone(),
        platform: Platform::Xhs,
        url,
        views: Some(plan.views),
        likes: Some(plan.likes),
        comments: Some(plan.comments),
        collects: Some(plan.collects),
        shares: Some(plan.shares),
        note: format!("sync-xhs: note {} via {}", plan.note_id, plan.matched_by),
        recorded_at: now,
    }
}

fn ledger_url(ledger: &Ledger, slug: &str) -> Option<String> {
    ledger
        .entries
        .iter()
        .find(|record| record.slug == slug && record.platform == Platform::Xhs)
        .and_then(|record| record.url.clone())
}

#[derive(Serialize)]
struct SyncJson<'a> {
    schema: &'static str,
    report: &'a str,
    path: String,
    applied: bool,
    plans: &'a [SyncPlan],
    unmatched: &'a [String],
    skipped_same_day: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    ledger_warning: Option<&'a str>,
}

fn sync_text(
    plans: &[SyncPlan],
    unmatched: &[String],
    skipped: &[String],
    path: &Path,
    applied: bool,
    ledger_warning: Option<&str>,
) -> String {
    let mut out = format!(
        "feedback sync-xhs · {}",
        if applied {
            format!("已写入 {} 条", plans.len())
        } else {
            "预览（未写入，加 --apply 才落盘）".to_owned()
        }
    );
    if let Some(warning) = ledger_warning {
        out.push_str(&format!("\n⚠ {warning}"));
    }
    out.push_str(&format!("\n  反馈文件：{}", path.display()));
    if plans.is_empty() {
        out.push_str("\n  没有可写入的快照。");
    } else {
        out.push_str("\n  快照：");
        for plan in plans {
            out.push_str(&format!(
                "\n  - [{}] {} ← {}（{}）：views={} likes={} collects={} comments={} shares={}",
                plan.slug,
                plan.title,
                plan.note_id,
                plan.matched_by,
                plan.views,
                plan.likes,
                plan.collects,
                plan.comments,
                plan.shares
            ));
        }
    }
    if !unmatched.is_empty() {
        out.push_str("\n  未匹配（不写入）：");
        for row in unmatched {
            out.push_str(&format!("\n  - {row}"));
        }
    }
    if !skipped.is_empty() {
        out.push_str(&format!(
            "\n  同日已有快照、跳过 {} 条：{}",
            skipped.len(),
            skipped.join("、")
        ));
    }
    out
}

pub(crate) fn run_sync(
    articles_dir: &Path,
    report_path: &Path,
    apply: bool,
    match_title: bool,
    json: bool,
) -> Result<String, AppError> {
    let raw = fs::read_to_string(report_path).map_err(|source| AppError::Io {
        path: report_path.to_path_buf(),
        source,
    })?;
    let envelope: ReportEnvelope = serde_json::from_str(&raw).map_err(|error| AppError::Io {
        path: report_path.to_path_buf(),
        source: std::io::Error::other(error),
    })?;
    let (ledger, ledger_warning) = Ledger::load(&ledger_path(articles_dir));
    let by_note = ledger_note_index(&ledger);
    let by_title = if match_title {
        ledger_title_index(articles_dir, &ledger)
    } else {
        HashMap::new()
    };
    let (plans, unmatched) = match_notes(&envelope.notes, &by_note, &by_title, match_title);
    let now = unix_now();
    let feedback_path = feedback_path(articles_dir);
    let existing = load_records(&feedback_path)?;
    let (plans, skipped) = without_same_day(plans, &existing, now);
    if apply {
        for plan in &plans {
            let record = record_from_plan(plan, ledger_url(&ledger, &plan.slug), now);
            append_record(&feedback_path, &record)?;
        }
    }
    if json {
        let payload = SyncJson {
            schema: "feedback-sync-xhs/v1",
            report: &report_path.display().to_string(),
            path: feedback_path.display().to_string(),
            applied: apply,
            plans: &plans,
            unmatched: &unmatched,
            skipped_same_day: &skipped,
            ledger_warning: ledger_warning.as_deref(),
        };
        return json_pretty(&payload, &feedback_path);
    }
    Ok(sync_text(
        &plans,
        &unmatched,
        &skipped,
        &feedback_path,
        apply,
        ledger_warning.as_deref(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::publish_ledger::PublishRecord;
    use crate::receipt::Execution;
    use crate::test_helpers::{create_file, temp_root};

    fn note(id: &str, title: &str, views: u64) -> NoteRow {
        NoteRow {
            id: id.to_owned(),
            title: title.to_owned(),
            time_text: "2026-12-20 10:00".to_owned(),
            view_count: views,
            likes: views / 10,
            collected_count: views / 20,
            comments_count: views / 50,
            shared_count: views / 100,
            image_count: 3,
            note_type: "normal".to_owned(),
            sticky: false,
        }
    }

    fn record(slug: &str, url: &str, at: i64) -> PublishRecord {
        PublishRecord {
            slug: slug.to_owned(),
            platform: Platform::Xhs,
            execution: Execution::Published,
            url: Some(url.to_owned()),
            detail: String::new(),
            at,
        }
    }

    fn report(root: &Path, rows: &[NoteRow]) -> std::path::PathBuf {
        let path = root.join("report.json");
        let body = serde_json::json!({ "notes": rows }).to_string();
        create_file(&path, &body).expect("write report");
        path
    }

    fn ledger_with(root: &Path, entries: Vec<PublishRecord>) {
        let mut ledger = Ledger::default();
        for entry in entries {
            ledger.record(entry);
        }
        ledger
            .save(&publish_ledger::ledger_path(root))
            .expect("write ledger");
    }

    #[test]
    fn note_id_is_the_strong_key_and_other_url_shapes_are_not_guessed() {
        assert_eq!(
            note_id_from_url("https://www.xiaohongshu.com/explore/abc123?x=1"),
            Some("abc123".to_owned())
        );
        assert_eq!(
            note_id_from_url("https://www.xiaohongshu.com/discovery/item/def456#top"),
            Some("def456".to_owned())
        );
        assert_eq!(note_id_from_url("https://example.com/explore/abc123"), None);
        assert_eq!(
            note_id_from_url("https://www.xiaohongshu.com/explore/"),
            None
        );
    }

    #[test]
    fn ledger_note_id_matches_without_the_title_switch() {
        let root = temp_root("sync-strong").expect("temp root");
        ledger_with(
            &root,
            vec![record(
                "hello",
                "https://www.xiaohongshu.com/explore/abc123",
                1,
            )],
        );
        let path = report(&root, &[note("abc123", "完全不同的标题", 1000)]);
        let out = run_sync(&root, &path, false, false, false).expect("sync");
        assert!(out.contains("[hello]"), "out: {out}");
        assert!(out.contains("ledger_note_id"), "out: {out}");
        assert!(out.contains("未写入"), "out: {out}");
        assert!(!feedback_path(&root).exists(), "preview must not write");
    }

    #[test]
    fn title_fallback_is_opt_in_and_reports_its_own_match() {
        let root = temp_root("sync-title").expect("temp root");
        create_file(
            &root.join("hello.md"),
            "---\ntitle: Rust 渲染管线入门\n---\n\n正文",
        )
        .expect("article");
        ledger_with(
            &root,
            vec![record(
                "hello",
                "https://www.xiaohongshu.com/explore/other",
                1,
            )],
        );
        let path = report(&root, &[note("new-id", "Rust 渲染管线入门", 800)]);
        let strict = run_sync(&root, &path, false, false, false).expect("strict sync");
        assert!(strict.contains("未匹配"), "strict must not guess: {strict}");
        let loose = run_sync(&root, &path, false, true, false).expect("loose sync");
        assert!(loose.contains("[hello]"), "out: {loose}");
        assert!(loose.contains("（title）"), "out: {loose}");
    }

    #[test]
    fn apply_appends_one_snapshot_and_skips_the_same_day() {
        let root = temp_root("sync-apply").expect("temp root");
        ledger_with(
            &root,
            vec![record(
                "hello",
                "https://www.xiaohongshu.com/explore/abc123",
                1,
            )],
        );
        let path = report(&root, &[note("abc123", "标题", 1000)]);
        let first = run_sync(&root, &path, true, false, false).expect("apply");
        assert!(first.contains("已写入 1 条"), "out: {first}");
        let records = load_records(&feedback_path(&root)).expect("records");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].views, Some(1000));
        assert_eq!(records[0].likes, Some(100));
        assert_eq!(records[0].collects, Some(50));
        assert!(records[0].note.contains("via ledger_note_id"));
        let second = run_sync(&root, &path, true, false, false).expect("second apply");
        assert!(second.contains("跳过 1 条"), "out: {second}");
        assert_eq!(
            load_records(&feedback_path(&root)).expect("records").len(),
            1
        );
    }

    #[test]
    fn unmatched_notes_are_reported_never_written() {
        let root = temp_root("sync-unmatched").expect("temp root");
        ledger_with(
            &root,
            vec![record(
                "hello",
                "https://www.xiaohongshu.com/explore/abc123",
                1,
            )],
        );
        let path = report(&root, &[note("zzz", "没对上的笔记", 500)]);
        let out = run_sync(&root, &path, true, false, false).expect("sync");
        assert!(out.contains("未匹配（不写入）"), "out: {out}");
        assert!(out.contains("zzz（没对上的笔记）"), "out: {out}");
        assert!(!feedback_path(&root).exists(), "no unmatched write");
    }

    #[test]
    fn json_payload_carries_the_schema_and_the_match_evidence() {
        let root = temp_root("sync-json").expect("temp root");
        ledger_with(
            &root,
            vec![record(
                "hello",
                "https://www.xiaohongshu.com/explore/abc123",
                1,
            )],
        );
        let path = report(&root, &[note("abc123", "标题", 1000)]);
        let out = run_sync(&root, &path, false, false, true).expect("json sync");
        let value: serde_json::Value = serde_json::from_str(&out).expect("valid json");
        assert_eq!(value["schema"], "feedback-sync-xhs/v1");
        assert_eq!(value["applied"], false);
        assert_eq!(value["plans"][0]["matched_by"], "ledger_note_id");
        assert_eq!(value["plans"][0]["views"], 1000);
    }

    #[test]
    fn a_broken_report_is_an_error_not_an_empty_sync() {
        let root = temp_root("sync-broken").expect("temp root");
        let path = root.join("broken.json");
        create_file(&path, "not json").expect("write broken report");
        let error = run_sync(&root, &path, false, false, false).expect_err("broken report");
        assert!(matches!(error, AppError::Io { .. }), "{error:?}");
    }
}
