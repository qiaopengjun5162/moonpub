//! `radar digest` —— 只读本地选题候选清单（候选、理由、来源、重复/相关线索）。
//!
//! 按 `docs/HORIZON_REFERENCE_ZH.md` 的路线建议：先做只读 `radar digest`，只复算本地
//! `.moonpub/trends.jsonl`、`Inbox/` 与 `Articles/drafts|ready` 的标题，不抓取、不调 AI、
//! 不预测平台表现、不生成草稿或推送。理由只取实际观察到的字段；写法类型与重复判断
//! 明确标注为本地标题词启发式，供人工核对。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::AppError;
use crate::suggest::frontmatter_fields;

use super::{DigestQuery, TrendSample, load_all_samples, trend_store_path};

const MAX_INBOX_DEPTH: usize = 3;
const MAX_INBOX_FILES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    origin: &'static str,
    title: String,
    tag: String,
    reasons: Vec<String>,
    source: String,
    locator: String,
    written_as: String,
    dedupe: Option<String>,
    score: u64,
}

pub fn digest_report(articles_dir: &Path, query: &DigestQuery) -> Result<String, AppError> {
    let samples = load_all_samples(&trend_store_path(articles_dir))?;
    let inbox = collect_inbox(articles_dir)?;
    let existing = collect_existing_titles(articles_dir);

    let mut candidates = Vec::new();
    let mut matched_trends = 0usize;
    for sample in &samples {
        if !matches_trend(sample, query) {
            continue;
        }
        matched_trends += 1;
        candidates.push(trend_candidate(sample, &existing));
    }
    let mut matched_inbox = 0usize;
    for item in &inbox {
        if !matches_inbox(item, query) {
            continue;
        }
        matched_inbox += 1;
        candidates.push(inbox_candidate(item, &existing));
    }

    let deduped = dedupe_candidates(&mut candidates);
    Ok(format_digest(
        &candidates,
        matched_trends,
        matched_inbox,
        deduped,
        query.top,
    ))
}

fn matches_trend(sample: &TrendSample, query: &DigestQuery) -> bool {
    if query
        .platform
        .as_deref()
        .is_some_and(|p| p != sample.platform)
    {
        return false;
    }
    if query
        .keyword
        .as_deref()
        .is_some_and(|k| !sample.keyword.contains(k) && !sample.title.contains(k))
    {
        return false;
    }
    true
}

fn matches_inbox(item: &InboxItem, query: &DigestQuery) -> bool {
    if query.platform.as_deref().is_some_and(|p| p != item.source) {
        return false;
    }
    if query.keyword.as_deref().is_some_and(|k| {
        !item.title.contains(k) && !item.source_title.contains(k) && !item.source.contains(k)
    }) {
        return false;
    }
    true
}

fn trend_candidate(sample: &TrendSample, existing: &[(String, String)]) -> Candidate {
    let mut reasons = Vec::new();
    let mut parts = Vec::new();
    if let Some(likes) = sample.likes {
        parts.push(format!("赞 {likes}"));
    }
    if let Some(collects) = sample.collects {
        parts.push(format!("藏 {collects}"));
    }
    if let Some(comments) = sample.comments {
        parts.push(format!("评 {comments}"));
    }
    let score = sample.engagement_score();
    if parts.is_empty() {
        reasons.push("无互动字段，互动分按 0 计，不作为推荐依据".to_owned());
    } else {
        reasons.push(format!("互动分 {score}（{}）", parts.join(" / ")));
    }
    if let Some(views) = sample.views {
        reasons.push(format!("浏览 {views}"));
    }
    if let (Some(views), Some(base)) = (sample.views, sample.account_read_base)
        && base > 0
    {
        reasons.push(format!(
            "低粉爆发 {:.1}x（浏览 {views} / 基线 {base}）",
            views as f64 / base as f64
        ));
    }
    let locator = sample
        .url
        .clone()
        .or_else(|| sample.author.clone())
        .unwrap_or_else(|| "无 URL/作者，按标题定位".to_owned());
    Candidate {
        origin: "trends.jsonl",
        title: sample.title.clone(),
        tag: format!("{} | {}", sample.platform, sample.keyword),
        reasons,
        source: sample.source.clone(),
        locator,
        written_as: written_as_hint(&sample.title, &sample.keyword),
        dedupe: dedupe_hint(&sample.title, existing),
        score,
    }
}

