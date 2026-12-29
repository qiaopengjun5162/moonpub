//! AI 标识逐平台闸门与限流恢复校验
//! （docs/sdd/ai-label-recovery/spec.md）。
//!
//! 纯校验：逐平台规则单独记录、未标识失去推荐须声明接受损失、
//! 限流恢复只有补标识或申诉、账号风险单独标红、回执记流量。
//! 未接 dry-run 闸门与发布后对账执行。

/// 本次发布在某平台的标识决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelDecision {
    /// 已标识。
    Labeled,
    /// 未标识，且用户明确接受失去推荐资格。
    UnlabeledAcceptedLoss,
    /// 未标识，未声明接受任何损失。
    Unlabeled,
    /// 纯人工内容，不适用。
    NotApplicableHuman,
}

/// 一个平台的标识规则与本次决定。
#[derive(Debug, Clone)]
pub struct PlatformLabelRule {
    pub platform: String,
    /// 内容是否为逼真 AI 生成。
    pub realistic_ai: bool,
    /// 该平台未标识是否失去推荐资格（逐平台核官方规则）。
    pub unlabeled_loses_recommendation: bool,
    /// 规则官方来源链接，必须 https。
    pub rule_source: String,
    /// 规则核查日期，不得为空。
    pub rule_checked_on: String,
    pub decision: LabelDecision,
    /// 标识决定是否已经用户确认。
    pub user_confirmed: bool,
}

pub fn validate_label_gate(rules: &[PlatformLabelRule]) -> Result<(), String> {
    if rules.is_empty() {
        return Err("标识闸门无平台规则记录，逐平台说清无从谈起".into());
    }
    for (i, rule) in rules.iter().enumerate() {
        validate_rule_shape(rule)?;
        if rules[..i]
            .iter()
            .any(|r| r.platform.trim().eq_ignore_ascii_case(rule.platform.trim()))
        {
            return Err(format!(
                "平台 {} 规则记录重复，同一平台只能有一条",
                rule.platform
            ));
        }
        validate_rule_decision(rule)?;
    }
    Ok(())
}

fn validate_rule_shape(rule: &PlatformLabelRule) -> Result<(), String> {
    if rule.platform.trim().is_empty() {
        return Err("平台不得为空".into());
    }
    if !rule.rule_source.trim().starts_with("https://") {
        return Err(format!(
            "{} 规则来源必须是 https 官方链接，无来源的规则不算数",
            rule.platform
        ));
    }
    if rule.rule_checked_on.trim().is_empty() {
        return Err(format!("{} 规则核查日期不得为空", rule.platform));
    }
    Ok(())
}

fn validate_rule_decision(rule: &PlatformLabelRule) -> Result<(), String> {
    if rule.realistic_ai && rule.decision == LabelDecision::NotApplicableHuman {
        return Err(format!(
            "{} 逼真 AI 内容不得声明纯人工不适用",
            rule.platform
        ));
    }
    if rule.realistic_ai && !rule.user_confirmed {
        return Err(format!(
            "{} 标识决定未经用户确认，发布前须逐平台说清并留痕",
            rule.platform
        ));
    }
    match rule.decision {
        LabelDecision::Unlabeled if rule.unlabeled_loses_recommendation => Err(format!(
            "{} 未标识将失去推荐资格，未声明接受损失拒绝发布",
            rule.platform
        )),
        LabelDecision::UnlabeledAcceptedLoss if !rule.unlabeled_loses_recommendation => {
            Err(format!(
                "{} 声明接受失去推荐，但该平台规则无此后果，规则记录疑抄错平台",
                rule.platform
            ))
        }
        _ => Ok(()),
    }
}

/// 发布后限流或推荐资格丧失事件。
#[derive(Debug, Clone)]
pub struct ThrottleEvent {
    pub platform: String,
    pub recommendation_lost: bool,
    /// 是否账号级处罚，而非单条内容问题。
    pub account_level: bool,
    /// 同类事件累计重复次数。
    pub repeat_count: u32,
}

/// 限流恢复路径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryPath {
    /// 补标识。
    AddLabel,
    /// 申诉。
    Appeal,
    /// 删帖重发绕过。
    DeleteRepost,
    /// 放着不管。
    Ignore,
}

/// 限流恢复计划。
#[derive(Debug, Clone)]
pub struct RecoveryPlan {
    pub platform: String,
    pub path: RecoveryPath,
    /// 账号风险是否已单独标红。
    pub account_risk_flagged_red: bool,
}

