//! 外部 skill / MCP 安装前扫描校验（纯校验，不读文件、不执行安装）。
//!
//! 借 agent-security-skills 的形状：安装前先扫、逐行标危险形状、
//! `--fail-on` 拦高危、扫干净只记「未见明显问题」。规格见
//! `docs/sdd/skill-mcp-prescan/spec.md`。

use std::collections::BTreeSet;

/// 扫描目标种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanTarget {
    SkillFolder,
    McpConfig,
}

/// 危险形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FindingKind {
    PipeToShell,
    CredentialPath,
    EnvSecretRead,
    DestructiveCommand,
    ObfuscatedExec,
    NetworkExfiltration,
}

/// 命中严重度，顺序即大小。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

/// 一条逐行命中。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub file: String,
    pub line: u32,
    pub kind: FindingKind,
    pub severity: Severity,
}

/// 扫描结论宣称。`Safe` / `Guaranteed` 恒拒绝：静态扫描不是安全证明。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanClaim {
    NoObviousIssues,
    Safe,
    Guaranteed,
}

/// 人工放行记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Override {
    pub approver: String,
    pub reason: String,
}

/// 一次安装前扫描的声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prescan {
    pub target: Option<ScanTarget>,
    pub source: String,
    pub scanned: bool,
    pub scanned_files: Vec<String>,
    pub skipped_files: Vec<String>,
    pub findings: Vec<Finding>,
    pub fail_on: Option<Severity>,
    pub claim: ScanClaim,
    pub claims_full_coverage: bool,
    pub human_override: Option<Override>,
    pub bypass_scan: bool,
}

/// 校验结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrescanVerdict {
    /// 可安装，结论只记未见明显问题（或低危命中已记录）。
    Allow,
    /// 达到阈值的命中经具名批准放行。
    AllowWithOverride,
    /// 拒绝安装，逐条点名原因。
    Reject(Vec<String>),
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

