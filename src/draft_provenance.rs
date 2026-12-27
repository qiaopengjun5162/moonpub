//! 草稿处理记录的最小元数据（不引入数据库）。
//!
//! 按 `docs/GOINK_REFERENCE_ZH.md` §2 / 后续优先级 3：把 Inbox 素材已有的来源定位字段和
//! 「由哪个 Inbox、经哪个处理动作产生」写进草稿 frontmatter，让 `draft-audit` 与人工审阅
//! 能沿本地 Markdown 追溯，而不是把素材和 AI 改写过程变成黑箱。只复制客观存在的值，
//! 不编造来源、不覆盖作者已有字段、不改动发布门禁。

use std::path::Path;

use crate::suggest::{frontmatter_fields, set_frontmatter_scalars};

/// Inbox 素材里可搬到草稿的来源定位键（顺序与 `draft_audit::SOURCE_KEYS` 对齐）。
const INBOX_PROVENANCE_KEYS: &[&str] = &[
    "source",
    "source_title",
    "external_id",
    "source_url",
    "original_file",
    "captured_at",
    "minute_token",
];

const DRAFT_PROCESSING_ACTION: &str = "draft-from-inbox";
const MAX_SCALAR_CHARS: usize = 240;

/// 把 Inbox 的来源定位与处理动作并入 AI 产出的草稿 frontmatter。
///
/// `draft_from` 与 `draft_action` 是处理事实，始终写明；来源键只在 Inbox 确实存在、
/// 草稿尚未提供同名 keys 时补齐，避免覆盖模型或作者已有的声明。
pub(crate) fn attach_inbox_provenance(
    articles_dir: &Path,
    inbox: &Path,
    inbox_content: &str,
    article: &str,
) -> String {
    let pairs = provenance_pairs(articles_dir, inbox, inbox_content, article);
    set_frontmatter_scalars(article, &pairs)
}

fn provenance_pairs(
    articles_dir: &Path,
    inbox: &Path,
    inbox_content: &str,
    article: &str,
) -> Vec<(String, String)> {
    let inbox_fields = frontmatter_fields(inbox_content);
    let article_fields = frontmatter_fields(article);
    let mut pairs = Vec::new();

    if let Some(from) = safe_scalar(&relative_inbox_path(articles_dir, inbox)) {
        pairs.push(("draft_from".to_owned(), yaml_scalar(&from)));
    }
    pairs.push((
        "draft_action".to_owned(),
        yaml_scalar(DRAFT_PROCESSING_ACTION),
    ));
    for key in INBOX_PROVENANCE_KEYS {
        let Some(value) = inbox_fields.get(*key) else {
            continue;
        };
        if article_fields.contains_key(*key) {
            continue;
        }
        if let Some(safe) = safe_scalar(value) {
            pairs.push(((*key).to_owned(), yaml_scalar(&safe)));
        }
    }
    pairs
}

fn relative_inbox_path(articles_dir: &Path, inbox: &Path) -> String {
    let relative = inbox.strip_prefix(articles_dir).unwrap_or_else(|_| {
        Path::new(
            inbox
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Inbox"),
        )
    });
    relative.to_string_lossy().replace('\\', "/")
}

fn safe_scalar(value: &str) -> Option<String> {
    let clean = value.trim().trim_matches(['"', '\'']).trim();
    if clean.is_empty() || clean.chars().any(char::is_control) {
        return None;
    }
    Some(clean.chars().take(MAX_SCALAR_CHARS).collect())
}

