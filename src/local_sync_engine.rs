//! 本地同步引擎模型校验（吸收 PostBot 多平台同步的架构思路）。
//!
//! 只借结构选择，不复制其代码；许可证未核实前不复用实现。
//! 五条机核：本地登录态、引擎/发布器/适配器分层、零 Token 确定性
//! 保底、SDK/CLI/MCP 同契约、锁定稳定版。边界见
//! docs/sdd/local-sync-engine/spec.md §7（权限/风控/许可证）。

/// 适配器平台 id 取描述符/台账口径，不另造一套（同 agent_cli_contract）。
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
pub const KNOWN_LANES: &[&str] = &["api", "cdp", "offline-package", "local-export"];
pub const SURFACES: &[&str] = &["sdk", "cli", "mcp"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncError {
    pub code: &'static str,
    pub next_step: String,
}

fn err(code: &'static str, next_step: &str) -> SyncError {
    SyncError {
        code,
        next_step: next_step.to_string(),
    }
}

/// 一条同步计划的声明面：只校验声明是否合规，不执行同步。
#[derive(Debug, Clone)]
pub struct SyncPlan<'a> {
    /// 登录态存放：只允许 "local-only"。
    pub session_location: &'a str,
    /// 是否导出登录态（cookie/session/token）：必须为 false。
    pub session_export: bool,
    /// 三层是否齐全声明。
    pub has_engine: bool,
    pub has_publisher: bool,
    pub has_adapter: bool,
    /// 发布动作归属层：只允许 "publisher"。
    pub publish_owner: &'a str,
    pub adapter_platform: &'a str,
    pub adapter_lane: &'a str,
    /// 适配器申请的权限：禁止 debugger 与全站权限（规格 §7）。
    pub adapter_permissions: &'a [&'a str],
    /// 零 Token 保底：确定性规则产出且预算为 0。
    pub fallback_deterministic: bool,
    pub fallback_token_budget: u32,
    /// 三入口面 schema 版本，须一致。
    pub sdk_schema: &'a str,
    pub cli_schema: &'a str,
    pub mcp_schema: &'a str,
    /// 任一入口面写路径是否免人工确认：必须为 false。
    pub write_without_human_confirm: bool,
    /// 锁定版本：形如 x.y.z 的稳定版；probe 计划可带预发布后缀。
    pub pinned_version: &'a str,
    pub is_probe: bool,
    /// 升级计划的复测记录；非升级填 None，升级必填非空。
    pub is_upgrade: bool,
    pub retest_record: Option<&'a str>,
}

fn is_stable_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

