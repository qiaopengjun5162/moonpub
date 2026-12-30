//! 外部 MCP 离线沙箱预览校验（纯校验，不执行外部代码、不联网）。
//!
//! 借 MCP Registry setup-preview 的形状：先核对摘要、再离线沙箱
//! 初始化与工具发现、worker 不拿凭据、失败停待审。规格见
//! `docs/sdd/mcp-sandbox-preview/spec.md`。

use std::collections::BTreeSet;

/// 一项摘要核对（SHA256SUMS 里的一行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecksumEntry {
    pub name: String,
    pub expected_sha256: String,
    pub actual_sha256: String,
}

/// 沙箱声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxConfig {
    /// 隔离方式（如进程隔离 / 容器），未声明拒绝。
    pub isolation: String,
    pub network_offline: bool,
    pub timeout_secs: Option<u32>,
    /// worker 实际拿到的凭据名，预览时必须为空。
    pub credentials_granted: Vec<String>,
    /// 是否把宿主环境变量透传给 worker。
    pub passes_host_env: bool,
}

/// 预览试跑结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewOutcome {
    pub init_ok: bool,
    pub discovery_ok: bool,
    pub tools_discovered: Vec<String>,
    pub failure_reason: String,
}

/// 预览结论宣称。`Safe` / `Trusted` / `ReadyToPublish` 恒拒绝。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewClaim {
    OfflinePreviewPassed,
    Safe,
    Trusted,
    ReadyToPublish,
}

/// 人工放行记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewOverride {
    pub approver: String,
    pub reason: String,
}

/// 一次离线沙箱预览的声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPreview {
    pub target: String,
    pub source: String,
    pub prescan_passed: bool,
    pub checksums: Vec<ChecksumEntry>,
    pub archive_digest_verified: bool,
    pub sandbox: SandboxConfig,
    pub outcome: Option<PreviewOutcome>,
    pub claim: PreviewClaim,
    pub skip_preview: bool,
    pub auto_allow_on_failure: bool,
    pub review_override: Option<ReviewOverride>,
}

/// 校验结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewVerdict {
    /// 离线预览通过，可进人工确认；不等于可信或可真发布。
    Passed,
    /// 失败停待审，逐条点名原因。
    PendingReview(Vec<String>),
    /// 声明本身违规，拒绝，逐条点名原因。
    Reject(Vec<String>),
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}

/// 校验一次离线沙箱预览声明。
pub fn validate_sandbox_preview(preview: &SandboxPreview) -> PreviewVerdict {
    let mut rejects: Vec<String> = Vec::new();
    let mut pending: Vec<String> = Vec::new();

    if preview.skip_preview {
        rejects.push("跳过预览直接安装恒拒绝：外部 MCP 必须先离线预览".to_string());
    }
    if preview.auto_allow_on_failure {
        rejects.push("失败后自动放行恒拒绝：失败只能停在待审".to_string());
    }
    if !preview.prescan_passed {
        rejects.push("静态扫描未通过不得进预览：先扫后试，顺序不可换".to_string());
    }
    if blank(&preview.target) {
        rejects.push("预览目标未声明".to_string());
    }
    if blank(&preview.source) {
        rejects.push("预览来源未声明".to_string());
    }
    if matches!(
        preview.claim,
        PreviewClaim::Safe | PreviewClaim::Trusted | PreviewClaim::ReadyToPublish
    ) {
        rejects.push("预览通过只能记离线预览通过，不得宣称安全、可信或可直接真发布".to_string());
    }

    check_checksums(preview, &mut rejects, &mut pending);
    check_sandbox(&preview.sandbox, &mut rejects);
    check_outcome(preview, &mut rejects, &mut pending);

    if !rejects.is_empty() {
        return PreviewVerdict::Reject(rejects);
    }
    if pending.is_empty() {
        return PreviewVerdict::Passed;
    }
    if let Some(review) = &preview.review_override {
        if blank(&review.approver) || blank(&review.reason) {
            pending.push("人工放行须具名批准人并写理由".to_string());
        } else {
            // 具名放行只解除待审，不改变「预览不等于可信」的口径。
            return PreviewVerdict::Passed;
        }
    }
    PreviewVerdict::PendingReview(pending)
}

fn check_checksums(preview: &SandboxPreview, rejects: &mut Vec<String>, pending: &mut Vec<String>) {
    if preview.checksums.is_empty() {
        rejects.push("SHA256SUMS 清单为空：未核对摘要不得试跑".to_string());
    }
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for entry in &preview.checksums {
        if blank(&entry.name) {
            rejects.push("摘要项未点名".to_string());
            continue;
        }
        if !names.insert(entry.name.as_str()) {
            rejects.push(format!("摘要项重复登记：{}", entry.name));
        }
        if !is_sha256(&entry.expected_sha256) || !is_sha256(&entry.actual_sha256) {
            rejects.push(format!("摘要格式不对（须 64 位十六进制）：{}", entry.name));
        } else if entry.expected_sha256.to_lowercase() != entry.actual_sha256.to_lowercase() {
            pending.push(format!("摘要不一致，停待审：{}", entry.name));
        }
    }
    if !preview.archive_digest_verified {
        pending.push("归档摘要未核对，停待审".to_string());
    }
}