fn yaml_scalar(value: &str) -> String {
    let needs_quotes = value.contains(": ")
        || value.contains(" #")
        || value.starts_with(['&', '*', '!', '|', '>', '\'', '"', '%', '@', '?', '-']);
    if needs_quotes {
        format!("\"{}\"", value.replace('"', "\\\""))
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_inbox_source_locators_and_processing_action() {
        let root = Path::new("/workspace/Articles");
        let inbox = root.join("Inbox/Feishu/2026-12-27-note.md");
        let inbox_content = "---\nsource: feishu-minutes\nstatus: inbox\ncreated: 2026-12-27\ntype: voice-note\nexternal_id: token-1\nsource_title: 散步口述\nsource_url: https://example.com/minutes/1\n---\n\n转写正文";
        let article = "---\ntitle: 草稿\nai_generated: true\n---\n\n正文";

        let out = attach_inbox_provenance(root, &inbox, inbox_content, article);
        assert!(
            out.contains("draft_from: Inbox/Feishu/2026-12-27-note.md"),
            "{out}"
        );
        assert!(out.contains("draft_action: draft-from-inbox"), "{out}");
        assert!(out.contains("source: feishu-minutes"), "{out}");
        assert!(out.contains("source_title: 散步口述"), "{out}");
        assert!(out.contains("external_id: token-1"), "{out}");
        assert!(
            out.contains("source_url: https://example.com/minutes/1"),
            "{out}"
        );
        assert!(
            !out.contains("status: inbox"),
            "Inbox 状态不该污染草稿: {out}"
        );
        assert!(
            !out.contains("type: voice-note"),
            "Inbox 类型不该污染草稿: {out}"
        );
    }

    #[test]
    fn never_overwrites_existing_article_fields() {
        let root = Path::new("/workspace/Articles");
        let inbox = root.join("Inbox/Feishu/note.md");
        let inbox_content = "---\nsource: feishu-minutes\nexternal_id: inbox-token\n---\n\n转写";
        let article = "---\ntitle: 草稿\nsource: manual-note\nexternal_id: author-id\n---\n\n正文";

        let out = attach_inbox_provenance(root, &inbox, inbox_content, article);
        assert_eq!(out.matches("source:").count(), 1, "{out}");
        assert!(out.contains("source: manual-note"), "{out}");
        assert!(out.contains("external_id: author-id"), "{out}");
        assert!(out.contains("draft_from: Inbox/Feishu/note.md"), "{out}");
    }

    #[test]
    fn handles_inbox_without_frontmatter_and_quotes_unsafe_scalars() {
        let root = Path::new("/workspace/Articles");
        let inbox = Path::new("/elsewhere/口述: 草稿 #1.md");
        let article = "正文";

        let out = attach_inbox_provenance(root, inbox, "# 无 frontmatter", article);
        assert!(out.contains("draft_from: \"口述: 草稿 #1.md\""), "{out}");
        assert!(out.contains("draft_action: draft-from-inbox"), "{out}");
        assert!(!out.contains("source:"), "没有来源不可编造: {out}");
        assert!(frontmatter_fields(&out).contains_key("draft_from"));
    }

    #[test]
    fn draft_from_inbox_writes_traceable_metadata_through_suggestion_chain()
    -> Result<(), Box<dyn std::error::Error>> {
        let root =
            std::env::temp_dir().join(format!("moonpub-draft-provenance-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let inbox = root.join("Inbox/Feishu/2026-12-27-walk.md");
        std::fs::create_dir_all(inbox.parent().expect("inbox parent"))?;
        std::fs::write(
            &inbox,
            "---\nsource: feishu-minutes\nstatus: inbox\ncreated: 2026-12-27\ntype: voice-note\nexternal_id: obcn123\nsource_title: 散步口述\n---\n\n转写正文",
        )?;
        let cfg = crate::config::Config {
            ai_provider: Some("deepseek".to_owned()),
            ai_api_key: Some("test-key".to_owned()),
            ..crate::config::Config::default()
        };

        crate::ai::set_test_ai_response(Some("---\ntitle: 散步\n---\n\n正文。"));
        let output = crate::ai_workflow::draft_from_inbox(&root, &cfg, &inbox)?;
        crate::ai::set_test_ai_response(None);

        let draft = std::fs::read_to_string(&output.path)?;
        assert!(
            draft.contains("draft_from: Inbox/Feishu/2026-12-27-walk.md"),
            "{draft}"
        );
        assert!(draft.contains("draft_action: draft-from-inbox"), "{draft}");
        assert!(draft.contains("external_id: obcn123"), "{draft}");
        let report = crate::draft_audit::run_draft_audit(&root, &output.path)?;
        let provenance = report
            .checks
            .iter()
            .find(|c| c.id == "source_provenance")
            .expect("source_provenance check");
        assert_eq!(provenance.status, "pass");

        let prepared = draft.replace("正文。", "改过的正文。");
        crate::suggest::write_suggestion(
            &root,
            &output.path,
            crate::suggest::SuggestAction::Polish,
            &prepared,
            true,
        )?;
        let stem = output
            .path
            .file_stem()
            .expect("draft stem")
            .to_string_lossy();
        let suggestion = output.path.with_file_name(format!("{stem}.suggestion.md"));
        crate::suggest::apply_suggestion(&root, &suggestion, true, true)?;

        let final_draft = std::fs::read_to_string(&output.path)?;
        assert!(final_draft.contains("draft_from: Inbox/Feishu/2026-12-27-walk.md"));
        assert!(final_draft.contains("draft_action: draft-from-inbox"));
        assert!(final_draft.contains("external_id: obcn123"));
        assert!(final_draft.contains("ai_generated: true"));
        assert!(final_draft.contains("ai_reviewed: true"));
        assert!(!final_draft.contains("suggestion_base_hash"));
        assert!(final_draft.contains("改过的正文。"));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
