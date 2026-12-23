//! `archive plan|apply|verify`：把带来源追溯 frontmatter 的条目衔接进 Obsidian vault。
//!
//! 口径：
//! - `plan` / `verify` 只读：plan 只在 `<articles>/.moonpub/` 写一份封签计划文件，
//!   不碰 vault；verify 什么都不写。
//! - `apply` 必须先通过 `plan_store::load_and_verify` 验签；缺 `--yes` 由调用方在
//!   进入这里之前拒绝，拒绝路径零写。
//! - 归档即冻结：目标已存在绝不覆盖（已归档跳过 / 冲突计数），归档副本的
//!   frontmatter 固定 `lifecycle: 存档` 并补 `archived_from`，正文夹在
//!   `<!-- archive:begin -->` / `<!-- archive:end -->` 标记之间。
//! - `_archive_manifest.json` 记幂等键与来源指纹，重复 apply 条目数不增。
//! - dataless 占位符只计数跳过、不读内容。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::AppError;
use crate::publish_ledger::unix_now;
use crate::receipt::sha256_hex;
use crate::system::{is_dataless_placeholder, read_dir_skipping};

use super::directory_map::DirectoryMap;
use super::frontmatter::ArchiveFrontmatter;
use super::model::{ArchiveCategory, ArchiveEntry, Lifecycle};
use super::plan_store;

const PLAN_KIND: &str = "archive-plan";
const PLAN_SCHEMA: &str = "archive-plan/v1";
const MANIFEST_NAME: &str = "_archive_manifest.json";
const MANIFEST_GENERATOR: &str = "moonpub archive apply";
const ARCHIVE_BEGIN: &str = "<!-- archive:begin -->";
const ARCHIVE_END: &str = "<!-- archive:end -->";
const MAX_DEPTH: usize = 32;

pub(crate) const ACTION_ARCHIVE: &str = "archive";
pub(crate) const ACTION_SOURCE_MISSING: &str = "source_missing";

/// 计划里的一条候选归档项：`action=archive` 才可执行，`source_missing` 进待人工判定。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PlanEntry {
    pub path: String,
    pub target: String,
    pub action: String,
    pub missing_fields: Vec<String>,
    pub idempotency_key: String,
    pub entry: Option<ArchiveEntry>,
}

/// `archive plan` 的结果。
#[derive(Debug)]
pub(crate) struct PlannedArchive {
    pub entries: Vec<PlanEntry>,
    pub broken_links: Vec<String>,
    pub skipped_dataless: usize,
    pub seal: String,
    pub plan_path: PathBuf,
}

/// `archive apply` 的结果计数。
#[derive(Debug)]
pub(crate) struct ArchiveApplyOutcome {
    pub confirmed: usize,
    pub skipped_already_archived: usize,
    pub skipped_dataless: usize,
    pub conflicts: usize,
    pub broken_links: Vec<String>,
}

/// `archive verify` 的只读校验结果。
#[derive(Debug)]
pub(crate) struct ArchiveVerifyOutcome {
    pub checked: usize,
    pub missing_fields: Vec<String>,
    pub broken_links: Vec<String>,
    pub duplicates: Vec<String>,
}

/// 候选文件的解析结果（源相对路径 + frontmatter 视图）。
struct Candidate {
    rel: String,
    front: ArchiveFrontmatter,
}

/// 收集时的范围选择器：路径前缀、glob 或类别中文名，多个选择器取并集。
#[derive(Debug)]
enum Selector {
    Category(ArchiveCategory),
    Path(String),
    Glob(String),
}

#[derive(Debug, Default)]
struct ScopeFilters {
    selectors: Vec<Selector>,
}

impl ScopeFilters {
    fn parse(scope: &[String]) -> Self {
        let selectors = scope.iter().map(|raw| parse_selector(raw)).collect();
        Self { selectors }
    }

    /// 只看路径/glob 部分的预筛，避免为范围外的文件读盘解析。
    /// 含类别选择器时不能预筛：类别在 frontmatter 里，必须读盘才知道。
    fn path_part_matches(&self, rel: &str) -> bool {
        if self.selectors.is_empty()
            || self
                .selectors
                .iter()
                .any(|selector| matches!(selector, Selector::Category(_)))
        {
            return true;
        }
        self.selectors.iter().any(|selector| match selector {
            Selector::Category(_) => true,
            Selector::Path(prefix) => path_matches(prefix, rel),
            Selector::Glob(pattern) => glob_match(pattern, rel),
        })
    }

