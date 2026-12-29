//! 平台适配器契约纯校验（吸收 embedded-hal「trait 收敛 + 平台无关驱动」形状）。
//!
//! 只借形状，不引依赖、不复制上游代码；上游未逐行核验。
//! 描述符正本是 `docs/platform-adapters.json`，平台 id 口径与
//! `agent_cli_contract` 一致；本模块只校验形状与公共表面收敛，不接执行路径。

pub const KNOWN_PLATFORM_IDS: &[&str] = &[
    "wechat",
    "xhs",
    "douyin",
    "kuaishou",
    "wechat-channels",
    "bili",
    "twitter",
    "youtube",
    "zola",
];
pub const KNOWN_LANES: &[&str] = &["api", "cdp", "offline-package", "local-export"];
pub const KNOWN_CAPABILITIES: &[&str] = &[
    "draft_only",
    "dry_run",
    "execute",
    "metrics_sync",
    "probe",
    "verify_published",
];
pub const KNOWN_EVIDENCE: &[&str] = &[
    "real_device",
    "code_only",
    "platform",
    "measured",
    "unknown",
];
pub const KNOWN_GATES: &[&str] = &[
    "ai_label",
    "copy_risk",
    "ledger_dedup",
    "diversion",
    "forbidden_hits",
    "ledger_daily_cap",
];
/// trait 统一动词：公共表面只允许这些，平台专有方法不得漏到 trait 外。
pub const UNIFIED_VERBS: &[&str] = &[
    "probe",
    "preflight",
    "draft",
    "publish",
    "verify",
    "metrics",
];
const LEAKY_SURFACE_MARKERS: &[&str] = &["cookie", "selector", "sign", "session"];
const FORBIDDEN_DRIVER_DEPS: &[&str] = &[
    "cdp_selector",
    "cookie_jar",
    "platform_signing",
    "session_store",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capability {
    pub name: String,
    pub supported: bool,
    pub evidence: String,
    pub via: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterDescriptor {
    pub id: String,
    pub lanes: Vec<String>,
    pub capabilities: Vec<Capability>,
    pub gates: Vec<String>,
    pub human_confirm_point: String,
    pub public_surface: Vec<String>,
    pub driver_deps: Vec<String>,
}

fn duplicates<'a>(items: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen: Vec<&str> = Vec::new();
    let mut dup: Vec<&str> = Vec::new();
    for item in items {
        if seen.contains(&item) {
            if !dup.contains(&item) {
                dup.push(item);
            }
        } else {
            seen.push(item);
        }
    }
    dup
}

pub fn validate_descriptor(
    descriptor: &AdapterDescriptor,
    bypass: bool,
) -> Result<(), Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    if bypass {
        errors.push("bypass adapter contract is never allowed".into());
    }
    if !KNOWN_PLATFORM_IDS.contains(&descriptor.id.as_str()) {
        errors.push(format!("{}: unknown platform id", descriptor.id));
    }
    validate_lanes(descriptor, &mut errors);
    let execute_supported = validate_capabilities(descriptor, &mut errors);
    validate_gates(descriptor, execute_supported, &mut errors);
    validate_surface_and_deps(descriptor, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn validate_lanes(descriptor: &AdapterDescriptor, errors: &mut Vec<String>) {
    if descriptor.lanes.is_empty() {
        errors.push(format!("{}: at least one lane required", descriptor.id));
    }
    for lane in &descriptor.lanes {
        if !KNOWN_LANES.contains(&lane.as_str()) {
            errors.push(format!("{}: unknown lane {lane}", descriptor.id));
        }
    }
    for dup in duplicates(descriptor.lanes.iter().map(String::as_str)) {
        errors.push(format!("{}: duplicate lane {dup}", descriptor.id));
    }
}

fn validate_capabilities(descriptor: &AdapterDescriptor, errors: &mut Vec<String>) -> bool {
    for dup in duplicates(
        descriptor
            .capabilities
            .iter()
            .map(|capability| capability.name.as_str()),
    ) {
        errors.push(format!("{}: duplicate capability {dup}", descriptor.id));
    }
    let mut execute_supported = false;
    for capability in &descriptor.capabilities {
        if !KNOWN_CAPABILITIES.contains(&capability.name.as_str()) {
            errors.push(format!(
                "{}: unknown capability {}",
                descriptor.id, capability.name
            ));
        }
        if !KNOWN_EVIDENCE.contains(&capability.evidence.as_str()) {
            errors.push(format!(
                "{}: {} unknown evidence {}",
                descriptor.id, capability.name, capability.evidence
            ));
        }
        if capability.supported {
            if capability.evidence == "unknown" {
                errors.push(format!(
                    "{}: {} supported with unknown evidence",
                    descriptor.id, capability.name
                ));
            }
            match &capability.via {
                Some(via) if !via.trim().is_empty() => {}
                _ => {
                    errors.push(format!(
                        "{}: {} supported without via",
                        descriptor.id, capability.name
                    ));
                }
            }
            if capability.name == "execute" {
                execute_supported = true;
            }
        } else if capability.via.is_some() {
            errors.push(format!(
                "{}: {} unsupported but via present",
                descriptor.id, capability.name
            ));
        }
    }
    execute_supported
}

fn validate_gates(
    descriptor: &AdapterDescriptor,
    execute_supported: bool,
    errors: &mut Vec<String>,
) {
    for gate in &descriptor.gates {
        if !KNOWN_GATES.contains(&gate.as_str()) {
            errors.push(format!("{}: unknown gate {gate}", descriptor.id));
        }
    }
    if !execute_supported {
        return;
    }
    if descriptor.human_confirm_point.trim().is_empty() {
        errors.push(format!(
            "{}: execute supported without human_confirm_point",
            descriptor.id
        ));
    }
    let local_only = descriptor.lanes.iter().all(|lane| lane == "local-export");
    if !local_only && !descriptor.gates.iter().any(|gate| gate == "ai_label") {
        errors.push(format!(
            "{}: execute supported without ai_label gate",
            descriptor.id
        ));
    }
}

fn validate_surface_and_deps(descriptor: &AdapterDescriptor, errors: &mut Vec<String>) {
    for surface in &descriptor.public_surface {
        if !UNIFIED_VERBS.contains(&surface.as_str()) {
            errors.push(format!(
                "{}: public surface {surface} is not a unified verb",
                descriptor.id
            ));
        }
        let lowered = surface.to_ascii_lowercase();
        let leaks_id = lowered.contains(&descriptor.id.to_ascii_lowercase());
        let leaks_marker = LEAKY_SURFACE_MARKERS
            .iter()
            .any(|marker| lowered.contains(marker));
        if leaks_id || leaks_marker {
            errors.push(format!(
                "{}: public surface {surface} leaks platform detail",
                descriptor.id
            ));
        }
    }
    for dep in &descriptor.driver_deps {
        if FORBIDDEN_DRIVER_DEPS.contains(&dep.as_str()) {
            errors.push(format!(
                "{}: driver dep {dep} is platform-specific",
                descriptor.id
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capability(name: &str, supported: bool) -> Capability {
        Capability {
            name: name.into(),
            supported,
            evidence: if supported {
                "real_device".into()
            } else {
                "unknown".into()
            },
            via: if supported {
                Some("preflight / push".into())
            } else {
                None
            },
        }
    }

    fn descriptor() -> AdapterDescriptor {
        AdapterDescriptor {
            id: "wechat".into(),
            lanes: vec!["api".into(), "cdp".into()],
            capabilities: vec![
                capability("draft_only", true),
                capability("dry_run", true),
                capability("execute", true),
                capability("metrics_sync", false),
            ],
            gates: vec!["ai_label".into(), "copy_risk".into()],
            human_confirm_point: "草稿在公众号后台人工发表".into(),
            public_surface: vec!["probe".into(), "draft".into(), "publish".into()],
            driver_deps: vec!["receipt".into()],
        }
    }

    #[test]
    fn valid_descriptor_passes() {
        assert!(validate_descriptor(&descriptor(), false).is_ok());
    }

    #[test]
    fn bypass_rejected() {
        assert!(validate_descriptor(&descriptor(), true).is_err());
    }

    #[test]
    fn unknown_platform_and_lane_rejected() {
        let mut d = descriptor();
        d.id = "myspace".into();
        d.lanes = vec!["telepathy".into()];
        let errors = validate_descriptor(&d, false).unwrap_err();
        assert_eq!(errors.len(), 2);
    }

    #[test]
    fn duplicate_lane_and_capability_rejected() {
        let mut d = descriptor();
        d.lanes.push("api".into());
        d.capabilities.push(capability("execute", true));
        assert!(validate_descriptor(&d, false).is_err());
    }

    #[test]
    fn supported_with_unknown_evidence_rejected() {
        let mut d = descriptor();
        d.capabilities[0].evidence = "unknown".into();
        assert!(validate_descriptor(&d, false).is_err());
    }

    #[test]
    fn supported_without_via_and_unsupported_with_via_rejected() {
        let mut d = descriptor();
        d.capabilities[0].via = None;
        d.capabilities[3].via = Some("maybe".into());
        let errors = validate_descriptor(&d, false).unwrap_err();
        assert_eq!(errors.len(), 2);
    }

    #[test]
    fn execute_without_confirm_point_or_ai_label_rejected() {
        let mut d = descriptor();
        d.human_confirm_point = " ".into();
        d.gates = vec!["copy_risk".into()];
        let errors = validate_descriptor(&d, false).unwrap_err();
        assert_eq!(errors.len(), 2);
    }

    #[test]
    fn local_export_execute_needs_no_ai_label_gate() {
        let mut d = descriptor();
        d.id = "zola".into();
        d.lanes = vec!["local-export".into()];
        d.gates = Vec::new();
        d.human_confirm_point = "本地导出后人工部署".into();
        assert!(validate_descriptor(&d, false).is_ok());
    }

    #[test]
    fn leaky_public_surface_rejected() {
        let mut d = descriptor();
        d.public_surface = vec!["wechat_cookie_refresh".into()];
        assert!(validate_descriptor(&d, false).is_err());
    }

    #[test]
    fn platform_specific_driver_dep_rejected() {
        let mut d = descriptor();
        d.driver_deps = vec!["cdp_selector".into()];
        assert!(validate_descriptor(&d, false).is_err());
    }
}
