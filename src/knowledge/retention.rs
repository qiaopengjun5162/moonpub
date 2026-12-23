//! `retention scan|apply`：按 `policy::RULES` 分级、落封签报告、确认后只删
//! 超期且无引用的 `丢弃` 档派生产物。
//!
//! 口径：
//! - `scan` 只读扫描（唯一写入是 `<articles>/.moonpub/retention-report-*.json`
//!   封签报告）；遍历用 `system::read_dir_skipping` 跳过 dataless 占位符并计数。
//! - 引用事实取三处：markdown 归档 frontmatter 的 `links` / `external_id` /
//!   `source_ref`、已发布台账（只认 `Execution::Published`）、反馈记录。台账读入
//!   带警告（旧格式 / 链校验失败 / 解析失败）时按 fail-closed 降级：已读入的条目
//!   仍用于引用保护，报告记录 `ledger_warning`，所有原本要进 `丢弃` 的候选改判
//!   `待人工判定`（`basis=manual.ledger-untrusted`），不做删除判定；`apply` 遇到
//!   不可信台账且报告含 `丢弃` 项时整单拒绝。
//! - `apply` 先验签；缺 `--yes` 由调用方在进入这里之前拒绝（零写）。逐项复核：
//!   只处理 `丢弃` 档、`basis` 必须是策略表里的丢弃规则、凭据类永不删；出现
//!   `..` / 绝对路径一律拒绝；被引用项出现在待删清单 → 整单拒绝、零删（先收集
//!   全部待删项，再统一删除）。
//! - 保留期限按文件 mtime 年龄判定；mtime 读不到按年龄 0（fail-closed 不算超期）。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::AppError;
use crate::feedback::{feedback_path, load_records};
use crate::provenance;
use crate::publish_ledger::{Ledger, ledger_path, unix_now};
use crate::receipt::Execution;
use crate::system::{is_dataless_placeholder, read_dir_skipping};

use super::classify::{Classification, classify, downgrade_untrusted_ledger};
use super::frontmatter::ArchiveFrontmatter;
use super::model::{RetentionItem, RetentionTier, RetentionTotals};
use super::plan_store;
use super::policy::{
    MAX_ENTRIES, RetentionPeriod, RetentionRule, is_credential_basis, rule_by_basis,
};

const REPORT_KIND: &str = "retention-report";
const REPORT_SCHEMA: &str = "retention-report/v1";
const MAX_DEPTH: usize = 32;

/// `retention scan` 的结果：报告文件 + 明细（已截断到 top-N）。
#[derive(Debug)]
pub(crate) struct PlannedRetention {
    pub root: PathBuf,
    pub items: Vec<RetentionItem>,
    pub totals: RetentionTotals,
    pub reclaimable_bytes: u64,
    pub skipped_dataless: usize,
    pub total_items: usize,
    pub truncated_items: usize,
    pub credential_hints: Vec<String>,
    pub ledger_warning: Option<String>,
    pub seal: String,
    pub report_path: PathBuf,
}

/// `retention apply` 的结果计数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RetentionApplyOutcome {
    pub deleted: usize,
    pub reclaimed_bytes: u64,
    pub skipped_dataless: usize,
    pub skipped_not_due: usize,
    pub skipped_missing: usize,
    pub skipped_not_regular: usize,
}

/// 运行态引用证据：已读入的 `(slug, 证据标签)` 与台账读入警告。
type RuntimeEvidence = (Vec<(String, String)>, Option<String>);

/// 引用索引：markdown 链接指向 + 运行态证据（台账已发布 / 反馈记录）。
#[derive(Debug, Default)]
struct ReferenceIndex {
    /// (目标路径或别名, 引用来源相对路径)
    links: Vec<(String, String)>,
    /// (slug, 证据标签)
    slugs: Vec<(String, String)>,
    /// 台账不可信时的读入警告；`Some` 时所有 `丢弃` 候选降为 `待人工判定`。
    ledger_warning: Option<String>,
}

/// 扫描到的一个普通文件（符号链接与目录不在此列）。
#[derive(Debug)]
struct ScannedFile {
    rel: String,
    abs: PathBuf,
    size: u64,
    modified: Option<u64>,
}

#[derive(Debug, Default)]
struct WalkAcc {
    files: Vec<ScannedFile>,
    skipped_dataless: usize,
}

#[derive(Debug, Default)]
struct ScanAcc {
    items: Vec<RetentionItem>,
    totals: RetentionTotals,
    reclaimable_bytes: u64,
    credential_hints: Vec<String>,
    ledger_warning: Option<String>,
}

/// 报告落盘所需的摘要字段。
struct ScanSummary {
    scan_root: PathBuf,
    skipped_dataless: usize,
    total_items: usize,
    truncated_items: usize,
}

/// apply 时逐项复核用的事实快照。
struct ApplyContext {
    scan_root: PathBuf,
    base: PathBuf,
    index: ReferenceIndex,
    now: u64,
}

struct PendingDelete {
    abs: PathBuf,
    size: u64,
}

/// apply 从封签报告里读回的最小视图：只信任验签后的字段。
#[derive(Debug, Deserialize)]
struct ReportSnapshot {
    #[serde(default)]
    root: String,
    #[serde(default)]
    items: Vec<RetentionItem>,
    #[serde(default)]
    skipped_dataless: usize,
}

