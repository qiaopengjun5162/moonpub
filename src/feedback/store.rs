//! 反馈记录落盘与指标算术。
//!
//! 存储是 append-only 的 JSONL：每条快照保留当时的全部数值，复盘时对每个
//! `(slug, platform)` 取最后一条，既不丢历史（以后算增长曲线直接复用），
//! 也不会让旧快照混进当前汇总。

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::publish_ledger::Platform;

/// 环境变量：覆盖反馈记录文件位置（测试与多文章根分账用）。
pub(crate) const PATH_ENV: &str = "MOONPUB_FEEDBACK_PATH";

/// 发布后的一次反馈快照。
///
/// 指标都是 `Option`：平台不一定给出所有数字（比如分享数），缺的字段显示为
/// 未知并排除在对应汇总之外，绝不当成 0 参与平均或互动率。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackRecord {
    pub slug: String,
    /// 录入时的文章标题，复盘里直接展示；文章改名后仍能看出是哪一篇。
    #[serde(default)]
    pub title: String,
    pub platform: Platform,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub views: Option<u64>,
    #[serde(default)]
    pub likes: Option<u64>,
    #[serde(default)]
    pub comments: Option<u64>,
    #[serde(default)]
    pub collects: Option<u64>,
    #[serde(default)]
    pub shares: Option<u64>,
    #[serde(default)]
    pub note: String,
    /// 录入时间（Unix 秒）。
    pub recorded_at: i64,
}

impl FeedbackRecord {
    /// 至少有一个指标才算一条反馈；全是空的记录没有复盘价值。
    pub fn has_metric(&self) -> bool {
        self.views.is_some()
            || self.likes.is_some()
            || self.comments.is_some()
            || self.collects.is_some()
            || self.shares.is_some()
    }

    /// 互动量：点赞 + 收藏 + 评论。分享单列，不算进互动率（衡量传播，不是反馈）。
    pub fn interactions(&self) -> u64 {
        self.likes.unwrap_or(0) + self.collects.unwrap_or(0) + self.comments.unwrap_or(0)
    }

    /// 互动率（万分比）。观看数未知时是 `None`；观看为 0 时记 0。
    pub fn engagement_rate_bp(&self) -> Option<u64> {
        let views = self.views?;
        if views == 0 {
            return Some(0);
        }
        Some(self.interactions().saturating_mul(10_000) / views)
    }

    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            &self.slug
        } else {
            &self.title
        }
    }
}

/// 反馈记录位置：默认 `<articles>/.moonpub/feedback.jsonl`，
/// `MOONPUB_FEEDBACK_PATH` 可覆盖。
pub(crate) fn feedback_path(articles_dir: &Path) -> PathBuf {
    if let Ok(p) = std::env::var(PATH_ENV)
        && !p.trim().is_empty()
    {
        return PathBuf::from(p.trim());
    }
    articles_dir.join(".moonpub").join("feedback.jsonl")
}

/// 读全部快照。文件不存在算首次运行；坏行直接报错并指出行号——
/// 静默丢一行会让汇总少一篇却看不出来。
pub(crate) fn load_records(path: &Path) -> Result<Vec<FeedbackRecord>, AppError> {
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
        let record = serde_json::from_str::<FeedbackRecord>(line).map_err(|e| AppError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("第 {} 行不是合法的反馈记录：{e}", index + 1),
            ),
        })?;
        if !record.has_metric() {
            return Err(AppError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("第 {} 行没有任何反馈指标", index + 1),
                ),
            });
        }
        records.push(record);
    }
    Ok(records)
}

