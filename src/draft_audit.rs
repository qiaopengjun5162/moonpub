//! 只读草稿自检（`moonpub draft-audit <article.md>`）。
//!
//! 按 `docs/GOINK_REFERENCE_ZH.md` §3 吸收的原则，在发布前集中回答三个问题：
//! ① 草稿来源是否可追溯；② AI 改写是否已有人工确认标记；③ 渲染产物、封面与
//! 既有质量门是否齐全。事实全部取自本地 Markdown frontmatter 与
//! `preflight` 的确定性检查，不复制第二套门禁实现。
//!
//! 零副作用：不写文件、不调 AI、不联网、不调用微信 API、不开浏览器、不发表。
//! `ai_reviewed: true` 只是作者人工复核后自己写入的声明，不是程序对内容真实性
//! 或合规性的背书；平台 AI 声明与发布前手机预览人工确认仍不可省略。

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::{
    article::{parse_frontmatter, resolve_article_path},
    error::AppError,
    preflight::{PreflightOptions, preflight_article_with},
};

pub const DRAFT_AUDIT_SCHEMA: &str = "draft-audit/v1";

/// 从 `preflight` 复用、与「草稿可审查性」直接相关的检查项。
const REUSED_PREFLIGHT_IDS: &[&str] = &[
    "html",
    "draft_json",
    "cover",
    "artifact_provenance",
    "layout_audit",
    "copy_risk",
    "ai_flavor",
];

/// Inbox 素材 frontmatter 里能定位来源的字段（见 `src/intake.rs::InboxMetadata`）。
const SOURCE_KEYS: &[&str] = &[
    "source",
    "source_title",
    "external_id",
    "source_url",
    "original_file",
];
const SOURCE_LOCATOR_KEYS: &[&str] =
    &["source_title", "external_id", "source_url", "original_file"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditCheck {
    pub id: &'static str,
    pub status: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DraftAuditReport {
    pub schema_version: &'static str,
    pub readonly: bool,
    pub article: String,
    pub status: &'static str,
    pub ai_generated: bool,
    pub ai_reviewed: bool,
    pub checks: Vec<AuditCheck>,
    pub next: String,
}

pub fn run_draft_audit(articles_dir: &Path, article: &Path) -> Result<DraftAuditReport, AppError> {
    let article = resolve_article_path(articles_dir, article);
    let content = fs::read_to_string(&article).map_err(|source| AppError::Io {
        path: article.clone(),
        source,
    })?;
    let front = parse_frontmatter(&content);
    let fields = frontmatter_fields(&content);
    let ai_generated = front.ai_generated;
    let ai_reviewed = truthy_field(&fields, "ai_reviewed");

    let mut checks = vec![
        source_check(&fields),
        ai_rewrite_check(ai_generated, ai_reviewed),
    ];
    let preflight = preflight_article_with(articles_dir, &article, &PreflightOptions::default())?;
    for check in &preflight.checks {
        if REUSED_PREFLIGHT_IDS.contains(&check.id) {
            checks.push(AuditCheck {
                id: check.id,
                status: check.status,
                message: check.message.clone(),
            });
        }
    }
    if checks.is_empty() {
        checks.push(AuditCheck {
            id: "preflight_empty",
            status: "warn",
            message: "preflight returned no reusable checks; inspect the article manually"
                .to_owned(),
        });
    }

    let status = if checks
        .iter()
        .any(|c| c.status == "fail" || c.status == "warn")
    {
        "needs_review"
    } else {
        "ready_for_review"
    };
    Ok(DraftAuditReport {
        schema_version: DRAFT_AUDIT_SCHEMA,
        readonly: true,
        article: article.display().to_string(),
        status,
        ai_generated,
        ai_reviewed,
        checks,
        next: format!("moonpub preflight {}", article.display()),
    })
}

pub fn draft_audit_json(report: &DraftAuditReport) -> String {
    serde_json::to_string(report).expect("draft-audit/v1 report is serializable")
}

pub fn draft_audit_text(report: &DraftAuditReport) -> String {
    let mut out = format!("draft-audit {}\n", report.article);
    out.push_str(&format!("  status:       {}\n", report.status));
    out.push_str(&format!(
        "  ai_generated: {} · ai_reviewed: {}\n",
        report.ai_generated, report.ai_reviewed
    ));
    out.push_str("  checks:\n");
    for check in &report.checks {
        out.push_str(&format!(
            "    {} {:<22} {}\n",
            check.status, check.id, check.message
        ));
    }
    out.push_str("  note: read-only audit; no WeChat API, browser, AI call or file write\n");
    out.push_str(&format!("  next: {}\n", report.next));
    out
}

/// 只扫 frontmatter 区块，取本模块关心的原始标量，不改 `Frontmatter` 公共结构。
fn frontmatter_fields(content: &str) -> std::collections::BTreeMap<String, String> {
    let mut fields = std::collections::BTreeMap::new();
    let body = content
        .strip_prefix('\u{feff}')
        .unwrap_or(content)
        .trim_start();
    if !body.starts_with("---") {
        return fields;
    }
    let rest = &body[3..];
    let end = rest.find("\n---").unwrap_or(rest.len());
    for line in rest[..end].lines() {
        let line = line.trim();
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim().to_owned();
            let value = value.trim().trim_matches(['"', '\'']).trim().to_owned();
            if !value.is_empty() && (SOURCE_KEYS.contains(&key.as_str()) || key == "ai_reviewed") {
                fields.insert(key, value);
            }
        }
    }
    fields
}

fn truthy_field(fields: &std::collections::BTreeMap<String, String>, key: &str) -> bool {
    fields
        .get(key)
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "yes" | "1"))
}