    fn matches(&self, rel: &str, category: Option<ArchiveCategory>) -> bool {
        if self.selectors.is_empty() {
            return true;
        }
        self.selectors.iter().any(|selector| match selector {
            Selector::Category(want) => category == Some(*want),
            Selector::Path(prefix) => path_matches(prefix, rel),
            Selector::Glob(pattern) => glob_match(pattern, rel),
        })
    }
}

fn parse_selector(raw: &str) -> Selector {
    let trimmed = raw.trim();
    if let Some(category) = ArchiveCategory::parse(trimmed) {
        return Selector::Category(category);
    }
    if trimmed.contains('*') || trimmed.contains('?') {
        return Selector::Glob(trimmed.to_owned());
    }
    Selector::Path(normalize_scope(trimmed))
}

fn normalize_scope(raw: &str) -> String {
    let mut value = raw.trim().replace('\\', "/");
    while let Some(rest) = value.strip_prefix("./") {
        value = rest.to_owned();
    }
    let value = value.trim_end_matches('/');
    if value == "." {
        String::new()
    } else {
        value.to_owned()
    }
}

fn path_matches(prefix: &str, rel: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    rel == prefix
        || rel
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// `*` 匹配任意字符（含 `/`）、`?` 匹配单个字符，其余逐字相等。
pub(crate) fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            mark = t;
        } else if let Some(star_pos) = star {
            p = star_pos + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// 递归收集 `.md` 文件（跳过隐藏目录/文件与 `skip` 认账的占位符）。
fn walk_skipping(
    dir: &Path,
    depth: usize,
    skip: &dyn Fn(&Path) -> bool,
    out: &mut Vec<PathBuf>,
    skipped: &mut usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let (entries, dataless) = read_dir_skipping(dir, skip);
    *skipped += dataless;
    for path in entries {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            walk_skipping(&path, depth + 1, skip, out, skipped);
        } else if meta.is_file() && is_markdown(&path) {
            out.push(path);
        }
    }
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
}

fn slash_rel(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn collect_candidates(
    articles_dir: &Path,
    scope: &[String],
) -> Result<(Vec<Candidate>, usize), AppError> {
    collect_candidates_with(articles_dir, scope, &|path| is_dataless_placeholder(path))
}

fn collect_candidates_with(
    articles_dir: &Path,
    scope: &[String],
    skip: &dyn Fn(&Path) -> bool,
) -> Result<(Vec<Candidate>, usize), AppError> {
    let filters = ScopeFilters::parse(scope);
    let mut files = Vec::new();
    let mut skipped_dataless = 0usize;
    walk_skipping(articles_dir, 0, skip, &mut files, &mut skipped_dataless);
    files.sort();
    let mut candidates = Vec::new();
    for path in files {
        let rel = slash_rel(articles_dir, &path);
        if !filters.path_part_matches(&rel) {
            continue;
        }
        let raw = fs::read_to_string(&path).map_err(|source| AppError::Io {
            path: path.clone(),
            source,
        })?;
        let front = ArchiveFrontmatter::parse(&raw);
        if filters.matches(&rel, front.category) {
            candidates.push(Candidate { rel, front });
        }
    }
    Ok((candidates, skipped_dataless))
}

fn known_ids(candidates: &[Candidate]) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for candidate in candidates {
        ids.insert(candidate.rel.clone());
        if let Some(external_id) = &candidate.front.external_id {
            ids.insert(external_id.clone());
        }
        if let Some(source_ref) = &candidate.front.source_ref {
            ids.insert(source_ref.clone());
        }
    }
    ids
}

fn link_exists(
    to_id: &str,
    ids: &BTreeSet<String>,
    articles_dir: &Path,
    vault_root: &Path,
) -> bool {
    if to_id.starts_with("http://") || to_id.starts_with("https://") {
        // 外链不在离线计划里探测（归档/校验不触网）。
        return true;
    }
    ids.contains(to_id) || articles_dir.join(to_id).exists() || vault_root.join(to_id).exists()
}

