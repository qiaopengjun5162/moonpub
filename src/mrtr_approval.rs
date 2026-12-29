//! 真发布确认 MRTR 无状态审批重试校验（docs/sdd/mrtr-approval/spec.md）。
//!
//! 纯校验：服务端以 HMAC 签名发放 request_state，客户端带真人
//! 答案重试原请求；签名、原请求与问题绑定、短过期、单次消费
//! 逐条核对。与批准过期校验串联，未接执行路径。

/// request_state 有效窗上限（秒）：15 分钟。
pub const MAX_STATE_WINDOW_SECS: i64 = 15 * 60;

/// 服务端随 input_required 发放的签名状态。
#[derive(Debug, Clone)]
pub struct RequestState {
    /// 原请求哈希，64 位十六进制。
    pub request_hash: String,
    /// 问题标识，答案必须对应同一问题。
    pub question_id: String,
    /// 一次性随机数，单次消费。
    pub nonce: String,
    /// 发出时刻（Unix 秒，调用方传入）。
    pub issued_at: i64,
    /// 过期时刻（Unix 秒）。
    pub expires_at: i64,
    /// HMAC 签名，64 位十六进制。
    pub signature: String,
}

/// 客户端带答案重试原请求时带回的信息。
#[derive(Debug, Clone)]
pub struct ApprovalRetry {
    /// 是否带回了 request_state。
    pub has_state: bool,
    /// 重试的原请求哈希，须与状态绑定一致。
    pub request_hash: String,
    /// 答案对应的问题标识，须与状态绑定一致。
    pub question_id: String,
    /// 真人答案，空表示未答。
    pub answer: String,
    /// 重试到达时刻（Unix 秒）。
    pub retried_at: i64,
    /// 该 nonce 是否已被消费过（单次消费）。
    pub nonce_consumed: bool,
    /// 是否声明绕过 AI 标识/人工确认/合规硬闸口，恒拒绝。
    pub bypass_hard_gates: bool,
}

