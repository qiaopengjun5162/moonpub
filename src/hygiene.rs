//! 未提交项分类与整合检查的纯库层：解析 `git status --porcelain=v1 -z`、
//! 把路径分门别类、给出 ignore 补全建议与提交拆分分组，并检查插件版本/署名、
//! 体检快照过期、重复 slug 与分支切换阻塞文件。
//!
//! 只读边界：除显式 `--apply` 的 `ignore_apply_plan` / `apply_ignore_plan`（只写仓库根
//! `.gitignore` 与 `writing/articles/.gitignore`）与显式 `--apply-snapshot` 的
//! `apply_snapshot_rebuild`（只重写 vault 的 `30-INDEX/文章管线体检.md`）外，本模块
//! 所有函数都不写盘、不执行 `git add` / `git commit` / `git switch`。
//!
//! 规则表采用「首个命中生效」的有序判定：先看是否已跟踪，再按备份、运行态、
//! `writing/articles/`、新源码/文档的次序归类，最后兜底 `Other/Review`。
//! 每个 `Item` 都带上命中的规则名，报告可解释、可复算。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

/// 报告 schema 常量。独立 bin 的本地输出，不注册进 `protocol/schema.rs`。
pub const SCHEMA: &str = "hygiene/v1";

/// 文章根目录下的 `.gitignore`（相对仓库根）。
const ARTICLES_IGNORE_FILE: &str = "writing/articles/.gitignore";
/// 仓库根 `.gitignore`。
const ROOT_IGNORE_FILE: &str = ".gitignore";
/// 文章源目录前缀。
const ARTICLES_PREFIX: &str = "writing/articles/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Source,
    Docs,
    Signature,
    ArticleSource,
    Artifact,
    Backup,
    Runtime,
    Other,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Source => "source",
            Category::Docs => "docs",
            Category::Signature => "signature",
            Category::ArticleSource => "article_source",
            Category::Artifact => "artifact",
            Category::Backup => "backup",
            Category::Runtime => "runtime",
            Category::Other => "other",
        }
    }
}

/// 报告 categories 字段的固定键集合（含 0 计数），让机器消费方拿到稳定形状。
pub const ALL_CATEGORIES: [Category; 8] = [
    Category::Source,
    Category::Docs,
    Category::Signature,
    Category::ArticleSource,
    Category::Artifact,
    Category::Backup,
    Category::Runtime,
    Category::Other,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Advice {
    Commit,
    Ignore,
    KeepTracked,
    Review,
}

impl Advice {
    pub fn as_str(self) -> &'static str {
        match self {
            Advice::Commit => "commit",
            Advice::Ignore => "ignore",
            Advice::KeepTracked => "keep_tracked",
            Advice::Review => "review",
        }
    }
}

/// 解析后的单条 `git status` 记录（重命名/复制取新路径）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawStatus {
    pub path: String,
    pub tracked: bool,
    pub xy: [u8; 2],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    /// 相对仓库根的路径。
    pub path: String,
    pub tracked: bool,
    pub category: Category,
    /// 命中的规则名，如 `writing/articles:md`。
    pub rule: &'static str,
    pub advice: Advice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitGroup {
    pub name: &'static str,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IgnoreSuggestion {
    /// `.gitignore` 或 `writing/articles/.gitignore`。
    pub file: &'static str,
    pub pattern: &'static str,
    pub already_present: bool,
    pub reason: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HygieneReport {
    pub schema: &'static str,
    pub repo_root: String,
    pub branch: String,
    pub head: String,
    pub modified: usize,
    pub untracked: usize,
    pub categories: BTreeMap<&'static str, usize>,
    pub items: Vec<Item>,
    pub commit_groups: Vec<CommitGroup>,
    pub ignore_suggestions: Vec<IgnoreSuggestion>,
    /// 仓库报告不扫描 vault；保持 0 让 schema 与后续检查结构一致。
    pub skipped_dataless: usize,
}

/// 解析 `git status --porcelain=v1 -z -uall` 的原始字节输出。
///
/// `-z` 下每条记录以 NUL 结尾；重命名/复制条目（`R`/`C`）的新路径在前，
/// 紧跟一个只含旧路径的 NUL 字段，必须跳过，否则旧路径会被误当成独立条目。
pub fn parse_status_porcelain_z(bytes: &[u8]) -> Vec<RawStatus> {
    let mut entries = Vec::new();
    let mut fields = bytes.split(|byte| *byte == 0);
    while let Some(field) = fields.next() {
        if field.len() < 4 || field[2] != b' ' {
            continue;
        }
        let xy = [field[0], field[1]];
        let path = String::from_utf8_lossy(&field[3..]).into_owned();
        if is_rename_or_copy(xy) {
            // 旧路径字段不带 XY 前缀，直接丢弃。
            let _ = fields.next();
        }
        entries.push(RawStatus {
            path,
            tracked: xy != *b"??",
            xy,
        });
    }
    entries
}

fn is_rename_or_copy(xy: [u8; 2]) -> bool {
    matches!(xy[0], b'R' | b'C') || matches!(xy[1], b'R' | b'C')
}

/// 只读调用 git 并返回原始 stdout（不裁剪，给 `-z` 分词用）。
fn git_output(repo: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|error| format!("无法执行 git {args:?}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {args:?} 失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

fn git_text(repo: &Path, args: &[&str]) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&git_output(repo, args)?)
        .trim()
        .to_owned())
}

/// 读取工作区状态、当前分支名与 HEAD 短哈希；全部只读。
pub fn status_entries(repo: &Path) -> Result<(Vec<RawStatus>, String, String), String> {
    let raw = git_output(repo, &["status", "--porcelain=v1", "-z", "-uall"])?;
    let entries = parse_status_porcelain_z(&raw);
    let branch = git_text(repo, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let head = git_text(repo, &["rev-parse", "--short", "HEAD"])?;
    Ok((entries, branch, head))
}

/// 判断单个路径的分类、命中规则与处置建议（有序规则表，首个命中生效）。
pub fn classify_path(path: &str, tracked: bool) -> (Category, &'static str, Advice) {
    if tracked {
        classify_tracked(path)
    } else {
        classify_untracked(path)
    }
}

fn classify_tracked(path: &str) -> (Category, &'static str, Advice) {
    if path.starts_with("src/") {
        return (Category::Source, "tracked:src", Advice::Commit);
    }
    if path.starts_with("tests/") {
        return (Category::Source, "tracked:tests", Advice::Commit);
    }
    if matches!(path, "clean.toml" | "Cargo.toml" | "Cargo.lock") {
        return (Category::Source, "tracked:build", Advice::Commit);
    }
    if path.starts_with("docs/") {
        return (Category::Docs, "tracked:docs", Advice::Commit);
    }
    if path == "PROGRESS.md" {
        return (Category::Docs, "tracked:progress", Advice::Commit);
    }
    if path.starts_with("README") {
        return (Category::Docs, "tracked:readme", Advice::Commit);
    }
    if path == ".gitignore" || path.ends_with("/.gitignore") {
        return (Category::Docs, "tracked:gitignore", Advice::Commit);
    }
    if path == "writing/STYLE.md" || (path.starts_with(ARTICLES_PREFIX) && path.ends_with(".md")) {
        return (Category::Signature, "writing:signature", Advice::Commit);
    }
    if path == ".moonpub/status.jsonl" {
        return (Category::Runtime, "runtime:status-log", Advice::KeepTracked);
    }
    (Category::Other, "fallback", Advice::Review)
}

fn classify_untracked(path: &str) -> (Category, &'static str, Advice) {
    if is_backup_name(path) {
        return (Category::Backup, "backup:pattern", Advice::Ignore);
    }
    if let Some(rule) = runtime_rule(path) {
        return (Category::Runtime, rule, Advice::Ignore);
    }
    if path == ".moonpub/status.jsonl" {
        return (
            Category::Runtime,
            "runtime:status-log-untracked",
            Advice::Ignore,
        );
    }
    if let Some(hit) = articles_rule(path) {
        return hit;
    }
    if path.starts_with("src/")
        || path.starts_with("tests/")
        || path.starts_with("scripts/")
        || matches!(path, "clean.toml" | "Cargo.toml" | "Cargo.lock")
    {
        return (Category::Source, "untracked:source", Advice::Commit);
    }
    if path.starts_with("docs/") || path == "PROGRESS.md" || path.starts_with("README") {
        return (Category::Docs, "untracked:docs", Advice::Commit);
    }
    (Category::Other, "fallback", Advice::Review)
}

fn is_backup_name(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.contains(".bak") || name.contains(".pre-")
}

fn runtime_rule(path: &str) -> Option<&'static str> {
    if path.ends_with(".miora") {
        return Some("runtime:miora");
    }
    if path.starts_with("tupian-preview-qrcode.") {
        return Some("runtime:tupian-qrcode");
    }
    if path == ".moonpub/publish-ledger.json"
        || path == ".moonpub/newspic-preview.json"
        || path == ".moonpub/newspic-published.json"
        || path.starts_with(".moonpub/wechat-image/")
    {
        return Some("runtime:moonpub");
    }
    if path.starts_with(".arts/") {
        return Some("runtime:arts");
    }
    if path.starts_with(".security/") {
        return Some("runtime:security");
    }
    None
}

