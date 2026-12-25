//! 小红书 RedSkill 上传：把本地 Agent Skill（含 `SKILL.md` 的目录，或打包好的 zip）
//! 提交到小红书创作中心的「发布 Skill」表单。
//!
//! 2026-12-17 用真实账号在 `https://creator.xiaohongshu.com/new/skill-hub` 实测的页面流程：
//!
//! 1. RedSkill 首页点「上传Skill」→ 进入 `.skill-upload` 步骤页（同一 URL 的 SPA 视图）；
//! 2. 页面有两个 file input：目录用 `[webkitdirectory]`，zip 用 `[accept='.zip']`。
//!    本命令统一走 zip 输入：目录会在本地打成确定性 stored zip，已有 zip 原样上传；
//!    来源单选 `.skill-upload__source-options input[value="original"]` **只实现原创分支**
//!    （页面默认值；`repost` 分支未校准，探测到被选中就拒绝，不盲点）；
//! 3. 勾选协议 `.skill-upload__checkbox`，点 `.skill-upload__next-btn` 进入 `.skill-form`；
//!    表单会自动从 zip 里的 `SKILL.md` 预填，本命令用 `--name` / `--skill-id` / `--intro` /
//!    `--details` / `--version` 显式覆盖（未给的字段回退到 frontmatter / 正文 / 文件名）；
//! 4. 场景标签 `.skill-form__tag` 共 8 个，多选 toggle，选中类名加 `skill-form__tag--active`；
//! 5. 点 `.skill-form__btn-publish` 后页面自己发
//!    `POST /api/sns/v1/creator/red_skill/submit_skill_version`，请求体是页面自己加密的，
//!    本模块不碰接口、只走真实页面交互；
//! 6. **成功只认页面 toast 文案**（「发布成功」/「发布新版本成功」），失败 toast 是
//!    「发布 Skill 失败，请稍后重试」。回执只写 `submitted`，**不写「审核通过」**——
//!    审核结果与上架状态只能到创作中心人工查看。
//!
//! 字段上限是 2026-12-17 实测的页面提示与计数器：名称 15、Skill ID 128（英文、数字、连字符）、
//! 简介 1000、介绍 10000（都按页面 `value.length` 计，即 UTF-16 code unit，见 [`field_units`]），
//! 单文件 ≤10MB、总大小 ≤30MB。选择器与上限写死在源码里而不是从页面读——页面改版时宁可
//! 报错并打印页面文本，也不静默提交错误内容。
//!
//! 默认是预演（不打开浏览器、不联网），只有 `--execute` 才真正点击「发布Skill」。

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chromiumoxide::cdp::browser_protocol::dom::{
    GetDocumentParams, QuerySelectorParams, SetFileInputFilesParams,
};
use chromiumoxide::layout::Point;
use chromiumoxide::{Browser, Page};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::cdp;

/// RedSkill 创作者页入口（2026-12-17 实测；「上传Skill」按钮在这里）。
pub const SKILL_HUB_URL: &str = "https://creator.xiaohongshu.com/new/skill-hub";

/// 平台页面上写的单文件大小上限（10MB）。
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// 平台页面上写的总大小上限（30MB）。
pub const MAX_TOTAL_BYTES: u64 = 30 * 1024 * 1024;
/// Skill 名称上限（页面计数器 13/15，按 `value.length` 计）。
pub const MAX_NAME_UNITS: usize = 15;
/// Skill ID 上限（页面输入框提示「英文、数字、连字符」）。
pub const MAX_SKILL_ID_UNITS: usize = 128;
/// 简介上限（页面计数器）。
pub const MAX_INTRO_UNITS: usize = 1000;
/// Skill 详细介绍上限（页面计数器；提交字段 `skill_md_content`）。
pub const MAX_DETAILS_UNITS: usize = 10_000;

/// 页面上的 8 个场景标签（2026-12-17 实测 DOM 顺序，多选 toggle）。
pub const SCENE_TAGS: [&str; 8] = [
    "效率工具",
    "内容创作",
    "学习成长",
    "职场办公",
    "编程开发",
    "生活决策",
    "金融理财",
    "其它",
];

pub const NOTICE: &str = "RedSkill 上传：默认预演（只校验本地包并打印提交计划，不开浏览器、不联网）；\
--execute 才打开真实页面上传并点击「发布Skill」。平台提示「发布成功」不等于审核通过，\
审核结果与上架状态请到小红书创作中心查看；不要重复提交同一版本。";

const SCHEMA_VERSION: &str = "xhs-skill-upload/v1";
const UPLOAD_BTN_WAIT_MS: u64 = 30_000;
const FILE_INPUT_WAIT_MS: u64 = 20_000;
const UPLOAD_DONE_WAIT_MS: u64 = 60_000;
const FORM_WAIT_MS: u64 = 20_000;
const PUBLISH_ENABLE_WAIT_MS: u64 = 15_000;
const TAG_READY_WAIT_MS: u64 = 8_000;
const RESULT_WAIT_MS: u64 = 45_000;
const POLL_MS: u64 = 300;

/// 按页面 `value.length` 口径计数：UTF-16 code unit（BMP 外字符算 2）。
pub fn field_units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `SKILL.md` 里本命令会用到的几个 frontmatter 字段与正文。
///
/// `display_name` / `description_zh`（也认驼峰 `displayName` / `descriptionZh`）是
/// 社区 skill 常见的展示名/中文简介写法：`name` / `description` 常是 ASCII slug 与
/// 英文长描述，直接投稿经常顶到页面 15 / 1000 上限，所以展示名与中文简介单独存。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkillMd {
    pub name: Option<String>,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub description_zh: Option<String>,
    pub version: Option<String>,
    pub body: String,
}

/// 轻量 frontmatter 解析：只认顶层 `name` / `display_name`（`displayName`）/ `description` /
/// `description_zh`（`descriptionZh`）/ `version` 这几个 key。
///
/// 不是完整 YAML parser——与 `article.rs::parse_frontmatter` 同一口径：`---` 包住的
/// 头部逐行 `key: value`，成对引号会被剥掉，其余（嵌套、多行标量、数组）一律不碰。
pub fn parse_skill_md(raw: &str) -> SkillMd {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let lines: Vec<&str> = raw
        .split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    let mut out = SkillMd::default();
    let (front, body_start) = frontmatter_range(&lines);
    let mut index = 0;
    while index < front.len() {
        let line = front[index];
        index += 1;
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        if !matches!(
            key,
            "name"
                | "display_name"
                | "displayName"
                | "description"
                | "description_zh"
                | "descriptionZh"
                | "version"
        ) {
            continue;
        }
        let value = value.trim();
        let block_marker = matches!(value, "" | ">" | ">-" | ">+" | "|" | "|-" | "|+");
        let (text, next) = if block_marker {
            collect_block_value(&front, index, value.starts_with('|'))
        } else {
            (strip_quotes(value).to_owned(), index)
        };
        index = next;
        if text.is_empty() {
            continue;
        }
        match key {
            "name" => out.name = Some(text),
            "display_name" | "displayName" => out.display_name = Some(text),
            "description" => out.description = Some(text),
            "description_zh" | "descriptionZh" => out.description_zh = Some(text),
            "version" => out.version = Some(text),
            _ => {}
        }
    }
    out.body = lines[body_start..].join("\n").trim().to_owned();
    out
}

/// 读取 YAML 块标量（`|` / `>`）或缩进续行（`description:\n  ...`）。
/// `literal` 为 true 时保留换行，否则按折叠标量把非空行拼成空格分隔的一句。
fn collect_block_value(lines: &[&str], start: usize, literal: bool) -> (String, usize) {
    let mut parts: Vec<String> = Vec::new();
    let mut index = start;
    while index < lines.len() {
        let line = lines[index];
        if line.trim().is_empty() {
            parts.push(String::new());
            index += 1;
            continue;
        }
        if !line.starts_with([' ', '\t']) {
            break;
        }
        parts.push(line.trim().to_owned());
        index += 1;
    }
    while parts.last().is_some_and(|part| part.is_empty()) {
        parts.pop();
    }
    let text = if literal {
        parts.join("\n")
    } else {
        parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    (text, index)
}

/// 找到 `---` frontmatter 的行范围。没有合法头部时整篇都是正文。
fn frontmatter_range<'a>(lines: &'a [&'a str]) -> (Vec<&'a str>, usize) {
    if lines.first().map(|line| line.trim()) != Some("---") {
        return (Vec::new(), 0);
    }
    for (index, line) in lines.iter().enumerate().skip(1) {
        if line.trim() == "---" {
            return (lines[1..index].to_vec(), index + 1);
        }
    }
    (Vec::new(), 0)
}

fn strip_quotes(value: &str) -> &str {
    for quote in ['"', '\''] {
        if value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote) {
            return &value[1..value.len() - 1];
        }
    }
    value
}