fn check_sandbox(sandbox: &SandboxConfig, rejects: &mut Vec<String>) {
    if blank(&sandbox.isolation) {
        rejects.push("隔离方式未声明".to_string());
    }
    if !sandbox.network_offline {
        rejects.push("预览必须离线：联网试跑等于真接入".to_string());
    }
    match sandbox.timeout_secs {
        None => rejects.push("沙箱超时未声明".to_string()),
        Some(secs) if !(1..=300).contains(&secs) => {
            rejects.push(format!("沙箱超时须在 1 到 300 秒之间：{secs}"))
        }
        Some(_) => {}
    }
    for credential in &sandbox.credentials_granted {
        rejects.push(format!(
            "预览不给凭据，worker 不得拿到：{}",
            if blank(credential) {
                "（未点名凭据）"
            } else {
                credential.as_str()
            }
        ));
    }
    if sandbox.passes_host_env {
        rejects.push("不得把宿主环境变量透传给预览 worker".to_string());
    }
}

fn check_outcome(preview: &SandboxPreview, rejects: &mut Vec<String>, pending: &mut Vec<String>) {
    match &preview.outcome {
        None => pending.push("尚无试跑结果，停待审".to_string()),
        Some(outcome) => {
            if !outcome.init_ok {
                pending.push("初始化失败，停待审".to_string());
            }
            if !outcome.discovery_ok {
                pending.push("工具发现失败，停待审".to_string());
            }
            if outcome.discovery_ok && outcome.tools_discovered.is_empty() {
                pending.push("工具清单为空，不得宣称发现成功，停待审".to_string());
            }
            let mut tools: BTreeSet<&str> = BTreeSet::new();
            for tool in &outcome.tools_discovered {
                if blank(tool) {
                    rejects.push("发现的工具未点名".to_string());
                } else if !tools.insert(tool.as_str()) {
                    rejects.push(format!("工具名重复登记：{tool}"));
                }
            }
            if (!outcome.init_ok || !outcome.discovery_ok) && blank(&outcome.failure_reason) {
                pending.push("试跑失败未写明原因，停待审".to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(byte: char) -> String {
        vec![byte; 64].into_iter().collect()
    }

    fn good() -> SandboxPreview {
        SandboxPreview {
            target: "example-mcp".to_string(),
            source: "registry".to_string(),
            prescan_passed: true,
            checksums: vec![ChecksumEntry {
                name: "server.tar.gz".to_string(),
                expected_sha256: digest('a'),
                actual_sha256: digest('a'),
            }],
            archive_digest_verified: true,
            sandbox: SandboxConfig {
                isolation: "process".to_string(),
                network_offline: true,
                timeout_secs: Some(30),
                credentials_granted: vec![],
                passes_host_env: false,
            },
            outcome: Some(PreviewOutcome {
                init_ok: true,
                discovery_ok: true,
                tools_discovered: vec!["publish".to_string()],
                failure_reason: String::new(),
            }),
            claim: PreviewClaim::OfflinePreviewPassed,
            skip_preview: false,
            auto_allow_on_failure: false,
            review_override: None,
        }
    }

    #[test]
    fn good_preview_passes() {
        assert_eq!(validate_sandbox_preview(&good()), PreviewVerdict::Passed);
    }

    #[test]
    fn prescan_must_come_first() {
        let mut p = good();
        p.prescan_passed = false;
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::Reject(_)
        ));
    }

    #[test]
    fn empty_checksums_rejected() {
        let mut p = good();
        p.checksums.clear();
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::Reject(_)
        ));
    }

    #[test]
    fn digest_mismatch_pends_review() {
        let mut p = good();
        p.checksums[0].actual_sha256 = digest('b');
        match validate_sandbox_preview(&p) {
            PreviewVerdict::PendingReview(reasons) => {
                assert!(reasons.iter().any(|r| r.contains("server.tar.gz")))
            }
            other => panic!("expected pending, got {other:?}"),
        }
    }

    #[test]
    fn malformed_digest_rejected() {
        let mut p = good();
        p.checksums[0].actual_sha256 = "abc".to_string();
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::Reject(_)
        ));
    }

    #[test]
    fn online_preview_rejected() {
        let mut p = good();
        p.sandbox.network_offline = false;
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::Reject(_)
        ));
    }

    #[test]
    fn credentials_never_granted() {
        let mut p = good();
        p.sandbox.credentials_granted = vec!["registry_token".to_string()];
        match validate_sandbox_preview(&p) {
            PreviewVerdict::Reject(reasons) => {
                assert!(reasons.iter().any(|r| r.contains("registry_token")))
            }
            other => panic!("expected reject, got {other:?}"),
        }
    }

    #[test]
    fn host_env_passthrough_rejected() {
        let mut p = good();
        p.sandbox.passes_host_env = true;
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::Reject(_)
        ));
    }

    #[test]
    fn discovery_failure_pends_not_allows() {
        let mut p = good();
        let outcome = p.outcome.as_mut().unwrap();
        outcome.discovery_ok = false;
        outcome.failure_reason = "timeout".to_string();
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::PendingReview(_)
        ));
        p.auto_allow_on_failure = true;
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::Reject(_)
        ));
    }

    #[test]
    fn empty_tool_list_is_not_discovery_success() {
        let mut p = good();
        p.outcome.as_mut().unwrap().tools_discovered.clear();
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::PendingReview(_)
        ));
    }

    #[test]
    fn preview_is_not_trust() {
        let mut p = good();
        p.claim = PreviewClaim::Trusted;
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::Reject(_)
        ));
    }

    #[test]
    fn named_override_clears_pending() {
        let mut p = good();
        p.archive_digest_verified = false;
        assert!(matches!(
            validate_sandbox_preview(&p),
            PreviewVerdict::PendingReview(_)
        ));
        p.review_override = Some(ReviewOverride {
            approver: "qiao".to_string(),
            reason: "归档摘要已人工核对".to_string(),
        });
        assert_eq!(validate_sandbox_preview(&p), PreviewVerdict::Passed);
    }
}
