//! 服务下线导出闸门校验（纯校验，不导出、不联网）。
//!
//! 第三方平台/信源宣布下线时，浏览器与 API 截止分开记，截止前
//! 必须导出私有标注、验证材料与回执并留回执清单；未导齐不得
//! 宣称已迁移。规格见 `docs/sdd/service-sunset-export/spec.md`。

use std::collections::BTreeSet;

/// 导出面：浏览器与 API 截止分别记、分别判逾期。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SunsetSurface {
    Browser,
    Api,
}

/// 必导出材料类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExportKind {
    /// 私有标注（如私有 name tags）。
    PrivateAnnotations,
    /// 验证材料（如合约/内容验证详情）。
    VerificationMaterials,
    /// 历史回执。
    Receipts,
}

impl ExportKind {
    fn label(self) -> &'static str {
        match self {
            ExportKind::PrivateAnnotations => "私有标注",
            ExportKind::VerificationMaterials => "验证材料",
            ExportKind::Receipts => "回执",
        }
    }
}

/// 一类材料的导出回执（清单条目）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportReceipt {
    pub kind: ExportKind,
    pub surface: SunsetSurface,
    /// 导出日（epoch 天数，与公告/截止同口径）。
    pub exported_day: i64,
    pub item_count: u64,
    /// 条目数为 0 时必须显式确认确为空。
    pub empty_confirmed: bool,
    /// 清单引用（文件/台账定位，不写内容本身）。
    pub manifest_ref: String,
    /// 校验引用（哈希/校验记录定位）。
    pub checksum_ref: String,
}

/// 一次服务下线登记与迁移宣称。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SunsetPlan {
    pub service: String,
    pub announced_day: i64,
    pub browser_deadline_day: i64,
    pub api_deadline_day: i64,
    /// 是否把两个截止合并成一个记（恒拒绝）。
    pub merged_deadline: bool,
    pub required_kinds: Vec<ExportKind>,
    pub receipts: Vec<ExportReceipt>,
    pub claims_migrated: bool,
    pub bypass_gate: bool,
}

/// 校验结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SunsetVerdict {
    /// 三类导齐且回执齐全，可宣称已迁移。
    Allow,
    /// 未导齐：待导出或已逾期，逐条点名。
    Blocked(Vec<String>),
    /// 声明违规，拒绝，逐条点名。
    Reject(Vec<String>),
}

const ALL_KINDS: [ExportKind; 3] = [
    ExportKind::PrivateAnnotations,
    ExportKind::VerificationMaterials,
    ExportKind::Receipts,
];

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn deadline_of(plan: &SunsetPlan, surface: SunsetSurface) -> i64 {
    match surface {
        SunsetSurface::Browser => plan.browser_deadline_day,
        SunsetSurface::Api => plan.api_deadline_day,
    }
}

fn surface_label(surface: SunsetSurface) -> &'static str {
    match surface {
        SunsetSurface::Browser => "浏览器",
        SunsetSurface::Api => "API",
    }
}

fn check_receipts(
    plan: &SunsetPlan,
    today_day: i64,
    reject: &mut Vec<String>,
) -> BTreeSet<ExportKind> {
    let mut receipt_kinds = BTreeSet::new();
    let mut manifests = BTreeSet::new();
    for receipt in &plan.receipts {
        if !receipt_kinds.insert(receipt.kind) {
            reject.push(format!(
                "{}有多份导出回执，口径只能一份",
                receipt.kind.label()
            ));
        }
        if blank(&receipt.manifest_ref) {
            reject.push(format!("{}回执缺清单引用", receipt.kind.label()));
        } else if !manifests.insert(receipt.manifest_ref.trim().to_string()) {
            reject.push(format!("清单引用跨类重复: {}", receipt.manifest_ref.trim()));
        }
        if blank(&receipt.checksum_ref) {
            reject.push(format!("{}回执缺校验引用", receipt.kind.label()));
        }
        if receipt.item_count == 0 && !receipt.empty_confirmed {
            reject.push(format!(
                "{}条目数为 0 但未显式确认确为空",
                receipt.kind.label()
            ));
        }
        if receipt.exported_day < plan.announced_day {
            reject.push(format!("{}导出日早于公告日", receipt.kind.label()));
        }
        if receipt.exported_day > today_day {
            reject.push(format!("{}导出日在未来，回执不成立", receipt.kind.label()));
        }
        if receipt.exported_day > deadline_of(plan, receipt.surface) {
            reject.push(format!(
                "{}导出日晚于{}截止",
                receipt.kind.label(),
                surface_label(receipt.surface)
            ));
        }
    }
    receipt_kinds
}

