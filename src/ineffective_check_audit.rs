//! 无效检查审计校验（纯校验，不跑检查、不读文件）。
//!
//! 每道检查须登记它防什么，并有「能失败」的证据：最近一次真拦下，
//! 或植入失败样本验证。无证据或证据过期的标待审计，不得宣称全
//! 覆盖；删除检查须具名理由加替代覆盖说明，静默删除拒绝。
//! 与规则消融复测（#716）区分：本模块管检查本身有效性。
//! 规格见 `docs/sdd/ineffective-check-audit/spec.md`。

use std::collections::BTreeSet;

/// 证据有效期（天）：超过则标待审计重新验证。
pub const EVIDENCE_MAX_AGE_DAYS: i64 = 365;

/// 「能失败」的证据种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceKind {
    /// 最近一次真拦下了真实问题。
    RealBlock,
    /// 植入失败样本，证明检查能失败。
    PlantedFailure,
}

/// 一条能失败的证据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureEvidence {
    pub kind: EvidenceKind,
    /// 证据日期，`YYYY-MM-DD`。
    pub date: String,
    /// 拦下了什么 / 植入了什么样本。
    pub detail: String,
}

/// 一道登记在册的检查/闸门。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckEntry {
    pub id: String,
    /// 它防什么。
    pub prevents: String,
    /// 登记日期，`YYYY-MM-DD`。
    pub registered_on: String,
    pub evidence: Option<FailureEvidence>,
}

/// 删除一道检查的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalRequest {
    pub check_id: String,
    /// 具名删除理由。
    pub reason: String,
    /// 替代覆盖说明：谁接手，或风险为何已不存在。
    pub replacement_coverage: String,
    /// 静默删除（不留记录）恒拒绝。
    pub silent: bool,
}

/// 审计结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditVerdict {
    /// 全部检查有现行有效证据。
    Effective,
    /// 有检查待审计，逐个点名（不得宣称全覆盖）。
    PendingAudit(Vec<String>),
    /// 声明违规，拒绝，逐条点名原因。
    Reject(Vec<String>),
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

