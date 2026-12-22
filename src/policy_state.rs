//! 策略/规则生效状态机（吸收 factseal `policystate.rs`，纯函数零 IO）。
//!
//! 状态只能按 `draft → proven → active → retired` 单向迁移：跳过证明直接生效、
//! 退役后复生等非法迁移一律拒绝；进入 `proven` / `active` 必须带证明（fail-closed）。
//! 「生效」另有独立的三层门禁：状态为 `active` ∧ 证明引用非空 ∧ 与回执绑定，
//! 缺任一层都判未生效。

use std::fmt;

use serde::{Deserialize, Serialize};

/// 策略/规则版本状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyStatus {
    /// 草稿。
    Draft,
    /// 有证明。
    Proven,
    /// 已生效。
    Active,
    /// 已退役。
    Retired,
}

impl PolicyStatus {
    /// 状态字符串（与持久化 JSON 一致）。
    pub fn as_str(self) -> &'static str {
        match self {
            PolicyStatus::Draft => "draft",
            PolicyStatus::Proven => "proven",
            PolicyStatus::Active => "active",
            PolicyStatus::Retired => "retired",
        }
    }
}

/// 状态迁移事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyEvent {
    /// 完成证明。
    Prove,
    /// 发布生效。
    Activate,
    /// 退役。
    Retire,
}

impl PolicyEvent {
    /// 事件字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            PolicyEvent::Prove => "prove",
            PolicyEvent::Activate => "activate",
            PolicyEvent::Retire => "retire",
        }
    }
}

/// 迁移失败原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionError {
    /// 非法状态迁移（例如退役后复生、已生效再次证明）。
    InvalidTransition {
        /// 迁移前状态。
        from: PolicyStatus,
        /// 请求的事件。
        event: PolicyEvent,
    },
    /// 缺少证明（fail-closed）。
    MissingProof {
        /// 迁移前状态。
        from: PolicyStatus,
        /// 请求的事件。
        event: PolicyEvent,
    },
}

impl fmt::Display for TransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransitionError::MissingProof { from, event } => write!(
                f,
                "缺少证明：不能从 {} 通过 {} 迁移（草稿必须先完成 proven 才能生效）",
                from.as_str(),
                event.as_str()
            ),
            TransitionError::InvalidTransition { from, event } => write!(
                f,
                "非法状态迁移：{} 不能通过 {} 迁移（须按 draft → proven → active → retired 顺序，退役后不可复生）",
                from.as_str(),
                event.as_str()
            ),
        }
    }
}

impl std::error::Error for TransitionError {}

/// 纯状态迁移：进入 `proven` / `active` 需 `has_proof=true`，否则 `MissingProof`。
///
/// 从 `draft` 直接 `activate` 跳过证明环节，按 `MissingProof` 拒绝并提示缺证明。
pub fn transition(
    from: PolicyStatus,
    event: PolicyEvent,
    has_proof: bool,
) -> Result<PolicyStatus, TransitionError> {
    use PolicyEvent::*;
    use PolicyStatus::*;
    match (from, event) {
        (Draft, Prove) if has_proof => Ok(Proven),
        (Draft, Prove) | (Draft, Activate) | (Proven, Activate) if !has_proof => {
            Err(TransitionError::MissingProof { from, event })
        }
        (Draft, Activate) => Err(TransitionError::MissingProof { from, event }),
        (Proven, Activate) => Ok(Active),
        (Active, Retire) => Ok(Retired),
        _ => Err(TransitionError::InvalidTransition { from, event }),
    }
}

/// 激活三层门禁失败原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationError {
    /// 状态不是 `proven`。
    NotProven,
    /// 缺证明引用（`None` 或空白字符串）。
    MissingProofRef,
    /// 证明回执未绑定当前版本（stale）。
    ReceiptStale,
}

impl fmt::Display for ActivationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActivationError::NotProven => write!(f, "状态不是 proven，不能激活"),
            ActivationError::MissingProofRef => write!(f, "缺少证明引用，不能激活"),
            ActivationError::ReceiptStale => write!(f, "证明回执未绑定当前版本，不能激活"),
        }
    }
}

impl std::error::Error for ActivationError {}

/// 激活三层门禁：状态 = `proven` ∧ 证明引用非空 ∧ 与回执绑定 → `active`。
pub fn gate_active(
    status: PolicyStatus,
    proof_ref: Option<&str>,
    receipt_bound: bool,
) -> Result<PolicyStatus, ActivationError> {
    if status != PolicyStatus::Proven {
        return Err(ActivationError::NotProven);
    }
    if proof_ref.map(str::trim).unwrap_or("").is_empty() {
        return Err(ActivationError::MissingProofRef);
    }
    if !receipt_bound {
        return Err(ActivationError::ReceiptStale);
    }
    Ok(PolicyStatus::Active)
}

/// 规则是否真的生效：状态为 `active` ∧ 证明引用非空 ∧ 与回执绑定，缺少任一层都不算。
pub fn is_effective(status: PolicyStatus, proof_ref: Option<&str>, receipt_bound: bool) -> bool {
    status == PolicyStatus::Active
        && proof_ref.is_some_and(|value| !value.trim().is_empty())
        && receipt_bound
}

/// 一条规则/策略的状态记录（可序列化，供调用方落盘或输出）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PolicyRecord {
    /// 当前状态。
    pub status: PolicyStatus,
    /// 证明引用（例如某个测试/门禁标识）。
    pub proof_ref: Option<String>,
    /// 证明回执是否已绑定当前版本。
    pub receipt_bound: bool,
}

impl Default for PolicyRecord {
    fn default() -> Self {
        PolicyRecord {
            status: PolicyStatus::Draft,
            proof_ref: None,
            receipt_bound: false,
        }
    }
}

