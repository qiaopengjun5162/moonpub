//! `feedback lesson`：发布过程经验的独立记录与回流。
//!
//! 指标快照回答「效果如何」，lesson 回答「为什么这样改、下次照什么规范做」
//! （沉淀规范见 docs/PUBLISH_EXPERIENCE_ZH.md，PR #692）。一条 lesson 只记
//! 四要素：改了什么 / 为什么 / 结果 / 下次规范，缺一不可；不要求附带任何
//! 指标，也不写入指标快照文件，免得污染复盘口径。
//!
//! 存储与指标快照同形：append-only JSONL，落在
//! `<articles>/.moonpub/publish-lessons.jsonl`。`platform` 为空表示通用规范
//! （所有平台适用）；`brief` 回流时本平台优先、通用其次，无适用条目时才
//! 给最近的其他平台经验并明确标注为参考，不冒充本平台规范。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::article::article_slug;
use crate::error::AppError;
use crate::publish_ledger::{Platform, stamp, unix_now};

use super::{article_title, json_pretty};

/// 环境变量：覆盖 lesson 记录文件位置（测试与多文章根分账用）。
pub(crate) const PATH_ENV: &str = "MOONPUB_LESSONS_PATH";

/// `brief` 最多回流的适用 lesson 条数（本平台 + 通用）。
pub(crate) const BRIEF_LESSON_LIMIT: usize = 5;
/// 无适用条目时回流的最近参考条数（其他平台，只作参考）。
pub(crate) const BRIEF_RECENT_LIMIT: usize = 3;

/// `feedback lesson add` 的原始参数：文章路径可省（省了就是一条不挂在
/// 具体文章上的平台/通用规范），slug / 标题留到执行时补齐。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonDraft {
    pub article: Option<PathBuf>,
    pub platform: Option<Platform>,
    pub changed: String,
    pub why: String,
    /// 为什么的来源：`rule`（平台规则）/ `data`（数据反馈）/ `judgment`
    /// （主观判断）。规范要求标明来源、不把猜测写成结论；可省，省了不猜。
    pub why_kind: Option<String>,
    pub outcome: String,
    pub next_rule: String,
}

/// 一条发布过程经验。四要素字段在落盘时都已校验非空；读取时缺要素的
/// 行直接报错指出行号，与指标快照「坏行不静默丢」同一口径。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    #[serde(default)]
    pub title: String,
    /// 空 = 通用规范，所有平台适用。
    #[serde(default)]
    pub platform: Option<Platform>,
    pub changed: String,
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_kind: Option<String>,
    pub outcome: String,
    pub next_rule: String,
    /// 录入时间（Unix 秒）。
    pub recorded_at: i64,
}

impl LessonRecord {
    /// 四要素齐全才算一条 lesson；空要素没有回流价值。
    pub fn is_complete(&self) -> bool {
        [&self.changed, &self.why, &self.outcome, &self.next_rule]
            .iter()
            .all(|field| !field.trim().is_empty())
    }

    pub fn platform_label(&self) -> &'static str {
        self.platform.map(|p| p.label()).unwrap_or("通用")
    }

    pub fn platform_id(&self) -> &'static str {
        self.platform.map(|p| p.id()).unwrap_or("all")
    }
}

/// lesson 记录位置：默认 `<articles>/.moonpub/publish-lessons.jsonl`，
/// `MOONPUB_LESSONS_PATH` 可覆盖。
pub(crate) fn lessons_path(articles_dir: &Path) -> PathBuf {
    if let Ok(p) = std::env::var(PATH_ENV)
        && !p.trim().is_empty()
    {
        return PathBuf::from(p.trim());
    }
    articles_dir.join(".moonpub").join("publish-lessons.jsonl")
}

/// 读全部 lesson。文件不存在算首次运行（空）；坏行或缺四要素直接报错
/// 并指出行号——静默丢一条会让 brief 少一条规范却看不出来。
pub(crate) fn load_lessons(path: &Path) -> Result<Vec<LessonRecord>, AppError> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(AppError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let mut records = Vec::new();
    for (index, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let record = serde_json::from_str::<LessonRecord>(line).map_err(|e| AppError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("第 {} 行不是合法的发布经验记录：{e}", index + 1),
            ),
        })?;
        if !record.is_complete() {
            return Err(AppError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "第 {} 行缺少四要素（改了什么/为什么/结果/下次规范）",
                        index + 1
                    ),
                ),
            });
        }
        records.push(record);
    }
    Ok(records)
}