/// 从目录名 / zip 文件名推导 Skill ID：ASCII 字母数字转小写，其它字符折叠成 `-`。
/// 推不出（全中文等）返回空串，由 [`validate_skill_id`] 报错要求手写 `--skill-id`。
pub fn slugify_id(stem: &str) -> String {
    let mut out = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// 场景标签归一：支持重复 `--tag` 与单个值里的 `,` / `，` / `|` / `/` 分隔，
/// 保序去重；任何一个不在页面 8 个标签里都报错并列出合法值。
pub fn normalize_tags(raw: &[String]) -> Result<Vec<String>, String> {
    let mut tags = Vec::new();
    for item in raw {
        for part in item.split([',', '，', '|', '/']) {
            let label = part.trim();
            if label.is_empty() {
                continue;
            }
            if !SCENE_TAGS.contains(&label) {
                return Err(format!(
                    "未知场景标签「{label}」；页面只有这 8 个可选标签：{}",
                    SCENE_TAGS.join("、")
                ));
            }
            if !tags.iter().any(|existing| existing == label) {
                tags.push(label.to_owned());
            }
        }
    }
    Ok(tags)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillUploadError {
    /// 打开浏览器之前的本地校验/打包失败（退出码 65，`build_failed`）。
    Preflight(String),
    /// 进入浏览器之后的上传/填表/发布阶段失败。
    Browser(String),
}

impl std::fmt::Display for SkillUploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Preflight(message) | Self::Browser(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SkillUploadError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillUploadOptions {
    pub source: PathBuf,
    pub name: Option<String>,
    pub skill_id: Option<String>,
    pub intro: Option<String>,
    pub details: Option<String>,
    pub details_file: Option<PathBuf>,
    pub version: Option<String>,
    pub tags: Vec<String>,
    pub execute: bool,
    pub headed: bool,
    pub temporary_profile: bool,
    /// `--json` 时为 true：不在 stdout 打进度，避免污染结构化输出。
    pub quiet: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillBundleReport {
    pub kind: String,
    pub packaged_by_moonpub: bool,
    pub file_count: usize,
    pub total_bytes: u64,
    pub zip_bytes: usize,
    pub sha256: String,
}

/// 广告法 `high-risk` 命中（与 `xhs-publish` 共用 `src/copy_risk.rs`），同 `word@origin` 只记一次。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillCopyRiskFinding {
    pub word: String,
    pub origin: String,
}

/// 站外导流 / 联系方式命中，与 `xhs-longform` 共用 `src/diversion.rs`。
pub type SkillDiversionFinding = crate::diversion::DiversionFinding;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillFormReport {
    pub name: String,
    pub name_units: usize,
    pub skill_id: String,
    pub version: String,
    pub intro: String,
    pub intro_units: usize,
    pub details_units: usize,
    pub details_preview: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillUploadReport {
    pub schema_version: &'static str,
    pub mode: &'static str,
    pub source: String,
    pub bundle: SkillBundleReport,
    pub skill: SkillFormReport,
    pub submitted: bool,
    pub outcome: Option<String>,
    pub warnings: Vec<String>,
    /// Skill 名称 / 简介 / 详细介绍里的 `high-risk` 命中；预演照常返回并警告，
    /// 非空时 `--execute` 在打开浏览器之前硬拒。
    #[serde(default)]
    pub copy_risk_high: Vec<SkillCopyRiskFinding>,
    /// Skill 名称 / 简介 / 详细介绍 / 场景标签里的站外导流与联系方式命中；
    /// 预演警告并写进 `--json` 报告，非空时 `--execute` 在打开浏览器之前硬拒。
    #[serde(default)]
    pub diversion_hits: Vec<SkillDiversionFinding>,
    pub notice: String,
}

/// 本地校验后的提交计划（[`run_xhs_skill_upload`] 的中间产物）。
#[derive(Debug, Clone)]
struct SkillForm {
    name: String,
    skill_id: String,
    version: String,
    intro: String,
    details: String,
    tags: Vec<String>,
}

#[derive(Debug)]
struct Bundle {
    kind: &'static str,
    zip_bytes: Vec<u8>,
    file_count: usize,
    total_bytes: u64,
    skill_md_raw: String,
}

#[derive(Debug)]
struct PreparedSkill {
    source: PathBuf,
    bundle: Bundle,
    form: SkillForm,
    warnings: Vec<String>,
    copy_risk_high: Vec<SkillCopyRiskFinding>,
    diversion_hits: Vec<SkillDiversionFinding>,
    sha256: String,
}

fn is_zip_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("zip"))
}

fn source_stem(source: &Path) -> String {
    let raw = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if is_zip_path(source) && raw.len() > 4 {
        return raw[..raw.len() - 4].to_owned();
    }
    raw
}

fn humanize_stem(stem: &str) -> String {
    stem.split(['-', '_'])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn validate_field(label: &str, value: &str, max_units: usize) -> Result<usize, String> {
    if value.is_empty() {
        return Err(format!("{label}不能为空"));
    }
    let units = field_units(value);
    if units > max_units {
        return Err(format!(
            "{label}超出平台上限：{units}/{max_units}（按页面 value.length 计，即 UTF-16 code unit）"
        ));
    }
    Ok(units)
}

fn validate_skill_id(skill_id: &str) -> Result<(), String> {
    if skill_id.is_empty() {
        return Err(
            "Skill ID 不能为空：请用 --skill-id 指定唯一标识（英文、数字、连字符）".to_owned(),
        );
    }
    let units = field_units(skill_id);
    if units > MAX_SKILL_ID_UNITS {
        return Err(format!(
            "Skill ID 超出平台上限：{units}/{MAX_SKILL_ID_UNITS}"
        ));
    }
    if !skill_id
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return Err(format!(
            "Skill ID「{skill_id}」含非法字符：页面只接受英文、数字、连字符（请用 --skill-id 指定）"
        ));
    }
    Ok(())
}

fn read_details(opts: &SkillUploadOptions, skill_md: &SkillMd) -> Result<String, String> {
    if opts.details.is_some() && opts.details_file.is_some() {
        return Err("--details 与 --details-file 不能同时使用".to_owned());
    }
    match (&opts.details, &opts.details_file) {
        (Some(text), _) => Ok(text.clone()),
        (None, Some(path)) => std::fs::read_to_string(path)
            .map_err(|e| format!("读取 --details-file 失败（{}）：{e}", path.display())),
        (None, None) => Ok(skill_md.body.clone()),
    }
}

fn resolve_form(
    opts: &SkillUploadOptions,
    source: &Path,
    skill_md: &SkillMd,
) -> Result<(SkillForm, Vec<String>), String> {
    let stem = source_stem(source);
    let raw_name = opts
        .name
        .clone()
        .or_else(|| skill_md.display_name.clone())
        .or_else(|| skill_md.name.clone())
        .unwrap_or_else(|| humanize_stem(&stem));
    let name = raw_name.trim().to_owned();
    validate_field("Skill 名称", &name, MAX_NAME_UNITS).map_err(|err| {
        format!(
            "{err}；可用 --name 覆盖，或在 SKILL.md frontmatter 写 display_name（≤{MAX_NAME_UNITS} 单位）"
        )
    })?;
    let raw_id = opts.skill_id.clone().unwrap_or_else(|| slugify_id(&stem));
    let skill_id = raw_id.trim().to_owned();
    validate_skill_id(&skill_id)?;
    let raw_intro = opts
        .intro
        .clone()
        .or_else(|| skill_md.description_zh.clone())
        .or_else(|| skill_md.description.clone())
        .unwrap_or_default();
    let intro = raw_intro.trim().to_owned();
    validate_field("简介", &intro, MAX_INTRO_UNITS)
        .map_err(|err| format!("{err}；可用 --intro 覆盖，或在 frontmatter 写 description_zh"))?;
    let details = read_details(opts, skill_md)?.trim().to_owned();
    validate_field("Skill 介绍", &details, MAX_DETAILS_UNITS).map_err(|err| {
        format!("{err}；可用 --details-file 传入精简版（≤{MAX_DETAILS_UNITS} 单位）")
    })?;
    let raw_version = opts
        .version
        .clone()
        .or_else(|| skill_md.version.clone())
        .unwrap_or_default();
    let version = raw_version.trim().to_owned();
    if version.is_empty() {
        return Err(
            "版本号为空：请在 SKILL.md frontmatter 里写 version，或用 --version 指定（如 1.0.0）"
                .to_owned(),
        );
    }
    let tags = normalize_tags(&opts.tags)?;
    let mut warnings = Vec::new();
    if tags.is_empty() {
        warnings.push("未指定场景标签（--tag）：本次提交不带场景标签。".to_owned());
    }
    Ok((
        SkillForm {
            name,
            skill_id,
            version,
            intro,
            details,
            tags,
        },
        warnings,
    ))
}

fn collect_skill_high_risk(
    findings: &mut Vec<SkillCopyRiskFinding>,
    report: crate::copy_risk::CopyRiskReport,
) {
    for hit in report.hits {
        if hit.level != crate::copy_risk::Level::High {
            continue;
        }
        let finding = SkillCopyRiskFinding {
            word: hit.word,
            origin: hit.origin,
        };
        if !findings.contains(&finding) {
            findings.push(finding);
        }
    }
}

/// 重扫真正要提交的文案：Skill 名称 / 简介 / 详细介绍走 `scan_plain`，只收
/// `Level::High`（`notice` 只警告不拒）。场景标签只能从页面 8 个固定值里选，已由
/// `normalize_tags` 白名单拦住，不另扫。
fn scan_skill_copy_risk(name: &str, intro: &str, details: &str) -> Vec<SkillCopyRiskFinding> {
    let mut findings = Vec::new();
    if !name.trim().is_empty() {
        collect_skill_high_risk(&mut findings, crate::copy_risk::scan_plain(name, "name"));
    }
    if !intro.trim().is_empty() {
        collect_skill_high_risk(&mut findings, crate::copy_risk::scan_plain(intro, "intro"));
    }
    if !details.trim().is_empty() {
        collect_skill_high_risk(
            &mut findings,
            crate::copy_risk::scan_plain(details, "details"),
        );
    }
    findings
}

/// 最多列 5 条 `word@origin`，超出只报总数。
fn list_skill_copy_risk_findings(findings: &[SkillCopyRiskFinding]) -> String {
    const MAX_LISTED: usize = 5;
    let listed: Vec<String> = findings
        .iter()
        .take(MAX_LISTED)
        .map(|f| format!("{}@{}", f.word, f.origin))
        .collect();
    if findings.len() > MAX_LISTED {
        format!("{} 等 {} 处", listed.join("、"), findings.len())
    } else {
        listed.join("、")
    }
}

/// 预演警告：不挡预演，但 `--execute` 会凭它硬拒。
fn skill_copy_risk_warning(findings: &[SkillCopyRiskFinding]) -> String {
    format!(
        "Skill 名称/简介/介绍命中广告法高危词（high-risk）{} 处：{}；`--execute` 会在打开浏览器之前拒，\
         请先改文案后重试（notice 级只警告）",
        findings.len(),
        list_skill_copy_risk_findings(findings)
    )
}

/// `--execute` 前的硬拒理由；干净返回 `None`。在打开浏览器之前判。
fn skill_copy_risk_refusal(findings: &[SkillCopyRiskFinding]) -> Option<String> {
    if findings.is_empty() {
        return None;
    }
    Some(format!(
        "Skill 名称/简介/介绍命中广告法高危词（high-risk）{} 处：{}；小红书对绝对化用语、承诺效果类文案有处罚先例，\
         拒绝 --execute；请改 --name / --intro / --details 后重试，或人工确认后在创作中心内提交",
        findings.len(),
        list_skill_copy_risk_findings(findings)
    ))
}

/// 重扫真正要提交的文字：Skill 名称 / 简介 / 详细介绍 / 场景标签，与长文共用
/// `src/diversion.rs` 的导流词表与裸域名检测，origin 分别为 `name` / `intro` /
/// `details` / `tags`。
fn scan_skill_diversion(
    name: &str,
    intro: &str,
    details: &str,
    tags: &[String],
) -> Vec<SkillDiversionFinding> {
    let mut findings = Vec::new();
    if !name.trim().is_empty() {
        crate::diversion::scan_field(&mut findings, name, "name");
    }
    if !intro.trim().is_empty() {
        crate::diversion::scan_field(&mut findings, intro, "intro");
    }
    if !details.trim().is_empty() {
        crate::diversion::scan_field(&mut findings, details, "details");
    }
    for tag in tags {
        crate::diversion::scan_field(&mut findings, tag, "tags");
    }
    findings
}

const SKILL_DIVERSION_SUBJECT: &str = "Skill 名称/简介/介绍";
const SKILL_DIVERSION_FIX: &str = "请改 --name / --intro / --details 删除外链 / 裸域名 / 联系方式后重试，或人工确认后在创作中心内提交";

fn skill_diversion_warning(findings: &[SkillDiversionFinding]) -> String {
    crate::diversion::warning(
        crate::diversion::XHS_PLATFORM_REASON,
        SKILL_DIVERSION_SUBJECT,
        findings,
        "请改 --name / --intro / --details 后重试",
    )
}

fn skill_diversion_refusal(findings: &[SkillDiversionFinding]) -> Option<String> {
    crate::diversion::refusal(
        crate::diversion::XHS_PLATFORM_REASON,
        SKILL_DIVERSION_SUBJECT,
        findings,
        SKILL_DIVERSION_FIX,
    )
}

fn prepare(opts: &SkillUploadOptions) -> Result<PreparedSkill, String> {
    let source = &opts.source;
    let meta = std::fs::metadata(source)
        .map_err(|e| format!("读取 Skill 来源失败（{}）：{e}", source.display()))?;
    let bundle = if meta.is_dir() {
        load_directory(source)?
    } else if is_zip_path(source) {
        load_zip_file(source)?
    } else {
        return Err("Skill 来源必须是包含 SKILL.md 的目录，或打包好的 .zip 文件".to_owned());
    };
    let skill_md = parse_skill_md(&bundle.skill_md_raw);
    let (form, mut warnings) = resolve_form(opts, source, &skill_md)?;
    let copy_risk_high = scan_skill_copy_risk(&form.name, &form.intro, &form.details);
    if !copy_risk_high.is_empty() {
        warnings.push(skill_copy_risk_warning(&copy_risk_high));
    }
    let diversion_hits = scan_skill_diversion(&form.name, &form.intro, &form.details, &form.tags);
    if !diversion_hits.is_empty() {
        warnings.push(skill_diversion_warning(&diversion_hits));
    }
    let sha256 = format!("{:x}", Sha256::digest(&bundle.zip_bytes));
    Ok(PreparedSkill {
        source: source.clone(),
        bundle,
        form,
        warnings,
        copy_risk_high,
        diversion_hits,
        sha256,
    })
}

/// 递归收集目录里的普通文件（跳过版本库、系统元数据与 Python 工具缓存，见
/// [`is_noise_dir`] / [`is_noise_file`]），遇到符号链接直接拒绝（避免把目录外的
/// 文件打进包里）；结果按相对路径排序，保证同一目录多次打包得到逐字节相同的 zip。
fn collect_files(root: &Path) -> Result<Vec<(String, PathBuf, u64)>, String> {
    let mut stack = vec![root.to_path_buf()];
    let mut files: Vec<(String, PathBuf, u64)> = Vec::new();
    while let Some(dir) = stack.pop() {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| format!("读取目录失败（{}）：{e}", dir.display()))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .collect();
        entries.sort();
        for path in entries {
            let meta = std::fs::symlink_metadata(&path)
                .map_err(|e| format!("读取文件元数据失败（{}）：{e}", path.display()))?;
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "Skill 目录里含符号链接，拒绝打包：{}",
                    path.display()
                ));
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if meta.is_dir() && !is_noise_dir(&name) {
                stack.push(path);
                continue;
            }
            if meta.is_file() && !is_noise_file(&name) {
                let rel = path
                    .strip_prefix(root)
                    .ok()
                    .and_then(|rel| rel.to_str())
                    .ok_or_else(|| format!("文件名不是合法 UTF-8：{}", path.display()))?
                    .replace('\\', "/");
                files.push((rel, path, meta.len()));
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

/// 打包时跳过的目录：版本库、macOS 压缩残留、Python 字节码与测试/lint 缓存。
fn is_noise_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "__MACOSX" | "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache"
    )
}

/// 打包时跳过的单文件噪音：系统元数据与 Python 字节码。
fn is_noise_file(name: &str) -> bool {
    if matches!(name, ".DS_Store" | "Thumbs.db") {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".pyc") || lower.ends_with(".pyo")
}

fn load_directory(root: &Path) -> Result<Bundle, String> {
    let files = collect_files(root)?;
    let skill_md_entry = files
        .iter()
        .find(|(rel, _, _)| rel == "SKILL.md")
        .ok_or_else(|| {
            format!(
                "Skill 目录根下缺少 SKILL.md（{}）；平台要求压缩包根目录带 SKILL.md",
                root.display()
            )
        })?;
    check_bundle_limits(files.len(), files.iter().map(|(_, _, len)| *len))?;
    let dir_name = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| format!("无法从路径推导 Skill 目录名：{}", root.display()))?;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(files.len());
    for (rel, path, _) in &files {
        let data = std::fs::read(path)
            .map_err(|e| format!("读取 Skill 文件失败（{}）：{e}", path.display()))?;
        entries.push((format!("{dir_name}/{rel}"), data));
    }
    let skill_md_raw = std::fs::read_to_string(&skill_md_entry.1)
        .map_err(|e| format!("SKILL.md 不是合法 UTF-8 或无法读取：{e}"))?;
    let zip_bytes = build_stored_zip(&entries)?;
    let total_bytes = entries.iter().map(|(_, data)| data.len() as u64).sum();
    Ok(Bundle {
        kind: "directory",
        zip_bytes,
        file_count: entries.len(),
        total_bytes,
        skill_md_raw,
    })
}

fn check_bundle_limits(file_count: usize, sizes: impl Iterator<Item = u64>) -> Result<u64, String> {
    if file_count == 0 {
        return Err("Skill 包里没有任何文件".to_owned());
    }
    if file_count > u16::MAX as usize {
        return Err(format!(
            "Skill 包文件数 {file_count} 超过 zip 上限 {}",
            u16::MAX
        ));
    }
    let mut total = 0u64;
    for size in sizes {
        if size > MAX_FILE_BYTES {
            return Err(format!(
                "单个文件 {size} 字节超过平台上限 {MAX_FILE_BYTES} 字节（10MB）"
            ));
        }
        total = total
            .checked_add(size)
            .ok_or_else(|| "Skill 包总大小溢出".to_owned())?;
        if total > MAX_TOTAL_BYTES {
            return Err(format!(
                "Skill 包总大小超过平台上限 {MAX_TOTAL_BYTES} 字节（30MB）"
            ));
        }
    }
    Ok(total)
}

/// 手写 stored zip：固定 DOS 时间戳（1980-01-01 00:00）、UTF-8 文件名 flag、
/// 条目顺序由调用方给定——同一目录两次打包字节完全一致，sha256 才是可复算的。
fn build_stored_zip(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let size = u32::try_from(data.len()).map_err(|_| "单个文件超过 4GB".to_owned())?;
        let offset = u32::try_from(out.len()).map_err(|_| "Skill 包超过 4GB".to_owned())?;
        let crc = crc32fast::hash(data);
        write_local_header(&mut out, name, crc, size)?;
        out.extend_from_slice(data);
        write_central_header(&mut central, name, crc, size, offset)?;
    }
    let cd_offset = u32::try_from(out.len()).map_err(|_| "Skill 包超过 4GB".to_owned())?;
    let cd_size = u32::try_from(central.len()).map_err(|_| "zip 中央目录超过 4GB".to_owned())?;
    let count =
        u16::try_from(entries.len()).map_err(|_| "文件数量超过 zip 上限 65535".to_owned())?;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