/// 校验下线导出是否齐全、是否赶在各面截止前。
pub fn validate_sunset_export(plan: &SunsetPlan, today_day: i64) -> SunsetVerdict {
    let mut reject = Vec::new();
    if plan.bypass_gate {
        reject.push("绕过服务下线导出闸门恒拒绝".into());
    }
    if plan.merged_deadline {
        reject.push("浏览器与 API 截止必须分开记，不得合并".into());
    }
    if blank(&plan.service) {
        reject.push("下线登记未声明服务名".into());
    }
    for surface in [SunsetSurface::Browser, SunsetSurface::Api] {
        if deadline_of(plan, surface) < plan.announced_day {
            reject.push(format!(
                "{}截止早于公告日，登记口径错误",
                surface_label(surface)
            ));
        }
    }
    let mut required_seen = BTreeSet::new();
    for kind in &plan.required_kinds {
        if !required_seen.insert(*kind) {
            reject.push(format!("必导出清单重复类别: {}", kind.label()));
        }
    }
    for kind in ALL_KINDS {
        if !required_seen.contains(&kind) {
            reject.push(format!("必导出清单缺类别: {}", kind.label()));
        }
    }
    if !reject.is_empty() {
        return SunsetVerdict::Reject(reject);
    }

    let receipt_kinds = check_receipts(plan, today_day, &mut reject);
    if !reject.is_empty() {
        return SunsetVerdict::Reject(reject);
    }

    let missing: Vec<ExportKind> = ALL_KINDS
        .into_iter()
        .filter(|kind| !receipt_kinds.contains(kind))
        .collect();
    if missing.is_empty() {
        return SunsetVerdict::Allow;
    }
    let missing_labels: Vec<&str> = missing.iter().map(|kind| kind.label()).collect();
    if plan.claims_migrated {
        return SunsetVerdict::Reject(vec![format!(
            "未导齐不得宣称已迁移，缺: {}",
            missing_labels.join("、")
        )]);
    }
    let mut blocked = Vec::new();
    for surface in [SunsetSurface::Browser, SunsetSurface::Api] {
        if today_day > deadline_of(plan, surface) {
            blocked.push(format!(
                "{}截止已过仍未导齐，缺: {}",
                surface_label(surface),
                missing_labels.join("、")
            ));
        }
    }
    if blocked.is_empty() {
        blocked.push(format!("下线导出未齐，缺: {}", missing_labels.join("、")));
    }
    SunsetVerdict::Blocked(blocked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(kind: ExportKind, surface: SunsetSurface) -> ExportReceipt {
        ExportReceipt {
            kind,
            surface,
            exported_day: 10,
            item_count: 3,
            empty_confirmed: false,
            manifest_ref: format!("manifest-{}", kind.label()),
            checksum_ref: format!("checksum-{}", kind.label()),
        }
    }

    fn plan() -> SunsetPlan {
        SunsetPlan {
            service: "example-explorer".into(),
            announced_day: 0,
            browser_deadline_day: 20,
            api_deadline_day: 30,
            merged_deadline: false,
            required_kinds: ALL_KINDS.to_vec(),
            receipts: vec![
                receipt(ExportKind::PrivateAnnotations, SunsetSurface::Browser),
                receipt(ExportKind::VerificationMaterials, SunsetSurface::Browser),
                receipt(ExportKind::Receipts, SunsetSurface::Api),
            ],
            claims_migrated: true,
            bypass_gate: false,
        }
    }

    #[test]
    fn complete_export_allows_migration_claim() {
        assert_eq!(validate_sunset_export(&plan(), 15), SunsetVerdict::Allow);
    }

    #[test]
    fn bypass_and_merged_deadline_rejected() {
        let mut p = plan();
        p.bypass_gate = true;
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
        let mut p = plan();
        p.merged_deadline = true;
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
    }

    #[test]
    fn missing_required_kind_named() {
        let mut p = plan();
        p.required_kinds.retain(|k| *k != ExportKind::Receipts);
        match validate_sunset_export(&p, 15) {
            SunsetVerdict::Reject(v) => assert!(v.iter().any(|s| s.contains("回执"))),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unexported_migration_claim_rejected_named() {
        let mut p = plan();
        p.receipts
            .retain(|r| r.kind != ExportKind::PrivateAnnotations);
        match validate_sunset_export(&p, 15) {
            SunsetVerdict::Reject(v) => assert!(v.iter().any(|s| s.contains("私有标注"))),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn incomplete_before_deadline_blocked_not_allowed() {
        let mut p = plan();
        p.claims_migrated = false;
        p.receipts
            .retain(|r| r.kind != ExportKind::VerificationMaterials);
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Blocked(_)
        ));
    }

    #[test]
    fn overdue_surface_named_separately() {
        let mut p = plan();
        p.claims_migrated = false;
        p.receipts.retain(|r| r.kind != ExportKind::Receipts);
        match validate_sunset_export(&p, 25) {
            SunsetVerdict::Blocked(v) => {
                assert!(v.iter().any(|s| s.contains("浏览器截止已过")));
                assert!(!v.iter().any(|s| s.contains("API截止已过")));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn export_after_own_surface_deadline_rejected() {
        let mut p = plan();
        p.receipts[0].exported_day = 21;
        assert!(matches!(
            validate_sunset_export(&p, 21),
            SunsetVerdict::Reject(_)
        ));
        let mut p = plan();
        p.receipts[2].exported_day = 25;
        assert_eq!(validate_sunset_export(&p, 25), SunsetVerdict::Allow);
    }

    #[test]
    fn receipt_without_manifest_or_checksum_rejected() {
        let mut p = plan();
        p.receipts[0].manifest_ref = " ".into();
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
        let mut p = plan();
        p.receipts[1].checksum_ref = String::new();
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
    }

    #[test]
    fn zero_items_need_explicit_empty_confirmation() {
        let mut p = plan();
        p.receipts[0].item_count = 0;
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
        p.receipts[0].empty_confirmed = true;
        assert_eq!(validate_sunset_export(&p, 15), SunsetVerdict::Allow);
    }

    #[test]
    fn duplicate_receipt_or_manifest_rejected() {
        let mut p = plan();
        let dup = p.receipts[0].clone();
        p.receipts.push(dup);
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
        let mut p = plan();
        p.receipts[1].manifest_ref = p.receipts[0].manifest_ref.clone();
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
    }

    #[test]
    fn future_receipt_and_early_deadline_rejected() {
        let mut p = plan();
        p.receipts[0].exported_day = 16;
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
        let mut p = plan();
        p.api_deadline_day = -1;
        assert!(matches!(
            validate_sunset_export(&p, 15),
            SunsetVerdict::Reject(_)
        ));
    }
}
