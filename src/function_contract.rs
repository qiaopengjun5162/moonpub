//! 函数契约校验（纯校验，不执行函数、不做证明）。
//!
//! 借 anthropics/rattle 的形状：`requires` 前置、`ensures` 后置、
//! 未证明的信任假设逐条写清。不换语言、不引上游依赖、不上生产。
//! 规格见 `docs/sdd/function-contract/spec.md`。

use std::collections::BTreeSet;

/// 证据等级：声明、测试覆盖、已证明三级不混，低等级不得冒充高等级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EvidenceLevel {
    /// 只有契约文字，没有测试或证明。
    Declared,
    /// 有能失败的测试覆盖契约。
    Tested,
    /// 有可定位的证明证据（Lean/Kani 等）。
    Proven,
}

/// 一条信任假设：契约成立所依赖的前提。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustAssumption {
    pub statement: String,
    /// 是否已证明。标已证明必须给证据引用。
    pub proven: bool,
    /// 证据引用（证明文件/测试名），已证明时必填。
    pub evidence: Option<String>,
}

/// 一个函数的契约。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionContract {
    pub function_name: String,
    /// 调用前必须成立的前置条件，调用方负责满足。
    pub requires: Vec<String>,
    /// 返回后保证的后置条件，函数负责兑现。
    pub ensures: Vec<String>,
    /// 信任假设清单，未证明的必须显式保留。
    pub trust_assumptions: Vec<TrustAssumption>,
    pub evidence_level: EvidenceLevel,
    /// 证据引用（测试名/证明文件），Tested 及以上必填。
    pub evidence_ref: Option<String>,
}

fn check_clauses(name: &str, clauses: &[String], errors: &mut Vec<String>) {
    if clauses.is_empty() {
        errors.push(format!("契约 {name} 至少一条，缺失拒绝"));
        return;
    }
    let mut seen = BTreeSet::new();
    for clause in clauses {
        if clause.trim().is_empty() {
            errors.push(format!("契约 {name} 有空白条目"));
        } else if !seen.insert(clause.as_str()) {
            errors.push(format!("契约 {name} 条目重复: {clause}"));
        }
    }
}