fn articles_rule(path: &str) -> Option<(Category, &'static str, Advice)> {
    if !path.starts_with(ARTICLES_PREFIX) {
        return None;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    if name.ends_with(".md") {
        let generated = name.ends_with(".copy.md")
            || name.ends_with(".publish-copy.md")
            || name.ends_with(".card-plan.md");
        if generated {
            return Some((
                Category::Artifact,
                "writing/articles:generated-md",
                Advice::Ignore,
            ));
        }
        return Some((
            Category::ArticleSource,
            "writing/articles:md",
            Advice::Commit,
        ));
    }
    Some((
        Category::Artifact,
        "writing/articles:artifact",
        Advice::Ignore,
    ))
}

/// `writing/articles/.gitignore` 的补全建议表：(pattern, reason)。不含 `*.md`。
const ARTICLE_IGNORE_RULES: &[(&str, &str)] = &[
    ("*.png", "文章渲染与卡片图片，可重新生成"),
    ("*.jpg", "文章渲染与卡片图片，可重新生成"),
    ("*.jpeg", "文章渲染与卡片图片，可重新生成"),
    ("*.webp", "文章渲染与卡片图片，可重新生成"),
    ("*.gif", "文章渲染与卡片图片，可重新生成"),
    ("*.mp4", "成片与素材视频，可重新生成"),
    ("*.mov", "成片与素材视频，可重新生成"),
    ("*.wav", "配音/音频产物，可重新生成"),
    ("*.mp3", "配音/音频产物，可重新生成"),
    ("*.svg", "矢量图产物，可重新生成"),
    ("*.json", "渲染/发布元数据（draft/render/json），非文章源"),
    ("*.txt", "各平台标题/文案等发布产物"),
    ("*.css", "卡片样式产物"),
    ("*.bak*", "本地备份文件，不进版本库"),
    ("*.pre-*", "改动前快照，属于本地备份"),
    ("*.copy.md", "cards 生成的发布文案，非文章源"),
    (".cards*/", "卡片输出目录（含 .cards.bak-*），可重新生成"),
    ("*-pkg*/", "平台离线合规包目录，可重新生成"),
    ("*-pkg-v*/", "按版本留存的离线包目录，可重新生成"),
    ("xhs-pkg/", "小红书合规包目录，可重新生成"),
    ("wechat-cards/", "公众号卡片目录，可重新生成"),
    ("youtube-video/", "视频号/YouTube 视频目录，可重新生成"),
];

/// 根 `.gitignore` 的补全建议表：(pattern, reason)。**不**忽略 `.moonpub/status.jsonl`。
const ROOT_IGNORE_RULES: &[(&str, &str)] = &[
    ("*.miora", "本机编辑器会话文件，非项目配置"),
    (".arts/", "本机工具缓存目录"),
    (".security/scan-config.json", "本机扫描配置"),
    ("tupian-preview-qrcode.*", "本地贴图预览二维码临时产物"),
    (".moonpub/publish-ledger.json", "运行时发布台账"),
    (".moonpub/newspic-preview.json", "运行时段图文预览记录"),
    (".moonpub/newspic-published.json", "运行时段图文发布记录"),
    (".moonpub/wechat-image/", "运行时贴图图片缓存目录"),
];

/// 逐行判断某条 ignore 规则是否已存在于目标文件（含带前导 `/` 的锚定写法）。
fn pattern_present(content: &str, pattern: &str) -> bool {
    let bare = pattern.trim_end_matches('/');
    content.lines().any(|line| {
        let line = line.trim();
        let line = line.strip_prefix('/').unwrap_or(line);
        line == pattern || line.trim_end_matches('/') == bare
    })
}

fn read_ignore_file(repo: &Path, file: &str) -> String {
    std::fs::read(repo.join(file))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// 输出带理由的 ignore 规则补全建议；逐条检测目标 `.gitignore` 是否已有该规则。
pub fn ignore_suggestions(repo: &Path) -> Vec<IgnoreSuggestion> {
    let tables = [
        (ARTICLES_IGNORE_FILE, ARTICLE_IGNORE_RULES),
        (ROOT_IGNORE_FILE, ROOT_IGNORE_RULES),
    ];
    let mut suggestions = Vec::new();
    for (file, rules) in tables {
        let content = read_ignore_file(repo, file);
        for &(pattern, reason) in rules {
            suggestions.push(IgnoreSuggestion {
                file,
                pattern,
                already_present: pattern_present(&content, pattern),
                reason,
            });
        }
    }
    suggestions
}

/// `--apply` 写入的 marker 行；重复执行时在同一个块末尾继续追加。
pub const IGNORE_MARKER: &str = "# moonpub repo-hygiene ignore";

/// 某个 `.gitignore` 还缺哪些建议模式（只含目标文件与缺失模式）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IgnorePlan {
    pub file: &'static str,
    pub missing: Vec<&'static str>,
}

/// 某个 `.gitignore` 实际追加了哪些模式；`appended` 为空表示无需改动。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IgnoreApplyOutcome {
    pub file: &'static str,
    pub appended: Vec<&'static str>,
}

/// 从建议表按固定顺序归并出每个 `.gitignore` 的缺失模式（不读盘、不写盘）。
pub fn ignore_plan(suggestions: &[IgnoreSuggestion]) -> Vec<IgnorePlan> {
    [ARTICLES_IGNORE_FILE, ROOT_IGNORE_FILE]
        .into_iter()
        .map(|file| IgnorePlan {
            file,
            missing: suggestions
                .iter()
                .filter(|suggestion| suggestion.file == file && !suggestion.already_present)
                .map(|suggestion| suggestion.pattern)
                .collect(),
        })
        .collect()
}

/// 校验 `repo` 确实是 git 仓库根，并返回本次 `--apply` 将要追加的缺失模式（不写盘）。
pub fn ignore_apply_plan(repo: &Path) -> Result<Vec<IgnorePlan>, String> {
    let root = canonical_repo_root(repo)?;
    Ok(ignore_plan(&ignore_suggestions(&root)))
}

/// 幂等追加缺失的 ignore 规则到 `# moonpub repo-hygiene ignore` marker 块。
///
/// 只允许写仓库根下的 `.gitignore` 与 `writing/articles/.gitignore`；拒绝非仓库根、
/// 符号链接目标与越出仓库根的父目录；没有缺失模式时不写盘（字节不变）。
pub fn apply_ignore_plan(repo: &Path) -> Result<Vec<IgnoreApplyOutcome>, String> {
    let root = canonical_repo_root(repo)?;
    let plan = ignore_plan(&ignore_suggestions(&root));
    let mut outcomes = Vec::new();
    for entry in plan {
        if entry.missing.is_empty() {
            outcomes.push(IgnoreApplyOutcome {
                file: entry.file,
                appended: Vec::new(),
            });
            continue;
        }
        let target = safe_ignore_target(&root, entry.file)?;
        write_ignore_append(&target, entry.file, &entry.missing)?;
        outcomes.push(IgnoreApplyOutcome {
            file: entry.file,
            appended: entry.missing,
        });
    }
    Ok(outcomes)
}

fn canonical_repo_root(repo: &Path) -> Result<PathBuf, String> {
    let toplevel = git_text(repo, &["rev-parse", "--show-toplevel"])?;
    let toplevel = PathBuf::from(toplevel);
    let root = std::fs::canonicalize(&toplevel)
        .map_err(|error| format!("无法解析仓库根 {}: {error}", toplevel.display()))?;
    let given = std::fs::canonicalize(repo)
        .map_err(|error| format!("无法解析仓库路径 {}: {error}", repo.display()))?;
    if given != root {
        return Err(format!(
            "--apply 只接受 git 仓库根（{}），收到 {}",
            root.display(),
            given.display()
        ));
    }
    Ok(root)
}

fn safe_ignore_target(root: &Path, file: &str) -> Result<PathBuf, String> {
    if file != ROOT_IGNORE_FILE && file != ARTICLES_IGNORE_FILE {
        return Err(format!(
            "--apply 只允许写 {ROOT_IGNORE_FILE} 与 {ARTICLES_IGNORE_FILE}，收到 {file}"
        ));
    }
    let target = root.join(file);
    if let Ok(meta) = std::fs::symlink_metadata(&target)
        && meta.file_type().is_symlink()
    {
        return Err(format!("{file} 是符号链接，拒绝写入"));
    }
    let parent = target.parent().unwrap_or(root);
    let mut cursor = parent;
    loop {
        if cursor.exists() {
            let resolved = std::fs::canonicalize(cursor)
                .map_err(|error| format!("无法解析 {file} 的父目录：{error}"))?;
            if !resolved.starts_with(root) {
                return Err(format!("{file} 的父目录越出仓库根：{}", resolved.display()));
            }
            return Ok(target);
        }
        match cursor.parent() {
            Some(next) => cursor = next,
            None => return Err(format!("无法定位 {file} 的父目录")),
        }
    }
}

fn write_ignore_append(target: &Path, file: &str, missing: &[&str]) -> Result<(), String> {
    let existing = match std::fs::read(target) {
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|_| format!("{file} 不是合法 UTF-8，拒绝改写"))?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("读取 {file} 失败：{error}")),
    };
    let updated = append_missing_patterns(&existing, missing);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("创建目录 {} 失败：{error}", parent.display()))?;
    }
    std::fs::write(target, updated).map_err(|error| format!("写入 {file} 失败：{error}"))
}

/// 把缺失模式写进已有 marker 块末尾；没有 marker 则在文件末尾新建一个块。
/// 原有其它字节保持不变。
fn append_missing_patterns(content: &str, missing: &[&str]) -> String {
    if missing.is_empty() {
        return content.to_owned();
    }
    let marker_index = content
        .split('\n')
        .position(|line| line.trim() == IGNORE_MARKER);
    match marker_index {
        Some(index) => insert_into_marker_block(content, index, missing),
        None => append_marker_block(content, missing),
    }
}

fn insert_into_marker_block(content: &str, marker_index: usize, missing: &[&str]) -> String {
    let mut lines: Vec<String> = content.split('\n').map(str::to_owned).collect();
    if content.ends_with('\n') {
        lines.pop();
    }
    let mut insert_at = marker_index + 1;
    while insert_at < lines.len() && !lines[insert_at].trim().is_empty() {
        insert_at += 1;
    }
    for (offset, pattern) in missing.iter().enumerate() {
        lines.insert(insert_at + offset, (*pattern).to_owned());
    }
    let mut rebuilt = lines.join("\n");
    rebuilt.push('\n');
    rebuilt
}

fn append_marker_block(content: &str, missing: &[&str]) -> String {
    let mut output = String::from(content);
    if !output.is_empty() && !output.ends_with('\n') {
        output.push('\n');
    }
    if !output.is_empty() {
        output.push('\n');
    }
    output.push_str(IGNORE_MARKER);
    output.push('\n');
    for pattern in missing {
        output.push_str(pattern);
        output.push('\n');
    }
    output
}

fn is_feedback_path(path: &str) -> bool {
    path == "src/feedback.rs"
        || path.starts_with("src/feedback/")
        || matches!(
            path,
            "src/cli.rs"
                | "src/help.rs"
                | "src/lib.rs"
                | "tests/module_boundaries.rs"
                | "clean.toml"
                | "README.md"
                | "README_zh.md"
                | "docs/COMMANDS.md"
                | "docs/COMMANDS_ZH.md"
                | "PROGRESS.md"
        )
}