fn zip_name_bytes(name: &str) -> Result<&[u8], String> {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > u16::MAX as usize {
        return Err(format!("非法 zip 条目名：{name:?}"));
    }
    Ok(bytes)
}

fn write_local_header(out: &mut Vec<u8>, name: &str, crc: u32, size: u32) -> Result<(), String> {
    let name = zip_name_bytes(name)?;
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0x0800u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0x0021u16.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name);
    Ok(())
}

fn write_central_header(
    out: &mut Vec<u8>,
    name: &str,
    crc: u32,
    size: u32,
    offset: u32,
) -> Result<(), String> {
    let name = zip_name_bytes(name)?;
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0x0800u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0x0021u16.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(name);
    Ok(())
}

fn le_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn le_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn find_eocd(bytes: &[u8]) -> Result<usize, String> {
    if bytes.len() < 22 {
        return Err("zip 文件过短（缺少中央目录结尾记录）".to_owned());
    }
    let min = bytes.len().saturating_sub(22 + 0xFFFF);
    let mut pos = bytes.len() - 22;
    loop {
        if le_u32(bytes, pos) == Some(0x0605_4b50) {
            let comment_len = le_u16(bytes, pos + 20).unwrap_or(0) as usize;
            if pos + 22 + comment_len == bytes.len() {
                return Ok(pos);
            }
        }
        if pos == min {
            break;
        }
        pos -= 1;
    }
    Err("找不到 zip 中央目录结尾（不是有效的 zip 文件）".to_owned())
}

#[derive(Debug, Clone)]
struct ZipEntry {
    name: String,
    method: u16,
    crc: u32,
    comp_size: u64,
    uncomp_size: u64,
    local_offset: u64,
}

fn parse_zip_entries(bytes: &[u8]) -> Result<Vec<ZipEntry>, String> {
    let eocd = find_eocd(bytes)?;
    let disk = le_u16(bytes, eocd + 4).unwrap_or(0);
    let cd_disk = le_u16(bytes, eocd + 6).unwrap_or(0);
    let entries_disk = le_u16(bytes, eocd + 8).unwrap_or(0);
    let entries_total = le_u16(bytes, eocd + 10).unwrap_or(0);
    let cd_size = le_u32(bytes, eocd + 12).unwrap_or(0);
    let cd_offset = le_u32(bytes, eocd + 16).unwrap_or(0);
    if disk != 0 || cd_disk != 0 || entries_disk != entries_total {
        return Err("不支持分卷 zip".to_owned());
    }
    if entries_total == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err("不支持 ZIP64 压缩包（请用普通 zip 重新打包）".to_owned());
    }
    let start = cd_offset as usize;
    let end = start
        .checked_add(cd_size as usize)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| "zip 中央目录越界".to_owned())?;
    let mut entries = Vec::new();
    let mut pos = start;
    for _ in 0..entries_total {
        if pos + 46 > end || le_u32(bytes, pos) != Some(0x0201_4b50) {
            return Err("zip 中央目录条目损坏".to_owned());
        }
        let flags = le_u16(bytes, pos + 8).unwrap_or(0);
        let method = le_u16(bytes, pos + 10).unwrap_or(0);
        let crc = le_u32(bytes, pos + 16).unwrap_or(0);
        let comp = le_u32(bytes, pos + 20).unwrap_or(0);
        let uncomp = le_u32(bytes, pos + 24).unwrap_or(0);
        let name_len = le_u16(bytes, pos + 28).unwrap_or(0) as usize;
        let extra_len = le_u16(bytes, pos + 30).unwrap_or(0) as usize;
        let comment_len = le_u16(bytes, pos + 32).unwrap_or(0) as usize;
        let local_offset = le_u32(bytes, pos + 42).unwrap_or(0);
        let name_end = pos + 46 + name_len;
        if name_end > end {
            return Err("zip 中央目录条目名越界".to_owned());
        }
        if comp == 0xFFFF_FFFF || uncomp == 0xFFFF_FFFF || local_offset == 0xFFFF_FFFF {
            return Err("不支持 ZIP64 压缩包（请用普通 zip 重新打包）".to_owned());
        }
        let raw_name = &bytes[pos + 46..name_end];
        let name = if flags & 0x0800 != 0 {
            String::from_utf8(raw_name.to_vec())
                .map_err(|_| "zip 条目名不是合法 UTF-8".to_owned())?
        } else {
            String::from_utf8_lossy(raw_name).into_owned()
        };
        entries.push(ZipEntry {
            name: name.replace('\\', "/"),
            method,
            crc,
            comp_size: comp as u64,
            uncomp_size: uncomp as u64,
            local_offset: local_offset as u64,
        });
        pos = name_end + extra_len + comment_len;
    }
    Ok(entries)
}

fn extract_entry(bytes: &[u8], entry: &ZipEntry) -> Result<Vec<u8>, String> {
    let offset = usize::try_from(entry.local_offset).map_err(|_| "zip 条目偏移越界".to_owned())?;
    if le_u32(bytes, offset) != Some(0x0403_4b50) {
        return Err(format!("zip 条目本地头损坏：{}", entry.name));
    }
    let name_len = le_u16(bytes, offset + 26).ok_or_else(|| "zip 本地头截断".to_owned())? as usize;
    let extra_len = le_u16(bytes, offset + 28).ok_or_else(|| "zip 本地头截断".to_owned())? as usize;
    let start = offset + 30 + name_len + extra_len;
    let size = usize::try_from(entry.comp_size).map_err(|_| "zip 条目大小越界".to_owned())?;
    let end = start
        .checked_add(size)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| format!("zip 条目数据越界：{}", entry.name))?;
    let data = &bytes[start..end];
    let out = match entry.method {
        0 => data.to_vec(),
        8 => {
            let decoder = flate2::read::DeflateDecoder::new(data);
            let limit = entry.uncomp_size.saturating_add(1);
            let mut out = Vec::new();
            decoder
                .take(limit)
                .read_to_end(&mut out)
                .map_err(|e| format!("解压 zip 条目失败（{}）：{e}", entry.name))?;
            out
        }
        other => {
            return Err(format!(
                "不支持的 zip 压缩方式 {other}（{}）：仅支持 stored 与 deflate",
                entry.name
            ));
        }
    };
    if out.len() as u64 != entry.uncomp_size {
        return Err(format!(
            "zip 条目解压后长度与中央目录不一致：{}（{} != {}）",
            entry.name,
            out.len(),
            entry.uncomp_size
        ));
    }
    if crc32fast::hash(&out) != entry.crc {
        return Err(format!("zip 条目 CRC 校验失败：{}", entry.name));
    }
    Ok(out)
}

fn load_zip_file(path: &Path) -> Result<Bundle, String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("读取 zip 元数据失败（{}）：{e}", path.display()))?;
    if meta.len() > MAX_TOTAL_BYTES {
        return Err(format!(
            "zip 文件 {} 字节超过平台总大小上限 {MAX_TOTAL_BYTES} 字节（30MB）",
            meta.len()
        ));
    }
    let zip_bytes = std::fs::read(path).map_err(|e| format!("读取 zip 失败：{e}"))?;
    let entries = parse_zip_entries(&zip_bytes)?;
    let files: Vec<&ZipEntry> = entries
        .iter()
        .filter(|entry| !entry.name.ends_with('/'))
        .collect();
    let total_bytes =
        check_bundle_limits(files.len(), files.iter().map(|entry| entry.uncomp_size))?;
    let skill_entry = files
        .iter()
        .copied()
        .filter(|entry| is_skill_md_entry(&entry.name))
        .min_by_key(|entry| entry.name.matches('/').count())
        .ok_or_else(|| "zip 里没有 SKILL.md（平台要求压缩包内带 SKILL.md）".to_owned())?;
    let skill_md_raw = extract_entry(&zip_bytes, skill_entry).and_then(|data| {
        String::from_utf8(data).map_err(|_| "zip 里的 SKILL.md 不是合法 UTF-8".to_owned())
    })?;
    Ok(Bundle {
        kind: "zip",
        zip_bytes,
        file_count: files.len(),
        total_bytes,
        skill_md_raw,
    })
}

fn is_skill_md_entry(name: &str) -> bool {
    let trimmed = name.trim_start_matches("./");
    trimmed == "SKILL.md" || trimmed.ends_with("/SKILL.md")
}

fn details_preview(details: &str) -> String {
    let flat = details.split_whitespace().collect::<Vec<_>>().join(" / ");
    let mut preview: String = flat.chars().take(120).collect();
    if flat.chars().count() > 120 {
        preview.push('…');
    }
    preview
}

fn report_from(prepared: &PreparedSkill, mode: &'static str) -> SkillUploadReport {
    let form = &prepared.form;
    SkillUploadReport {
        schema_version: SCHEMA_VERSION,
        mode,
        source: prepared.source.display().to_string(),
        bundle: SkillBundleReport {
            kind: prepared.bundle.kind.to_owned(),
            packaged_by_moonpub: prepared.bundle.kind == "directory",
            file_count: prepared.bundle.file_count,
            total_bytes: prepared.bundle.total_bytes,
            zip_bytes: prepared.bundle.zip_bytes.len(),
            sha256: prepared.sha256.clone(),
        },
        skill: SkillFormReport {
            name: form.name.clone(),
            name_units: field_units(&form.name),
            skill_id: form.skill_id.clone(),
            version: form.version.clone(),
            intro: form.intro.clone(),
            intro_units: field_units(&form.intro),
            details_units: field_units(&form.details),
            details_preview: details_preview(&form.details),
            tags: form.tags.clone(),
        },
        submitted: false,
        outcome: None,
        warnings: prepared.warnings.clone(),
        copy_risk_high: prepared.copy_risk_high.clone(),
        diversion_hits: prepared.diversion_hits.clone(),
        notice: NOTICE.to_owned(),
    }
}

/// 人类可读报告（预演与执行共用；执行成功时多一行平台提示）。
pub fn report_text(report: &SkillUploadReport) -> String {
    let mut out = String::new();
    let mode_label = if report.mode == "execute" {
        "执行（--execute）"
    } else {
        "预演（未打开浏览器、未联网）"
    };
    out.push_str(&format!("小红书 RedSkill 上传 · {mode_label}\n"));
    out.push_str(&format!("  来源：{}\n", report.source));
    out.push_str(&format!(
        "  bundle：{}（{} 个文件，合计 {} 字节；zip {} 字节；sha256 {}）\n",
        if report.bundle.packaged_by_moonpub {
            "目录，由 moonpub 打包为确定性 stored zip"
        } else {
            "已有 zip，原样上传"
        },
        report.bundle.file_count,
        report.bundle.total_bytes,
        report.bundle.zip_bytes,
        report.bundle.sha256
    ));
    let skill = &report.skill;
    out.push_str(&format!(
        "  Skill 名称：{}（{}/{MAX_NAME_UNITS}）\n",
        skill.name, skill.name_units
    ));
    out.push_str(&format!("  Skill ID：{}\n", skill.skill_id));
    out.push_str(&format!("  版本号：{}\n", skill.version));
    out.push_str(&format!(
        "  简介：{}（{}/{MAX_INTRO_UNITS}）\n",
        skill.intro, skill.intro_units
    ));
    out.push_str(&format!(
        "  详细介绍：{}/{MAX_DETAILS_UNITS}；预览：{}\n",
        skill.details_units, skill.details_preview
    ));
    out.push_str(&format!(
        "  场景标签：{}\n",
        if skill.tags.is_empty() {
            "（未指定）".to_owned()
        } else {
            skill.tags.join("、")
        }
    ));
    if report.submitted {
        out.push_str(&format!(
            "  提交结果：已提交发布，平台提示「{}」\n",
            report.outcome.as_deref().unwrap_or("发布成功")
        ));
    } else if report.mode != "execute" {
        out.push_str(
            "  提交结果：未提交（预演）；确认无误后加 --execute 真正上传并点击「发布Skill」\n",
        );
    }
    for warning in &report.warnings {
        out.push_str(&format!("  ⚠ {warning}\n"));
    }
    out.push_str(&format!("  {}\n", report.notice));
    out.trim_end().to_owned()
}

/// 入口：预演只做本地校验与打包；`--execute` 才打开浏览器上传并提交。
pub fn run_xhs_skill_upload(
    opts: &SkillUploadOptions,
) -> Result<SkillUploadReport, SkillUploadError> {
    let prepared = prepare(opts).map_err(SkillUploadError::Preflight)?;
    let mode = if opts.execute { "execute" } else { "plan" };
    let mut report = report_from(&prepared, mode);
    if !opts.execute {
        return Ok(report);
    }
    // 广告法高危词与站外导流：预演已把它们写进 warnings，执行前在这里硬拒——
    // 早于打开浏览器，独立命令只有这一条入口；与长文同序（文案高危词 → 导流）。
    if let Some(reason) = skill_copy_risk_refusal(&prepared.copy_risk_high) {
        return Err(SkillUploadError::Preflight(reason));
    }
    if let Some(reason) = skill_diversion_refusal(&prepared.diversion_hits) {
        return Err(SkillUploadError::Preflight(reason));
    }
    if !opts.quiet {
        eprintln!(
            "▶ 打开小红书 RedSkill 上传页并提交：{}（{}）",
            prepared.form.name, prepared.form.skill_id
        );
    }
    let outcome = cdp::run(run_browser_flow(
        &prepared,
        opts.headed,
        opts.temporary_profile,
    ))
    .map_err(SkillUploadError::Browser)?;
    report.submitted = true;
    report.outcome = Some(outcome);
    report.warnings.push(
        "平台只提示发布成功，不等于审核通过：审核结果与发布页上架请到创作中心查看；不要重复执行，以免提交重复版本。"
            .to_owned(),
    );
    Ok(report)
}

