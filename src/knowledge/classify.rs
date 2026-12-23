//! 存档分级判定器（T021）：按 `policy::RULES` 的「有序规则表 + 首个命中生效」
//! 把一条相对路径落进四档归属。
//!
//! 判定是纯函数：不碰文件系统，所有事实（是否有溯源记录、被谁引用）由调用方
//! 传入。三条口径：
//! - 规则表里没有的路径 fail-closed 进 `待人工判定`，不猜「应该能删」。
//! - 命中 `丢弃` 档但被引用（引用链 / 已发布台账 / 反馈记录）→ 改判 `进 Obsidian`
//!   并挂闭集理由（`已发布` / `作为证据` / `被引用`），`basis` 统一为
//!   `reference.protected`，让报告能看出是保护生效而不是命中保留规则。
//! - 密钥/凭据类一律 `待人工判定` 并打 `credential` 标记，永不进 `丢弃`。

use super::archive::glob_match;
use super::model::{RetentionKind, RetentionReason, RetentionTier};
use super::policy::{
    FALLBACK_BASIS, LEDGER_UNTRUSTED_BASIS, PROTECTED_BASIS, PathPattern, RULES, RetentionRule,
};

/// 一条路径的分级结论：`basis` 指向命中规则或保护/兜底依据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Classification {
    pub kind: RetentionKind,
    pub tier: RetentionTier,
    pub reason: Option<RetentionReason>,
    pub basis: String,
    pub credential: bool,
}

/// 按规则表判定 `rel`（相对扫描根的 `/` 分隔路径）。
pub(crate) fn classify(
    rel: &str,
    has_provenance: bool,
    referenced_by: &[String],
) -> Classification {
    let Some(rule) = matching_rule(rel, has_provenance) else {
        return Classification {
            kind: RetentionKind::Source,
            tier: RetentionTier::Manual,
            reason: None,
            basis: FALLBACK_BASIS.to_owned(),
            credential: false,
        };
    };
    if rule.credential {
        return Classification {
            kind: rule.kind,
            tier: RetentionTier::Manual,
            reason: None,
            basis: rule.basis.to_owned(),
            credential: true,
        };
    }
    if rule.tier == RetentionTier::Discard && !referenced_by.is_empty() {
        return Classification {
            kind: rule.kind,
            tier: RetentionTier::Obsidian,
            reason: Some(protection_reason(referenced_by)),
            basis: PROTECTED_BASIS.to_owned(),
            credential: false,
        };
    }
    Classification {
        kind: rule.kind,
        tier: rule.tier,
        reason: rule.reason,
        basis: rule.basis.to_owned(),
        credential: false,
    }
}

/// 台账不可信时 fail-closed：把所有 `丢弃` 候选降为 `待人工判定` 并换上
/// [`LEDGER_UNTRUSTED_BASIS`]，不在不完整的引用事实下给出可删除结论。
pub(crate) fn downgrade_untrusted_ledger(classification: Classification) -> Classification {
    if classification.tier != RetentionTier::Discard {
        return classification;
    }
    Classification {
        tier: RetentionTier::Manual,
        reason: None,
        basis: LEDGER_UNTRUSTED_BASIS.to_owned(),
        ..classification
    }
}

fn matching_rule(rel: &str, has_provenance: bool) -> Option<&'static RetentionRule> {
    RULES
        .iter()
        .find(|rule| path_matches(&rule.pattern, rel, has_provenance))
}

fn path_matches(pattern: &PathPattern, rel: &str, has_provenance: bool) -> bool {
    match pattern {
        PathPattern::Prefix(prefix) => rel.starts_with(prefix),
        PathPattern::Exact(exact) => rel == *exact,
        PathPattern::Name(name) => basename(rel) == *name,
        PathPattern::NameGlob(glob) => glob_match(glob, basename(rel)),
        PathPattern::SegmentGlob(glob) => rel.split('/').any(|segment| glob_match(glob, segment)),
        PathPattern::Suffix(suffix) => rel.ends_with(suffix),
        PathPattern::ProvenanceHtml => {
            has_provenance && rel.to_ascii_lowercase().ends_with(".html")
        }
    }
}

