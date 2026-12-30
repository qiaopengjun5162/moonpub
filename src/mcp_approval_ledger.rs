//! 外部 MCP 审批台账校验（纯校验，不连接、不读凭据）。
//!
//! 服务器自报 hints 只是申请材料不是权限；只有人工批准的台账行
//! 能连接，范围变化回待审。规格见 `docs/sdd/mcp-approval-ledger/spec.md`。

use std::collections::BTreeSet;

/// 台账行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerStatus {
    Approved,
    Pending,
    Rejected,
    Revoked,
}

/// 一行审批台账。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    pub server: String,
    pub owner: String,
    pub approver: String,
    pub approved_tools: Vec<String>,
    /// 凭据存放处（只写位置，不写值）。
    pub credential_location: String,
    pub status: LedgerStatus,
}

/// 一次连接请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectRequest {
    pub server: String,
    pub requested_tools: Vec<String>,
    /// 服务器当前声明的全部工具（用于范围变化检测）。
    pub declared_tools: Vec<String>,
    /// 是否把服务器自报 hints 当权限用（恒拒绝）。
    pub hints_as_permission: bool,
    pub bypass_ledger: bool,
}

/// 校验结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerVerdict {
    /// 台账批准行覆盖请求，可连接。
    Allow,
    /// 回待审，逐条点名原因。
    PendingReview(Vec<String>),
    /// 声明违规，拒绝，逐条点名原因。
    Reject(Vec<String>),
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn check_tools(tools: &[String], label: &str, errs: &mut Vec<String>) {
    if tools.is_empty() {
        errs.push(format!("{label}为空"));
    }
    let mut seen = BTreeSet::new();
    for t in tools {
        if blank(t) {
            errs.push(format!("{label}含空白条目"));
        } else if t.trim() == "*" {
            errs.push(format!("{label}含通配符 *"));
        } else if !seen.insert(t.trim().to_string()) {
            errs.push(format!("{label}重复条目: {}", t.trim()));
        }
    }
}

fn looks_like_secret_value(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    low.contains("bearer ") || low.contains("sk-") || low.contains("ghp_")
}