async fn run_browser_flow(
    prepared: &PreparedSkill,
    headed: bool,
    temporary: bool,
) -> Result<String, String> {
    let mut guard = crate::xhs::open_browser(headed, temporary).await?;
    let page = guard.page.clone();
    // 当前文档先装一次；后续导航到新文档时由 on_new_document 自动注入。
    let _ = page.evaluate_on_new_document(FREE_POINT_HELPER_JS).await;
    let _ = page.evaluate(FREE_POINT_HELPER_JS).await;
    crate::xhs::ensure_login(&mut guard, headed).await?;
    let zip_file = write_temp_zip(&prepared.bundle.zip_bytes)?;
    let zip_path = std::fs::canonicalize(zip_file.path())
        .map_err(|e| format!("解析临时 zip 路径失败：{e}"))?
        .to_string_lossy()
        .into_owned();
    enter_hub(&guard.browser, &page).await?;
    click_upload_button(&page).await?;
    attach_zip(&page, &zip_path).await?;
    wait_upload_done(&page).await?;
    ensure_original_source(&page).await?;
    advance_to_form(&page).await?;
    wait_form_ready(&page).await?;
    fill_form(&page, &prepared.form).await?;
    ensure_tags(&page, &prepared.form.tags).await?;
    click_publish(&page).await?;
    let outcome = wait_result(&page).await?;
    drop(zip_file);
    Ok(outcome)
}

fn write_temp_zip(bytes: &[u8]) -> Result<tempfile::NamedTempFile, String> {
    let mut file = tempfile::Builder::new()
        .prefix("moonpub-xhs-skill-")
        .suffix(".zip")
        .tempfile()
        .map_err(|e| format!("创建临时 zip 失败：{e}"))?;
    file.write_all(bytes)
        .map_err(|e| format!("写入临时 zip 失败：{e}"))?;
    file.flush()
        .map_err(|e| format!("刷新临时 zip 失败：{e}"))?;
    Ok(file)
}

async fn eval_str(page: &Page, js: &str) -> String {
    page.evaluate(js)
        .await
        .ok()
        .and_then(|value| value.value().and_then(|v| v.as_str().map(str::to_owned)))
        .unwrap_or_default()
}

fn parse_state(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).unwrap_or(serde_json::Value::Null)
}

fn click_coords_value(value: &serde_json::Value) -> Option<(f64, f64)> {
    if value["ok"] != true && value["found"] != true {
        return None;
    }
    Some((value["x"].as_f64()?, value["y"].as_f64()?))
}

fn click_coords(raw: &str) -> Option<(f64, f64)> {
    click_coords_value(&parse_state(raw))
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, limit: usize) -> String {
    let mut out: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        out.push('…');
    }
    out
}

async fn body_snippet(page: &Page, limit: usize) -> String {
    let body = eval_str(page, "document.body ? document.body.innerText : ''").await;
    truncate_chars(&collapse_ws(&body), limit)
}

async fn navigate_to_hub(page: &Page) -> Result<(), String> {
    match tokio::time::timeout(Duration::from_secs(30), page.goto(SKILL_HUB_URL)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(format!("打开 RedSkill 页面失败：{e}")),
        // SPA 页面常驻长连接，load 事件可能一直不触发；后续轮询按钮即可。
        Err(_) => Ok(()),
    }
}

async fn current_url(page: &Page) -> String {
    page.url().await.ok().flatten().unwrap_or_default()
}

/// 当前页面是否被踢回创作者登录页（如 `/login?redirectReason=401&lastUrl=...`）。
fn is_login_redirect(url: &str) -> bool {
    url.contains("creator.xiaohongshu.com") && url.to_ascii_lowercase().contains("/login")
}

/// 打开 RedSkill 页；若被重定向回登录页，重放一次已保存登录态再进。
///
/// 2026-12-17 真机：刚扫码登录后立刻导航 `/new/skill-hub` 会撞上
/// `/login?source=&redirectReason=401&lastUrl=%2Fnew%2Fskill-hub`，同一份 cookie 立刻重跑
/// 却能恢复——登录态本身有效，只是首次跳转未落稳。这里重放 `xhs-session.json` 并再导航
/// 一次，不让用户白白重扫。
async fn enter_hub(browser: &Browser, page: &Page) -> Result<(), String> {
    navigate_to_hub(page).await?;
    let first = current_url(page).await;
    if !is_login_redirect(&first) {
        return Ok(());
    }
    cdp::sleep_ms(800).await;
    if let crate::xhs::RestoreOutcome::Failed(failure) =
        crate::xhs::restore_session(browser, page).await
    {
        return Err(format!(
            "打开 RedSkill 页面被重定向到登录页（{first}），重放已保存登录态失败（{}）；请用 --headed 重新扫码后再试",
            failure.as_str()
        ));
    }
    navigate_to_hub(page).await?;
    let second = current_url(page).await;
    if is_login_redirect(&second) {
        return Err(format!(
            "打开 RedSkill 页面仍被重定向到登录页（{second}）：登录态未生效或已过期，请用 --headed 重新扫码后再试"
        ));
    }
    Ok(())
}

/// 通用「可信点击落点」助手：平台页面会挂各种悬浮气泡（实测 2026-12-18 是右下角
/// 「智能客服上线啦」盖住发布按钮中心），CDP 点击坐标落到气泡上时按钮根本收不到
/// click，表现为「点完什么也没发生」。助手在目标控件矩形内多点采样，用
/// `elementFromPoint` 找真正命中控件自身或后代的位置；全被遮挡时返回首个遮挡元素，
/// 供调用方给出「关闭悬浮层后重试」的可执行提示，而不是盲点或空等。
const FREE_POINT_HELPER_JS: &str = r#"(() => {
  if (window.__moonpubFreePoint) return 'installed';
  window.__moonpubFreePoint = function(el, r) {
    const pts = [[0.5,0.5],[0.5,0.3],[0.5,0.7],[0.25,0.5],[0.75,0.5],[0.15,0.3],[0.85,0.3],[0.15,0.7],[0.85,0.7]];
    let blocker = '';
    for (const [fx, fy] of pts) {
      const x = r.left + r.width * fx, y = r.top + r.height * fy;
      const hit = document.elementFromPoint(x, y);
      if (hit && (hit === el || el.contains(hit))) return {x, y, blocker: ''};
      if (!blocker) blocker = hit ? ((hit.tagName || '') + '|' + String(hit.className || '') + '|' + String(hit.innerText || '').trim().slice(0, 40)) : 'none';
    }
    return {x: r.left + r.width / 2, y: r.top + r.height / 2, blocker: blocker || 'none'};
  };
  return 'installed';
})()"#;

fn blocked_message(label: &str, state: &serde_json::Value) -> String {
    format!(
        "「{label}」被页面悬浮元素遮挡（{}），无法发出可信点击；请关闭页面上的弹窗/悬浮气泡后重试",
        state["blocker"].as_str().unwrap_or("未知元素")
    )
}

const UPLOAD_BTN_JS: &str = r#"(() => {
  const btns = Array.from(document.querySelectorAll('.skill-hub-index button, .skill-home button, .skill-home__empty-btn, .microapp-container button, button'));
  // 2026-12-18 真机：页面按钮文案变成「上传skill」（小写 s），大小写不敏感匹配 才能点到。
  const hit = btns.find(e => (e.innerText || '').trim().replace(/\s+/g, '').toLowerCase().includes('上传skill') && e.getClientRects().length > 0);
  if (!hit) return JSON.stringify({found:false});
  hit.scrollIntoView({block:'center', behavior:'instant'});
  const r = hit.getBoundingClientRect();
  const fp = (window.__moonpubFreePoint ? window.__moonpubFreePoint(hit, r) : {x: r.left + r.width/2, y: r.top + r.height/2, blocker: ''});
  return JSON.stringify({found:true, x: fp.x, y: fp.y, blocked: fp.blocker !== '', blocker: fp.blocker});
})()"#;

async fn click_upload_button(page: &Page) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(UPLOAD_BTN_WAIT_MS);
    loop {
        let state = parse_state(&eval_str(page, UPLOAD_BTN_JS).await);
        if state["found"] == true && state["blocked"] != true {
            let (x, y) =
                click_coords_value(&state).ok_or_else(|| "「上传skill」按钮坐标缺失".to_owned())?;
            page.click(Point::new(x, y))
                .await
                .map_err(|e| format!("点击「上传skill」失败：{e}"))?;
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            if state["blocked"] == true {
                return Err(blocked_message("上传skill", &state));
            }
            let url = current_url(page).await;
            let snippet = body_snippet(page, 160).await;
            if is_login_redirect(&url) {
                return Err(format!(
                    "等待「上传skill」按钮超时 {UPLOAD_BTN_WAIT_MS}ms：页面被重定向到登录页（{url}）；请确认登录态生效，或用 --headed 重新扫码"
                ));
            }
            return Err(format!(
                "等待「上传skill」按钮超时 {UPLOAD_BTN_WAIT_MS}ms（当前 {url}；页面文案：{snippet}）；请确认已登录且创作中心页面正常"
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

/// 等 `input[type=file][accept='.zip']` 出现并通过 CDP DOM 域注入本地 zip。
/// 连续查到 `node_id == 0` 表示页面还没渲染到上传视图，不是错误，继续轮询。
async fn attach_zip(page: &Page, zip_path: &str) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(FILE_INPUT_WAIT_MS);
    loop {
        let doc = page
            .execute(GetDocumentParams::builder().depth(0).pierce(true).build())
            .await
            .map_err(|e| format!("读取上传页 DOM 失败：{e}"))?;
        let query = page
            .execute(QuerySelectorParams::new(
                doc.result.root.node_id,
                "input[type=file][accept='.zip']",
            ))
            .await
            .map_err(|e| format!("查找 zip 上传控件失败：{e}"))?;
        if *query.result.node_id.inner() != 0 {
            let params = SetFileInputFilesParams::builder()
                .files(vec![zip_path.to_owned()])
                .node_id(query.result.node_id)
                .build()
                .map_err(|e| format!("构造文件注入参数失败：{e}"))?;
            page.execute(params)
                .await
                .map_err(|e| format!("注入 zip 文件失败：{e}"))?;
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "点击「上传Skill」后 {FILE_INPUT_WAIT_MS}ms 内没有出现 zip 文件输入框；页面可能改版或停留在其它分支：{}",
                body_snippet(page, 200).await
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

const UPLOAD_STATE_JS: &str = r#"(() => {
  const root = document.querySelector('.skill-upload');
  if (!root) return JSON.stringify({stage:'missing'});
  const text = root.innerText || '';
  return JSON.stringify({
    stage: 'present',
    selected: /重新上传|已选择\s*\d+\s*个文件/.test(text),
    failed: /上传失败|解析失败|格式不支持|文件过大/.test(text)
  });
})()"#;

async fn wait_upload_done(page: &Page) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(UPLOAD_DONE_WAIT_MS);
    loop {
        let state = parse_state(&eval_str(page, UPLOAD_STATE_JS).await);
        if state["failed"] == true {
            return Err(format!(
                "平台提示 Skill 包上传或解析失败：{}",
                body_snippet(page, 200).await
            ));
        }
        if state["selected"] == true {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "注入 zip 后 {UPLOAD_DONE_WAIT_MS}ms 内页面没有显示「已选择 N 个文件 / 重新上传」；SKILL.md 可能不合法或网络过慢：{}",
                body_snippet(page, 200).await
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

const SOURCE_STATE_JS: &str = r#"(() => {
  const radio = document.querySelector('.skill-upload__source-options input[value="original"]');
  const repost = document.querySelector('.skill-upload__source-options input[value="repost"]');
  return JSON.stringify({found: !!radio, checked: !!(radio && radio.checked), repostChecked: !!(repost && repost.checked)});
})()"#;

const SELECT_ORIGINAL_JS: &str = r#"(() => {
  const radio = document.querySelector('.skill-upload__source-options input[value="original"]');
  if (!radio) return JSON.stringify({ok:false});
  const box = radio.closest('.d-radio');
  const sim = box ? box.querySelector('.d-radio-simulator') : null;
  const target = sim || radio;
  target.scrollIntoView({block:'center', behavior:'instant'});
  const r = target.getBoundingClientRect();
  const fp = (window.__moonpubFreePoint ? window.__moonpubFreePoint(target, r) : {x: r.left + r.width/2, y: r.top + r.height/2, blocker: ''});
  return JSON.stringify({ok:true, x: fp.x, y: fp.y, blocked: fp.blocker !== '', blocker: fp.blocker});
})()"#;

/// 来源固定走「原创」分支（页面默认值）。2026-12-17 只校准了原创分支，
/// `repost` 分支的表单没跑过，这里只检测、不点击——被选中就拒绝。
async fn ensure_original_source(page: &Page) -> Result<(), String> {
    let state = parse_state(&eval_str(page, SOURCE_STATE_JS).await);
    if state["repostChecked"] == true {
        return Err(
            "页面上选中的是『转载/搬运』来源分支；本命令只实现了原创分支（页面默认选中原创），请先切回原创后重试".to_owned(),
        );
    }
    if state["checked"] == true {
        return Ok(());
    }
    let raw = eval_str(page, SELECT_ORIGINAL_JS).await;
    let state = parse_state(&raw);
    if state["blocked"] == true {
        return Err(blocked_message("原创来源单选", &state));
    }
    let (x, y) = click_coords(&raw).ok_or_else(|| "找不到原创来源单选控件".to_owned())?;
    page.click(Point::new(x, y))
        .await
        .map_err(|e| format!("选择原创来源失败：{e}"))?;
    cdp::sleep_ms(600).await;
    let state = parse_state(&eval_str(page, SOURCE_STATE_JS).await);
    if state["checked"] != true {
        return Err("未能选中原创来源分支（页面布局可能已改版）".to_owned());
    }
    Ok(())
}

const NEXT_BTN_STATE_JS: &str = r#"(() => {
  const b = document.querySelector('.skill-upload__next-btn');
  if (!b) return JSON.stringify({found:false});
  b.scrollIntoView({block:'center', behavior:'instant'});
  const r = b.getBoundingClientRect();
  const disabled = b.disabled === true || String(b.className).includes('disabled');
  if (disabled) return JSON.stringify({found:true, disabled:true, x: r.left + r.width/2, y: r.top + r.height/2, blocked:false, blocker:''});
  const fp = (window.__moonpubFreePoint ? window.__moonpubFreePoint(b, r) : {x: r.left + r.width/2, y: r.top + r.height/2, blocker: ''});
  return JSON.stringify({found:true, disabled, x: fp.x, y: fp.y, blocked: fp.blocker !== '', blocker: fp.blocker});
})()"#;

