//! 产出之后的归档衔接、存档分级与全生命周期闭环（`moonpub archive|retention|loop`）。
//!
//! M1 已落地 `archive plan|apply|verify`：plan 只读并落封签计划文件（
//! `<articles>/.moonpub/archive-plan-*.json`），apply 需 `--yes` 并重新验签后
//! 幂等写 vault 与 `_archive_manifest.json`，verify 只读校验缺字段/断链/重复。
//! M2 已落地 `retention scan|apply`：scan 按 `policy::RULES` 四档分级并落封签报告
//! （`<articles>/.moonpub/retention-report-*.json`），apply 需 `--yes` 并重新验签、
//! 复核引用链后只删超期且无引用的 `丢弃` 档文件。M3 已落地 `loop status|review|advice`：
//! status 实时计算六环节与断点（不落盘），review 复用 `feedback::report` 且默认 dry-run、
//! `--write` 才落复盘文档，advice 只给「建议」/「待观察」候选（从不自动执行）。
//!
//! 边界：本模块只读本地事实源，不触碰渲染、封面、推送、平台实现与命令层，
//! 由 `tests/module_boundaries.rs` 的 `knowledge` 规则钉死。

mod archive;
mod classify;
mod cli;
mod directory_map;
mod frontmatter;
mod loopstage;
mod model;
mod plan_store;
mod policy;
mod retention;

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
    entries: Vec<archive::PlanEntry>,
    broken_links: Vec<String>,
    skipped_dataless: usize,
    plan_path: String,
    seal: String,
    next_command: String,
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
    next_command: String,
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
    requires_confirmation: bool,
    redacted: bool,
}

#[derive(Serialize)]
struct RetentionReportPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    root: String,
    totals: RetentionTotals,
    reclaimable_bytes: u64,
    skipped_dataless: usize,
    total_items: usize,
    truncated_items: usize,
    credential_hints: Vec<String>,
    items: Vec<RetentionItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ledger_warning: Option<String>,
    report_path: String,
    seal: String,
    next_command: String,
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
    skipped_not_due: usize,
    skipped_missing: usize,
    skipped_not_regular: usize,
    next_command: String,
    requires_confirmation: bool,
    redacted: bool,
}

#[derive(Serialize)]
struct LoopStatusPayload {
    schema: &'static str,
    version: &'static str,
    action: &'static str,
    stages: Vec<LoopStageRecord>,
    breaks: Vec<Break>,
    total_breaks: usize,
    truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    ledger_warning: Option<String>,
    next_command: &'static str,
    requires_confirmation: bool,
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
    next_command: String,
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
    requires_confirmation: bool,
    redacted: bool,
}

/// 缺 `--yes` 的越权拒绝：与成功输出同 schema 的外信封，但 `action=refused_needs_confirmation`、
/// 计数全为 0、`requires_confirmation=true`，并附上带 `--yes` 的可执行下一步。
fn refused_needs_confirmation<T: Serialize>(message: &'static str, payload: T) -> AppError {
    let payload_json = serde_json::to_string(&payload)
        .expect("knowledge refusal payload serialization should not fail");
    AppError::RefusedNeedsConfirmation {
        message,
        payload_json,
    }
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
    articles_dir: &Path,
    command: &ArchiveCommand,
    json_output: bool,
) -> Result<String, AppError> {
    match command {
        ArchiveCommand::Plan { scope } => run_archive_plan(articles_dir, scope, json_output),
        ArchiveCommand::Apply { plan, yes } => {
            run_archive_apply(articles_dir, plan, *yes, json_output)
        }
        ArchiveCommand::Verify { scope } => run_archive_verify(articles_dir, scope, json_output),
    }
}

fn run_archive_plan(
    articles_dir: &Path,
    scope: &[String],
    json_output: bool,
) -> Result<String, AppError> {
    let planned = archive::archive_plan(articles_dir, scope)?;
    let plan_path = planned.plan_path.display().to_string();
    let next_command = format!("moonpub archive apply --plan {plan_path} --yes --json");
    let payload = ArchivePlanPayload {
        schema: "archive-plan/v1",
        version: SCHEMA_VERSION,
        action: "planned",
        entries: planned.entries,
        broken_links: planned.broken_links,
        skipped_dataless: planned.skipped_dataless,
        plan_path,
        seal: planned.seal,
        next_command: next_command.clone(),
        requires_confirmation: true,
        redacted: true,
    };
    let text = format!(
        "archive plan: {} entries, {} broken link(s), {} skipped dataless\n  plan: {}\n  seal: {}\n  next: {next_command}",
        payload.entries.len(),
        payload.broken_links.len(),
        payload.skipped_dataless,
        payload.plan_path,
        payload.seal
    );
    render(json_output, &payload, text)
}