fn broken_links(candidates: &[Candidate], articles_dir: &Path, vault_root: &Path) -> Vec<String> {
    let ids = known_ids(candidates);
    let mut broken = BTreeSet::new();
    for candidate in candidates {
        for link in &candidate.front.links {
            if !link_exists(&link.to_id, &ids, articles_dir, vault_root) {
                broken.insert(format!("{} -> {}", candidate.rel, link.to_id));
            }
        }
    }
    broken.into_iter().collect()
}

fn plan_entry(candidate: &Candidate, map: &DirectoryMap) -> PlanEntry {
    let key = candidate.front.idempotency_key(&candidate.rel);
    let issues = candidate.front.validate();
    if issues.is_empty()
        && let Some(entry) = candidate.front.to_entry()
    {
        let file_name = candidate
            .rel
            .rsplit('/')
            .next()
            .unwrap_or(candidate.rel.as_str());
        let target = format!(
            "{}/{}",
            map.target_dir(entry.category, &candidate.rel),
            file_name
        );
        return PlanEntry {
            path: candidate.rel.clone(),
            target,
            action: ACTION_ARCHIVE.to_owned(),
            missing_fields: Vec::new(),
            idempotency_key: key,
            entry: Some(entry),
        };
    }
    PlanEntry {
        path: candidate.rel.clone(),
        target: String::new(),
        action: ACTION_SOURCE_MISSING.to_owned(),
        missing_fields: issues,
        idempotency_key: key,
        entry: None,
    }
}

/// `archive plan`：收集范围条目、校验 frontmatter、检测断链、落封签计划文件。
pub(crate) fn archive_plan(
    articles_dir: &Path,
    scope: &[String],
) -> Result<PlannedArchive, AppError> {
    let map = DirectoryMap::from_env(articles_dir)?;
    plan_with(articles_dir, scope, &map, &|path| {
        is_dataless_placeholder(path)
    })
}

fn plan_with(
    articles_dir: &Path,
    scope: &[String],
    map: &DirectoryMap,
    skip: &dyn Fn(&Path) -> bool,
) -> Result<PlannedArchive, AppError> {
    let (candidates, skipped_dataless) = collect_candidates_with(articles_dir, scope, skip)?;
    let entries: Vec<PlanEntry> = candidates
        .iter()
        .map(|candidate| plan_entry(candidate, map))
        .collect();
    let broken = broken_links(&candidates, articles_dir, &map.vault_root);
    let payload = json!({
        "schema": PLAN_SCHEMA,
        "version": "1",
        "action": "planned",
        "entries": entries.clone(),
        "broken_links": broken.clone(),
        "skipped_dataless": skipped_dataless,
        "next_command": "moonpub archive apply --plan <file> --yes --json",
        "requires_confirmation": true,
        "redacted": true,
    });
    let (plan_path, sealed) = plan_store::write_plan(articles_dir, PLAN_KIND, payload)?;
    let seal = sealed
        .get("seal")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok(PlannedArchive {
        entries,
        broken_links: broken,
        skipped_dataless,
        seal,
        plan_path,
    })
}

/// 归档清单里的一条记录：幂等键 + 来源指纹 + 目标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ManifestRecord {
    idempotency_key: String,
    source: String,
    source_ref: String,
    source_path: String,
    source_sha256: String,
    target: String,
    archived_at: i64,
}

/// `<vault>/_archive_manifest.json`：已归档条目的事实清单。
#[derive(Debug, Default, Serialize, Deserialize)]
struct ArchiveManifest {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    generated_by: String,
    #[serde(default)]
    entries: Vec<ManifestRecord>,
}

/// 通过两阶段检查、待落盘的一条归档写入。
struct PendingWrite {
    record: ManifestRecord,
    target_abs: PathBuf,
    rendered: String,
}

fn load_manifest(vault_root: &Path) -> Result<ArchiveManifest, AppError> {
    let path = vault_root.join(MANIFEST_NAME);
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ArchiveManifest::default());
        }
        Err(source) => return Err(AppError::Io { path, source }),
    };
    serde_json::from_str::<ArchiveManifest>(&raw).map_err(|err| AppError::BuildFailed {
        step: "archive apply",
        message: format!(
            "archive manifest {} is corrupt ({err}); refusing to touch the archive because existing records cannot be verified",
            path.display()
        ),
    })
}

