//! 空 allowlist 三态校验（纯校验，不读配置、不执行发布）。
//!
//! 借 Claude Desktop 空 allowlist 变更的形状：未设置、空名单、名单
//! 三态分开，删空表示谁都不许、不得默认全开。规格见
//! `docs/sdd/allowlist-tristate/spec.md`。

use std::collections::BTreeSet;

/// 名单作用域：平台与 MCP 服务分开管，不许混用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowlistScope {
    Platform,
    McpServer,
}

/// allowlist 三态。`NotSet` 与 `Empty` 语义相反，不得互相冒充。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Allowlist {
    /// 配置里没有这个键：未启用名单限制，放行全部。
    /// 只能由明确选择产生，不得由删空自动得到。
    NotSet,
    /// 配置里有这个键且为空数组：谁都不许。
    Empty,
    /// 只放行名单内目标，至少一个条目。
    Entries(BTreeSet<String>),
}

impl Allowlist {
    /// 从原始配置解析：缺键 `None` → `NotSet`，空数组 → `Empty`，
    /// 非空数组 → `Entries`。空白、重复、带首尾空白、通配符条目拒绝。
    pub fn from_raw(raw: Option<Vec<String>>) -> Result<Self, Vec<String>> {
        let Some(items) = raw else {
            return Ok(Self::NotSet);
        };
        if items.is_empty() {
            return Ok(Self::Empty);
        }
        let mut errors = Vec::new();
        let mut entries = BTreeSet::new();
        for item in &items {
            if item.trim().is_empty() {
                errors.push("allowlist 条目为空白".to_string());
            } else if item.trim() != item.as_str() {
                errors.push(format!("allowlist 条目带首尾空白: {item:?}"));
            } else if item == "*" {
                errors.push(
                    "allowlist 不许用通配符 *，放行全部请明确选未设置".to_string(),
                );
            } else if !entries.insert(item.clone()) {
                errors.push(format!("allowlist 条目重复: {item}"));
            }
        }
        if errors.is_empty() {
            Ok(Self::Entries(entries))
        } else {
            Err(errors)
        }
    }

    /// 判定一个目标是否放行。拒绝时点名原因。
    pub fn check(&self, target: &str) -> Result<(), String> {
        if target.trim().is_empty() {
            return Err("allowlist 判定目标为空".to_string());
        }
        match self {
            Self::NotSet => Ok(()),
            Self::Empty => Err(format!("空名单谁都不许，拒绝目标: {target}")),
            Self::Entries(entries) => {
                if entries.contains(target) {
                    Ok(())
                } else {
                    Err(format!("目标不在 allowlist 名单内: {target}"))
                }
            }
        }
    }

    /// 从名单删一个条目。删掉最后一个条目结果是 `Empty`，
    /// 永远不会自动变成 `NotSet`。
    pub fn remove_entry(&self, target: &str) -> Result<Self, String> {
        match self {
            Self::Entries(entries) => {
                if !entries.contains(target) {
                    return Err(format!("要删的条目不在名单内: {target}"));
                }
                let mut next = entries.clone();
                next.remove(target);
                if next.is_empty() {
                    Ok(Self::Empty)
                } else {
                    Ok(Self::Entries(next))
                }
            }
            Self::NotSet => Err("未设置状态没有条目可删".to_string()),
            Self::Empty => Err("空名单没有条目可删".to_string()),
        }
    }
}

/// 放宽到放行全部的具名确认。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowAllConfirmation {
    pub approver: String,
    pub reason: String,
}

/// 状态变更校验：放宽到 `NotSet`（放行全部）必须具名确认，
/// 收紧方向不需确认。声称删空自动变 `NotSet` 由调用方用
/// `remove_entry` 的结果保证，本函数再拦无确认的放宽。
pub fn validate_transition(
    from: &Allowlist,
    to: &Allowlist,
    confirmation: Option<&AllowAllConfirmation>,
) -> Result<(), Vec<String>> {
    let widening_to_allow_all =
        matches!(to, Allowlist::NotSet) && !matches!(from, Allowlist::NotSet);
    if !widening_to_allow_all {
        return Ok(());
    }
    match confirmation {
        Some(c) if !c.approver.trim().is_empty() && !c.reason.trim().is_empty() => Ok(()),
        _ => Err(vec![
            "放宽到未设置（放行全部）必须具名确认人并写理由".to_string(),
        ]),
    }
}

/// 对三态语义的宣称。误读宣称恒拒绝。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowlistClaim {
    /// 如实按三态写结论。
    AsIs,
    /// 宣称空名单等于未设置 / 放行全部。
    EmptyMeansAllowAll,
    /// 宣称未设置等于谁都不许。
    NotSetMeansDenyAll,
}

/// 一次发布 / MCP 使用前的名单检查声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowlistGateCheck {
    pub list_scope: AllowlistScope,
    pub target_scope: AllowlistScope,
    pub target: String,
    pub allowlist: Allowlist,
    /// 真发布为 true，dry-run 预演为 false。
    pub real_publish: bool,
    /// dry-run 遇到空名单时是否已记录警告。
    pub warning_recorded: bool,
    pub claim: AllowlistClaim,
    /// 是否跳过名单检查。跳过恒拒绝。
    pub skip_check: bool,
}

