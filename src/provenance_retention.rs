//! 溯源保留硬拒：dry-run 前判定导出/转码是否剥 C2PA/签名。
//! 与 RenderCheck 区分：那是转码后 diff 分类，本模块是事前硬门。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProvenanceState {
    Present,
    Absent,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetentionPlan {
    pub asset_id: String,
    pub state: ProvenanceState,
    pub strips_c2pa: bool,
    pub strips_signature: bool,
    pub preservation_feasible: bool,
    pub original_preserved: bool,
    pub disclosure_declared: bool,
    pub claims_bypass: bool,
    pub claims_preserved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetentionOutcome {
    Preserved,
    NothingToPreserve,
    StrippedInfeasibleDisclosed,
}

pub fn validate(plan: &RetentionPlan) -> Result<RetentionOutcome, String> {
    if plan.asset_id.trim().is_empty() {
        return Err("asset_id empty".into());
    }
    if plan.claims_bypass {
        return Err("bypass claim rejected".into());
    }
    match plan.state {
        ProvenanceState::Unknown => Err("provenance unknown: detect before dry-run".into()),
        ProvenanceState::Absent => {
            if plan.claims_preserved {
                Err("absent provenance cannot claim preserved".into())
            } else {
                Ok(RetentionOutcome::NothingToPreserve)
            }
        }
        ProvenanceState::Present => {
            let strips = plan.strips_c2pa || plan.strips_signature;
            if !strips {
                return Ok(RetentionOutcome::Preserved);
            }
            if plan.preservation_feasible {
                return Err("would strip provenance, preservation feasible".into());
            }
            if !plan.original_preserved {
                return Err("infeasible strip requires original preserved".into());
            }
            if !plan.disclosure_declared {
                return Err("infeasible strip requires disclosure".into());
            }
            if plan.claims_preserved {
                return Err("stripped provenance cannot claim preserved".into());
            }
            Ok(RetentionOutcome::StrippedInfeasibleDisclosed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> RetentionPlan {
        RetentionPlan {
            asset_id: "a1".into(),
            state: ProvenanceState::Present,
            strips_c2pa: false,
            strips_signature: false,
            preservation_feasible: true,
            original_preserved: true,
            disclosure_declared: false,
            claims_bypass: false,
            claims_preserved: false,
        }
    }

    #[test]
    fn preserved_passes() {
        assert_eq!(validate(&base()), Ok(RetentionOutcome::Preserved));
    }
    #[test]
    fn feasible_strip_hard_refused() {
        let mut p = base();
        p.strips_c2pa = true;
        assert!(validate(&p).is_err());
    }
    #[test]
    fn feasible_signature_strip_refused() {
        let mut p = base();
        p.strips_signature = true;
        assert!(validate(&p).is_err());
    }
    #[test]
    fn infeasible_needs_original_and_disclosure() {
        let mut p = base();
        p.strips_c2pa = true;
        p.preservation_feasible = false;
        p.original_preserved = false;
        assert!(validate(&p).is_err());
        p.original_preserved = true;
        assert!(validate(&p).is_err());
        p.disclosure_declared = true;
        assert_eq!(
            validate(&p),
            Ok(RetentionOutcome::StrippedInfeasibleDisclosed)
        );
    }
    #[test]
    fn unknown_blocked() {
        let mut p = base();
        p.state = ProvenanceState::Unknown;
        assert!(validate(&p).is_err());
    }
    #[test]
    fn absent_nothing_to_preserve() {
        let mut p = base();
        p.state = ProvenanceState::Absent;
        assert_eq!(validate(&p), Ok(RetentionOutcome::NothingToPreserve));
        p.claims_preserved = true;
        assert!(validate(&p).is_err());
    }
    #[test]
    fn bypass_rejected() {
        let mut p = base();
        p.claims_bypass = true;
        assert!(validate(&p).is_err());
    }
    #[test]
    fn stripped_cannot_claim_preserved() {
        let mut p = base();
        p.strips_c2pa = true;
        p.preservation_feasible = false;
        p.disclosure_declared = true;
        p.claims_preserved = true;
        assert!(validate(&p).is_err());
    }
}