const CHECK_PROTOCOL_JS: &str = r#"(() => {
  const box = document.querySelector('.skill-upload__checkbox') || document.querySelector('.skill-upload__protocol');
  if (!box) return JSON.stringify({ok:false});
  box.scrollIntoView({block:'center', behavior:'instant'});
  const r = box.getBoundingClientRect();
  const fp = (window.__moonpubFreePoint ? window.__moonpubFreePoint(box, r) : {x: r.left + r.width/2, y: r.top + r.height/2, blocker: ''});
  return JSON.stringify({ok:true, x: fp.x, y: fp.y, blocked: fp.blocker !== '', blocker: fp.blocker});
})()"#;

#[derive(Debug, Clone, PartialEq)]
enum NextButton {
    Ready(f64, f64),
    Blocked(String),
    NotReady,
}

async fn wait_next_ready(page: &Page, wait_ms: u64) -> NextButton {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(wait_ms);
    let mut blocker: Option<String> = None;
    loop {
        let state = parse_state(&eval_str(page, NEXT_BTN_STATE_JS).await);
        if state["blocked"] == true {
            blocker = Some(state["blocker"].as_str().unwrap_or("未知元素").to_owned());
        } else if state["found"] == true
            && state["disabled"] == false
            && let Some((x, y)) = click_coords_value(&state)
        {
            return NextButton::Ready(x, y);
        }
        if tokio::time::Instant::now() >= deadline {
            return match blocker {
                Some(blocker) => NextButton::Blocked(blocker),
                None => NextButton::NotReady,
            };
        }
        cdp::sleep_ms(250).await;
    }
}

async fn advance_to_form(page: &Page) -> Result<(), String> {
    let coords = match wait_next_ready(page, 1_500).await {
        NextButton::Ready(x, y) => (x, y),
        NextButton::Blocked(blocker) => {
            let state = serde_json::json!({"blocker": blocker});
            return Err(blocked_message("下一步", &state));
        }
        NextButton::NotReady => {
            let raw = eval_str(page, CHECK_PROTOCOL_JS).await;
            let state = parse_state(&raw);
            if state["blocked"] == true {
                return Err(blocked_message("协议勾选框", &state));
            }
            let (x, y) = click_coords(&raw).ok_or_else(|| "找不到协议勾选框".to_owned())?;
            page.click(Point::new(x, y))
                .await
                .map_err(|e| format!("勾选协议失败：{e}"))?;
            match wait_next_ready(page, 5_000).await {
                NextButton::Ready(x, y) => (x, y),
                NextButton::Blocked(blocker) => {
                    let state = serde_json::json!({"blocker": blocker});
                    return Err(blocked_message("下一步", &state));
                }
                NextButton::NotReady => {
                    return Err(format!(
                        "勾选协议后「下一步」按钮仍不可用：{}",
                        body_snippet(page, 200).await
                    ));
                }
            }
        }
    };
    page.click(Point::new(coords.0, coords.1))
        .await
        .map_err(|e| format!("点击「下一步」失败：{e}"))?;
    Ok(())
}

const FORM_READY_JS: &str = r#"(() => {
  const form = document.querySelector('.skill-form');
  if (!form) return JSON.stringify({ready:false});
  const sels = [
    'input[placeholder="显示在笔记正文下方的skill组件"]',
    'input[placeholder="请输入唯一标识（英文、数字、连字符）"]',
    'textarea[placeholder="请简要描述你的Skill"]',
    'textarea[placeholder="请输入 Skill 详细介绍"]',
    'input[placeholder="请输入版本号，如 1.0.0"]'
  ];
  return JSON.stringify({ready: sels.every(s => document.querySelector(s))});
})()"#;

async fn wait_form_ready(page: &Page) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(FORM_WAIT_MS);
    loop {
        let state = parse_state(&eval_str(page, FORM_READY_JS).await);
        if state["ready"] == true {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(format!(
                "点击「下一步」后 {FORM_WAIT_MS}ms 内没有出现 Skill 表单：{}",
                body_snippet(page, 200).await
            ));
        }
        cdp::sleep_ms(POLL_MS).await;
    }
}

const FILL_FORM_JS: &str = r#"(() => {
  const setVal = (el, v) => {
    if (!el) return false;
    const proto = el.tagName === 'TEXTAREA' ? window.HTMLTextAreaElement.prototype : window.HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, 'value').set;
    setter.call(el, v);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return true;
  };
  const res = {};
  res.name = setVal(document.querySelector('input[placeholder="显示在笔记正文下方的skill组件"]'), @NAME@);
  res.id = setVal(document.querySelector('input[placeholder="请输入唯一标识（英文、数字、连字符）"]'), @ID@);
  res.desc = setVal(document.querySelector('textarea[placeholder="请简要描述你的Skill"]'), @INTRO@);
  res.intro = setVal(document.querySelector('textarea[placeholder="请输入 Skill 详细介绍"]'), @DETAILS@);
  res.version = setVal(document.querySelector('input[placeholder="请输入版本号，如 1.0.0"]'), @VERSION@);
  return JSON.stringify(res);
})()"#;

const FORM_VALUES_JS: &str = r#"(() => {
  const val = (sel) => { const el = document.querySelector(sel); return el ? el.value : null; };
  return JSON.stringify({
    name: val('input[placeholder="显示在笔记正文下方的skill组件"]'),
    id: val('input[placeholder="请输入唯一标识（英文、数字、连字符）"]'),
    desc: val('textarea[placeholder="请简要描述你的Skill"]'),
    intro: val('textarea[placeholder="请输入 Skill 详细介绍"]'),
    version: val('input[placeholder="请输入版本号，如 1.0.0"]')
  });
})()"#;

fn fill_form_js(form: &SkillForm) -> Result<String, String> {
    let literal = |text: &str| serde_json::to_string(text).map_err(|e| e.to_string());
    Ok(FILL_FORM_JS
        .replace("@NAME@", &literal(&form.name)?)
        .replace("@ID@", &literal(&form.skill_id)?)
        .replace("@INTRO@", &literal(&form.intro)?)
        .replace("@DETAILS@", &literal(&form.details)?)
        .replace("@VERSION@", &literal(&form.version)?))
}

async fn fill_form(page: &Page, form: &SkillForm) -> Result<(), String> {
    let raw = eval_str(page, &fill_form_js(form)?).await;
    let state = parse_state(&raw);
    let filled = ["name", "id", "desc", "intro", "version"]
        .iter()
        .all(|key| state[*key] == true);
    if !filled {
        return Err(format!("Skill 表单字段没有全部填上（页面可能改版）：{raw}"));
    }
    cdp::sleep_ms(400).await;
    let values = parse_state(&eval_str(page, FORM_VALUES_JS).await);
    let checks = [
        ("Skill 名称", "name", &form.name),
        ("Skill ID", "id", &form.skill_id),
        ("简介", "desc", &form.intro),
        ("Skill 介绍", "intro", &form.details),
        ("版本号", "version", &form.version),
    ];
    for (label, key, expected) in checks {
        if values[key].as_str() != Some(expected) {
            return Err(format!(
                "{label}回读不一致（页面可能截断了超长内容或改版）；期望 {expected:?}，页面为 {:?}",
                values[key]
            ));
        }
    }
    Ok(())
}

fn tag_probe_js(label_literal: &str) -> String {
    format!(
        r#"(() => {{
  const all = Array.from(document.querySelectorAll('.skill-form__tag'));
  const tag = all.find(e => (e.innerText || '').trim() === {label_literal});
  if (!tag) return JSON.stringify({{ok:false, rendered: all.map(e => (e.innerText || '').trim()).filter(Boolean)}});
  tag.scrollIntoView({{block:'center', behavior:'instant'}});
  const r = tag.getBoundingClientRect();
  const fp = (window.__moonpubFreePoint ? window.__moonpubFreePoint(tag, r) : {{x: r.left + r.width/2, y: r.top + r.height/2, blocker: ''}});
  return JSON.stringify({{ok:true, active: String(tag.className).includes('skill-form__tag--active'), x: fp.x, y: fp.y, blocked: fp.blocker !== '', blocker: fp.blocker}});
}})()"#
    )
}

fn tag_active_js(label_literal: &str) -> String {
    format!(
        r#"(() => {{
  const tag = Array.from(document.querySelectorAll('.skill-form__tag')).find(e => (e.innerText || '').trim() === {label_literal});
  return JSON.stringify({{ok: !!tag, active: !!tag && String(tag.className).includes('skill-form__tag--active')}});
}})()"#
    )
}

async fn wait_tag_active(page: &Page, label_literal: &str, wait_ms: u64) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(wait_ms);
    let js = tag_active_js(label_literal);
    loop {
        let state = parse_state(&eval_str(page, &js).await);
        if state["active"] == true {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        cdp::sleep_ms(250).await;
    }
}

async fn ensure_tags(page: &Page, tags: &[String]) -> Result<(), String> {
    for label in tags {
        let literal = serde_json::to_string(label).map_err(|e| e.to_string())?;
        // 2026-12-18 真机：表单字段已可填，但 `.skill-form__tag` 选项偶发晚渲染，
        // 一次探针没找到就退出会误报「页面标签可能改版」。在预算内轮询等它出现。
        let deadline = tokio::time::Instant::now() + Duration::from_millis(TAG_READY_WAIT_MS);
        let state = loop {
            let state = parse_state(&eval_str(page, &tag_probe_js(&literal)).await);
            if state["ok"] == true || tokio::time::Instant::now() >= deadline {
                break state;
            }
            cdp::sleep_ms(250).await;
        };
        if state["ok"] != true {
            let rendered = state["rendered"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str())
                        .collect::<Vec<_>>()
                        .join("、")
                })
                .unwrap_or_default();
            let rendered = if rendered.is_empty() {
                "页面当前没有任何 .skill-form__tag 元素".to_owned()
            } else {
                format!("页面已渲染的标签：{rendered}")
            };
            return Err(format!(
                "找不到场景标签「{label}」（等了 {}s，页面标签可能改版或未渲染；{rendered}）：{}",
                TAG_READY_WAIT_MS / 1000,
                body_snippet(page, 200).await
            ));
        }
        if state["active"] == true {
            continue;
        }
        if state["blocked"] == true {
            return Err(blocked_message(&format!("场景标签「{label}」"), &state));
        }
        let (x, y) =
            click_coords_value(&state).ok_or_else(|| format!("场景标签「{label}」坐标缺失"))?;
        page.click(Point::new(x, y))
            .await
            .map_err(|e| format!("点击场景标签「{label}」失败：{e}"))?;
        if !wait_tag_active(page, &literal, 2_500).await {
            return Err(format!("点击后场景标签「{label}」没有变为选中状态"));
        }
    }
    Ok(())
}

const PUBLISH_BTN_JS: &str = r#"(() => {
  const b = document.querySelector('.skill-form__btn-publish');
  if (!b) return JSON.stringify({found:false});
  b.scrollIntoView({block:'center', behavior:'instant'});
  const r = b.getBoundingClientRect();
  const disabled = b.disabled === true || String(b.className).includes('disabled');
  if (disabled) return JSON.stringify({found:true, disabled:true, x: r.left + r.width/2, y: r.top + r.height/2, blocked:false, blocker:''});
  // 2026-12-18 真机：右下角「智能客服上线啦」悬浮气泡盖住按钮中心，CDP 可信点击
  // 落到气泡上（按钮收不到 click）。统一用页面助手在按钮内找未被遮挡的位置。
  const fp = (window.__moonpubFreePoint ? window.__moonpubFreePoint(b, r) : {x: r.left + r.width/2, y: r.top + r.height/2, blocker: ''});
  return JSON.stringify({found:true, disabled, blocked: fp.blocker !== '', blocker: fp.blocker, x: fp.x, y: fp.y});
})()"#;

async fn click_publish(page: &Page) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(PUBLISH_ENABLE_WAIT_MS);
    loop {
        let state = parse_state(&eval_str(page, PUBLISH_BTN_JS).await);
        if state["found"] == true && state["disabled"] == false && state["blocked"] != true {
            let (x, y) =
                click_coords_value(&state).ok_or_else(|| "「发布Skill」按钮坐标缺失".to_owned())?;
            page.click(Point::new(x, y))
                .await
                .map_err(|e| format!("点击「发布Skill」失败：{e}"))?;
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            if state["blocked"] == true {
                return Err(blocked_message("发布Skill", &state));
            }
            return Err(format!(
                "填完表单后「发布Skill」按钮仍不可用（表单还有未满足的校验）：{}",
                body_snippet(page, 240).await
            ));
        }
        cdp::sleep_ms(300).await;
    }
}

const RESULT_STATE_JS: &str = r#"(() => {
  const visible = (e) => e.getClientRects().length > 0;
  const pick = (sel) => Array.from(document.querySelectorAll(sel)).filter(visible);
  const top = pick('.d-new-toast');
  const nodes = top.length ? top : pick('.d-toast, [class*=toast], [class*=Toast], [role=alert]');
  const toasts = Array.from(new Set(nodes.map(e => (e.innerText || '').trim()).filter(Boolean)));
  const form = document.querySelector('.skill-form');
  const btn = document.querySelector('.skill-form__btn-publish');
  const text = document.body ? document.body.innerText : '';
  return JSON.stringify({
    url: location.href,
    toasts,
    form: !!form && visible(form),
    busy: !!btn && (btn.disabled === true || String(btn.className).includes('loading')),
    body: text.slice(0, 6000),
    tail: text.slice(-1200)
  });
})()"#;

/// `wait_result` 的纯判定：只认页面 toast（或页面文案里的成功/失败提示）。
/// 单独抽出来是为了让「成功、失败、仍在等待」三种结局可单测，不依赖浏览器。
#[derive(Debug, Clone, PartialEq, Eq)]
enum PublishOutcome {
    Failed(String),
    Succeeded(String),
    Pending,
}