#[derive(Debug, Clone)]
struct InboxItem {
    title: String,
    source: String,
    source_title: String,
    locator: String,
    created: Option<String>,
    path: String,
}

fn inbox_candidate(item: &InboxItem, existing: &[(String, String)]) -> Candidate {
    let mut reasons = vec![format!("本地 Inbox 素材：{}", item.path)];
    if let Some(created) = &item.created {
        reasons.push(format!("记录日期 {created}"));
    }
    Candidate {
        origin: "Inbox",
        title: item.title.clone(),
        tag: if item.source.is_empty() {
            "inbox".to_owned()
        } else {
            item.source.clone()
        },
        reasons,
        source: item.source.clone(),
        locator: item.locator.clone(),
        written_as: written_as_hint(&item.title, &item.source_title),
        dedupe: dedupe_hint(&item.title, existing),
        score: 0,
    }
}

fn written_as_hint(title: &str, keyword: &str) -> String {
    let text = format!("{title} {keyword}");
    if ["教程", "指南", "怎么", "步骤", "入门", "安装", "配置"]
        .iter()
        .any(|word| text.contains(word))
    {
        return "教程候选（标题词启发式，待人工核对）".to_owned();
    }
    if ["读书", "书评", "笔记", "摘录"]
        .iter()
        .any(|word| text.contains(word))
    {
        return "读书笔记候选（标题词启发式，待人工核对）".to_owned();
    }
    "待人工判断（不做类型或流量预测）".to_owned()
}

fn dedupe_hint(title: &str, existing: &[(String, String)]) -> Option<String> {
    let key = normalize_title(title);
    for (label, existing_title) in existing {
        if normalize_title(existing_title) == key {
            return Some(format!("与已有本地标题重复：{label}"));
        }
    }
    for (label, existing_title) in existing {
        if related_titles(&key, &normalize_title(existing_title)) {
            return Some(format!("与已有本地标题相关：{label}"));
        }
    }
    None
}

fn normalize_title(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn related_titles(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let bigrams: BTreeSet<String> = a
        .chars()
        .collect::<Vec<_>>()
        .windows(2)
        .map(|pair| pair.iter().collect())
        .collect();
    let shared = b
        .chars()
        .collect::<Vec<_>>()
        .windows(2)
        .filter(|pair| bigrams.contains(&pair.iter().collect::<String>()))
        .count();
    let smaller = a.chars().count().min(b.chars().count()).saturating_sub(1);
    shared >= 2 && smaller > 0 && shared * 4 >= smaller
}

fn dedupe_candidates(candidates: &mut Vec<Candidate>) -> usize {
    let mut seen = BTreeSet::new();
    let mut unique = Vec::new();
    let mut removed = 0usize;
    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.origin.cmp(b.origin))
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.source.cmp(&b.source))
    });
    for candidate in candidates.drain(..) {
        if seen.insert(normalize_title(&candidate.title)) {
            unique.push(candidate);
        } else {
            removed += 1;
        }
    }
    *candidates = unique;
    removed
}

fn collect_inbox(articles_dir: &Path) -> Result<Vec<InboxItem>, AppError> {
    let root = articles_dir.join("Inbox");
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    collect_md_files(&root, 0, &mut files)?;
    files.sort();
    let mut items = Vec::new();
    for path in files.into_iter().take(MAX_INBOX_FILES) {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let fields = frontmatter_fields(&content);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Inbox")
            .to_owned();
        let title = fields
            .get("source_title")
            .cloned()
            .unwrap_or_else(|| fallback_title(&content).unwrap_or(stem));
        let locator = fields
            .get("source_url")
            .or_else(|| fields.get("external_id"))
            .or_else(|| fields.get("original_file"))
            .cloned()
            .unwrap_or_else(|| path.display().to_string());
        items.push(InboxItem {
            title,
            source: fields.get("source").cloned().unwrap_or_default(),
            source_title: fields.get("source_title").cloned().unwrap_or_default(),
            locator,
            created: fields.get("created").cloned(),
            path: path.display().to_string(),
        });
    }
    Ok(items)
}