/// 校验一次连接请求是否被台账批准行覆盖。
pub fn validate_connect(ledger: &[LedgerEntry], req: &ConnectRequest) -> LedgerVerdict {
    let mut reject = Vec::new();
    if req.hints_as_permission {
        reject.push("服务器自报 hints 不是权限，不能据此连接".into());
    }
    if req.bypass_ledger {
        reject.push("绕过审批台账恒拒绝".into());
    }
    if blank(&req.server) {
        reject.push("连接请求未声明 server".into());
    }
    check_tools(&req.requested_tools, "请求工具", &mut reject);
    if !reject.is_empty() {
        return LedgerVerdict::Reject(reject);
    }

    let rows: Vec<&LedgerEntry> = ledger
        .iter()
        .filter(|e| e.server.trim() == req.server.trim())
        .collect();
    if rows.len() > 1 {
        return LedgerVerdict::Reject(vec![format!(
            "server {} 有 {} 行台账，批准口径只能有一行",
            req.server.trim(),
            rows.len()
        )]);
    }
    let Some(entry) = rows.first() else {
        return LedgerVerdict::PendingReview(vec![format!(
            "server {} 无台账行，未批准不连接",
            req.server.trim()
        )]);
    };

    let mut errs = Vec::new();
    if blank(&entry.owner) {
        errs.push("台账行缺 owner".into());
    }
    if blank(&entry.approver) {
        errs.push("台账行缺 approver".into());
    } else if entry.approver.trim() == entry.server.trim() {
        errs.push("approver 不得是服务器自身（自报自批）".into());
    }
    if blank(&entry.credential_location) {
        errs.push("台账行缺凭据存放处".into());
    } else if looks_like_secret_value(&entry.credential_location) {
        errs.push("凭据存放处疑似写入凭据值，只许写位置".into());
    }
    check_tools(&entry.approved_tools, "批准工具范围", &mut errs);
    if !errs.is_empty() {
        return LedgerVerdict::Reject(errs);
    }

    if entry.status != LedgerStatus::Approved {
        return LedgerVerdict::PendingReview(vec![format!(
            "server {} 台账状态非已批准，不连接",
            req.server.trim()
        )]);
    }

    let approved: BTreeSet<&str> = entry.approved_tools.iter().map(|s| s.trim()).collect();
    let mut pending = Vec::new();
    for t in &req.declared_tools {
        if !blank(t) && !approved.contains(t.trim()) {
            pending.push(format!("服务器声明新增工具 {}，范围变化回待审", t.trim()));
        }
    }
    for t in &req.requested_tools {
        if !approved.contains(t.trim()) {
            pending.push(format!("请求工具 {} 不在批准范围内", t.trim()));
        }
    }
    if pending.is_empty() {
        LedgerVerdict::Allow
    } else {
        LedgerVerdict::PendingReview(pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> LedgerEntry {
        LedgerEntry {
            server: "ext-mcp".into(),
            owner: "xiaoqiao".into(),
            approver: "xiaoqiao".into(),
            approved_tools: vec!["search".into(), "read".into()],
            credential_location: "系统钥匙串 ext-mcp 项".into(),
            status: LedgerStatus::Approved,
        }
    }
    fn req() -> ConnectRequest {
        ConnectRequest {
            server: "ext-mcp".into(),
            requested_tools: vec!["search".into()],
            declared_tools: vec!["search".into(), "read".into()],
            hints_as_permission: false,
            bypass_ledger: false,
        }
    }

    #[test]
    fn approved_row_allows() {
        assert_eq!(validate_connect(&[entry()], &req()), LedgerVerdict::Allow);
    }
    #[test]
    fn hints_are_not_permission() {
        let mut r = req();
        r.hints_as_permission = true;
        assert!(matches!(
            validate_connect(&[entry()], &r),
            LedgerVerdict::Reject(_)
        ));
    }
    #[test]
    fn no_row_goes_pending() {
        assert!(matches!(
            validate_connect(&[], &req()),
            LedgerVerdict::PendingReview(_)
        ));
    }
    #[test]
    fn unapproved_status_goes_pending() {
        for st in [
            LedgerStatus::Pending,
            LedgerStatus::Rejected,
            LedgerStatus::Revoked,
        ] {
            let mut e = entry();
            e.status = st;
            assert!(matches!(
                validate_connect(&[e], &req()),
                LedgerVerdict::PendingReview(_)
            ));
        }
    }
    #[test]
    fn missing_owner_approver_location_rejected() {
        for f in 0..3 {
            let mut e = entry();
            match f {
                0 => e.owner = " ".into(),
                1 => e.approver = String::new(),
                _ => e.credential_location = String::new(),
            }
            assert!(matches!(
                validate_connect(&[e], &req()),
                LedgerVerdict::Reject(_)
            ));
        }
    }
    #[test]
    fn secret_value_in_location_rejected() {
        let mut e = entry();
        e.credential_location = "Bearer abc".into();
        assert!(matches!(
            validate_connect(&[e], &req()),
            LedgerVerdict::Reject(_)
        ));
    }
    #[test]
    fn out_of_scope_tool_pending_named() {
        let mut r = req();
        r.requested_tools = vec!["publish".into()];
        r.declared_tools = vec!["search".into(), "read".into()];
        match validate_connect(&[entry()], &r) {
            LedgerVerdict::PendingReview(v) => {
                assert!(v.iter().any(|s| s.contains("publish")))
            }
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn declared_scope_change_pending() {
        let mut r = req();
        r.declared_tools.push("delete".into());
        assert!(matches!(
            validate_connect(&[entry()], &r),
            LedgerVerdict::PendingReview(_)
        ));
    }
    #[test]
    fn wildcard_and_duplicate_rows_rejected() {
        let mut e = entry();
        e.approved_tools = vec!["*".into()];
        assert!(matches!(
            validate_connect(&[e], &req()),
            LedgerVerdict::Reject(_)
        ));
        assert!(matches!(
            validate_connect(&[entry(), entry()], &req()),
            LedgerVerdict::Reject(_)
        ));
    }
    #[test]
    fn self_approval_and_bypass_rejected() {
        let mut e = entry();
        e.approver = "ext-mcp".into();
        assert!(matches!(
            validate_connect(&[e], &req()),
            LedgerVerdict::Reject(_)
        ));
        let mut r = req();
        r.bypass_ledger = true;
        assert!(matches!(
            validate_connect(&[entry()], &r),
            LedgerVerdict::Reject(_)
        ));
    }
}
