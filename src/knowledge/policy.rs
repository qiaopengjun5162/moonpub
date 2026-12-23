//! 保留策略的唯一常量表（design §2.2.3）。
//!
//! 判据目标：每个本地文件按「有序规则表 + 首个命中生效」落进四档归属
//! （进 git / 进 Obsidian / 丢弃 / 待人工判定），`basis` 就是命中规则的
//! 稳定标识，扫描与清理都从这张表复算，不在调用处散落路径字面量。
//!
//! 三条硬口径：
//! - 「能否由命令重建」是源/派生总判据：可重建的派生产物才允许进 `丢弃`。
//! - 任何「保留」必须挂一个闭集理由（`RetentionReason`），无理由派生产物
//!   默认进可回收；规则表由单测钉住「保留档必有理由」。
//! - 密钥/凭据类只提示不删：`credential` 规则即使被误改档位，`apply` 也
//!   会按 `basis` 拒绝删除。

use super::model::{RetentionKind, RetentionReason, RetentionTier};

/// 列表报告的明细上限：条目再多也只输出 top-N，聚合计数仍按全量算。
pub(crate) const MAX_ENTRIES: usize = 500;

/// 未命中任何规则时的兜底依据（fail-closed 进待人工判定）。
pub(crate) const FALLBACK_BASIS: &str = "manual.fallback";

/// 被引用保护生效时的依据：派生产物因引用链被留下，不删。
pub(crate) const PROTECTED_BASIS: &str = "reference.protected";

/// 台账不可信（旧格式无审计链 / 链校验失败 / 解析失败）时的 fail-closed 依据：
/// 引用事实不完整，原本要进 `丢弃` 的条目一律改判 `待人工判定`。
pub(crate) const LEDGER_UNTRUSTED_BASIS: &str = "manual.ledger-untrusted";

/// 密钥/凭据类的依据：只提示不删。
pub(crate) const CREDENTIAL_BASIS: &str = "runtime.credential";

/// 保留期限：立即回收 / 超期后回收 / 永久保留。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RetentionPeriod {
    /// 0 天：无引用即可立即回收。
    Immediate,
    /// N 天：文件年龄达到 N 天才进入可回收。
    Days(u32),
    /// 永久：永不自动删。
    Permanent,
}

impl RetentionPeriod {
    /// 给定文件年龄（秒）判断是否已过保留期。`Permanent` 恒为否（fail-closed）。
    pub(crate) fn is_due(self, age_seconds: u64) -> bool {
        match self {
            Self::Immediate => true,
            Self::Days(days) => age_seconds >= u64::from(days) * 86_400,
            Self::Permanent => false,
        }
    }
}