pub fn validate_sync_plan(plan: &SyncPlan<'_>) -> Result<(), SyncError> {
    // §2 本地登录态隐私模型
    if plan.session_location != "local-only" {
        return Err(err(
            "session_not_local",
            "登录态只存本地：session_location 须为 local-only，云端不收凭据",
        ));
    }
    if plan.session_export {
        return Err(err(
            "session_export_forbidden",
            "禁止导出 cookie/session/token；换机在新机重新登录",
        ));
    }
    // §3 引擎 / 发布器 / 适配器分层
    if !(plan.has_engine && plan.has_publisher && plan.has_adapter) {
        return Err(err(
            "layer_missing",
            "引擎/发布器/适配器三层须齐全声明，缺层先补齐再同步",
        ));
    }
    if plan.publish_owner != "publisher" {
        return Err(err(
            "publish_bypasses_publisher",
            "真发布只归 publisher 层持有人工确认闸口，引擎/适配器不得绕过",
        ));
    }
    if !KNOWN_PLATFORMS.contains(&plan.adapter_platform) {
        return Err(err(
            "unknown_platform",
            "adapter platform 须取描述符 id（见 docs/platform-adapters.json）",
        ));
    }
    if !KNOWN_LANES.contains(&plan.adapter_lane) {
        return Err(err(
            "unknown_lane",
            "adapter lane 只允许 api/cdp/offline-package/local-export",
        ));
    }
    // §7 权限边界：debugger / 全站权限一律拒绝，不做浏览器自动化发布
    const FORBIDDEN_PERMISSIONS: &[&str] = &[
        "debugger",
        "<all_urls>",
        "all-sites",
        "*://*/*",
        "http://*/*",
        "https://*/*",
    ];
    if plan
        .adapter_permissions
        .iter()
        .any(|perm| FORBIDDEN_PERMISSIONS.contains(perm))
    {
        return Err(err(
            "permission_too_broad",
            "适配器只申请车道必需权限；debugger 与全站权限拒绝接入",
        ));
    }
    // §4 零 Token 确定性保底
    if !plan.fallback_deterministic || plan.fallback_token_budget != 0 {
        return Err(err(
            "no_deterministic_fallback",
            "计划须声明零 token 确定性保底（模板/规则产出），模型只作可选增强",
        ));
    }
    // §5 SDK / CLI / MCP 同契约
    if plan.sdk_schema != plan.cli_schema || plan.cli_schema != plan.mcp_schema {
        return Err(err(
            "surface_schema_mismatch",
            "sdk/cli/mcp 三入口面须共用同一 schema 版本",
        ));
    }
    if plan.write_without_human_confirm {
        return Err(err(
            "write_bypasses_confirm",
            "任一入口面写路径都须人工确认，不提供免确认发布",
        ));
    }
    // §6 锁定稳定版
    let v = plan.pinned_version.trim();
    if v == "latest" || v.contains('^') || v.contains('~') || v.contains('*') {
        return Err(err(
            "version_not_pinned",
            "依赖须锁定具体稳定版本号，禁止 latest 与浮动范围",
        ));
    }
    if !is_stable_version(v) && !plan.is_probe {
        return Err(err(
            "prerelease_in_production",
            "正式计划只允许 x.y.z 稳定版；预发布版只能进 probe 计划",
        ));
    }
    if plan.is_upgrade {
        match plan.retest_record {
            Some(r) if !r.trim().is_empty() => {}
            _ => {
                return Err(err(
                    "upgrade_without_retest",
                    "版本升级须带复测记录（probe/真机复测）后才可进正式计划",
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> SyncPlan<'static> {
        SyncPlan {
            session_location: "local-only",
            session_export: false,
            has_engine: true,
            has_publisher: true,
            has_adapter: true,
            publish_owner: "publisher",
            adapter_platform: "wechat",
            adapter_lane: "api",
            adapter_permissions: &["storage"],
            fallback_deterministic: true,
            fallback_token_budget: 0,
            sdk_schema: "moonpub-item/v1",
            cli_schema: "moonpub-item/v1",
            mcp_schema: "moonpub-item/v1",
            write_without_human_confirm: false,
            pinned_version: "0.4.78",
            is_probe: false,
            is_upgrade: false,
            retest_record: None,
        }
    }

    #[test]
    fn compliant_plan_passes() {
        assert!(validate_sync_plan(&good()).is_ok());
    }

    #[test]
    fn session_privacy_enforced() {
        let cloud = SyncPlan {
            session_location: "cloud",
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&cloud).unwrap_err().code,
            "session_not_local"
        );
        let export = SyncPlan {
            session_export: true,
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&export).unwrap_err().code,
            "session_export_forbidden"
        );
    }

    #[test]
    fn layering_enforced() {
        let no_publisher = SyncPlan {
            has_publisher: false,
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&no_publisher).unwrap_err().code,
            "layer_missing"
        );
        let bypass = SyncPlan {
            publish_owner: "adapter",
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&bypass).unwrap_err().code,
            "publish_bypasses_publisher"
        );
        let bad_platform = SyncPlan {
            adapter_platform: "postbot",
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&bad_platform).unwrap_err().code,
            "unknown_platform"
        );
    }

    #[test]
    fn deterministic_fallback_required() {
        let no_fallback = SyncPlan {
            fallback_deterministic: false,
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&no_fallback).unwrap_err().code,
            "no_deterministic_fallback"
        );
        let token_fallback = SyncPlan {
            fallback_token_budget: 1000,
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&token_fallback).unwrap_err().code,
            "no_deterministic_fallback"
        );
    }

    #[test]
    fn surfaces_share_contract() {
        let mismatch = SyncPlan {
            mcp_schema: "moonpub-item/v2",
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&mismatch).unwrap_err().code,
            "surface_schema_mismatch"
        );
        let bypass = SyncPlan {
            write_without_human_confirm: true,
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&bypass).unwrap_err().code,
            "write_bypasses_confirm"
        );
    }

    #[test]
    fn pinned_stable_version_required() {
        let latest = SyncPlan {
            pinned_version: "latest",
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&latest).unwrap_err().code,
            "version_not_pinned"
        );
        let prerelease = SyncPlan {
            pinned_version: "0.5.0-beta.1",
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&prerelease).unwrap_err().code,
            "prerelease_in_production"
        );
        let probe = SyncPlan {
            is_probe: true,
            ..prerelease
        };
        assert!(validate_sync_plan(&probe).is_ok());
        let upgrade = SyncPlan {
            is_upgrade: true,
            pinned_version: "0.4.79",
            ..good()
        };
        assert_eq!(
            validate_sync_plan(&upgrade).unwrap_err().code,
            "upgrade_without_retest"
        );
        let upgrade_ok = SyncPlan {
            retest_record: Some("probe 2026-12-29 wechat draft ok"),
            ..upgrade
        };
        assert!(validate_sync_plan(&upgrade_ok).is_ok());
    }

    #[test]
    fn debugger_and_all_sites_permissions_rejected() {
        for perm in ["debugger", "<all_urls>", "*://*/*"] {
            let plan = SyncPlan {
                adapter_permissions: &[perm],
                ..good()
            };
            assert_eq!(
                validate_sync_plan(&plan).unwrap_err().code,
                "permission_too_broad"
            );
        }
    }
}