/// 发布前名单闸门校验。返回全部拒绝原因，空 vec 表示放行。
pub fn validate_gate(check: &AllowlistGateCheck) -> Vec<String> {
    let mut errors = Vec::new();
    if check.skip_check {
        errors.push("跳过 allowlist 检查恒拒绝".to_string());
    }
    if check.list_scope != check.target_scope {
        errors.push(
            "allowlist 作用域不匹配：平台名单与 MCP 名单不许混用".to_string(),
        );
    }
    match check.claim {
        AllowlistClaim::AsIs => {}
        AllowlistClaim::EmptyMeansAllowAll => {
            errors.push(
                "误读宣称拒绝：空名单谁都不许，不等于未设置".to_string(),
            );
        }
        AllowlistClaim::NotSetMeansDenyAll => {
            errors.push(
                "误读宣称拒绝：未设置表示未启用限制，不等于谁都不许".to_string(),
            );
        }
    }
    if check.target.trim().is_empty() {
        errors.push("allowlist 判定目标为空".to_string());
        return errors;
    }
    match &check.allowlist {
        Allowlist::Empty => {
            if check.real_publish {
                errors.push(format!("空名单谁都不许，真发布拦下目标: {}", check.target));
            } else if !check.warning_recorded {
                errors.push("dry-run 遇到空名单必须记录警告".to_string());
            }
        }
        list => {
            if let Err(reason) = list.check(&check.target) {
                errors.push(reason);
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(items: &[&str]) -> Allowlist {
        Allowlist::from_raw(Some(items.iter().map(|s| s.to_string()).collect()))
            .expect("valid entries")
    }

    fn gate(allowlist: Allowlist) -> AllowlistGateCheck {
        AllowlistGateCheck {
            list_scope: AllowlistScope::Platform,
            target_scope: AllowlistScope::Platform,
            target: "wechat".to_string(),
            allowlist,
            real_publish: true,
            warning_recorded: false,
            claim: AllowlistClaim::AsIs,
            skip_check: false,
        }
    }

    #[test]
    fn raw_parsing_keeps_three_states_apart() {
        assert_eq!(Allowlist::from_raw(None), Ok(Allowlist::NotSet));
        assert_eq!(Allowlist::from_raw(Some(vec![])), Ok(Allowlist::Empty));
        assert!(matches!(entries(&["wechat"]), Allowlist::Entries(_)));
    }

    #[test]
    fn not_set_allows_and_empty_denies_everything() {
        assert!(Allowlist::NotSet.check("wechat").is_ok());
        assert!(Allowlist::Empty.check("wechat").is_err());
        assert!(Allowlist::Empty.check("anything").is_err());
    }

    #[test]
    fn entries_only_allow_listed_targets() {
        let list = entries(&["wechat", "douyin"]);
        assert!(list.check("wechat").is_ok());
        assert!(list.check("xhs").is_err());
    }

    #[test]
    fn removing_last_entry_yields_empty_not_not_set() {
        let list = entries(&["wechat"]);
        assert_eq!(list.remove_entry("wechat"), Ok(Allowlist::Empty));
        let two = entries(&["wechat", "douyin"]);
        assert!(matches!(two.remove_entry("wechat"), Ok(Allowlist::Entries(_))));
        assert!(two.remove_entry("xhs").is_err());
    }

    #[test]
    fn widening_to_allow_all_needs_named_confirmation() {
        assert!(validate_transition(&Allowlist::Empty, &Allowlist::NotSet, None).is_err());
        let ok = AllowAllConfirmation {
            approver: "qiao".to_string(),
            reason: "明确放行全部平台".to_string(),
        };
        assert!(validate_transition(&Allowlist::Empty, &Allowlist::NotSet, Some(&ok)).is_ok());
        // 收紧不需确认。
        assert!(validate_transition(&Allowlist::NotSet, &Allowlist::Empty, None).is_ok());
        assert!(validate_transition(&entries(&["wechat"]), &Allowlist::Empty, None).is_ok());
    }

    #[test]
    fn empty_list_blocks_real_publish() {
        let errors = validate_gate(&gate(Allowlist::Empty));
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("真发布拦下"));
    }

    #[test]
    fn empty_list_dry_run_needs_recorded_warning() {
        let mut check = gate(Allowlist::Empty);
        check.real_publish = false;
        assert!(!validate_gate(&check).is_empty());
        check.warning_recorded = true;
        assert!(validate_gate(&check).is_empty());
    }

    #[test]
    fn scope_mismatch_is_rejected() {
        let mut check = gate(entries(&["wechat"]));
        check.target_scope = AllowlistScope::McpServer;
        assert!(!validate_gate(&check).is_empty());
    }

    #[test]
    fn misleading_claims_and_skip_are_rejected() {
        let mut check = gate(Allowlist::Empty);
        check.claim = AllowlistClaim::EmptyMeansAllowAll;
        assert!(validate_gate(&check).len() >= 2);
        let mut check = gate(Allowlist::NotSet);
        check.claim = AllowlistClaim::NotSetMeansDenyAll;
        assert!(!validate_gate(&check).is_empty());
        let mut check = gate(Allowlist::NotSet);
        check.skip_check = true;
        assert!(!validate_gate(&check).is_empty());
    }

    #[test]
    fn invalid_entries_are_rejected() {
        assert!(Allowlist::from_raw(Some(vec!["*".to_string()])).is_err());
        assert!(Allowlist::from_raw(Some(vec![" ".to_string()])).is_err());
        assert!(Allowlist::from_raw(Some(vec![" wechat".to_string()])).is_err());
        assert!(
            Allowlist::from_raw(Some(vec!["wechat".to_string(), "wechat".to_string()])).is_err()
        );
    }
}
