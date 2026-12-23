//! 产出之后的归档衔接、存档分级与全生命周期闭环（`moonpub archive|retention|loop`）。
//!
//! M0 骨架：三个命令族已注册、JSON 报告契约已定。只读子命令（`archive plan`
//! / `archive verify` / `retention scan` / `loop status|review|advice`）当前返回
//! 合法的空报告；`archive apply` / `retention apply` 缺 `--yes` 时拒绝且零写，
//! 带 `--yes` 时如实报 `action=not_implemented`（真正的归档与清理在 M1/M2 落地）。
//!
//! 边界：本模块只读本地事实源，不触碰渲染、封面、推送、平台实现与命令层，
//! 由 `tests/module_boundaries.rs` 的 `knowledge` 规则钉死。

mod cli;
mod model;

use std::path::Path;

use serde::Serialize;

use crate::error::AppError;

pub use cli::{ArchiveCommand, LoopCommand, RetentionCommand, RetentionWindow};
pub(crate) use cli::{parse_archive_command, parse_loop_command, parse_retention_command};
pub use model::{
    AdviceCandidate, AdviceStatus, ArchiveCategory, ArchiveEntry, ArchivePlan, Break, ContractKey,
    Destination, EvidenceLevel, Lifecycle, LinkRef, LoopReviewRecord, LoopStage, LoopStageRecord,
    RetentionItem, RetentionKind, RetentionReason, RetentionReport, RetentionTier, RetentionTotals,
};

const SCHEMA_VERSION: &str = "1";

#[derive(Serialize)]
struct ArchivePlanPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    entries: Vec<ArchiveEntry>,
    broken_links: Vec<String>,
    skipped_dataless: usize,
    next_command: &'static str,
    requires_confirmation: bool,
    redacted: bool,
}

#[derive(Serialize)]
struct ArchiveResultPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    confirmed: usize,
    skipped_already_archived: usize,
    skipped_dataless: usize,
    conflicts: usize,
    broken_links: Vec<String>,
    next_command: &'static str,
    requires_confirmation: bool,
    redacted: bool,
}

#[derive(Serialize)]
struct ArchiveVerifyPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    checked: usize,
    missing_fields: Vec<String>,
    broken_links: Vec<String>,
    duplicates: Vec<String>,
    next_command: &'static str,
    redacted: bool,
}

#[derive(Serialize)]
struct RetentionReportPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    totals: RetentionTotals,
    reclaimable_bytes: u64,
    skipped_dataless: usize,
    items: Vec<RetentionItem>,
    next_command: &'static str,
    requires_confirmation: bool,
    redacted: bool,
}

#[derive(Serialize)]
struct RetentionResultPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    deleted: usize,
    reclaimed_bytes: u64,
    skipped_dataless: usize,
    next_command: &'static str,
    redacted: bool,
}

#[derive(Serialize)]
struct LoopStatusPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    stages: Vec<LoopStageRecord>,
    breaks: Vec<Break>,
    next_command: &'static str,
    redacted: bool,
}

#[derive(Serialize)]
struct LoopReviewPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    window: &'static str,
    write: bool,
    path: Option<String>,
    records: Vec<LoopReviewRecord>,
    next_command: &'static str,
    requires_confirmation: bool,
    redacted: bool,
}

#[derive(Serialize)]
struct LoopAdvicePayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    candidates: Vec<AdviceCandidate>,
    next_command: &'static str,
    redacted: bool,
}

/// JSON 模式序列化 payload，文本模式返回人读摘要。
fn render<T: Serialize>(json_output: bool, payload: &T, text: String) -> Result<String, AppError> {
    if json_output {
        Ok(
            serde_json::to_string(payload)
                .expect("knowledge payload serialization should not fail"),
        )
    } else {
        Ok(text)
    }
}