fn is_browser_headed_path(path: &str) -> bool {
    (path.starts_with("src/app") && path.ends_with(".rs"))
        || (path.starts_with("src/") && path.ends_with("_publish.rs"))
        || path.starts_with("src/youtube/")
        || matches!(
            path,
            "docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md" | "docs/PLATFORM_RULES_ZH.md"
        )
}

fn group_index(item: &Item) -> usize {
    let path = item.path.as_str();
    if is_feedback_path(path) {
        0
    } else if is_browser_headed_path(path) {
        1
    } else if item.category == Category::Signature {
        2
    } else if item.advice == Advice::Ignore || path.ends_with(".gitignore") {
        3
    } else {
        4
    }
}

/// 把未提交项拆成 4 个主题组 + `review`；每项只进一组，并集等于输入。
pub fn commit_groups(items: &[Item]) -> Vec<CommitGroup> {
    const NAMES: [&str; 5] = [
        "feedback",
        "browser-headed",
        "signature",
        "artifacts-ignore",
        "review",
    ];
    let mut groups: Vec<CommitGroup> = NAMES
        .into_iter()
        .map(|name| CommitGroup {
            name,
            paths: Vec::new(),
        })
        .collect();
    for item in items {
        groups[group_index(item)].paths.push(item.path.clone());
    }
    groups
}

fn item_from_status(raw: &RawStatus) -> Item {
    let (category, rule, advice) = classify_path(&raw.path, raw.tracked);
    Item {
        path: raw.path.clone(),
        tracked: raw.tracked,
        category,
        rule,
        advice,
    }
}

/// 组装完整的只读卫生报告（`hygiene/v1`）。不写盘、不执行 git 写操作。
pub fn build_report(repo: &Path) -> Result<HygieneReport, String> {
    let root = PathBuf::from(git_text(repo, &["rev-parse", "--show-toplevel"])?);
    let (entries, branch, head) = status_entries(&root)?;
    let items: Vec<Item> = entries.iter().map(item_from_status).collect();
    let modified = items.iter().filter(|item| item.tracked).count();
    let untracked = items.len() - modified;
    let mut categories: BTreeMap<&'static str, usize> = ALL_CATEGORIES
        .iter()
        .map(|category| (category.as_str(), 0))
        .collect();
    for item in &items {
        *categories.entry(item.category.as_str()).or_insert(0) += 1;
    }
    let commit_groups = commit_groups(&items);
    let ignore_suggestions = ignore_suggestions(&root);
    Ok(HygieneReport {
        schema: SCHEMA,
        repo_root: root.to_string_lossy().into_owned(),
        branch,
        head,
        modified,
        untracked,
        categories,
        items,
        commit_groups,
        ignore_suggestions,
        skipped_dataless: 0,
    })
}

/// `--strict` 的 hygiene 判定：存在需要人工判断（`Advice::Review`）的项即命中。
pub fn has_review_items(report: &HygieneReport) -> bool {
    report
        .items
        .iter()
        .any(|item| item.advice == Advice::Review)
}

// ---------------------------------------------------------------------------
// 整合检查（只读）：插件版本/署名、体检快照、重复 slug、分支收尾
// ---------------------------------------------------------------------------

/// 仓库里 Obsidian 插件 manifest 的相对路径。
const REPO_PLUGIN_MANIFEST: &str = "obsidian-plugin/manifest.json";
/// vault 里安装的插件 manifest 相对路径。
const VAULT_PLUGIN_MANIFEST: &str = ".obsidian/plugins/moonpub/manifest.json";
/// 署名规范：`writing/STYLE.md` 固定 `wechat_author: 寻月隐君`。
pub const AUTHOR_EXPECTED: &str = "寻月隐君";
/// vault 里体检快照的相对路径。
const SNAPSHOT_REL: &str = "30-INDEX/文章管线体检.md";
/// 体检快照过期阈值（天）：`age_days > 7` 才算过期。
pub const SNAPSHOT_STALE_DAYS: i64 = 7;

/// 插件版本 / 署名 / `node_modules` 的只读比对结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PluginCheck {
    pub repo_version: Option<String>,
    pub vault_version: Option<String>,
    pub vault_manifest_dataless: bool,
    pub in_sync: bool,
    pub author_repo: Option<String>,
    pub author_expected: &'static str,
    pub author_ok: bool,
    pub node_modules_present: bool,
    pub notes: Vec<String>,
}

/// 默认入口：vault 侧 manifest 先按 `system::is_dataless_placeholder` 判定，命中则不读。
pub fn plugin_check(repo: &Path, vault: &Path) -> PluginCheck {
    plugin_check_with(repo, vault, &crate::system::is_dataless_placeholder)
}

/// 可注入 dataless 判定的 `plugin_check`，便于单测证明「不读 dataless」。
pub fn plugin_check_with(
    repo: &Path,
    vault: &Path,
    is_dataless: &dyn Fn(&Path) -> bool,
) -> PluginCheck {
    let mut notes = Vec::new();
    let repo_manifest = read_manifest_value(
        &repo.join(REPO_PLUGIN_MANIFEST),
        "仓库插件 manifest",
        &mut notes,
    );
    let vault_path = vault.join(VAULT_PLUGIN_MANIFEST);
    let mut vault_manifest_dataless = false;
    let vault_manifest = if is_dataless(&vault_path) {
        vault_manifest_dataless = true;
        notes.push(format!(
            "vault 插件 manifest 是 iCloud dataless 占位符（{VAULT_PLUGIN_MANIFEST}），未读取内容；请先在 Finder 下载后再比对"
        ));
        None
    } else {
        read_manifest_value(&vault_path, "vault 插件 manifest", &mut notes)
    };
    let repo_version = manifest_string(repo_manifest.as_ref(), "version");
    let vault_version = manifest_string(vault_manifest.as_ref(), "version");
    let author_repo = manifest_string(repo_manifest.as_ref(), "author");
    let in_sync = repo_version.is_some() && repo_version == vault_version;
    if let (Some(repo_v), Some(vault_v)) = (&repo_version, &vault_version) {
        if repo_v != vault_v {
            notes.push(format!(
                "插件版本不一致：仓库 {repo_v} / vault {vault_v}；本工具只提示不写 vault，请手动同步 vault 插件"
            ));
        }
    } else if repo_version.is_some() && vault_version.is_none() && !vault_manifest_dataless {
        notes.push("无法确认 vault 插件版本：vault manifest 缺失或不可解析".to_owned());
    }
    let author_ok = author_repo.as_deref() == Some(AUTHOR_EXPECTED);
    if let Some(author) = &author_repo
        && !author_ok
    {
        notes.push(format!(
            "插件署名不一致：仓库 manifest author={author}，规范期望 {AUTHOR_EXPECTED}（见 writing/STYLE.md）"
        ));
    } else if author_repo.is_none() && repo_manifest.is_some() {
        notes.push(format!(
            "仓库插件 manifest 缺少 author 字段，规范期望 {AUTHOR_EXPECTED}"
        ));
    }
    let node_modules_present = repo.join("obsidian-plugin/node_modules").exists();
    if !node_modules_present {
        notes.push(
            "obsidian-plugin/node_modules 缺失：先运行 cd obsidian-plugin && npm ci".to_owned(),
        );
    }
    PluginCheck {
        repo_version,
        vault_version,
        vault_manifest_dataless,
        in_sync,
        author_repo,
        author_expected: AUTHOR_EXPECTED,
        author_ok,
        node_modules_present,
        notes,
    }
}

fn read_manifest_value(
    path: &Path,
    label: &str,
    notes: &mut Vec<String>,
) -> Option<serde_json::Value> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            notes.push(format!("{label} 不存在：{}", path.display()));
            return None;
        }
        Err(error) => {
            notes.push(format!("{label} 读取失败：{error}"));
            return None;
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Some(value),
        Err(error) => {
            notes.push(format!("{label} JSON 解析失败：{error}"));
            None
        }
    }
}

fn manifest_string(manifest: Option<&serde_json::Value>, key: &str) -> Option<String> {
    manifest?.get(key)?.as_str().map(str::to_owned)
}

/// 体检快照过期检查结果；`reason` 取 `fresh` / `stale` / `unparsable` / `missing` / `dataless` / `unreadable`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnapshotCheck {
    pub path: &'static str,
    pub date: Option<String>,
    pub age_days: Option<i64>,
    pub threshold_days: i64,
    pub stale: bool,
    pub reason: &'static str,
}

/// 默认入口：快照文件先按 dataless 判定，命中则不读内容。
pub fn snapshot_check(vault: &Path, today: &str) -> SnapshotCheck {
    snapshot_check_with(vault, today, &crate::system::is_dataless_placeholder)
}

/// 可注入 dataless 判定的 `snapshot_check`；`today` 为 `YYYY-MM-DD`，不取系统时钟。
pub fn snapshot_check_with(
    vault: &Path,
    today: &str,
    is_dataless: &dyn Fn(&Path) -> bool,
) -> SnapshotCheck {
    let path = vault.join(SNAPSHOT_REL);
    let mut check = SnapshotCheck {
        path: SNAPSHOT_REL,
        date: None,
        age_days: None,
        threshold_days: SNAPSHOT_STALE_DAYS,
        stale: true,
        reason: "missing",
    };
    if is_dataless(&path) {
        check.reason = "dataless";
        return check;
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return check,
        Err(_) => {
            check.reason = "unreadable";
            return check;
        }
    };
    let content = String::from_utf8_lossy(&bytes);
    let Some(date) = extract_snapshot_date(&content) else {
        check.reason = "unparsable";
        return check;
    };
    check.date = Some(date.clone());
    let (Some(snapshot_days), Some(today_days)) = (parse_ymd_exact(&date), parse_ymd_exact(today))
    else {
        check.reason = "unparsable";
        return check;
    };
    let age = today_days - snapshot_days;
    check.age_days = Some(age);
    check.stale = age > SNAPSHOT_STALE_DAYS;
    check.reason = if check.stale { "stale" } else { "fresh" };
    check
}

