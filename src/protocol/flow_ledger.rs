//! 统一流程台账（append-only JSONL）：记录"成稿 / 发布"两条长流程每一步的状态，
//! 供事后复盘、断点续跑与"卡在哪一步"定位。与 `publish_ledger`（跨平台终态、只升
//! 不降）分工不同：这里记的是**步骤级流水**，追加不覆写，滚动保留最近 [`MAX_ENTRIES`] 行。
//!
//! 边界：只写本地文件，不联网、不发请求、不碰凭据；只记事实（state/stage/step/耗时），
//! 不猜成功——终态仍以既有 `publish_ledger` 的 `Execution::Published` 为准。
#![allow(dead_code)] // P2.3 接线进 publish-all / compose 后移除

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::protocol::progress::FlowKind;
use crate::protocol::schema::{SchemaId, version};

/// 滚动上限：只保留最近的行，避免 append-only 文件无限增长。
const MAX_ENTRIES: usize = 500;

/// 台账里单步的状态。`Inferred` 标注"按旧事实推断、尚无新台账记录"。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FlowState {
    Pending,
    Running,
    Previewed,
    PackageReady,
    Published,
    Failed,
    Skipped,
    Inferred,
}

/// 一条步骤流水。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FlowLedgerEntry {
    pub schema_version: String,
    pub slug: String,
    pub flow: FlowKind,
    pub stage: String,
    pub step: String,
    pub state: FlowState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    /// Unix 秒。
    pub at: i64,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub next_step: String,
    #[serde(default)]
    pub inferred: bool,
}

impl FlowLedgerEntry {
    pub(crate) fn new(
        slug: &str,
        flow: FlowKind,
        stage: &str,
        step: &str,
        state: FlowState,
        at: i64,
    ) -> Self {
        Self {
            schema_version: version(SchemaId::FlowLedger).to_owned(),
            slug: slug.to_owned(),
            flow,
            stage: stage.to_owned(),
            step: step.to_owned(),
            state,
            elapsed_ms: None,
            at,
            detail: String::new(),
            next_step: String::new(),
            inferred: false,
        }
    }
}

/// 台账文件位置：`<articles>/.moonpub/flow-ledger.jsonl`。
pub(crate) fn path(articles_dir: &Path) -> PathBuf {
    articles_dir.join(".moonpub").join("flow-ledger.jsonl")
}

/// 追加一条。父目录自动建；整行 `write` + `flush`，读侧会跳过半行。
pub(crate) fn append(path: &Path, entry: &FlowLedgerEntry) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{line}")?;
    file.flush()?;
    Ok(())
}

/// 读某 slug 的全部条目。文件不存在→空；读坏→空 + 警告；坏行（半截/非法 JSON）跳过并计数。
pub(crate) fn query(path: &Path, slug: &str) -> (Vec<FlowLedgerEntry>, Option<String>) {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), None),
        Err(e) => {
            return (
                Vec::new(),
                Some(format!(
                    "流程台账 {} 读取失败（{e}），按空台账继续",
                    path.display()
                )),
            );
        }
    };

    let mut out = Vec::new();
    let mut bad = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // 完整 JSONL 行一定以 `}` 结尾；读者可能撞上写入瞬间读到半行，跳过更诚实。
        if !trimmed.ends_with('}') {
            bad += 1;
            continue;
        }
        match serde_json::from_str::<FlowLedgerEntry>(trimmed) {
            Ok(entry) if entry.slug == slug => out.push(entry),
            Ok(_) => {}
            Err(_) => bad += 1,
        }
    }

    let warning =
        (bad > 0).then(|| format!("流程台账 {} 有 {bad} 行无法解析，已跳过", path.display()));
    (out, warning)
}

