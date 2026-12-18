//! 能力清单的"单一真源 + 投影"。
//!
//! 真源是 [`crate::plugin::builtin_capabilities`]。`capabilities/v1` 用全量；
//! `workspace/v1` 内嵌版本与 `doctor/v1` 的摘要此前各自手写一份（字段子集不同、
//! 无一致性守卫，是"三套能力清单"漂移的根因）。本模块把它们收敛为对真源的投影，
//! 字段子集只在此一处裁剪。

use crate::plugin::builtin_capabilities;

/// `workspace/v1` 内嵌 `capabilities` 的裁剪视图（与历史字段集逐字一致）。
pub(crate) struct CapabilityView {
    pub(crate) id: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) requires_network: bool,
    pub(crate) requires_browser: bool,
    pub(crate) next_step: &'static str,
}

/// 从真源投影出 workspace 视图。条数 = `builtin_capabilities().len()`。
pub(crate) fn workspace_view() -> Vec<CapabilityView> {
    builtin_capabilities()
        .into_iter()
        .map(|capability| CapabilityView {
            id: capability.id,
            kind: capability.kind,
            requires_network: capability.requires_network,
            requires_browser: capability.requires_browser,
            next_step: capability.next_step,
        })
        .collect()
}

/// `doctor/v1` 的 `capabilities_summary`：保持与历史三行逐字一致（集中在真源旁，
/// 不再散落在 `app.rs`）。这三行是面向人的概览短语，不是逐 target 的清单。
pub(crate) fn doctor_view() -> Vec<&'static str> {
    vec![
        "local preview",
        "draft generation",
        "wechat draft push requires explicit action",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::builtin_capabilities;

    #[test]
    fn workspace_view_projects_from_single_source() {
        let views = workspace_view();
        let source = builtin_capabilities();
        assert_eq!(views.len(), source.len());
        assert_eq!(views[0].id, source[0].id);
        assert_eq!(views[0].requires_network, source[0].requires_network);
        assert_eq!(views[0].requires_browser, source[0].requires_browser);
    }

    #[test]
    fn doctor_view_keeps_historical_three_lines() {
        assert_eq!(
            doctor_view(),
            vec![
                "local preview",
                "draft generation",
                "wechat draft push requires explicit action",
            ]
        );
    }
}
