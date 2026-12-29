//! 局部返工计划校验（吸收 Dent AI 剪辑形状）。
//!
//! 只借交互形状：只重做出错片段、圈选加指令、style skill 存偏好、
//! 已确认片段受保护、硬闸口不豁免。动态转述未核验上游效果，
//! 不复制其代码与素材。本模块只做纯校验，未接流水线执行。

use std::collections::BTreeSet;

/// 片段种类词表（MoonPub 自编码）。
pub const SEGMENT_KINDS: [&str; 6] = ["title", "body", "card", "cover", "music", "caption"];

/// 唯一合法的重跑范围：只重做目标片段。
pub const RERUN_SEGMENT_ONLY: &str = "segment_only";

/// 一段可独立返工的素材片段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub id: String,
    pub kind: String,
    pub confirmed: bool,
}

/// 具名 style skill：视觉与语气偏好存一处，返工引用它。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleSkill {
    pub id: String,
    pub visual: String,
    pub tone: String,
    pub version: u32,
}

/// 一次局部返工计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReworkPlan {
    pub segments: Vec<Segment>,
    pub target_ids: Vec<String>,
    pub instruction: String,
    pub style_skill_id: String,
    pub rerun_scope: String,
    /// 改已确认片段时的解锁理由；不改已确认片段时可为空。
    pub unlock_reason: String,
    /// 是否声明非目标的已确认片段原样保留。
    pub preserve_confirmed: bool,
    pub requires_dry_run: bool,
    pub requires_human_confirm: bool,
}

fn check_segments(plan: &ReworkPlan, errors: &mut Vec<String>) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    if plan.segments.is_empty() {
        errors.push("片段表为空，无可返工对象".to_string());
    }
    for seg in &plan.segments {
        if seg.id.trim().is_empty() {
            errors.push("片段 id 为空".to_string());
        } else if !ids.insert(seg.id.clone()) {
            errors.push(format!("片段 id 重复: {}", seg.id));
        }
        if !SEGMENT_KINDS.contains(&seg.kind.as_str()) {
            errors.push(format!("片段 {} 种类不在词表: {}", seg.id, seg.kind));
        }
    }
    ids
}

fn check_targets(plan: &ReworkPlan, ids: &BTreeSet<String>, errors: &mut Vec<String>) {
    if plan.target_ids.is_empty() {
        errors.push("返工目标为空，无指令不许动".to_string());
    }
    let mut seen = BTreeSet::new();
    for target in &plan.target_ids {
        if !seen.insert(target.clone()) {
            errors.push(format!("返工目标重复: {target}"));
        }
        if !ids.contains(target) {
            errors.push(format!("返工目标不存在: {target}"));
        }
    }
    if !ids.is_empty() && seen.len() >= ids.len() && seen.iter().all(|t| ids.contains(t)) {
        errors.push("目标覆盖全部片段，这是全量重做，不得伪装成局部返工".to_string());
    }
}

fn check_confirmed(plan: &ReworkPlan, errors: &mut Vec<String>) {
    let targets: BTreeSet<&str> = plan.target_ids.iter().map(String::as_str).collect();
    let touches_confirmed = plan
        .segments
        .iter()
        .any(|s| s.confirmed && targets.contains(s.id.as_str()));
    if touches_confirmed && plan.unlock_reason.trim().is_empty() {
        errors.push("改已确认片段须附解锁理由".to_string());
    }
    let has_preserved = plan
        .segments
        .iter()
        .any(|s| s.confirmed && !targets.contains(s.id.as_str()));
    if has_preserved && !plan.preserve_confirmed {
        errors.push("须声明非目标的已确认片段原样保留".to_string());
    }
}

fn check_style_and_gates(plan: &ReworkPlan, style: Option<&StyleSkill>, errors: &mut Vec<String>) {
    if plan.instruction.trim().is_empty() {
        errors.push("修改指令为空".to_string());
    }
    if plan.rerun_scope != RERUN_SEGMENT_ONLY {
        errors.push(format!(
            "重跑范围必须是 {RERUN_SEGMENT_ONLY}，实际: {}",
            plan.rerun_scope
        ));
    }
    match style {
        None => errors.push(format!("style skill 不存在: {}", plan.style_skill_id)),
        Some(skill) => {
            if skill.id != plan.style_skill_id {
                errors.push("style skill id 与计划引用不一致".to_string());
            }
            if skill.visual.trim().is_empty() || skill.tone.trim().is_empty() {
                errors.push("style skill 视觉与语气偏好不得为空".to_string());
            }
            if skill.version == 0 {
                errors.push("style skill 版本须从 1 起".to_string());
            }
        }
    }
    if !plan.requires_dry_run {
        errors.push("局部返工后仍须 dry-run 预演".to_string());
    }
    if !plan.requires_human_confirm {
        errors.push("局部返工后仍须人工确认".to_string());
    }
}

