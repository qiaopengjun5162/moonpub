//! `repo-hygiene`：把 git 工作区未提交项分类成可复核的报告（默认只读）。
//!
//! 默认不写任何文件；只有显式 `--apply` 才把缺失的 ignore 规则幂等追加到
//! 仓库根 `.gitignore` 与 `writing/articles/.gitignore` 的 marker 块；只有显式
//! `--apply-snapshot` 才重写 vault 的 `30-INDEX/文章管线体检.md`（`--rebuild-snapshot`
//! 只预演）。`--vault` 提供 vault 后可按 `--check` 追加插件版本/署名、体检快照、重复 slug 与
//! 分支收尾检查（全部只读，不读 dataless 内容、不写 vault；快照重算需显式开关）。
//! 不执行 `git add` / `git commit` / `git push` / `git switch`；不新增 `moonpub`
//! 子命令，因此不动 `src/cli.rs` / `src/help.rs::COMMANDS` / MCP 契约。
//! 退出码：0 = 报告已输出/变更已完成；1 = `--strict` 命中需人工确认项；2 = 输入/环境/写入错误。

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use moonpub::hygiene::{
    self, BranchCheck, CommitGroup, DuplicateSlug, HygieneReport, IgnoreApplyOutcome, IgnorePlan,
    IgnoreSuggestion, Item, PluginCheck, SnapshotCheck, SnapshotRebuild,
};

const HELP: &str = "\
repo-hygiene —— 只读分类 git 工作区未提交项

  --repo <dir>          要检查的 git 仓库（默认当前目录所在仓库根）
  --vault <dir>         Obsidian vault 根目录（提供后才做插件/体检/重复 slug 检查）
  --check <kind>        all|hygiene|plugin|health|branch（默认 all）
  --target <branch>     分支收尾检查的目标分支（默认 main）
  --json                输出 hygiene/v1 JSON（带 plugin/snapshot/duplicates/branch_switch 子对象）
  --strict              存在 review 项、快照过期、插件不一致或分支阻塞时退出 1
  --apply               把缺失的 ignore 规则幂等追加到 .gitignore / writing/articles/.gitignore
  --rebuild-snapshot    只读预演：计算 vault 的 30-INDEX/文章管线体检.md 新内容（带时间戳/数据来源/阶段计数），需 --vault
  --apply-snapshot      显式写入：重算并重写 vault 的 30-INDEX/文章管线体检.md，需 --vault
  --help, -h            显示本帮助

不带 --apply / --apply-snapshot 时不写任何文件；--apply 只接受 git 仓库根，且只写上述两个 .gitignore；
--apply-snapshot 只写 vault 的 30-INDEX/文章管线体检.md，拒符号链接与 dataless 占位符，内容未变不写盘。
省略 --vault 时跳过 plugin/health/duplicate 检查；分支收尾检查只给检测与选项，不执行 switch/stash。
退出码：0 = 报告已输出/变更已完成；1 = --strict 命中需人工确认项；2 = 输入/环境/写入错误。";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckKind {
    All,
    Hygiene,
    Plugin,
    Health,
    Branch,
}

impl CheckKind {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "all" => Ok(Self::All),
            "hygiene" => Ok(Self::Hygiene),
            "plugin" => Ok(Self::Plugin),
            "health" => Ok(Self::Health),
            "branch" => Ok(Self::Branch),
            other => Err(format!(
                "--check 只接受 all|hygiene|plugin|health|branch，收到 {other}"
            )),
        }
    }
}

struct Args {
    repo: Option<PathBuf>,
    vault: Option<PathBuf>,
    check: CheckKind,
    target: Option<String>,
    json: bool,
    strict: bool,
    apply: bool,
    rebuild_snapshot: bool,
    apply_snapshot: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        repo: None,
        vault: None,
        check: CheckKind::All,
        target: None,
        json: false,
        strict: false,
        apply: false,
        rebuild_snapshot: false,
        apply_snapshot: false,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--repo" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--repo 后面需要跟目录".to_owned())?;
                parsed.repo = Some(PathBuf::from(value));
            }
            "--vault" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--vault 后面需要跟目录".to_owned())?;
                parsed.vault = Some(PathBuf::from(value));
            }
            "--check" => {
                let value = iter.next().ok_or_else(|| {
                    "--check 后面需要跟 all|hygiene|plugin|health|branch".to_owned()
                })?;
                parsed.check = CheckKind::parse(value)?;
            }
            "--target" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--target 后面需要跟分支名".to_owned())?;
                parsed.target = Some(value.clone());
            }
            "--json" => parsed.json = true,
            "--strict" => parsed.strict = true,
            "--apply" => parsed.apply = true,
            "--rebuild-snapshot" => parsed.rebuild_snapshot = true,
            "--apply-snapshot" => parsed.apply_snapshot = true,
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok(parsed)
}