/// `retention scan`：遍历 `root`、分级、聚合并落封签报告。
pub(crate) fn retention_scan(
    root: &Path,
    articles_dir: &Path,
) -> Result<PlannedRetention, AppError> {
    retention_scan_with(root, articles_dir, &|path| is_dataless_placeholder(path))
}

fn retention_scan_with(
    root: &Path,
    articles_dir: &Path,
    skip: &dyn Fn(&Path) -> bool,
) -> Result<PlannedRetention, AppError> {
    let scan_root = resolve_root(root)?;
    let base = canonical_or(articles_dir);
    let index = collect_references(&base, skip)?;
    let now = unix_now().max(0) as u64;
    let mut walk = WalkAcc::default();
    walk_files(&scan_root, &scan_root, 0, skip, &mut walk);
    let mut acc = ScanAcc {
        ledger_warning: index.ledger_warning.clone(),
        ..Default::default()
    };
    for file in &walk.files {
        acc.record(file, &base, &index, now);
    }
    let total_items = acc.items.len();
    acc.items
        .sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    let truncated_items = total_items.saturating_sub(MAX_ENTRIES);
    acc.items.truncate(MAX_ENTRIES);
    acc.credential_hints.sort();
    let summary = ScanSummary {
        scan_root: scan_root.clone(),
        skipped_dataless: walk.skipped_dataless,
        total_items,
        truncated_items,
    };
    let (report_path, seal) = write_report(articles_dir, &summary, &acc)?;
    Ok(PlannedRetention {
        root: scan_root,
        items: acc.items,
        totals: acc.totals,
        reclaimable_bytes: acc.reclaimable_bytes,
        skipped_dataless: walk.skipped_dataless,
        total_items,
        truncated_items,
        credential_hints: acc.credential_hints,
        ledger_warning: acc.ledger_warning,
        seal,
        report_path,
    })
}

fn write_report(
    articles_dir: &Path,
    summary: &ScanSummary,
    acc: &ScanAcc,
) -> Result<(PathBuf, String), AppError> {
    let mut payload = json!({
        "schema": REPORT_SCHEMA,
        "version": "1",
        "action": "planned",
        "root": summary.scan_root.display().to_string(),
        "totals": acc.totals,
        "reclaimable_bytes": acc.reclaimable_bytes,
        "skipped_dataless": summary.skipped_dataless,
        "total_items": summary.total_items,
        "truncated_items": summary.truncated_items,
        "credential_hints": acc.credential_hints,
        "items": acc.items,
        "next_command": "moonpub retention apply --report <file> --yes --json",
        "requires_confirmation": true,
        "redacted": true,
    });
    if let Some(warning) = &acc.ledger_warning {
        payload["ledger_warning"] = json!(warning);
    }
    let (path, sealed) = plan_store::write_plan(articles_dir, REPORT_KIND, payload)?;
    let seal = sealed
        .get("seal")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok((path, seal))
}

impl ScanAcc {
    fn record(&mut self, file: &ScannedFile, base: &Path, index: &ReferenceIndex, now: u64) {
        let has_provenance = has_render_record(&file.abs);
        let classify_rel = slash_rel(base, &file.abs).unwrap_or_else(|| file.rel.clone());
        let referenced_by = references_for(index, &classify_rel);
        let classification = classify(&classify_rel, has_provenance, &referenced_by);
        let classification = if index.ledger_warning.is_some() {
            downgrade_untrusted_ledger(classification)
        } else {
            classification
        };
        bump_totals(&mut self.totals, classification.tier);
        if classification.credential {
            self.credential_hints.push(file.rel.clone());
        }
        if counts_reclaimable(&classification, &referenced_by, file.modified, now) {
            self.reclaimable_bytes = self.reclaimable_bytes.saturating_add(file.size);
        }
        self.items.push(RetentionItem {
            path: file.rel.clone(),
            kind: classification.kind,
            tier: classification.tier,
            reason: classification.reason,
            basis: classification.basis,
            size: file.size,
            referenced_by,
        });
    }
}

fn counts_reclaimable(
    classification: &Classification,
    referenced_by: &[String],
    modified: Option<u64>,
    now: u64,
) -> bool {
    classification.tier == RetentionTier::Discard
        && !classification.credential
        && referenced_by.is_empty()
        && is_due(&classification.basis, modified, now)
}

fn bump_totals(totals: &mut RetentionTotals, tier: RetentionTier) {
    match tier {
        RetentionTier::Git => totals.git += 1,
        RetentionTier::Obsidian => totals.obsidian += 1,
        RetentionTier::Discard => totals.discard += 1,
        RetentionTier::Manual => totals.manual += 1,
    }
}

fn is_due(basis: &str, modified: Option<u64>, now: u64) -> bool {
    let Some(rule) = rule_by_basis(basis) else {
        return false;
    };
    let age = modified.map(|m| now.saturating_sub(m)).unwrap_or(0);
    rule.period.is_due(age)
}

