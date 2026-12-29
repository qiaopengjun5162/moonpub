//! 规则库消融复测校验（docs/sdd/rule-ablation-retest/spec.md）。
//!
//! 纯校验：复测日、单变量禁用、dry-run 对比口径、删除只建议不自动删、
//! 安全规则豁免。未接 dry-run 执行与规则库存储。

/// 消融对比结果三态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AblationOutcome {
    NoChange,
    Changed,
    Inconclusive,
}

/// 一条规则的复测声明。
#[derive(Debug, Clone)]
pub struct RuleRetest {
    pub rule_id: String,
    /// 加入日期（YYYY-MM-DD，字符串比较即日期序）。
    pub added_on: String,
    /// 复测日，必须晚于 added_on。
    pub retest_on: String,
    /// 安全类规则（AI 标识/人工确认/合规硬拦截）豁免删除建议。
    pub safety_exempt: bool,
}

/// 一次消融实验声明。
#[derive(Debug, Clone)]
pub struct AblationRun {
    /// 本次禁用的规则 id 列表，必须恰好一条（单变量）。
    pub disabled_rule_ids: Vec<String>,
    pub baseline_material: String,
    pub ablation_material: String,
    pub baseline_platform: String,
    pub ablation_platform: String,
    /// 消融只跑 dry-run；true 表示试图真发布，拒绝。
    pub execute_publish: bool,
    pub outcome: AblationOutcome,
    /// 结论是否被当作「无变化」使用。
    pub treated_as_no_change: bool,
    /// 是否声明自动删除，恒拒绝。
    pub auto_delete: bool,
    /// 是否产出删除建议。
    pub suggest_remove: bool,
    /// 对比证据（回执/差异摘要），顺延与删除建议都必须有。
    pub evidence: String,
}

pub fn validate_rule_retest(rule: &RuleRetest) -> Result<(), String> {
    if rule.rule_id.trim().is_empty() {
        return Err("rule_id 为空".into());
    }
    if rule.added_on.trim().is_empty() || rule.retest_on.trim().is_empty() {
        return Err("复测日缺失：added_on/retest_on 必填".into());
    }
    if rule.retest_on <= rule.added_on {
        return Err("复测日必须晚于加入日期".into());
    }
    Ok(())
}

pub fn validate_ablation_run(rule: &RuleRetest, run: &AblationRun) -> Result<(), String> {
    validate_rule_retest(rule)?;
    if run.disabled_rule_ids.len() != 1 {
        return Err("消融一次只禁用一条规则，多条同时禁用不可归因".into());
    }
    if run.disabled_rule_ids[0] != rule.rule_id {
        return Err("禁用规则与复测规则不一致".into());
    }
    if run.baseline_material != run.ablation_material
        || run.baseline_platform != run.ablation_platform
    {
        return Err("基线与消融组素材/平台必须一致，否则结论无效".into());
    }
    if run.execute_publish {
        return Err("消融只跑 dry-run，不得真发布".into());
    }
    if run.auto_delete {
        return Err("删除只建议不自动删，auto_delete 拒绝".into());
    }
    if run.outcome == AblationOutcome::Inconclusive && run.treated_as_no_change {
        return Err("inconclusive 不得当作无变化".into());
    }
    if run.suggest_remove {
        if rule.safety_exempt {
            return Err("安全类规则豁免消融删除建议".into());
        }
        if run.outcome != AblationOutcome::NoChange {
            return Err("只有 no_change 才可建议删除".into());
        }
        if run.evidence.trim().is_empty() {
            return Err("删除建议必须附对比证据".into());
        }
    }
    Ok(())
}

/// 复测通过顺延：必须有证据，且新复测日晚于旧复测日。
pub fn validate_retest_renewal(
    rule: &RuleRetest,
    new_retest_on: &str,
    evidence: &str,
) -> Result<(), String> {
    validate_rule_retest(rule)?;
    if evidence.trim().is_empty() {
        return Err("无证据不得顺延复测日".into());
    }
    if new_retest_on <= rule.retest_on.as_str() {
        return Err("新复测日必须晚于旧复测日".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule() -> RuleRetest {
        RuleRetest {
            rule_id: "cover-ratio-xhs".into(),
            added_on: "2026-06-01".into(),
            retest_on: "2026-12-29".into(),
            safety_exempt: false,
        }
    }

    fn run() -> AblationRun {
        AblationRun {
            disabled_rule_ids: vec!["cover-ratio-xhs".into()],
            baseline_material: "mat-1".into(),
            ablation_material: "mat-1".into(),
            baseline_platform: "xiaohongshu".into(),
            ablation_platform: "xiaohongshu".into(),
            execute_publish: false,
            outcome: AblationOutcome::NoChange,
            treated_as_no_change: true,
            auto_delete: false,
            suggest_remove: true,
            evidence: "dry-run diff empty".into(),
        }
    }

    #[test]
    fn valid_no_change_suggests_remove() {
        assert!(validate_ablation_run(&rule(), &run()).is_ok());
    }

    #[test]
    fn retest_date_must_be_after_added() {
        let mut r = rule();
        r.retest_on = "2026-06-01".into();
        assert!(validate_rule_retest(&r).is_err());
    }

    #[test]
    fn multi_disable_rejected() {
        let mut a = run();
        a.disabled_rule_ids.push("other".into());
        assert!(validate_ablation_run(&rule(), &a).is_err());
    }

    #[test]
    fn mismatched_baseline_rejected() {
        let mut a = run();
        a.ablation_platform = "douyin".into();
        assert!(validate_ablation_run(&rule(), &a).is_err());
    }

    #[test]
    fn execute_and_auto_delete_rejected() {
        let mut a = run();
        a.execute_publish = true;
        assert!(validate_ablation_run(&rule(), &a).is_err());
        let mut b = run();
        b.auto_delete = true;
        assert!(validate_ablation_run(&rule(), &b).is_err());
    }

    #[test]
    fn inconclusive_not_no_change() {
        let mut a = run();
        a.outcome = AblationOutcome::Inconclusive;
        a.suggest_remove = false;
        assert!(validate_ablation_run(&rule(), &a).is_err());
    }

    #[test]
    fn safety_rule_exempt_from_remove_suggestion() {
        let mut r = rule();
        r.safety_exempt = true;
        assert!(validate_ablation_run(&r, &run()).is_err());
    }

    #[test]
    fn renewal_needs_evidence() {
        assert!(validate_retest_renewal(&rule(), "2027-06-01", "").is_err());
        assert!(
            validate_retest_renewal(&rule(), "2027-06-01", "changed: blocked bad cover").is_ok()
        );
    }
}