fn resolve_repo(arg: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = arg {
        return Ok(path.to_path_buf());
    }
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|error| format!("无法执行 git：{error}"))?;
    if !output.status.success() {
        return Err("当前目录不在 git 仓库内，且未传 --repo".to_owned());
    }
    let root = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if root.is_empty() {
        return Err("git rev-parse --show-toplevel 输出为空".to_owned());
    }
    Ok(PathBuf::from(root))
}

fn print_group(group: &CommitGroup) {
    println!("  {} ({}):", group.name, group.paths.len());
    const PREVIEW: usize = 10;
    for path in group.paths.iter().take(PREVIEW) {
        println!("    {path}");
    }
    if group.paths.len() > PREVIEW {
        println!("    ... 另有 {} 项", group.paths.len() - PREVIEW);
    }
}

fn print_suggestion(suggestion: &IgnoreSuggestion) {
    let state = if suggestion.already_present {
        "present"
    } else {
        "missing"
    };
    println!(
        "  {}  {}  [{}]  {}",
        suggestion.file, suggestion.pattern, state, suggestion.reason
    );
}

fn print_item(item: &Item) {
    let marker = if item.tracked { "tracked" } else { "untracked" };
    println!(
        "  {:<14} {:<12} {:<9} {}  (rule={})",
        item.category.as_str(),
        item.advice.as_str(),
        marker,
        item.path,
        item.rule
    );
}

fn print_text(report: &HygieneReport) {
    println!("repo: {}", report.repo_root);
    println!("branch: {} @ {}", report.branch, report.head);
    println!(
        "modified: {}, untracked: {}, total: {}",
        report.modified,
        report.untracked,
        report.items.len()
    );
    println!("categories:");
    for (name, count) in &report.categories {
        println!("  {name}: {count}");
    }
    println!("commit groups:");
    for group in &report.commit_groups {
        print_group(group);
    }
    println!("ignore suggestions:");
    for suggestion in &report.ignore_suggestions {
        print_suggestion(suggestion);
    }
    println!("items ({}):", report.items.len());
    for item in &report.items {
        print_item(item);
    }
}

/// `--vault` / `--check` 追加的只读检查结果；`None` 表示本次没做该检查。
#[derive(Default)]
struct Checks {
    plugin: Option<PluginCheck>,
    snapshot: Option<SnapshotCheck>,
    duplicates: Option<Vec<DuplicateSlug>>,
    branch: Option<BranchCheck>,
}

impl Checks {
    fn has_findings(&self) -> bool {
        if let Some(plugin) = &self.plugin
            && (!plugin.in_sync || !plugin.author_ok)
        {
            return true;
        }
        if let Some(snapshot) = &self.snapshot
            && snapshot.stale
        {
            return true;
        }
        if let Some(branch) = &self.branch
            && !branch.can_switch
        {
            return true;
        }
        false
    }
}

fn run_checks(
    repo: &Path,
    vault: Option<&Path>,
    kind: CheckKind,
    target: &str,
) -> Result<Checks, String> {
    let mut checks = Checks::default();
    if let Some(vault) = vault {
        if matches!(kind, CheckKind::All | CheckKind::Plugin) {
            checks.plugin = Some(hygiene::plugin_check(repo, vault));
        }
        if matches!(kind, CheckKind::All | CheckKind::Health) {
            checks.snapshot = Some(hygiene::snapshot_check(vault, &hygiene::today_ymd()));
            checks.duplicates = Some(hygiene::duplicate_slugs(vault));
        }
    }
    if matches!(kind, CheckKind::All | CheckKind::Branch) {
        checks.branch = Some(hygiene::branch_switch_blockers(repo, target)?);
    }
    Ok(checks)
}

