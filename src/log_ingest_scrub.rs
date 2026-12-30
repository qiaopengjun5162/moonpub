//! 日志入库前脱敏与只读 key 分权校验（纯校验，不写日志、不联网）。
//!
//! 借 Loglane「secret scrubbing before anything is stored」与
//! API key scopes 的形状：脱敏发生在入库之前，只读 key 只能查、
//! 不能写。不部署 Loglane 本体、不开 Workers Paid。规格见
//! `docs/sdd/log-ingest-scrub/spec.md`。qunmind 复用同一口径。

use std::collections::BTreeSet;

/// 脱敏动作：掩码保留字段形状，丢弃整字段不入库。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrubAction {
    Mask,
    Drop,
}

/// 一条字段级脱敏规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrubRule {
    pub field: String,
    pub action: ScrubAction,
}

/// key 用途分权：入库、只读查询、写配置三者不混用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyScope {
    IngestOnly,
    ReadOnly,
    WriteConfig,
}

/// 对日志仓的操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogOperation {
    Ingest,
    Query,
    Delete,
    ChangeConfig,
}

const MASK: &str = "[REDACTED]";

/// 敏感字段名形状（小写子串匹配）。
fn is_sensitive_field(field: &str) -> bool {
    let f = field.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "api_key",
        "apikey",
        "authorization",
        "cookie",
        "credential",
    ]
    .iter()
    .any(|k| f.contains(k))
}

/// 值里带凭据形状：Bearer、常见 key 前缀、key=value 形式。
/// 只判形状不记录原值，命中即不得原样入库。
fn value_has_credential_shape(value: &str) -> bool {
    let v = value.to_ascii_lowercase();
    v.contains("bearer ")
        || v.contains("sk-")
        || v.contains("ghp_")
        || v.contains("github_pat_")
        || v.contains("token=")
        || v.contains("api_key=")
        || v.contains("password=")
        || v.contains("secret=")
}

