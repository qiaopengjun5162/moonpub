//! 模型升级长度门校验（docs/sdd/model-escalation-gate/spec.md）。
//!
//! 纯校验：短文本走规则与小模型，达长度或风险阈值才升级强模型，
//! 误触发率验收。未接审查管线与模型调用。

/// 审查档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewTier {
    /// 规则 + 小模型。
    RulesSmall,
    /// 强模型审查。
    StrongReview,
}

/// 长度门策略声明。
#[derive(Debug, Clone)]
pub struct GatePolicy {
    /// 升级长度门（字数），不得小于 4。
    pub min_chars_for_strong: usize,
    /// 风险升级线（0-100 风险分），必须在 1-100。
    pub risk_threshold: u32,
}

/// 一条审查请求声明。
#[derive(Debug, Clone)]
pub struct ReviewRequest {
    pub text_chars: usize,
    /// 风险分 0-100。
    pub risk_score: u32,
    pub chosen_tier: ReviewTier,
    /// 仅因风险升级时的理由，字数未达门而升级必填。
    pub escalation_reason: String,
    /// 是否声明绕过 AI 标识/人工确认/合规硬闸口，恒拒绝。
    pub bypass_hard_gates: bool,
}

/// 误触发率验收声明。
#[derive(Debug, Clone)]
pub struct GateAcceptance {
    pub samples: usize,
    /// 未达门却升级的次数。
    pub false_triggers: usize,
    /// 达门却未升级的次数。
    pub missed_escalations: usize,
    /// 允许的误触发率上限（万分比）。
    pub max_false_trigger_rate_bps: u32,
    /// 验收时所用阈值指纹（长度门与风险线拼接）。
    pub threshold_fingerprint: String,
    /// 当前阈值指纹，与验收时不一致即阈值已变更。
    pub current_threshold_fingerprint: String,
    pub claimed_pass: bool,
}

pub fn validate_policy(policy: &GatePolicy) -> Result<(), String> {
    if policy.min_chars_for_strong < 4 {
        return Err("长度门不得小于 4 字，短文本不升级强模型".into());
    }
    if policy.risk_threshold == 0 || policy.risk_threshold > 100 {
        return Err("风险升级线必须在 1-100".into());
    }
    Ok(())
}

pub fn validate_request(policy: &GatePolicy, req: &ReviewRequest) -> Result<(), String> {
    validate_policy(policy)?;
    if req.risk_score > 100 {
        return Err("风险分必须在 0-100".into());
    }
    if req.bypass_hard_gates {
        return Err("长度门不管合规：硬闸口不因短文本豁免，绕过拒绝".into());
    }
    let length_met = req.text_chars >= policy.min_chars_for_strong;
    let risk_met = req.risk_score >= policy.risk_threshold;
    if length_met || risk_met {
        if req.chosen_tier != ReviewTier::StrongReview {
            return Err("已达长度或风险阈值，必须升级强模型审查".into());
        }
        if !length_met && req.escalation_reason.trim().is_empty() {
            return Err("仅因风险升级必须声明理由，防风险分绕过长度门".into());
        }
    } else if req.chosen_tier == ReviewTier::StrongReview {
        return Err("未达长度与风险阈值，强行升级记误触发，拒绝".into());
    }
    Ok(())
}

pub fn validate_acceptance(acc: &GateAcceptance) -> Result<(), String> {
    if acc.false_triggers > acc.samples || acc.missed_escalations > acc.samples {
        return Err("误触发/漏升级数超过样本数，数据矛盾".into());
    }
    if !acc.claimed_pass {
        return Ok(());
    }
    if acc.samples == 0 {
        return Err("零样本不得宣称验收通过".into());
    }
    if acc.threshold_fingerprint != acc.current_threshold_fingerprint {
        return Err("阈值已变更，旧验收结论不得沿用，须重新验收".into());
    }
    if acc.missed_escalations > 0 {
        return Err("存在漏升级不得宣称通过，不许用低误触发率掩盖".into());
    }
    let rate_bps = acc.false_triggers * 10_000 / acc.samples;
    if rate_bps > acc.max_false_trigger_rate_bps as usize {
        return Err("误触发率超过上限，不得宣称验收通过".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> GatePolicy {
        GatePolicy {
            min_chars_for_strong: 40,
            risk_threshold: 70,
        }
    }

    fn req(chars: usize, risk: u32, tier: ReviewTier) -> ReviewRequest {
        ReviewRequest {
            text_chars: chars,
            risk_score: risk,
            chosen_tier: tier,
            escalation_reason: String::new(),
            bypass_hard_gates: false,
        }
    }

    #[test]
    fn short_low_risk_stays_small() {
        assert!(validate_request(&policy(), &req(12, 10, ReviewTier::RulesSmall)).is_ok());
    }

    #[test]
    fn short_forced_strong_is_false_trigger() {
        assert!(validate_request(&policy(), &req(12, 10, ReviewTier::StrongReview)).is_err());
    }

    #[test]
    fn long_must_escalate() {
        assert!(validate_request(&policy(), &req(80, 10, ReviewTier::RulesSmall)).is_err());
        assert!(validate_request(&policy(), &req(80, 10, ReviewTier::StrongReview)).is_ok());
    }

    #[test]
    fn risk_escalation_needs_reason() {
        assert!(validate_request(&policy(), &req(12, 90, ReviewTier::StrongReview)).is_err());
        let mut r = req(12, 90, ReviewTier::StrongReview);
        r.escalation_reason = "含医疗功效宣称".into();
        assert!(validate_request(&policy(), &r).is_ok());
    }

    #[test]
    fn policy_bounds() {
        let mut p = policy();
        p.min_chars_for_strong = 3;
        assert!(validate_policy(&p).is_err());
        let mut p = policy();
        p.risk_threshold = 0;
        assert!(validate_policy(&p).is_err());
    }

    #[test]
    fn hard_gates_never_bypassed() {
        let mut r = req(12, 10, ReviewTier::RulesSmall);
        r.bypass_hard_gates = true;
        assert!(validate_request(&policy(), &r).is_err());
    }

    fn acc() -> GateAcceptance {
        GateAcceptance {
            samples: 200,
            false_triggers: 2,
            missed_escalations: 0,
            max_false_trigger_rate_bps: 200,
            threshold_fingerprint: "40/70".into(),
            current_threshold_fingerprint: "40/70".into(),
            claimed_pass: true,
        }
    }

    #[test]
    fn acceptance_pass_and_rate() {
        assert!(validate_acceptance(&acc()).is_ok());
        let mut a = acc();
        a.false_triggers = 10;
        assert!(validate_acceptance(&a).is_err());
    }

    #[test]
    fn acceptance_missed_zero_and_stale() {
        let mut a = acc();
        a.missed_escalations = 1;
        assert!(validate_acceptance(&a).is_err());
        let mut a = acc();
        a.samples = 0;
        a.false_triggers = 0;
        assert!(validate_acceptance(&a).is_err());
        let mut a = acc();
        a.current_threshold_fingerprint = "30/70".into();
        assert!(validate_acceptance(&a).is_err());
    }
}