/// 已归档条目的事实视图（供 `loop` 闭环计算「输出 × 存档」差集）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArchivedRecord {
    pub source_path: String,
    pub target: String,
}

/// 读取 vault 归档清单；文件不存在算空清单，损坏则拒绝（fail-closed）。
pub(crate) fn archived_records(vault_root: &Path) -> Result<Vec<ArchivedRecord>, AppError> {
    let manifest = load_manifest(vault_root)?;
    Ok(manifest
        .entries
        .into_iter()
        .map(|record| ArchivedRecord {
            source_path: record.source_path,
            target: record.target,
        })
        .collect())
}

fn save_manifest(vault_root: &Path, manifest: &ArchiveManifest) -> Result<(), AppError> {
    let path = vault_root.join(MANIFEST_NAME);
    fs::create_dir_all(vault_root).map_err(|source| AppError::Io {
        path: vault_root.to_path_buf(),
        source,
    })?;
    let mut body = serde_json::to_string_pretty(manifest).map_err(|err| AppError::Io {
        path: path.clone(),
        source: std::io::Error::other(err.to_string()),
    })?;
    body.push('\n');
    fs::write(&path, body).map_err(|source| AppError::Io { path, source })
}

/// `archive apply`：验签、只执行计划内可执行项、冻结写 vault、幂等跳过已归档项。
pub(crate) fn archive_apply(
    articles_dir: &Path,
    plan_path: &Path,
) -> Result<ArchiveApplyOutcome, AppError> {
    let map = DirectoryMap::from_env(articles_dir)?;
    apply_with_map(articles_dir, plan_path, &map)
}

fn apply_with_map(
    articles_dir: &Path,
    plan_path: &Path,
    map: &DirectoryMap,
) -> Result<ArchiveApplyOutcome, AppError> {
    let plan = plan_store::load_and_verify(plan_path)?;
    let schema = plan
        .get("schema")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if schema != PLAN_SCHEMA {
        return Err(apply_err(format!(
            "{} is `{schema}`, expected {PLAN_SCHEMA}",
            plan_path.display()
        )));
    }
    let entries: Vec<PlanEntry> = serde_json::from_value(
        plan.get("entries")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )
    .map_err(|err| apply_err(format!("plan entries cannot be read: {err}")))?;
    let broken_links: Vec<String> = serde_json::from_value(
        plan.get("broken_links")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    )
    .map_err(|err| apply_err(format!("plan broken_links cannot be read: {err}")))?;
    let planned_dataless = plan
        .get("skipped_dataless")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let mut manifest = load_manifest(&map.vault_root)?;
    let archived_keys: BTreeSet<String> = manifest
        .entries
        .iter()
        .map(|record| record.idempotency_key.clone())
        .collect();
    let mut outcome = ArchiveApplyOutcome {
        confirmed: 0,
        skipped_already_archived: 0,
        skipped_dataless: planned_dataless,
        conflicts: 0,
        broken_links,
    };
    let mut writes: Vec<PendingWrite> = Vec::new();
    for item in &entries {
        classify_for_apply(
            item,
            articles_dir,
            &map.vault_root,
            &archived_keys,
            &mut outcome,
            &mut writes,
        )?;
    }
    for write in writes {
        commit_write(write, &mut manifest)?;
        outcome.confirmed += 1;
    }
    if outcome.confirmed > 0 {
        manifest.schema_version = 1;
        manifest.generated_by = MANIFEST_GENERATOR.to_owned();
        save_manifest(&map.vault_root, &manifest)?;
    }
    Ok(outcome)
}

