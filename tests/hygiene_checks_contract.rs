//! `repo-hygiene --vault --check` 合并检查的 CLI 契约测试：
//! 插件版本/署名、体检快照过期、重复 slug、分支阻塞与 `--strict` 退出码。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use moonpub::hygiene;

fn git(root: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .expect("git should run")
}

fn git_ok(root: &Path, args: &[&str]) -> String {
    let output = git(root, args);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write file");
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_repo-hygiene"))
        .args(args)
        .output()
        .expect("run repo-hygiene binary")
}

fn init_repo(root: &Path) {
    git_ok(root, &["-c", "init.defaultBranch=main", "init", "-q"]);
    git_ok(root, &["config", "user.email", "hygiene@example.invalid"]);
    git_ok(root, &["config", "user.name", "hygiene"]);
    git_ok(root, &["config", "commit.gpgsign", "false"]);
    git_ok(root, &["config", "core.hooksPath", "no-hooks-please"]);
}

/// 含阻塞项与过期快照的夹具：`repo` 在 `feat` 分支上有未提交改动（与 `main` 冲突），
/// `vault` 里插件版本与仓库一致、署名规范、有 1 个重复 slug、快照超过 7 天。
fn blocked_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path().join("repo");
    let vault = dir.path().join("vault");
    write(
        &repo,
        "obsidian-plugin/manifest.json",
        "{\"version\":\"0.4.2\",\"author\":\"寻月隐君\"}\n",
    );
    write(&repo, "obsidian-plugin/node_modules/.keep", "");
    write(&repo, "src/a.rs", "fn a() { /* v1 */ }\n");
    write(&repo, "docs/keep.md", "# keep\n");
    write(&repo, ".gitignore", "*.log\n");
    init_repo(&repo);
    git_ok(&repo, &["add", "-A"]);
    git_ok(&repo, &["commit", "-qm", "init"]);
    git_ok(&repo, &["switch", "-c", "feat"]);
    write(&repo, "src/a.rs", "fn a() { /* v2 on feat */ }\n");
    git_ok(&repo, &["add", "-A"]);
    git_ok(&repo, &["commit", "-qm", "feat change"]);
    write(&repo, "src/a.rs", "fn a() { /* working tree */ }\n");

    write(
        &vault,
        ".obsidian/plugins/moonpub/manifest.json",
        "{\"version\":\"0.4.2\",\"author\":\"寻月隐君\"}\n",
    );
    write(
        &vault,
        "30-INDEX/文章管线体检.md",
        "# 体检\n> 生成时间：2020-01-01 08:00\n",
    );
    write(&vault, "Articles/drafts/os-a.md", "# draft\n");
    write(&vault, "Articles/ready/os-a.md", "# ready\n");
    write(&vault, "Articles/drafts/os-only.md", "# only drafts\n");
    (dir, repo, vault)
}

/// 全绿夹具：干净仓库停在 `main`，插件一致、署名规范、快照为今天、无重复 slug。
fn clean_fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path().join("repo");
    let vault = dir.path().join("vault");
    write(
        &repo,
        "obsidian-plugin/manifest.json",
        "{\"version\":\"0.4.2\",\"author\":\"寻月隐君\"}\n",
    );
    write(&repo, "obsidian-plugin/node_modules/.keep", "");
    write(&repo, ".gitignore", "*.log\n");
    init_repo(&repo);
    git_ok(&repo, &["add", "-A"]);
    git_ok(&repo, &["commit", "-qm", "init"]);

    write(
        &vault,
        ".obsidian/plugins/moonpub/manifest.json",
        "{\"version\":\"0.4.2\",\"author\":\"寻月隐君\"}\n",
    );
    write(
        &vault,
        "30-INDEX/文章管线体检.md",
        &format!("# 体检\n> 生成时间：{} 09:00\n", hygiene::today_ymd()),
    );
    write(&vault, "Articles/drafts/os-a.md", "# draft\n");
    (dir, repo, vault)
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("utf-8 path")
}

