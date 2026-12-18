//! 统一的"进度事件"契约：成稿与发布两条长流程都发同一套 NDJSON 事件。
//!
//! 默认用 [`NullSink`]（零输出，保证加进度能力前既有命令输出逐字不变）；用户显式
//! 要求时才装 [`NdjsonSink`]，把事件逐行写 stdout（本地，不联网）。写失败一律吞掉、
//! 不阻断主流程——进度是旁路观测，不能反过来弄挂正在跑的发布。
#![allow(dead_code)] // P2.3 接线进 publish-all / compose 后移除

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
}