fn walk_files(
    root: &Path,
    dir: &Path,
    depth: usize,
    skip: &dyn Fn(&Path) -> bool,
    acc: &mut WalkAcc,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let (mut entries, dataless) = read_dir_skipping(dir, skip);
    acc.skipped_dataless += dataless;
    entries.sort();
    for path in entries {
        visit_scanned_entry(root, &path, depth, skip, acc);
    }
}

fn visit_scanned_entry(
    root: &Path,
    path: &Path,
    depth: usize,
    skip: &dyn Fn(&Path) -> bool,
    acc: &mut WalkAcc,
) {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    if meta.is_dir() {
        if should_descend(name) {
            walk_files(root, path, depth + 1, skip, acc);
        }
        return;
    }
    if meta.is_file() {
        record_scanned_file(root, path, &meta, &mut acc.files);
    }
}

fn record_scanned_file(
    root: &Path,
    path: &Path,
    meta: &fs::Metadata,
    files: &mut Vec<ScannedFile>,
) {
    let Some(rel) = slash_rel(root, path) else {
        return;
    };
    files.push(ScannedFile {
        rel,
        abs: path.to_path_buf(),
        size: meta.len(),
        modified: file_mtime(meta),
    });
}

/// 隐藏目录只下探 `.moonpub`（运行态事实）与 `.cards-*`（构建残留）；
/// 其余隐藏目录（`.git` 等）不是待分级产物。非隐藏目录（含 `target` /
/// `node_modules`）都下探，由规则表把它们判进 `丢弃`。
fn should_descend(name: &str) -> bool {
    if !name.starts_with('.') {
        return true;
    }
    name == ".moonpub" || name.starts_with(".cards-")
}

fn collect_references(
    base: &Path,
    skip: &dyn Fn(&Path) -> bool,
) -> Result<ReferenceIndex, AppError> {
    let mut markdown = Vec::new();
    collect_markdown(base, 0, skip, &mut markdown)?;
    markdown.sort();
    let mut raw_links = Vec::new();
    let mut aliases: Vec<(String, String)> = Vec::new();
    for path in &markdown {
        let raw = fs::read_to_string(path).map_err(|source| AppError::Io {
            path: path.clone(),
            source,
        })?;
        let rel = slash_rel(base, path).unwrap_or_default();
        let front = ArchiveFrontmatter::parse(&raw);
        for link in &front.links {
            raw_links.push((link.to_id.clone(), rel.clone()));
        }
        for alias in [front.external_id.as_deref(), front.source_ref.as_deref()]
            .into_iter()
            .flatten()
        {
            aliases.push((alias.to_owned(), rel.clone()));
        }
    }
    let links = raw_links
        .into_iter()
        .map(|(target, source)| (resolve_alias(&aliases, &target), source))
        .collect();
    let mut slugs = runtime_evidence_slugs(base)?;
    slugs.0.sort();
    Ok(ReferenceIndex {
        links,
        slugs: slugs.0,
        ledger_warning: slugs.1,
    })
}

fn resolve_alias(aliases: &[(String, String)], target: &str) -> String {
    let needle = target.trim();
    aliases
        .iter()
        .find(|(alias, _)| alias == needle)
        .map(|(_, rel)| rel.clone())
        .unwrap_or_else(|| needle.to_owned())
}

fn runtime_evidence_slugs(base: &Path) -> Result<RuntimeEvidence, AppError> {
    let mut out = Vec::new();
    let (ledger, warning) = Ledger::load(&ledger_path(base));
    for record in &ledger.entries {
        if record.execution == Execution::Published {
            out.push((
                record.slug.clone(),
                format!("ledger:{}:{}", record.slug, record.platform.id()),
            ));
        }
    }
    for record in load_records(&feedback_path(base))? {
        let tag = format!("feedback:{}:{}", record.slug, record.platform.id());
        out.push((record.slug, tag));
    }
    Ok((out, warning))
}

fn collect_markdown(
    dir: &Path,
    depth: usize,
    skip: &dyn Fn(&Path) -> bool,
    out: &mut Vec<PathBuf>,
) -> Result<(), AppError> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let (entries, _) = read_dir_skipping(dir, skip);
    for path in entries {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_markdown(&path, depth + 1, skip, out)?;
        } else if meta.is_file() && is_markdown(&path) {
            out.push(path);
        }
    }
    Ok(())
}

fn references_for(index: &ReferenceIndex, rel: &str) -> Vec<String> {
    let name = basename(rel);
    let stem = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    let mut refs = BTreeSet::new();
    for (target, source) in &index.links {
        let target = target.trim().trim_start_matches("./");
        if target == rel || target == name || target == stem {
            refs.insert(format!("link:{source}"));
        }
    }
    for (slug, tag) in &index.slugs {
        if slug_matches(slug, name, stem) {
            refs.insert(tag.clone());
        }
    }
    refs.into_iter().collect()
}

fn slug_matches(slug: &str, name: &str, stem: &str) -> bool {
    name == slug
        || stem == slug
        || stem
            .strip_prefix(slug)
            .is_some_and(|rest| rest.starts_with(['.', '-', '_']))
}

