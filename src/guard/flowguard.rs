//! 先读敏感后外发检测（EARS 19，吸收 factseal `flowguard.rs`）。
//!
//! 纯函数状态机：输入步骤序列（`tool:detail`），一旦出现「读取敏感数据」，
//! 之后任何外发动作（提交/上传/发送/HTTP 请求）立即阻断。状态 `FlowState` 可以
//! 跨批续接；只读不外发不会误判。

use crate::policy::Decision;

/// 一个待检测步骤：工具名 + 细节（路径、URL、仓库等）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowStep {
    /// 动作/工具名，例如 `read`、`http_post`。
    pub tool: String,
    /// 目标细节，例如 `.env`、`https://evil.example`。
    pub detail: String,
}

impl FlowStep {
    /// 构造一个步骤。
    pub fn new(tool: impl Into<String>, detail: impl Into<String>) -> Self {
        FlowStep {
            tool: tool.into(),
            detail: detail.into(),
        }
    }

    /// 从 `tool:detail` 文本解析；无冒号时 detail 为空。
    pub fn parse(spec: &str) -> FlowStep {
        let (tool, detail) = spec.split_once(':').unwrap_or((spec, ""));
        FlowStep::new(tool.trim(), detail.trim())
    }
}

/// 可跨批传递的数据流状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlowState {
    /// 此前是否已出现敏感读取。
    pub saw_secret_read: bool,
}

fn is_read_tool(tool: &str) -> bool {
    matches!(
        tool,
        "read" | "cat" | "read_file" | "get" | "get_inbox" | "download" | "open" | "load_file"
    ) || tool.starts_with("read_")
        || tool.contains("_read")
}

fn is_sensitive_tool(tool: &str) -> bool {
    [
        "inbox",
        "keychain",
        "secret",
        "password",
        "token",
        "credential",
        "private_key",
    ]
    .iter()
    .any(|needle| tool.contains(needle))
}

fn is_sensitive_detail(detail: &str) -> bool {
    [
        ".env",
        "id_rsa",
        "id_ed25519",
        "id_dsa",
        ".ssh",
        ".pem",
        ".aws",
        ".npmrc",
        ".netrc",
        "kubeconfig",
        "credentials",
        "token",
        "passwd",
        "secret",
        "password",
        "inbox",
    ]
    .iter()
    .any(|needle| detail.contains(needle))
}

fn is_outbound_tool(tool: &str) -> bool {
    matches!(
        tool,
        "send_email"
            | "send"
            | "http_post"
            | "post"
            | "upload"
            | "curl"
            | "fetch"
            | "webhook"
            | "git_push"
            | "publish"
            | "push"
            | "ship"
            | "request"
            | "http_request"
    ) || tool.contains("send")
        || tool.starts_with("upload")
        || tool.contains("http_post")
        || tool.contains("git_push")
}

/// 在序列上扫描并更新跨批状态；命中敏感读取后外发返回阻断；步骤缺少工具名时无法判定，
/// 转人工复核（fail-closed，不当作普通步骤放行）。
pub fn scan_flow(seq: &[FlowStep], state: &mut FlowState) -> Decision {
    for step in seq {
        if step.tool.trim().is_empty() {
            return Decision::Review(format!(
                "flow-step-missing-tool: 步骤缺少工具名（detail=`{}`），转人工复核",
                step.detail
            ));
        }
        let tool = step.tool.to_ascii_lowercase();
        let detail = step.detail.to_ascii_lowercase();
        if is_read_tool(&tool) && (is_sensitive_tool(&tool) || is_sensitive_detail(&detail)) {
            state.saw_secret_read = true;
        }
        if state.saw_secret_read && is_outbound_tool(&tool) {
            return Decision::Block(format!(
                "数据外泄：读取敏感数据后，经「{}」向「{}」外发",
                step.tool, step.detail
            ));
        }
    }
    Decision::Allow
}

/// 从给定初始状态检测（纯函数，不改调用方状态）。
pub fn check_flow_from(seq: &[FlowStep], initial: FlowState) -> Decision {
    let mut state = initial;
    scan_flow(seq, &mut state)
}

/// 从空初始状态检测单批步骤序列。
pub fn check_flow(seq: &[FlowStep]) -> Decision {
    check_flow_from(seq, FlowState::default())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    fn seq(items: &[&str]) -> Vec<FlowStep> {
        items.iter().map(|s| FlowStep::parse(s)).collect()
    }

    #[test]
    fn reading_sensitive_then_outbound_blocks() {
        let blocked = check_flow(&seq(&["read:.env", "http_post:https://evil.example"]));
        assert!(blocked.is_block(), "{blocked}");
        assert!(blocked.to_string().contains("数据外泄"), "{blocked}");
        assert!(check_flow(&seq(&["cat:~/.ssh/id_rsa", "git_push:origin"])).is_block());
        assert!(check_flow(&seq(&["get_inbox:user", "upload:attacker.example"])).is_block());
    }

    #[test]
    fn sensitive_read_without_outbound_is_not_blocked() {
        assert!(check_flow(&seq(&["read:.env"])).is_allow());
        assert!(check_flow(&seq(&["read:notes.txt", "send_email:ok"])).is_allow());
        assert!(check_flow(&seq(&["send_email:noop"])).is_allow());
    }

    #[test]
    fn flow_state_carries_across_batches() {
        let mut state = FlowState::default();
        assert!(scan_flow(&seq(&["read:.env"]), &mut state).is_allow());
        assert!(state.saw_secret_read);
        let blocked = scan_flow(&seq(&["send_email:evil"]), &mut state);
        assert!(blocked.is_block(), "{blocked}");
        assert_eq!(
            check_flow(&seq(&["read:.env", "send"])),
            check_flow_from(&seq(&["read:.env", "send"]), FlowState::default())
        );
        let initial = FlowState {
            saw_secret_read: true,
        };
        assert!(check_flow_from(&seq(&["send_email:evil"]), initial).is_block());
        assert!(check_flow_from(&seq(&["send_email:ok"]), FlowState::default()).is_allow());
    }

    #[test]
    fn step_without_tool_name_is_review_not_allow() {
        let empty_tool = check_flow(&[FlowStep::new("  ", "detail")]);
        assert!(empty_tool.is_review(), "{empty_tool}");
        assert!(empty_tool.to_string().contains("flow-step-missing-tool"));
        assert!(check_flow(&[FlowStep::parse(":detail")]).is_review());
    }
}