/// 追加一条快照。append-only：不重写旧行，也不会因为并发追加覆盖别人写入的记录。
pub(crate) fn append_record(path: &Path, record: &FeedbackRecord) -> Result<(), AppError> {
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

/// 每个 `(slug, platform)` 取最后写入的那条快照；位置取首次出现，内容取最新。
pub(crate) fn latest_records(records: &[FeedbackRecord]) -> Vec<FeedbackRecord> {
    let mut positions: HashMap<(String, &'static str), usize> = HashMap::new();
    let mut latest: Vec<FeedbackRecord> = Vec::new();
    for record in records {
        let key = (record.slug.clone(), record.platform.id());
        if let Some(&index) = positions.get(&key) {
            latest[index] = record.clone();
        } else {
            positions.insert(key, latest.len());
            latest.push(record.clone());
        }
    }
    latest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::create_file;

    fn record(slug: &str, platform: Platform, views: Option<u64>) -> FeedbackRecord {
        FeedbackRecord {
            slug: slug.to_owned(),
            title: format!("标题-{slug}"),
            platform,
            url: None,
            views,
            likes: Some(2),
            comments: Some(1),
            collects: Some(0),
            shares: None,
            note: String::new(),
            recorded_at: 1_700_000_000,
        }
    }

    #[test]
    fn metrics_skip_missing_values_and_guard_zero_views() {
        let mut r = record("a", Platform::Xhs, Some(100));
        assert_eq!(r.interactions(), 3);
        assert_eq!(r.engagement_rate_bp(), Some(300));
        r.views = Some(0);
        assert_eq!(r.engagement_rate_bp(), Some(0));
        r.views = None;
        assert_eq!(r.engagement_rate_bp(), None, "观看数未知时不给互动率");
        r.likes = None;
        r.comments = None;
        r.collects = None;
        r.shares = None;
        assert!(!r.has_metric());

        r.shares = Some(5);
        assert!(r.has_metric(), "只填分享也算一条反馈");
    }

    #[test]
    fn load_missing_file_is_empty_and_malformed_line_names_the_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("feedback.jsonl");
        assert!(load_records(&path).unwrap().is_empty());

        let good = serde_json::to_string(&record("a", Platform::Xhs, Some(10))).unwrap();
        let bad = dir.path().join("bad.jsonl");
        create_file(&bad, &format!("{good}\nnot json\n")).unwrap();
        let err = load_records(&bad).unwrap_err().to_string();
        assert!(err.contains("第 2 行"), "{err}");

        let metricless = dir.path().join("metricless.jsonl");
        let mut empty = record("a", Platform::Xhs, None);
        empty.likes = None;
        empty.comments = None;
        empty.collects = None;
        create_file(
            &metricless,
            &format!("{}\n", serde_json::to_string(&empty).unwrap()),
        )
        .unwrap();
        let err = load_records(&metricless).unwrap_err().to_string();
        assert!(err.contains("第 1 行没有任何反馈指标"), "{err}");
    }

    #[test]
    fn append_symbols_roundtrip_and_keep_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".moonpub").join("feedback.jsonl");
        let first = record("a", Platform::Xhs, Some(100));
        let second = FeedbackRecord {
            recorded_at: 1_700_003_600,
            views: Some(250),
            ..first.clone()
        };
        append_record(&path, &first).unwrap();
        append_record(&path, &second).unwrap();
        let loaded = load_records(&path).unwrap();
        assert_eq!(loaded.len(), 2, "append-only 保留两次快照");
        assert_eq!(loaded[0], first);
        assert_eq!(loaded[1].recorded_at, 1_700_003_600);
    }

    #[test]
    fn latest_records_replaces_same_article_platform_and_keeps_first_position() {
        let records = vec![
            record("a", Platform::Xhs, Some(10)),
            record("b", Platform::Xhs, Some(20)),
            FeedbackRecord {
                views: Some(99),
                ..record("a", Platform::Xhs, None)
            },
            record("a", Platform::Bili, Some(5)),
        ];
        let latest = latest_records(&records);
        assert_eq!(latest.len(), 3, "a/xhs 折叠成一条");
        assert_eq!(latest[0].slug, "a");
        assert_eq!(latest[0].platform, Platform::Xhs);
        assert_eq!(latest[0].views, Some(99), "内容取最新");
        assert_eq!(latest[1].slug, "b");
        assert_eq!(latest[2].platform, Platform::Bili);
    }

    #[test]
    fn feedback_path_defaults_under_articles_moonpub() {
        if std::env::var(PATH_ENV).is_err() {
            let path = feedback_path(Path::new("/vault"));
            assert!(path.ends_with(".moonpub/feedback.jsonl"), "{path:?}");
        }
    }
}