/// `retention apply`：验签后只删超期、无引用、策略表允许的 `丢弃` 档文件。
pub(crate) fn retention_apply(
    articles_dir: &Path,
    report_path: &Path,
) -> Result<RetentionApplyOutcome, AppError> {
    let value = plan_store::load_and_verify(report_path)?;
    let snapshot = parse_snapshot(&value)?;
    let scan_root = resolve_root(Path::new(&snapshot.root))?;
    let base = canonical_or(articles_dir);
    let index = collect_references(&base, &|path| is_dataless_placeholder(path))?;
    if let Some(warning) = &index.ledger_warning
        && snapshot
            .items
            .iter()
            .any(|item| item.tier == RetentionTier::Discard)
    {
        return Err(apply_err(format!(
            "publish ledger cannot be trusted for deletion: {warning}"
        )));
    }
    let now = unix_now().max(0) as u64;
    let ctx = ApplyContext {
        scan_root,
        base,
        index,
        now,
    };
    let mut outcome = RetentionApplyOutcome {
        skipped_dataless: snapshot.skipped_dataless,
        ..Default::default()
    };
    let mut pending = Vec::new();
    let mut seen = BTreeSet::new();
    for item in &snapshot.items {
        consider_item(item, &ctx, &mut outcome, &mut pending, &mut seen)?;
    }
    for delete in pending {
        fs::remove_file(&delete.abs).map_err(|source| AppError::Io {
            path: delete.abs.clone(),
            source,
        })?;
        outcome.deleted += 1;
        outcome.reclaimed_bytes = outcome.reclaimed_bytes.saturating_add(delete.size);
    }
    Ok(outcome)
}

fn parse_snapshot(value: &Value) -> Result<ReportSnapshot, AppError> {
    let schema = value
        .get("schema")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if schema != REPORT_SCHEMA {
        return Err(apply_err(format!(
            "report schema is `{schema}`, expected {REPORT_SCHEMA}"
        )));
    }
    let snapshot: ReportSnapshot = serde_json::from_value(value.clone())
        .map_err(|err| apply_err(format!("report items cannot be read: {err}")))?;
    if snapshot.root.trim().is_empty() {
        return Err(apply_err(
            "report has no root: rerun `moonpub retention scan`".to_owned(),
        ));
    }
    Ok(snapshot)
}

fn consider_item(
    item: &RetentionItem,
    ctx: &ApplyContext,
    outcome: &mut RetentionApplyOutcome,
    pending: &mut Vec<PendingDelete>,
    seen: &mut BTreeSet<PathBuf>,
) -> Result<(), AppError> {
    if item.tier != RetentionTier::Discard {
        return Ok(());
    }
    validate_discard_claim(item)?;
    let abs = safe_child(&ctx.scan_root, &item.path)?;
    let classify_rel = slash_rel(&ctx.base, &abs).unwrap_or_else(|| item.path.clone());
    let fresh = references_for(&ctx.index, &classify_rel);
    if !fresh.is_empty() {
        return Err(apply_err(format!(
            "{} is referenced by {}; refusing to delete a referenced item",
            item.path,
            fresh.join(", ")
        )));
    }
    if !seen.insert(abs.clone()) {
        return Ok(());
    }
    collect_delete(&abs, item, ctx, outcome, pending)
}

fn validate_discard_claim(item: &RetentionItem) -> Result<(), AppError> {
    if !item.referenced_by.is_empty() {
        return Err(apply_err(format!(
            "{} lists references ({}), but is marked discard; refusing an inconsistent report",
            item.path,
            item.referenced_by.join(", ")
        )));
    }
    if is_credential_basis(&item.basis) {
        return Err(apply_err(format!(
            "{} has credential basis {}; credentials are never deleted",
            item.path, item.basis
        )));
    }
    let Some(rule) = rule_by_basis(&item.basis) else {
        return Err(apply_err(format!(
            "{} has unknown basis {}; refusing to delete without a policy rule",
            item.path, item.basis
        )));
    };
    if !rule_allows_discard(item, rule) {
        return Err(apply_err(format!(
            "{} basis {} is not a discard rule; refusing an inconsistent report",
            item.path, item.basis
        )));
    }
    Ok(())
}

fn rule_allows_discard(item: &RetentionItem, rule: &RetentionRule) -> bool {
    !rule.credential
        && rule.tier == RetentionTier::Discard
        && rule.period != RetentionPeriod::Permanent
        && item.kind == rule.kind
        && item.reason.is_none()
}

/// 报告里的相对路径只允许普通路径段：`..`、绝对路径与根一律拒绝。
fn safe_child(root: &Path, rel: &str) -> Result<PathBuf, AppError> {
    if rel.trim().is_empty() || Path::new(rel).is_absolute() {
        return Err(apply_err(format!(
            "report path `{rel}` escapes the scan root"
        )));
    }
    let mut path = root.to_path_buf();
    for component in Path::new(rel).components() {
        match component {
            Component::Normal(part) => path.push(part),
            _ => {
                return Err(apply_err(format!(
                    "report path `{rel}` escapes the scan root"
                )));
            }
        }
    }
    Ok(path)
}