/// 校验局部返工计划，返回逐条错误；空 Vec 表示通过。
pub fn validate_rework_plan(plan: &ReworkPlan, style: Option<&StyleSkill>) -> Vec<String> {
    let mut errors = Vec::new();
    let ids = check_segments(plan, &mut errors);
    check_targets(plan, &ids, &mut errors);
    check_confirmed(plan, &mut errors);
    check_style_and_gates(plan, style, &mut errors);
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill() -> StyleSkill {
        StyleSkill {
            id: "xunyue-style".to_string(),
            visual: "大字少字、明亮".to_string(),
            tone: "说人话".to_string(),
            version: 1,
        }
    }

    fn plan() -> ReworkPlan {
        ReworkPlan {
            segments: vec![
                Segment {
                    id: "title".to_string(),
                    kind: "title".to_string(),
                    confirmed: true,
                },
                Segment {
                    id: "card-2".to_string(),
                    kind: "card".to_string(),
                    confirmed: false,
                },
                Segment {
                    id: "music".to_string(),
                    kind: "music".to_string(),
                    confirmed: true,
                },
            ],
            target_ids: vec!["card-2".to_string()],
            instruction: "第二张卡字太多，拆成两张".to_string(),
            style_skill_id: "xunyue-style".to_string(),
            rerun_scope: RERUN_SEGMENT_ONLY.to_string(),
            unlock_reason: String::new(),
            preserve_confirmed: true,
            requires_dry_run: true,
            requires_human_confirm: true,
        }
    }

    #[test]
    fn valid_plan_passes() {
        assert!(validate_rework_plan(&plan(), Some(&skill())).is_empty());
    }

    #[test]
    fn full_rerun_disguised_is_rejected() {
        let mut p = plan();
        p.target_ids = vec!["title".into(), "card-2".into(), "music".into()];
        p.unlock_reason = "全改".into();
        let errors = validate_rework_plan(&p, Some(&skill()));
        assert!(errors.iter().any(|e| e.contains("全量重做")));
    }

    #[test]
    fn empty_or_unknown_target_rejected() {
        let mut p = plan();
        p.target_ids = Vec::new();
        assert!(!validate_rework_plan(&p, Some(&skill())).is_empty());
        p.target_ids = vec!["nope".into()];
        let errors = validate_rework_plan(&p, Some(&skill()));
        assert!(errors.iter().any(|e| e.contains("不存在")));
    }

    #[test]
    fn confirmed_target_needs_unlock_reason() {
        let mut p = plan();
        p.target_ids = vec!["title".into()];
        let errors = validate_rework_plan(&p, Some(&skill()));
        assert!(errors.iter().any(|e| e.contains("解锁理由")));
        p.unlock_reason = "标题有错别字".into();
        assert!(validate_rework_plan(&p, Some(&skill())).is_empty());
    }

    #[test]
    fn preserve_confirmed_must_be_declared() {
        let mut p = plan();
        p.preserve_confirmed = false;
        let errors = validate_rework_plan(&p, Some(&skill()));
        assert!(errors.iter().any(|e| e.contains("原样保留")));
    }

    #[test]
    fn style_skill_missing_or_empty_rejected() {
        assert!(!validate_rework_plan(&plan(), None).is_empty());
        let mut s = skill();
        s.tone = "  ".into();
        assert!(!validate_rework_plan(&plan(), Some(&s)).is_empty());
    }

    #[test]
    fn gates_and_scope_not_waived() {
        let mut p = plan();
        p.rerun_scope = "full_pipeline".into();
        p.requires_dry_run = false;
        p.requires_human_confirm = false;
        let errors = validate_rework_plan(&p, Some(&skill()));
        assert_eq!(errors.len(), 3);
    }

    #[test]
    fn duplicate_and_bad_kind_rejected() {
        let mut p = plan();
        p.segments.push(Segment {
            id: "card-2".into(),
            kind: "video".into(),
            confirmed: false,
        });
        let errors = validate_rework_plan(&p, Some(&skill()));
        assert!(errors.iter().any(|e| e.contains("重复")));
        assert!(errors.iter().any(|e| e.contains("词表")));
    }
}