/// 追加一条 lesson。append-only：不重写旧行。
pub(crate) fn append_lesson(path: &Path, record: &LessonRecord) -> Result<(), AppError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|source| AppError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|source| AppError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    let line = serde_json::to_string(record).map_err(|e| AppError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::other(e),
    })?;
    writeln!(file, "{line}").map_err(|source| AppError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// 新→旧排序：录入时间倒序，同秒按文件顺序倒序（后写的更新）。
fn newest_first(records: &[LessonRecord]) -> Vec<LessonRecord> {
    let mut indexed: Vec<(usize, &LessonRecord)> = records.iter().enumerate().collect();
    indexed.sort_by(|a, b| {
        b.1.recorded_at
            .cmp(&a.1.recorded_at)
            .then_with(|| b.0.cmp(&a.0))
    });
    indexed.into_iter().map(|(_, r)| r.clone()).collect()
}

/// `lesson list` 的过滤：给了平台就只看适用于该平台的（本平台 + 通用），
/// 与 brief 回流同一口径；slug 子串大小写不敏感。
pub(crate) fn filter_lessons(
    records: &[LessonRecord],
    platform: Option<Platform>,
    slug: Option<&str>,
) -> Vec<LessonRecord> {
    let needle = slug.map(str::to_lowercase);
    newest_first(records)
        .into_iter()
        .filter(|record| {
            platform
                .is_none_or(|target| record.platform.is_none() || record.platform == Some(target))
        })
        .filter(|record| {
            needle.as_deref().is_none_or(|needle| {
                record
                    .slug
                    .as_deref()
                    .is_some_and(|slug| slug.to_lowercase().contains(needle))
            })
        })
        .collect()
}

/// brief 回流的一条 lesson 及其适用范围：`platform` 本平台 / `general`
/// 通用 / `recent` 无适用条目时的最近参考（其他平台，不冒充本平台规范）。
#[derive(Debug, Clone, Serialize)]
pub(crate) struct BriefLesson {
    pub scope: &'static str,
    #[serde(flatten)]
    pub record: LessonRecord,
}

/// 为 brief 挑 lesson：目标平台的最新规范在前、通用规范其次，合计至多
/// [`BRIEF_LESSON_LIMIT`] 条；一条适用都没有时退到最近
/// [`BRIEF_RECENT_LIMIT`] 条并标 `recent`。没有目标平台时全部按新→旧
/// 取至多 [`BRIEF_LESSON_LIMIT`] 条（通用标 `general`，平台专属标
/// `platform`）。无任何 lesson 时返回空，不报错、不编造。
pub(crate) fn select_for_brief(
    records: &[LessonRecord],
    platform: Option<Platform>,
) -> Vec<BriefLesson> {
    let sorted = newest_first(records);
    let Some(target) = platform else {
        return sorted
            .into_iter()
            .take(BRIEF_LESSON_LIMIT)
            .map(|record| BriefLesson {
                scope: if record.platform.is_none() {
                    "general"
                } else {
                    "platform"
                },
                record,
            })
            .collect();
    };
    let mut picked: Vec<BriefLesson> = Vec::new();
    for scope in ["platform", "general"] {
        for record in &sorted {
            let matches = match scope {
                "platform" => record.platform == Some(target),
                _ => record.platform.is_none(),
            };
            if matches && picked.len() < BRIEF_LESSON_LIMIT {
                picked.push(BriefLesson {
                    scope,
                    record: record.clone(),
                });
            }
        }
    }
    if !picked.is_empty() {
        return picked;
    }
    sorted
        .into_iter()
        .take(BRIEF_RECENT_LIMIT)
        .map(|record| BriefLesson {
            scope: "recent",
            record,
        })
        .collect()
}

pub(crate) fn run_lesson_add(
    articles_dir: &Path,
    draft: &LessonDraft,
    json: bool,
) -> Result<String, AppError> {
    let (slug, title) = match &draft.article {
        Some(article) => {
            let slug = article_slug(article)?;
            let title = article_title(articles_dir, article, &slug)?;
            (Some(slug), title)
        }
        None => (None, String::new()),
    };
    let record = LessonRecord {
        slug,
        title,
        platform: draft.platform,
        changed: draft.changed.trim().to_owned(),
        why: draft.why.trim().to_owned(),
        why_kind: draft.why_kind.clone(),
        outcome: draft.outcome.trim().to_owned(),
        next_rule: draft.next_rule.trim().to_owned(),
        recorded_at: unix_now(),
    };
    let path = lessons_path(articles_dir);
    append_lesson(&path, &record)?;
    if json {
        let payload = LessonAddJson {
            schema: "feedback-lesson-add/v1",
            path: path.display().to_string(),
            record: &record,
        };
        return json_pretty(&payload, &path);
    }
    let mut out = format!(
        "已记录发布经验：{}（{}）\n",
        record.platform_label(),
        record.platform_id()
    );
    if let Some(slug) = &record.slug {
        out.push_str(&format!("  文章：{}（{slug}）\n", record.title));
    }
    out.push_str(&lesson_lines(&record, "  "));
    out.push_str(&format!("\n  文件：{}", path.display()));
    Ok(out)
}

#[derive(Serialize)]
struct LessonAddJson<'a> {
    schema: &'static str,
    path: String,
    record: &'a LessonRecord,
}

