//! 发版三方签字校验（纯校验，未接发版执行路径）。

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signoff {
    pub role: &'static str,
    pub evidence: String,
    pub approved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseSignoff {
    pub version: String,
    pub commit: String,
    pub signoffs: Vec<Signoff>,
    pub remaining_defects: Option<Vec<String>>,
    pub defect_acceptance: String,
}

pub fn validate(r: &ReleaseSignoff, version: &str, commit: &str) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    if r.version != version || r.commit != commit {
        errs.push("签字版本/commit 与待发布不一致，须重签".into());
    }
    for role in ["release", "quality", "pipeline"] {
        match r.signoffs.iter().find(|s| s.role == role) {
            None => errs.push(format!("缺 {role} 方签字")),
            Some(s) if !s.approved => errs.push(format!("{role} 方未批准")),
            Some(s) if s.evidence.trim().is_empty() => errs.push(format!("{role} 方缺证据")),
            _ => {}
        }
    }
    let evidences: Vec<&str> = r
        .signoffs
        .iter()
        .map(|s| s.evidence.trim())
        .filter(|e| !e.is_empty())
        .collect();
    if evidences.len() > 1 && evidences.iter().all(|e| *e == evidences[0]) {
        errs.push("三方证据不得复制同一句结论".into());
    }
    match &r.remaining_defects {
        None => errs.push("剩余缺陷未公示（为0也须显式写）".into()),
        Some(d) if !d.is_empty() && r.defect_acceptance.trim().is_empty() => {
            errs.push("有剩余缺陷须逐条公示并写接受理由".into())
        }
        _ => {}
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok() -> ReleaseSignoff {
        ReleaseSignoff {
            version: "0.4.78".into(),
            commit: "abc".into(),
            signoffs: vec![
                Signoff {
                    role: "release",
                    evidence: "范围确认".into(),
                    approved: true,
                },
                Signoff {
                    role: "quality",
                    evidence: "测试全绿".into(),
                    approved: true,
                },
                Signoff {
                    role: "pipeline",
                    evidence: "CI五项绿".into(),
                    approved: true,
                },
            ],
            remaining_defects: Some(vec![]),
            defect_acceptance: String::new(),
        }
    }
    #[test]
    fn passes() {
        assert!(validate(&ok(), "0.4.78", "abc").is_ok());
    }
    #[test]
    fn missing_role_blocked() {
        let mut r = ok();
        r.signoffs.pop();
        assert!(validate(&r, "0.4.78", "abc").is_err());
    }
    #[test]
    fn defects_not_disclosed_blocked() {
        let mut r = ok();
        r.remaining_defects = None;
        assert!(validate(&r, "0.4.78", "abc").is_err());
    }
    #[test]
    fn version_mismatch_blocked() {
        assert!(validate(&ok(), "0.4.79", "abc").is_err());
    }
}