fn extract_snapshot_date(content: &str) -> Option<String> {
    for line in content.lines() {
        if line.contains("生成时间")
            && let Some(date) = find_date(line)
        {
            return Some(date);
        }
    }
    find_date(content)
}

fn find_date(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.len() < 10 {
        return None;
    }
    for start in 0..=bytes.len() - 10 {
        let slice = &bytes[start..start + 10];
        let shaped = slice[4] == b'-'
            && slice[7] == b'-'
            && slice[..4].iter().all(u8::is_ascii_digit)
            && slice[5..7].iter().all(u8::is_ascii_digit)
            && slice[8..].iter().all(u8::is_ascii_digit);
        if !shaped {
            continue;
        }
        let candidate = std::str::from_utf8(slice).ok()?;
        if parse_ymd_exact(candidate).is_some() {
            return Some(candidate.to_owned());
        }
    }
    None
}

fn parse_ymd_exact(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    // 先按字节确认形状，避免对含多字节字符的 10 字节串切片时落在字符边界外。
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: u32 = text[5..7].parse().ok()?;
    let day: u32 = text[8..10].parse().ok()?;
    days_from_civil(year, month, day)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day == 0 || day > max_day {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 {
        i64::from(month) - 3
    } else {
        i64::from(month) + 9
    };
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    (year, month as u32, day as u32)
}

/// 当前 UTC 日期（`YYYY-MM-DD`）；供 CLI 的快照过期检查使用，纯库测试注入 `today`。
pub fn today_ymd() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let (year, month, day) = civil_from_days(secs / 86_400);
    format!("{year:04}-{month:02}-{day:02}")
}

/// 跨阶段重名 slug 条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DuplicateSlug {
    pub slug: String,
    pub in_drafts: bool,
    pub in_ready: bool,
}

/// 列出 `Articles/drafts/*.md` 与 `Articles/ready/*.md` 的交集（只看目录项，不读内容），按 slug 排序。
pub fn duplicate_slugs(vault: &Path) -> Vec<DuplicateSlug> {
    let drafts = markdown_slugs(&vault.join("Articles/drafts"));
    let ready = markdown_slugs(&vault.join("Articles/ready"));
    drafts
        .intersection(&ready)
        .map(|slug| DuplicateSlug {
            slug: slug.clone(),
            in_drafts: true,
            in_ready: true,
        })
        .collect()
}

fn markdown_slugs(dir: &Path) -> BTreeSet<String> {
    let mut slugs = BTreeSet::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return slugs;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("md")
            && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        {
            slugs.insert(stem.to_owned());
        }
    }
    slugs
}

/// 体检快照重算时写进「数据来源」行的固定口径说明。
pub const SNAPSHOT_DATA_SOURCE: &str = "moonpub repo-hygiene 体检快照重算（只统计 Articles/{drafts,ready,published}/*.md 目录项，不读正文）";

/// 各阶段文章数（只统计目录项；`skipped_dataless` 为未下载到本机的占位符数）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StageCounts {
    pub drafts: usize,
    pub ready: usize,
    pub published: usize,
    pub skipped_dataless: usize,
}

impl StageCounts {
    pub fn total(&self) -> usize {
        self.drafts + self.ready + self.published
    }
}

/// 体检快照重算结果；默认只预演（`written=false`），显式写入开关才落盘。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SnapshotRebuild {
    pub path: &'static str,
    pub generated_at: String,
    pub data_source: &'static str,
    pub stages: StageCounts,
    pub duplicates: Vec<DuplicateSlug>,
    pub changed: bool,
    pub written: bool,
    pub content: String,
}

/// 当前 UTC 时间戳（`YYYY-MM-DD HH:MM UTC`）；纯库测试注入固定时间。
pub fn now_utc_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    format_utc_stamp(secs)
}

fn format_utc_stamp(secs: i64) -> String {
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let within_day = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        within_day / 3_600,
        (within_day % 3_600) / 60
    )
}

fn stage_counts(vault: &Path) -> StageCounts {
    let (drafts, skipped_drafts) = count_stage_markdown(&vault.join("Articles/drafts"));
    let (ready, skipped_ready) = count_stage_markdown(&vault.join("Articles/ready"));
    let (published, skipped_published) = count_stage_markdown(&vault.join("Articles/published"));
    StageCounts {
        drafts,
        ready,
        published,
        skipped_dataless: skipped_drafts + skipped_ready + skipped_published,
    }
}

fn count_stage_markdown(dir: &Path) -> (usize, usize) {
    if crate::system::is_dataless_placeholder(dir) {
        return (0, 1);
    }
    let (paths, skipped) = crate::system::read_dir_skipping(dir, |path| {
        crate::system::is_dataless_placeholder(path)
            && path.extension().and_then(|ext| ext.to_str()) == Some("md")
    });
    let count = paths
        .iter()
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("md"))
        .count();
    (count, skipped)
}

fn render_snapshot_markdown(
    generated_at: &str,
    stages: &StageCounts,
    duplicates: &[DuplicateSlug],
) -> String {
    let mut out = String::new();
    out.push_str("# MoonPub 文章管线体检\n\n");
    out.push_str(&format!(
        "> 生成时间：{generated_at} · 数据来源：{SNAPSHOT_DATA_SOURCE}。\n\n"
    ));
    out.push_str("## 结论\n\n");
    out.push_str(&format!("- 文章总数：{}\n", stages.total()));
    out.push_str(&format!(
        "- 体检结果：BLOCKER {} / WARN 0 / INFO 0\n\n",
        duplicates.len()
    ));
    out.push_str("## 阻塞项\n\n");
    if duplicates.is_empty() {
        out.push_str("- 无跨阶段重名 slug。\n\n");
    } else {
        for duplicate in duplicates {
            out.push_str(&format!(
                "- `{}` 同时存在于 草稿、待发布：先人工确认权威版本，再按审计报告的候选清单清理。\n",
                duplicate.slug
            ));
        }
        out.push('\n');
    }
    out.push_str("## 阶段摘要\n\n| 阶段 | 文章 |\n|---|---:|\n");
    out.push_str(&format!("| 草稿 | {} |\n", stages.drafts));
    out.push_str(&format!("| 待发布 | {} |\n", stages.ready));
    out.push_str(&format!("| 已发布 | {} |\n\n", stages.published));
    if stages.skipped_dataless > 0 {
        out.push_str(&format!(
            "> 有 {} 个 iCloud dataless 占位符未计入（不读取内容），请先在 Finder 下载后重算。\n\n",
            stages.skipped_dataless
        ));
    }
    out.push_str("## 说明\n\n");
    out.push_str("- 口径：统计 `Articles/drafts`、`Articles/ready`、`Articles/published` 下的 `*.md` 目录项，不读正文。\n");
    out.push_str("- 重名检查：`Articles/drafts` 与 `Articles/ready` 的 `.md` slug 交集。\n");
    out.push_str(
        "- 完整审计（bundle 完整性、孤儿文件、已推送状态）仍以 vault 的 `just doctor` 为准。\n",
    );
    out
}

/// 只读预演：计算体检快照的新内容与阶段计数，不写盘。
pub fn snapshot_rebuild_preview(
    vault: &Path,
    generated_at: &str,
) -> Result<SnapshotRebuild, String> {
    snapshot_rebuild_with(
        vault,
        generated_at,
        false,
        &crate::system::is_dataless_placeholder,
    )
}

/// 显式写入：重算并重写 `30-INDEX/文章管线体检.md`；内容未变时不写盘（字节不变）。
pub fn apply_snapshot_rebuild(vault: &Path, generated_at: &str) -> Result<SnapshotRebuild, String> {
    snapshot_rebuild_with(
        vault,
        generated_at,
        true,
        &crate::system::is_dataless_placeholder,
    )
}

fn snapshot_rebuild_with(
    vault: &Path,
    generated_at: &str,
    apply: bool,
    is_dataless: &dyn Fn(&Path) -> bool,
) -> Result<SnapshotRebuild, String> {
    let root = std::fs::canonicalize(vault)
        .map_err(|error| format!("无法解析 vault 目录 {}: {error}", vault.display()))?;
    if !root.is_dir() {
        return Err(format!("vault 不是目录：{}", root.display()));
    }
    let existing = read_snapshot_bytes(&root, is_dataless)?;
    let stages = stage_counts(&root);
    let duplicates = duplicate_slugs(&root);
    let content = render_snapshot_markdown(generated_at, &stages, &duplicates);
    let changed = existing.as_deref() != Some(content.as_bytes());
    let mut written = false;
    if apply && changed {
        let target = safe_snapshot_target(&root)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("创建目录 {} 失败：{error}", parent.display()))?;
        }
        std::fs::write(&target, content.as_bytes())
            .map_err(|error| format!("写入 {SNAPSHOT_REL} 失败：{error}"))?;
        written = true;
    }
    Ok(SnapshotRebuild {
        path: SNAPSHOT_REL,
        generated_at: generated_at.to_owned(),
        data_source: SNAPSHOT_DATA_SOURCE,
        stages,
        duplicates,
        changed,
        written,
        content,
    })
}

fn read_snapshot_bytes(
    root: &Path,
    is_dataless: &dyn Fn(&Path) -> bool,
) -> Result<Option<Vec<u8>>, String> {
    let path = root.join(SNAPSHOT_REL);
    if is_dataless(&path) {
        return Err(format!(
            "{SNAPSHOT_REL} 是 iCloud dataless 占位符，未读取也未写入；请先在 Finder 下载后再重算"
        ));
    }
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("读取 {SNAPSHOT_REL} 失败：{error}")),
    }
}

fn safe_snapshot_target(root: &Path) -> Result<PathBuf, String> {
    let index_dir = root.join("30-INDEX");
    let target = index_dir.join("文章管线体检.md");
    if let Ok(meta) = std::fs::symlink_metadata(&index_dir)
        && meta.file_type().is_symlink()
    {
        return Err("30-INDEX 是符号链接，拒绝写入".to_owned());
    }
    if let Ok(meta) = std::fs::symlink_metadata(&target)
        && meta.file_type().is_symlink()
    {
        return Err(format!("{SNAPSHOT_REL} 是符号链接，拒绝写入"));
    }
    if index_dir.exists() {
        let resolved = std::fs::canonicalize(&index_dir)
            .map_err(|error| format!("无法解析 30-INDEX 目录：{error}"))?;
        if !resolved.starts_with(root) {
            return Err(format!(
                "30-INDEX 目录越出 vault 根：{}",
                resolved.display()
            ));
        }
    }
    Ok(target)
}

