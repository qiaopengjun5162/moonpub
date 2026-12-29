//! 双通道发布计划校验（吸收微信小游戏上架 skill，见
//! docs/sdd/dual-channel-publish/spec.md）。纯校验，不执行、不自动化浏览器。

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub channel: String,
    pub action: String,
    pub requires_human_confirm: bool,
    pub state_check: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub human_confirmed: bool,
}

const CHANNELS: [&str; 2] = ["local-tool", "web-console"];
const ACTIONS: [&str; 6] = [
    "upload-package",
    "fill-form",
    "submit-review",
    "publish",
    "release",
    "verify-state",
];
const EXTERNAL: [&str; 3] = ["submit-review", "publish", "release"];

pub fn validate_plan(plan: &Plan) -> Result<(), String> {
    if plan.steps.is_empty() {
        return Err("plan has no steps".into());
    }
    for (i, s) in plan.steps.iter().enumerate() {
        if !CHANNELS.contains(&s.channel.as_str()) {
            return Err(format!("step {i}: unknown channel {}", s.channel));
        }
        if !ACTIONS.contains(&s.action.as_str()) {
            return Err(format!("step {i}: unknown action {}", s.action));
        }
        if EXTERNAL.contains(&s.action.as_str()) {
            if !s.requires_human_confirm {
                return Err(format!(
                    "step {i}: external action needs human confirm gate"
                ));
            }
            if !plan.human_confirmed {
                return Err(format!(
                    "step {i}: external action without human confirmation"
                ));
            }
        }
        if i > 0 && plan.steps[i - 1].channel != s.channel {
            match &s.state_check {
                Some(c) if !c.trim().is_empty() => {}
                _ => return Err(format!("step {i}: channel switch needs state_check")),
            }
        }
    }
    Ok(())
}

/// skill 整包同步漂移判定：同版异哈希、单文件混搭、本地改动覆盖均拒绝。
pub fn validate_skill_sync(
    local_version: &str,
    remote_version: &str,
    local_hash: &str,
    remote_hash: &str,
    partial_files: bool,
    local_dirty: bool,
) -> Result<&'static str, String> {
    if local_dirty {
        return Err("local changes present: refuse overwrite, report diff first".into());
    }
    if partial_files {
        return Err("partial file sync forbidden: sync whole package".into());
    }
    if local_version == remote_version {
        if local_hash != remote_hash {
            return Err("version drift: same version, different hash".into());
        }
        return Ok("skip");
    }
    Ok("replace-whole-package")
}

pub const GATE_ORDER: [&str; 6] = [
    "account",
    "category-qualification",
    "package-version",
    "material-completeness",
    "review-state",
    "release-state",
];

/// 门禁顺序校验：结果必须按 GATE_ORDER 前缀出现，前置未过不得采信后续。
pub fn validate_gates(results: &[(&str, &str)]) -> Result<(), String> {
    for (i, (gate, status)) in results.iter().enumerate() {
        if GATE_ORDER.get(i) != Some(gate) {
            return Err(format!("gate out of order at {i}: {gate}"));
        }
        if !matches!(*status, "pass" | "fail" | "unknown" | "blocked") {
            return Err(format!("gate {gate}: unknown status {status}"));
        }
        if *status != "pass" && i + 1 < results.len() {
            return Err(format!(
                "gate {gate} not passed ({status}): later results not trusted"
            ));
        }
    }
    Ok(())
}

/// 未标选填一律必填：只有显式 optional 可为空。
pub fn validate_form_fields(fields: &[(&str, Option<&str>, Option<&str>)]) -> Result<(), String> {
    for (name, label, value) in fields {
        let optional = matches!(*label, Some("选填") | Some("optional"));
        let empty = match value {
            Some(v) => v.trim().is_empty(),
            None => true,
        };
        if !optional && empty {
            return Err(format!(
                "field {name} not marked optional and empty: fill it"
            ));
        }
    }
    Ok(())
}

/// 静默失败回执必须含定位结论。
pub fn validate_failure_receipt(localization: Option<&str>) -> Result<(), String> {
    match localization {
        Some(l) if !l.trim().is_empty() => Ok(()),
        _ => Err("silent failure receipt needs failure_localization".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(channel: &str, action: &str, confirm: bool, check: Option<&str>) -> Step {
        Step {
            channel: channel.into(),
            action: action.into(),
            requires_human_confirm: confirm,
            state_check: check.map(|s| s.into()),
        }
    }

    #[test]
    fn legal_dual_channel_plan_passes() {
        let plan = Plan {
            human_confirmed: true,
            steps: vec![
                step("local-tool", "upload-package", false, None),
                step("web-console", "fill-form", false, Some("version matches")),
                step("web-console", "submit-review", true, None),
            ],
        };
        assert!(validate_plan(&plan).is_ok());
    }

    #[test]
    fn external_without_confirm_rejected() {
        let plan = Plan {
            human_confirmed: false,
            steps: vec![step("web-console", "publish", true, None)],
        };
        assert!(validate_plan(&plan).is_err());
        let plan2 = Plan {
            human_confirmed: true,
            steps: vec![step("web-console", "publish", false, None)],
        };
        assert!(validate_plan(&plan2).is_err());
    }

    #[test]
    fn channel_switch_needs_state_check() {
        let plan = Plan {
            human_confirmed: true,
            steps: vec![
                step("local-tool", "upload-package", false, None),
                step("web-console", "fill-form", false, None),
            ],
        };
        assert!(validate_plan(&plan).is_err());
    }

    #[test]
    fn skill_drift_rejected() {
        assert!(validate_skill_sync("1.0", "1.0", "a", "b", false, false).is_err());
        assert!(validate_skill_sync("1.0", "2.0", "a", "b", true, false).is_err());
        assert!(validate_skill_sync("1.0", "2.0", "a", "b", false, true).is_err());
        assert_eq!(
            validate_skill_sync("1.0", "1.0", "a", "a", false, false),
            Ok("skip")
        );
    }

    #[test]
    fn gates_order_enforced() {
        assert!(validate_gates(&[("account", "pass"), ("category-qualification", "pass")]).is_ok());
        assert!(validate_gates(&[("package-version", "pass")]).is_err());
        assert!(
            validate_gates(&[("account", "unknown"), ("category-qualification", "pass")]).is_err()
        );
    }

    #[test]
    fn unmarked_field_must_be_filled() {
        assert!(validate_form_fields(&[("intro", None, None)]).is_err());
        assert!(validate_form_fields(&[("intro", Some("选填"), None)]).is_ok());
        assert!(validate_form_fields(&[("intro", None, Some("x"))]).is_ok());
    }

    #[test]
    fn failure_receipt_needs_localization() {
        assert!(validate_failure_receipt(None).is_err());
        assert!(validate_failure_receipt(Some("unmarked empty field: intro")).is_ok());
    }
}
