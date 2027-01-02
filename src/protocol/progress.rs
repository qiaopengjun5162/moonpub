//! 统一的"进度事件"契约：成稿与发布两条长流程都发同一套 NDJSON 事件。
//!
//! 默认用 [`NullSink`]（零输出，保证加进度能力前既有命令输出逐字不变）；用户显式
//! 要求时才装 [`NdjsonSink`]，把事件逐行写 stdout（本地，不联网）。写失败一律吞掉、
//! 不阻断主流程——进度是旁路观测，不能反过来弄挂正在跑的发布。
#![allow(dead_code)] // P2.3 接线进 publish-all / compose 后移除

use std::collections::BTreeMap;
use std::io::Write;

use serde::{Deserialize, Serialize};

use crate::protocol::schema::{SchemaId, version};

/// 长流程种类：成稿 / 发布。与 `flow-ledger` 共用同一标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FlowKind {
    Compose,
    Publish,
}

/// 单步阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StepPhase {
    Start,
    Progress,
    Done,
    Failed,
    Skipped,
}

/// 全局进度聚合：已完成步数 / 总步数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct ProgressCount {
    pub done: usize,
    pub total: usize,
}

/// 一条进度事件（NDJSON 一行）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ProgressEvent {
    pub schema_version: &'static str,
    pub flow: FlowKind,
    pub slug: String,
    pub step: String,
    pub phase: StepPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    pub progress: ProgressCount,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<&'static str>,
    pub detail: String,
}

impl ProgressEvent {
    pub(crate) fn new(
        flow: FlowKind,
        slug: &str,
        step: &str,
        phase: StepPhase,
        progress: ProgressCount,
    ) -> Self {
        Self {
            schema_version: version(SchemaId::ProgressEvent),
            flow,
            slug: slug.to_owned(),
            step: step.to_owned(),
            phase,
            elapsed_ms: None,
            progress,
            rule: None,
            detail: String::new(),
        }
    }

    pub(crate) fn elapsed(mut self, ms: u64) -> Self {
        self.elapsed_ms = Some(ms);
        self
    }

    pub(crate) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub(crate) fn rule(mut self, rule: &'static str) -> Self {
        self.rule = Some(rule);
        self
    }
}

/// 单个执行步骤的耗时汇总（按 step 累加，失败步骤也计入，慢在哪要看得见）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StepTiming {
    pub step: String,
    pub elapsed_ms: u64,
    pub failed: bool,
}

/// 一次发布的分段耗时汇总：按耗时降序、同值按 step 字典序，保证输出稳定可复现。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TimingSummary {
    pub steps: Vec<StepTiming>,
    pub total_ms: u64,
}

impl TimingSummary {
    pub(crate) fn slowest(&self) -> Option<&StepTiming> {
        self.steps.first()
    }

    /// 紧凑单行：分段明细 | 最慢 | 合计。只做旁路观测，不进台账、不改既有输出。
    pub(crate) fn format_compact(&self) -> String {
        let parts: Vec<String> = self
            .steps
            .iter()
            .map(|item| {
                if item.failed {
                    format!("{} {}ms(failed)", item.step, item.elapsed_ms)
                } else {
                    format!("{} {}ms", item.step, item.elapsed_ms)
                }
            })
            .collect();
        let slowest = self
            .slowest()
            .map(|s| format!(" | 最慢：{} {}ms", s.step, s.elapsed_ms))
            .unwrap_or_default();
        format!(
            "分段耗时：{}{} | 合计 {}ms",
            parts.join(" / "),
            slowest,
            self.total_ms
        )
    }
}

/// 从进度事件流聚合分段耗时；只采 Done/Failed 且带 `elapsed_ms` 的事件，
/// Skipped/Start 与无耗时事件一律忽略，避免把「没测到」伪装成 0。
pub(crate) fn summarize_timings(events: &[ProgressEvent]) -> TimingSummary {
    let mut by_step: BTreeMap<String, StepTiming> = BTreeMap::new();
    for event in events {
        let Some(ms) = event.elapsed_ms else { continue };
        if !matches!(event.phase, StepPhase::Done | StepPhase::Failed) {
            continue;
        }
        let entry = by_step
            .entry(event.step.clone())
            .or_insert_with(|| StepTiming {
                step: event.step.clone(),
                elapsed_ms: 0,
                failed: false,
            });
        entry.elapsed_ms += ms;
        entry.failed |= event.phase == StepPhase::Failed;
    }
    let mut steps: Vec<StepTiming> = by_step.into_values().collect();
    steps.sort_by(|a, b| {
        b.elapsed_ms
            .cmp(&a.elapsed_ms)
            .then_with(|| a.step.cmp(&b.step))
    });
    let total_ms = steps.iter().map(|s| s.elapsed_ms).sum();
    TimingSummary { steps, total_ms }
}

/// 进度接收端：默认空实现，按需换成 NDJSON。
pub(crate) trait ProgressSink {
    fn emit(&mut self, event: &ProgressEvent);
}

