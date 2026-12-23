//! Knowledge loop 的领域模型：枚举与结构体的单一真源。
//!
//! frontmatter 存中文值（贴合 Obsidian 阅读），JSON 机器字段用稳定英文 id；
//! 两边的映射写在各枚举的 `as_str` / `parse` / serde rename 上，不在调用处
//! 散落字符串字面量。所有枚举都带 `ALL`，测试遍历它证明映射是全覆盖的。

use serde::{Deserialize, Serialize};

/// 声明一个「中文显示值 + 稳定英文 id」双映射枚举。
///
/// 手抄八份 `parse`/`as_str`/serde rename 迟早有一份漏一个变体；这里让
/// 变体、中文值、英文 id 只在同一行声明一次，三处映射都由它派生。
macro_rules! bilingual_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => ($id:literal, $label:literal)),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $id)] $variant,)+
        }

        impl $name {
            /// 全部变体，供测试与规则表遍历。
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// 稳定英文 id：JSON 机器字段与命令行取值用它。
            pub fn id(self) -> &'static str {
                match self {
                    $(Self::$variant => $id,)+
                }
            }

            /// 中文值：frontmatter 与文本输出用它。
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $label,)+
                }
            }

            /// 只接受中文值；英文 id 不是用户面输入，边界处显式写 `id()`。
            pub fn parse(raw: &str) -> Option<Self> {
                match raw {
                    $($label => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

bilingual_enum!(
    /// 归档条目类别，对应 `directory_map` 的目标目录。
    ArchiveCategory {
        Draft => ("draft", "成稿"),
        Operation => ("operation", "操作记录"),
        Review => ("review", "复盘"),
        MaterialIndex => ("material-index", "素材索引"),
        Chronicle => ("chronicle", "编年史"),
        Lesson => ("lesson", "工程教训"),
    }
);

bilingual_enum!(
    /// 条目生命周期；`Archived` 是归档即冻结后的终态。
    Lifecycle {
        Temp => ("temp", "临时"),
        Working => ("working", "工作"),
        Archived => ("archived", "存档"),
        Reclaimable => ("reclaimable", "可回收"),
        Discarded => ("discarded", "已丢弃"),
    }
);

bilingual_enum!(
    /// 证据等级。
    EvidenceLevel {
        A => ("a", "A"),
        B => ("b", "B"),
        C => ("c", "C"),
    }
);

bilingual_enum!(
    /// 源/派生二分：能否由命令重建是总判据。
    RetentionKind {
        Source => ("source", "源资产"),
        Derived => ("derived", "派生产物"),
    }
);

bilingual_enum!(
    /// 存档四档归属。
    RetentionTier {
        Git => ("git", "进git"),
        Obsidian => ("obsidian", "进Obsidian"),
        Discard => ("discard", "丢弃"),
        Manual => ("manual", "待人工判定"),
    }
);

bilingual_enum!(
    /// 保留理由闭集：任何「保留」都必须挂一个理由。
    RetentionReason {
        Referenced => ("referenced", "被引用"),
        Evidence => ("evidence", "作为证据"),
        Published => ("published", "已发布"),
        OnlyCopy => ("only-copy", "唯一副本"),
    }
);

bilingual_enum!(
    /// 全生命周期六环节。
    LoopStage {
        Input => ("input", "输入"),
        Output => ("output", "输出"),
        Archive => ("archive", "存档"),
        Review => ("review", "总结经验"),
        Optimize => ("optimize", "优化完善"),
        Refactor => ("refactor", "重构"),
    }
);

bilingual_enum!(
    /// 产物去向。
    Destination {
        Git => ("git", "git"),
        Vault => ("vault", "vault"),
        Discard => ("discard", "discard"),
    }
);

bilingual_enum!(
    /// `loop advice` 候选的分级：只给建议，不宣称已执行。
    AdviceStatus {
        Suggested => ("suggested", "建议"),
        Watch => ("watch", "待观察"),
    }
);

/// 条目之间的链接（归档契约 `links`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRef {
    pub to_id: String,
    pub relation: String,
}

/// 一条待归档条目的来源追溯与字段契约。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveEntry {
    pub category: ArchiveCategory,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    pub source_ref: String,
    pub created: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_at: Option<String>,
    pub lifecycle: Lifecycle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_level: Option<EvidenceLevel>,
    #[serde(default)]
    pub links: Vec<LinkRef>,
}

/// 一条存档分级条目：`basis` 指向命中的规则，`referenced_by` 列出引用者。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetentionItem {
    pub path: String,
    pub kind: RetentionKind,
    pub tier: RetentionTier,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<RetentionReason>,
    pub basis: String,
    pub size: u64,
    #[serde(default)]
    pub referenced_by: Vec<String>,
}