/// 执行 `moonpub archive <plan|apply|verify>`。
pub fn run_archive(
    _articles_dir: &Path,
    command: &ArchiveCommand,
    json_output: bool,
) -> Result<String, AppError> {
    match command {
        ArchiveCommand::Plan { scope } => {
            let payload = ArchivePlanPayload {
                schema: "archive-plan/v1",
                version: SCHEMA_VERSION,
                action: "planned",
                entries: Vec::new(),
                broken_links: Vec::new(),
                skipped_dataless: 0,
                next_command: "moonpub archive verify --json",
                requires_confirmation: true,
                redacted: true,
            };
            let text = format!(
                "archive plan (skeleton): {} scope filter(s)\n  entries: 0\n  broken links: 0\n  skipped dataless: 0\n  next: moonpub archive verify --json",
                scope.len()
            );
            render(json_output, &payload, text)
        }
        ArchiveCommand::Apply { plan, yes } => {
            if !*yes {
                return Err(AppError::MissingValue(
                    "--yes (archive apply writes only after explicit confirmation)",
                ));
            }
            let payload = ArchiveResultPayload {
                schema: "archive-result/v1",
                version: SCHEMA_VERSION,
                action: "not_implemented",
                confirmed: 0,
                skipped_already_archived: 0,
                skipped_dataless: 0,
                conflicts: 0,
                broken_links: Vec::new(),
                next_command: "moonpub archive plan --json",
                requires_confirmation: false,
                redacted: true,
            };
            let text = format!(
                "archive apply (skeleton): nothing written for plan {}\n  the archive engine lands in M1; rerun `moonpub archive plan` once it does",
                plan.display()
            );
            render(json_output, &payload, text)
        }
        ArchiveCommand::Verify { scope } => {
            let payload = ArchiveVerifyPayload {
                schema: "archive-verify/v1",
                version: SCHEMA_VERSION,
                action: "reported",
                checked: 0,
                missing_fields: Vec::new(),
                broken_links: Vec::new(),
                duplicates: Vec::new(),
                next_command: "moonpub archive plan --json",
                redacted: true,
            };
            let text = format!(
                "archive verify (skeleton): {} scope filter(s)\n  checked: 0\n  missing fields: 0\n  broken links: 0\n  duplicates: 0",
                scope.len()
            );
            render(json_output, &payload, text)
        }
    }
}

/// 执行 `moonpub retention <scan|apply>`。
pub fn run_retention(
    _articles_dir: &Path,
    command: &RetentionCommand,
    json_output: bool,
) -> Result<String, AppError> {
    match command {
        RetentionCommand::Scan { root } => {
            let payload = RetentionReportPayload {
                schema: "retention-report/v1",
                version: SCHEMA_VERSION,
                action: "planned",
                totals: RetentionTotals::default(),
                reclaimable_bytes: 0,
                skipped_dataless: 0,
                items: Vec::new(),
                next_command: "moonpub retention scan --json",
                requires_confirmation: true,
                redacted: true,
            };
            let target = root
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "<articles>".to_owned());
            let text = format!(
                "retention scan (skeleton): root {target}\n  tiers: git=0 obsidian=0 discard=0 manual=0\n  reclaimable: 0 bytes\n  skipped dataless: 0"
            );
            render(json_output, &payload, text)
        }
        RetentionCommand::Apply { report, yes } => {
            if !*yes {
                return Err(AppError::MissingValue(
                    "--yes (retention apply deletes only after explicit confirmation)",
                ));
            }
            let payload = RetentionResultPayload {
                schema: "retention-result/v1",
                version: SCHEMA_VERSION,
                action: "not_implemented",
                deleted: 0,
                reclaimed_bytes: 0,
                skipped_dataless: 0,
                next_command: "moonpub retention scan --json",
                redacted: true,
            };
            let text = format!(
                "retention apply (skeleton): nothing deleted for report {}\n  the cleanup engine lands in M2; rerun `moonpub retention scan` once it does",
                report.display()
            );
            render(json_output, &payload, text)
        }
    }
}