fn hex64_ok(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn check_shape(state: &RequestState, retry: &ApprovalRetry, errors: &mut Vec<String>) {
    if retry.bypass_hard_gates {
        errors.push("声明绕过硬闸口，恒拒绝".into());
    }
    if !retry.has_state {
        errors.push("重试未带回 request_state，须重新走 input_required".into());
    }
    if retry.answer.trim().is_empty() {
        errors.push("重试未带真人答案，不得猜测补齐".into());
    }
    if state.question_id.trim().is_empty() || state.nonce.trim().is_empty() {
        errors.push("request_state 问题标识与 nonce 不得为空".into());
    }
    if !hex64_ok(&state.request_hash) || !hex64_ok(&retry.request_hash) {
        errors.push("原请求哈希须为 64 位十六进制".into());
    }
    if !hex64_ok(&state.signature) {
        errors.push("request_state 签名须为 64 位十六进制".into());
    }
}

fn check_binding(
    state: &RequestState,
    retry: &ApprovalRetry,
    expected_signature: &str,
    errors: &mut Vec<String>,
) {
    if !hex64_ok(expected_signature) || state.signature != expected_signature {
        errors.push("request_state 签名不一致，状态被篡改或伪造，拒绝".into());
    }
    if retry.request_hash != state.request_hash {
        errors.push("重试原请求与状态绑定不一致，拒绝".into());
    }
    if retry.question_id != state.question_id {
        errors.push("答案问题标识与状态绑定不一致，答非所问，拒绝".into());
    }
}

fn check_window(state: &RequestState, retry: &ApprovalRetry, errors: &mut Vec<String>) {
    let window = state.expires_at - state.issued_at;
    if window <= 0 {
        errors.push("request_state 有效窗必须为正".into());
    } else if window > MAX_STATE_WINDOW_SECS {
        errors.push("request_state 有效窗超过 15 分钟上限".into());
    }
    if retry.retried_at > state.expires_at {
        errors.push("request_state 已过期，须重新走 input_required".into());
    }
    if retry.nonce_consumed {
        errors.push("nonce 已消费，同一确认不得重放".into());
    }
}

/// 校验带答案的重试是否合法。`expected_signature` 为接线层以
/// 服务端密钥对状态载荷重算的 HMAC 签名。返回全部拒绝原因，
/// 空表示通过。
pub fn audit_retry(
    state: &RequestState,
    retry: &ApprovalRetry,
    expected_signature: &str,
) -> Vec<String> {
    let mut errors = Vec::new();
    check_shape(state, retry, &mut errors);
    check_binding(state, retry, expected_signature, &mut errors);
    check_window(state, retry, &mut errors);
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash() -> String {
        "a".repeat(64)
    }

    fn state() -> RequestState {
        RequestState {
            request_hash: hash(),
            question_id: "confirm-publish".into(),
            nonce: "nonce-1".into(),
            issued_at: 1_000,
            expires_at: 1_000 + 600,
            signature: "b".repeat(64),
        }
    }

    fn retry() -> ApprovalRetry {
        ApprovalRetry {
            has_state: true,
            request_hash: hash(),
            question_id: "confirm-publish".into(),
            answer: "确认发布".into(),
            retried_at: 1_100,
            nonce_consumed: false,
            bypass_hard_gates: false,
        }
    }

    #[test]
    fn valid_retry_passes() {
        assert!(audit_retry(&state(), &retry(), &"b".repeat(64)).is_empty());
    }

    #[test]
    fn missing_state_or_answer_rejected() {
        let mut r = retry();
        r.has_state = false;
        assert!(!audit_retry(&state(), &r, &"b".repeat(64)).is_empty());
        let mut r = retry();
        r.answer = "  ".into();
        assert!(!audit_retry(&state(), &r, &"b".repeat(64)).is_empty());
    }

    #[test]
    fn forged_signature_rejected() {
        assert!(!audit_retry(&state(), &retry(), &"c".repeat(64)).is_empty());
        assert!(!audit_retry(&state(), &retry(), "short").is_empty());
    }

    #[test]
    fn swapped_request_or_question_rejected() {
        let mut r = retry();
        r.request_hash = "d".repeat(64);
        assert!(!audit_retry(&state(), &r, &"b".repeat(64)).is_empty());
        let mut r = retry();
        r.question_id = "other".into();
        assert!(!audit_retry(&state(), &r, &"b".repeat(64)).is_empty());
    }

    #[test]
    fn expired_or_long_window_rejected() {
        let mut r = retry();
        r.retried_at = 2_000;
        assert!(!audit_retry(&state(), &r, &"b".repeat(64)).is_empty());
        let mut s = state();
        s.expires_at = s.issued_at + MAX_STATE_WINDOW_SECS + 1;
        assert!(!audit_retry(&s, &retry(), &"b".repeat(64)).is_empty());
        let mut s = state();
        s.expires_at = s.issued_at;
        assert!(!audit_retry(&s, &retry(), &"b".repeat(64)).is_empty());
    }

    #[test]
    fn replayed_nonce_rejected() {
        let mut r = retry();
        r.nonce_consumed = true;
        assert!(!audit_retry(&state(), &r, &"b".repeat(64)).is_empty());
    }

    #[test]
    fn bad_shape_and_bypass_rejected() {
        let mut s = state();
        s.signature = "xyz".into();
        assert!(!audit_retry(&s, &retry(), &"b".repeat(64)).is_empty());
        let mut r = retry();
        r.bypass_hard_gates = true;
        assert!(!audit_retry(&state(), &r, &"b".repeat(64)).is_empty());
    }

    #[test]
    fn window_at_cap_passes() {
        let mut s = state();
        s.expires_at = s.issued_at + MAX_STATE_WINDOW_SECS;
        let mut r = retry();
        r.retried_at = s.expires_at;
        assert!(audit_retry(&s, &r, &"b".repeat(64)).is_empty());
    }
}
