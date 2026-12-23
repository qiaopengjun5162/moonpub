//! 未提交项分类与整合检查的纯库层：解析 `git status --porcelain=v1 -z`、
//! 把路径分门别类、给出 ignore 补全建议与提交拆分分组。
//!
//! 只读边界：本模块所有函数都不执行 `git add` / `git commit` / 写盘；
//! `ignore_suggestions` 只读取 `.gitignore` 判断某条规则是否已存在。
//! `--apply` 的写入逻辑由后续里程碑单独实现。
//!
//! 规则表采用「首个命中生效」的有序判定：先看是否已跟踪，再按备份、运行态、
//! `writing/articles/`、新源码/文档的次序归类，最后兜底 `Other/Review`。
//! 每个 `Item` 都带上命中的规则名，报告可解释、可复算。

use std::collections::BTreeMap;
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
}