fn classify_for_apply(
    item: &PlanEntry,
    articles_dir: &Path,
    vault_root: &Path,
    archived_keys: &BTreeSet<String>,
    outcome: &mut ArchiveApplyOutcome,
    writes: &mut Vec<PendingWrite>,
) -> Result<(), AppError> {
    let Some(entry) = &item.entry else {
        return Ok(()); // 待人工项不执行
    };
    if item.action != ACTION_ARCHIVE {
        return Ok(());
    }
    if archived_keys.contains(&item.idempotency_key) {
        outcome.skipped_already_archived += 1;
        return Ok(());
    }
    let source_abs = articles_dir.join(&item.path);
    let target_abs = vault_root.join(&item.target);
    if is_dataless_placeholder(&source_abs) || is_dataless_placeholder(&target_abs) {
        outcome.skipped_dataless += 1;
        return Ok(());
    }
    if target_abs.exists()
        || writes
            .iter()
            .any(|pending| pending.target_abs == target_abs)
    {
        outcome.conflicts += 1;
        return Ok(());
    }
    let raw = fs::read_to_string(&source_abs).map_err(|source| AppError::Io {
        path: source_abs.clone(),
        source,
    })?;
    let rendered = render_archived_page(&raw, &item.path);
    let record = ManifestRecord {
        idempotency_key: item.idempotency_key.clone(),
        source: entry.source.clone(),
        source_ref: entry.source_ref.clone(),
        source_path: item.path.clone(),
        source_sha256: sha256_hex(raw.as_bytes()),
        target: item.target.clone(),
        archived_at: unix_now(),
    };
    writes.push(PendingWrite {
        record,
        target_abs,
        rendered,
    });
    Ok(())
}