/// 校验脱敏规则集：敏感字段必须有规则，规则不重复、不为空。
pub fn validate_rules(rules: &[ScrubRule], declared_fields: &[String]) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    for rule in rules {
        if rule.field.trim().is_empty() {
            errors.push("脱敏规则字段名为空".to_string());
        } else if !seen.insert(rule.field.clone()) {
            errors.push(format!("脱敏规则重复: {}", rule.field));
        }
    }
    for field in declared_fields {
        if is_sensitive_field(field) && !seen.contains(field) {
            errors.push(format!("敏感字段没有脱敏规则，拒绝入库: {field}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// 入库前脱敏一条记录，返回可入库的字段。
///
/// 规则命中的字段按 Mask/Drop 处理；没有规则但值带凭据形状的
/// 字段整条记录拒绝（fail-closed），不许先存后删。错误信息
/// 只点字段名，永不回显原值。
pub fn scrub_record(
    fields: &[(String, String)],
    rules: &[ScrubRule],
) -> Result<Vec<(String, String)>, Vec<String>> {
    let mut errors = Vec::new();
    let mut out = Vec::new();
    for (field, value) in fields {
        let rule = rules.iter().find(|r| &r.field == field);
        match rule {
            Some(r) if r.action == ScrubAction::Drop => {}
            Some(_) => out.push((field.clone(), MASK.to_string())),
            None if is_sensitive_field(field) => {
                errors.push(format!("敏感字段没有脱敏规则，拒绝入库: {field}"));
            }
            None if value_has_credential_shape(value) => {
                errors.push(format!(
                    "字段值带凭据形状且无脱敏规则，整条拒绝入库: {field}"
                ));
            }
            None => out.push((field.clone(), value.clone())),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// 验收：带假 token 的日志脱敏后，存储表示里不得出现假 token。
/// 假 token 由调用方传入的哨兵值表示，真实凭据永不进验收。
pub fn verify_fake_token_not_stored(
    fields: &[(String, String)],
    rules: &[ScrubRule],
    fake_token_sentinel: &str,
) -> Result<(), Vec<String>> {
    if fake_token_sentinel.trim().is_empty() {
        return Err(vec!["验收哨兵值为空，无法证明存不进去".to_string()]);
    }
    let stored = scrub_record(fields, rules)?;
    for (field, value) in &stored {
        if value.contains(fake_token_sentinel) {
            return Err(vec![format!("假 token 仍出现在入库字段: {field}")]);
        }
    }
    Ok(())
}

/// key 分权校验：只读 key 只能查，入库 key 不能查，
/// 写配置必须用写配置 key。越权一律拒绝并点名。
pub fn check_key_scope(scope: KeyScope, operation: LogOperation) -> Result<(), String> {
    let allowed = matches!(
        (scope, operation),
        (KeyScope::IngestOnly, LogOperation::Ingest)
            | (KeyScope::ReadOnly, LogOperation::Query)
            | (KeyScope::WriteConfig, LogOperation::ChangeConfig)
            | (KeyScope::WriteConfig, LogOperation::Delete)
    );
    if allowed {
        Ok(())
    } else {
        Err(format!("key 用途 {scope:?} 不许执行操作 {operation:?}"))
    }
}

/// 付费闸门：启用需付费的外部可观测服务（如 Workers Paid）
/// 必须具名批准并写理由；本地脱敏与只读查询不需批准。
pub fn validate_paid_observability(
    enables_paid_service: bool,
    approver: Option<&str>,
    reason: Option<&str>,
) -> Result<(), String> {
    if !enables_paid_service {
        return Ok(());
    }
    match (approver, reason) {
        (Some(a), Some(r)) if !a.trim().is_empty() && !r.trim().is_empty() => Ok(()),
        _ => Err("启用付费可观测服务须具名批准并写理由，默认不开付费".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(field: &str, action: ScrubAction) -> ScrubRule {
        ScrubRule {
            field: field.to_string(),
            action,
        }
    }

    fn pair(field: &str, value: &str) -> (String, String) {
        (field.to_string(), value.to_string())
    }

    #[test]
    fn mask_keeps_field_shape_without_value() {
        let out = scrub_record(
            &[pair("level", "error"), pair("api_token", "FAKE-SENTINEL-1")],
            &[rule("api_token", ScrubAction::Mask)],
        )
        .unwrap();
        assert_eq!(out[0], pair("level", "error"));
        assert_eq!(out[1], pair("api_token", MASK));
    }

    #[test]
    fn drop_removes_field_entirely() {
        let out = scrub_record(
            &[pair("cookie", "FAKE-SENTINEL-2"), pair("msg", "ok")],
            &[rule("cookie", ScrubAction::Drop)],
        )
        .unwrap();
        assert_eq!(out, vec![pair("msg", "ok")]);
    }

    #[test]
    fn sensitive_field_without_rule_rejected() {
        let err = scrub_record(&[pair("password", "x")], &[]).unwrap_err();
        assert!(err[0].contains("password"));
        assert!(!err[0].contains(": x"));
    }

    #[test]
    fn credential_shape_in_plain_field_rejected() {
        let err = scrub_record(&[pair("message", "auth failed Bearer FAKE")], &[]).unwrap_err();
        assert!(err[0].contains("message"));
        assert!(!err[0].contains("FAKE"));
    }

    #[test]
    fn fake_token_acceptance_passes_when_masked() {
        verify_fake_token_not_stored(
            &[pair("authorization", "Bearer FAKE-SENTINEL-3")],
            &[rule("authorization", ScrubAction::Mask)],
            "FAKE-SENTINEL-3",
        )
        .unwrap();
    }

    #[test]
    fn fake_token_acceptance_fails_when_unruled() {
        // 无规则时哨兵会原样入库，验收必须能失败：
        assert!(
            verify_fake_token_not_stored(
                &[pair("note", "value FAKE-SENTINEL-4")],
                &[],
                "FAKE-SENTINEL-4",
            )
            .is_err()
        );
    }

    #[test]
    fn rules_must_cover_declared_sensitive_fields() {
        let declared = vec!["level".to_string(), "api_key".to_string()];
        assert!(validate_rules(&[], &declared).is_err());
        assert!(validate_rules(&[rule("api_key", ScrubAction::Drop)], &declared).is_ok());
        let dup = vec![
            rule("api_key", ScrubAction::Drop),
            rule("api_key", ScrubAction::Mask),
        ];
        assert!(validate_rules(&dup, &declared).is_err());
    }

    #[test]
    fn read_only_key_can_only_query() {
        assert!(check_key_scope(KeyScope::ReadOnly, LogOperation::Query).is_ok());
        for op in [
            LogOperation::Ingest,
            LogOperation::Delete,
            LogOperation::ChangeConfig,
        ] {
            assert!(check_key_scope(KeyScope::ReadOnly, op).is_err());
        }
    }

    #[test]
    fn ingest_key_cannot_read_back() {
        assert!(check_key_scope(KeyScope::IngestOnly, LogOperation::Ingest).is_ok());
        assert!(check_key_scope(KeyScope::IngestOnly, LogOperation::Query).is_err());
        assert!(check_key_scope(KeyScope::WriteConfig, LogOperation::Query).is_err());
    }

    #[test]
    fn paid_service_needs_named_approval() {
        assert!(validate_paid_observability(false, None, None).is_ok());
        assert!(validate_paid_observability(true, None, None).is_err());
        assert!(validate_paid_observability(true, Some("qiao"), Some("用量已达门槛")).is_ok());
    }
}