/// 每个 stage 取最后一条（保持首次出现顺序），回答"各阶段现在停在哪一步"。
pub(crate) fn latest_by_stage(path: &Path, slug: &str) -> Vec<FlowLedgerEntry> {
    let (entries, _) = query(path, slug);
    let mut order: Vec<String> = Vec::new();
    let mut latest: std::collections::BTreeMap<String, FlowLedgerEntry> =
        std::collections::BTreeMap::new();
    for entry in entries {
        if !order.contains(&entry.stage) {
            order.push(entry.stage.clone());
        }
        latest.insert(entry.stage.clone(), entry);
    }
    order
        .into_iter()
        .filter_map(|stage| latest.remove(&stage))
        .collect()
}

/// 滚动：超过 `max` 行时原子重写只保留最近 `max` 条完整行。
pub(crate) fn trim(path: &Path, max: usize) -> std::io::Result<()> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let kept: Vec<&str> = raw
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && trimmed.ends_with('}')
        })
        .collect();
    if kept.len() <= max {
        return Ok(());
    }
    let tail = &kept[kept.len() - max..];
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    for line in tail {
        writeln!(tmp, "{line}")?;
    }
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(slug: &str, stage: &str, step: &str, state: FlowState) -> FlowLedgerEntry {
        FlowLedgerEntry::new(slug, FlowKind::Publish, stage, step, state, 1_700_000_000)
    }

    #[test]
    fn append_then_query_roundtrips_and_filters_by_slug() {
        let dir = tempfile::tempdir().unwrap();
        let p = path(dir.path());
        append(&p, &entry("demo", "package", "xhs", FlowState::Running)).unwrap();
        append(
            &p,
            &entry("demo", "publish", "xhs", FlowState::PackageReady),
        )
        .unwrap();
        append(&p, &entry("other", "publish", "xhs", FlowState::Published)).unwrap();

        let (rows, warn) = query(&p, "demo");
        assert!(warn.is_none());
        assert_eq!(rows.len(), 2, "只返回该 slug");
        assert_eq!(rows[0].schema_version, "flow-ledger/v1");
        assert_eq!(rows[1].state, FlowState::PackageReady);
    }

    #[test]
    fn missing_file_is_empty_without_warning() {
        let dir = tempfile::tempdir().unwrap();
        let (rows, warn) = query(&path(dir.path()), "demo");
        assert!(rows.is_empty());
        assert!(warn.is_none());
    }

    #[test]
    fn bad_lines_are_skipped_with_warning() {
        let dir = tempfile::tempdir().unwrap();
        let p = path(dir.path());
        append(&p, &entry("demo", "publish", "a", FlowState::Running)).unwrap();
        let mut raw = fs::read_to_string(&p).unwrap();
        raw.push_str("{\"slug\":\"demo\", \"broken\".\n"); // 半截/非法
        fs::write(&p, raw).unwrap();
        let (rows, warn) = query(&p, "demo");
        assert_eq!(rows.len(), 1, "坏行被跳过，好行保留");
        assert!(warn.unwrap().contains("无法解析"));
    }

    #[test]
    fn latest_by_stage_keeps_last_per_stage_in_first_seen_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = path(dir.path());
        append(&p, &entry("demo", "package", "a", FlowState::Running)).unwrap();
        append(&p, &entry("demo", "publish", "b", FlowState::Running)).unwrap();
        append(&p, &entry("demo", "package", "a", FlowState::PackageReady)).unwrap();
        let latest = latest_by_stage(&p, "demo");
        assert_eq!(latest.len(), 2);
        assert_eq!(latest[0].stage, "package");
        assert_eq!(
            latest[0].state,
            FlowState::PackageReady,
            "取该 stage 最后一条"
        );
        assert_eq!(latest[1].stage, "publish");
    }

    #[test]
    fn trim_keeps_only_the_most_recent_lines() {
        let dir = tempfile::tempdir().unwrap();
        let p = path(dir.path());
        for index in 0..10 {
            append(
                &p,
                &entry(
                    "demo",
                    "publish",
                    &format!("step-{index}"),
                    FlowState::Running,
                ),
            )
            .unwrap();
        }
        trim(&p, 3).unwrap();
        let (rows, _) = query(&p, "demo");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].step, "step-7");
        assert_eq!(rows[2].step, "step-9");
    }
}