fn print_plugin(plugin: &PluginCheck) {
    println!("plugin:");
    println!(
        "  repo_version: {}",
        plugin.repo_version.as_deref().unwrap_or("-")
    );
    if plugin.vault_manifest_dataless {
        println!("  vault_version: (dataless，未读取)");
    } else {
        println!(
            "  vault_version: {}",
            plugin.vault_version.as_deref().unwrap_or("-")
        );
    }
    println!("  in_sync: {}", plugin.in_sync);
    println!(
        "  author: {} (expected: {}, ok: {})",
        plugin.author_repo.as_deref().unwrap_or("-"),
        plugin.author_expected,
        plugin.author_ok
    );
    println!("  node_modules_present: {}", plugin.node_modules_present);
    for note in &plugin.notes {
        println!("  note: {note}");
    }
}

fn print_snapshot(snapshot: &SnapshotCheck) {
    println!(
        "snapshot: {} (stale: {}, reason: {})",
        snapshot.path, snapshot.stale, snapshot.reason
    );
    println!(
        "  date: {}, age_days: {}, threshold_days: {}",
        snapshot.date.as_deref().unwrap_or("-"),
        snapshot
            .age_days
            .map(|days| days.to_string())
            .unwrap_or_else(|| "-".to_owned()),
        snapshot.threshold_days
    );
}

fn print_duplicates(duplicates: &[DuplicateSlug]) {
    println!("duplicates: {}", duplicates.len());
    for duplicate in duplicates {
        println!(
            "  {} (drafts: {}, ready: {})",
            duplicate.slug, duplicate.in_drafts, duplicate.in_ready
        );
    }
}

fn print_branch(branch: &BranchCheck) {
    println!(
        "branch (target={}): {} blocker(s), can_switch: {}",
        branch.target,
        branch.blockers.len(),
        branch.can_switch
    );
    for path in &branch.blockers {
        println!("  blocker: {path}");
    }
    for option in &branch.options {
        println!("  option: {option}");
    }
    if !branch.merged_branches.is_empty() {
        println!(
            "  merged branches (可删除): {}",
            branch.merged_branches.join(", ")
        );
    }
    for note in &branch.notes {
        println!("  note: {note}");
    }
}

fn print_checks(checks: &Checks) {
    if let Some(plugin) = &checks.plugin {
        print_plugin(plugin);
    }
    if let Some(snapshot) = &checks.snapshot {
        print_snapshot(snapshot);
    }
    if let Some(duplicates) = &checks.duplicates {
        print_duplicates(duplicates);
    }
    if let Some(branch) = &checks.branch {
        print_branch(branch);
    }
}

fn insert_json(
    object: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: &impl serde::Serialize,
) -> Result<(), String> {
    // 报告顶层已有字段（如 branch 当前分支名）不得被检查子对象覆盖，撞名应报错。
    if object.contains_key(key) {
        return Err(format!("JSON 字段 {key} 与报告字段重名，拒绝覆盖"));
    }
    let encoded =
        serde_json::to_value(value).map_err(|error| format!("序列化 {key} 失败：{error}"))?;
    object.insert(key.to_owned(), encoded);
    Ok(())
}

fn report_json(report: &HygieneReport, checks: &Checks) -> Result<String, String> {
    let mut value =
        serde_json::to_value(report).map_err(|error| format!("序列化报告失败：{error}"))?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| "报告不是 JSON 对象".to_owned())?;
    if let Some(plugin) = &checks.plugin {
        insert_json(object, "plugin", plugin)?;
    }
    if let Some(snapshot) = &checks.snapshot {
        insert_json(object, "snapshot", snapshot)?;
    }
    if let Some(duplicates) = &checks.duplicates {
        insert_json(object, "duplicates", duplicates)?;
    }
    if let Some(branch) = &checks.branch {
        insert_json(object, "branch_switch", branch)?;
    }
    serde_json::to_string_pretty(&value).map_err(|error| format!("序列化报告失败：{error}"))
}

fn print_apply_plan(plan: &[IgnorePlan]) {
    let mut any = false;
    for entry in plan {
        if entry.missing.is_empty() {
            println!("  {}  up to date", entry.file);
            continue;
        }
        any = true;
        println!("  {}  (+{} lines)", entry.file, entry.missing.len());
        for pattern in &entry.missing {
            println!("+ {pattern}");
        }
    }
    if !any {
        println!("nothing to apply");
    }
}

fn print_apply_outcomes(outcomes: &[IgnoreApplyOutcome]) {
    let mut total = 0usize;
    for outcome in outcomes {
        if outcome.appended.is_empty() {
            println!("  {}  unchanged", outcome.file);
            continue;
        }
        total += outcome.appended.len();
        println!(
            "  {}  appended {} line(s)",
            outcome.file,
            outcome.appended.len()
        );
    }
    println!("apply summary: {total} line(s) appended");
}