fn basename(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// 被引用保护的闭集理由：台账（已发布）> 反馈（证据）> 普通引用（被引用）。
fn protection_reason(referenced_by: &[String]) -> RetentionReason {
    if referenced_by
        .iter()
        .any(|source| source.starts_with("ledger:"))
    {
        RetentionReason::Published
    } else if referenced_by
        .iter()
        .any(|source| source.starts_with("feedback:"))
    {
        RetentionReason::Evidence
    } else {
        RetentionReason::Referenced
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_class(
        rel: &str,
        has_provenance: bool,
        refs: &[String],
        want: (
            RetentionKind,
            RetentionTier,
            Option<RetentionReason>,
            &str,
            bool,
        ),
    ) {
        let got = classify(rel, has_provenance, refs);
        assert_eq!(
            (
                got.kind,
                got.tier,
                got.reason,
                got.basis.as_str(),
                got.credential
            ),
            want,
            "unexpected classification for {rel}"
        );
    }

    #[test]
    fn output_html_is_derived_and_discard_but_inbox_markdown_is_source() {
        assert_class(
            "output/x.html",
            false,
            &[],
            (
                RetentionKind::Derived,
                RetentionTier::Discard,
                None,
                "derived.output",
                false,
            ),
        );
        assert_class(
            "Inbox/note.md",
            false,
            &[],
            (
                RetentionKind::Source,
                RetentionTier::Obsidian,
                Some(RetentionReason::OnlyCopy),
                "source.authored",
                false,
            ),
        );
    }

    #[test]
    fn publish_copy_gets_an_explicit_tier_and_never_silently_kept() {
        // 既不在创作源目录、也没命中任何保留规则 → fail-closed 待人工判定。
        assert_class(
            "ready/gzh.publish-copy.md",
            false,
            &[],
            (
                RetentionKind::Source,
                RetentionTier::Manual,
                None,
                FALLBACK_BASIS,
                false,
            ),
        );
        // 同一文件名在创作源目录里 → 唯一归属为进 Obsidian 的源资产。
        assert_class(
            "Inbox/x.publish-copy.md",
            false,
            &[],
            (
                RetentionKind::Source,
                RetentionTier::Obsidian,
                Some(RetentionReason::OnlyCopy),
                "source.authored",
                false,
            ),
        );
    }

    #[test]
    fn referenced_discard_is_protected_and_reports_the_source() {
        assert_class(
            "output/post.html",
            false,
            &["ledger:post:wechat".to_owned()],
            (
                RetentionKind::Derived,
                RetentionTier::Obsidian,
                Some(RetentionReason::Published),
                PROTECTED_BASIS,
                false,
            ),
        );
        assert_class(
            "output/post.html",
            false,
            &["feedback:post:xhs".to_owned()],
            (
                RetentionKind::Derived,
                RetentionTier::Obsidian,
                Some(RetentionReason::Evidence),
                PROTECTED_BASIS,
                false,
            ),
        );
        assert_class(
            "output/post.html",
            false,
            &["link:Inbox/ref.md".to_owned()],
            (
                RetentionKind::Derived,
                RetentionTier::Obsidian,
                Some(RetentionReason::Referenced),
                PROTECTED_BASIS,
                false,
            ),
        );
    }

    #[test]
    fn credentials_are_flagged_and_never_enter_discard() {
        for rel in [".env", "certs/dev.pem", ".moonpub/wechat-image/a.png"] {
            assert_class(
                rel,
                false,
                &[],
                (
                    RetentionKind::Source,
                    RetentionTier::Manual,
                    None,
                    "runtime.credential",
                    true,
                ),
            );
        }
    }

    #[test]
    fn rule_order_beats_later_matches() {
        assert_class(
            "src/main.rs",
            false,
            &[],
            (
                RetentionKind::Source,
                RetentionTier::Git,
                Some(RetentionReason::OnlyCopy),
                "source.project",
                false,
            ),
        );
        assert_class(
            "writing/articles/post.md",
            false,
            &[],
            (
                RetentionKind::Source,
                RetentionTier::Obsidian,
                Some(RetentionReason::OnlyCopy),
                "source.authored",
                false,
            ),
        );
        assert_class(
            "writing/articles/post.bak",
            false,
            &[],
            (
                RetentionKind::Derived,
                RetentionTier::Discard,
                None,
                "derived.build-artifact",
                false,
            ),
        );
        assert_class(
            ".moonpub/publish-ledger.json",
            false,
            &[],
            (
                RetentionKind::Derived,
                RetentionTier::Obsidian,
                Some(RetentionReason::Evidence),
                "evidence.runtime-record",
                false,
            ),
        );
        assert_class(
            ".moonpub/plan-1.json",
            false,
            &[],
            (
                RetentionKind::Derived,
                RetentionTier::Obsidian,
                Some(RetentionReason::Evidence),
                "derived.moonpub-state",
                false,
            ),
        );
        assert_class(
            "node_modules/x/index.js",
            false,
            &[],
            (
                RetentionKind::Derived,
                RetentionTier::Discard,
                None,
                "derived.dependencies",
                false,
            ),
        );
    }

    #[test]
    fn untrusted_ledger_downgrades_only_discard_candidates() {
        let discard = classify("output/x.html", false, &[]);
        let downgraded = downgrade_untrusted_ledger(discard);
        assert_eq!(downgraded.kind, RetentionKind::Derived);
        assert_eq!(downgraded.tier, RetentionTier::Manual);
        assert!(downgraded.reason.is_none());
        assert_eq!(downgraded.basis, LEDGER_UNTRUSTED_BASIS);
        assert!(!downgraded.credential);

        for (rel, refs) in [
            ("Inbox/note.md", Vec::new()),
            (".env", Vec::new()),
            ("output/post.html", vec!["ledger:post:wechat".to_owned()]),
        ] {
            let before = classify(rel, false, &refs);
            assert_eq!(downgrade_untrusted_ledger(before.clone()), before);
        }
    }

    #[test]
    fn provenance_html_is_only_derived_when_the_record_is_present() {
        assert_class(
            "Articles/drafts/post.html",
            true,
            &[],
            (
                RetentionKind::Derived,
                RetentionTier::Discard,
                None,
                "provenance.render-record",
                false,
            ),
        );
        assert_class(
            "Articles/drafts/post.html",
            false,
            &[],
            (
                RetentionKind::Source,
                RetentionTier::Obsidian,
                Some(RetentionReason::OnlyCopy),
                "source.authored",
                false,
            ),
        );
        // 更早的 output 前缀规则优先于溯源规则。
        assert_class(
            "output/x.html",
            true,
            &[],
            (
                RetentionKind::Derived,
                RetentionTier::Discard,
                None,
                "derived.output",
                false,
            ),
        );
    }
}