/// `YYYY-MM-DD` 转天数（Howard Hinnant civil 算法），不合法返回 None。
fn parse_day(s: &str) -> Option<i64> {
    let mut parts = s.trim().split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// 审计登记表：`today` 为 `YYYY-MM-DD`。
pub fn audit_checks(
    checks: &[CheckEntry],
    today: &str,
    claim_full_coverage: bool,
    bypass_audit: bool,
) -> AuditVerdict {
    let mut reject = Vec::new();
    if bypass_audit {
        reject.push("绕过无效检查审计恒拒绝".into());
    }
    let Some(today_day) = parse_day(today) else {
        return AuditVerdict::Reject(vec![format!("审计日期不合法: {today}")]);
    };
    if checks.is_empty() {
        reject.push("登记表为空，没有登记任何检查不算审计通过".into());
    }
    let mut seen = BTreeSet::new();
    let mut pending = Vec::new();
    for check in checks {
        let id = check.id.trim();
        if blank(id) {
            reject.push("检查缺具名 id".into());
            continue;
        }
        if !seen.insert(id.to_string()) {
            reject.push(format!("检查 {id} 重复登记"));
        }
        if blank(&check.prevents) {
            reject.push(format!("检查 {id} 未登记它防什么"));
        }
        match parse_day(&check.registered_on) {
            Some(day) if day <= today_day => {}
            Some(_) => reject.push(format!("检查 {id} 登记日期在未来")),
            None => reject.push(format!("检查 {id} 登记日期不合法")),
        }
        match &check.evidence {
            None => pending.push(format!(
                "检查 {id} 从未真拦下且无植入验证，待审计"
            )),
            Some(evidence) => {
                if blank(&evidence.detail) {
                    reject.push(format!("检查 {id} 证据说明为空"));
                }
                match parse_day(&evidence.date) {
                    Some(day) if day > today_day => {
                        reject.push(format!("检查 {id} 证据日期在未来"))
                    }
                    Some(day) if today_day - day > EVIDENCE_MAX_AGE_DAYS => {
                        pending.push(format!(
                            "检查 {id} 证据已过期（>{EVIDENCE_MAX_AGE_DAYS} 天），待审计"
                        ))
                    }
                    Some(_) => {}
                    None => reject.push(format!("检查 {id} 证据日期不合法")),
                }
            }
        }
    }
    if claim_full_coverage && !pending.is_empty() {
        reject.push(format!(
            "有待审计检查不得宣称全覆盖: {}",
            pending.join("；")
        ));
    }
    if !reject.is_empty() {
        AuditVerdict::Reject(reject)
    } else if pending.is_empty() {
        AuditVerdict::Effective
    } else {
        AuditVerdict::PendingAudit(pending)
    }
}

/// 校验删除请求：须具名理由加替代覆盖说明，静默删除拒绝。
pub fn validate_removal(checks: &[CheckEntry], req: &RemovalRequest) -> AuditVerdict {
    let mut reject = Vec::new();
    if req.silent {
        reject.push(format!("静默删除检查 {} 拒绝", req.check_id.trim()));
    }
    if blank(&req.reason) {
        reject.push(format!("删除检查 {} 缺具名理由", req.check_id.trim()));
    }
    if blank(&req.replacement_coverage) {
        reject.push(format!(
            "删除检查 {} 缺替代覆盖说明",
            req.check_id.trim()
        ));
    }
    if !checks.iter().any(|c| c.id.trim() == req.check_id.trim()) {
        reject.push(format!(
            "检查 {} 未登记，先登记再谈删除",
            req.check_id.trim()
        ));
    }
    if reject.is_empty() {
        AuditVerdict::Effective
    } else {
        AuditVerdict::Reject(reject)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(id: &str, evidence: Option<FailureEvidence>) -> CheckEntry {
        CheckEntry {
            id: id.into(),
            prevents: "未标 AI 的内容发出".into(),
            registered_on: "2026-12-01".into(),
            evidence,
        }
    }
    fn planted(date: &str) -> Option<FailureEvidence> {
        Some(FailureEvidence {
            kind: EvidenceKind::PlantedFailure,
            date: date.into(),
            detail: "植入未标 AI 样本被拦下".into(),
        })
    }
    fn real_block(date: &str) -> Option<FailureEvidence> {
        Some(FailureEvidence {
            kind: EvidenceKind::RealBlock,
            date: date.into(),
            detail: "真拦下一篇未标 AI 的草稿".into(),
        })
    }

    #[test]
    fn fresh_evidence_is_effective_and_full_coverage_ok() {
        let checks = vec![check("ai-label", planted("2026-12-20"))];
        assert_eq!(
            audit_checks(&checks, "2026-12-30", true, false),
            AuditVerdict::Effective
        );
        let checks = vec![check("ai-label", real_block("2026-12-29"))];
        assert_eq!(
            audit_checks(&checks, "2026-12-30", true, false),
            AuditVerdict::Effective
        );
    }
    #[test]
    fn no_evidence_pending_named() {
        let checks = vec![check("ai-label", None)];
        match audit_checks(&checks, "2026-12-30", false, false) {
            AuditVerdict::PendingAudit(v) => {
                assert!(v.iter().any(|s| s.contains("ai-label")))
            }
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn pending_blocks_full_coverage_claim() {
        let checks = vec![
            check("ai-label", planted("2026-12-20")),
            check("vkh-dedup", None),
        ];
        match audit_checks(&checks, "2026-12-30", true, false) {
            AuditVerdict::Reject(v) => {
                assert!(v.iter().any(|s| s.contains("vkh-dedup")))
            }
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn stale_evidence_pending() {
        let checks = vec![check("ai-label", planted("2025-01-01"))];
        assert!(matches!(
            audit_checks(&checks, "2026-12-30", false, false),
            AuditVerdict::PendingAudit(_)
        ));
    }
    #[test]
    fn missing_prevents_and_duplicate_id_rejected() {
        let mut c = check("ai-label", planted("2026-12-20"));
        c.prevents = " ".into();
        assert!(matches!(
            audit_checks(&[c], "2026-12-30", false, false),
            AuditVerdict::Reject(_)
        ));
        let dup = vec![
            check("ai-label", planted("2026-12-20")),
            check("ai-label", planted("2026-12-21")),
        ];
        assert!(matches!(
            audit_checks(&dup, "2026-12-30", false, false),
            AuditVerdict::Reject(_)
        ));
    }
    #[test]
    fn future_or_invalid_dates_rejected() {
        let checks = vec![check("ai-label", planted("2027-01-01"))];
        assert!(matches!(
            audit_checks(&checks, "2026-12-30", false, false),
            AuditVerdict::Reject(_)
        ));
        let checks = vec![check("ai-label", planted("2026/12/20"))];
        assert!(matches!(
            audit_checks(&checks, "2026-12-30", false, false),
            AuditVerdict::Reject(_)
        ));
        assert!(matches!(
            audit_checks(&checks, "not-a-date", false, false),
            AuditVerdict::Reject(_)
        ));
    }
    #[test]
    fn empty_registry_and_bypass_rejected() {
        assert!(matches!(
            audit_checks(&[], "2026-12-30", true, false),
            AuditVerdict::Reject(_)
        ));
        let checks = vec![check("ai-label", planted("2026-12-20"))];
        assert!(matches!(
            audit_checks(&checks, "2026-12-30", false, true),
            AuditVerdict::Reject(_)
        ));
    }
    #[test]
    fn blank_evidence_detail_rejected() {
        let mut evidence = planted("2026-12-20").unwrap();
        evidence.detail = String::new();
        let checks = vec![check("ai-label", Some(evidence))];
        assert!(matches!(
            audit_checks(&checks, "2026-12-30", false, false),
            AuditVerdict::Reject(_)
        ));
    }
    fn removal() -> RemovalRequest {
        RemovalRequest {
            check_id: "old-check".into(),
            reason: "防的问题已不存在".into(),
            replacement_coverage: "由 ai-label 检查接手".into(),
            silent: false,
        }
    }
    #[test]
    fn named_removal_with_replacement_ok() {
        let checks = vec![check("old-check", None)];
        assert_eq!(
            validate_removal(&checks, &removal()),
            AuditVerdict::Effective
        );
    }
    #[test]
    fn silent_or_unjustified_removal_rejected() {
        let checks = vec![check("old-check", None)];
        let mut req = removal();
        req.silent = true;
        assert!(matches!(
            validate_removal(&checks, &req),
            AuditVerdict::Reject(_)
        ));
        let mut req = removal();
        req.reason = String::new();
        assert!(matches!(
            validate_removal(&checks, &req),
            AuditVerdict::Reject(_)
        ));
        let mut req = removal();
        req.replacement_coverage = " ".into();
        assert!(matches!(
            validate_removal(&checks, &req),
            AuditVerdict::Reject(_)
        ));
        let mut req = removal();
        req.check_id = "never-registered".into();
        assert!(matches!(
            validate_removal(&checks, &req),
            AuditVerdict::Reject(_)
        ));
    }
}