/// AC-1/AC-3/AC-5：契约本身完整、假设登记诚实、等级与证据相符。
pub fn validate_contract(contract: &FunctionContract) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    if contract.function_name.trim().is_empty() {
        errors.push("契约函数名为空".to_string());
    }
    check_clauses("requires", &contract.requires, &mut errors);
    check_clauses("ensures", &contract.ensures, &mut errors);
    for assumption in &contract.trust_assumptions {
        if assumption.statement.trim().is_empty() {
            errors.push("信任假设陈述为空".to_string());
        }
        if assumption.proven
            && assumption
                .evidence
                .as_deref()
                .is_none_or(|e| e.trim().is_empty())
        {
            errors.push(format!(
                "信任假设标已证明但无证据引用: {}",
                assumption.statement
            ));
        }
    }
    if contract.evidence_level >= EvidenceLevel::Tested
        && contract
            .evidence_ref
            .as_deref()
            .is_none_or(|e| e.trim().is_empty())
    {
        errors.push("证据等级为测试覆盖/已证明但无证据引用".to_string());
    }
    if contract.evidence_level == EvidenceLevel::Proven
        && contract.trust_assumptions.iter().any(|a| !a.proven)
    {
        errors.push("还有未证明信任假设，证据等级不得标已证明".to_string());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// AC-2：调用前逐条核对前置条件，未满足逐条点名；
/// 多报契约里不存在的前置条件（契约漂移）也拒绝。
pub fn validate_call(
    contract: &FunctionContract,
    satisfied_requires: &BTreeSet<String>,
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    for clause in &contract.requires {
        if !satisfied_requires.contains(clause) {
            errors.push(format!("前置条件未满足，拒绝调用: {clause}"));
        }
    }
    for reported in satisfied_requires {
        if !contract.requires.contains(reported) {
            errors.push(format!("多报契约不存在的前置条件: {reported}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// AC-3：删除未证明信任假设来「变干净」拒绝；假设只能被证明后
/// 改标已证明并补证据，不能消失。
pub fn validate_assumption_removal(
    before: &FunctionContract,
    after: &FunctionContract,
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    for assumption in &before.trust_assumptions {
        if !assumption.proven
            && !after
                .trust_assumptions
                .iter()
                .any(|a| a.statement == assumption.statement)
        {
            errors.push(format!(
                "未证明信任假设被删除，拒绝: {}",
                assumption.statement
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// 对外宣称的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// 「契约已声明」
    ContractDeclared,
    /// 「测试覆盖」
    Tested,
    /// 「已证明 / 形式化验证完成」
    Proven,
}

/// AC-4/AC-5：宣称受闸，低等级冒充高等级、带未证明假设宣称
/// 已证明，一律拒绝。
pub fn validate_claim(contract: &FunctionContract, claim: Claim) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    match claim {
        Claim::ContractDeclared => {}
        Claim::Tested => {
            if contract.evidence_level < EvidenceLevel::Tested {
                errors.push("只有契约声明，不得宣称测试覆盖".to_string());
            }
        }
        Claim::Proven => {
            if contract.evidence_level != EvidenceLevel::Proven {
                errors.push("证据等级不是已证明，不得宣称已证明".to_string());
            }
            if contract.trust_assumptions.iter().any(|a| !a.proven) {
                errors.push("还有未证明信任假设，不得宣称已证明".to_string());
            }
            if contract
                .evidence_ref
                .as_deref()
                .is_none_or(|e| e.trim().is_empty())
            {
                errors.push("无证明证据引用，不得宣称已证明".to_string());
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// AC-6/AC-7：不换语言、不把未维护上游当生产依赖、绕过恒拒绝。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdoptionPlan {
    /// 是否引入 Rattle 语言/运行时。
    pub adopts_rattle_language: bool,
    /// 是否把上游当生产依赖。
    pub upstream_as_production_dependency: bool,
    /// 是否跳过契约检查。
    pub skips_contract_check: bool,
}

pub fn validate_adoption(plan: &AdoptionPlan) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    if plan.adopts_rattle_language {
        errors.push("不换语言：只借契约形状，在现有 Rust 代码里表达".to_string());
    }
    if plan.upstream_as_production_dependency {
        errors.push("上游未维护且有已知漏洞，不得当生产依赖".to_string());
    }
    if plan.skips_contract_check {
        errors.push("跳过契约检查恒拒绝".to_string());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract() -> FunctionContract {
        FunctionContract {
            function_name: "parse_jianzi".to_string(),
            requires: vec!["输入非空".to_string(), "输入已过长度上限".to_string()],
            ensures: vec!["返回结构化减字或明确错误".to_string()],
            trust_assumptions: vec![TrustAssumption {
                statement: "上游已做 UTF-8 校验".to_string(),
                proven: false,
                evidence: None,
            }],
            evidence_level: EvidenceLevel::Tested,
            evidence_ref: Some("parse_jianzi_contract_tests".to_string()),
        }
    }

    #[test]
    fn complete_contract_passes() {
        assert!(validate_contract(&contract()).is_ok());
    }

    #[test]
    fn missing_or_duplicate_clauses_rejected() {
        let mut c = contract();
        c.requires.clear();
        assert!(validate_contract(&c).is_err());
        let mut c = contract();
        c.ensures.push(c.ensures[0].clone());
        assert!(validate_contract(&c).is_err());
        let mut c = contract();
        c.function_name = " ".to_string();
        assert!(validate_contract(&c).is_err());
    }

    #[test]
    fn call_requires_all_preconditions() {
        let c = contract();
        let satisfied: BTreeSet<String> = c.requires.iter().cloned().collect();
        assert!(validate_call(&c, &satisfied).is_ok());
        let partial: BTreeSet<String> = ["输入非空".to_string()].into_iter().collect();
        let errors = validate_call(&c, &partial).unwrap_err();
        assert!(errors.iter().any(|e| e.contains("输入已过长度上限")));
    }

    #[test]
    fn call_with_unknown_precondition_rejected() {
        let c = contract();
        let mut satisfied: BTreeSet<String> = c.requires.iter().cloned().collect();
        satisfied.insert("契约里没有的条件".to_string());
        assert!(validate_call(&c, &satisfied).is_err());
    }

    #[test]
    fn proven_assumption_needs_evidence() {
        let mut c = contract();
        c.trust_assumptions[0].proven = true;
        assert!(validate_contract(&c).is_err());
        c.trust_assumptions[0].evidence = Some("proofs/utf8.lean".to_string());
        assert!(validate_contract(&c).is_ok());
    }

    #[test]
    fn deleting_unproven_assumption_rejected() {
        let before = contract();
        let mut after = contract();
        after.trust_assumptions.clear();
        assert!(validate_assumption_removal(&before, &after).is_err());
        assert!(validate_assumption_removal(&before, &contract()).is_ok());
    }

    #[test]
    fn proven_claim_blocked_by_unproven_assumption() {
        let c = contract();
        assert!(validate_claim(&c, Claim::Proven).is_err());
        assert!(validate_claim(&c, Claim::Tested).is_ok());
        assert!(validate_claim(&c, Claim::ContractDeclared).is_ok());
    }

    #[test]
    fn proven_level_with_unproven_assumption_rejected() {
        let mut c = contract();
        c.evidence_level = EvidenceLevel::Proven;
        assert!(validate_contract(&c).is_err());
    }

    #[test]
    fn fully_proven_contract_can_claim_proven() {
        let mut c = contract();
        c.trust_assumptions[0].proven = true;
        c.trust_assumptions[0].evidence = Some("proofs/utf8.lean".to_string());
        c.evidence_level = EvidenceLevel::Proven;
        c.evidence_ref = Some("proofs/parse_jianzi.lean".to_string());
        assert!(validate_contract(&c).is_ok());
        assert!(validate_claim(&c, Claim::Proven).is_ok());
    }

    #[test]
    fn adoption_boundaries_enforced() {
        let ok = AdoptionPlan {
            adopts_rattle_language: false,
            upstream_as_production_dependency: false,
            skips_contract_check: false,
        };
        assert!(validate_adoption(&ok).is_ok());
        for bad in [
            AdoptionPlan {
                adopts_rattle_language: true,
                ..ok
            },
            AdoptionPlan {
                upstream_as_production_dependency: true,
                ..ok
            },
            AdoptionPlan {
                skips_contract_check: true,
                ..ok
            },
        ] {
            assert!(validate_adoption(&bad).is_err());
        }
    }
}
