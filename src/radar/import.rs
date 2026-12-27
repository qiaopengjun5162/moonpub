use std::fs;
use std::path::Path;

use crate::error::AppError;

use super::{TrendSample, add_trend_sample};

/// CSV column header names we recognise (case-insensitive).
const COL_PLATFORM: &[&str] = &["platform", "平台"];
const COL_KEYWORD: &[&str] = &["keyword", "关键词", "keywords"];
const COL_TITLE: &[&str] = &["title", "标题"];
const COL_URL: &[&str] = &["url", "链接"];
const COL_AUTHOR: &[&str] = &["author", "作者"];
const COL_LIKES: &[&str] = &["likes", "点赞", "like_count"];
const COL_COLLECTS: &[&str] = &["collects", "收藏", "collect_count", "favorites"];
const COL_COMMENTS: &[&str] = &["comments", "评论", "comment_count"];
const COL_VIEWS: &[&str] = &["views", "播放量", "浏览量", "阅读量", "read_num", "read"];
const COL_FOLLOWERS: &[&str] = &["followers", "fans", "粉丝", "粉丝数"];
const COL_READ_BASE: &[&str] = &[
    "read_base",
    "account_read_base",
    "阅读基线",
    "历史阅读基线",
    "账号日常阅读量",
];
const COL_SOURCE: &[&str] = &["source", "来源"];

pub fn import_csv(
    articles_dir: &Path,
    csv_path: &Path,
    default_platform: Option<&str>,
) -> Result<String, AppError> {
    let content = fs::read_to_string(csv_path).map_err(|source| AppError::Io {
        path: csv_path.to_path_buf(),
        source,
    })?;

    let mut lines = content.lines();
    let header_line = lines
        .next()
        .ok_or_else(|| AppError::InvalidCsv("empty file".to_owned()))?;
    let headers: Vec<String> = parse_csv_row(header_line);

    fn col_index(headers: &[String], names: &[&str]) -> Option<usize> {
        headers.iter().position(|h| {
            let lower = h.to_lowercase();
            names.iter().any(|n| lower == *n)
        })
    }

    let idx_platform = col_index(&headers, COL_PLATFORM);
    let idx_keyword = col_index(&headers, COL_KEYWORD)
        .ok_or_else(|| AppError::InvalidCsv("missing 'keyword' column".to_owned()))?;
    let idx_title = col_index(&headers, COL_TITLE)
        .ok_or_else(|| AppError::InvalidCsv("missing 'title' column".to_owned()))?;
    let idx_url = col_index(&headers, COL_URL);
    let idx_author = col_index(&headers, COL_AUTHOR);
    let idx_likes = col_index(&headers, COL_LIKES);
    let idx_collects = col_index(&headers, COL_COLLECTS);
    let idx_comments = col_index(&headers, COL_COMMENTS);
    let idx_views = col_index(&headers, COL_VIEWS);
    let idx_followers = col_index(&headers, COL_FOLLOWERS);
    let idx_read_base = col_index(&headers, COL_READ_BASE);
    let idx_source = col_index(&headers, COL_SOURCE);

    // Parse every row before writing anything: a malformed metric must fail the
    // whole import instead of silently dropping data and leaving a half-import
    // behind (which a retry would then duplicate).
    let mut samples = Vec::new();
    for (row_offset, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let line_no = row_offset + 2; // header is physical line 1
        let cols = parse_csv_row(line);
        let get = |idx: Option<usize>| -> Option<String> {
            idx.and_then(|i| cols.get(i))
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        };
        // `get` has already filtered out blank cells, so a `Some` here means the
        // user actually filled the column. A parse failure is a data error, not
        // an absent value — never turn it into None with `.parse().ok()`.
        let parse_metric = |idx: Option<usize>| -> Result<Option<u64>, AppError> {
            let Some(value) = get(idx) else {
                return Ok(None);
            };
            let column = idx
                .and_then(|i| headers.get(i))
                .map(String::as_str)
                .unwrap_or("metric");
            value.parse::<u64>().map(Some).map_err(|_| {
                AppError::InvalidCsv(format!(
                    "line {line_no}: invalid unsigned integer in '{column}' column: {value:?}"
                ))
            })
        };

        let platform = get(idx_platform)
            .or_else(|| default_platform.map(str::to_owned))
            .unwrap_or_else(|| "unknown".to_owned());
        let keyword = match get(Some(idx_keyword)) {
            Some(v) => v,
            None => continue,
        };
        let title = match get(Some(idx_title)) {
            Some(v) => v,
            None => continue,
        };

        samples.push(TrendSample {
            platform,
            keyword,
            title,
            url: get(idx_url),
            author: get(idx_author),
            likes: parse_metric(idx_likes)?,
            collects: parse_metric(idx_collects)?,
            comments: parse_metric(idx_comments)?,
            views: parse_metric(idx_views)?,
            followers: parse_metric(idx_followers)?,
            account_read_base: parse_metric(idx_read_base)?,
            source: get(idx_source).unwrap_or_else(|| "csv".to_owned()),
            captured_at: None,
        });
    }

    let mut count = 0u32;
    for sample in &samples {
        add_trend_sample(articles_dir, sample)?;
        count += 1;
    }

    Ok(format!(
        "imported {count} samples from {}",
        csv_path.display()
    ))
}

/// Parse a single CSV row, respecting double-quoted fields.
pub(crate) fn parse_csv_row(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '"' if in_quotes => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            }
            '"' => in_quotes = true,
            ',' if !in_quotes => {
                fields.push(current.clone());
                current.clear();
            }
            other => current.push(other),
        }
    }
    fields.push(current);
    fields
}