fn run_archive_apply(
    articles_dir: &Path,
    plan: &Path,
    yes: bool,
    json_output: bool,
) -> Result<String, AppError> {
    if !yes {
        let next_command = format!(
            "moonpub archive apply --plan {} --yes --json",
            plan.display()
        );
        return Err(refused_needs_confirmation(
            "archive apply requires --yes (writes only after explicit confirmation)",
            ArchiveResultPayload {
                schema: "archive-result/v1",
                version: SCHEMA_VERSION,
                action: "refused_needs_confirmation",
                confirmed: 0,
                skipped_already_archived: 0,
                skipped_dataless: 0,
                conflicts: 0,
                broken_links: Vec::new(),
                next_command,
                requires_confirmation: true,
                redacted: true,
            },
        ));
    }
    let outcome = archive::archive_apply(articles_dir, plan)?;
    let payload = ArchiveResultPayload {
        schema: "archive-result/v1",
        version: SCHEMA_VERSION,
        action: "applied",
        confirmed: outcome.confirmed,
        skipped_already_archived: outcome.skipped_already_archived,
        skipped_dataless: outcome.skipped_dataless,
        conflicts: outcome.conflicts,
        broken_links: outcome.broken_links,
        next_command: "moonpub archive verify --json".to_owned(),
        requires_confirmation: false,
        redacted: true,
    };
    let text = format!(
        "archive apply: {} confirmed, {} already archived, {} skipped dataless, {} conflict(s)\n  plan: {}\n  next: moonpub archive verify --json",
        payload.confirmed,
        payload.skipped_already_archived,
        payload.skipped_dataless,
        payload.conflicts,
        plan.display()
    );
    render(json_output, &payload, text)
}

fn run_archive_verify(
    articles_dir: &Path,
    scope: &[String],
    json_output: bool,
) -> Result<String, AppError> {
    let outcome = archive::archive_verify(articles_dir, scope)?;
    let payload = ArchiveVerifyPayload {
        schema: "archive-verify/v1",
        version: SCHEMA_VERSION,
        action: "reported",
        checked: outcome.checked,
        missing_fields: outcome.missing_fields,
        broken_links: outcome.broken_links,
        duplicates: outcome.duplicates,
        next_command: "moonpub archive plan --json",
        requires_confirmation: false,
        redacted: true,
    };
    let text = format!(
        "archive verify: {} checked\n  missing fields: {}\n  broken links: {}\n  duplicates: {}",
        payload.checked,
        payload.missing_fields.len(),
        payload.broken_links.len(),
        payload.duplicates.len()
    );
    render(json_output, &payload, text)
}

/// 执行 `moonpub retention <scan|apply>`。
pub fn run_retention(
    articles_dir: &Path,
    command: &RetentionCommand,
    json_output: bool,
) -> Result<String, AppError> {
    match command {
        RetentionCommand::Scan { root } => {
            run_retention_scan(articles_dir, root.as_deref(), json_output)
        }
        RetentionCommand::Apply { report, yes } => {
            run_retention_apply(articles_dir, report, *yes, json_output)
        }
    }
}

fn run_retention_scan(
    articles_dir: &Path,
    root: Option<&Path>,
    json_output: bool,
) -> Result<String, AppError> {
    let scan_root = root.unwrap_or(articles_dir);
    let planned = retention::retention_scan(scan_root, articles_dir)?;
    let report_path = planned.report_path.display().to_string();
    let next_command = format!("moonpub retention apply --report {report_path} --yes --json");
    let payload = RetentionReportPayload {
        schema: "retention-report/v1",
        version: SCHEMA_VERSION,
        action: "planned",
        root: planned.root.display().to_string(),
        totals: planned.totals,
        reclaimable_bytes: planned.reclaimable_bytes,
        skipped_dataless: planned.skipped_dataless,
        total_items: planned.total_items,
        truncated_items: planned.truncated_items,
        credential_hints: planned.credential_hints,
        items: planned.items,
        ledger_warning: planned.ledger_warning,
        report_path,
        seal: planned.seal,
        next_command: next_command.clone(),
        requires_confirmation: true,
        redacted: true,
    };
    let mut text = format!(
        "retention scan: {} item(s) ({} shown), {} bytes reclaimable\n  root: {}\n  tiers: git={} obsidian={} discard={} manual={}\n  skipped dataless: {}\n  credential hints: {}\n  report: {}\n  seal: {}\n  next: {next_command}",
        payload.total_items,
        payload.items.len(),
        payload.reclaimable_bytes,
        payload.root,
        payload.totals.git,
        payload.totals.obsidian,
        payload.totals.discard,
        payload.totals.manual,
        payload.skipped_dataless,
        payload.credential_hints.join(", "),
        payload.report_path,
        payload.seal,
    );
    if let Some(warning) = &payload.ledger_warning {
        text.push_str(&format!("\n  ledger warning: {warning}"));
    }
    render(json_output, &payload, text)
}