/// 默认 sink：只计数、不输出。保证"没有显式要求进度"时命令输出逐字不变。
#[derive(Debug, Default)]
pub(crate) struct NullSink {
    pub emitted: usize,
}

impl ProgressSink for NullSink {
    fn emit(&mut self, _event: &ProgressEvent) {
        self.emitted += 1;
    }
}

/// NDJSON sink：每条事件序列化成一行写出去；任何写/序列化失败都忽略。
pub(crate) struct NdjsonSink<W: Write> {
    writer: W,
}

impl<W: Write> NdjsonSink<W> {
    pub(crate) fn new(writer: W) -> Self {
        Self { writer }
    }
}

impl<W: Write> ProgressSink for NdjsonSink<W> {
    fn emit(&mut self, event: &ProgressEvent) {
        if let Ok(line) = serde_json::to_string(event) {
            let _ = writeln!(self.writer, "{line}");
            let _ = self.writer.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    fn event() -> ProgressEvent {
        ProgressEvent::new(
            FlowKind::Publish,
            "demo",
            "xiaohongshu-package",
            StepPhase::Done,
            ProgressCount { done: 1, total: 3 },
        )
        .elapsed(42)
        .detail("ok")
    }

    #[test]
    fn event_serializes_with_schema_version_and_stable_phases() {
        let json = serde_json::to_value(event()).unwrap();
        assert_eq!(json["schema_version"], "progress-event/v1");
        assert_eq!(json["flow"], "publish");
        assert_eq!(json["phase"], "done");
        assert_eq!(json["progress"]["done"], 1);
        assert_eq!(json["progress"]["total"], 3);
        assert_eq!(json["elapsed_ms"], 42);
        // None 字段不下发，避免把"没测到耗时"伪装成 0。
        let bare = ProgressEvent::new(
            FlowKind::Compose,
            "x",
            "s",
            StepPhase::Start,
            ProgressCount { done: 0, total: 1 },
        );
        let v = serde_json::to_value(bare).unwrap();
        assert!(v.get("elapsed_ms").is_none());
        assert!(v.get("rule").is_none());
    }

    #[test]
    fn null_sink_counts_without_output() {
        let mut sink = NullSink::default();
        sink.emit(&event());
        sink.emit(&event());
        assert_eq!(sink.emitted, 2);
    }

    #[test]
    fn ndjson_sink_writes_one_line_per_event() {
        let mut buf: Vec<u8> = Vec::new();
        {
            let mut sink = NdjsonSink::new(&mut buf);
            sink.emit(&event());
            sink.emit(&event());
        }
        let text = String::from_utf8(buf).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let parsed: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(parsed["schema_version"], "progress-event/v1");
    }

    /// 写失败必须吞掉：发布主流程不能因为"打进度"而中断。
    struct FailingWriter;
    impl io::Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("boom"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::other("boom"))
        }
    }

    #[test]
    fn ndjson_sink_swallows_write_errors() {
        let mut sink = NdjsonSink::new(FailingWriter);
        sink.emit(&event()); // 不应 panic
    }

    fn timed(step: &str, phase: StepPhase, ms: Option<u64>) -> ProgressEvent {
        let mut e = ProgressEvent::new(
            FlowKind::Publish,
            "demo",
            step,
            phase,
            ProgressCount { done: 0, total: 3 },
        );
        if let Some(ms) = ms {
            e = e.elapsed(ms);
        }
        e
    }

    #[test]
    fn summarize_ignores_start_skip_and_missing_elapsed() {
        let events = vec![
            timed("wechat", StepPhase::Start, None),
            timed("wechat", StepPhase::Skipped, Some(999)),
            timed("xhs", StepPhase::Done, None),
        ];
        assert_eq!(
            summarize_timings(&events),
            TimingSummary {
                steps: vec![],
                total_ms: 0
            }
        );
        assert_eq!(
            summarize_timings(&[]).format_compact(),
            "分段耗时： | 合计 0ms"
        );
    }

    #[test]
    fn summarize_orders_by_elapsed_and_marks_failure() {
        let events = vec![
            timed("xhs", StepPhase::Done, Some(120)),
            timed("wechat", StepPhase::Done, Some(300)),
            timed("bili", StepPhase::Failed, Some(300)),
            timed("xhs", StepPhase::Done, Some(80)),
        ];
        let summary = summarize_timings(&events);
        assert_eq!(summary.total_ms, 800);
        assert_eq!(summary.steps.len(), 3);
        assert_eq!(summary.steps[0].step, "bili"); // 同值按字典序稳定
        assert!(summary.steps[0].failed);
        assert_eq!(summary.steps[1].step, "wechat");
        assert_eq!(summary.steps[2].elapsed_ms, 200); // 同一步累加
        assert_eq!(
            summary.format_compact(),
            "分段耗时：bili 300ms(failed) / wechat 300ms / xhs 200ms | 最慢：bili 300ms | 合计 800ms"
        );
    }
}