/// 四要素的文本呈现，add 回执 / list / brief 共用同一套标签。
pub(crate) fn lesson_lines(record: &LessonRecord, indent: &str) -> String {
    let why_kind = record
        .why_kind
        .as_deref()
        .map(|kind| format!("（来源：{}）", why_kind_label(kind)))
        .unwrap_or_default();
    format!(
        "{indent}改了什么：{}\n{indent}为什么：{}{why_kind}\n{indent}结果：{}\n{indent}下次规范：{}",
        record.changed, record.why, record.outcome, record.next_rule
    )
}

pub(crate) fn why_kind_label(kind: &str) -> &str {
    match kind {
        "rule" => "规则",
        "data" => "数据",
        "judgment" => "判断",
        other => other,
    }
}

pub(crate) fn run_lesson_list(
    articles_dir: &Path,
    platform: Option<Platform>,
    slug: Option<&str>,
    limit: usize,
    json: bool,
) -> Result<String, AppError> {
    let path = lessons_path(articles_dir);
    let all = load_lessons(&path)?;
    let mut rows = filter_lessons(&all, platform, slug);
    let total = rows.len();
    rows.truncate(limit);
    if json {
        let payload = LessonListJson {
            schema: "feedback-lesson-list/v1",
            path: path.display().to_string(),
            total,
            records: &rows,
        };
        return json_pretty(&payload, &path);
    }
    let mut out = format!("feedback lesson · {total} 条发布经验");
    if total > rows.len() {
        out.push_str(&format!("（显示前 {} 条）", rows.len()));
    }
    out.push('\n');
    if rows.is_empty() {
        out.push_str(
            "  （暂无记录；发布后用 `moonpub feedback lesson add --platform <id> --changed <改了什么> --why <为什么> --outcome <结果或待观察> --next <下次规范>` 记一条，不需要附带指标）",
        );
        return Ok(out.trim_end().to_owned());
    }
    for record in &rows {
        let slug = record
            .slug
            .as_deref()
            .map(|slug| format!(" · {slug}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "- [{}] {}{} · 记录于 {}\n",
            record.platform_id(),
            record.platform_label(),
            slug,
            stamp(record.recorded_at)
        ));
        out.push_str(&lesson_lines(record, "  "));
        out.push('\n');
    }
    Ok(out.trim_end().to_owned())
}