fn run_retention_apply(
    articles_dir: &Path,
    report: &Path,
    yes: bool,
    json_output: bool,
) -> Result<String, AppError> {
    if !yes {
        let next_command = format!(
            "moonpub retention apply --report {} --yes --json",
            report.display()
        );
        return Err(refused_needs_confirmation(
            "retention apply requires --yes (deletes only after explicit confirmation)",
            RetentionResultPayload {
                schema: "retention-result/v1",
                version: SCHEMA_VERSION,
                action: "refused_needs_confirmation",
                deleted: 0,
                reclaimed_bytes: 0,
                skipped_dataless: 0,
                skipped_not_due: 0,
                skipped_missing: 0,
                skipped_not_regular: 0,
                next_command,
                requires_confirmation: true,
                redacted: true,
            },
        ));
    }
    let outcome = retention::retention_apply(articles_dir, report)?;
    let payload = RetentionResultPayload {
        schema: "retention-result/v1",
        version: SCHEMA_VERSION,
        action: "applied",
        deleted: outcome.deleted,
        reclaimed_bytes: outcome.reclaimed_bytes,
        skipped_dataless: outcome.skipped_dataless,
        skipped_not_due: outcome.skipped_not_due,
        skipped_missing: outcome.skipped_missing,
        skipped_not_regular: outcome.skipped_not_regular,
        next_command: "moonpub retention scan --json".to_owned(),
        requires_confirmation: false,
        redacted: true,
    };
    let text = format!(
        "retention apply: {} deleted, {} bytes reclaimed\n  skipped: {} not due, {} missing, {} not regular, {} dataless\n  report: {}\n  next: moonpub retention scan --json",
        payload.deleted,
        payload.reclaimed_bytes,
        payload.skipped_not_due,
        payload.skipped_missing,
        payload.skipped_not_regular,
        payload.skipped_dataless,
        report.display()
    );
    render(json_output, &payload, text)
}

/// 执行 `moonpub loop <status|review|advice>`。
pub fn run_loop(
    articles_dir: &Path,
    command: &LoopCommand,
    json_output: bool,
) -> Result<String, AppError> {
    match command {
        LoopCommand::Status => run_loop_status(articles_dir, json_output),
        LoopCommand::Review { window, write } => {
            run_loop_review(articles_dir, *window, *write, json_output)
        }
        LoopCommand::Advice => run_loop_advice(articles_dir, json_output),
    }
}

fn run_loop_status(articles_dir: &Path, json_output: bool) -> Result<String, AppError> {
    let outcome = loopstage::loop_status(articles_dir)?;
    let payload = LoopStatusPayload {
        schema: "loop/v1",
        version: SCHEMA_VERSION,
        action: "reported",
        stages: outcome.stages,
        breaks: outcome.breaks,
        total_breaks: outcome.total_breaks,
        truncated: outcome.truncated,
        ledger_warning: outcome.ledger_warning,
        next_command: "moonpub loop review --json",
        requires_confirmation: false,
        redacted: true,
    };
    let mut text = format!(
        "loop status: {} stage(s), {} break(s){}",
        payload.stages.len(),
        payload.total_breaks,
        if payload.truncated {
            " (truncated)"
        } else {
            ""
        }
    );
    for stage in &payload.stages {
        text.push_str(&format!(
            "\n  stage {}: {} -> {} [{}]",
            stage.stage.id(),
            stage.artifact,
            stage.destination.id(),
            if stage.broken { "broken" } else { "ok" }
        ));
    }
    for gap in &payload.breaks {
        text.push_str(&format!(
            "\n  break {}: {} · {} (observed_at={})",
            gap.kind, gap.slug, gap.platform, gap.observed_at
        ));
    }
    if let Some(warning) = &payload.ledger_warning {
        text.push_str(&format!("\n  warning: {warning}"));
    }
    text.push_str("\n  next: moonpub loop review --json");
    render(json_output, &payload, text)
}