/// 分支切换阻塞检查结果；只给检测与选项，不执行 switch/stash。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BranchCheck {
    pub target: String,
    pub blockers: Vec<String>,
    pub can_switch: bool,
    pub options: Vec<String>,
    pub merged_branches: Vec<String>,
    pub notes: Vec<String>,
}

/// 只读检测切到 `target` 会冲突的脏文件：
/// 已跟踪改动 ∩ `git diff HEAD <target>`，以及未跟踪路径 ∩ `git ls-tree <target>`。
pub fn branch_switch_blockers(repo: &Path, target: &str) -> Result<BranchCheck, String> {
    let root = PathBuf::from(git_text(repo, &["rev-parse", "--show-toplevel"])?);
    verify_branch_exists(&root, target)?;
    let raw = git_output(&root, &["status", "--porcelain=v1", "-z", "-uall"])?;
    let entries = parse_status_porcelain_z(&raw);
    let tracked: BTreeSet<String> = entries
        .iter()
        .filter(|entry| entry.tracked)
        .map(|entry| entry.path.clone())
        .collect();
    let untracked: BTreeSet<String> = entries
        .iter()
        .filter(|entry| !entry.tracked)
        .map(|entry| entry.path.clone())
        .collect();
    let diff_names = split_nul(&git_output(
        &root,
        &["diff", "--name-only", "-z", "HEAD", target],
    )?);
    let tree_names = split_nul(&git_output(
        &root,
        &["ls-tree", "-r", "--name-only", "-z", target],
    )?);
    let mut blockers: BTreeSet<String> = BTreeSet::new();
    for path in tracked.intersection(&diff_names) {
        blockers.insert(path.clone());
    }
    for path in untracked.intersection(&tree_names) {
        blockers.insert(path.clone());
    }
    let blockers: Vec<String> = blockers.into_iter().collect();
    let merged_branches = merged_local_branches(&root, target)?;
    let can_switch = blockers.is_empty();
    let mut notes = Vec::new();
    if can_switch {
        notes.push(format!("无阻塞，可直接切换到 {target}"));
    }
    if !merged_branches.is_empty() {
        notes.push(format!(
            "已合并进 {target} 的本地分支（可删除）：{}",
            merged_branches.join(", ")
        ));
    }
    Ok(BranchCheck {
        target: target.to_owned(),
        blockers,
        can_switch,
        options: branch_options(can_switch),
        merged_branches,
        notes,
    })
}

fn verify_branch_exists(root: &Path, target: &str) -> Result<(), String> {
    let spec = format!("{target}^{{commit}}");
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--verify", "--quiet", &spec])
        .output()
        .map_err(|error| format!("无法执行 git：{error}"))?;
    if !output.status.success() {
        return Err(format!("目标分支不存在或不可解析：{target}"));
    }
    Ok(())
}

fn split_nul(bytes: &[u8]) -> BTreeSet<String> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
        .map(|field| String::from_utf8_lossy(field).into_owned())
        .collect()
}

fn merged_local_branches(root: &Path, target: &str) -> Result<Vec<String>, String> {
    let current = git_text(root, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    let text = git_text(
        root,
        &["branch", "--merged", target, "--format=%(refname:short)"],
    )?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != target && *name != current)
        .map(str::to_owned)
        .collect())
}

