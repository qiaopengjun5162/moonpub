//! 单一 `next_step` 事实源。
//!
//! 工作区进度的"下一步做什么"由 [`crate::status::next_action`] 实现四段阶梯
//! （缺 html→render；有 media_id→preview；否则 check；ready/published→check；空→new）。
//! [`compute`] 是面向协议层的统一入口：它复用同一份阶梯，返回带"依据来源"标注的
//! [`NextStep`]，供各 `/v1` 输出派生 `next_command`/`next_step`，避免各写一份而漂移。
//!
//! 边界：本模块只依赖 `status`（不依赖 `app*` / 平台）；纯函数、无副作用、永不 panic。

use crate::status::{StatusStageReport, next_action};

/// "下一步"的依据来源。P1 阶段恒为 [`NextSource::Real`]；P2 起旧工作区按既有事实推断
/// 时会用 [`NextSource::Inferred`] 标注"基于事实推断"。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NextSource {
    /// 来自真实台账 / 目录事实。
    Real,
    /// 由旧事实推断（尚无新台账记录时）。
    #[allow(dead_code)]
    Inferred,
}

/// 单一"下一步"结论：可直接运行的命令 + 一句说明 + 依据来源。
pub(crate) struct NextStep {
    pub(crate) command: String,
    pub(crate) step_text: &'static str,
    /// 依据来源，供旧工作区诚实降级标注；P1 暂无消费方，P2 起使用。
    #[allow(dead_code)]
    pub(crate) source: NextSource,
}

impl NextStep {
    /// 拆成 `(command, step_text)`，与既有 `status::next_action` 的返回形状一致，
    /// 让消费者可以零改动地替换数据来源。
    pub(crate) fn into_pair(self) -> (String, &'static str) {
        (self.command, self.step_text)
    }
}

/// 给定工作区阶段快照，返回唯一的"下一步"。等价于 [`crate::status::next_action`]，
/// 只是多了来源标注的外包装。
pub(crate) fn compute(stages: &[StatusStageReport]) -> NextStep {
    let (command, step_text) = next_action(stages);
    NextStep {
        command,
        step_text,
        source: NextSource::Real,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{StatusFileEntry, StatusStageReport};

    fn draft(has_html: bool, media_id: Option<&str>) -> StatusStageReport {
        StatusStageReport {
            stage: "drafts".to_owned(),
            files: vec![StatusFileEntry {
                file: "a.md".to_owned(),
                slug: "a".to_owned(),
                latest_status: None,
                latest_detail: None,
                has_html,
                media_id: media_id.map(str::to_owned),
            }],
            skipped_dataless: 0,
        }
    }

    fn empty_workspace() -> Vec<StatusStageReport> {
        ["drafts", "ready", "published"]
            .iter()
            .map(|stage| StatusStageReport {
                stage: (*stage).to_owned(),
                files: Vec::new(),
                skipped_dataless: 0,
            })
            .collect()
    }

    #[test]
    fn compute_matches_next_action_on_every_branch() {
        let stages = empty_workspace();
        assert_eq!(compute(&stages).command, next_action(&stages).0);
        assert_eq!(compute(&stages).command, "moonpub new \"你的第一篇文章\"");

        let stages = vec![draft(false, None)];
        assert_eq!(
            compute(&stages).command,
            "moonpub render Articles/drafts/a.md"
        );

        let stages = vec![draft(true, None)];
        assert_eq!(
            compute(&stages).command,
            "moonpub check Articles/drafts/a.md"
        );

        let stages = vec![draft(true, Some("m1"))];
        assert_eq!(
            compute(&stages).command,
            "moonpub preview Articles/drafts/a.md"
        );
    }

    #[test]
    fn into_pair_matches_next_action_exactly() {
        let stages = vec![draft(true, None)];
        let (command, step_text) = compute(&stages).into_pair();
        let (expected_command, expected_step) = next_action(&stages);
        assert_eq!(command, expected_command);
        assert_eq!(step_text, expected_step);
    }
}