fn run_loop_review(
    articles_dir: &Path,
    window: RetentionWindow,
    write: bool,
    json_output: bool,
) -> Result<String, AppError> {
    let outcome = loopstage::loop_review(articles_dir, window, write)?;
    let path = outcome.path.display().to_string();
    let action = if write { "written" } else { "planned" };
    let next_command = if write {
        "moonpub loop status --json".to_owned()
    } else {
        format!(
            "moonpub loop review --window {} --write --json",
            window.as_str()
        )
    };
    let payload = LoopReviewPayload {
        schema: "loop-review/v1",
        version: SCHEMA_VERSION,
        action,
        window: window.as_str(),
        write,
        path: Some(path.clone()),
        records: outcome.records,
        next_command: next_command.clone(),
        requires_confirmation: !write,
        redacted: true,
    };
    let text = format!(
        "loop review: window {}d, {} record(s); {}\n  path: {}\n  next: {next_command}",
        window.days(),
        payload.records.len(),
        if write {
            "written"
        } else {
            "nothing written (add --write to write it)"
        },
        path
    );
    render(json_output, &payload, text)
}

fn run_loop_advice(articles_dir: &Path, json_output: bool) -> Result<String, AppError> {
    let outcome = loopstage::loop_advice(articles_dir)?;
    let payload = LoopAdvicePayload {
        schema: "loop-advice/v1",
        version: SCHEMA_VERSION,
        action: "reported",
        candidates: outcome.candidates,
        next_command: "moonpub loop status --json",
        requires_confirmation: false,
        redacted: true,
    };
    let mut text = format!(
        "loop advice: {} candidate(s) (suggestions only, never executed)",
        payload.candidates.len()
    );
    for candidate in &payload.candidates {
        text.push_str(&format!(
            "\n  [{}] {} — {}{}",
            candidate.status.id(),
            candidate.id,
            candidate.summary,
            if candidate.missing_evidence {
                " (missing evidence)"
            } else {
                ""
            }
        ));
    }
    render(json_output, &payload, text)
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

    /// ContractKey 外信封的六个必需键（design §2.2.2 D）；所有 knowledge `--json` 输出
    /// （含越权拒绝）必须带齐。
    const CONTRACT_KEYS: [&str; 6] = [
        "schema",
        "version",
        "action",
        "next_command",
        "requires_confirmation",
        "redacted",
    ];

    fn assert_envelope(value: &serde_json::Value, schema: &str) {
        assert_eq!(value["schema"], schema, "{value}");
        for key in CONTRACT_KEYS {
            assert!(value.get(key).is_some(), "{schema} 缺契约键 {key}");
        }
        assert_eq!(value["redacted"], true, "{schema} 的 redacted 必须为 true");
    }

    fn refusal_payload(err: &AppError) -> serde_json::Value {
        let AppError::RefusedNeedsConfirmation { payload_json, .. } = err else {
            panic!("期望 RefusedNeedsConfirmation，得到 {err:?}");
        };
        let value: serde_json::Value =
            serde_json::from_str(payload_json).expect("拒绝外信封必须是合法 JSON");
        let schema = value["schema"].as_str().unwrap_or_default().to_owned();
        assert_envelope(&value, &schema);
        value
    }

    #[test]
    fn every_json_payload_carries_the_contract_envelope_keys() -> Result<(), AppError> {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let outputs = [
            (
                run_archive(root, &ArchiveCommand::Plan { scope: vec![] }, true)?,
                "archive-plan/v1",
            ),
            (
                run_archive(root, &ArchiveCommand::Verify { scope: vec![] }, true)?,
                "archive-verify/v1",
            ),
            (
                run_retention(root, &RetentionCommand::Scan { root: None }, true)?,
                "retention-report/v1",
            ),
            (run_loop(root, &LoopCommand::Status, true)?, "loop/v1"),
            (
                run_loop(
                    root,
                    &LoopCommand::Review {
                        window: RetentionWindow::Days30,
                        write: false,
                    },
                    true,
                )?,
                "loop-review/v1",
            ),
            (
                run_loop(root, &LoopCommand::Advice, true)?,
                "loop-advice/v1",
            ),
        ];
        for (output, schema) in outputs {
            let value: serde_json::Value = serde_json::from_str(&output).expect("合法 JSON");
            assert_envelope(&value, schema);
        }
        Ok(())
    }

    #[test]
    fn read_only_subcommands_emit_their_schema_with_empty_data() -> Result<(), AppError> {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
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
        let dir = tempfile::tempdir().expect("tempdir");
        let output = run_archive(
            dir.path(),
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
        let plan_path = value["plan_path"].as_str().expect("plan_path 字符串");
        assert!(
            Path::new(plan_path).is_file(),
            "计划文件必须落盘：{plan_path}"
        );
        assert_eq!(value["seal"].as_str().map(str::len), Some(64));
        assert!(
            value["next_command"]
                .as_str()
                .is_some_and(|cmd| cmd.contains("archive apply --plan"))
        );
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
        let value = refusal_payload(&err);
        assert_eq!(value["schema"], "archive-result/v1");
        assert_eq!(value["action"], "refused_needs_confirmation");
        assert_eq!(value["requires_confirmation"], true);
        assert_eq!(value["confirmed"], 0);
        assert!(
            value["next_command"]
                .as_str()
                .is_some_and(|cmd| cmd.contains("archive apply --plan") && cmd.contains("--yes")),
            "{value}"
        );
        let err = run_retention(
            dir.path(),
            &RetentionCommand::Apply {
                report: plan,
                yes: false,
            },
            true,
        )
        .expect_err("缺 --yes 必须拒绝");
        let value = refusal_payload(&err);
        assert_eq!(value["schema"], "retention-result/v1");
        assert_eq!(value["action"], "refused_needs_confirmation");
        assert_eq!(value["requires_confirmation"], true);
        assert_eq!(value["deleted"], 0);
        assert!(
            value["next_command"].as_str().is_some_and(|cmd| cmd
                .contains("retention apply --report")
                && cmd.contains("--yes")),
            "{value}"
        );
        let entries: Vec<PathBuf> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert!(entries.is_empty(), "拒绝路径不得产生任何写入：{entries:?}");
    }

    #[test]
    fn apply_with_a_bad_plan_is_refused_and_writes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let plan = dir.path().join("plan.json");
        let err = run_archive(
            dir.path(),
            &ArchiveCommand::Apply {
                plan: plan.clone(),
                yes: true,
            },
            true,
        )
        .expect_err("坏计划必须拒绝");
        assert!(matches!(err, AppError::Io { .. }), "{err:?}");
        std::fs::write(&plan, "{not json").expect("write bad plan");
        let err = run_archive(dir.path(), &ArchiveCommand::Apply { plan, yes: true }, true)
            .expect_err("坏 JSON 计划必须拒绝");
        assert!(matches!(err, AppError::BuildFailed { .. }), "{err:?}");
        assert!(
            !dir.path().join(".moonpub").exists(),
            "拒绝路径不得创建 vault/计划产物"
        );
    }

    #[test]
    fn text_mode_is_human_readable_and_never_json() -> Result<(), AppError> {
        let dir = tempfile::tempdir().expect("tempdir");
        let text = run_archive(dir.path(), &ArchiveCommand::Plan { scope: vec![] }, false)?;
        assert!(text.starts_with("archive plan"));
        assert!(serde_json::from_str::<serde_json::Value>(&text).is_err());
        let review = run_loop(
            dir.path(),
            &LoopCommand::Review {
                window: RetentionWindow::Days7,
                write: false,
            },
            false,
        )?;
        assert!(review.contains("window 7d"));
        assert!(review.contains("nothing written"));
        let scan = run_retention(dir.path(), &RetentionCommand::Scan { root: None }, false)?;
        assert!(scan.starts_with("retention scan"), "{scan}");
        assert!(serde_json::from_str::<serde_json::Value>(&scan).is_err());
        Ok(())
    }

    #[test]
    fn retention_scan_json_reports_policy_fields_and_sealed_report() -> Result<(), AppError> {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let output = run_retention(root, &RetentionCommand::Scan { root: None }, true)?;
        let value: serde_json::Value = serde_json::from_str(&output).expect("合法 JSON");
        assert_eq!(value["schema"], "retention-report/v1");
        assert_eq!(value["version"], "1");
        assert_eq!(value["action"], "planned");
        assert_eq!(
            value["root"],
            root.canonicalize()
                .expect("canonical root")
                .display()
                .to_string()
        );
        assert_eq!(value["total_items"], 0);
        assert_eq!(value["truncated_items"], 0);
        assert_eq!(value["skipped_dataless"], 0);
        assert_eq!(value["credential_hints"], serde_json::json!([]));
        assert_eq!(value["requires_confirmation"], true);
        assert_eq!(value["redacted"], true);
        assert_eq!(value["seal"].as_str().map(str::len), Some(64));
        let report_path = value["report_path"].as_str().expect("report_path");
        assert!(Path::new(report_path).is_file(), "{report_path}");
        assert!(
            value["next_command"]
                .as_str()
                .is_some_and(|cmd| cmd.contains(report_path) && cmd.contains("--yes"))
        );
        Ok(())
    }
}