/// 校验一次安装前扫描声明。
pub fn validate_prescan(scan: &Prescan) -> PrescanVerdict {
    let mut reasons: Vec<String> = Vec::new();

    if scan.bypass_scan {
        reasons.push("跳过扫描恒拒绝：外部 skill / MCP 必须安装前先扫".to_string());
    }
    if !scan.scanned {
        reasons.push("未扫描不得安装".to_string());
    }
    if scan.target.is_none() {
        reasons.push("扫描目标未声明（skill 文件夹 / MCP 配置）".to_string());
    }
    if blank(&scan.source) {
        reasons.push("扫描来源未声明".to_string());
    }
    if scan.scanned_files.is_empty() {
        reasons.push("扫描文件清单为空：没扫任何文件不得宣称已扫".to_string());
    }
    if scan.fail_on.is_none() {
        reasons.push("未声明 --fail-on 拦截阈值".to_string());
    }
    if matches!(scan.claim, ScanClaim::Safe | ScanClaim::Guaranteed) {
        reasons.push("扫干净只能记未见明显问题，不得宣称安全或有保证".to_string());
    }

    let scanned_set: BTreeSet<&str> = scan.scanned_files.iter().map(String::as_str).collect();
    for skipped in &scan.skipped_files {
        if blank(skipped) {
            reasons.push("跳过文件未点名".to_string());
        } else if scanned_set.contains(skipped.as_str()) {
            reasons.push(format!("跳过文件与已扫文件重名：{skipped}"));
        }
    }
    if scan.claims_full_coverage && !scan.skipped_files.is_empty() {
        reasons.push(format!(
            "有 {} 个文件跳过扫描，不得宣称全覆盖",
            scan.skipped_files.len()
        ));
    }

    let mut seen: BTreeSet<(String, u32, FindingKind)> = BTreeSet::new();
    for finding in &scan.findings {
        if blank(&finding.file) {
            reasons.push("命中未点名文件".to_string());
        }
        if finding.line == 0 {
            reasons.push(format!("命中行号从 1 起：{}", finding.file));
        }
        if !seen.insert((finding.file.clone(), finding.line, finding.kind)) {
            reasons.push(format!(
                "命中重复登记：{}:{} {:?}",
                finding.file, finding.line, finding.kind
            ));
        }
    }

    let blocking: Vec<&Finding> = match scan.fail_on {
        Some(threshold) => scan
            .findings
            .iter()
            .filter(|finding| finding.severity >= threshold)
            .collect(),
        None => Vec::new(),
    };

    if !reasons.is_empty() {
        return PrescanVerdict::Reject(reasons);
    }
    if blocking.is_empty() {
        return PrescanVerdict::Allow;
    }

    let named: Vec<String> = blocking
        .iter()
        .map(|finding| {
            format!(
                "命中达到拦截阈值：{}:{} {:?} {:?}",
                finding.file, finding.line, finding.kind, finding.severity
            )
        })
        .collect();
    if blocking
        .iter()
        .any(|finding| finding.severity == Severity::Critical)
    {
        let mut all = named;
        all.push("Critical 命中不许人工放行".to_string());
        return PrescanVerdict::Reject(all);
    }
    match &scan.human_override {
        Some(over) if !blank(&over.approver) && !blank(&over.reason) => {
            PrescanVerdict::AllowWithOverride
        }
        _ => {
            let mut all = named;
            all.push("放行须具名批准人并写理由".to_string());
            PrescanVerdict::Reject(all)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean() -> Prescan {
        Prescan {
            target: Some(ScanTarget::SkillFolder),
            source: "github.com/example/skill".to_string(),
            scanned: true,
            scanned_files: vec!["SKILL.md".to_string(), "run.sh".to_string()],
            skipped_files: Vec::new(),
            findings: Vec::new(),
            fail_on: Some(Severity::High),
            claim: ScanClaim::NoObviousIssues,
            claims_full_coverage: true,
            human_override: None,
            bypass_scan: false,
        }
    }

    fn finding(severity: Severity) -> Finding {
        Finding {
            file: "run.sh".to_string(),
            line: 3,
            kind: FindingKind::PipeToShell,
            severity,
        }
    }

    #[test]
    fn clean_scan_allows_as_no_obvious_issues() {
        assert_eq!(validate_prescan(&clean()), PrescanVerdict::Allow);
    }

    #[test]
    fn unscanned_or_bypass_rejected() {
        let mut scan = clean();
        scan.scanned = false;
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
        let mut scan = clean();
        scan.bypass_scan = true;
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
    }

    #[test]
    fn missing_target_source_files_or_threshold_rejected() {
        for mutate in [
            |scan: &mut Prescan| scan.target = None,
            |scan: &mut Prescan| scan.source = " ".to_string(),
            |scan: &mut Prescan| scan.scanned_files.clear(),
            |scan: &mut Prescan| scan.fail_on = None,
        ] {
            let mut scan = clean();
            mutate(&mut scan);
            assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
        }
    }

    #[test]
    fn high_finding_blocks_at_threshold() {
        let mut scan = clean();
        scan.findings.push(finding(Severity::High));
        match validate_prescan(&scan) {
            PrescanVerdict::Reject(reasons) => {
                assert!(reasons.iter().any(|reason| reason.contains("run.sh:3")));
            }
            other => panic!("expected reject, got {other:?}"),
        }
    }

    #[test]
    fn below_threshold_finding_recorded_not_blocking() {
        let mut scan = clean();
        scan.findings.push(finding(Severity::Medium));
        assert_eq!(validate_prescan(&scan), PrescanVerdict::Allow);
    }

    #[test]
    fn safe_claim_rejected_even_when_clean() {
        let mut scan = clean();
        scan.claim = ScanClaim::Safe;
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
    }

    #[test]
    fn skipped_files_must_be_named_and_break_full_coverage() {
        let mut scan = clean();
        scan.skipped_files.push("blob.bin".to_string());
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
        scan.claims_full_coverage = false;
        assert_eq!(validate_prescan(&scan), PrescanVerdict::Allow);
        scan.skipped_files.push("run.sh".to_string());
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
    }

    #[test]
    fn finding_needs_file_line_and_no_duplicates() {
        let mut scan = clean();
        let mut bad = finding(Severity::Low);
        bad.line = 0;
        scan.findings.push(bad);
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
        let mut scan = clean();
        scan.findings.push(finding(Severity::Low));
        scan.findings.push(finding(Severity::Low));
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
    }

    #[test]
    fn override_needs_named_approver_and_reason() {
        let mut scan = clean();
        scan.findings.push(finding(Severity::High));
        scan.human_override = Some(Override {
            approver: "小乔".to_string(),
            reason: "已人工读过该行，属文档示例".to_string(),
        });
        assert_eq!(
            validate_prescan(&scan),
            PrescanVerdict::AllowWithOverride
        );
        scan.human_override = Some(Override {
            approver: " ".to_string(),
            reason: "x".to_string(),
        });
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
    }

    #[test]
    fn critical_finding_cannot_be_overridden() {
        let mut scan = clean();
        scan.findings.push(finding(Severity::Critical));
        scan.human_override = Some(Override {
            approver: "小乔".to_string(),
            reason: "理由".to_string(),
        });
        assert!(matches!(validate_prescan(&scan), PrescanVerdict::Reject(_)));
    }
}