fn collect_delete(
    abs: &Path,
    item: &RetentionItem,
    ctx: &ApplyContext,
    outcome: &mut RetentionApplyOutcome,
    pending: &mut Vec<PendingDelete>,
) -> Result<(), AppError> {
    if is_dataless_placeholder(abs) {
        outcome.skipped_dataless += 1;
        return Ok(());
    }
    let meta = match fs::symlink_metadata(abs) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            outcome.skipped_missing += 1;
            return Ok(());
        }
        Err(source) => {
            return Err(AppError::Io {
                path: abs.to_path_buf(),
                source,
            });
        }
    };
    if !meta.file_type().is_file() {
        outcome.skipped_not_regular += 1;
        return Ok(());
    }
    if !is_due(&item.basis, file_mtime(&meta), ctx.now) {
        outcome.skipped_not_due += 1;
        return Ok(());
    }
    pending.push(PendingDelete {
        abs: abs.to_path_buf(),
        size: meta.len(),
    });
    Ok(())
}

fn resolve_root(raw: &Path) -> Result<PathBuf, AppError> {
    let meta = fs::metadata(raw).map_err(|source| AppError::Io {
        path: raw.to_path_buf(),
        source,
    })?;
    if !meta.is_dir() {
        return Err(AppError::InvalidConfig {
            key: "--root",
            value: raw.display().to_string(),
            expected: "an existing directory to scan",
        });
    }
    fs::canonicalize(raw).map_err(|source| AppError::Io {
        path: raw.to_path_buf(),
        source,
    })
}

