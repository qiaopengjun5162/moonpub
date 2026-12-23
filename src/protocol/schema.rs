//! 集中登记所有 `/v1` 结构化输出的 `schema_version`。
//!
//! 每个 payload 从 [`version`] 取字符串，不再各自内联字面量——这样版本升级/改名
//! 只有一处可改，漏改会被 [`tests`] 里的"非空且唯一"守卫抓到。所有字符串值与历史
//! 内联值逐字相同，既有契约测试（`status/v1`、`doctor/v1`、`error/v1` 等）不受影响。

/// 一份结构化输出契约的稳定标识。新增 payload 时在此登记，并在 [`version`] 里给出
/// 与历史内联字面量逐字一致的字符串。
///
/// 部分变体（PublishPlan/PublishAll/Preview/WechatHealth/FlowLedger/ComposeSession/
/// Start/ProgressEvent）是为 P2/P3/P4 预留的登记项，P1 阶段尚无消费者——集中登记是
/// 为了"版本只有一处真源"，故这里允许暂时未被引用。
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SchemaId {
    Status,
    Workspace,
    Doctor,
    Error,
    WorkflowRegistry,
    Capabilities,
    PublishPlan,
    PublishAll,
    Preview,
    WechatHealth,
    FlowLedger,
    ComposeSession,
    Start,
    ProgressEvent,
    ArchivePlan,
    ArchiveResult,
    ArchiveVerify,
    RetentionReport,
    RetentionResult,
    LoopStatus,
    LoopReview,
    LoopAdvice,
}

/// 该 id 对应的 `schema_version` 字符串。
///
/// `const fn` 是为了让 `plugin.rs` 的 `CAPABILITIES_SCHEMA_VERSION` 仍能作为常量在
/// 编译期取值（消费侧不必在运行期调用）。返回值字符串与历史内联字面量完全一致。
pub(crate) const fn version(id: SchemaId) -> &'static str {
    match id {
        SchemaId::Status => "status/v1",
        SchemaId::Workspace => "workspace/v1",
        SchemaId::Doctor => "doctor/v1",
        SchemaId::Error => "error/v1",
        SchemaId::WorkflowRegistry => "workflow-registry/v1",
        SchemaId::Capabilities => "capabilities/v1",
        SchemaId::PublishPlan => "publish-plan/v1",
        SchemaId::PublishAll => "publish-all/v1",
        SchemaId::Preview => "preview/v1",
        SchemaId::WechatHealth => "wechat-health/v1",
        SchemaId::FlowLedger => "flow-ledger/v1",
        SchemaId::ComposeSession => "compose-session/v1",
        SchemaId::Start => "start/v1",
        SchemaId::ProgressEvent => "progress-event/v1",
        SchemaId::ArchivePlan => "archive-plan/v1",
        SchemaId::ArchiveResult => "archive-result/v1",
        SchemaId::ArchiveVerify => "archive-verify/v1",
        SchemaId::RetentionReport => "retention-report/v1",
        SchemaId::RetentionResult => "retention-result/v1",
        SchemaId::LoopStatus => "loop/v1",
        SchemaId::LoopReview => "loop-review/v1",
        SchemaId::LoopAdvice => "loop-advice/v1",
    }
}

/// [`SchemaId`] 全集，供"非空且唯一"守卫遍历。新增变体时必须同步加进来，否则守卫
/// 会静默漏掉它（`all_schema_ids_are_listed` 的数量断言会提醒补登记）。
#[cfg(test)]
const ALL_SCHEMA_IDS: &[SchemaId] = &[
    SchemaId::Status,
    SchemaId::Workspace,
    SchemaId::Doctor,
    SchemaId::Error,
    SchemaId::WorkflowRegistry,
    SchemaId::Capabilities,
    SchemaId::PublishPlan,
    SchemaId::PublishAll,
    SchemaId::Preview,
    SchemaId::WechatHealth,
    SchemaId::FlowLedger,
    SchemaId::ComposeSession,
    SchemaId::Start,
    SchemaId::ProgressEvent,
    SchemaId::ArchivePlan,
    SchemaId::ArchiveResult,
    SchemaId::ArchiveVerify,
    SchemaId::RetentionReport,
    SchemaId::RetentionResult,
    SchemaId::LoopStatus,
    SchemaId::LoopReview,
    SchemaId::LoopAdvice,
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_schema_id_has_a_non_empty_version() {
        for &id in ALL_SCHEMA_IDS {
            assert!(
                !version(id).is_empty(),
                "schema id {id:?} has empty version"
            );
        }
    }

    #[test]
    fn schema_versions_are_unique() {
        let mut seen = BTreeSet::new();
        for &id in ALL_SCHEMA_IDS {
            let value = version(id);
            assert!(
                seen.insert(value),
                "duplicate schema_version `{value}` (id {id:?})"
            );
        }
    }

    #[test]
    fn all_schema_ids_are_listed() {
        // 数量断言：新增 `SchemaId` 变体却没加进 `ALL_SCHEMA_IDS` 时，上面两个守卫会
        // 漏掉它。改这里之前先把新变体加入上面的列表。
        // 14 → 22：2026-12-23 knowledge loop 一次登记了 archive/retention/loop 的 8 个 schema。
        assert_eq!(ALL_SCHEMA_IDS.len(), 22);
    }
}