/// 路径匹配器：数据驱动的判定原语，避免在 `classify` 里写大 `match` 嵌套。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathPattern {
    /// 相对路径以该前缀开头（目录前缀带尾 `/`）。
    Prefix(&'static str),
    /// 整个相对路径逐字相等。
    Exact(&'static str),
    /// 文件名（最后一段）逐字相等。
    Name(&'static str),
    /// 文件名 glob（`*` / `?`）。
    NameGlob(&'static str),
    /// 任一路径段（目录名或文件名）glob。
    SegmentGlob(&'static str),
    /// 路径以该后缀结尾（扩展名类）。
    Suffix(&'static str),
    /// 同目录存在 `<stem>.render.json` 溯源记录佐证的 `*.html`。
    ProvenanceHtml,
}

/// 一条保留策略：模式 → 源/派生、默认归属、保留期限、理由与凭据标记。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RetentionRule {
    pub basis: &'static str,
    pub pattern: PathPattern,
    pub kind: RetentionKind,
    pub tier: RetentionTier,
    pub reason: Option<RetentionReason>,
    pub period: RetentionPeriod,
    /// 密钥/凭据类：只提示不删。
    pub credential: bool,
}

const fn rule(
    basis: &'static str,
    pattern: PathPattern,
    kind: RetentionKind,
    tier: RetentionTier,
    reason: Option<RetentionReason>,
    period: RetentionPeriod,
) -> RetentionRule {
    RetentionRule {
        basis,
        pattern,
        kind,
        tier,
        reason,
        period,
        credential: false,
    }
}

const fn credential(pattern: PathPattern) -> RetentionRule {
    RetentionRule {
        basis: CREDENTIAL_BASIS,
        pattern,
        kind: RetentionKind::Source,
        tier: RetentionTier::Manual,
        reason: None,
        period: RetentionPeriod::Permanent,
        credential: true,
    }
}

/// 有序规则表（首个命中生效）。顺序即优先级：
/// 凭据 → 证据文件 → `.moonpub` 计划 → `output`/`target`/`node_modules`
/// → 溯源 html → 构建残留 → 项目代码 → 创作源 → 原始媒体。
pub(crate) const RULES: &[RetentionRule] = &[
    // ── 运行态凭据：只提示不删（fail-closed 进待人工判定） ──
    credential(PathPattern::Exact(".env")),
    credential(PathPattern::Prefix(".env.")),
    credential(PathPattern::Suffix(".pem")),
    credential(PathPattern::Suffix(".key")),
    credential(PathPattern::Prefix(".moonpub/wechat-image/")),
    // ── 证据文件：台账 / 反馈 / 锚点是不可重建的本地事实 ──
    rule(
        "evidence.runtime-record",
        PathPattern::Exact(".moonpub/publish-ledger.json"),
        RetentionKind::Derived,
        RetentionTier::Obsidian,
        Some(RetentionReason::Evidence),
        RetentionPeriod::Permanent,
    ),
    rule(
        "evidence.runtime-record",
        PathPattern::Exact(".moonpub/publish-ledger.anchor.json"),
        RetentionKind::Derived,
        RetentionTier::Obsidian,
        Some(RetentionReason::Evidence),
        RetentionPeriod::Permanent,
    ),
    rule(
        "evidence.runtime-record",
        PathPattern::Exact(".moonpub/feedback.jsonl"),
        RetentionKind::Derived,
        RetentionTier::Obsidian,
        Some(RetentionReason::Evidence),
        RetentionPeriod::Permanent,
    ),
    // ── .moonpub 其它计划/报告/状态：派生，留 30 天作证据 ──
    rule(
        "derived.moonpub-state",
        PathPattern::Prefix(".moonpub/"),
        RetentionKind::Derived,
        RetentionTier::Obsidian,
        Some(RetentionReason::Evidence),
        RetentionPeriod::Days(30),
    ),
    // ── 可重建派生：构建输出与依赖 ──
    rule(
        "derived.output",
        PathPattern::Prefix("output/"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Immediate,
    ),
    rule(
        "derived.output",
        PathPattern::Prefix("target/"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Immediate,
    ),
    rule(
        "derived.dependencies",
        PathPattern::SegmentGlob("node_modules"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Immediate,
    ),
    // ── 溯源记录佐证的 html：派生产物，留 7 天 ──
    rule(
        "provenance.render-record",
        PathPattern::ProvenanceHtml,
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Days(7),
    ),
    // ── 构建/打包残留：派生产物，留 7 天 ──
    rule(
        "derived.build-artifact",
        PathPattern::SegmentGlob("*-pkg*"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Days(7),
    ),
    rule(
        "derived.build-artifact",
        PathPattern::SegmentGlob(".cards-*"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Days(7),
    ),
    rule(
        "derived.build-artifact",
        PathPattern::NameGlob("*.bak"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Days(7),
    ),
    rule(
        "derived.build-artifact",
        PathPattern::NameGlob("*.pre-*"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Days(7),
    ),
    rule(
        "derived.build-artifact",
        PathPattern::Name("lcov.info"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Days(7),
    ),
    rule(
        "derived.build-artifact",
        PathPattern::NameGlob("mutants.out*"),
        RetentionKind::Derived,
        RetentionTier::Discard,
        None,
        RetentionPeriod::Days(7),
    ),
    // ── 项目代码与可维护文档：源资产，进 git，永久 ──
    rule(
        "source.project",
        PathPattern::Prefix("src/"),
        RetentionKind::Source,
        RetentionTier::Git,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.project",
        PathPattern::Prefix("tests/"),
        RetentionKind::Source,
        RetentionTier::Git,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.project",
        PathPattern::Prefix("docs/"),
        RetentionKind::Source,
        RetentionTier::Git,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.project",
        PathPattern::Exact("clean.toml"),
        RetentionKind::Source,
        RetentionTier::Git,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.project",
        PathPattern::NameGlob("README*"),
        RetentionKind::Source,
        RetentionTier::Git,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.project",
        PathPattern::Name("PROGRESS.md"),
        RetentionKind::Source,
        RetentionTier::Git,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    // ── 创作源资产：进 Obsidian，永久（唯一副本） ──
    rule(
        "source.authored",
        PathPattern::Prefix("Inbox/"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.authored",
        PathPattern::Prefix("writing/"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.authored",
        PathPattern::Prefix("Articles/"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    // ── 原始照片 / 视频：删掉不可再生，按源资产永久保留 ──
    rule(
        "source.media",
        PathPattern::Suffix(".jpg"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.media",
        PathPattern::Suffix(".jpeg"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.media",
        PathPattern::Suffix(".png"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.media",
        PathPattern::Suffix(".heic"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.media",
        PathPattern::Suffix(".mov"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
    rule(
        "source.media",
        PathPattern::Suffix(".mp4"),
        RetentionKind::Source,
        RetentionTier::Obsidian,
        Some(RetentionReason::OnlyCopy),
        RetentionPeriod::Permanent,
    ),
];

/// 按规则标识反查规则：`apply` 复核保留期限与凭据时用同一张表。
pub(crate) fn rule_by_basis(basis: &str) -> Option<&'static RetentionRule> {
    RULES.iter().find(|rule| rule.basis == basis)
}

/// 某条 `basis` 是否指向密钥/凭据规则（只提示不删）。
pub(crate) fn is_credential_basis(basis: &str) -> bool {
    basis == CREDENTIAL_BASIS || rule_by_basis(basis).is_some_and(|rule| rule.credential)
}

/// 档位是否属于「保留」（必须挂闭集理由）；测试用它钉住规则表不变量。
#[cfg(test)]
pub(crate) fn is_keep_tier(tier: RetentionTier) -> bool {
    matches!(tier, RetentionTier::Git | RetentionTier::Obsidian)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_keep_rule_carries_a_closed_set_reason() {
        for rule in RULES {
            if is_keep_tier(rule.tier) {
                let reason = rule
                    .reason
                    .unwrap_or_else(|| panic!("保留规则 {} 必须挂理由", rule.basis));
                assert!(
                    RetentionReason::ALL.contains(&reason),
                    "{} 的理由 {reason:?} 不在闭集内",
                    rule.basis
                );
            }
            if rule.credential {
                assert_eq!(rule.tier, RetentionTier::Manual, "凭据只提示不删");
                assert!(rule.reason.is_none());
            }
            if rule.tier == RetentionTier::Discard {
                assert!(
                    rule.reason.is_none(),
                    "丢弃档不该挂保留理由：{}",
                    rule.basis
                );
                assert!(
                    rule.period != RetentionPeriod::Permanent,
                    "永久保留不可能进丢弃档：{}",
                    rule.basis
                );
            }
        }
    }

    #[test]
    fn rule_basis_values_are_unique_for_lookup_by_basis() {
        let mut seen: std::collections::BTreeMap<&str, &RetentionRule> =
            std::collections::BTreeMap::new();
        for rule in RULES {
            if rule.credential {
                assert_eq!(rule.basis, CREDENTIAL_BASIS, "凭据类共享同一 basis");
                continue;
            }
            assert_ne!(
                rule.basis, CREDENTIAL_BASIS,
                "非凭据规则不得复用凭据 basis：{}",
                rule.basis
            );
            match seen.get(rule.basis) {
                Some(first) => assert!(
                    first.kind == rule.kind
                        && first.tier == rule.tier
                        && first.reason == rule.reason
                        && first.period == rule.period,
                    "同一 basis `{}` 的多条规则必须同档同期限，否则 rule_by_basis 反查会歧义",
                    rule.basis
                ),
                None => {
                    seen.insert(rule.basis, rule);
                }
            }
        }
        let credential_rule = rule_by_basis(CREDENTIAL_BASIS).expect("凭据规则必须在表内");
        assert!(
            credential_rule.credential,
            "凭据 basis 反查必须命中凭据标记"
        );
        assert!(is_credential_basis(CREDENTIAL_BASIS));
        assert!(!is_credential_basis("derived.output"));
        assert!(rule_by_basis("manual.fallback").is_none());
    }

    #[test]
    fn retention_periods_follow_the_zero_seven_thirty_day_table() {
        assert!(RetentionPeriod::Immediate.is_due(0));
        assert!(!RetentionPeriod::Days(7).is_due(7 * 86_400 - 1));
        assert!(RetentionPeriod::Days(7).is_due(7 * 86_400));
        assert!(!RetentionPeriod::Days(30).is_due(29 * 86_400));
        assert!(RetentionPeriod::Days(30).is_due(30 * 86_400));
        assert!(!RetentionPeriod::Permanent.is_due(u64::MAX));

        assert_eq!(
            rule_by_basis("derived.output").map(|rule| rule.period),
            Some(RetentionPeriod::Immediate)
        );
        assert_eq!(
            rule_by_basis("provenance.render-record").map(|rule| rule.period),
            Some(RetentionPeriod::Days(7))
        );
        assert_eq!(
            rule_by_basis("derived.moonpub-state").map(|rule| rule.period),
            Some(RetentionPeriod::Days(30))
        );
        assert_eq!(
            rule_by_basis("source.authored").map(|rule| rule.period),
            Some(RetentionPeriod::Permanent)
        );
    }

    #[test]
    fn max_entries_is_a_finite_cap_not_an_unbounded_list() {
        assert_eq!(MAX_ENTRIES, 500);
        assert!(FALLBACK_BASIS != PROTECTED_BASIS);
        assert!(rule_by_basis(FALLBACK_BASIS).is_none());
        assert!(rule_by_basis(PROTECTED_BASIS).is_none());
        assert!(rule_by_basis(LEDGER_UNTRUSTED_BASIS).is_none());
        assert_ne!(LEDGER_UNTRUSTED_BASIS, FALLBACK_BASIS);
        assert_ne!(LEDGER_UNTRUSTED_BASIS, PROTECTED_BASIS);
    }
}