fn commit_write(write: PendingWrite, manifest: &mut ArchiveManifest) -> Result<(), AppError> {
    if let Some(parent) = write.target_abs.parent() {
        fs::create_dir_all(parent).map_err(|source| AppError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(&write.target_abs, write.rendered).map_err(|source| AppError::Io {
        path: write.target_abs.clone(),
        source,
    })?;
    manifest.entries.push(write.record);
    Ok(())
}

/// 归档副本：frontmatter 固定 `lifecycle: 存档` 并补 `archived_from`，正文夹在
/// `archive:begin` / `archive:end` 标记之间（与 `wiki` 的 marker 范式同源）。
fn render_archived_page(raw: &str, source_rel: &str) -> String {
    let (mut lines, body) = split_frontmatter(raw);
    lines.retain(|line| {
        let trimmed = line.trim_start();
        !trimmed.starts_with("lifecycle:") && !trimmed.starts_with("archived_from:")
    });
    lines.push(format!("lifecycle: {}", Lifecycle::Archived.as_str()));
    lines.push(format!("archived_from: {}", yaml_quoted(source_rel)));
    let mut out = String::new();
    out.push_str("---\n");
    for line in &lines {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("---\n\n");
    out.push_str("<!-- Generated by `moonpub archive apply`; edits between the markers are overwritten. -->\n");
    out.push_str(ARCHIVE_BEGIN);
    out.push('\n');
    out.push_str(body.trim_end());
    out.push('\n');
    out.push_str(ARCHIVE_END);
    out.push('\n');
    out
}

fn split_frontmatter(raw: &str) -> (Vec<String>, &str) {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim_start();
    if let Some(rest) = text.strip_prefix("---")
        && let Some(pos) = rest.find("\n---")
    {
        let lines = rest[..pos]
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect();
        return (lines, rest[pos + 4..].trim_start());
    }
    (Vec::new(), text)
}

fn yaml_quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `archive verify`：只读校验缺字段、断链与重复归档条目。
pub(crate) fn archive_verify(
    articles_dir: &Path,
    scope: &[String],
) -> Result<ArchiveVerifyOutcome, AppError> {
    let map = DirectoryMap::from_env(articles_dir)?;
    verify_with_map(articles_dir, scope, &map)
}

fn verify_with_map(
    articles_dir: &Path,
    scope: &[String],
    map: &DirectoryMap,
) -> Result<ArchiveVerifyOutcome, AppError> {
    let (candidates, _skipped_dataless) = collect_candidates(articles_dir, scope)?;
    let mut missing_fields = Vec::new();
    let mut key_counts: BTreeMap<String, usize> = BTreeMap::new();
    for candidate in &candidates {
        for issue in candidate.front.validate() {
            missing_fields.push(format!("{}: {issue}", candidate.rel));
        }
        *key_counts
            .entry(candidate.front.idempotency_key(&candidate.rel))
            .or_default() += 1;
    }
    let mut duplicates: BTreeSet<String> = key_counts
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(key, _)| key)
        .collect();
    let manifest = load_manifest(&map.vault_root)?;
    let mut manifest_counts: BTreeMap<String, usize> = BTreeMap::new();
    for record in &manifest.entries {
        *manifest_counts
            .entry(record.idempotency_key.clone())
            .or_default() += 1;
    }
    duplicates.extend(
        manifest_counts
            .into_iter()
            .filter(|(_, count)| *count > 1)
            .map(|(key, _)| key),
    );
    let broken = broken_links(&candidates, articles_dir, &map.vault_root);
    Ok(ArchiveVerifyOutcome {
        checked: candidates.len(),
        missing_fields,
        broken_links: broken,
        duplicates: duplicates.into_iter().collect(),
    })
}

fn apply_err(message: String) -> AppError {
    AppError::BuildFailed {
        step: "archive apply",
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;

    fn write_fixture(root: &Path, rel: &str, body: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir fixture");
        }
        fs::write(path, body).expect("write fixture");
    }

    fn operation_md(external_id: &str, links: &str) -> String {
        format!(
            "---\n\
             category: 操作记录\n\
             source: operation-record\n\
             external_id: {external_id}\n\
             source_ref: writing/operations/2026-12-22.md\n\
             created: 2026-12-22\n\
             lifecycle: 工作\n\
             evidence_level: B\n\
             links: {links}\n\
             ---

# 操作记录

正文第一段。
"
        )
    }

    fn draft_md() -> &'static str {
        "---\n\
         category: 成稿\n\
         source: manual\n\
         source_ref: Articles/drafts/post.md\n\
         created: 2026-12-22\n\
         lifecycle: 工作\n\
         ---\n\n# 成稿\n"
    }

    struct Fixture {
        _tmp: tempfile::TempDir,
        articles: PathBuf,
        vault: PathBuf,
        map: DirectoryMap,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().expect("tempdir");
        let articles = tmp.path().join("articles");
        let vault = tmp.path().join("vault");
        fs::create_dir_all(&articles).expect("articles dir");
        let vault_str = vault.display().to_string();
        let map = DirectoryMap::from_lookup(&articles, Some(&vault_str), "").expect("lookup map");
        Fixture {
            _tmp: tmp,
            articles,
            vault,
            map,
        }
    }

    fn owned(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn run_plan(fixture: &Fixture, scope: &[&str]) -> PlannedArchive {
        let scope = owned(scope);
        plan_with(&fixture.articles, &scope, &fixture.map, &|path| {
            is_dataless_placeholder(path)
        })
        .expect("plan")
    }

    #[test]
    fn plan_apply_verify_round_trip_is_idempotent() {
        let fixture = fixture();
        write_fixture(
            &fixture.articles,
            "writing/operations/2026-12-22.md",
            &operation_md("op-1", "[]"),
        );
        let planned = run_plan(&fixture, &["writing/operations"]);
        assert_eq!(planned.entries.len(), 1);
        let entry = &planned.entries[0];
        assert_eq!(entry.action, ACTION_ARCHIVE);
        assert_eq!(entry.target, "30-INDEX/operations/2026-12-22.md");
        assert_eq!(entry.idempotency_key, "operation-record:op-1");
        assert!(entry.missing_fields.is_empty());
        assert_eq!(planned.seal.len(), 64);
        assert!(planned.plan_path.exists());

        let outcome =
            apply_with_map(&fixture.articles, &planned.plan_path, &fixture.map).expect("apply");
        assert_eq!(outcome.confirmed, 1);
        assert_eq!(outcome.skipped_already_archived, 0);
        assert_eq!(outcome.conflicts, 0);
        let archived = fixture.vault.join("30-INDEX/operations/2026-12-22.md");
        let text = fs::read_to_string(&archived).expect("archived copy");
        assert!(text.contains("lifecycle: 存档"), "{text}");
        assert!(text.contains("archived_from: \"writing/operations/2026-12-22.md\""));
        assert!(text.contains(ARCHIVE_BEGIN) && text.contains(ARCHIVE_END));
        assert!(text.contains("正文第一段。"));
        let manifest_raw = fs::read_to_string(fixture.vault.join(MANIFEST_NAME)).expect("manifest");
        let manifest: Value = serde_json::from_str(&manifest_raw).expect("manifest json");
        assert_eq!(manifest["entries"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            manifest["entries"][0]["idempotency_key"],
            "operation-record:op-1"
        );
        assert_eq!(
            manifest["entries"][0]["target"],
            "30-INDEX/operations/2026-12-22.md"
        );

        let replanned = run_plan(&fixture, &["writing/operations"]);
        let second = apply_with_map(&fixture.articles, &replanned.plan_path, &fixture.map)
            .expect("second apply");
        assert_eq!(second.confirmed, 0);
        assert_eq!(second.skipped_already_archived, 1);
        let manifest_after: Value = serde_json::from_str(
            &fs::read_to_string(fixture.vault.join(MANIFEST_NAME)).expect("manifest"),
        )
        .expect("manifest json");
        assert_eq!(manifest_after["entries"].as_array().map(Vec::len), Some(1));

        let verified = verify_with_map(&fixture.articles, &[], &fixture.map).expect("verify");
        assert_eq!(verified.checked, 1);
        assert!(
            verified.missing_fields.is_empty(),
            "{:?}",
            verified.missing_fields
        );
        assert!(
            verified.broken_links.is_empty(),
            "{:?}",
            verified.broken_links
        );
        assert!(verified.duplicates.is_empty(), "{:?}", verified.duplicates);
    }

    #[test]
    fn missing_source_ref_is_held_for_manual_review_and_never_applied() {
        let fixture = fixture();
        write_fixture(
            &fixture.articles,
            "Inbox/bad.md",
            "---\ncategory: 操作记录\nsource: manual\ncreated: 2026-12-22\nlifecycle: 工作\n---\n\n# 缺来源\n",
        );
        let planned = run_plan(&fixture, &["Inbox"]);
        assert_eq!(planned.entries.len(), 1);
        let entry = &planned.entries[0];
        assert_eq!(entry.action, ACTION_SOURCE_MISSING);
        assert_eq!(entry.missing_fields, vec!["source_ref".to_owned()]);
        assert!(entry.entry.is_none());
        assert!(entry.target.is_empty());

        let outcome =
            apply_with_map(&fixture.articles, &planned.plan_path, &fixture.map).expect("apply");
        assert_eq!(outcome.confirmed, 0);
        assert!(!fixture.vault.exists(), "待人工项不得写入 vault");

        let verified =
            verify_with_map(&fixture.articles, &owned(&["Inbox"]), &fixture.map).expect("verify");
        assert_eq!(verified.checked, 1);
        assert!(
            verified
                .missing_fields
                .iter()
                .any(|issue| issue == "Inbox/bad.md: source_ref"),
            "{:?}",
            verified.missing_fields
        );
    }

    #[test]
    fn broken_links_are_reported_and_resolvable_links_pass() {
        let fixture = fixture();
        write_fixture(
            &fixture.articles,
            "writing/operations/2026-12-22.md",
            &operation_md("op-1", "[\"op-2\", \"ghost-id\"]"),
        );
        write_fixture(
            &fixture.articles,
            "writing/operations/2026-12-23.md",
            &operation_md("op-2", "[]"),
        );
        let planned = run_plan(&fixture, &["writing/operations"]);
        assert_eq!(
            planned.broken_links,
            vec!["writing/operations/2026-12-22.md -> ghost-id".to_owned()]
        );
        let verified = verify_with_map(
            &fixture.articles,
            &owned(&["writing/operations"]),
            &fixture.map,
        )
        .expect("verify");
        assert_eq!(verified.broken_links, planned.broken_links);
    }

    #[test]
    fn tampered_plan_is_refused_and_writes_nothing() {
        let fixture = fixture();
        write_fixture(
            &fixture.articles,
            "writing/operations/2026-12-22.md",
            &operation_md("op-1", "[]"),
        );
        let planned = run_plan(&fixture, &["writing/operations"]);
        let raw = fs::read_to_string(&planned.plan_path).expect("read plan");
        fs::write(
            &planned.plan_path,
            raw.replacen("30-INDEX/operations", "30-INDEY/operations", 1),
        )
        .expect("tamper plan");
        let err = apply_with_map(&fixture.articles, &planned.plan_path, &fixture.map)
            .expect_err("篡改计划必须验签失败");
        assert!(matches!(err, AppError::BuildFailed { .. }), "{err:?}");
        assert!(!fixture.vault.exists(), "验签失败不得写 vault");
    }

    #[test]
    fn existing_target_is_a_conflict_and_is_never_overwritten() {
        let fixture = fixture();
        write_fixture(
            &fixture.articles,
            "writing/operations/2026-12-22.md",
            &operation_md("op-1", "[]"),
        );
        write_fixture(
            &fixture.vault,
            "30-INDEX/operations/2026-12-22.md",
            "keep-me\n",
        );
        let planned = run_plan(&fixture, &["writing/operations"]);
        let outcome =
            apply_with_map(&fixture.articles, &planned.plan_path, &fixture.map).expect("apply");
        assert_eq!(outcome.confirmed, 0);
        assert_eq!(outcome.conflicts, 1);
        let kept = fs::read_to_string(fixture.vault.join("30-INDEX/operations/2026-12-22.md"))
            .expect("kept target");
        assert_eq!(kept, "keep-me\n", "已存在目标不得被覆盖");
        assert!(
            !fixture.vault.join(MANIFEST_NAME).exists(),
            "没有写入就不该产生归档清单"
        );
    }

    #[test]
    fn scope_selectors_filter_by_prefix_glob_and_category() {
        let fixture = fixture();
        write_fixture(
            &fixture.articles,
            "writing/operations/2026-12-22.md",
            &operation_md("op-1", "[]"),
        );
        write_fixture(&fixture.articles, "Articles/drafts/post.md", draft_md());

        let by_prefix = run_plan(&fixture, &["writing"]);
        assert_eq!(by_prefix.entries.len(), 1);
        assert_eq!(
            by_prefix.entries[0].path,
            "writing/operations/2026-12-22.md"
        );

        let by_glob = run_plan(&fixture, &["Articles/*"]);
        assert_eq!(by_glob.entries.len(), 1);
        assert_eq!(by_glob.entries[0].path, "Articles/drafts/post.md");
        assert_eq!(by_glob.entries[0].target, "Articles/drafts/post.md");

        let by_category = run_plan(&fixture, &["成稿"]);
        assert_eq!(by_category.entries.len(), 1);
        assert_eq!(by_category.entries[0].path, "Articles/drafts/post.md");

        let both = run_plan(&fixture, &["成稿", "writing"]);
        assert_eq!(both.entries.len(), 2, "多个选择器取并集");
    }

    #[test]
    fn dataless_entries_are_counted_and_skipped_without_reading() {
        let fixture = fixture();
        write_fixture(
            &fixture.articles,
            "writing/operations/2026-12-22.md",
            &operation_md("op-1", "[]"),
        );
        write_fixture(
            &fixture.articles,
            "writing/operations/ghost.md",
            "not even markdown",
        );
        let planned = plan_with(&fixture.articles, &[], &fixture.map, &|path| {
            path.file_name().and_then(|name| name.to_str()) == Some("ghost.md")
        })
        .expect("plan with fake dataless predicate");
        assert_eq!(planned.skipped_dataless, 1);
        assert_eq!(planned.entries.len(), 1);
        assert_eq!(planned.entries[0].path, "writing/operations/2026-12-22.md");
    }

    #[test]
    fn duplicates_are_reported_when_two_sources_share_an_idempotency_key() {
        let fixture = fixture();
        write_fixture(
            &fixture.articles,
            "writing/operations/a.md",
            &operation_md("op-1", "[]"),
        );
        write_fixture(
            &fixture.articles,
            "writing/operations/b.md",
            &operation_md("op-1", "[]"),
        );
        let verified = verify_with_map(
            &fixture.articles,
            &owned(&["writing/operations"]),
            &fixture.map,
        )
        .expect("verify");
        assert_eq!(verified.checked, 2);
        assert_eq!(
            verified.duplicates,
            vec!["operation-record:op-1".to_owned()]
        );
    }
}