impl PolicyRecord {
    /// 新建草稿记录。
    pub fn new() -> Self {
        PolicyRecord::default()
    }

    /// 应用一次迁移并记录新状态；迁移失败时状态保持不变。
    pub fn apply(
        &mut self,
        event: PolicyEvent,
        has_proof: bool,
    ) -> Result<PolicyStatus, TransitionError> {
        let next = transition(self.status, event, has_proof)?;
        self.status = next;
        Ok(next)
    }

    /// 按三层门禁判断本记录是否生效。
    pub fn is_effective(&self) -> bool {
        is_effective(self.status, self.proof_ref.as_deref(), self.receipt_bound)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn legal_sequence_is_accepted_and_recorded() {
        let mut record = PolicyRecord::new();
        assert_eq!(record.status, PolicyStatus::Draft);
        assert_eq!(
            record.apply(PolicyEvent::Prove, true).unwrap(),
            PolicyStatus::Proven
        );
        assert_eq!(record.status, PolicyStatus::Proven);
        assert_eq!(
            record.apply(PolicyEvent::Activate, true).unwrap(),
            PolicyStatus::Active
        );
        assert_eq!(record.status, PolicyStatus::Active);
        assert_eq!(
            record.apply(PolicyEvent::Retire, false).unwrap(),
            PolicyStatus::Retired
        );
        assert_eq!(record.status, PolicyStatus::Retired);

        let json = serde_json::to_string(&record).unwrap();
        assert!(json.contains("\"status\":\"retired\""), "{json}");
        let parsed: PolicyRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, record);
    }

    #[test]
    fn draft_to_active_is_rejected_with_missing_proof_hint() {
        let err = transition(PolicyStatus::Draft, PolicyEvent::Activate, true).unwrap_err();
        assert_eq!(
            err,
            TransitionError::MissingProof {
                from: PolicyStatus::Draft,
                event: PolicyEvent::Activate,
            }
        );
        assert!(err.to_string().contains("缺少证明"), "{err}");

        assert!(matches!(
            transition(PolicyStatus::Draft, PolicyEvent::Prove, false),
            Err(TransitionError::MissingProof { .. })
        ));
        assert!(matches!(
            transition(PolicyStatus::Proven, PolicyEvent::Activate, false),
            Err(TransitionError::MissingProof { .. })
        ));
    }

    #[test]
    fn illegal_transitions_are_rejected_without_mutating_record() {
        for (from, event) in [
            (PolicyStatus::Retired, PolicyEvent::Activate),
            (PolicyStatus::Retired, PolicyEvent::Prove),
            (PolicyStatus::Retired, PolicyEvent::Retire),
            (PolicyStatus::Active, PolicyEvent::Prove),
            (PolicyStatus::Active, PolicyEvent::Activate),
            (PolicyStatus::Proven, PolicyEvent::Prove),
            (PolicyStatus::Draft, PolicyEvent::Retire),
        ] {
            let err = transition(from, event, true).unwrap_err();
            assert!(
                matches!(err, TransitionError::InvalidTransition { .. }),
                "{from:?} + {event:?} 应判非法迁移，得到 {err:?}"
            );
            assert!(err.to_string().contains("非法状态迁移"), "{err}");
        }

        let mut record = PolicyRecord {
            status: PolicyStatus::Retired,
            ..PolicyRecord::default()
        };
        assert!(record.apply(PolicyEvent::Activate, true).is_err());
        assert_eq!(record.status, PolicyStatus::Retired, "失败迁移不得改状态");
    }

    #[test]
    fn three_layer_gate_requires_all_layers() {
        assert_eq!(
            gate_active(PolicyStatus::Proven, Some("tests:policy"), true).unwrap(),
            PolicyStatus::Active
        );
        assert_eq!(
            gate_active(PolicyStatus::Proven, None, true).unwrap_err(),
            ActivationError::MissingProofRef
        );
        assert_eq!(
            gate_active(PolicyStatus::Proven, Some("   "), true).unwrap_err(),
            ActivationError::MissingProofRef
        );
        assert_eq!(
            gate_active(PolicyStatus::Proven, Some("tests:policy"), false).unwrap_err(),
            ActivationError::ReceiptStale
        );
        assert_eq!(
            gate_active(PolicyStatus::Draft, Some("tests:policy"), true).unwrap_err(),
            ActivationError::NotProven
        );
        assert_eq!(
            gate_active(PolicyStatus::Active, Some("tests:policy"), true).unwrap_err(),
            ActivationError::NotProven
        );
    }

    #[test]
    fn active_without_proof_ref_or_receipt_binding_is_not_effective() {
        let active_missing_ref = PolicyRecord {
            status: PolicyStatus::Active,
            proof_ref: None,
            receipt_bound: true,
        };
        assert!(!active_missing_ref.is_effective());

        let active_blank_ref = PolicyRecord {
            status: PolicyStatus::Active,
            proof_ref: Some("  ".into()),
            receipt_bound: true,
        };
        assert!(!active_blank_ref.is_effective());

        let active_unbound = PolicyRecord {
            status: PolicyStatus::Active,
            proof_ref: Some("tests:policy".into()),
            receipt_bound: false,
        };
        assert!(!active_unbound.is_effective());

        let effective = PolicyRecord {
            status: PolicyStatus::Active,
            proof_ref: Some("tests:policy".into()),
            receipt_bound: true,
        };
        assert!(effective.is_effective());

        let proven_not_active = PolicyRecord {
            status: PolicyStatus::Proven,
            proof_ref: Some("tests:policy".into()),
            receipt_bound: true,
        };
        assert!(!proven_not_active.is_effective(), "未激活不算生效");
        assert!(!is_effective(PolicyStatus::Retired, Some("x"), true));
    }
}
