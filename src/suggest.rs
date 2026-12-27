//! 可审查的 AI 建议稿与 apply 回写（`polish` / `expand --suggest` → `apply-suggestion`）。
//!
//! 按 `docs/GOINK_REFERENCE_ZH.md` §1 落地保守路径：AI 产出先写成独立建议稿和
//! 统一 diff，作者原文一字节不改；`apply-suggestion` 默认也只读，只有显式
//! `--confirm` 且原文指纹与建议稿生成时一致，才把人工确认后的建议写回原文。
//!
//! `ai_reviewed: true` 只在 `--confirm` 这一步由人主动执行时写入，是人工确认声明，
//! 不是程序对事实或合规的背书；平台 AI 声明与发布前手机预览人工确认仍不可省略。

use std::fs;
use std::path::Path;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::article::resolve_article_path;
use crate::error::AppError;

pub const SUGGESTION_SCHEMA: &str = "suggestion/v1";
pub const SUGGESTION_APPLY_SCHEMA: &str = "suggestion-apply/v1";

const MAX_DIFF_LINES: usize = 1500;
const DIFF_CONTEXT: usize = 3;
const SUGGESTION_KEYS: &[&str] = &[
    "suggestion_for",
    "suggestion_action",
    "suggestion_base_hash",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestAction {
    Polish,
    Expand,
}

impl SuggestAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Polish => "polish",
            Self::Expand => "expand",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SuggestionReport {
    pub schema_version: &'static str,
    pub action: &'static str,
    pub original: String,
    pub suggestion: String,
    pub diff: String,
    pub added: usize,
    pub removed: usize,
    pub ai_generated: bool,
    pub requires_confirmation: bool,
    pub next: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SuggestionApplyReport {
    pub schema_version: &'static str,
    pub status: &'static str,
    pub applied: bool,
    pub action: String,
    pub suggestion: String,
    pub target: String,
    pub added: usize,
    pub removed: usize,
    pub ai_reviewed: bool,
    pub requires_confirmation: bool,
    pub note: String,
    pub next: String,
}

/// 把 AI 产出的正文（已带 `ai_generated: true` frontmatter）落成建议稿与 diff。
///
/// 两个输出路径在写之前都先检查不存在，避免只写出一半；写第二个失败时回滚第一个。
pub fn write_suggestion(
    articles_dir: &Path,
    article: &Path,
    action: SuggestAction,
    prepared_body: &str,
    json: bool,
) -> Result<String, AppError> {
    let original_path = resolve_article_path(articles_dir, article);
    let bytes = fs::read(&original_path).map_err(|source| AppError::Io {
        path: original_path.clone(),
        source,
    })?;
    let original = std::str::from_utf8(&bytes).map_err(|_| AppError::ExtractFailed {
        message: format!("{} is not UTF-8 Markdown", original_path.display()),
        hint: "convert the source article to UTF-8 before generating a suggestion".to_owned(),
    })?;
    if prepared_body.trim().is_empty() {
        return Err(AppError::AiRequestFailed {
            status: None,
            reason: "the AI channel produced no text; nothing was written".to_owned(),
        });
    }

    let base_hash = sha256_hex(&bytes);
    let original_name = file_name(&original_path);
    let suggestion_path = sibling_named(&original_path, "suggestion.md");
    let diff_path = sibling_named(&original_path, "suggestion.diff");
    for path in [&suggestion_path, &diff_path] {
        if path.exists() {
            return Err(AppError::ExtractFailed {
                message: format!("suggestion output already exists: {}", path.display()),
                hint: "review or remove the existing suggestion files before generating a new one"
                    .to_owned(),
            });
        }
    }

    let metadata: Vec<(String, String)> = vec![
        ("suggestion_for".to_owned(), original_name.clone()),
        ("suggestion_action".to_owned(), action.as_str().to_owned()),
        ("suggestion_base_hash".to_owned(), base_hash),
    ];
    let suggestion = set_frontmatter_scalars(prepared_body, &metadata);
    let diff = unified_diff(
        original,
        &suggestion,
        &original_name,
        &file_name(&suggestion_path),
    );

    write_pair(&suggestion_path, &suggestion, &diff_path, &diff.text)?;

    let report = SuggestionReport {
        schema_version: SUGGESTION_SCHEMA,
        action: action.as_str(),
        original: original_path.display().to_string(),
        suggestion: suggestion_path.display().to_string(),
        diff: diff_path.display().to_string(),
        added: diff.added,
        removed: diff.removed,
        ai_generated: true,
        requires_confirmation: true,
        next: format!(
            "moonpub apply-suggestion {} --confirm",
            suggestion_path.display()
        ),
    };
    Ok(if json {
        serde_json::to_string(&report).expect("suggestion/v1 is serializable")
    } else {
        render_suggestion_text(&report)
    })
}

/// 审阅建议稿；只有 `confirm` 为真且原文未变时才回写，绝不清掉建议稿与 diff。
pub fn apply_suggestion(
    articles_dir: &Path,
    suggestion: &Path,
    confirm: bool,
    json: bool,
) -> Result<String, AppError> {
    let suggestion_path = resolve_article_path(articles_dir, suggestion);
    let suggestion_text = fs::read_to_string(&suggestion_path).map_err(|source| AppError::Io {
        path: suggestion_path.clone(),
        source,
    })?;
    let meta = suggestion_metadata(&suggestion_text).ok_or_else(|| AppError::ExtractFailed {
        message: format!(
            "{} is missing suggestion metadata",
            suggestion_path.display()
        ),
        hint: "expected suggestion_for, suggestion_action and suggestion_base_hash in frontmatter"
            .to_owned(),
    })?;
    let action = match meta.action.as_str() {
        "polish" => SuggestAction::Polish,
        "expand" => SuggestAction::Expand,
        other => {
            return Err(AppError::ExtractFailed {
                message: format!("unknown suggestion_action: {other}"),
                hint: "expected polish or expand in the suggestion frontmatter".to_owned(),
            });
        }
    };
    if !safe_filename(&meta.for_name) || !is_sha256_hex(&meta.base_hash) {
        return Err(AppError::ExtractFailed {
            message: "suggestion metadata has an unsafe target name or base hash".to_owned(),
            hint: "regenerate the suggestion with moonpub polish --suggest or expand --suggest"
                .to_owned(),
        });
    }

    let target = suggestion_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(&meta.for_name);
    let bytes = fs::read(&target).map_err(|source| AppError::Io {
        path: target.clone(),
        source,
    })?;
    if sha256_hex(&bytes) != meta.base_hash {
        return Err(AppError::ExtractFailed {
            message: format!(
                "{} changed since this suggestion was generated",
                target.display()
            ),
            hint: "review the old diff and regenerate with polish --suggest / expand --suggest"
                .to_owned(),
        });
    }

    let current = std::str::from_utf8(&bytes).map_err(|_| AppError::ExtractFailed {
        message: format!("{} is not UTF-8 Markdown", target.display()),
        hint: "convert the source article to UTF-8 before applying a suggestion".to_owned(),
    })?;
    let cleaned = remove_frontmatter_keys(&suggestion_text, SUGGESTION_KEYS);
    let diff = unified_diff(
        current,
        &cleaned,
        &meta.for_name,
        &file_name(&suggestion_path),
    );
    let applied = if confirm {
        let final_text =
            set_frontmatter_scalars(&cleaned, &[("ai_reviewed".to_owned(), "true".to_owned())]);
        fs::write(&target, &final_text).map_err(|source| AppError::Io {
            path: target.clone(),
            source,
        })?;
        true
    } else {
        false
    };

    let report = SuggestionApplyReport {
        schema_version: SUGGESTION_APPLY_SCHEMA,
        status: if confirm { "applied" } else { "needs_confirmation" },
        applied,
        action: action.as_str().to_owned(),
        suggestion: suggestion_path.display().to_string(),
        target: target.display().to_string(),
        added: diff.added,
        removed: diff.removed,
        ai_reviewed: confirm,
        requires_confirmation: !confirm,
        note: "ai_reviewed: true is a human attestation from --confirm, not a fact or compliance check"
            .to_owned(),
        next: if confirm {
            format!("moonpub draft-audit {}", target.display())
        } else {
            format!(
                "moonpub apply-suggestion {} --confirm",
                suggestion_path.display()
            )
        },
    };
    Ok(if json {
        serde_json::to_string(&report).expect("suggestion-apply/v1 is serializable")
    } else {
        render_apply_text(&report)
    })
}

fn render_suggestion_text(report: &SuggestionReport) -> String {
    format!(
        "suggestion {} ({})\n  original:   {}\n  suggestion: {}\n  diff:       {}\n  lines:      +{} / -{}\n  note: original untouched; review the diff before applying\n  next:       {}\n",
        report.action,
        report.schema_version,
        report.original,
        report.suggestion,
        report.diff,
        report.added,
        report.removed,
        report.next
    )
}

fn render_apply_text(report: &SuggestionApplyReport) -> String {
    format!(
        "apply-suggestion {} ({})\n  status:     {}\n  target:     {}\n  lines:      +{} / -{}\n  ai_reviewed: {}\n  note:       {}\n  next:       {}\n",
        report.action,
        report.schema_version,
        report.status,
        report.target,
        report.added,
        report.removed,
        report.ai_reviewed,
        report.note,
        report.next
    )
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("article.md")
        .to_owned()
}

fn sibling_named(path: &Path, suffix: &str) -> std::path::PathBuf {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("article");
    path.with_file_name(format!("{stem}.{suffix}"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn safe_filename(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains('\n')
        && value.ends_with(".md")
}

fn write_pair(
    first: &Path,
    first_content: &str,
    second: &Path,
    second_content: &str,
) -> Result<(), AppError> {
    fs::write(first, first_content).map_err(|source| AppError::Io {
        path: first.to_path_buf(),
        source,
    })?;
    if let Err(err) = fs::write(second, second_content) {
        let _ = fs::remove_file(first);
        return Err(AppError::Io {
            path: second.to_path_buf(),
            source: err,
        });
    }
    Ok(())
}

struct SuggestionMeta {
    for_name: String,
    action: String,
    base_hash: String,
}

fn suggestion_metadata(content: &str) -> Option<SuggestionMeta> {
    let fields = frontmatter_fields(content);
    Some(SuggestionMeta {
        for_name: fields.get("suggestion_for")?.clone(),
        action: fields.get("suggestion_action")?.clone(),
        base_hash: fields.get("suggestion_base_hash")?.clone(),
    })
}

/// 只读 frontmatter 顶层的标量键值，不解析列表与嵌套结构。
pub(crate) fn frontmatter_fields(content: &str) -> std::collections::BTreeMap<String, String> {
    let mut fields = std::collections::BTreeMap::new();
    let Some((inner, _)) = frontmatter_span(content) else {
        return fields;
    };
    for line in inner.lines() {
        if let Some((key, value)) = line.split_once(':') {
            let value = value.trim().trim_matches(['"', '\'']).trim();
            if !value.is_empty() {
                fields.insert(key.trim().to_owned(), value.to_owned());
            }
        }
    }
    fields
}

/// 返回 frontmatter 内部文本和它结束后的正文起点。
fn frontmatter_span(content: &str) -> Option<(&str, usize)> {
    let body = content.strip_prefix('\u{feff}').unwrap_or(content);
    let trimmed = body.trim_start();
    let lead = body.len() - trimmed.len();
    if !trimmed.starts_with("---\n") && !trimmed.starts_with("---\r\n") {
        return None;
    }
    let rest = &trimmed[3..];
    let end = rest.find("\n---")?;
    let after = trimmed.find("\n---").map(|at| at + 4)?;
    let mut body_start = lead + after;
    while body_start < body.len()
        && (body.as_bytes()[body_start] == b'\n' || body.as_bytes()[body_start] == b'\r')
    {
        body_start += 1;
    }
    Some((rest[..end].trim_start_matches(['\n', '\r']), body_start))
}

/// 在 frontmatter 中写入或替换平铺标量键；没有 frontmatter 时补一个。
pub(crate) fn set_frontmatter_scalars(content: &str, pairs: &[(String, String)]) -> String {
    let Some((inner, body_start)) = frontmatter_span(content) else {
        let keys = pairs
            .iter()
            .map(|(k, v)| format!("{k}: {v}\n"))
            .collect::<String>();
        return format!("---\n{keys}---\n\n{}", content.trim_start());
    };
    let mut lines: Vec<String> = inner.lines().map(str::to_owned).collect();
    for (key, value) in pairs {
        let replacement = format!("{key}: {value}");
        if let Some(existing) = lines
            .iter_mut()
            .find(|line| line.split_once(':').is_some_and(|(k, _)| k.trim() == key))
        {
            *existing = replacement;
        } else {
            lines.push(replacement);
        }
    }
    let body = &content[body_start..];
    format!("---\n{}\n---\n\n{body}", lines.join("\n"))
}

/// 从 frontmatter 中删掉给定的平铺标量键，保留其它字段和正文不变。
fn remove_frontmatter_keys(content: &str, keys: &[&str]) -> String {
    let Some((inner, body_start)) = frontmatter_span(content) else {
        return content.to_owned();
    };
    let lines = inner
        .lines()
        .filter(|line| {
            !line
                .split_once(':')
                .is_some_and(|(key, _)| keys.contains(&key.trim()))
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("---\n{lines}\n---\n\n{}", &content[body_start..])
}

#[derive(Debug)]
struct DiffResult {
    text: String,
    added: usize,
    removed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

fn unified_diff(old: &str, new: &str, old_label: &str, new_label: &str) -> DiffResult {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut out = format!("--- a/{old_label}\n+++ b/{new_label}\n");
    if old_lines.len() > MAX_DIFF_LINES || new_lines.len() > MAX_DIFF_LINES {
        for line in &old_lines {
            out.push('-');
            out.push_str(line);
            out.push('\n');
        }
        for line in &new_lines {
            out.push('+');
            out.push_str(line);
            out.push('\n');
        }
        return DiffResult {
            text: format!(
                "{out}@@ full-file replacement (line diff capped at {MAX_DIFF_LINES} lines) @@\n"
            ),
            added: new_lines.len(),
            removed: old_lines.len(),
        };
    }

    let ops = lcs_ops(&old_lines, &new_lines);
    let mut added = 0;
    let mut removed = 0;
    for op in &ops {
        match op {
            DiffOp::Insert(_) => added += 1,
            DiffOp::Delete(_) => removed += 1,
            DiffOp::Equal(_) => {}
        }
    }
    render_hunks(&ops, &mut out);
    DiffResult {
        text: out,
        added,
        removed,
    }
}

fn lcs_ops<'a>(old: &'a [&'a str], new: &'a [&'a str]) -> Vec<DiffOp<'a>> {
    let (m, n) = (old.len(), new.len());
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if old[i] == new[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut ops = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if old[i] == new[j] {
            ops.push(DiffOp::Equal(old[i]));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(DiffOp::Delete(old[i]));
            i += 1;
        } else {
            ops.push(DiffOp::Insert(new[j]));
            j += 1;
        }
    }
    while i < m {
        ops.push(DiffOp::Delete(old[i]));
        i += 1;
    }
    while j < n {
        ops.push(DiffOp::Insert(new[j]));
        j += 1;
    }
    ops
}

/// 按 3 行上下文把编辑序列切成多个 hunk，相邻过近的变更合并成一个 hunk。
fn render_hunks(ops: &[DiffOp<'_>], out: &mut String) {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        if matches!(op, DiffOp::Equal(_)) {
            continue;
        }
        let start = index.saturating_sub(DIFF_CONTEXT);
        let stop = (index + DIFF_CONTEXT + 1).min(ops.len());
        if let Some(last) = ranges.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(stop);
        } else {
            ranges.push((start, stop));
        }
    }

    for (start, stop) in ranges {
        let mut old_start = 0;
        let mut new_start = 0;
        let mut old_count = 0;
        let mut new_count = 0;
        for op in &ops[..start] {
            match op {
                DiffOp::Equal(_) | DiffOp::Delete(_) => old_start += 1,
                DiffOp::Insert(_) => {}
            }
            match op {
                DiffOp::Equal(_) | DiffOp::Insert(_) => new_start += 1,
                DiffOp::Delete(_) => {}
            }
        }
        let mut body = String::new();
        for op in &ops[start..stop] {
            match op {
                DiffOp::Equal(line) => {
                    body.push(' ');
                    body.push_str(line);
                    body.push('\n');
                    old_count += 1;
                    new_count += 1;
                }
                DiffOp::Delete(line) => {
                    body.push('-');
                    body.push_str(line);
                    body.push('\n');
                    old_count += 1;
                }
                DiffOp::Insert(line) => {
                    body.push('+');
                    body.push_str(line);
                    body.push('\n');
                    new_count += 1;
                }
            }
        }
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            old_start + 1,
            old_count,
            new_start + 1,
            new_count
        ));
        out.push_str(&body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::article::mark_ai_generated;
    use crate::test_helpers::{create_file, temp_root};

    fn suggestion_sample() -> &'static str {
        "---\ntitle: 演示\nsuggestion_for: demo.md\nsuggestion_action: polish\nsuggestion_base_hash: 0000000000000000000000000000000000000000000000000000000000000000\n---\n\n# 演示\n\n新正文\n"
    }

    #[test]
    fn unified_diff_reports_context_and_counts() {
        let old = "a\nb\nc\nd\ne\n";
        let new = "a\nb\nC\nd\ne\n";
        let diff = unified_diff(old, new, "old.md", "new.md");
        assert_eq!((diff.added, diff.removed), (1, 1));
        assert!(
            diff.text
                .starts_with("--- a/old.md\n+++ b/new.md\n@@ -1,5 +1,5 @@\n")
        );
        assert!(diff.text.contains("-c\n+C\n"));
    }

    #[test]
    fn frontmatter_helpers_replace_and_strip_only_suggestion_keys() {
        let marked = set_frontmatter_scalars(
            "---\ntitle: 演示\nai_generated: true\n---\n\n正文",
            &[
                ("suggestion_for".to_owned(), "demo.md".to_owned()),
                ("ai_generated".to_owned(), "true".to_owned()),
            ],
        );
        assert_eq!(marked.matches("ai_generated:").count(), 1);
        assert_eq!(
            frontmatter_fields(&marked).get("suggestion_for"),
            Some(&"demo.md".to_owned())
        );
        let cleaned = remove_frontmatter_keys(&marked, SUGGESTION_KEYS);
        assert!(!cleaned.contains("suggestion_for"));
        assert!(cleaned.contains("title: 演示"));
        assert!(cleaned.contains("ai_generated: true"));
        assert!(cleaned.ends_with("正文"));
    }

    #[test]
    fn write_suggestion_never_touches_original_and_refuses_existing_output()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("suggest-write")?;
        create_file(&root.join("demo.md"), "---\ntitle: 演示\n---\n\n原文\n")?;
        let prepared = mark_ai_generated("---\ntitle: 演示\n---\n\n润色后\n");

        let out = write_suggestion(
            &root,
            Path::new("demo.md"),
            SuggestAction::Polish,
            &prepared,
            true,
        )?;
        assert!(out.contains(r#""requires_confirmation":true"#));
        assert_eq!(
            fs::read_to_string(root.join("demo.md"))?,
            "---\ntitle: 演示\n---\n\n原文\n"
        );
        let suggestion = fs::read_to_string(root.join("demo.suggestion.md"))?;
        assert!(suggestion.contains("ai_generated: true"));
        assert!(suggestion.contains("suggestion_action: polish"));
        assert!(suggestion.contains("suggestion_base_hash: "));
        assert!(
            fs::read_to_string(root.join("demo.suggestion.diff"))?.contains("-原文\n+润色后\n")
        );

        let err = write_suggestion(
            &root,
            Path::new("demo.md"),
            SuggestAction::Polish,
            &prepared,
            false,
        );
        assert!(err.is_err(), "existing suggestion must not be overwritten");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn apply_suggestion_previews_read_only_then_requires_matching_base_hash()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("suggest-apply")?;
        let original = "---\ntitle: 演示\n---\n\n原文\n";
        create_file(&root.join("demo.md"), original)?;
        let base_hash = sha256_hex(original.as_bytes());
        let suggestion = format!(
            "---\ntitle: 演示\nai_generated: true\nsuggestion_for: demo.md\nsuggestion_action: polish\nsuggestion_base_hash: {base_hash}\n---\n\n# 演示\n\n润色后\n"
        );
        create_file(&root.join("demo.suggestion.md"), &suggestion)?;

        let preview = apply_suggestion(&root, Path::new("demo.suggestion.md"), false, true)?;
        assert!(preview.contains(r#""applied":false"#));
        assert_eq!(fs::read_to_string(root.join("demo.md"))?, original);

        let applied = apply_suggestion(&root, Path::new("demo.suggestion.md"), true, true)?;
        assert!(applied.contains(r#""applied":true"#));
        assert!(applied.contains(r#""ai_reviewed":true"#));
        let written = fs::read_to_string(root.join("demo.md"))?;
        assert!(written.contains("ai_generated: true"));
        assert!(written.contains("ai_reviewed: true"));
        assert!(written.contains("润色后"));
        assert!(!written.contains("suggestion_for"));
        assert!(root.join("demo.suggestion.md").exists());

        create_file(
            &root.join("demo.md"),
            "---\ntitle: 演示\n---\n\n改过的原文\n",
        )?;
        assert!(
            apply_suggestion(&root, Path::new("demo.suggestion.md"), true, false).is_err(),
            "stale base hash must fail closed"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn apply_suggestion_rejects_path_traversal_and_bad_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("suggest-bad")?;
        let bad = "---\nsuggestion_for: ../escape.md\nsuggestion_action: polish\nsuggestion_base_hash: 0000000000000000000000000000000000000000000000000000000000000000\n---\n\n正文\n";
        create_file(&root.join("bad.suggestion.md"), bad)?;
        assert!(apply_suggestion(&root, Path::new("bad.suggestion.md"), true, false).is_err());
        assert!(!root.join("escape.md").exists());
        assert!(frontmatter_fields(suggestion_sample()).contains_key("suggestion_action"));
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
