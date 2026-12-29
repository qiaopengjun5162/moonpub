//! 发布确认批准过期作废校验（docs/sdd/approval-expiry/spec.md）。
//!
//! 纯校验：确认绑定当前轮次与已批准参数哈希，过期、取消后、
//! 参数变更后的批准回调作废，批准单次使用。未接发布执行路径。

/// 批准有效窗上限（秒）：24 小时。
pub const MAX_WINDOW_SECS: i64 = 24 * 60 * 60;

/// 一轮真人发布确认的声明。
#[derive(Debug, Clone)]
pub struct ConfirmationRound {
    /// 轮次号，单调递增。
    pub round_id: u64,
    /// 已批准参数哈希，64 位十六进制。
    pub params_hash: String,
    /// 确认发出时刻（Unix 秒，调用方传入）。
    pub issued_at: i64,
    /// 批准过期时刻（Unix 秒）。
    pub expires_at: i64,
    /// 本轮是否已被取消。
    pub cancelled: bool,
    /// 是否声明绕过 AI 标识/人工确认/合规硬闸口，恒拒绝。
    pub bypass_hard_gates: bool,
}

/// 一次批准回调带回的绑定信息。
#[derive(Debug, Clone)]
pub struct ApprovalCallback {
    /// 回调声称批准的轮次号。
    pub round_id: u64,
    /// 回调声称批准的参数哈希。
    pub params_hash: String,
    /// 回调到达时刻（Unix 秒）。
    pub approved_at: i64,
    /// 该批准是否已被消费过（单次使用）。
    pub already_consumed: bool,
}

fn hash_shape_ok(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 校验批准回调对当前轮是否仍有效；执行时刻一并核过期。
/// 返回全部拒绝原因，空表示通过。
pub fn audit_approval(
    round: &ConfirmationRound,
    callback: &ApprovalCallback,
    execute_at: i64,
) -> Vec<String> {
    let mut errors = Vec::new();
    if round.bypass_hard_gates {
        errors.push("声明绕过硬闸口，恒拒绝".into());
    }
    if !hash_shape_ok(&round.params_hash) || !hash_shape_ok(&callback.params_hash) {
        errors.push("参数哈希须为 64 位十六进制".into());
    }
    let window = round.expires_at - round.issued_at;
    if window <= 0 {
        errors.push("批准有效窗必须为正".into());
    } else if window > MAX_WINDOW_SECS {
        errors.push("批准有效窗超过 24 小时上限".into());
    }
    if callback.round_id < round.round_id {
        errors.push("旧轮批准回调作废，不得串轮放行".into());
    } else if callback.round_id > round.round_id {
        errors.push("未来轮批准回调作废".into());
    }
    if callback.params_hash != round.params_hash {
        errors.push("参数哈希不一致，批准后参数已变更，须开新轮".into());
    }
    if round.cancelled {
        errors.push("本轮已取消，批准作废".into());
    }
    if callback.approved_at > round.expires_at {
        errors.push("批准回调已过期，作废".into());
    }
    if execute_at > round.expires_at {
        errors.push("执行时刻已过批准有效期，作废".into());
    }
    if callback.already_consumed {
        errors.push("批准已被消费，重放拒绝".into());
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash() -> String {
        "a".repeat(64)
    }

    fn round() -> ConfirmationRound {
        ConfirmationRound {
            round_id: 3,
            params_hash: hash(),
            issued_at: 1_000,
            expires_at: 1_000 + 3_600,
            cancelled: false,
            bypass_hard_gates: false,
        }
    }

    fn callback() -> ApprovalCallback {
        ApprovalCallback {
            round_id: 3,
            params_hash: hash(),
            approved_at: 1_600,
            already_consumed: false,
        }
    }

    #[test]
    fn current_round_valid_approval_passes() {
        assert!(audit_approval(&round(), &callback(), 2_000).is_empty());
    }

    #[test]
    fn stale_and_future_round_rejected() {
        let mut cb = callback();
        cb.round_id = 2;
        assert!(!audit_approval(&round(), &cb, 2_000).is_empty());
        cb.round_id = 4;
        assert!(!audit_approval(&round(), &cb, 2_000).is_empty());
    }

    #[test]
    fn params_change_rejected() {
        let mut cb = callback();
        cb.params_hash = "b".repeat(64);
        assert!(!audit_approval(&round(), &cb, 2_000).is_empty());
    }

    #[test]
    fn expired_callback_and_execution_rejected() {
        let mut cb = callback();
        cb.approved_at = 1_000 + 3_601;
        assert!(!audit_approval(&round(), &cb, 2_000).is_empty());
        assert!(!audit_approval(&round(), &callback(), 1_000 + 3_601).is_empty());
    }

    #[test]
    fn cancelled_round_rejected() {
        let mut r = round();
        r.cancelled = true;
        assert!(!audit_approval(&r, &callback(), 2_000).is_empty());
    }

    #[test]
    fn replay_rejected() {
        let mut cb = callback();
        cb.already_consumed = true;
        assert!(!audit_approval(&round(), &cb, 2_000).is_empty());
    }

    #[test]
    fn window_and_hash_shape_rejected() {
        let mut r = round();
        r.expires_at = r.issued_at;
        assert!(!audit_approval(&r, &callback(), 2_000).is_empty());
        r.expires_at = r.issued_at + MAX_WINDOW_SECS + 1;
        assert!(!audit_approval(&r, &callback(), 2_000).is_empty());
        r = round();
        r.params_hash = "xyz".into();
        assert!(!audit_approval(&r, &callback(), 2_000).is_empty());
    }

    #[test]
    fn bypass_hard_gates_rejected() {
        let mut r = round();
        r.bypass_hard_gates = true;
        assert!(!audit_approval(&r, &callback(), 2_000).is_empty());
    }
}