fn state_toasts(state: &serde_json::Value) -> Vec<String> {
    state["toasts"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str())
                .map(collapse_ws)
                .filter(|text| !text.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// 平台失败 toast 不是固定文案：实测同一接口会返回「Skill ID 已被占用」
/// （code 4002），只在出现「发布 Skill 失败」时判定失败会让流程白等到 45s 超时，
/// 而且 toast 消失后诊断里什么都不剩。这里按常见失败语义做通用识别。
fn toast_looks_like_failure(toast: &str) -> bool {
    const FAILURE_HINTS: &[&str] = &[
        "失败",
        "错误",
        "异常",
        "占用",
        "已存在",
        "重复",
        "无效",
        "违规",
        "不符合",
        "不合规",
        "必填",
        "不能为空",
        "请填写",
        "请选择",
        "请上传",
        "请稍后",
        "超时",
        "不支持",
        "超过",
        "超出",
        "已被",
        "有误",
        "请检查",
        "请修改",
    ];
    FAILURE_HINTS.iter().any(|hint| toast.contains(hint))
}

fn classify_publish_state(state: &serde_json::Value) -> PublishOutcome {
    let toasts = state_toasts(state);
    let toast_text = collapse_ws(&toasts.join(" "));
    if toast_text.contains("发布新版本成功") {
        return PublishOutcome::Succeeded("发布新版本成功".to_owned());
    }
    if toast_text.contains("发布成功") {
        return PublishOutcome::Succeeded("发布成功".to_owned());
    }
    if toast_text.contains("发布 Skill 失败")
        || toast_text.contains("发布Skill失败")
        || toast_looks_like_failure(&toast_text)
    {
        let message = if toast_text.is_empty() {
            "发布 Skill 失败".to_owned()
        } else {
            toast_text
        };
        let hint = if message.contains("文件格式") {
            "（检查 skill 包内是否有平台不支持的扩展名，如 .template；改为常见扩展名后重试）"
        } else {
            ""
        };
        return PublishOutcome::Failed(format!("平台返回发布失败提示：{message}{hint}"));
    }
    let body = state["body"].as_str().unwrap_or_default();
    let tail = state["tail"].as_str().unwrap_or_default();
    let text = collapse_ws(&format!("{} {}", collapse_ws(body), collapse_ws(tail)));
    if text.contains("发布 Skill 失败") {
        return PublishOutcome::Failed("平台返回发布失败提示：发布 Skill 失败".to_owned());
    }
    if text.contains("发布新版本成功") {
        return PublishOutcome::Succeeded("发布新版本成功".to_owned());
    }
    if text.contains("发布成功") {
        return PublishOutcome::Succeeded("发布成功".to_owned());
    }
    PublishOutcome::Pending
}

fn result_timeout_message(state: &serde_json::Value, seen_toasts: &[String]) -> String {
    let hint = match (state["form"] == true, state["busy"] == true) {
        (true, true) => "页面仍停在表单且发布按钮仍在加载，提交请求可能还没返回",
        (true, false) => "页面仍停在表单",
        _ => "表单已关闭但没有读到成功提示",
    };
    let url = state["url"].as_str().unwrap_or_default();
    let mut toasts = state_toasts(state);
    for toast in seen_toasts {
        if !toasts.contains(toast) {
            toasts.push(toast.clone());
        }
    }
    let body = collapse_ws(state["body"].as_str().unwrap_or_default());
    let tail = collapse_ws(state["tail"].as_str().unwrap_or_default());
    let snippet = if !tail.is_empty() {
        truncate_chars(&tail, 180)
    } else {
        truncate_chars(&body, 180)
    };
    let toast_note = if toasts.is_empty() {
        "无".to_owned()
    } else {
        toasts.join(" | ")
    };
    format!(
        "点击「发布Skill」后 {RESULT_WAIT_MS}ms 内没有读到平台成功提示（{hint}；当前 {url}；toast：{toast_note}；页面片段：{snippet}）。请先到小红书创作中心确认本次是否已提交，不要直接重试以免重复发布"
    )
}

async fn wait_result(page: &Page) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(RESULT_WAIT_MS);
    let mut last_state = serde_json::Value::Null;
    let mut seen_toasts: Vec<String> = Vec::new();
    loop {
        let state = parse_state(&eval_str(page, RESULT_STATE_JS).await);
        if !state.is_null() {
            for toast in state_toasts(&state) {
                if !seen_toasts.contains(&toast) {
                    seen_toasts.push(toast);
                }
            }
            last_state = state.clone();
        }
        match classify_publish_state(&state) {
            PublishOutcome::Failed(message) => return Err(message),
            PublishOutcome::Succeeded(outcome) => return Ok(outcome),
            PublishOutcome::Pending => {}
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(result_timeout_message(&last_state, &seen_toasts));
        }
        cdp::sleep_ms(250).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    fn sample_skill_dir(name: &str) -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join(name);
        write_file(
            &dir.join("SKILL.md"),
            b"---\nname: Demo Skill\ndescription: Demo description\nversion: 1.2.3\n---\n\n# Body\n\nUse it.\n",
        );
        write_file(&dir.join("scripts/run.sh"), b"echo hi\n");
        (temp, dir)
    }

    fn base_options(source: &Path) -> SkillUploadOptions {
        SkillUploadOptions {
            source: source.to_path_buf(),
            name: None,
            skill_id: None,
            intro: None,
            details: None,
            details_file: None,
            version: None,
            tags: Vec::new(),
            execute: false,
            headed: false,
            temporary_profile: false,
            quiet: true,
        }
    }

    fn deflate(bytes: &[u8]) -> Vec<u8> {
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn build_deflated_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let comp = deflate(data);
            let crc = crc32fast::hash(data);
            let offset = out.len() as u32;
            let name_bytes = name.as_bytes();
            let sizes = [
                crc,
                comp.len() as u32,
                data.len() as u32,
                name_bytes.len() as u32,
            ];
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0x0800u16.to_le_bytes());
            out.extend_from_slice(&8u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&sizes[0].to_le_bytes());
            out.extend_from_slice(&sizes[1].to_le_bytes());
            out.extend_from_slice(&sizes[2].to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&comp);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0x0800u16.to_le_bytes());
            central.extend_from_slice(&8u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&sizes[0].to_le_bytes());
            central.extend_from_slice(&sizes[1].to_le_bytes());
            central.extend_from_slice(&sizes[2].to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn temp_zip(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("skill.zip");
        write_file(&path, bytes);
        (temp, path)
    }

    #[test]
    fn field_units_counts_utf16_code_units() {
        assert_eq!(field_units("abc"), 3);
        assert_eq!(field_units("中文"), 2);
        assert_eq!(field_units("🚀"), 2);
        assert_eq!(MAX_NAME_UNITS, 15);
        assert_eq!(MAX_INTRO_UNITS, 1000);
        assert_eq!(MAX_DETAILS_UNITS, 10_000);
    }

    #[test]
    fn parse_skill_md_reads_frontmatter_and_body() {
        let raw = "\u{feff}---\r\nname: \"Quoted\"\r\nversion: '2.0.0'\r\ndescription: 简介\r\nunknown: x\r\n---\r\nbody line\r\nsecond\r\n";
        let parsed = parse_skill_md(raw);
        assert_eq!(parsed.name.as_deref(), Some("Quoted"));
        assert_eq!(parsed.version.as_deref(), Some("2.0.0"));
        assert_eq!(parsed.description.as_deref(), Some("简介"));
        assert_eq!(parsed.body, "body line\nsecond");

        let plain = parse_skill_md("# Title\nhello\n");
        assert_eq!(plain.name, None);
        assert_eq!(plain.version, None);
        assert_eq!(plain.body, "# Title\nhello");

        let unclosed = parse_skill_md("---\nname: Broken\nbody");
        assert_eq!(unclosed.name, None);
        assert_eq!(unclosed.body, "---\nname: Broken\nbody");

        let folded = parse_skill_md(
            "---\nname: Folded\ndescription:\n  first line\n  second line\nversion: 1.0.0\n---\nbody",
        );
        assert_eq!(
            folded.description.as_deref(),
            Some("first line second line")
        );
        assert_eq!(folded.version.as_deref(), Some("1.0.0"));

        let literal = parse_skill_md(
            "---\ndescription: |-\n  line one\n  line two\nversion: 2.0.0\n---\nbody",
        );
        assert_eq!(literal.description.as_deref(), Some("line one\nline two"));
        assert_eq!(literal.version.as_deref(), Some("2.0.0"));
    }

    #[test]
    fn slugify_id_normalizes_names() {
        assert_eq!(slugify_id("My Cool_Skill!"), "my-cool-skill");
        assert_eq!(slugify_id("--abc--"), "abc");
        assert_eq!(slugify_id("a__b"), "a-b");
        assert_eq!(slugify_id("中文名"), "");
    }

    #[test]
    fn normalize_tags_splits_dedupes_and_rejects_unknown() {
        let tags = normalize_tags(&[
            "编程开发, 效率工具|编程开发".to_owned(),
            "内容创作".to_owned(),
        ])
        .unwrap();
        assert_eq!(tags, vec!["编程开发", "效率工具", "内容创作"]);
        assert!(normalize_tags(&[]).unwrap().is_empty());
        assert!(normalize_tags(&[" , ".to_owned()]).unwrap().is_empty());

        let err = normalize_tags(&["不存在的标签".to_owned()]).unwrap_err();
        assert!(err.contains("未知场景标签"), "{err}");
        for label in SCENE_TAGS {
            assert!(err.contains(label), "{err} 缺 {label}");
        }
    }

    #[test]
    fn validate_field_and_skill_id_boundaries() {
        assert_eq!(validate_field("名称", &"a".repeat(15), 15).unwrap(), 15);
        assert!(validate_field("名称", &"a".repeat(16), 15).is_err());
        assert!(
            validate_field("名称", "", 15)
                .unwrap_err()
                .contains("不能为空")
        );
        assert!(validate_field("简介", &"🚀".repeat(8), 15).is_err());

        assert!(validate_skill_id("my-skill-1").is_ok());
        assert!(validate_skill_id("").is_err());
        assert!(validate_skill_id("中文").is_err());
        assert!(validate_skill_id(&"a".repeat(MAX_SKILL_ID_UNITS)).is_ok());
        assert!(validate_skill_id(&"a".repeat(MAX_SKILL_ID_UNITS + 1)).is_err());
    }

    #[test]
    fn directory_bundle_is_deterministic_and_reproducible() {
        let (_temp, dir) = sample_skill_dir("demo-skill");
        let opts = base_options(&dir);
        let first = prepare(&opts).unwrap();
        let second = prepare(&opts).unwrap();
        assert_eq!(first.bundle.kind, "directory");
        assert_eq!(first.bundle.zip_bytes, second.bundle.zip_bytes);
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(
            first.sha256,
            format!("{:x}", Sha256::digest(&first.bundle.zip_bytes))
        );
        assert_eq!(first.bundle.file_count, 2);
        assert_eq!(
            first.form.name, "Demo Skill",
            "frontmatter name wins over directory name"
        );
        assert_eq!(first.form.skill_id, "demo-skill");
        assert_eq!(first.form.version, "1.2.3");
        assert_eq!(first.form.intro, "Demo description");
        assert!(first.form.details.starts_with("# Body"));
        assert_eq!(
            first.warnings,
            vec!["未指定场景标签（--tag）：本次提交不带场景标签。".to_owned()]
        );
        let entries = parse_zip_entries(&first.bundle.zip_bytes).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["demo-skill/SKILL.md", "demo-skill/scripts/run.sh"]
        );
        for entry in &entries {
            assert_eq!(entry.method, 0);
        }
    }

    #[test]
    fn parse_skill_md_reads_display_name_and_description_zh() {
        let raw = "---\nname: my-cool-skill\ndisplay_name: 酷技能\ndescription_zh: 中文简介\nversion: 1.0.0\n---\nbody";
        let parsed = parse_skill_md(raw);
        assert_eq!(parsed.display_name.as_deref(), Some("酷技能"));
        assert_eq!(parsed.description_zh.as_deref(), Some("中文简介"));
        assert_eq!(parsed.name.as_deref(), Some("my-cool-skill"));

        let camel = parse_skill_md(
            "---\ndisplayName: 驼峰名\ndescriptionZh: >\n  折叠简介\nversion: 1.0.0\n---\nbody",
        );
        assert_eq!(camel.display_name.as_deref(), Some("驼峰名"));
        assert_eq!(camel.description_zh.as_deref(), Some("折叠简介"));
    }

    #[test]
    fn frontmatter_display_fields_beat_slug_but_lose_to_flags() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("long-ascii-skill-name");
        write_file(
            &dir.join("SKILL.md"),
            "---\nname: long-ascii-skill-name\ndisplay_name: 中文展示名\ndescription: a very long english description\ndescription_zh: 一句话中文简介\nversion: 1.0.0\n---\nbody"
                .as_bytes(),
        );
        let prepared = prepare(&base_options(&dir)).unwrap();
        assert_eq!(prepared.form.name, "中文展示名");
        assert_eq!(prepared.form.intro, "一句话中文简介");

        let mut opts = base_options(&dir);
        opts.name = Some("命令行名称".to_owned());
        opts.intro = Some("命令行简介".to_owned());
        let prepared = prepare(&opts).unwrap();
        assert_eq!(prepared.form.name, "命令行名称");
        assert_eq!(prepared.form.intro, "命令行简介");
    }

    #[test]
    fn overlong_defaults_point_at_override_flags() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("too-long");
        write_file(
            &dir.join("SKILL.md"),
            format!(
                "---\nname: {}\nversion: 1.0.0\n---\nbody",
                "a".repeat(MAX_NAME_UNITS + 1)
            )
            .as_bytes(),
        );
        let err = prepare(&base_options(&dir)).unwrap_err();
        assert!(err.contains("--name"), "{err}");
        assert!(err.contains("display_name"), "{err}");

        write_file(
            &dir.join("SKILL.md"),
            format!(
                "---\nname: ok\ndescription: {}\nversion: 1.0.0\n---\nbody",
                "简".repeat(MAX_INTRO_UNITS + 1)
            )
            .as_bytes(),
        );
        let err = prepare(&base_options(&dir)).unwrap_err();
        assert!(err.contains("--intro"), "{err}");
        assert!(err.contains("description_zh"), "{err}");

        write_file(
            &dir.join("SKILL.md"),
            format!(
                "---\nname: ok\ndescription: 短简介\nversion: 1.0.0\n---\n{}",
                "字".repeat(MAX_DETAILS_UNITS + 1)
            )
            .as_bytes(),
        );
        let err = prepare(&base_options(&dir)).unwrap_err();
        assert!(err.contains("--details-file"), "{err}");
    }

    #[test]
    fn directory_bundle_skips_vcs_noise_and_keeps_sorted_entries() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("pack");
        write_file(&dir.join("SKILL.md"), b"---\nversion: 1.0.0\n---\nbody");
        write_file(&dir.join(".git/config"), b"x");
        write_file(&dir.join(".DS_Store"), b"x");
        write_file(&dir.join("__MACOSX/._SKILL.md"), b"x");
        write_file(&dir.join("__pycache__/mod.cpython-312.pyc"), b"x");
        write_file(&dir.join("scripts/gen.pyc"), b"x");
        write_file(&dir.join("scripts/gen.pyo"), b"x");
        write_file(&dir.join(".pytest_cache/v/cache/nodeids"), b"x");
        write_file(&dir.join(".mypy_cache/3.12/x.json"), b"x");
        write_file(&dir.join(".ruff_cache/0.6/x"), b"x");
        write_file(&dir.join("Thumbs.db"), b"x");
        write_file(&dir.join("b.txt"), b"b");
        write_file(&dir.join("a/z.txt"), b"z");
        let bundle = load_directory(&dir).unwrap();
        assert_eq!(bundle.file_count, 3);
        let entries = parse_zip_entries(&bundle.zip_bytes).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["pack/SKILL.md", "pack/a/z.txt", "pack/b.txt"]);
    }

    #[test]
    fn directory_without_root_skill_md_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("no-skill");
        write_file(&dir.join("nested/SKILL.md"), b"body");
        let err = load_directory(&dir).unwrap_err();
        assert!(err.contains("缺少 SKILL.md"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_in_directory_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("linked");
        write_file(&dir.join("SKILL.md"), b"body");
        std::os::unix::fs::symlink(temp.path(), dir.join("escape")).unwrap();
        let err = load_directory(&dir).unwrap_err();
        assert!(err.contains("符号链接"), "{err}");
    }

    #[test]
    fn oversized_file_and_empty_bundle_are_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("big");
        write_file(&dir.join("SKILL.md"), b"body");
        let big = std::fs::File::create(dir.join("big.bin")).unwrap();
        big.set_len(MAX_FILE_BYTES + 1).unwrap();
        let err = load_directory(&dir).unwrap_err();
        assert!(err.contains("10MB"), "{err}");

        assert!(check_bundle_limits(0, [].into_iter()).is_err());
        let total: u64 = (0..4).map(|_| MAX_FILE_BYTES).sum();
        assert!(total > MAX_TOTAL_BYTES);
        let err = check_bundle_limits(4, [MAX_FILE_BYTES; 4].into_iter()).unwrap_err();
        assert!(err.contains("30MB"), "{err}");
    }

    #[test]
    fn existing_zip_is_uploaded_as_is_with_recomputed_sha() {
        let entries = vec![
            (
                "pkg/SKILL.md".to_owned(),
                b"---\nname: Zip Skill\ndescription: From zip\nversion: 0.1.0\n---\n\nzip body"
                    .to_vec(),
            ),
            ("pkg/notes.txt".to_owned(), b"notes".to_vec()),
        ];
        let original = build_stored_zip(&entries).unwrap();
        let (_temp, path) = temp_zip(&original);
        let opts = base_options(&path);
        let prepared = prepare(&opts).unwrap();
        assert_eq!(prepared.bundle.kind, "zip");
        assert_eq!(prepared.bundle.zip_bytes, original);
        assert_eq!(prepared.sha256, format!("{:x}", Sha256::digest(&original)));
        assert_eq!(prepared.form.name, "Zip Skill");
        assert_eq!(prepared.form.skill_id, "skill");
        assert_eq!(prepared.form.intro, "From zip");
        assert_eq!(prepared.form.version, "0.1.0");
        let report = report_from(&prepared, "plan");
        assert!(!report.bundle.packaged_by_moonpub);
        assert_eq!(report.bundle.file_count, 2);
    }

    #[test]
    fn deflated_zip_entry_is_extracted_and_verified() {
        let skill_md = b"---\nname: Deflated\ndescription: packed\nversion: 1.0.0\n---\nbody";
        let bytes = build_deflated_zip(&[
            ("pkg/SKILL.md", skill_md),
            ("pkg/data.txt", b"hello deflate"),
        ]);
        let (_temp, path) = temp_zip(&bytes);
        let bundle = load_zip_file(&path).unwrap();
        assert_eq!(bundle.file_count, 2);
        assert_eq!(bundle.skill_md_raw.as_bytes(), skill_md);
        let entries = parse_zip_entries(&bytes).unwrap();
        assert!(entries.iter().all(|entry| entry.method == 8));
        let extracted = extract_entry(&bytes, &entries[1]).unwrap();
        assert_eq!(extracted, b"hello deflate");
    }

    #[test]
    fn root_skill_md_wins_over_nested_copy() {
        let bytes = build_stored_zip(&[
            (
                "pkg/sub/SKILL.md".to_owned(),
                b"---\nname: Nested\nversion: 1.0.0\n---\nbody".to_vec(),
            ),
            (
                "pkg/SKILL.md".to_owned(),
                b"---\nname: Shallow\nversion: 1.0.0\n---\nbody".to_vec(),
            ),
        ])
        .unwrap();
        let (_temp, path) = temp_zip(&bytes);
        let bundle = load_zip_file(&path).unwrap();
        assert!(bundle.skill_md_raw.contains("Shallow"));
    }

    #[test]
    fn broken_zips_are_rejected_with_reasons() {
        let skill = b"---\nname: Bad\nversion: 1.0.0\n---\nbody".to_vec();
        let no_skill = build_stored_zip(&[("pkg/notes.txt".to_owned(), b"x".to_vec())]).unwrap();
        let (_temp, path) = temp_zip(&no_skill);
        assert!(load_zip_file(&path).unwrap_err().contains("没有 SKILL.md"));

        let mut crc_broken =
            build_stored_zip(&[("pkg/SKILL.md".to_owned(), b"CRCMARKER".to_vec())]).unwrap();
        let pos = crc_broken
            .windows(9)
            .position(|window| window == b"CRCMARKER")
            .unwrap();
        crc_broken[pos] ^= 0xff;
        let (_temp, path) = temp_zip(&crc_broken);
        let err = load_zip_file(&path).unwrap_err();
        assert!(err.contains("CRC"), "{err}");

        let mut zip64 = build_stored_zip(&[("pkg/SKILL.md".to_owned(), skill.clone())]).unwrap();
        let eocd = find_eocd(&zip64).unwrap();
        zip64[eocd + 8..eocd + 12].fill(0xff);
        let (_temp, path) = temp_zip(&zip64);
        assert!(load_zip_file(&path).unwrap_err().contains("ZIP64"));

        let (_temp, path) = temp_zip(b"not a zip at all");
        assert!(load_zip_file(&path).unwrap_err().contains("zip"));
    }

    #[test]
    fn unsupported_compression_method_is_rejected() {
        let mut bytes = build_stored_zip(&[("pkg/SKILL.md".to_owned(), b"body".to_vec())]).unwrap();
        let entries = parse_zip_entries(&bytes).unwrap();
        let local = entries[0].local_offset as usize;
        bytes[local + 8..local + 10].copy_from_slice(&12u16.to_le_bytes());
        let mut entry = entries[0].clone();
        entry.method = 12;
        let err = extract_entry(&bytes, &entry).unwrap_err();
        assert!(err.contains("不支持的 zip 压缩方式 12"), "{err}");
    }

    #[test]
    fn resolve_form_defaults_overrides_and_warnings() {
        let (_temp, dir) = sample_skill_dir("demo-skill");
        let mut opts = base_options(&dir);
        opts.name = Some("Override Name".to_owned());
        opts.skill_id = Some("custom-id".to_owned());
        opts.intro = Some("Override intro".to_owned());
        opts.details = Some("Override details".to_owned());
        opts.version = Some("9.9.9".to_owned());
        opts.tags = vec!["编程开发".to_owned()];
        let prepared = prepare(&opts).unwrap();
        assert_eq!(prepared.form.name, "Override Name");
        assert_eq!(prepared.form.skill_id, "custom-id");
        assert_eq!(prepared.form.intro, "Override intro");
        assert_eq!(prepared.form.details, "Override details");
        assert_eq!(prepared.form.version, "9.9.9");
        assert_eq!(prepared.form.tags, vec!["编程开发"]);
        assert!(prepared.warnings.is_empty());

        let notes = dir.join("notes.md");
        write_file(&notes, b"details from file\n");
        let mut opts = base_options(&dir);
        opts.details_file = Some(notes.clone());
        assert_eq!(prepare(&opts).unwrap().form.details, "details from file");

        opts.details = Some("inline".to_owned());
        assert!(
            prepare(&opts)
                .unwrap_err()
                .contains("--details 与 --details-file 不能同时使用")
        );

        let mut opts = base_options(&dir);
        opts.tags = vec!["不存在".to_owned()];
        assert!(prepare(&opts).unwrap_err().contains("未知场景标签"));
    }

    #[test]
    fn copy_risk_scan_covers_name_intro_and_details_deduped() {
        let findings = scan_skill_copy_risk(
            "国家级工具",
            "行业第一的教程，国家级工具，国家级工具",
            "最好的选择，国家级工具",
        );
        assert_eq!(
            findings,
            vec![
                SkillCopyRiskFinding {
                    word: "国家级".to_owned(),
                    origin: "name".to_owned(),
                },
                SkillCopyRiskFinding {
                    word: "国家级".to_owned(),
                    origin: "intro".to_owned(),
                },
                SkillCopyRiskFinding {
                    word: "第一".to_owned(),
                    origin: "intro".to_owned(),
                },
                SkillCopyRiskFinding {
                    word: "国家级".to_owned(),
                    origin: "details".to_owned(),
                },
            ],
            "三字段各扫、同字段重词去重、notice 级的「最好」不收"
        );
        assert!(scan_skill_copy_risk("效率工具", "整理笔记", "步骤清晰").is_empty());
        assert!(scan_skill_copy_risk("", "", "").is_empty());
    }

    #[test]
    fn copy_risk_listing_truncates_after_five_and_reports_total() {
        let findings: Vec<SkillCopyRiskFinding> = (0..7)
            .map(|i| SkillCopyRiskFinding {
                word: format!("词{i}"),
                origin: "intro".to_owned(),
            })
            .collect();
        let listed = list_skill_copy_risk_findings(&findings);
        assert_eq!(
            listed,
            "词0@intro、词1@intro、词2@intro、词3@intro、词4@intro 等 7 处"
        );
        let warning = skill_copy_risk_warning(&findings);
        assert!(warning.contains("7 处"), "{warning}");
        assert!(warning.contains(&listed), "{warning}");
        let refusal = skill_copy_risk_refusal(&findings).unwrap();
        assert!(refusal.contains("拒绝 --execute"), "{refusal}");
        assert!(skill_copy_risk_refusal(&[]).is_none());
    }

    #[test]
    fn dry_run_warns_on_copy_risk_and_execute_refuses_before_browser() {
        let (_temp, dir) = sample_skill_dir("demo-skill");
        let mut opts = base_options(&dir);
        opts.tags = vec!["效率工具".to_owned()];
        opts.intro = Some("行业第一的教程".to_owned());
        let report = run_xhs_skill_upload(&opts).expect("预演不因文案高危词拒");
        assert_eq!(
            report.copy_risk_high,
            vec![SkillCopyRiskFinding {
                word: "第一".to_owned(),
                origin: "intro".to_owned(),
            }]
        );
        assert!(
            report.warnings.iter().any(|w| w.contains("广告法高危词")),
            "{:?}",
            report.warnings
        );
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["copy_risk_high"][0]["word"], "第一");
        assert_eq!(json["copy_risk_high"][0]["origin"], "intro");
        let text = report_text(&report);
        assert!(text.contains("广告法高危词"), "{text}");
        assert!(text.contains("第一@intro"), "{text}");

        opts.execute = true;
        let err = run_xhs_skill_upload(&opts).unwrap_err();
        assert!(matches!(err, SkillUploadError::Preflight(_)), "{err:?}");
        let text = err.to_string();
        assert!(text.contains("拒绝 --execute"), "{text}");
        assert!(text.contains("第一@intro"), "{text}");
    }

    #[test]
    fn diversion_scan_covers_name_intro_details_and_tags_deduped() {
        let tags = vec!["效率工具".to_owned()];
        let findings = scan_skill_diversion(
            "加微信助手",
            "私聊我，看 github.com，私聊我",
            "VX: demo，扫码领取",
            &tags,
        );
        assert_eq!(
            findings,
            vec![
                SkillDiversionFinding {
                    word: "加微信".to_owned(),
                    origin: "name".to_owned(),
                },
                SkillDiversionFinding {
                    word: "私聊".to_owned(),
                    origin: "intro".to_owned(),
                },
                SkillDiversionFinding {
                    word: "站外域名（github.com）".to_owned(),
                    origin: "intro".to_owned(),
                },
                SkillDiversionFinding {
                    word: "扫码".to_owned(),
                    origin: "details".to_owned(),
                },
                SkillDiversionFinding {
                    word: "vx".to_owned(),
                    origin: "details".to_owned(),
                },
            ],
            "四字段各扫、同字段重词去重"
        );
        let clean = scan_skill_diversion("效率工具", "整理笔记", "步骤清晰", &tags);
        assert!(clean.is_empty());
    }

    #[test]
    fn dry_run_warns_on_diversion_and_execute_refuses_before_browser() {
        let (_temp, dir) = sample_skill_dir("demo-skill");
        let mut opts = base_options(&dir);
        opts.intro = Some("想拿模板请私聊，或访问 github.com/demo".to_owned());
        let report = run_xhs_skill_upload(&opts).expect("预演不因站外导流拒");
        assert_eq!(
            report.diversion_hits,
            vec![
                SkillDiversionFinding {
                    word: "私聊".to_owned(),
                    origin: "intro".to_owned(),
                },
                SkillDiversionFinding {
                    word: "站外域名（github.com）".to_owned(),
                    origin: "intro".to_owned(),
                },
            ]
        );
        assert!(
            report.warnings.iter().any(|w| w.contains("站外导流")),
            "{:?}",
            report.warnings
        );
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["diversion_hits"][0]["word"], "私聊");
        assert_eq!(json["diversion_hits"][0]["origin"], "intro");
        assert!(report_text(&report).contains("站外导流"));

        opts.execute = true;
        let err = run_xhs_skill_upload(&opts).unwrap_err();
        assert!(matches!(err, SkillUploadError::Preflight(_)), "{err:?}");
        let text = err.to_string();
        assert!(text.contains("拒绝 --execute"), "{text}");
        assert!(text.contains("站外导流"), "{text}");
        assert!(text.contains("私聊@intro"), "{text}");
    }

    #[test]
    fn copy_risk_refusal_takes_precedence_over_diversion_refusal() {
        let (_temp, dir) = sample_skill_dir("demo-skill");
        let mut opts = base_options(&dir);
        opts.intro = Some("全网第一的教程，私聊我".to_owned());
        opts.execute = true;
        let err = run_xhs_skill_upload(&opts).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("广告法高危词"), "{text}");
        assert!(!text.contains("站外导流"), "{text}");
    }

    #[test]
    fn missing_version_and_bad_source_are_preflight_errors() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("no-version");
        write_file(
            &dir.join("SKILL.md"),
            b"---\nname: X\ndescription: Y\n---\nbody",
        );
        let err = prepare(&base_options(&dir)).unwrap_err();
        assert!(err.contains("版本号为空"), "{err}");

        let txt = temp.path().join("notes.md");
        write_file(&txt, b"hello");
        let err = prepare(&base_options(&txt)).unwrap_err();
        assert!(err.contains("SKILL.md"), "{err}");

        let err = run_xhs_skill_upload(&base_options(&dir)).unwrap_err();
        assert!(matches!(err, SkillUploadError::Preflight(_)));
        assert!(err.to_string().contains("版本号为空"));
    }

    #[test]
    fn dry_run_report_is_offline_and_structured() {
        let (_temp, dir) = sample_skill_dir("demo-skill");
        let mut opts = base_options(&dir);
        opts.tags = vec!["效率工具".to_owned()];
        let report = run_xhs_skill_upload(&opts).unwrap();
        assert_eq!(report.schema_version, "xhs-skill-upload/v1");
        assert_eq!(report.mode, "plan");
        assert!(!report.submitted);
        assert!(report.outcome.is_none());
        assert!(report.notice.contains("审核通过"));
        assert_eq!(report.skill.name_units, 10);
        assert_eq!(report.skill.tags, vec!["效率工具"]);
        assert!(report.bundle.packaged_by_moonpub);
        let value = serde_json::to_value(&report).unwrap();
        assert_eq!(value["schema_version"], "xhs-skill-upload/v1");

        let text = report_text(&report);
        assert!(text.contains("预演"), "{text}");
        assert!(text.contains("--execute"), "{text}");
        assert!(text.contains("未提交"), "{text}");
        assert!(text.contains("确定性 stored zip"), "{text}");
    }

    #[test]
    fn submitted_report_text_mentions_platform_toast_only() {
        let (_temp, dir) = sample_skill_dir("demo-skill");
        let prepared = prepare(&base_options(&dir)).unwrap();
        let mut report = report_from(&prepared, "execute");
        report.submitted = true;
        report.outcome = Some("发布新版本成功".to_owned());
        let text = report_text(&report);
        assert!(text.contains("执行（--execute）"), "{text}");
        assert!(
            text.contains("已提交发布，平台提示「发布新版本成功」"),
            "{text}"
        );
        assert!(!text.contains("审核通过："));
    }

    #[test]
    fn helper_parsers_and_formatters() {
        assert_eq!(
            click_coords(r#"{"ok":true,"x":1.5,"y":2}"#),
            Some((1.5, 2.0))
        );
        assert_eq!(
            click_coords(r#"{"found":true,"x":3,"y":4}"#),
            Some((3.0, 4.0))
        );
        assert_eq!(click_coords(r#"{"ok":false,"x":1,"y":2}"#), None);
        assert_eq!(click_coords("not json"), None);

        assert_eq!(truncate_chars("你好世界", 2), "你好…");
        assert_eq!(truncate_chars("你好", 2), "你好");
        assert_eq!(collapse_ws("  a\n\tb  "), "a b");
        assert_eq!(
            details_preview("line1\n\nline2  line3"),
            "line1 / line2 / line3"
        );
        let long = "字".repeat(130);
        let preview = details_preview(&long);
        assert_eq!(preview.chars().count(), 121);
        assert!(preview.ends_with('…'));

        assert!(is_skill_md_entry("SKILL.md"));
        assert!(is_skill_md_entry("./SKILL.md"));
        assert!(is_skill_md_entry("pkg/SKILL.md"));
        assert!(!is_skill_md_entry("pkg/skill.md"));
        assert!(!is_skill_md_entry("pkg/SKILL.md.bak"));

        assert_eq!(source_stem(Path::new("/tmp/my-skill.zip")), "my-skill");
        assert_eq!(humanize_stem("my_cool-skill"), "my cool skill");
        assert!(is_zip_path(Path::new("a.ZIP")));
        assert!(!is_zip_path(Path::new("a.tar")));
    }

    #[test]
    fn fill_form_js_escapes_user_text_as_json_literals() {
        let form = SkillForm {
            name: "A \"quoted\" name".to_owned(),
            skill_id: "my-id".to_owned(),
            version: "1.0.0".to_owned(),
            intro: "line1\nline2".to_owned(),
            details: "</script> text".to_owned(),
            tags: Vec::new(),
        };
        let js = fill_form_js(&form).unwrap();
        assert!(js.contains(r#""A \"quoted\" name""#), "{js}");
        assert!(js.contains(r#""line1\nline2""#), "{js}");
        assert!(!js.contains("@NAME@"));
        assert!(!js.contains("@DETAILS@"));
    }

    #[test]
    fn login_redirect_detection_covers_the_real_401_bounce() {
        assert!(is_login_redirect(
            "https://creator.xiaohongshu.com/login?source=&redirectReason=401&lastUrl=%252Fnew%252Fskill-hub"
        ));
        assert!(is_login_redirect(
            "https://creator.xiaohongshu.com/LOGIN?x=1"
        ));
        assert!(!is_login_redirect(
            "https://creator.xiaohongshu.com/new/skill-hub"
        ));
        assert!(!is_login_redirect(
            "https://creator.xiaohongshu.com/new/home"
        ));
        assert!(!is_login_redirect("https://www.xiaohongshu.com/login"));
        assert!(!is_login_redirect("about:blank"));
        assert!(!is_login_redirect(""));
    }

    /// 2026-12-18 真机：右下角「智能客服上线啦」悬浮气泡会盖住「发布Skill」按钮中心，
    /// CDP 可信点击落到气泡上，按钮完全收不到 click。通用落点助手必须在目标矩形内
    /// 多点采样，用 elementFromPoint 确认命中控件自身或后代，并报告遮挡元素。
    #[test]
    fn free_point_helper_and_probes_reject_obstructed_clicks() {
        assert!(FREE_POINT_HELPER_JS.contains("document.elementFromPoint(x, y)"));
        assert!(FREE_POINT_HELPER_JS.contains("hit === el || el.contains(hit)"));
        assert!(FREE_POINT_HELPER_JS.contains("blocker: blocker || 'none'"));
        assert!(FREE_POINT_HELPER_JS.contains("window.__moonpubFreePoint"));
        for probe in [
            UPLOAD_BTN_JS,
            SELECT_ORIGINAL_JS,
            NEXT_BTN_STATE_JS,
            CHECK_PROTOCOL_JS,
            PUBLISH_BTN_JS,
        ] {
            assert!(probe.contains("__moonpubFreePoint"), "{probe}");
            assert!(probe.contains("blocker"), "{probe}");
        }
        let tag_probe = tag_probe_js("\"效率工具\"");
        assert!(tag_probe.contains("__moonpubFreePoint"));
        assert!(tag_probe.contains("blocker"));
        // 2026-12-18 真机：标签晚渲染时只报「找不到」看不到页面实际有什么，
        // 探针要把已渲染的标签列表带回诊断。
        assert!(tag_probe.contains("rendered:"), "{tag_probe}");
        let state = serde_json::json!({"blocker": "SPAN|chat-fab-tip|智能客服"});
        let message = blocked_message("发布Skill", &state);
        assert!(message.contains("遮挡"), "{message}");
        assert!(message.contains("chat-fab-tip"), "{message}");
        assert!(message.contains("关闭"), "{message}");
        let unknown = blocked_message("上传skill", &serde_json::json!({}));
        assert!(unknown.contains("未知元素"), "{unknown}");
    }

    /// 2026-12-18 真机：提交其实成功了，但旧 `wait_result` 30s 内没读到 toast，
    /// 超时错误里又只有一个「页面仍停在表单」，看不到当时 URL / toast / 页面片段。
    #[test]
    fn publish_state_classification_and_timeout_diagnostics_cover_all_branches() {
        let pending = serde_json::json!({
            "url": "https://creator.xiaohongshu.com/new/skill-hub",
            "toasts": [],
            "form": true,
            "busy": true,
            "body": "发布Skill",
            "tail": "发布Skill"
        });
        assert_eq!(classify_publish_state(&pending), PublishOutcome::Pending);
        let message = result_timeout_message(&pending, &[]);
        assert!(message.contains("发布按钮仍在加载"), "{message}");
        assert!(message.contains("/new/skill-hub"), "{message}");
        assert!(message.contains("toast：无"), "{message}");
        assert!(message.contains("页面片段：发布Skill"), "{message}");
        assert!(message.contains("不要直接重试"), "{message}");

        let failed = serde_json::json!({
            "toasts": ["发布 Skill 失败，请稍后重试"],
            "form": false
        });
        assert_eq!(
            classify_publish_state(&failed),
            PublishOutcome::Failed("平台返回发布失败提示：发布 Skill 失败，请稍后重试".to_owned())
        );
        assert!(
            !matches!(&classify_publish_state(&failed), PublishOutcome::Failed(message) if message.contains(".template")),
            "普通失败不该套上文件格式提示"
        );
        let failed_body = serde_json::json!({"toasts": [], "body": "发布 Skill 失败"});
        assert_eq!(
            classify_publish_state(&failed_body),
            PublishOutcome::Failed("平台返回发布失败提示：发布 Skill 失败".to_owned())
        );

        let version_toast = serde_json::json!({"toasts": ["发布新版本成功"], "form": false});
        assert_eq!(
            classify_publish_state(&version_toast),
            PublishOutcome::Succeeded("发布新版本成功".to_owned())
        );
        let first_toast = serde_json::json!({"toasts": ["发布成功"], "form": false});
        assert_eq!(
            classify_publish_state(&first_toast),
            PublishOutcome::Succeeded("发布成功".to_owned())
        );
        let body_success = serde_json::json!({"toasts": [], "body": "发布成功"});
        assert_eq!(
            classify_publish_state(&body_success),
            PublishOutcome::Succeeded("发布成功".to_owned())
        );

        let occupied =
            serde_json::json!({"toasts": ["Skill ID 已被占用"], "form": true, "busy": false});
        assert_eq!(
            classify_publish_state(&occupied),
            PublishOutcome::Failed("平台返回发布失败提示：Skill ID 已被占用".to_owned())
        );
        for dynamic in [
            "版本号已存在",
            "Skill 名称不能为空",
            "发布异常，请稍后重试",
            "上传内容不符合规范",
        ] {
            let state = serde_json::json!({"toasts": [dynamic], "form": true});
            assert_eq!(
                classify_publish_state(&state),
                PublishOutcome::Failed(format!("平台返回发布失败提示：{dynamic}")),
                "{dynamic}"
            );
        }
        // 2026-12-18 真机：zip 里带 `.template` 这类非常规扩展名，平台静默过滤后只吐
        // 一句「已过滤不支持的文件格式」。失败信息要把它翻成可动作的提示。
        let filtered = serde_json::json!({
            "toasts": ["已过滤不支持的文件格式"],
            "form": true,
            "busy": false
        });
        let PublishOutcome::Failed(filtered_message) = classify_publish_state(&filtered) else {
            panic!("file-format toast must classify as Failed");
        };
        assert!(
            filtered_message.contains("已过滤不支持的文件格式"),
            "{filtered_message}"
        );
        assert!(filtered_message.contains(".template"), "{filtered_message}");
        assert!(
            filtered_message.contains("改为常见扩展名后重试"),
            "{filtered_message}"
        );
        let neutral_toast =
            serde_json::json!({"toasts": ["正在提交，请稍候"], "form": true, "busy": true});
        assert_eq!(
            classify_publish_state(&neutral_toast),
            PublishOutcome::Pending
        );

        let closed = serde_json::json!({"toasts": [], "form": false, "busy": false});
        let closed_message = result_timeout_message(&closed, &[]);
        assert!(
            closed_message.contains("表单已关闭但没有读到成功提示"),
            "{closed_message}"
        );
        let seen = vec!["Skill ID 已被占用".to_owned()];
        let vanished = serde_json::json!({"toasts": [], "form": true, "busy": false});
        let vanished_message = result_timeout_message(&vanished, &seen);
        assert!(
            vanished_message.contains("toast：Skill ID 已被占用"),
            "{vanished_message}"
        );
        let same = serde_json::json!({"toasts": ["Skill ID 已被占用"], "form": true});
        let same_message = result_timeout_message(&same, &seen);
        assert_eq!(same_message.matches("Skill ID 已被占用").count(), 1);

        assert!(RESULT_STATE_JS.contains("tail: text.slice(-1200)"));
        assert!(RESULT_STATE_JS.contains("url: location.href"));
        assert!(RESULT_STATE_JS.contains("busy:"));
        assert!(RESULT_STATE_JS.contains(".d-toast"));
    }

    /// 2026-12-18 真机：页面按钮文案变成小写「上传skill」，大小写敏感匹配会让
    /// 点击一直等到 30s 超时。探针必须先把文案 toLowerCase 再匹配。
    #[test]
    fn upload_button_probe_matches_the_button_label_case_insensitively() {
        assert!(UPLOAD_BTN_JS.contains(".toLowerCase()"));
        assert!(UPLOAD_BTN_JS.contains("includes('上传skill')"));
        assert!(!UPLOAD_BTN_JS.contains("includes('上传Skill')"));
        assert!(UPLOAD_BTN_JS.contains("getClientRects().length > 0"));
    }
}
