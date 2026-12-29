//! Agent-first CLI 契约校验（吸收 catbus「平台-资源-动作」统一语法思路）。
//!
//! 只借抽象，不复制其代码；不吸收签名逆向、自动私信、批量发布。
//! platform 取适配器描述符/台账 id 口径，不另造第三套 id。

pub const KNOWN_PLATFORMS: &[&str] = &[
    "wechat",
    "xhs",
    "douyin",
    "kuaishou",
    "wechat-channels",
    "bili",
    "twitter",
    "youtube",
    "zola",
];
pub const KNOWN_RESOURCES: &[&str] = &[
    "article",
    "image-post",
    "video",
    "dynamic",
    "draft",
    "package",
];
pub const ALLOWED_ACTIONS: &[&str] = &[
    "plan",
    "preflight",
    "draft",
    "publish",
    "verify",
    "feedback",
    "probe",
];
pub const FORBIDDEN_ACTIONS: &[&str] = &[
    "dm",
    "private-message",
    "bulk-publish",
    "auto-publish",
    "sign",
    "reverse-sign",
    "scrape-session",
];
/// 稳定退出码：0 成功、2 用法/校验、3 闸门拦截、4 平台/登录态、5 外部、65 合规硬拒。
pub const STABLE_EXIT_CODES: &[i32] = &[0, 2, 3, 4, 5, 65];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractError {
    pub code: &'static str,
    pub next_step: String,
}

fn err(code: &'static str, next_step: &str) -> ContractError {
    ContractError {
        code,
        next_step: next_step.to_string(),
    }
}

pub fn validate_platform_resource_action(
    platform: &str,
    resource: &str,
    action: &str,
) -> Result<(), ContractError> {
    if FORBIDDEN_ACTIONS.contains(&action) {
        return Err(err(
            "forbidden_action",
            "该动作不在 MoonPub 车道内；改用 draft/preflight 并人工确认",
        ));
    }
    if !KNOWN_PLATFORMS.contains(&platform) {
        return Err(err(
            "unknown_platform",
            "platform 须取描述符 id（见 docs/platform-adapters.json）",
        ));
    }
    if !KNOWN_RESOURCES.contains(&resource) {
        return Err(err(
            "unknown_resource",
            "resource 须与描述符 content_kinds 对齐，unknown 不冒充 supported",
        ));
    }
    if !ALLOWED_ACTIONS.contains(&action) {
        return Err(err(
            "unknown_action",
            "action 只允许 plan/preflight/draft/publish/verify/feedback/probe",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Item<'a> {
    pub schema: &'a str,
    pub id: &'a str,
    pub platform: &'a str,
    pub resource: &'a str,
    pub action: &'a str,
    pub idempotency_key: Option<&'a str>,
    pub human_confirmed: bool,
}

pub fn validate_item(item: &Item<'_>) -> Result<(), ContractError> {
    if item.schema != "moonpub-item/v1" {
        return Err(err("bad_schema", "item.schema 须为 moonpub-item/v1"));
    }
    if item.id.trim().is_empty() {
        return Err(err("missing_id", "为 item 填稳定 id 后重试"));
    }
    validate_platform_resource_action(item.platform, item.resource, item.action)?;
    if item.action == "publish" {
        match item.idempotency_key {
            Some(k) if !k.trim().is_empty() => {}
            _ => {
                return Err(err(
                    "missing_idempotency_key",
                    "publish 须带 idempotency_key，防重复发布",
                ));
            }
        }
        if !item.human_confirmed {
            return Err(err(
                "human_confirm_required",
                "先走 draft/preflight，人工确认后再 publish",
            ));
        }
    }
    Ok(())
}

pub fn validate_receipt(status: &str, exit_code: i32) -> Result<(), ContractError> {
    if !STABLE_EXIT_CODES.contains(&exit_code) {
        return Err(err("unstable_exit_code", "退出码只允许 0/2/3/4/5/65"));
    }
    let ok = match status {
        "planned" | "drafted" | "published" | "verified" => exit_code == 0,
        "blocked" => exit_code == 3 || exit_code == 65,
        "failed" => exit_code != 0,
        _ => {
            return Err(err(
                "unknown_status",
                "status 只允许 planned/drafted/published/verified/blocked/failed",
            ));
        }
    };
    if ok {
        Ok(())
    } else {
        Err(err(
            "status_exit_mismatch",
            "回执 status 与 exit_code 须一致：成功类为 0，blocked 为 3/65，failed 非 0",
        ))
    }
}

/// stdout 契约：单个 JSON 对象；日志走 stderr，不得混入。
pub fn validate_stdout(stdout: &str) -> Result<(), ContractError> {
    let t = stdout.trim();
    if t.starts_with('{') && t.ends_with('}') && t.matches('\n').count() == 0 {
        Ok(())
    } else {
        Err(err(
            "stdout_not_single_json",
            "stdout 只输出单个 JSON 对象，日志改走 stderr",
        ))
    }
}

pub fn validate_error_shape(code: &str, next_step: &str) -> Result<(), ContractError> {
    if code.trim().is_empty() {
        return Err(err("missing_error_code", "错误须带稳定 code"));
    }
    let ns = next_step.trim();
    if ns.is_empty() || ns == "retry" || ns == "重试" {
        return Err(err(
            "missing_next_step",
            "错误须带具体下一步提示，不能只写重试",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legal_triple_passes() {
        assert!(validate_platform_resource_action("wechat", "image-post", "preflight").is_ok());
    }

    #[test]
    fn forbidden_and_unknown_rejected() {
        assert_eq!(
            validate_platform_resource_action("xhs", "image-post", "dm")
                .unwrap_err()
                .code,
            "forbidden_action"
        );
        assert_eq!(
            validate_platform_resource_action("xhs", "image-post", "bulk-publish")
                .unwrap_err()
                .code,
            "forbidden_action"
        );
        assert_eq!(
            validate_platform_resource_action("nope", "article", "draft")
                .unwrap_err()
                .code,
            "unknown_platform"
        );
    }

    #[test]
    fn publish_needs_idempotency_and_human() {
        let base = Item {
            schema: "moonpub-item/v1",
            id: "i1",
            platform: "bili",
            resource: "dynamic",
            action: "publish",
            idempotency_key: None,
            human_confirmed: true,
        };
        assert_eq!(
            validate_item(&base).unwrap_err().code,
            "missing_idempotency_key"
        );
        let no_human = Item {
            idempotency_key: Some("k1"),
            human_confirmed: false,
            ..base.clone()
        };
        assert_eq!(
            validate_item(&no_human).unwrap_err().code,
            "human_confirm_required"
        );
        let ok = Item {
            human_confirmed: true,
            ..no_human
        };
        assert!(validate_item(&ok).is_ok());
    }

    #[test]
    fn receipt_stdout_error_contract() {
        assert!(validate_receipt("published", 0).is_ok());
        assert_eq!(
            validate_receipt("published", 3).unwrap_err().code,
            "status_exit_mismatch"
        );
        assert_eq!(
            validate_receipt("failed", 99).unwrap_err().code,
            "unstable_exit_code"
        );
        assert!(validate_stdout("{\"ok\":true}").is_ok());
        assert!(validate_stdout("log line\n{\"ok\":true}").is_err());
        assert!(validate_error_shape("gate_blocked", "补 AI 标识后重跑 preflight").is_ok());
        assert!(validate_error_shape("gate_blocked", "重试").is_err());
    }
}
