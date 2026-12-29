//! 安全修复单独小版校验（吸收 agentsmith v0.1.3 发版形状）。
//!
//! 只借发版形状，不复制其代码；漏洞细节未核验不引用。
//! 机核：只动 patch 位、变更只含工具链/依赖安全升级、发布说明
//! 只列可达漏洞且不漏报、写明其余未改与回滚、验证做完。
//! 边界见 docs/sdd/security-patch-release/spec.md §6。

/// 安全小版允许的变更种类。
pub const ALLOWED_CHANGE_KINDS: &[&str] = &["toolchain", "dependency"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchError {
    pub code: &'static str,
    pub next_step: String,
}

fn err(code: &'static str, next_step: &str) -> PatchError {
    PatchError {
        code,
        next_step: next_step.to_string(),
    }
}

/// 一条漏洞声明：可达性必须有证据，不靠感觉。
#[derive(Debug, Clone)]
pub struct VulnClaim<'a> {
    pub id: &'a str,
    pub reachable: bool,
    /// 可达证据（调用路径或扫描器可达性结论）；reachable 时必填。
    pub reachability_evidence: &'a str,
    /// 是否列进发布说明的「已修复」清单。
    pub listed_as_fixed: bool,
}

/// 一次安全小版的计划声明：只校验声明，不执行发版。
#[derive(Debug, Clone)]
pub struct SecurityPatchPlan<'a> {
    pub from_version: &'a str,
    pub to_version: &'a str,
    /// 变更种类，如 ["toolchain"]；只允许 ALLOWED_CHANGE_KINDS。
    pub change_kinds: &'a [&'a str],
    pub vulns: &'a [VulnClaim<'a>],
    /// 发布说明是否显式声明「其余未改」。
    pub unchanged_declared: bool,
    /// 回滚说明；必填。
    pub rollback_note: &'a str,
    pub tests_passed: bool,
    /// 安全扫描是否复跑且所列可达漏洞不再命中。
    pub audit_rerun_clean: bool,
}

fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.split('.');
    let major: u64 = it.next()?.parse().ok()?;
    let minor: u64 = it.next()?.parse().ok()?;
    let patch: u64 = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn validate(plan: &SecurityPatchPlan<'_>) -> Result<(), PatchError> {
    let from = parse_version(plan.from_version)
        .ok_or_else(|| err("bad-from-version", "from_version 须形如 x.y.z"))?;
    let to = parse_version(plan.to_version)
        .ok_or_else(|| err("bad-to-version", "to_version 须形如 x.y.z"))?;
    if from.0 != to.0 || from.1 != to.1 || to.2 <= from.2 {
        return Err(err(
            "not-patch-only",
            "安全小版只动 patch 位且须递增；minor/major 变化走常规版",
        ));
    }
    if plan.change_kinds.is_empty() {
        return Err(err("no-changes", "安全小版须声明至少一类安全变更"));
    }
    for kind in plan.change_kinds {
        if !ALLOWED_CHANGE_KINDS.contains(kind) {
            return Err(err(
                "non-security-change",
                "安全小版只含 toolchain/dependency 升级；功能或行为变更拆到常规版",
            ));
        }
    }
    if plan.vulns.is_empty() {
        return Err(err("no-vulns", "安全小版须列明所修漏洞；无漏洞不发安全版"));
    }
    for vuln in plan.vulns {
        if vuln.id.trim().is_empty() {
            return Err(err("empty-vuln-id", "漏洞 id 不能为空"));
        }
        if vuln.reachable && vuln.reachability_evidence.trim().is_empty() {
            return Err(err(
                "reachable-without-evidence",
                "声称可达须附调用路径或扫描器可达性证据",
            ));
        }
        if vuln.listed_as_fixed && !vuln.reachable {
            return Err(err(
                "unreachable-listed-as-fixed",
                "不可达漏洞不得列进已修复清单；可另段说明未处理",
            ));
        }
        if vuln.reachable && !vuln.listed_as_fixed {
            return Err(err(
                "reachable-not-listed",
                "可达漏洞必须列进发布说明，不得漏报",
            ));
        }
    }
    if !plan.unchanged_declared {
        return Err(err(
            "unchanged-not-declared",
            "发布说明须显式声明其余未改（行为/配置/数据格式）",
        ));
    }
    if plan.rollback_note.trim().is_empty() {
        return Err(err("no-rollback-note", "须写回滚方式（退回上一 patch 版）"));
    }
    if !plan.tests_passed {
        return Err(err("tests-not-passed", "发版前全量测试须通过"));
    }
    if !plan.audit_rerun_clean {
        return Err(err(
            "audit-not-rerun-clean",
            "安全扫描须复跑且所列可达漏洞不再命中",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good_vulns() -> Vec<VulnClaim<'static>> {
        vec![VulnClaim {
            id: "RUSTSEC-0000-0000",
            reachable: true,
            reachability_evidence: "cargo audit 可达：http_client 调用路径命中",
            listed_as_fixed: true,
        }]
    }

    fn good_plan<'a>(vulns: &'a [VulnClaim<'static>]) -> SecurityPatchPlan<'a> {
        SecurityPatchPlan {
            from_version: "0.4.78",
            to_version: "0.4.79",
            change_kinds: &["dependency"],
            vulns,
            unchanged_declared: true,
            rollback_note: "退回 0.4.78 即可，无数据迁移",
            tests_passed: true,
            audit_rerun_clean: true,
        }
    }

    #[test]
    fn compliant_patch_passes() {
        let vulns = good_vulns();
        assert!(validate(&good_plan(&vulns)).is_ok());
    }

    #[test]
    fn minor_bump_rejected() {
        let vulns = good_vulns();
        let mut plan = good_plan(&vulns);
        plan.to_version = "0.5.0";
        assert_eq!(validate(&plan).unwrap_err().code, "not-patch-only");
    }

    #[test]
    fn feature_change_rejected() {
        let vulns = good_vulns();
        let mut plan = good_plan(&vulns);
        plan.change_kinds = &["dependency", "feature"];
        assert_eq!(validate(&plan).unwrap_err().code, "non-security-change");
    }

    #[test]
    fn reachable_without_evidence_rejected() {
        let mut vulns = good_vulns();
        vulns[0].reachability_evidence = " ";
        assert_eq!(
            validate(&good_plan(&vulns)).unwrap_err().code,
            "reachable-without-evidence"
        );
    }

    #[test]
    fn unreachable_listed_as_fixed_rejected() {
        let mut vulns = good_vulns();
        vulns.push(VulnClaim {
            id: "RUSTSEC-0000-0001",
            reachable: false,
            reachability_evidence: "",
            listed_as_fixed: true,
        });
        assert_eq!(
            validate(&good_plan(&vulns)).unwrap_err().code,
            "unreachable-listed-as-fixed"
        );
    }

    #[test]
    fn reachable_not_listed_rejected() {
        let mut vulns = good_vulns();
        vulns[0].listed_as_fixed = false;
        assert_eq!(
            validate(&good_plan(&vulns)).unwrap_err().code,
            "reachable-not-listed"
        );
    }

    #[test]
    fn missing_unchanged_or_rollback_rejected() {
        let vulns = good_vulns();
        let mut plan = good_plan(&vulns);
        plan.unchanged_declared = false;
        assert_eq!(validate(&plan).unwrap_err().code, "unchanged-not-declared");
        let mut plan = good_plan(&vulns);
        plan.rollback_note = "";
        assert_eq!(validate(&plan).unwrap_err().code, "no-rollback-note");
    }

    #[test]
    fn unverified_release_rejected() {
        let vulns = good_vulns();
        let mut plan = good_plan(&vulns);
        plan.audit_rerun_clean = false;
        assert_eq!(validate(&plan).unwrap_err().code, "audit-not-rerun-clean");
    }
}
