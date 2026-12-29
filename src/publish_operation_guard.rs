//! 发布操作编号防重纯校验：回执丢失只重试同编号，版本变停下确认。

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishOperation {
    pub operation_id: String,
    pub platform: String,
    pub draft_id: String,
    pub base_version: String,
    pub receipt_confirmed: bool,
    pub supersedes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RetryDecision {
    RetrySameOperation,
    StopVersionChanged,
    AlreadyConfirmed,
}

pub fn validate_operations(ops: &[PublishOperation], bypass: bool) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    if bypass {
        errors.push("bypass operation guard is never allowed".into());
    }
    if ops.is_empty() {
        errors.push("empty operation list".into());
    }
    for op in ops {
        if op.operation_id.trim().is_empty() {
            errors.push("empty operation_id".into());
        }
        if op.platform.trim().is_empty() || op.draft_id.trim().is_empty() {
            errors.push(format!("{}: empty platform or draft", op.operation_id));
        }
        if op.base_version.trim().is_empty() {
            errors.push(format!("{}: empty base_version", op.operation_id));
        }
    }
    for (i, a) in ops.iter().enumerate() {
        for b in &ops[i + 1..] {
            if a.operation_id == b.operation_id
                && (a.platform != b.platform || a.draft_id != b.draft_id)
            {
                errors.push(format!(
                    "{}: operation_id reused for different platform/draft",
                    a.operation_id
                ));
            }
            if a.operation_id != b.operation_id
                && a.platform == b.platform
                && a.draft_id == b.draft_id
                && b.supersedes.as_deref() != Some(a.operation_id.as_str())
                && a.supersedes.as_deref() != Some(b.operation_id.as_str())
            {
                errors.push(format!(
                    "{}: new operation for same draft/platform without supersedes {}",
                    b.operation_id, a.operation_id
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub fn retry_decision(op: &PublishOperation, current_version: &str) -> RetryDecision {
    if op.receipt_confirmed {
        return RetryDecision::AlreadyConfirmed;
    }
    if current_version != op.base_version {
        return RetryDecision::StopVersionChanged;
    }
    RetryDecision::RetrySameOperation
}

#[cfg(test)]
mod tests {
    use super::*;
    fn op(id: &str) -> PublishOperation {
        PublishOperation {
            operation_id: id.into(),
            platform: "wechat".into(),
            draft_id: "d1".into(),
            base_version: "v1".into(),
            receipt_confirmed: false,
            supersedes: None,
        }
    }
    #[test]
    fn single_ok() {
        assert!(validate_operations(&[op("op-1")], false).is_ok());
    }
    #[test]
    fn empty_rejected() {
        assert!(validate_operations(&[], false).is_err());
    }
    #[test]
    fn bypass_rejected() {
        assert!(validate_operations(&[op("op-1")], true).is_err());
    }
    #[test]
    fn empty_version_rejected() {
        let mut o = op("op-1");
        o.base_version = " ".into();
        assert!(validate_operations(&[o], false).is_err());
    }
    #[test]
    fn new_id_same_draft_rejected() {
        assert!(validate_operations(&[op("op-1"), op("op-2")], false).is_err());
    }
    #[test]
    fn supersedes_ok() {
        let mut b = op("op-2");
        b.supersedes = Some("op-1".into());
        b.base_version = "v2".into();
        assert!(validate_operations(&[op("op-1"), b], false).is_ok());
    }
    #[test]
    fn id_reused_other_platform_rejected() {
        let mut b = op("op-1");
        b.platform = "douyin".into();
        assert!(validate_operations(&[op("op-1"), b], false).is_err());
    }
    #[test]
    fn retry_same_version() {
        assert_eq!(
            retry_decision(&op("op-1"), "v1"),
            RetryDecision::RetrySameOperation
        );
    }
    #[test]
    fn retry_version_changed_stops() {
        assert_eq!(
            retry_decision(&op("op-1"), "v2"),
            RetryDecision::StopVersionChanged
        );
    }
    #[test]
    fn confirmed_no_retry() {
        let mut o = op("op-1");
        o.receipt_confirmed = true;
        assert_eq!(retry_decision(&o, "v1"), RetryDecision::AlreadyConfirmed);
    }
}
