//! 采集边界校验（docs/sdd/collection-boundary/spec.md）。
//!
//! 纯校验：诊断/反滥用采集先公布字段清单与删除方式，
//! 代码可触及字段必须是公布清单的子集，能力不宽于声明。
//! 未接采集执行路径。

/// 删除时限上限（天）。
pub const MAX_DELETE_DAYS: u32 = 30;
/// 保留期限上限（天）。
pub const MAX_RETENTION_DAYS: u32 = 365;

/// 一项采集的公布声明。
#[derive(Debug, Clone)]
pub struct CollectionDeclaration {
    /// 用途，如诊断/反滥用/probe/回执。
    pub purpose: String,
    /// 公布的字段清单，逐字段具名。
    pub declared_fields: Vec<String>,
    /// 代码实际可触及的字段集。
    pub reachable_fields: Vec<String>,
    /// 是否声明通配能力（读全部/全站权限式），恒拒绝。
    pub wildcard_capability: bool,
    /// 清单中的敏感字段（正文/凭据/令牌等）。
    pub sensitive_fields: Vec<String>,
    /// 敏感字段采集理由，空表示未声明。
    pub sensitive_reason: String,
    /// 敏感字段是否经人工确认留痕。
    pub sensitive_confirmed: bool,
    /// 是否出本机（上传/上报）。
    pub leaves_device: bool,
    /// 出本机接收方，空表示未声明。
    pub recipient: String,
    /// 删除方式，空表示未公布。
    pub deletion_method: String,
    /// 删除时限（天）。
    pub deletion_days: u32,
    /// 删除验证方式，空表示无验证。
    pub deletion_verification: String,
    /// 保留期限（天）。
    pub retention_days: u32,
    /// 是否声明绕过硬闸口，恒拒绝。
    pub bypass_hard_gates: bool,
}

const VAGUE_WORDS: [&str; 4] = ["等", "相关信息", "其他", "etc"];

fn check_fields(decl: &CollectionDeclaration, errors: &mut Vec<String>) {
    if decl.purpose.trim().is_empty() {
        errors.push("采集用途未声明".into());
    }
    if decl.declared_fields.is_empty() {
        errors.push("字段清单为空，无声明不得采集".into());
    }
    for field in &decl.declared_fields {
        if field.trim().is_empty() {
            errors.push("字段清单含空字段名".into());
        }
        if VAGUE_WORDS.iter().any(|w| field.contains(w)) {
            errors.push(format!("字段清单含兜底词，未逐项公布：{field}"));
        }
    }
    if decl.wildcard_capability {
        errors.push("通配能力恒拒绝，须收窄到具名字段".into());
    }
    for field in &decl.reachable_fields {
        if !decl.declared_fields.contains(field) {
            errors.push(format!("代码能力宽于声明，未公布字段可触及：{field}"));
        }
    }
}

fn check_sensitive_and_egress(decl: &CollectionDeclaration, errors: &mut Vec<String>) {
    for field in &decl.sensitive_fields {
        if !decl.declared_fields.contains(field) {
            errors.push(format!("敏感字段未在清单公布：{field}"));
        }
    }
    if !decl.sensitive_fields.is_empty() {
        if decl.sensitive_reason.trim().is_empty() {
            errors.push("敏感字段采集未声明理由".into());
        }
        if !decl.sensitive_confirmed {
            errors.push("敏感字段采集未经人工确认留痕".into());
        }
    }
    if decl.leaves_device && decl.recipient.trim().is_empty() {
        errors.push("出本机采集未声明接收方".into());
    }
}

fn check_deletion(decl: &CollectionDeclaration, errors: &mut Vec<String>) {
    if decl.deletion_method.trim().is_empty() {
        errors.push("删除方式未公布".into());
    }
    if decl.deletion_days == 0 || decl.deletion_days > MAX_DELETE_DAYS {
        errors.push("删除时限须为正且不超过 30 天".into());
    }
    if decl.deletion_verification.trim().is_empty() {
        errors.push("删除无验证方式，声明不算数".into());
    }
    if decl.retention_days == 0 || decl.retention_days > MAX_RETENTION_DAYS {
        errors.push("保留期限须为正且不超过 365 天".into());
    }
}

/// 校验采集声明与代码能力是否对齐。返回全部拒绝原因，空表示通过。
pub fn audit_collection(decl: &CollectionDeclaration) -> Vec<String> {
    let mut errors = Vec::new();
    if decl.bypass_hard_gates {
        errors.push("声明绕过硬闸口，恒拒绝".into());
    }
    check_fields(decl, &mut errors);
    check_sensitive_and_egress(decl, &mut errors);
    check_deletion(decl, &mut errors);
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> CollectionDeclaration {
        CollectionDeclaration {
            purpose: "诊断".into(),
            declared_fields: vec!["version".into(), "platform".into()],
            reachable_fields: vec!["version".into()],
            wildcard_capability: false,
            sensitive_fields: vec![],
            sensitive_reason: String::new(),
            sensitive_confirmed: false,
            leaves_device: false,
            recipient: String::new(),
            deletion_method: "设置页一键删除".into(),
            deletion_days: 7,
            deletion_verification: "回读为空回执".into(),
            retention_days: 90,
            bypass_hard_gates: false,
        }
    }

    #[test]
    fn valid_passes() {
        assert!(audit_collection(&valid()).is_empty());
    }

    #[test]
    fn empty_or_vague_list_rejected() {
        let mut d = valid();
        d.declared_fields = vec![];
        assert!(!audit_collection(&d).is_empty());
        let mut d = valid();
        d.declared_fields = vec!["version等相关信息".into()];
        assert!(!audit_collection(&d).is_empty());
    }

    #[test]
    fn capability_wider_than_declared_rejected_and_named() {
        let mut d = valid();
        d.reachable_fields = vec!["version".into(), "article_body".into()];
        let errors = audit_collection(&d);
        assert!(errors.iter().any(|e| e.contains("article_body")));
    }

    #[test]
    fn wildcard_rejected() {
        let mut d = valid();
        d.wildcard_capability = true;
        assert!(!audit_collection(&d).is_empty());
    }

    #[test]
    fn sensitive_needs_reason_and_confirmation() {
        let mut d = valid();
        d.declared_fields.push("token".into());
        d.sensitive_fields = vec!["token".into()];
        assert!(!audit_collection(&d).is_empty());
        d.sensitive_reason = "反滥用核验".into();
        assert!(!audit_collection(&d).is_empty());
        d.sensitive_confirmed = true;
        assert!(audit_collection(&d).is_empty());
    }

    #[test]
    fn egress_needs_recipient() {
        let mut d = valid();
        d.leaves_device = true;
        assert!(!audit_collection(&d).is_empty());
        d.recipient = "自建诊断端点".into();
        assert!(audit_collection(&d).is_empty());
    }

    #[test]
    fn deletion_and_retention_bounds() {
        let mut d = valid();
        d.deletion_method = String::new();
        assert!(!audit_collection(&d).is_empty());
        let mut d = valid();
        d.deletion_days = 31;
        assert!(!audit_collection(&d).is_empty());
        let mut d = valid();
        d.deletion_verification = String::new();
        assert!(!audit_collection(&d).is_empty());
        let mut d = valid();
        d.retention_days = 366;
        assert!(!audit_collection(&d).is_empty());
    }

    #[test]
    fn bypass_rejected() {
        let mut d = valid();
        d.bypass_hard_gates = true;
        assert!(!audit_collection(&d).is_empty());
    }
}