fn branch_options(can_switch: bool) -> Vec<String> {
    if can_switch {
        return vec!["无阻塞，可直接切换到目标分支".to_owned()];
    }
    vec![
        "保留改动切换：先提交阻塞文件（或在目标分支保留同等改动），再 git switch <target>"
            .to_owned(),
        "暂存后切换：git stash push --include-untracked -- <blockers>，切换完成后再 git stash pop"
            .to_owned(),
        "等待并发会话：若阻塞文件正由其它会话修改，等其结束后再切换".to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use super::*;

    fn git(root: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .expect("git should run");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn write_file(root: &Path, rel: &str, content: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn sample_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["-c", "init.defaultBranch=main", "init", "-q"]);
        git(root, &["config", "user.email", "hygiene@example.invalid"]);
        git(root, &["config", "user.name", "hygiene"]);
        git(root, &["config", "commit.gpgsign", "false"]);
        git(root, &["config", "core.hooksPath", "no-hooks-please"]);
        write_file(root, "src/a.rs", "fn a() {}\n");
        write_file(root, "docs/guide.md", "# guide\n");
        write_file(root, "writing/STYLE.md", "style\n");
        write_file(root, "writing/articles/intro/moonpub-intro.md", "# intro\n");
        write_file(root, ".moonpub/status.jsonl", "{}\n");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "init"]);
        dir
    }

    fn make_item(path: &str, tracked: bool) -> Item {
        let (category, rule, advice) = classify_path(path, tracked);
        Item {
            path: path.to_owned(),
            tracked,
            category,
            rule,
            advice,
        }
    }

    #[test]
    fn parse_status_porcelain_z_handles_empty_and_trailing_nul() {
        assert!(parse_status_porcelain_z(b"").is_empty());
        let parsed = parse_status_porcelain_z(b"?? a.md\0");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].path, "a.md");
        assert!(!parsed[0].tracked);
        let without_trailing = parse_status_porcelain_z(b"?? a.md");
        assert_eq!(without_trailing, parsed);
        // 少一个字节的残片不是合法条目，不产出半截记录
        assert!(parse_status_porcelain_z(b"??\0").is_empty());
    }

    #[test]
    fn parse_status_porcelain_z_handles_chinese_spaces_renames_and_tracked() {
        let raw = concat!(
            "?? writing/articles/21-物联网/21-物联网.md\0",
            " M src/a b.rs\0",
            "R  中文 目录/新 名.md\0中文 目录/旧 名.md\0",
            "A  src/new.rs\0",
        );
        let parsed = parse_status_porcelain_z(raw.as_bytes());
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].path, "writing/articles/21-物联网/21-物联网.md");
        assert!(!parsed[0].tracked);
        assert_eq!(parsed[0].xy, [b'?', b'?']);
        assert_eq!(parsed[1].path, "src/a b.rs");
        assert!(parsed[1].tracked);
        assert_eq!(parsed[1].xy, [b' ', b'M']);
        // 重命名条目取新路径，旧路径字段被跳过而不是成为独立条目
        assert_eq!(parsed[2].path, "中文 目录/新 名.md");
        assert!(parsed[2].tracked);
        assert_eq!(parsed[2].xy, [b'R', b' ']);
        assert_eq!(parsed[3].path, "src/new.rs");
        assert!(parsed[3].tracked);
        assert!(
            parsed
                .iter()
                .all(|entry| entry.path != "中文 目录/旧 名.md")
        );
    }

    #[test]
    fn classify_path_positive_source_docs_signature_and_runtime() {
        let cases: &[(&str, bool, Category, &str, Advice)] = &[
            (
                "src/cli.rs",
                true,
                Category::Source,
                "tracked:src",
                Advice::Commit,
            ),
            (
                "tests/module_boundaries.rs",
                true,
                Category::Source,
                "tracked:tests",
                Advice::Commit,
            ),
            (
                "clean.toml",
                true,
                Category::Source,
                "tracked:build",
                Advice::Commit,
            ),
            (
                "docs/COMMANDS.md",
                true,
                Category::Docs,
                "tracked:docs",
                Advice::Commit,
            ),
            (
                "README_zh.md",
                true,
                Category::Docs,
                "tracked:readme",
                Advice::Commit,
            ),
            (
                "PROGRESS.md",
                true,
                Category::Docs,
                "tracked:progress",
                Advice::Commit,
            ),
            (
                "writing/STYLE.md",
                true,
                Category::Signature,
                "writing:signature",
                Advice::Commit,
            ),
            (
                "writing/articles/intro/moonpub-intro.md",
                true,
                Category::Signature,
                "writing:signature",
                Advice::Commit,
            ),
            (
                ".moonpub/status.jsonl",
                true,
                Category::Runtime,
                "runtime:status-log",
                Advice::KeepTracked,
            ),
            (
                "writing/articles/21-物联网/21-物联网.md",
                false,
                Category::ArticleSource,
                "writing/articles:md",
                Advice::Commit,
            ),
            (
                "writing/articles/21-物联网/发布物料包.md",
                false,
                Category::ArticleSource,
                "writing/articles:md",
                Advice::Commit,
            ),
            (
                "writing/articles/21-物联网/热门对标笔记.md",
                false,
                Category::ArticleSource,
                "writing/articles:md",
                Advice::Commit,
            ),
        ];
        for &(path, tracked, category, rule, advice) in cases {
            assert_eq!(
                classify_path(path, tracked),
                (category, rule, advice),
                "path={path} tracked={tracked}"
            );
        }
    }

    #[test]
    fn classify_path_negative_artifacts_backups_and_fallback() {
        let cases: &[(&str, bool, Category, &str, Advice)] = &[
            (
                "writing/articles/20-AI编程认知重启/foo.png",
                false,
                Category::Artifact,
                "writing/articles:artifact",
                Advice::Ignore,
            ),
            (
                "writing/articles/20-AI编程认知重启/foo.html",
                false,
                Category::Artifact,
                "writing/articles:artifact",
                Advice::Ignore,
            ),
            (
                "writing/articles/09-读不下去的书就别读了-pkg/foo.json",
                false,
                Category::Artifact,
                "writing/articles:artifact",
                Advice::Ignore,
            ),
            (
                "writing/articles/21-物联网/foo.publish-copy.md",
                false,
                Category::Artifact,
                "writing/articles:generated-md",
                Advice::Ignore,
            ),
            (
                "writing/articles/21-物联网/foo.card-plan.md",
                false,
                Category::Artifact,
                "writing/articles:generated-md",
                Advice::Ignore,
            ),
            (
                "writing/articles/21-物联网/foo.copy.md",
                false,
                Category::Artifact,
                "writing/articles:generated-md",
                Advice::Ignore,
            ),
            (
                "writing/articles/09-读不下去的书就别读了-pkg/x.md.bak-020955",
                false,
                Category::Backup,
                "backup:pattern",
                Advice::Ignore,
            ),
            (
                "writing/articles/doc.pre-rewrite.md",
                false,
                Category::Backup,
                "backup:pattern",
                Advice::Ignore,
            ),
            (
                ".moonpub/publish-ledger.json",
                false,
                Category::Runtime,
                "runtime:moonpub",
                Advice::Ignore,
            ),
            (
                ".moonpub/newspic-preview.json",
                false,
                Category::Runtime,
                "runtime:moonpub",
                Advice::Ignore,
            ),
            (
                ".moonpub/wechat-image/a.png",
                false,
                Category::Runtime,
                "runtime:moonpub",
                Advice::Ignore,
            ),
            (
                ".arts/settings.json",
                false,
                Category::Runtime,
                "runtime:arts",
                Advice::Ignore,
            ),
            (
                ".security/scan-config.json",
                false,
                Category::Runtime,
                "runtime:security",
                Advice::Ignore,
            ),
            (
                "参考公众号生成引流文章.miora",
                false,
                Category::Runtime,
                "runtime:miora",
                Advice::Ignore,
            ),
            (
                "tupian-preview-qrcode.png",
                false,
                Category::Runtime,
                "runtime:tupian-qrcode",
                Advice::Ignore,
            ),
            (
                "scratch.txt",
                false,
                Category::Other,
                "fallback",
                Advice::Review,
            ),
            (
                "src/feedback.rs",
                false,
                Category::Source,
                "untracked:source",
                Advice::Commit,
            ),
            (
                "docs/new-guide.md",
                false,
                Category::Docs,
                "untracked:docs",
                Advice::Commit,
            ),
        ];
        for &(path, tracked, category, rule, advice) in cases {
            assert_eq!(
                classify_path(path, tracked),
                (category, rule, advice),
                "path={path} tracked={tracked}"
            );
        }
    }

    #[test]
    fn ignore_suggestions_flags_existing_patterns_and_never_markdown() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("writing/articles")).unwrap();
        fs::write(root.join("writing/articles/.gitignore"), "*.png\n*.html\n").unwrap();
        fs::write(
            root.join(".gitignore"),
            "/.arts/\n/.moonpub/publish-ledger.json\n",
        )
        .unwrap();
        let suggestions = ignore_suggestions(root);
        let find = |file: &str, pattern: &str| {
            suggestions
                .iter()
                .find(|suggestion| suggestion.file == file && suggestion.pattern == pattern)
                .unwrap_or_else(|| panic!("missing suggestion {file} {pattern}"))
        };
        assert!(find("writing/articles/.gitignore", "*.png").already_present);
        assert!(!find("writing/articles/.gitignore", "*.jpg").already_present);
        assert!(find(".gitignore", ".arts/").already_present);
        assert!(find(".gitignore", ".moonpub/publish-ledger.json").already_present);
        assert!(!find(".gitignore", "*.miora").already_present);
        assert!(
            suggestions
                .iter()
                .all(|suggestion| suggestion.pattern != "*.md")
        );
        assert!(
            suggestions
                .iter()
                .all(|suggestion| suggestion.pattern != ".moonpub/status.jsonl")
        );
        assert!(
            suggestions
                .iter()
                .any(|suggestion| suggestion.pattern == "xhs-pkg/")
        );
        assert!(
            suggestions
                .iter()
                .all(|suggestion| !suggestion.reason.trim().is_empty())
        );
    }

    #[test]
    fn ignore_suggestions_on_temp_repo_without_gitignore_reports_all_missing() {
        let dir = tempfile::tempdir().unwrap();
        let suggestions = ignore_suggestions(dir.path());
        assert!(!suggestions.is_empty());
        assert!(
            suggestions
                .iter()
                .all(|suggestion| !suggestion.already_present)
        );
    }

    #[test]
    fn commit_groups_partition_items_without_overlap_or_loss() {
        let paths = [
            ("src/feedback.rs", false),
            ("src/feedback/brief.rs", false),
            ("src/cli.rs", true),
            ("src/app.rs", true),
            ("src/douyin_publish.rs", true),
            ("src/youtube/browser.rs", true),
            ("writing/STYLE.md", true),
            ("writing/articles/intro/moonpub-intro.md", true),
            ("writing/articles/21-物联网/21-物联网.md", false),
            ("writing/articles/21-物联网/cover.png", false),
            (".moonpub/status.jsonl", true),
            ("unknown.xyz", false),
        ];
        let items: Vec<Item> = paths
            .iter()
            .map(|(path, tracked)| make_item(path, *tracked))
            .collect();
        let groups = commit_groups(&items);
        let names: Vec<&str> = groups.iter().map(|group| group.name).collect();
        assert_eq!(
            names,
            [
                "feedback",
                "browser-headed",
                "signature",
                "artifacts-ignore",
                "review"
            ]
        );
        let mut seen = BTreeSet::new();
        let mut total = 0;
        for group in &groups {
            for path in &group.paths {
                assert!(seen.insert(path.clone()), "路径出现在多个分组：{path}");
                total += 1;
            }
        }
        assert_eq!(total, items.len());
        assert_eq!(seen.len(), items.len());
        let group_of = |name: &str| {
            groups
                .iter()
                .find(|group| group.name == name)
                .unwrap_or_else(|| panic!("missing group {name}"))
        };
        assert!(
            group_of("feedback")
                .paths
                .contains(&"src/feedback.rs".to_owned())
        );
        assert!(
            group_of("feedback")
                .paths
                .contains(&"src/cli.rs".to_owned())
        );
        assert!(
            group_of("browser-headed")
                .paths
                .contains(&"src/app.rs".to_owned())
        );
        assert!(
            group_of("browser-headed")
                .paths
                .contains(&"src/douyin_publish.rs".to_owned())
        );
        assert!(
            group_of("browser-headed")
                .paths
                .contains(&"src/youtube/browser.rs".to_owned())
        );
        assert!(
            group_of("signature")
                .paths
                .contains(&"writing/STYLE.md".to_owned())
        );
        assert!(
            group_of("artifacts-ignore")
                .paths
                .contains(&"writing/articles/21-物联网/cover.png".to_owned())
        );
        assert!(
            group_of("review")
                .paths
                .contains(&".moonpub/status.jsonl".to_owned())
        );
        assert!(group_of("review").paths.contains(&"unknown.xyz".to_owned()));
    }

    #[test]
    fn build_report_counts_match_git_status_and_stay_read_only() {
        let dir = sample_repo();
        let root = dir.path();
        write_file(root, "src/a.rs", "fn a() { /* changed */ }\n");
        write_file(root, "docs/guide.md", "# guide\nchanged\n");
        write_file(
            root,
            "writing/articles/intro/moonpub-intro.md",
            "# intro\n署名\n",
        );
        write_file(
            root,
            "writing/articles/21-物联网/21-物联网.md",
            "# 物联网\n",
        );
        write_file(root, "writing/articles/21-物联网/cover.png", "png");
        write_file(root, "writing/articles/21-物联网/old.md.bak-020955", "bak");
        write_file(root, ".moonpub/publish-ledger.json", "{}\n");
        write_file(root, ".arts/settings.json", "{}\n");
        write_file(root, "scratch.txt", "x");
        let before = git(root, &["status", "--porcelain=v1", "-uall"]);
        let report = build_report(root).expect("report should build");
        let after = git(root, &["status", "--porcelain=v1", "-uall"]);
        assert_eq!(before, after, "build_report 不得改动工作区");
        assert_eq!(report.schema, "hygiene/v1");
        assert_eq!(report.branch, "main");
        assert!(!report.head.is_empty());
        assert_eq!(report.skipped_dataless, 0);
        assert_eq!(report.modified, 3);
        assert_eq!(report.untracked, 6);
        assert_eq!(report.modified + report.untracked, before.lines().count());
        let count = |name: &str| *report.categories.get(name).unwrap_or(&0);
        assert_eq!(count("source"), 1);
        assert_eq!(count("docs"), 1);
        assert_eq!(count("signature"), 1);
        assert_eq!(count("article_source"), 1);
        assert_eq!(count("artifact"), 1);
        assert_eq!(count("backup"), 1);
        assert_eq!(count("runtime"), 2);
        assert_eq!(count("other"), 1);
        let grouped: usize = report
            .commit_groups
            .iter()
            .map(|group| group.paths.len())
            .sum();
        assert_eq!(grouped, report.items.len());
        assert!(
            report
                .items
                .iter()
                .any(|item| item.path == "writing/articles/21-物联网/21-物联网.md")
        );
        // 修改已跟踪的运行态文件：明确建议保持跟踪，而不是用 ignore 遮盖
        write_file(root, ".moonpub/status.jsonl", "{\"x\":1}\n");
        let report2 = build_report(root).expect("report2 should build");
        let status_item = report2
            .items
            .iter()
            .find(|item| item.path == ".moonpub/status.jsonl")
            .expect("status.jsonl should be reported");
        assert_eq!(status_item.category, Category::Runtime);
        assert_eq!(status_item.advice, Advice::KeepTracked);
        assert_eq!(status_item.rule, "runtime:status-log");
    }

    #[test]
    fn build_report_on_non_git_directory_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(build_report(dir.path()).is_err());
    }

    #[test]
    fn has_review_items_only_fires_on_review_advice() {
        let dir = sample_repo();
        let clean = build_report(dir.path()).expect("clean report");
        assert!(!has_review_items(&clean));
        write_file(dir.path(), "scratch.txt", "x");
        let with_review = build_report(dir.path()).expect("report with fallback");
        assert!(has_review_items(&with_review));
    }

    #[test]
    fn apply_ignore_plan_is_idempotent_and_preserves_existing_bytes() {
        let dir = sample_repo();
        let root = dir.path();
        write_file(root, ".gitignore", "# local rules\n*.log\n");
        write_file(root, "writing/articles/.gitignore", "*.png\n*.html\n");
        let root_before = fs::read(root.join(".gitignore")).unwrap();
        let articles_before = fs::read(root.join("writing/articles/.gitignore")).unwrap();
        let plan = ignore_apply_plan(root).expect("plan should build");
        // 预演不写盘
        assert_eq!(fs::read(root.join(".gitignore")).unwrap(), root_before);
        assert_eq!(
            fs::read(root.join("writing/articles/.gitignore")).unwrap(),
            articles_before
        );
        let plan_of = |file: &str| {
            plan.iter()
                .find(|entry| entry.file == file)
                .unwrap_or_else(|| panic!("missing plan {file}"))
                .missing
                .clone()
        };
        assert_eq!(plan_of("writing/articles/.gitignore").len(), 21);
        assert!(!plan_of("writing/articles/.gitignore").contains(&"*.png"));
        assert_eq!(plan_of(".gitignore").len(), ROOT_IGNORE_RULES.len());

        let outcomes = apply_ignore_plan(root).expect("apply should succeed");
        assert_eq!(outcomes[0].file, "writing/articles/.gitignore");
        assert_eq!(outcomes[0].appended, plan_of("writing/articles/.gitignore"));
        assert_eq!(outcomes[1].file, ".gitignore");
        assert_eq!(outcomes[1].appended, plan_of(".gitignore"));
        let root_after = fs::read_to_string(root.join(".gitignore")).unwrap();
        let articles_after = fs::read_to_string(root.join("writing/articles/.gitignore")).unwrap();
        // 原有字节作为前缀保留，新规则追加在 marker 块里
        assert!(root_after.starts_with("# local rules\n*.log\n"));
        assert!(root_after.contains(&format!("{IGNORE_MARKER}\n")));
        assert!(root_after.contains("*.miora\n"));
        assert!(!root_after.contains(".moonpub/status.jsonl"));
        assert!(articles_after.starts_with("*.png\n*.html\n"));
        assert!(articles_after.contains(&format!("{IGNORE_MARKER}\n")));
        assert!(articles_after.contains("xhs-pkg/\n"));
        assert!(!articles_after.lines().any(|line| line.trim() == "*.md"));

        // 第二次运行：不追加任何行，文件字节不变
        let again = apply_ignore_plan(root).expect("second apply should succeed");
        assert!(again.iter().all(|outcome| outcome.appended.is_empty()));
        assert_eq!(
            fs::read(root.join(".gitignore")).unwrap(),
            root_after.as_bytes()
        );
        assert_eq!(
            fs::read(root.join("writing/articles/.gitignore")).unwrap(),
            articles_after.as_bytes()
        );
    }

    #[test]
    fn apply_ignore_plan_inserts_missing_into_existing_marker_block() {
        let dir = sample_repo();
        let root = dir.path();
        let existing = format!("# custom\n*.log\n\n{IGNORE_MARKER}\n.arts/\n\n# tail\nfoo\n");
        write_file(root, ".gitignore", &existing);
        let outcomes = apply_ignore_plan(root).expect("apply should succeed");
        let root_outcome = outcomes
            .iter()
            .find(|outcome| outcome.file == ".gitignore")
            .expect("root outcome");
        assert!(!root_outcome.appended.contains(&".arts/"));
        assert!(root_outcome.appended.contains(&"*.miora"));
        let updated = fs::read_to_string(root.join(".gitignore")).unwrap();
        assert!(updated.starts_with("# custom\n*.log\n\n"));
        assert!(updated.ends_with("\n\n# tail\nfoo\n"));
        let marker_block = updated
            .split("\n\n")
            .find(|block| block.starts_with(IGNORE_MARKER))
            .expect("marker block");
        assert!(marker_block.starts_with(IGNORE_MARKER));
        assert!(marker_block.contains("\n.arts/\n"));
        assert!(marker_block.contains("\n*.miora\n"));
        assert!(
            !marker_block.contains("# tail"),
            "marker 块只到首个空行为止：{marker_block}"
        );
        let again = apply_ignore_plan(root).expect("second apply should succeed");
        assert!(again.iter().all(|outcome| outcome.appended.is_empty()));
    }

    #[test]
    fn apply_ignore_plan_rejects_nested_path_and_non_git_dir() {
        let dir = sample_repo();
        let root = dir.path();
        let nested = root.join("src");
        let err = ignore_apply_plan(&nested).unwrap_err();
        assert!(err.contains("仓库根"), "unexpected error: {err}");
        let err = apply_ignore_plan(&nested).unwrap_err();
        assert!(err.contains("仓库根"), "unexpected error: {err}");
        assert!(!root.join(".gitignore").exists());
        let outside = tempfile::tempdir().unwrap();
        let err = apply_ignore_plan(outside.path()).unwrap_err();
        assert!(!err.is_empty());
        assert!(!outside.path().join(".gitignore").exists());
    }

    #[cfg(unix)]
    #[test]
    fn apply_ignore_plan_rejects_symlink_target() {
        use std::os::unix::fs::symlink;

        let dir = sample_repo();
        let root = dir.path();
        let outside = tempfile::tempdir().unwrap();
        let outside_file = outside.path().join("gitignore");
        fs::write(&outside_file, "outside\n").unwrap();
        fs::create_dir_all(root.join("writing/articles")).unwrap();
        symlink(&outside_file, root.join("writing/articles/.gitignore")).unwrap();
        let err = apply_ignore_plan(root).unwrap_err();
        assert!(err.contains("符号链接"), "unexpected error: {err}");
        assert_eq!(fs::read_to_string(&outside_file).unwrap(), "outside\n");
        assert!(!root.join(".gitignore").exists());
    }

    #[test]
    fn plugin_check_reports_sync_author_node_modules_and_dataless() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let vault = dir.path().join("vault");
        write_file(
            &repo,
            "obsidian-plugin/manifest.json",
            r#"{"version":"0.4.2","author":"寻月隐君"}"#,
        );
        write_file(
            &vault,
            ".obsidian/plugins/moonpub/manifest.json",
            r#"{"version":"0.4.2","author":"寻月隐君"}"#,
        );
        fs::create_dir_all(repo.join("obsidian-plugin/node_modules")).unwrap();
        let synced = plugin_check(&repo, &vault);
        assert!(synced.in_sync);
        assert!(synced.author_ok);
        assert!(synced.node_modules_present);
        assert!(!synced.vault_manifest_dataless);
        assert_eq!(synced.repo_version.as_deref(), Some("0.4.2"));
        assert_eq!(synced.vault_version.as_deref(), Some("0.4.2"));
        assert!(synced.notes.is_empty(), "notes: {:?}", synced.notes);

        // 反向：vault 旧版本 + 仓库署名不符 + 缺 node_modules
        fs::remove_dir_all(repo.join("obsidian-plugin/node_modules")).unwrap();
        write_file(
            &repo,
            "obsidian-plugin/manifest.json",
            r#"{"version":"0.4.2","author":"Paxon Qiao"}"#,
        );
        write_file(
            &vault,
            ".obsidian/plugins/moonpub/manifest.json",
            r#"{"version":"0.4.1","author":"寻月隐君"}"#,
        );
        let drifted = plugin_check(&repo, &vault);
        assert!(!drifted.in_sync);
        assert!(!drifted.author_ok);
        assert!(!drifted.node_modules_present);
        assert_eq!(drifted.author_repo.as_deref(), Some("Paxon Qiao"));
        assert!(drifted.notes.iter().any(|note| note.contains("版本不一致")));
        assert!(drifted.notes.iter().any(|note| note.contains("署名不一致")));
        assert!(
            drifted
                .notes
                .iter()
                .any(|note| note.contains("node_modules"))
        );

        // dataless：注入判定，命中后不读 vault manifest 内容
        write_file(
            &repo,
            "obsidian-plugin/manifest.json",
            r#"{"version":"0.4.2","author":"寻月隐君"}"#,
        );
        let dataless = plugin_check_with(&repo, &vault, &|path: &Path| {
            path.to_string_lossy().contains(".obsidian")
        });
        assert!(dataless.vault_manifest_dataless);
        assert_eq!(dataless.vault_version, None);
        assert!(!dataless.in_sync);
        assert_eq!(dataless.repo_version.as_deref(), Some("0.4.2"));
        assert!(dataless.notes.iter().any(|note| note.contains("dataless")));

        // 不可解析的 manifest 给 notes 而不是 panic
        write_file(
            &vault,
            ".obsidian/plugins/moonpub/manifest.json",
            "{not json",
        );
        let broken = plugin_check(&repo, &vault);
        assert_eq!(broken.vault_version, None);
        assert!(!broken.in_sync);
        assert!(
            broken
                .notes
                .iter()
                .any(|note| note.contains("JSON 解析失败"))
        );
    }

    #[test]
    fn snapshot_check_flags_stale_fresh_unparsable_and_dataless() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path();
        let snapshot = vault.join("30-INDEX/文章管线体检.md");
        fs::create_dir_all(snapshot.parent().unwrap()).unwrap();
        fs::write(
            &snapshot,
            "# 体检\n> 生成时间：2026-09-06 15:50 · 其它日期 2026-01-01\n",
        )
        .unwrap();
        let stale = snapshot_check(vault, "2026-12-20");
        assert!(stale.stale);
        assert_eq!(stale.reason, "stale");
        assert_eq!(stale.date.as_deref(), Some("2026-09-06"));
        assert_eq!(stale.age_days, Some(105));
        assert_eq!(stale.threshold_days, SNAPSHOT_STALE_DAYS);

        let fresh = snapshot_check(vault, "2026-09-10");
        assert!(!fresh.stale);
        assert_eq!(fresh.reason, "fresh");
        assert_eq!(fresh.age_days, Some(4));

        // 7 天阈值边界：7 天不过期，8 天才过期
        assert_eq!(snapshot_check(vault, "2026-09-13").reason, "fresh");
        assert_eq!(snapshot_check(vault, "2026-09-14").reason, "stale");

        let dataless = snapshot_check_with(vault, "2026-09-10", &|path: &Path| path == snapshot);
        assert!(dataless.stale);
        assert_eq!(dataless.reason, "dataless");
        assert_eq!(dataless.date, None);

        fs::write(&snapshot, "# 体检\n没有日期\n").unwrap();
        let unparsable = snapshot_check(vault, "2026-12-20");
        assert!(unparsable.stale);
        assert_eq!(unparsable.reason, "unparsable");
        assert_eq!(unparsable.date, None);

        fs::remove_file(&snapshot).unwrap();
        let missing = snapshot_check(vault, "2026-12-20");
        assert!(missing.stale);
        assert_eq!(missing.reason, "missing");

        // 生成时间行没有日期时退回全文首个日期
        fs::write(&snapshot, "生成时间：待补\n其它 2026-12-01\n").unwrap();
        let fallback = snapshot_check(vault, "2026-12-03");
        assert_eq!(fallback.date.as_deref(), Some("2026-12-01"));
        assert_eq!(fallback.reason, "fresh");
    }

    #[test]
    fn today_ymd_is_a_parseable_calendar_date() {
        let today = today_ymd();
        assert_eq!(today.len(), 10);
        assert!(parse_ymd_exact(&today).is_some(), "today={today}");
        // 已知锚点：1970-01-01 为第 0 天；civil_from_days 与 days_from_civil 互逆
        assert_eq!(days_from_civil(1970, 1, 1), Some(0));
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(parse_ymd_exact("2026-09-06"), days_from_civil(2026, 9, 6));
        assert!(parse_ymd_exact("2026-02-29").is_none());
        assert!(parse_ymd_exact("2024-02-29").is_some());
        // 10 字节但含多字节字符：不得 panic
        assert!(parse_ymd_exact("一二三a").is_none());
        assert!(parse_ymd_exact("2026-12-2").is_none());
    }

    #[test]
    fn duplicate_slugs_lists_all_intersections_sorted() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path();
        for slug in ["os-a", "os-b", "os-c", "os-d", "os-e"] {
            write_file(vault, &format!("Articles/drafts/{slug}.md"), "draft\n");
            write_file(vault, &format!("Articles/ready/{slug}.md"), "ready\n");
        }
        write_file(vault, "Articles/drafts/only-draft.md", "x\n");
        write_file(vault, "Articles/ready/only-ready.md", "x\n");
        write_file(vault, "Articles/drafts/os-a.txt", "x\n");
        let duplicates = duplicate_slugs(vault);
        let slugs: Vec<&str> = duplicates.iter().map(|dup| dup.slug.as_str()).collect();
        assert_eq!(slugs, ["os-a", "os-b", "os-c", "os-d", "os-e"]);
        assert!(duplicates.iter().all(|dup| dup.in_drafts && dup.in_ready));

        let empty = tempfile::tempdir().unwrap();
        write_file(empty.path(), "Articles/drafts/a.md", "x\n");
        write_file(empty.path(), "Articles/ready/b.md", "x\n");
        assert!(duplicate_slugs(empty.path()).is_empty());
        assert!(duplicate_slugs(&empty.path().join("missing-vault")).is_empty());
    }

    #[test]
    fn branch_switch_blockers_lists_conflicts_and_stays_read_only() {
        let dir = sample_repo();
        let root = dir.path();
        write_file(root, "docs/main-only.md", "# main\n");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "add main-only"]);
        git(root, &["switch", "-c", "feat"]);
        git(root, &["rm", "-q", "docs/main-only.md"]);
        write_file(root, "src/a.rs", "fn a() { /* feat commit */ }\n");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "feat changes"]);
        // 工作区：改已跟踪 src/a.rs（HEAD..main 有差异）、改 docs/guide.md（main 与 HEAD 一致，不是阻塞），
        // 再把 main 树里有的 docs/main-only.md 以未跟踪形式放回工作区
        write_file(root, "src/a.rs", "fn a() { /* working */ }\n");
        write_file(root, "docs/guide.md", "# guide\nworking\n");
        write_file(root, "docs/main-only.md", "# recreated untracked\n");
        let before = git(root, &["status", "--porcelain=v1", "-uall"]);
        let check = branch_switch_blockers(root, "main").expect("branch check");
        let after = git(root, &["status", "--porcelain=v1", "-uall"]);
        assert_eq!(before, after, "branch_switch_blockers 不得改动工作区");
        assert!(git(root, &["rev-parse", "--abbrev-ref", "HEAD"]).trim() == "feat");
        assert_eq!(check.target, "main");
        assert!(!check.can_switch);
        assert_eq!(check.blockers, ["docs/main-only.md", "src/a.rs"]);
        assert_eq!(check.options.len(), 3);
        assert!(
            check
                .options
                .iter()
                .any(|option| option.contains("保留改动"))
        );
        assert!(
            check
                .options
                .iter()
                .any(|option| option.contains("暂存后切换"))
        );
        assert!(
            check
                .options
                .iter()
                .any(|option| option.contains("等待并发会话"))
        );

        // 提交工作区改动后无阻塞；可提示已合并进 main 的本地分支
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "commit working"]);
        git(root, &["branch", "merged-branch", "main"]);
        let clean = branch_switch_blockers(root, "main").expect("clean check");
        assert!(clean.can_switch);
        assert!(clean.blockers.is_empty());
        assert_eq!(clean.options.len(), 1);
        assert_eq!(clean.merged_branches, ["merged-branch"]);
        assert!(clean.notes.iter().any(|note| note.contains("无阻塞")));
        assert!(
            clean
                .notes
                .iter()
                .any(|note| note.contains("merged-branch"))
        );

        let err = branch_switch_blockers(root, "no-such-branch").unwrap_err();
        assert!(err.contains("目标分支不存在"), "unexpected: {err}");
    }

    fn snapshot_vault() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path();
        write_file(vault, "Articles/drafts/a.md", "# draft a\n");
        write_file(vault, "Articles/drafts/b.md", "# draft b\n");
        write_file(vault, "Articles/drafts/shared.md", "# draft shared\n");
        write_file(vault, "Articles/ready/shared.md", "# ready shared\n");
        write_file(vault, "Articles/ready/only-ready.md", "# ready\n");
        write_file(vault, "Articles/published/old.md", "# published\n");
        write_file(vault, "Articles/drafts/notes.txt", "ignored\n");
        write_file(
            vault,
            SNAPSHOT_REL,
            "# 旧快照\n> 生成时间：2020-01-01 00:00\n",
        );
        dir
    }

    #[test]
    fn snapshot_preview_renders_timestamp_source_and_stage_counts_without_writing() {
        let dir = snapshot_vault();
        let vault = dir.path();
        let before = fs::read(vault.join(SNAPSHOT_REL)).unwrap();
        let preview = snapshot_rebuild_preview(vault, "2026-12-23 14:05 UTC").unwrap();
        assert_eq!(preview.path, SNAPSHOT_REL);
        assert_eq!(preview.generated_at, "2026-12-23 14:05 UTC");
        assert_eq!(preview.data_source, SNAPSHOT_DATA_SOURCE);
        assert_eq!(
            preview.stages,
            StageCounts {
                drafts: 3,
                ready: 2,
                published: 1,
                skipped_dataless: 0,
            }
        );
        assert_eq!(preview.stages.total(), 6);
        assert_eq!(preview.duplicates.len(), 1);
        assert_eq!(preview.duplicates[0].slug, "shared");
        assert!(preview.changed);
        assert!(!preview.written);
        assert!(preview.content.contains("生成时间：2026-12-23 14:05 UTC"));
        assert!(preview.content.contains("数据来源："));
        assert!(preview.content.contains("- 文章总数：6"));
        assert!(preview.content.contains("| 草稿 | 3 |"));
        assert!(preview.content.contains("| 待发布 | 2 |"));
        assert!(preview.content.contains("| 已发布 | 1 |"));
        assert!(
            preview
                .content
                .contains("- `shared` 同时存在于 草稿、待发布")
        );
        // 只读预演：预演不写盘，旧快照字节不变
        assert_eq!(fs::read(vault.join(SNAPSHOT_REL)).unwrap(), before);
    }

    #[test]
    fn snapshot_apply_writes_timestamped_stages_and_is_idempotent() {
        let dir = snapshot_vault();
        let vault = dir.path();
        let applied = apply_snapshot_rebuild(vault, "2026-12-23 14:05 UTC").unwrap();
        assert!(applied.changed);
        assert!(applied.written);
        let written = fs::read(vault.join(SNAPSHOT_REL)).unwrap();
        assert_eq!(written, applied.content.as_bytes());
        let check = snapshot_check(vault, "2026-12-23");
        assert!(!check.stale);
        assert_eq!(check.reason, "fresh");
        assert_eq!(check.date.as_deref(), Some("2026-12-23"));

        // 同一时间戳再写：内容一致，不重复写盘
        let again = apply_snapshot_rebuild(vault, "2026-12-23 14:05 UTC").unwrap();
        assert!(!again.changed);
        assert!(!again.written);
        assert_eq!(fs::read(vault.join(SNAPSHOT_REL)).unwrap(), written);

        // 换时间戳：内容变化并写盘
        let later = apply_snapshot_rebuild(vault, "2026-12-23 14:06 UTC").unwrap();
        assert!(later.changed);
        assert!(later.written);
        let after = String::from_utf8(fs::read(vault.join(SNAPSHOT_REL)).unwrap()).unwrap();
        assert!(after.contains("生成时间：2026-12-23 14:06 UTC"));
    }

    #[test]
    fn snapshot_apply_refuses_dataless_and_symlink_targets() {
        let dir = snapshot_vault();
        let vault = dir.path();
        let target = fs::canonicalize(vault).unwrap().join(SNAPSHOT_REL);
        let before = fs::read(&target).unwrap();
        let dataless = |path: &Path| path == target;
        let error =
            snapshot_rebuild_with(vault, "2026-12-23 14:05 UTC", true, &dataless).unwrap_err();
        assert!(error.contains("dataless"), "error: {error}");
        assert_eq!(fs::read(&target).unwrap(), before);

        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            let outside_file = outside.path().join("snapshot.md");
            fs::write(&outside_file, "outside").unwrap();
            fs::remove_file(&target).unwrap();
            std::os::unix::fs::symlink(&outside_file, &target).unwrap();
            let error = apply_snapshot_rebuild(vault, "2026-12-23 14:05 UTC").unwrap_err();
            assert!(error.contains("符号链接"), "error: {error}");
            assert_eq!(fs::read(&outside_file).unwrap(), b"outside");
        }
    }

    #[test]
    fn format_utc_stamp_formats_epoch_and_minutes() {
        assert_eq!(format_utc_stamp(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_utc_stamp(3_600 + 43 * 60), "1970-01-01 01:43 UTC");
        assert!(now_utc_stamp().ends_with(" UTC"));
    }
}