#[derive(Serialize)]
struct LessonListJson<'a> {
    schema: &'static str,
    path: String,
    total: usize,
    records: &'a [LessonRecord],
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::{create_file, temp_root};

    fn lesson(
        platform: Option<Platform>,
        slug: Option<&str>,
        next_rule: &str,
        at: i64,
    ) -> LessonRecord {
        LessonRecord {
            slug: slug.map(str::to_owned),
            title: String::new(),
            platform,
            changed: "改了标题".to_owned(),
            why: "平台规则".to_owned(),
            why_kind: Some("rule".to_owned()),
            outcome: "待观察".to_owned(),
            next_rule: next_rule.to_owned(),
            recorded_at: at,
        }
    }

    fn draft(platform: Option<Platform>) -> LessonDraft {
        LessonDraft {
            article: None,
            platform,
            changed: "抖音图文漏配音乐，删掉重发".to_owned(),
            why: "抖音图文必须配热门音乐".to_owned(),
            why_kind: Some("rule".to_owned()),
            outcome: "重发后正常".to_owned(),
            next_rule: "抖音图文发布前必须配热门音乐".to_owned(),
        }
    }

    #[test]
    fn add_without_metrics_or_article_records_four_elements() {
        let root = temp_root("feedback-lesson-add").unwrap();
        let output = run_lesson_add(&root, &draft(Some(Platform::Douyin)), false).unwrap();
        assert!(
            output.contains("已记录发布经验：抖音（douyin）"),
            "{output}"
        );
        assert!(
            output.contains("下次规范：抖音图文发布前必须配热门音乐"),
            "{output}"
        );
        assert!(output.contains("publish-lessons.jsonl"), "{output}");

        let records = load_lessons(&lessons_path(&root)).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].platform, Some(Platform::Douyin));
        assert_eq!(records[0].slug, None);
        assert!(records[0].is_complete());
        // 独立文件：不污染指标快照。
        assert!(
            crate::feedback::load_records(&crate::feedback::feedback_path(&root))
                .unwrap()
                .is_empty()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn add_with_article_links_slug_and_title_and_json() {
        let root = temp_root("feedback-lesson-article").unwrap();
        create_file(&root.join("demo.md"), "---\ntitle: 演示标题\n---\n\n正文\n").unwrap();
        let mut draft = draft(Some(Platform::Xhs));
        draft.article = Some(PathBuf::from("demo.md"));
        let output = run_lesson_add(&root, &draft, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&output).unwrap();
        assert_eq!(value["schema"], "feedback-lesson-add/v1");
        assert_eq!(value["record"]["slug"], "demo");
        assert_eq!(value["record"]["title"], "演示标题");
        assert_eq!(value["record"]["platform"], "xhs");
        assert_eq!(value["record"]["why_kind"], "rule");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn add_missing_article_is_an_error_and_writes_nothing() {
        let root = temp_root("feedback-lesson-missing").unwrap();
        let mut draft = draft(None);
        draft.article = Some(PathBuf::from("nope.md"));
        let err = run_lesson_add(&root, &draft, false).unwrap_err();
        assert!(err.to_string().contains("nope.md"), "{err}");
        assert!(load_lessons(&lessons_path(&root)).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn load_missing_file_is_empty_and_bad_lines_name_the_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("publish-lessons.jsonl");
        assert!(load_lessons(&path).unwrap().is_empty());

        let good =
            serde_json::to_string(&lesson(Some(Platform::Douyin), None, "配音乐", 10)).unwrap();
        create_file(&path, &format!("{good}\nnot json\n")).unwrap();
        let err = load_lessons(&path).unwrap_err().to_string();
        assert!(err.contains("第 2 行"), "{err}");

        // 缺四要素（如下次规范为空）的行不静默放行。
        let incomplete = dir.path().join("incomplete.jsonl");
        let mut record = lesson(None, None, "配音乐", 10);
        record.next_rule = "  ".to_owned();
        create_file(
            &incomplete,
            &format!("{}\n", serde_json::to_string(&record).unwrap()),
        )
        .unwrap();
        let err = load_lessons(&incomplete).unwrap_err().to_string();
        assert!(err.contains("第 1 行缺少四要素"), "{err}");

        // 旧式最小行（无 slug/title/why_kind/platform 字段）仍可读：
        // 通用规范，四要素齐全即可。
        let minimal = dir.path().join("minimal.jsonl");
        create_file(
            &minimal,
            "{\"changed\":\"a\",\"why\":\"b\",\"outcome\":\"待观察\",\"next_rule\":\"c\",\"recorded_at\":1}\n",
        )
        .unwrap();
        let loaded = load_lessons(&minimal).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].platform, None);
    }

    #[test]
    fn append_keeps_history_and_list_filters_by_platform_and_slug() {
        let root = temp_root("feedback-lesson-list").unwrap();
        let path = lessons_path(&root);
        for record in [
            lesson(Some(Platform::Douyin), Some("alpha"), "抖音配音乐", 10),
            lesson(Some(Platform::Xhs), Some("beta"), "小红书标题压字数", 20),
            lesson(None, None, "AI 声明逐平台核查", 30),
        ] {
            append_lesson(&path, &record).unwrap();
        }
        assert_eq!(
            load_lessons(&path).unwrap().len(),
            3,
            "append-only 保留历史"
        );

        // 平台过滤 = 本平台 + 通用，不带其他平台；新→旧。
        let output = run_lesson_list(&root, Some(Platform::Douyin), None, 10, false).unwrap();
        assert!(
            output.contains("3 条") || output.contains("2 条"),
            "{output}"
        );
        assert!(output.contains("抖音配音乐"), "{output}");
        assert!(
            output.contains("AI 声明逐平台核查"),
            "通用规范适用抖音：{output}"
        );
        assert!(!output.contains("小红书标题压字数"), "{output}");
        assert!(
            output.find("AI 声明").unwrap() < output.find("抖音配音乐").unwrap(),
            "新→旧：{output}"
        );

        let by_slug = run_lesson_list(&root, None, Some("BET"), 10, false).unwrap();
        assert!(by_slug.contains("小红书标题压字数"), "{by_slug}");
        assert!(!by_slug.contains("抖音配音乐"), "{by_slug}");

        let json = run_lesson_list(&root, Some(Platform::Xhs), None, 1, true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schema"], "feedback-lesson-list/v1");
        assert_eq!(value["total"], 2, "xhs 本平台 + 通用");
        assert_eq!(value["records"].as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn list_without_records_prints_the_add_hint() {
        let root = temp_root("feedback-lesson-empty").unwrap();
        let output = run_lesson_list(&root, None, None, 10, false).unwrap();
        assert!(output.contains("暂无记录"), "{output}");
        assert!(output.contains("feedback lesson add"), "{output}");
        assert!(output.contains("不需要附带指标"), "{output}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn brief_selection_prefers_platform_then_general_then_recent() {
        let records = vec![
            lesson(Some(Platform::Xhs), None, "小红书规范", 30),
            lesson(None, None, "通用规范", 20),
            lesson(Some(Platform::Douyin), None, "抖音配音乐", 10),
        ];
        let picked = select_for_brief(&records, Some(Platform::Douyin));
        assert_eq!(picked.len(), 2);
        assert_eq!(picked[0].scope, "platform");
        assert_eq!(picked[0].record.next_rule, "抖音配音乐");
        assert_eq!(picked[1].scope, "general");

        // 无本平台、无通用：退到最近的其他平台并标 recent，不冒充。
        let only_xhs = vec![lesson(Some(Platform::Xhs), None, "小红书规范", 30)];
        let picked = select_for_brief(&only_xhs, Some(Platform::Douyin));
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].scope, "recent");

        // 无目标平台：全部新→旧。
        let picked = select_for_brief(&records, None);
        assert_eq!(picked.len(), 3);
        assert_eq!(picked[0].record.next_rule, "小红书规范");

        // 无 lesson：空，不报错。
        assert!(select_for_brief(&[], Some(Platform::Douyin)).is_empty());
        assert!(select_for_brief(&[], None).is_empty());
    }

    #[test]
    fn brief_selection_caps_applicable_lessons() {
        let records: Vec<LessonRecord> = (0..8)
            .map(|i| lesson(Some(Platform::Douyin), None, &format!("规范{i}"), i))
            .collect();
        let picked = select_for_brief(&records, Some(Platform::Douyin));
        assert_eq!(picked.len(), BRIEF_LESSON_LIMIT);
        assert_eq!(picked[0].record.next_rule, "规范7", "最新在前");
    }
}