/// 执行 `moonpub loop <status|review|advice>`。
pub fn run_loop(
    _articles_dir: &Path,
    command: &LoopCommand,
    json_output: bool,
) -> Result<String, AppError> {
    match command {
        LoopCommand::Status => {
            let payload = LoopStatusPayload {
                schema: "loop/v1",
                version: SCHEMA_VERSION,
                action: "reported",
                stages: Vec::new(),
                breaks: Vec::new(),
                next_command: "moonpub loop review --json",
                redacted: true,
            };
            let text = "loop status (skeleton): 0 stage records, 0 breaks".to_owned();
            render(json_output, &payload, text)
        }
        LoopCommand::Review { window, write } => {
            let action = if *write { "not_implemented" } else { "planned" };
            let payload = LoopReviewPayload {
                schema: "loop-review/v1",
                version: SCHEMA_VERSION,
                action,
                window: window.as_str(),
                write: *write,
                path: None,
                records: Vec::new(),
                next_command: "moonpub loop status --json",
                requires_confirmation: false,
                redacted: true,
            };
            let text = format!(
                "loop review (skeleton): window {}d, {} record(s); nothing written",
                window.days(),
                0
            );
            render(json_output, &payload, text)
        }
        LoopCommand::Advice => {
            let payload = LoopAdvicePayload {
                schema: "loop-advice/v1",
                version: SCHEMA_VERSION,
                action: "reported",
                candidates: Vec::new(),
                next_command: "moonpub loop status --json",
                redacted: true,
            };
            let text = "loop advice (skeleton): 0 candidate(s)".to_owned();
            render(json_output, &payload, text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn schema_of(output: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(output).expect("输出必须是合法 JSON");
        value["schema"]
            .as_str()
            .expect("输出必须带 schema 字段")
            .to_owned()
    }

    #[test]
    fn read_only_subcommands_emit_their_schema_with_empty_data() -> Result<(), AppError> {
        let root = Path::new("/tmp/articles");
        assert_eq!(
            schema_of(&run_archive(
                root,
                &ArchiveCommand::Plan { scope: vec![] },
                true
            )?),
            "archive-plan/v1"
        );
        assert_eq!(
            schema_of(&run_archive(
                root,
                &ArchiveCommand::Verify { scope: vec![] },
                true
            )?),
            "archive-verify/v1"
        );
        assert_eq!(
            schema_of(&run_retention(
                root,
                &RetentionCommand::Scan { root: None },
                true
            )?),
            "retention-report/v1"
        );
        assert_eq!(
            schema_of(&run_loop(root, &LoopCommand::Status, true)?),
            "loop/v1"
        );
        assert_eq!(
            schema_of(&run_loop(
                root,
                &LoopCommand::Review {
                    window: RetentionWindow::Days30,
                    write: false,
                },
                true
            )?),
            "loop-review/v1"
        );
        assert_eq!(
            schema_of(&run_loop(root, &LoopCommand::Advice, true)?),
            "loop-advice/v1"
        );
        Ok(())
    }

    #[test]
    fn archive_plan_json_reports_empty_plan_with_confirmation_flag() -> Result<(), AppError> {
        let output = run_archive(
            Path::new("/tmp/articles"),
            &ArchiveCommand::Plan {
                scope: vec!["writing/operations".to_owned()],
            },
            true,
        )?;
        let value: serde_json::Value = serde_json::from_str(&output).expect("合法 JSON");
        assert_eq!(value["schema"], "archive-plan/v1");
        assert_eq!(value["version"], "1");
        assert_eq!(value["action"], "planned");
        assert_eq!(value["entries"], serde_json::json!([]));
        assert_eq!(value["skipped_dataless"], 0);
        assert_eq!(value["requires_confirmation"], true);
        assert_eq!(value["redacted"], true);
        Ok(())
    }

    #[test]
    fn apply_without_yes_is_refused_and_writes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let plan = dir.path().join("plan.json");
        let err = run_archive(
            dir.path(),
            &ArchiveCommand::Apply {
                plan: plan.clone(),
                yes: false,
            },
            true,
        )
        .expect_err("缺 --yes 必须拒绝");
        assert!(matches!(err, AppError::MissingValue(_)), "{err:?}");
        let err = run_retention(
            dir.path(),
            &RetentionCommand::Apply {
                report: plan.clone(),
                yes: false,
            },
            true,
        )
        .expect_err("缺 --yes 必须拒绝");
        assert!(matches!(err, AppError::MissingValue(_)), "{err:?}");
        let entries: Vec<PathBuf> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert!(entries.is_empty(), "拒绝路径不得产生任何写入：{entries:?}");
    }

    #[test]
    fn apply_with_yes_is_honest_about_being_a_skeleton() -> Result<(), AppError> {
        let output = run_archive(
            Path::new("/tmp/articles"),
            &ArchiveCommand::Apply {
                plan: PathBuf::from("plan.json"),
                yes: true,
            },
            true,
        )?;
        let value: serde_json::Value = serde_json::from_str(&output).expect("合法 JSON");
        assert_eq!(value["schema"], "archive-result/v1");
        assert_eq!(value["action"], "not_implemented");
        assert_eq!(value["confirmed"], 0);
        Ok(())
    }

    #[test]
    fn text_mode_is_human_readable_and_never_json() -> Result<(), AppError> {
        let text = run_archive(
            Path::new("/tmp/articles"),
            &ArchiveCommand::Plan { scope: vec![] },
            false,
        )?;
        assert!(text.starts_with("archive plan"));
        assert!(serde_json::from_str::<serde_json::Value>(&text).is_err());
        let review = run_loop(
            Path::new("/tmp/articles"),
            &LoopCommand::Review {
                window: RetentionWindow::Days7,
                write: false,
            },
            false,
        )?;
        assert!(review.contains("window 7d"));
        assert!(review.contains("nothing written"));
        Ok(())
    }
}