fn collect_md_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<(), AppError> {
    if depth > MAX_INBOX_DEPTH || out.len() >= MAX_INBOX_FILES {
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|source| AppError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    for entry in entries.flatten() {
        if out.len() >= MAX_INBOX_FILES {
            break;
        }
        let path = entry.path();
        if path.is_dir() {
            collect_md_files(&path, depth + 1, out)?;
        } else if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
    Ok(())
}

fn fallback_title(content: &str) -> Option<String> {
    content
        .lines()
        .find_map(|line| line.strip_prefix("# ").map(str::trim))
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
}

fn collect_existing_titles(articles_dir: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for subdir in ["Articles/drafts", "Articles/ready"] {
        let dir = articles_dir.join(subdir);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let label = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("untitled")
                .to_owned();
            let title = fs::read_to_string(&path).ok().and_then(|content| {
                frontmatter_fields(&content)
                    .get("title")
                    .cloned()
                    .or_else(|| fallback_title(&content))
            });
            if let Some(title) = title {
                out.push((label, title));
            }
        }
    }
    out
}

fn format_digest(
    candidates: &[Candidate],
    matched_trends: usize,
    matched_inbox: usize,
    deduped: usize,
    top: usize,
) -> String {
    let mut out = format!(
        "radar digest · {} candidates (trends {matched_trends}, inbox {matched_inbox}, deduped {deduped})\n",
        candidates.len()
    );
    if candidates.is_empty() {
        out.push_str("  (本轮没有匹配的本地趋势样本或 Inbox 素材)\n");
    }
    for (idx, candidate) in candidates.iter().take(top).enumerate() {
        out.push_str(&format!(
            "  {}. [{}] {} · {}\n",
            idx + 1,
            candidate.origin,
            candidate.title,
            candidate.tag
        ));
        out.push_str(&format!("     reason: {}\n", candidate.reasons.join("；")));
        out.push_str(&format!(
            "     source: {} | locator: {}\n",
            candidate.source, candidate.locator
        ));
        out.push_str(&format!("     written_as: {}\n", candidate.written_as));
        if let Some(dedupe) = &candidate.dedupe {
            out.push_str(&format!("     dedupe: {dedupe}\n"));
        }
    }
    out.push_str(
        "evidence: 仅复算本地 trends.jsonl 与 Inbox/ 文件；无互动字段按 0 计不当作推荐，写法与重复判断仅为标题词启发式",
    );
    out.push_str(
        "\nnote: 不抓取、不调 AI、不预测平台表现或审核结果；候选须人工核对事实、来源与合规",
    );
    out.push_str(
        "\nnext: 人工确认后再用 moonpub draft-from-inbox <inbox.md> 或手工写稿，绝不自动 push / 发表",
    );
    out.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use crate::radar::{DigestQuery, add_trend_sample, digest_report};
    use crate::test_helpers::temp_root;

    use super::{dedupe_hint, normalize_title, related_titles, written_as_hint};

    #[test]
    fn hint_helpers_are_deterministic_and_grounded() {
        assert_eq!(
            written_as_hint("如何配置 Rust 环境", "教程"),
            "教程候选（标题词启发式，待人工核对）"
        );
        assert_eq!(
            written_as_hint("读《置身事内》笔记", ""),
            "读书笔记候选（标题词启发式，待人工核对）"
        );
        assert_eq!(
            written_as_hint("周末散步", ""),
            "待人工判断（不做类型或流量预测）"
        );
        assert_eq!(normalize_title("A·B！ 标题"), "ab标题");
        assert!(related_titles("磁盘满了编译报错", "磁盘满了编译出错"));
        assert!(!related_titles("磁盘满了", "周末去公园"));
        assert_eq!(
            dedupe_hint("旧标题", &[("draft.md".to_owned(), "旧标题".to_owned())]),
            Some("与已有本地标题重复：draft.md".to_owned())
        );
    }

    #[test]
    fn digest_lists_grounded_candidates_sources_and_dedupe_without_side_effects()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("radar-digest")?;
        std::fs::create_dir_all(root.join("Inbox/Feishu"))?;
        std::fs::create_dir_all(root.join("Articles/drafts"))?;
        std::fs::write(
            root.join("Inbox/Feishu/2026-12-27-note.md"),
            "---\nsource: feishu-minutes\nsource_title: 散步口述\nexternal_id: obcn123\ncreated: 2026-12-27\n---\n\n# 散步\n\n内容",
        )?;
        std::fs::write(
            root.join("Articles/drafts/existing.md"),
            "---\ntitle: 旧版散步口述记录\n---\n\n正文",
        )?;
        add_trend_sample(
            &root,
            &crate::radar::TrendSample {
                platform: "wechat".to_owned(),
                keyword: "AI写作".to_owned(),
                title: "磁盘满了，编译器却报成代码写错了".to_owned(),
                url: Some("https://example.com/post".to_owned()),
                author: Some("demo".to_owned()),
                likes: Some(100),
                collects: Some(50),
                comments: Some(8),
                views: Some(420),
                followers: Some(1000),
                account_read_base: Some(200),
                source: "local-observation".to_owned(),
                captured_at: Some(1_700_000_000),
            },
        )?;
        let before: Vec<String> = std::fs::read_dir(&root)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();

        let report = digest_report(
            &root,
            &DigestQuery {
                platform: None,
                keyword: None,
                top: 10,
            },
        )?;
        assert!(report.contains("radar digest · 2 candidates"), "{report}");
        assert!(
            report.contains("互动分 224（赞 100 / 藏 50 / 评 8）"),
            "{report}"
        );
        assert!(report.contains("低粉爆发 2.1x"), "{report}");
        assert!(
            report.contains("source: local-observation | locator: https://example.com/post"),
            "{report}"
        );
        assert!(report.contains("散步口述"), "{report}");
        assert!(
            report.contains("external_id=obcn123") || report.contains("obcn123"),
            "{report}"
        );
        assert!(report.contains("与已有本地标题"), "{report}");
        assert!(report.contains("不预测平台表现"), "{report}");

        let after: Vec<String> = std::fs::read_dir(&root)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(before, after, "digest 不得创建或修改文件");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn digest_filters_and_dedupes_repeated_titles() -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("radar-digest-filter")?;
        std::fs::create_dir_all(root.join(".moonpub"))?;
        for (platform, likes) in [("wechat", 10), ("wechat", 50), ("xiaohongshu", 30)] {
            let mut line = serde_json::json!({
                "platform": platform,
                "keyword": "AI写作",
                "title": "同一标题",
                "source": "local",
                "likes": likes,
            })
            .to_string();
            line.push('\n');
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(root.join(".moonpub/trends.jsonl"))?
                .write_all(line.as_bytes())?;
        }
        let report = digest_report(
            &root,
            &DigestQuery {
                platform: None,
                keyword: None,
                top: 10,
            },
        )?;
        assert!(report.contains("trends 2, inbox 0, deduped 1"), "{report}");
        assert!(report.contains("互动分 50"), "{report}");
        assert_eq!(report.matches("[trends.jsonl] 同一标题").count(), 1);

        let filtered = digest_report(
            &root,
            &DigestQuery {
                platform: Some("wechat".to_owned()),
                keyword: Some("AI写作".to_owned()),
                top: 10,
            },
        )?;
        assert!(
            filtered.contains("trends 1, inbox 0, deduped 0"),
            "{filtered}"
        );

        let empty = digest_report(
            &root,
            &DigestQuery {
                platform: Some("douyin".to_owned()),
                keyword: None,
                top: 10,
            },
        )?;
        assert!(
            empty.contains("没有匹配的本地趋势样本或 Inbox 素材"),
            "{empty}"
        );

        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