fn source_check(fields: &std::collections::BTreeMap<String, String>) -> AuditCheck {
    let present: Vec<&str> = SOURCE_KEYS
        .iter()
        .copied()
        .filter(|key| fields.contains_key(*key))
        .collect();
    let locators: Vec<&str> = SOURCE_LOCATOR_KEYS
        .iter()
        .copied()
        .filter(|key| fields.contains_key(*key))
        .collect();
    let summary = present
        .iter()
        .map(|key| {
            format!(
                "{key}={}",
                fields.get(*key).map(String::as_str).unwrap_or("")
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    if !locators.is_empty() {
        AuditCheck {
            id: "source_provenance",
            status: "pass",
            message: format!("source provenance recorded: {summary}"),
        }
    } else if fields.contains_key("source") {
        AuditCheck {
            id: "source_provenance",
            status: "warn",
            message: format!(
                "only a source label is recorded ({summary}); add external_id / source_title / source_url / original_file to trace the original Inbox entry"
            ),
        }
    } else {
        AuditCheck {
            id: "source_provenance",
            status: "warn",
            message: "no source provenance in frontmatter; if this draft came from an Inbox entry, add source plus a locator (hand-written originals may ignore this advisory)"
                .to_owned(),
        }
    }
}

fn ai_rewrite_check(ai_generated: bool, ai_reviewed: bool) -> AuditCheck {
    match (ai_generated, ai_reviewed) {
        (true, true) => AuditCheck {
            id: "ai_rewrite_review",
            status: "pass",
            message: "AI-generated draft marked human-reviewed; platform AI declaration and phone preview still required"
                .to_owned(),
        },
        (true, false) => AuditCheck {
            id: "ai_rewrite_review",
            status: "warn",
            message: "AI-generated draft has no human review marker (`ai_reviewed: true`); review facts and compliance before pushing; platform AI declaration still required"
                .to_owned(),
        },
        (false, true) => AuditCheck {
            id: "ai_rewrite_review",
            status: "warn",
            message: "`ai_reviewed: true` set without `ai_generated: true`; clarify whether the draft contains AI-generated material"
                .to_owned(),
        },
        (false, false) => AuditCheck {
            id: "ai_rewrite_review",
            status: "pass",
            message: "no AI generation or human AI-review marker declared in frontmatter"
                .to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::{create_file, temp_root};

    fn audit_root(md: &str) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
        let root = temp_root("draft-audit")?;
        create_file(&root.join("demo.md"), md)?;
        Ok(root)
    }

    fn check<'a>(report: &'a DraftAuditReport, id: &str) -> &'a AuditCheck {
        report
            .checks
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("missing check {id}"))
    }

    #[test]
    fn draft_audit_flags_unconfirmed_ai_rewrite_and_missing_provenance()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = audit_root("---\ntitle: 演示\nai_generated: true\n---\n\n正文。\n")?;
        let report = run_draft_audit(&root, &root.join("demo.md"))?;

        assert_eq!(report.schema_version, DRAFT_AUDIT_SCHEMA);
        assert!(report.readonly);
        assert_eq!(report.status, "needs_review");
        assert!(report.ai_generated && !report.ai_reviewed);
        assert_eq!(check(&report, "source_provenance").status, "warn");
        assert_eq!(check(&report, "ai_rewrite_review").status, "warn");
        assert_eq!(check(&report, "html").status, "fail");
        assert!(draft_audit_text(&report).contains("no WeChat API"));
        assert!(draft_audit_json(&report).contains(r#""readonly":true"#));

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn draft_audit_accepts_traced_and_reviewed_ai_draft() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = audit_root(
            "---\ntitle: 演示\nsource: feishu-minutes\nexternal_id: obcn123\nai_generated: true\nai_reviewed: true\n---\n\n正文。\n",
        )?;
        let report = run_draft_audit(&root, &root.join("demo.md"))?;

        assert_eq!(check(&report, "source_provenance").status, "pass");
        assert!(
            check(&report, "source_provenance")
                .message
                .contains("external_id=obcn123")
        );
        assert_eq!(check(&report, "ai_rewrite_review").status, "pass");

        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn source_label_without_locator_still_warns() -> Result<(), Box<dyn std::error::Error>> {
        let root = audit_root("---\ntitle: 演示\nsource: photos\n---\n\n正文。\n")?;
        let report = run_draft_audit(&root, &root.join("demo.md"))?;
        assert_eq!(check(&report, "source_provenance").status, "warn");
        assert!(
            check(&report, "source_provenance")
                .message
                .contains("only a source label")
        );
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn ai_reviewed_without_ai_generated_warns() -> Result<(), Box<dyn std::error::Error>> {
        let root = audit_root("---\ntitle: 演示\nai_reviewed: true\n---\n\n正文。\n")?;
        let report = run_draft_audit(&root, &root.join("demo.md"))?;
        assert_eq!(check(&report, "ai_rewrite_review").status, "warn");
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn truthy_field_only_accepts_explicit_true_yes_one() {
        let mut fields = std::collections::BTreeMap::new();
        for value in ["true", "Yes", "1", "TRUE"] {
            fields.insert("ai_reviewed".to_owned(), value.to_owned());
            assert!(truthy_field(&fields, "ai_reviewed"), "{value}");
        }
        for value in ["false", "no", "0", "maybe", ""] {
            fields.insert("ai_reviewed".to_owned(), value.to_owned());
            assert!(!truthy_field(&fields, "ai_reviewed"), "{value}");
        }
    }
}