#[test]
fn cli_check_all_with_vault_reports_plugin_snapshot_slugs_and_branch_blockers() {
    let (dir, repo, vault) = blocked_fixture();
    let snapshot_before = fs::read(vault.join("30-INDEX/文章管线体检.md")).unwrap();
    let vault_files_before = vault_file_list(&vault);
    let output = run_cli(&[
        "--repo",
        path_str(&repo),
        "--vault",
        path_str(&vault),
        "--check",
        "all",
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("json should parse");
    assert_eq!(parsed["schema"], "hygiene/v1");
    assert_eq!(parsed["branch"], "feat");
    assert_eq!(parsed["plugin"]["repo_version"], "0.4.2");
    assert_eq!(parsed["plugin"]["vault_version"], "0.4.2");
    assert_eq!(parsed["plugin"]["in_sync"], true);
    assert_eq!(parsed["plugin"]["author_ok"], true);
    assert_eq!(parsed["plugin"]["vault_manifest_dataless"], false);
    assert_eq!(parsed["plugin"]["node_modules_present"], true);
    assert_eq!(parsed["snapshot"]["stale"], true);
    assert_eq!(parsed["snapshot"]["reason"], "stale");
    assert_eq!(parsed["snapshot"]["date"], "2020-01-01");
    let duplicates = parsed["duplicates"].as_array().expect("duplicates array");
    assert_eq!(duplicates.len(), 1);
    assert_eq!(duplicates[0]["slug"], "os-a");
    assert_eq!(duplicates[0]["in_drafts"], true);
    assert_eq!(duplicates[0]["in_ready"], true);
    let branch = &parsed["branch_switch"];
    assert_eq!(branch["target"], "main");
    assert_eq!(branch["can_switch"], false);
    assert_eq!(branch["blockers"], serde_json::json!(["src/a.rs"]));
    assert_eq!(branch["options"].as_array().unwrap().len(), 3);

    // 只读：vault 文件清单与快照内容不变，仓库工作区状态不变
    assert_eq!(vault_file_list(&vault), vault_files_before);
    assert_eq!(
        fs::read(vault.join("30-INDEX/文章管线体检.md")).unwrap(),
        snapshot_before
    );
    assert!(git_ok(&repo, &["status", "--porcelain=v1", "-uall"]).contains("src/a.rs"));
    drop(dir);
}

#[test]
fn cli_check_selection_limits_sections_and_requires_vault_for_vault_checks() {
    let (_dir, repo, vault) = blocked_fixture();
    let hygiene_only = run_cli(&[
        "--repo",
        path_str(&repo),
        "--vault",
        path_str(&vault),
        "--check",
        "hygiene",
        "--json",
    ]);
    assert_eq!(hygiene_only.status.code(), Some(0));
    let parsed: serde_json::Value =
        serde_json::from_slice(&hygiene_only.stdout).expect("hygiene json");
    assert_eq!(parsed["schema"], "hygiene/v1");
    assert!(parsed.get("plugin").is_none());
    assert!(parsed.get("snapshot").is_none());
    assert!(parsed.get("duplicates").is_none());
    assert!(parsed.get("branch_switch").is_none());

    let plugin_only = run_cli(&[
        "--repo",
        path_str(&repo),
        "--vault",
        path_str(&vault),
        "--check",
        "plugin",
        "--json",
    ]);
    assert_eq!(plugin_only.status.code(), Some(0));
    let parsed: serde_json::Value =
        serde_json::from_slice(&plugin_only.stdout).expect("plugin json");
    assert!(parsed.get("plugin").is_some());
    assert!(parsed.get("snapshot").is_none());
    assert!(parsed.get("duplicates").is_none());
    assert!(parsed.get("branch_switch").is_none());

    // 省略 --vault：默认 all 跳过 vault 检查，只留 branch_switch 子对象
    let no_vault = run_cli(&["--repo", path_str(&repo), "--json"]);
    assert_eq!(no_vault.status.code(), Some(0));
    let parsed: serde_json::Value =
        serde_json::from_slice(&no_vault.stdout).expect("no-vault json");
    assert!(parsed.get("plugin").is_none());
    assert!(parsed.get("snapshot").is_none());
    assert!(parsed.get("duplicates").is_none());
    assert_eq!(parsed["branch_switch"]["can_switch"], false);

    // 未知 --check 取值是输入错误
    let bad = run_cli(&["--repo", path_str(&repo), "--check", "bogus"]);
    assert_eq!(bad.status.code(), Some(2));
    // 不存在的目标分支是输入错误
    let missing_target = run_cli(&["--repo", path_str(&repo), "--target", "no-such-branch"]);
    assert_eq!(missing_target.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&missing_target.stderr);
    assert!(stderr.contains("目标分支不存在"), "stderr: {stderr}");
}

#[test]
fn cli_text_output_renders_check_sections_and_strict_fails_on_findings() {
    let (_dir, repo, vault) = blocked_fixture();
    let text = run_cli(&[
        "--repo",
        path_str(&repo),
        "--vault",
        path_str(&vault),
        "--check",
        "all",
    ]);
    assert_eq!(text.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("plugin:"), "stdout: {stdout}");
    assert!(stdout.contains("repo_version: 0.4.2"), "stdout: {stdout}");
    assert!(
        stdout.contains("snapshot: 30-INDEX/文章管线体检.md"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("duplicates: 1"), "stdout: {stdout}");
    assert!(
        stdout.contains("os-a (drafts: true, ready: true)"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("branch (target=main): 1 blocker(s)"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("blocker: src/a.rs"), "stdout: {stdout}");
    assert!(stdout.contains("option: "), "stdout: {stdout}");

    let strict = run_cli(&[
        "--repo",
        path_str(&repo),
        "--vault",
        path_str(&vault),
        "--check",
        "all",
        "--strict",
    ]);
    assert_eq!(strict.status.code(), Some(1));

    // 仅 stale 快照（分支检查不参与）也命中 --strict
    let strict_health = run_cli(&[
        "--repo",
        path_str(&repo),
        "--vault",
        path_str(&vault),
        "--check",
        "health",
        "--strict",
    ]);
    assert_eq!(strict_health.status.code(), Some(1));
}

#[test]
fn cli_strict_passes_when_all_checks_are_clean() {
    let (_dir, repo, vault) = clean_fixture();
    let output = run_cli(&[
        "--repo",
        path_str(&repo),
        "--vault",
        path_str(&vault),
        "--check",
        "all",
        "--json",
        "--strict",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).expect("clean json");
    assert_eq!(parsed["plugin"]["in_sync"], true);
    assert_eq!(parsed["plugin"]["author_ok"], true);
    assert_eq!(parsed["snapshot"]["stale"], false);
    assert_eq!(parsed["snapshot"]["reason"], "fresh");
    assert_eq!(parsed["duplicates"].as_array().unwrap().len(), 0);
    assert_eq!(parsed["branch_switch"]["can_switch"], true);
    assert!(
        parsed["branch_switch"]["blockers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

fn vault_file_list(vault: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_files(vault, vault, &mut files);
    files.sort();
    files
}

fn collect_files(root: &Path, dir: &Path, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, files);
        } else if let Ok(rel) = path.strip_prefix(root) {
            files.push(rel.to_string_lossy().into_owned());
        }
    }
}