/// 账号级或重复达到两次，账号风险必须标红。
pub fn account_risk_is_red(event: &ThrottleEvent) -> bool {
    event.account_level || event.repeat_count >= 2
}

pub fn validate_recovery(event: &ThrottleEvent, plan: &RecoveryPlan) -> Result<(), String> {
    if !event
        .platform
        .trim()
        .eq_ignore_ascii_case(plan.platform.trim())
    {
        return Err("恢复计划平台与限流事件平台不一致，串平台拒绝".into());
    }
    if event.recommendation_lost
        && !matches!(plan.path, RecoveryPath::AddLabel | RecoveryPath::Appeal)
    {
        return Err("失去推荐资格后恢复只有补标识或申诉两条，删帖重发绕过与不管均拒绝".into());
    }
    if account_risk_is_red(event) && !plan.account_risk_flagged_red {
        return Err("账号级或重复限流，账号风险必须单独标红，不得藏在内容问题里".into());
    }
    Ok(())
}

/// 发布后逐平台流量回执。
#[derive(Debug, Clone)]
pub struct TrafficReceipt {
    pub platform: String,
    pub labeled: bool,
    /// 播放或阅读量，未回填为 None，不得记零冒充。
    pub views: Option<u64>,
    /// 是否仍有推荐资格，未核为 None。
    pub recommendation_eligible: Option<bool>,
    /// 记录时点：发布后小时数。
    pub recorded_after_hours: u32,
}

pub fn validate_traffic_receipts(
    receipts: &[TrafficReceipt],
    expected_platforms: &[String],
) -> Result<(), String> {
    if expected_platforms.is_empty() {
        return Err("无目标平台，回执无从核对".into());
    }
    for platform in expected_platforms {
        let matched: Vec<&TrafficReceipt> = receipts
            .iter()
            .filter(|r| r.platform.trim().eq_ignore_ascii_case(platform.trim()))
            .collect();
        match matched.len() {
            0 => return Err(format!("{platform} 缺流量回执，缺数据是不完整不得宣称完成")),
            1 => validate_receipt_shape(matched[0])?,
            _ => return Err(format!("{platform} 流量回执重复")),
        }
    }
    for receipt in receipts {
        if !expected_platforms
            .iter()
            .any(|p| p.trim().eq_ignore_ascii_case(receipt.platform.trim()))
        {
            return Err(format!(
                "{} 未在目标平台中，回执串平台拒绝",
                receipt.platform
            ));
        }
    }
    Ok(())
}

fn validate_receipt_shape(receipt: &TrafficReceipt) -> Result<(), String> {
    if receipt.views.is_none() || receipt.recommendation_eligible.is_none() {
        return Err(format!(
            "{} 流量或推荐资格未回填，不得记零冒充测过",
            receipt.platform
        ));
    }
    if receipt.recorded_after_hours == 0 {
        return Err(format!(
            "{} 发布瞬间的数据不算流量证据，记录时点须大于零",
            receipt.platform
        ));
    }
    Ok(())
}

/// 「标识伤流量」一类对照结论的样本声明。
#[derive(Debug, Clone)]
pub struct TrafficClaim {
    pub labeled_samples: usize,
    pub unlabeled_samples: usize,
    pub min_samples: usize,
    pub claims_label_hurts: bool,
}