fn canonical_or(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn has_render_record(path: &Path) -> bool {
    if !is_html(path) {
        return false;
    }
    matches!(provenance::load(&path.with_extension("md")), Ok(Some(_)))
}

fn file_mtime(meta: &fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
}

fn slash_rel(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    Some(
        rel.components()
            .map(|component| component.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

fn basename(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn is_html(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
}

fn apply_err(message: String) -> AppError {
    AppError::BuildFailed {
        step: "retention apply",
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::{RetentionKind, RetentionReason};
    use super::super::policy::{FALLBACK_BASIS, LEDGER_UNTRUSTED_BASIS};
    use super::*;
    use std::time::{Duration, SystemTime};

    use crate::feedback::{FeedbackRecord, append_record};
    use crate::publish_ledger::{Platform, PublishRecord};

    struct Fixture {
        _tmp: tempfile::TempDir,
        articles: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let tmp = tempfile::tempdir().expect("tempdir");
            let articles = tmp.path().join("workspace");
            fs::create_dir_all(&articles).expect("create workspace");
            Self {
                _tmp: tmp,
                articles,
            }
        }

        fn write(&self, rel: &str, body: &str) -> PathBuf {
            let path = self.articles.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create fixture dir");
            }
            fs::write(&path, body).expect("write fixture");
            path
        }
    }

    fn age_days(path: &Path, days: u64) {
        let file = fs::OpenOptions::new()
            .write(true)
            .open(path)
            .expect("open fixture for aging");
        let when = SystemTime::now() - Duration::from_secs(days * 86_400);
        file.set_modified(when).expect("set mtime");
    }

    fn find<'a>(planned: &'a PlannedRetention, path: &str) -> &'a RetentionItem {
        planned
            .items
            .iter()
            .find(|item| item.path == path)
            .unwrap_or_else(|| panic!("missing item {path}: {:?}", planned.items))
    }

    fn sealed_report(articles: &Path, items: Value) -> PathBuf {
        let root = fs::canonicalize(articles).expect("canonical root");
        let payload = json!({
            "schema": REPORT_SCHEMA,
            "version": "1",
            "action": "planned",
            "root": root.display().to_string(),
            "items": items,
            "skipped_dataless": 0,
        });
        let (path, _) =
            plan_store::write_plan(articles, REPORT_KIND, payload).expect("write sealed report");
        path
    }

    fn discard_item(path: &str, kind: &str, basis: &str, refs: &[&str]) -> Value {
        json!({
            "path": path,
            "kind": kind,
            "tier": "discard",
            "basis": basis,
            "size": 4,
            "referenced_by": refs,
        })
    }

    #[test]
    fn scan_classifies_source_and_derived_and_reports_reclaimable_bytes() {
        let fx = Fixture::new();
        fx.write("Inbox/note.md", "note");
        fx.write("writing/operations/2026-12-22.md", "op");
        let output = fx.write("output/x.html", "<h1>x</h1>");
        let target = fx.write("target/debug/bin", "bin");
        fx.write("src/main.rs", "fn main() {}");
        fx.write(".env", "DEMO=1\n");
        fx.write("ready/gzh.publish-copy.md", "copy");

        let planned = retention_scan(&fx.articles, &fx.articles).expect("scan");
        assert_eq!(
            planned.totals,
            RetentionTotals {
                git: 1,
                obsidian: 2,
                discard: 2,
                manual: 2,
            },
            "{:?}",
            planned.items
        );
        let expected_reclaim = fs::metadata(&output).expect("output meta").len()
            + fs::metadata(&target).expect("target meta").len();
        assert_eq!(planned.reclaimable_bytes, expected_reclaim);
        assert_eq!(planned.credential_hints, vec![".env".to_owned()]);
        assert_eq!(planned.total_items, 7);
        assert_eq!(planned.truncated_items, 0);
        assert_eq!(planned.skipped_dataless, 0);
        assert_eq!(
            planned.root,
            fs::canonicalize(&fx.articles).expect("canonical root")
        );
        assert_eq!(planned.seal.len(), 64);
        assert!(planned.report_path.is_file(), "{:?}", planned.report_path);

        let item = find(&planned, "output/x.html");
        assert_eq!(item.kind, RetentionKind::Derived);
        assert_eq!(item.tier, RetentionTier::Discard);
        assert_eq!(item.basis, "derived.output");
        assert!(item.reason.is_none());
        assert_eq!(find(&planned, "target/debug/bin").basis, "derived.output");

        let inbox = find(&planned, "Inbox/note.md");
        assert_eq!(inbox.kind, RetentionKind::Source);
        assert_eq!(inbox.tier, RetentionTier::Obsidian);
        assert_eq!(inbox.reason, Some(RetentionReason::OnlyCopy));
        assert_eq!(inbox.basis, "source.authored");
        assert_eq!(
            find(&planned, "writing/operations/2026-12-22.md").tier,
            RetentionTier::Obsidian
        );

        let source = find(&planned, "src/main.rs");
        assert_eq!(source.tier, RetentionTier::Git);
        assert_eq!(source.reason, Some(RetentionReason::OnlyCopy));
        assert_eq!(source.basis, "source.project");

        let env = find(&planned, ".env");
        assert_eq!(env.tier, RetentionTier::Manual);
        assert_eq!(env.basis, "runtime.credential");
        assert!(env.referenced_by.is_empty());

        let fallback = find(&planned, "ready/gzh.publish-copy.md");
        assert_eq!(fallback.tier, RetentionTier::Manual);
        assert_eq!(fallback.basis, FALLBACK_BASIS);
    }

    #[test]
    fn scan_uses_provenance_record_and_retention_period_for_due_items() {
        let fx = Fixture::new();
        fx.write("Articles/drafts/post.md", "# post");
        let html = fx.write("Articles/drafts/post.html", "<h1>post</h1>");
        fx.write(
            "Articles/drafts/post.render.json",
            r#"{"artifact_blake3":"aaa","renderer_version":"0.4.34","source_blake3":"bbb"}"#,
        );
        let old_bak = fx.write("artifacts/old.bak", "old");
        fx.write("artifacts/fresh.bak", "fresh");
        age_days(&old_bak, 8);

        let first = retention_scan(&fx.articles, &fx.articles).expect("scan");
        let html_item = find(&first, "Articles/drafts/post.html");
        assert_eq!(html_item.kind, RetentionKind::Derived);
        assert_eq!(html_item.tier, RetentionTier::Discard);
        assert_eq!(html_item.basis, "provenance.render-record");
        assert_eq!(
            find(&first, "Articles/drafts/post.md").tier,
            RetentionTier::Obsidian
        );
        let old_size = fs::metadata(&old_bak).expect("old bak meta").len();
        assert_eq!(
            first.reclaimable_bytes, old_size,
            "只有超期的 old.bak 应计入可回收：{:?}",
            first.items
        );

        age_days(&html, 8);
        let second = retention_scan(&fx.articles, &fx.articles).expect("rescan");
        let html_size = fs::metadata(&html).expect("html meta").len();
        assert_eq!(
            second.reclaimable_bytes,
            old_size + html_size,
            "超期后 provenance html 计入可回收，fresh.bak 仍不计：{:?}",
            second.items
        );
        assert_eq!(
            find(&second, "artifacts/fresh.bak").basis,
            "derived.build-artifact"
        );
    }

    #[test]
    fn apply_deletes_only_due_discard_and_reports_counts() {
        let fx = Fixture::new();
        let html = fx.write("output/x.html", "<h1>x</h1>");
        fx.write("Inbox/note.md", "note");
        fx.write("artifacts/fresh.bak", "fresh");
        let planned = retention_scan(&fx.articles, &fx.articles).expect("scan");
        let size = fs::metadata(&html).expect("html meta").len();

        let first = retention_apply(&fx.articles, &planned.report_path).expect("apply");
        assert_eq!(first.deleted, 1);
        assert_eq!(first.reclaimed_bytes, size);
        assert_eq!(first.skipped_not_due, 1);
        assert_eq!(first.skipped_missing, 0);
        assert_eq!(first.skipped_not_regular, 0);
        assert!(!html.exists(), "超期丢弃档应被删");
        assert!(fx.articles.join("Inbox/note.md").exists());
        assert!(fx.articles.join("artifacts/fresh.bak").exists());

        let second = retention_apply(&fx.articles, &planned.report_path).expect("re-apply");
        assert_eq!(second.deleted, 0);
        assert_eq!(second.reclaimed_bytes, 0);
        assert_eq!(second.skipped_missing, 1);
        assert_eq!(second.skipped_not_due, 1);
    }

    #[test]
    fn apply_refuses_when_a_discard_item_became_referenced() {
        let fx = Fixture::new();
        let linked = fx.write("output/linked.html", "<h1>linked</h1>");
        let planned = retention_scan(&fx.articles, &fx.articles).expect("scan");
        fx.write(
            "Inbox/ref.md",
            "---\nlinks: [\"output/linked.html\"]\n---\n\nref\n",
        );
        let err = retention_apply(&fx.articles, &planned.report_path)
            .expect_err("被引用的待删项必须拒绝");
        assert!(
            matches!(
                &err,
                AppError::BuildFailed { step, message }
                    if *step == "retention apply" && message.contains("referenced")
            ),
            "{err:?}"
        );
        assert!(linked.exists(), "拒绝路径不得删除任何文件");
    }

    #[test]
    fn apply_refuses_inconsistent_discard_claims() {
        let cases = [
            (
                "lists references",
                discard_item(
                    "output/x.html",
                    "derived",
                    "derived.output",
                    &["ledger:post:wechat"],
                ),
            ),
            (
                "credential basis",
                discard_item("output/x.html", "derived", "runtime.credential", &[]),
            ),
            (
                "unknown basis",
                discard_item("output/x.html", "derived", FALLBACK_BASIS, &[]),
            ),
            (
                "not a discard rule",
                discard_item("output/x.html", "derived", "source.authored", &[]),
            ),
            (
                "not a discard rule",
                discard_item("output/x.html", "source", "derived.output", &[]),
            ),
        ];
        for (needle, item) in cases {
            let fx = Fixture::new();
            let file = fx.write("output/x.html", "<h1>x</h1>");
            let report = sealed_report(&fx.articles, json!([item]));
            let err = retention_apply(&fx.articles, &report).expect_err("伪条目必须拒绝");
            assert!(
                matches!(&err, AppError::BuildFailed { message, .. } if message.contains(needle)),
                "{err:?}"
            );
            assert!(file.exists(), "拒绝路径不得删除文件（{needle}）");
        }
    }

    #[test]
    fn apply_refuses_tampered_report_and_keeps_files() {
        let fx = Fixture::new();
        let html = fx.write("output/x.html", "<h1>x</h1>");
        let planned = retention_scan(&fx.articles, &fx.articles).expect("scan");
        let raw = fs::read_to_string(&planned.report_path).expect("read report");
        let tampered = raw.replacen("derived.output", "derived.outputT", 1);
        assert_ne!(raw, tampered);
        fs::write(&planned.report_path, tampered).expect("tamper report");
        let err =
            retention_apply(&fx.articles, &planned.report_path).expect_err("篡改必须验签失败");
        assert!(matches!(err, AppError::BuildFailed { .. }), "{err:?}");
        assert!(html.exists(), "验签失败不得删除任何文件");
    }

    #[test]
    fn scan_counts_injected_dataless_placeholders() {
        let fx = Fixture::new();
        fx.write("Inbox/ghost.md", "ghost");
        fx.write("Inbox/note.md", "note");
        let skip =
            |path: &Path| path.file_name().and_then(|name| name.to_str()) == Some("ghost.md");
        let planned = retention_scan_with(&fx.articles, &fx.articles, &skip).expect("scan");
        assert_eq!(planned.skipped_dataless, 1);
        assert!(
            planned
                .items
                .iter()
                .all(|item| item.path != "Inbox/ghost.md"),
            "{:?}",
            planned.items
        );
        assert_eq!(planned.total_items, 1);
        let real = retention_scan(&fx.articles, &fx.articles).expect("real scan");
        assert_eq!(real.skipped_dataless, 0);
        assert!(
            real.items.iter().any(|item| item.path == "Inbox/ghost.md"),
            "不传 skip 谓词时普通文件会被扫描到：{:?}",
            real.items
        );
    }

    #[test]
    fn credential_files_are_hinted_never_deleted() {
        let fx = Fixture::new();
        let env = fx.write(".env", "DEMO=1\n");
        let pem = fx.write("certs/dev.pem", "demo");
        let image = fx.write(".moonpub/wechat-image/a.png", "png");
        let planned = retention_scan(&fx.articles, &fx.articles).expect("scan");
        assert_eq!(planned.totals.manual, 3);
        assert_eq!(planned.reclaimable_bytes, 0);
        assert_eq!(
            planned.credential_hints,
            vec![
                ".env".to_owned(),
                ".moonpub/wechat-image/a.png".to_owned(),
                "certs/dev.pem".to_owned(),
            ]
        );
        for item in &planned.items {
            assert_eq!(item.tier, RetentionTier::Manual, "{item:?}");
            assert_eq!(item.kind, RetentionKind::Source, "{item:?}");
            assert_eq!(item.basis, "runtime.credential", "{item:?}");
        }
        let outcome = retention_apply(&fx.articles, &planned.report_path).expect("apply");
        assert_eq!(outcome.deleted, 0);
        assert!(env.exists() && pem.exists() && image.exists());
    }

    #[test]
    fn publish_ledger_and_feedback_protect_matching_artifacts() {
        let fx = Fixture::new();
        let ledger_file = ledger_path(&fx.articles);
        fs::create_dir_all(ledger_file.parent().expect("ledger parent")).expect("create .moonpub");
        let mut ledger = Ledger::default();
        ledger.record(PublishRecord {
            slug: "post-1".to_owned(),
            platform: Platform::Wechat,
            execution: Execution::Published,
            url: None,
            detail: "published".to_owned(),
            at: 1,
        });
        ledger.save(&ledger_file).expect("save ledger");
        append_record(
            &feedback_path(&fx.articles),
            &FeedbackRecord {
                slug: "post-2".to_owned(),
                title: "post two".to_owned(),
                platform: Platform::Xhs,
                url: None,
                views: Some(10),
                likes: Some(1),
                comments: None,
                collects: None,
                shares: None,
                note: String::new(),
                recorded_at: 1,
            },
        )
        .expect("append feedback");

        let published = fx.write("output/post-1.html", "<h1>1</h1>");
        let measured = fx.write("output/post-2.html", "<h1>2</h1>");
        let unrelated = fx.write("output/unrelated.html", "<h1>3</h1>");
        let planned = retention_scan(&fx.articles, &fx.articles).expect("scan");

        let item = find(&planned, "output/post-1.html");
        assert_eq!(item.tier, RetentionTier::Obsidian);
        assert_eq!(item.reason, Some(RetentionReason::Published));
        assert_eq!(item.basis, "reference.protected");
        assert_eq!(item.referenced_by, vec!["ledger:post-1:wechat".to_owned()]);

        let item = find(&planned, "output/post-2.html");
        assert_eq!(item.tier, RetentionTier::Obsidian);
        assert_eq!(item.reason, Some(RetentionReason::Evidence));
        assert_eq!(item.basis, "reference.protected");
        assert_eq!(item.referenced_by, vec!["feedback:post-2:xhs".to_owned()]);

        let item = find(&planned, "output/unrelated.html");
        assert_eq!(item.tier, RetentionTier::Discard);
        assert_eq!(item.basis, "derived.output");
        assert!(item.referenced_by.is_empty());

        assert_eq!(
            find(&planned, ".moonpub/publish-ledger.json").basis,
            "evidence.runtime-record"
        );
        assert_eq!(
            find(&planned, ".moonpub/feedback.jsonl").basis,
            "evidence.runtime-record"
        );

        let unrelated_size = fs::metadata(&unrelated).expect("unrelated meta").len();
        assert_eq!(planned.reclaimable_bytes, unrelated_size);
        assert!(published.exists() && measured.exists());
    }

    fn write_legacy_ledger(articles: &Path, slug: &str) {
        let ledger_file = ledger_path(articles);
        fs::create_dir_all(ledger_file.parent().expect("ledger parent")).expect("create .moonpub");
        fs::write(
            &ledger_file,
            format!(
                r#"{{"entries":[{{"slug":"{slug}","platform":"wechat","execution":"published","detail":"published","at":1}}]}}"#
            ),
        )
        .expect("write legacy ledger");
    }

    #[test]
    fn untrusted_ledger_downgrades_discard_candidates_to_manual() {
        let fx = Fixture::new();
        write_legacy_ledger(&fx.articles, "post-1");
        let output = fx.write("output/x.html", "<h1>x</h1>");
        let published = fx.write("output/post-1.html", "<h1>1</h1>");
        let inbox = fx.write("Inbox/note.md", "note");

        let planned =
            retention_scan(&fx.articles, &fx.articles).expect("scan 应降级而不是整轮失败");
        let warning = planned
            .ledger_warning
            .clone()
            .expect("旧格式台账应带 ledger_warning");
        assert!(warning.contains("旧格式"), "{warning}");
        assert!(warning.contains("1 条"), "{warning}");
        assert_eq!(planned.totals.discard, 0, "{:?}", planned.items);
        assert_eq!(planned.reclaimable_bytes, 0);

        let item = find(&planned, "output/x.html");
        assert_eq!(item.tier, RetentionTier::Manual);
        assert_eq!(item.basis, LEDGER_UNTRUSTED_BASIS);
        assert!(item.reason.is_none());
        assert!(item.referenced_by.is_empty());

        let protected = find(&planned, "output/post-1.html");
        assert_eq!(protected.tier, RetentionTier::Obsidian);
        assert_eq!(protected.reason, Some(RetentionReason::Published));
        assert_eq!(
            find(&planned, "Inbox/note.md").tier,
            RetentionTier::Obsidian
        );

        let report: Value =
            serde_json::from_str(&fs::read_to_string(&planned.report_path).expect("read report"))
                .expect("report json");
        assert_eq!(report["ledger_warning"], warning);
        assert_eq!(report["totals"]["discard"], 0);

        // 报告里已无丢弃项：apply 是成功的零删除操作，不报错也不删文件
        let outcome = retention_apply(&fx.articles, &planned.report_path).expect("apply no-op");
        assert_eq!(outcome.deleted, 0);
        assert!(output.exists() && published.exists() && inbox.exists());
    }

    #[test]
    fn apply_refuses_discard_report_when_ledger_becomes_untrusted() {
        let fx = Fixture::new();
        let html = fx.write("output/x.html", "<h1>x</h1>");
        let planned = retention_scan(&fx.articles, &fx.articles).expect("scan");
        assert!(planned.ledger_warning.is_none());
        write_legacy_ledger(&fx.articles, "post-1");

        let err = retention_apply(&fx.articles, &planned.report_path)
            .expect_err("台账不可信时含丢弃项的报告必须整单拒绝");
        assert!(
            matches!(
                &err,
                AppError::BuildFailed { step, message }
                    if *step == "retention apply" && message.contains("cannot be trusted")
            ),
            "{err:?}"
        );
        assert!(html.exists(), "拒绝路径不得删除任何文件");
    }
}