fn run_apply(repo: &Path, json: bool) -> i32 {
    let plan = match hygiene::ignore_apply_plan(repo) {
        Ok(plan) => plan,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            return 2;
        }
    };
    if !json {
        print_apply_plan(&plan);
    }
    let outcomes = match hygiene::apply_ignore_plan(repo) {
        Ok(outcomes) => outcomes,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            return 2;
        }
    };
    if json {
        let payload = serde_json::json!({
            "schema": hygiene::SCHEMA,
            "apply": outcomes,
        });
        match serde_json::to_string_pretty(&payload) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("repo-hygiene：序列化结果失败：{error}");
                return 2;
            }
        }
    } else {
        print_apply_outcomes(&outcomes);
    }
    0
}

fn print_snapshot_rebuild(rebuild: &SnapshotRebuild) {
    let mode = if rebuild.written {
        "written"
    } else if rebuild.changed {
        "preview (not written)"
    } else {
        "unchanged"
    };
    println!("snapshot rebuild: {}  [{mode}]", rebuild.path);
    println!("  generated_at: {}", rebuild.generated_at);
    println!("  data_source: {}", rebuild.data_source);
    println!(
        "  stages: drafts={} ready={} published={} skipped_dataless={}",
        rebuild.stages.drafts,
        rebuild.stages.ready,
        rebuild.stages.published,
        rebuild.stages.skipped_dataless
    );
    println!("  duplicates: {}", rebuild.duplicates.len());
    if rebuild.written {
        println!(
            "snapshot summary: {} written ({} bytes)",
            rebuild.path,
            rebuild.content.len()
        );
    } else if rebuild.changed {
        println!("--- preview ---");
        print!("{}", rebuild.content);
    } else {
        println!("snapshot summary: unchanged");
    }
}

fn run_snapshot_rebuild(vault: &Path, apply: bool, json: bool) -> i32 {
    let generated_at = hygiene::now_utc_stamp();
    let result = if apply {
        hygiene::apply_snapshot_rebuild(vault, &generated_at)
    } else {
        hygiene::snapshot_rebuild_preview(vault, &generated_at)
    };
    let rebuild = match result {
        Ok(rebuild) => rebuild,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            return 2;
        }
    };
    if json {
        let payload = serde_json::json!({
            "schema": hygiene::SCHEMA,
            "snapshot_rebuild": rebuild,
        });
        match serde_json::to_string_pretty(&payload) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("repo-hygiene：序列化结果失败：{error}");
                return 2;
            }
        }
    } else {
        print_snapshot_rebuild(&rebuild);
    }
    0
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{HELP}");
        return;
    }
    let parsed = match parse_args(&args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("{error}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    if parsed.rebuild_snapshot && parsed.apply {
        eprintln!("--apply 只用于 ignore 规则；重算体检快照请用 --apply-snapshot\n\n{HELP}");
        std::process::exit(2);
    }
    if parsed.rebuild_snapshot || parsed.apply_snapshot {
        let Some(vault) = parsed.vault.as_deref() else {
            eprintln!("repo-hygiene：--rebuild-snapshot / --apply-snapshot 需要 --vault <dir>");
            std::process::exit(2);
        };
        std::process::exit(run_snapshot_rebuild(
            vault,
            parsed.apply_snapshot,
            parsed.json,
        ));
    }
    let repo = match resolve_repo(parsed.repo.as_deref()) {
        Ok(repo) => repo,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            std::process::exit(2);
        }
    };
    if parsed.apply {
        std::process::exit(run_apply(&repo, parsed.json));
    }
    let report = match hygiene::build_report(&repo) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            std::process::exit(2);
        }
    };
    let target = parsed.target.as_deref().unwrap_or("main");
    let checks = match run_checks(&repo, parsed.vault.as_deref(), parsed.check, target) {
        Ok(checks) => checks,
        Err(error) => {
            eprintln!("repo-hygiene：{error}");
            std::process::exit(2);
        }
    };
    if parsed.json {
        match report_json(&report, &checks) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("repo-hygiene：{error}");
                std::process::exit(2);
            }
        }
    } else {
        print_text(&report);
        print_checks(&checks);
    }
    if parsed.strict && (hygiene::has_review_items(&report) || checks.has_findings()) {
        std::process::exit(1);
    }
}