pub fn validate_traffic_claim(claim: &TrafficClaim) -> Result<(), String> {
    if claim.min_samples == 0 {
        return Err("对照样本下限不得为零".into());
    }
    if claim.claims_label_hurts
        && (claim.labeled_samples < claim.min_samples
            || claim.unlabeled_samples < claim.min_samples)
    {
        return Err("标识组与未标识组样本未达下限，不得下标识伤流量结论".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(platform: &str, decision: LabelDecision) -> PlatformLabelRule {
        PlatformLabelRule {
            platform: platform.into(),
            realistic_ai: true,
            unlabeled_loses_recommendation: true,
            rule_source: "https://about.fb.com/news/example".into(),
            rule_checked_on: "2026-12-29".into(),
            decision,
            user_confirmed: true,
        }
    }

    #[test]
    fn labeled_and_accepted_loss_pass() {
        let rules = vec![
            rule("instagram", LabelDecision::Labeled),
            rule("facebook", LabelDecision::UnlabeledAcceptedLoss),
        ];
        assert!(validate_label_gate(&rules).is_ok());
    }

    #[test]
    fn unlabeled_losing_recommendation_rejected() {
        let rules = vec![rule("instagram", LabelDecision::Unlabeled)];
        assert!(validate_label_gate(&rules).is_err());
        let mut relaxed = rule("wechat", LabelDecision::Unlabeled);
        relaxed.unlabeled_loses_recommendation = false;
        assert!(validate_label_gate(&[relaxed]).is_ok());
    }

    #[test]
    fn unconfirmed_and_human_claim_rejected() {
        let mut r = rule("instagram", LabelDecision::Labeled);
        r.user_confirmed = false;
        assert!(validate_label_gate(&[r]).is_err());
        let r = rule("instagram", LabelDecision::NotApplicableHuman);
        assert!(validate_label_gate(&[r]).is_err());
    }

    #[test]
    fn rule_shape_and_duplicate_rejected() {
        assert!(validate_label_gate(&[]).is_err());
        let mut r = rule("instagram", LabelDecision::Labeled);
        r.rule_source = "http://example.com".into();
        assert!(validate_label_gate(&[r]).is_err());
        let rules = vec![
            rule("instagram", LabelDecision::Labeled),
            rule("Instagram", LabelDecision::Labeled),
        ];
        assert!(validate_label_gate(&rules).is_err());
        let mut r = rule("wechat", LabelDecision::UnlabeledAcceptedLoss);
        r.unlabeled_loses_recommendation = false;
        assert!(validate_label_gate(&[r]).is_err());
    }

    fn event() -> ThrottleEvent {
        ThrottleEvent {
            platform: "instagram".into(),
            recommendation_lost: true,
            account_level: false,
            repeat_count: 1,
        }
    }

    fn plan(path: RecoveryPath) -> RecoveryPlan {
        RecoveryPlan {
            platform: "instagram".into(),
            path,
            account_risk_flagged_red: false,
        }
    }

    #[test]
    fn recovery_only_add_label_or_appeal() {
        assert!(validate_recovery(&event(), &plan(RecoveryPath::AddLabel)).is_ok());
        assert!(validate_recovery(&event(), &plan(RecoveryPath::Appeal)).is_ok());
        assert!(validate_recovery(&event(), &plan(RecoveryPath::DeleteRepost)).is_err());
        assert!(validate_recovery(&event(), &plan(RecoveryPath::Ignore)).is_err());
        let mut p = plan(RecoveryPath::AddLabel);
        p.platform = "facebook".into();
        assert!(validate_recovery(&event(), &p).is_err());
    }

    #[test]
    fn account_risk_must_flag_red() {
        let mut e = event();
        e.account_level = true;
        assert!(account_risk_is_red(&e));
        assert!(validate_recovery(&e, &plan(RecoveryPath::Appeal)).is_err());
        let mut p = plan(RecoveryPath::Appeal);
        p.account_risk_flagged_red = true;
        assert!(validate_recovery(&e, &p).is_ok());
        let mut e = event();
        e.repeat_count = 2;
        assert!(validate_recovery(&e, &plan(RecoveryPath::AddLabel)).is_err());
    }

    fn receipt(platform: &str) -> TrafficReceipt {
        TrafficReceipt {
            platform: platform.into(),
            labeled: true,
            views: Some(1200),
            recommendation_eligible: Some(true),
            recorded_after_hours: 24,
        }
    }

    #[test]
    fn traffic_receipts_complete_pass() {
        let expected = vec!["instagram".to_string(), "facebook".to_string()];
        let receipts = vec![receipt("instagram"), receipt("facebook")];
        assert!(validate_traffic_receipts(&receipts, &expected).is_ok());
    }

    #[test]
    fn traffic_receipt_gaps_rejected() {
        let expected = vec!["instagram".to_string(), "facebook".to_string()];
        assert!(validate_traffic_receipts(&[receipt("instagram")], &expected).is_err());
        let mut r = receipt("facebook");
        r.views = None;
        assert!(validate_traffic_receipts(&[receipt("instagram"), r], &expected).is_err());
        let mut r = receipt("facebook");
        r.recorded_after_hours = 0;
        assert!(validate_traffic_receipts(&[receipt("instagram"), r], &expected).is_err());
        let receipts = vec![receipt("instagram"), receipt("facebook"), receipt("wechat")];
        assert!(validate_traffic_receipts(&receipts, &expected).is_err());
    }

    #[test]
    fn traffic_claim_needs_samples() {
        let claim = TrafficClaim {
            labeled_samples: 3,
            unlabeled_samples: 1,
            min_samples: 3,
            claims_label_hurts: true,
        };
        assert!(validate_traffic_claim(&claim).is_err());
        let claim = TrafficClaim {
            unlabeled_samples: 3,
            ..claim
        };
        assert!(validate_traffic_claim(&claim).is_ok());
    }
}
