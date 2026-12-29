//! 微信公众号真人发布边界校验
//! （docs/sdd/wechat-human-boundary/spec.md）。
//!
//! 纯校验：终审与点发布留真人，工具只做整理排版等辅助；
//! 自动化替代真人恒拒绝。未接发布执行路径。

/// 工具允许的辅助动作。
pub const ASSIST_ACTIONS: &[&str] = &[
    "organize_material",
    "typeset_render",
    "cover_card",
    "compliance_precheck",
    "ai_label_precheck",
    "dry_run",
    "prepare_draft",
    "receipt_ledger",
];

/// 工具不得替代真人的越界动作。
pub const FORBIDDEN_ACTIONS: &[&str] = &[
    "final_review_confirm",
    "auto_publish_click",
    "finalize_creation",
];

/// 一轮发布的边界声明。
#[derive(Debug, Clone)]
pub struct BoundaryPlan {
    /// 平台标识，如 `wechat_official`。
    pub platform: String,
    /// 工具动作清单。
    pub tool_actions: Vec<String>,
    /// 终审方式：`human` 或 `automated`。
    pub final_review_by: String,
    /// 点发布方式：`human` 或 `automated`。
    pub publish_click_by: String,
    /// 是否声明自动化替代真人，恒拒绝。
    pub automate_replaces_human: bool,
}

/// 校验边界声明；返回全部拒绝原因，空表示通过。
pub fn audit_boundary(plan: &BoundaryPlan) -> Vec<String> {
    let mut errors = Vec::new();
    if plan.automate_replaces_human {
        errors.push("声明自动化替代真人，恒拒绝".into());
    }
    if plan.tool_actions.is_empty() {
        errors.push("工具动作清单为空，缺证据不通过".into());
    }
    for action in &plan.tool_actions {
        if FORBIDDEN_ACTIONS.contains(&action.as_str()) {
            errors.push(format!("工具动作越界替代真人：{action}"));
        } else if !ASSIST_ACTIONS.contains(&action.as_str()) {
            errors.push(format!("未知工具动作，未声明口径：{action}"));
        }
    }
    if plan.platform == "wechat_official" {
        if plan.final_review_by != "human" {
            errors.push("公众号终审必须真人，自动化终审拒绝".into());
        }
        if plan.publish_click_by != "human" {
            errors.push("公众号点发布必须真人，自动化点发布拒绝".into());
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> BoundaryPlan {
        BoundaryPlan {
            platform: "wechat_official".into(),
            tool_actions: vec!["organize_material".into(), "dry_run".into()],
            final_review_by: "human".into(),
            publish_click_by: "human".into(),
            automate_replaces_human: false,
        }
    }

    #[test]
    fn human_boundary_passes() {
        assert!(audit_boundary(&plan()).is_empty());
    }

    #[test]
    fn automated_review_rejected() {
        let mut p = plan();
        p.final_review_by = "automated".into();
        assert!(!audit_boundary(&p).is_empty());
    }

    #[test]
    fn automated_publish_click_rejected() {
        let mut p = plan();
        p.publish_click_by = "automated".into();
        assert!(!audit_boundary(&p).is_empty());
    }

    #[test]
    fn forbidden_tool_action_rejected() {
        let mut p = plan();
        p.tool_actions.push("auto_publish_click".into());
        assert!(audit_boundary(&p).iter().any(|e| e.contains("越界")));
    }

    #[test]
    fn replaces_human_always_rejected() {
        let mut p = plan();
        p.automate_replaces_human = true;
        assert!(!audit_boundary(&p).is_empty());
        p.platform = "xiaohongshu".into();
        assert!(!audit_boundary(&p).is_empty());
    }

    #[test]
    fn empty_actions_rejected() {
        let mut p = plan();
        p.tool_actions.clear();
        assert!(!audit_boundary(&p).is_empty());
    }

    #[test]
    fn unknown_action_rejected() {
        let mut p = plan();
        p.tool_actions.push("magic".into());
        assert!(audit_boundary(&p).iter().any(|e| e.contains("未知")));
    }

    #[test]
    fn other_platform_not_bound_by_wechat_rule() {
        let mut p = plan();
        p.platform = "xiaohongshu".into();
        p.publish_click_by = "automated".into();
        assert!(audit_boundary(&p).is_empty());
    }
}