/// 四档计数汇总。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetentionTotals {
    pub git: usize,
    pub obsidian: usize,
    pub discard: usize,
    pub manual: usize,
}

/// 闭环某个环节的记录：产物、去向、是否断链与证据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopStageRecord {
    pub stage: LoopStage,
    pub artifact: String,
    pub destination: Destination,
    pub broken: bool,
    #[serde(default)]
    pub refs: Vec<Vec<String>>,
    pub evidence: String,
}

/// 闭环断点，例如「已发布但没有反馈」。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Break {
    pub kind: String,
    pub slug: String,
    pub platform: String,
    pub observed_at: u64,
}

/// 复盘的一条记录：每个数据都带观测时间，缺失字段显式列在 `missing`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopReviewRecord {
    pub slug: String,
    pub platform: String,
    pub observed_at: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

/// 优化/重构候选：无独立证据的只降为 `Watch`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdviceCandidate {
    pub id: String,
    pub summary: String,
    #[serde(default)]
    pub evidence: Vec<String>,
    pub missing_evidence: bool,
    pub status: AdviceStatus,
}

/// 三方契约键：所有 `--json` 输出的公共外信封（见 design §2.2.2 D）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractKey {
    pub command: String,
    pub exit_code: u8,
    pub action: String,
    pub next_command: String,
    pub requires_confirmation: bool,
    pub redacted: bool,
    pub version: String,
}

/// 归档计划文件的内容（`seal` 覆盖除自身外的 canonical bytes）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivePlan {
    pub seal: String,
    #[serde(default)]
    pub entries: Vec<ArchiveEntry>,
}

/// 存档分级报告文件的内容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetentionReport {
    pub seal: String,
    pub totals: RetentionTotals,
    pub reclaimable_bytes: u64,
    pub skipped_dataless: usize,
    #[serde(default)]
    pub items: Vec<RetentionItem>,
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! assert_roundtrip {
        ($($enum:ty),+ $(,)?) => {$({
            for value in <$enum>::ALL {
                let label = value.as_str();
                assert_eq!(
                    <$enum>::parse(label),
                    Some(*value),
                    "{} 的中文值 `{label}` 应该能解析回 {value:?}",
                    stringify!($enum)
                );
                let json = serde_json::to_string(value).expect("枚举应可序列化");
                assert_eq!(
                    json,
                    format!("\"{}\"", value.id()),
                    "{} 的 JSON 必须用稳定英文 id",
                    stringify!($enum)
                );
                let back: $enum = serde_json::from_str(&json).expect("枚举应可反序列化");
                assert_eq!(back, *value);
            }
        })+};
    }

    #[test]
    fn every_enum_roundtrips_through_its_chinese_label_and_english_id() {
        assert_roundtrip!(
            ArchiveCategory,
            Lifecycle,
            EvidenceLevel,
            RetentionKind,
            RetentionTier,
            RetentionReason,
            LoopStage,
            Destination,
            AdviceStatus,
        );
    }

    #[test]
    fn unknown_labels_are_rejected_instead_of_guessed() {
        assert_eq!(ArchiveCategory::parse("draft"), None);
        assert_eq!(RetentionTier::parse("进 Git"), None);
        assert_eq!(Lifecycle::parse(""), None);
    }

    #[test]
    fn retention_item_json_uses_stable_english_ids() {
        let item = RetentionItem {
            path: "output/x.html".to_owned(),
            kind: RetentionKind::Derived,
            tier: RetentionTier::Discard,
            reason: Some(RetentionReason::Referenced),
            basis: "provenance.render-record".to_owned(),
            size: 2048,
            referenced_by: vec!["Articles/ready/x.md".to_owned()],
        };
        let value = serde_json::to_value(&item).expect("item 应可序列化");
        assert_eq!(value["kind"], "derived");
        assert_eq!(value["tier"], "discard");
        assert_eq!(value["reason"], "referenced");
        let back: RetentionItem = serde_json::from_value(value).expect("item 应可反序列化");
        assert_eq!(back, item);
    }

    #[test]
    fn optional_fields_are_omitted_when_absent() {
        let entry = ArchiveEntry {
            category: ArchiveCategory::Operation,
            source: "writing".to_owned(),
            external_id: None,
            source_ref: "writing/operations/2026-12-22.md".to_owned(),
            created: "2026-12-22".to_owned(),
            captured_at: None,
            lifecycle: Lifecycle::Working,
            evidence_level: Some(EvidenceLevel::A),
            links: vec![],
        };
        let value = serde_json::to_value(&entry).expect("entry 应可序列化");
        assert!(value.get("external_id").is_none());
        assert!(value.get("captured_at").is_none());
        assert_eq!(value["category"], "operation");
        assert_eq!(value["lifecycle"], "working");
        assert_eq!(value["evidence_level"], "a");
    }
}
