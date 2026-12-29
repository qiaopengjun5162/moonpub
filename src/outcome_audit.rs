//! 发布事后对账校验（docs/sdd/outcome-audit/spec.md）。
//!
//! 纯校验：每条「已发布」声称须回查平台现状，不信流水线成功日志；
//! 问题项排最前，查不到不得当通过。未接回执写入与平台回查执行。

/// 回查证据来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceKind {
    PlatformPage,
    PlatformApi,
    /// 流水线自己的成功日志，不能单独作对账证据。
    PipelineLog,
}

/// 平台现状四态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservedState {
    Live,
    Missing,
    Altered,
    Unreachable,
}

/// 一条「已发布」声称及其事后回查。
#[derive(Debug, Clone)]
pub struct PublishClaim {
    pub id: String,
    pub platform: String,
    /// 发布标识：链接或平台 id。
    pub publish_ref: String,
    /// 发布时间（Unix 秒，调用方传入）。
    pub published_at: i64,
    /// 发布时内容指纹。
    pub content_hash: String,
    /// 回查记录；None 表示未回查。
    pub audit: Option<AuditRecord>,
}

/// 一次事后回查记录。
#[derive(Debug, Clone)]
pub struct AuditRecord {
    pub checked_at: i64,
    pub evidence: EvidenceKind,
    pub state: ObservedState,
    /// 回查时观察到的内容指纹；live 时必须与发布时一致。
    pub observed_hash: Option<String>,
}

/// 对账结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditReport {
    /// 问题项 id（missing/altered），排最前。
    pub problems: Vec<String>,
    /// 待复查 id（unreachable）。
    pub pending_recheck: Vec<String>,
    /// 全部 live 才为 true。
    pub all_live: bool,
}

/// 校验一组发布声称的对账记录，返回报告或逐条问题。
pub fn audit_claims(
    claims: &[PublishClaim],
    bypass_hard_gates: bool,
) -> Result<AuditReport, Vec<String>> {
    let mut errors = Vec::new();
    if bypass_hard_gates {
        errors.push("声明绕过硬闸口".to_string());
    }
    if claims.is_empty() {
        errors.push("声称清单为空，无声称不算对账完成".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    let mut problems = Vec::new();
    let mut pending = Vec::new();
    for claim in claims {
        check_claim(claim, &mut seen, &mut errors);
        match &claim.audit {
            None => errors.push(format!("{}: 未回查，不得宣称对账通过", claim.id)),
            Some(record) => {
                check_record(claim, record, &mut errors);
                match record.state {
                    ObservedState::Missing | ObservedState::Altered => {
                        problems.push(claim.id.clone());
                    }
                    ObservedState::Unreachable => pending.push(claim.id.clone()),
                    ObservedState::Live => {}
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(AuditReport {
            all_live: problems.is_empty() && pending.is_empty(),
            problems,
            pending_recheck: pending,
        })
    } else {
        Err(errors)
    }
}

fn check_claim(
    claim: &PublishClaim,
    seen: &mut std::collections::HashSet<String>,
    errors: &mut Vec<String>,
) {
    if claim.id.trim().is_empty() || !seen.insert(claim.id.clone()) {
        errors.push(format!("{}: id 为空或重复", claim.id));
    }
    if claim.platform.trim().is_empty() {
        errors.push(format!("{}: 平台为空", claim.id));
    }
    if claim.publish_ref.trim().is_empty() {
        errors.push(format!("{}: 发布标识为空", claim.id));
    }
    if claim.content_hash.trim().is_empty() {
        errors.push(format!("{}: 发布时内容指纹为空", claim.id));
    }
}

fn check_record(claim: &PublishClaim, record: &AuditRecord, errors: &mut Vec<String>) {
    if record.evidence == EvidenceKind::PipelineLog {
        errors.push(format!(
            "{}: 只有流水线成功日志，不作对账证据",
            claim.id
        ));
    }
    if record.checked_at < claim.published_at {
        errors.push(format!("{}: 回查早于发布时间", claim.id));
    }
    if record.state == ObservedState::Live {
        match &record.observed_hash {
            Some(hash) if hash == &claim.content_hash => {}
            _ => errors.push(format!(
                "{}: 报 live 但内容指纹缺失或不一致",
                claim.id
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(id: &str) -> PublishClaim {
        PublishClaim {
            id: id.to_string(),
            platform: "wechat".to_string(),
            publish_ref: "https://example.com/p/1".to_string(),
            published_at: 100,
            content_hash: "abc".to_string(),
            audit: Some(AuditRecord {
                checked_at: 200,
                evidence: EvidenceKind::PlatformPage,
                state: ObservedState::Live,
                observed_hash: Some("abc".to_string()),
            }),
        }
    }

    #[test]
    fn all_live_passes() {
        let report = audit_claims(&[claim("a")], false).unwrap();
        assert!(report.all_live);
        assert!(report.problems.is_empty());
    }

    #[test]
    fn empty_claims_rejected() {
        assert!(audit_claims(&[], false).is_err());
    }

    #[test]
    fn unaudited_claim_rejected() {
        let mut c = claim("a");
        c.audit = None;
        assert!(audit_claims(&[c], false).is_err());
    }

    #[test]
    fn pipeline_log_only_rejected() {
        let mut c = claim("a");
        c.audit.as_mut().unwrap().evidence = EvidenceKind::PipelineLog;
        assert!(audit_claims(&[c], false).is_err());
    }

    #[test]
    fn missing_and_altered_are_problems_first() {
        let mut a = claim("a");
        a.audit.as_mut().unwrap().state = ObservedState::Missing;
        let mut b = claim("b");
        b.audit.as_mut().unwrap().state = ObservedState::Altered;
        let report = audit_claims(&[claim("ok"), a, b], false).unwrap();
        assert_eq!(report.problems, vec!["a".to_string(), "b".to_string()]);
        assert!(!report.all_live);
    }

    #[test]
    fn unreachable_pending_not_pass() {
        let mut c = claim("a");
        c.audit.as_mut().unwrap().state = ObservedState::Unreachable;
        let report = audit_claims(&[c], false).unwrap();
        assert_eq!(report.pending_recheck, vec!["a".to_string()]);
        assert!(!report.all_live);
    }

    #[test]
    fn live_with_wrong_hash_rejected() {
        let mut c = claim("a");
        c.audit.as_mut().unwrap().observed_hash = Some("xyz".to_string());
        assert!(audit_claims(&[c], false).is_err());
    }

    #[test]
    fn audit_before_publish_and_bypass_rejected() {
        let mut c = claim("a");
        c.audit.as_mut().unwrap().checked_at = 50;
        assert!(audit_claims(&[c], false).is_err());
        assert!(audit_claims(&[claim("a")], true).is_err());
    }
}
