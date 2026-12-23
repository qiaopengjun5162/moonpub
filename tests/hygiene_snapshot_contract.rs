//! `repo-hygiene --vault --rebuild-snapshot / --apply-snapshot` 的 CLI 契约测试：
//! 默认预演不写盘、显式写入才重算快照、时间戳/数据来源/阶段计数、幂等与错误输入。

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use moonpub::hygiene;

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

fn path_str(path: &Path) -> &str {
    path.to_str().expect("utf-8 path")
}

/// 含过期快照的 vault 夹具：草稿 3（含 shared）、待发布 2（含 shared）、已发布 1。
fn vault_fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = dir.path();
    write(vault, "Articles/drafts/a.md", "# draft a\n");
    write(vault, "Articles/drafts/b.md", "# draft b\n");
    write(vault, "Articles/drafts/shared.md", "# draft shared\n");
    write(vault, "Articles/ready/shared.md", "# ready shared\n");
    write(vault, "Articles/ready/only-ready.md", "# ready\n");
    write(vault, "Articles/published/old.md", "# published\n");
    write(
        vault,
        "30-INDEX/文章管线体检.md",
        "# 旧快照\n> 生成时间：2020-01-01 00:00\n",
    );
    dir
}

fn vault_files(vault: &Path) -> Vec<String> {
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

#[test]
fn cli_rebuild_snapshot_previews_without_writing_and_rejects_ambiguous_flags() {
    let dir = vault_fixture();
    let vault = dir.path();
    let snapshot_path = vault.join("30-INDEX/文章管线体检.md");
    let before = fs::read(&snapshot_path).expect("read snapshot");
    let files_before = vault_files(vault);

    let output = run_cli(&["--vault", path_str(vault), "--rebuild-snapshot", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("json should parse");
    assert_eq!(parsed["schema"], "hygiene/v1");
    let rebuild = &parsed["snapshot_rebuild"];
    assert_eq!(rebuild["path"], "30-INDEX/文章管线体检.md");
    assert_eq!(rebuild["data_source"], hygiene::SNAPSHOT_DATA_SOURCE);
    assert!(
        rebuild["generated_at"]
            .as_str()
            .is_some_and(|stamp| stamp.ends_with(" UTC")),
        "generated_at: {}",
        rebuild["generated_at"]
    );
    assert_eq!(rebuild["stages"]["drafts"], 3);
    assert_eq!(rebuild["stages"]["ready"], 2);
    assert_eq!(rebuild["stages"]["published"], 1);
    assert_eq!(rebuild["stages"]["skipped_dataless"], 0);
    let duplicates = rebuild["duplicates"].as_array().expect("duplicates array");
    assert_eq!(duplicates.len(), 1);
    assert_eq!(duplicates[0]["slug"], "shared");
    assert_eq!(rebuild["changed"], true);
    assert_eq!(rebuild["written"], false);
    let content = rebuild["content"].as_str().expect("content string");
    assert!(content.contains("生成时间："), "content: {content}");
    assert!(content.contains("数据来源："), "content: {content}");
    assert!(content.contains("| 草稿 | 3 |"), "content: {content}");
    assert!(content.contains("| 待发布 | 2 |"), "content: {content}");
    assert!(content.contains("| 已发布 | 1 |"), "content: {content}");
    assert!(content.contains("- `shared`"), "content: {content}");

    // 只读预演：快照字节与 vault 文件清单都不变
    assert_eq!(fs::read(&snapshot_path).expect("read snapshot"), before);
    assert_eq!(vault_files(vault), files_before);

    // 文本预演打印将写入的正文
    let text = run_cli(&["--vault", path_str(vault), "--rebuild-snapshot"]);
    assert_eq!(text.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("preview (not written)"), "stdout: {stdout}");
    assert!(stdout.contains("--- preview ---"), "stdout: {stdout}");
    assert!(
        stdout.contains("# MoonPub 文章管线体检"),
        "stdout: {stdout}"
    );
    assert_eq!(fs::read(&snapshot_path).expect("read snapshot"), before);

    // 缺 --vault 是输入错误
    let missing_vault = run_cli(&["--rebuild-snapshot"]);
    assert_eq!(missing_vault.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&missing_vault.stderr);
    assert!(stderr.contains("--vault"), "stderr: {stderr}");

    // --apply 是 ignore 专用开关，与快照预演混用要拒绝
    let conflict = run_cli(&["--vault", path_str(vault), "--rebuild-snapshot", "--apply"]);
    assert_eq!(conflict.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&conflict.stderr);
    assert!(stderr.contains("--apply-snapshot"), "stderr: {stderr}");
    assert_eq!(fs::read(&snapshot_path).expect("read snapshot"), before);
}

#[test]
fn cli_apply_snapshot_writes_timestamped_snapshot_with_stage_counts() {
    let dir = vault_fixture();
    let vault = dir.path();
    let snapshot_path = vault.join("30-INDEX/文章管线体检.md");
    let files_before = vault_files(vault);
    let today = hygiene::today_ymd();

    let output = run_cli(&["--vault", path_str(vault), "--apply-snapshot", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("json should parse");
    let rebuild = &parsed["snapshot_rebuild"];
    assert_eq!(rebuild["changed"], true);
    assert_eq!(rebuild["written"], true);
    let written = fs::read_to_string(&snapshot_path).expect("read snapshot");
    assert_eq!(written, rebuild["content"].as_str().expect("content"));
    assert!(
        written.contains(&format!("生成时间：{today} ")),
        "{written}"
    );
    assert!(written.contains("UTC"), "{written}");
    assert!(written.contains("数据来源："), "{written}");
    assert!(written.contains("- 文章总数：6"), "{written}");
    assert!(written.contains("| 草稿 | 3 |"), "{written}");
    assert!(written.contains("| 待发布 | 2 |"), "{written}");
    assert!(written.contains("| 已发布 | 1 |"), "{written}");
    assert!(
        written.contains("- `shared` 同时存在于 草稿、待发布"),
        "{written}"
    );
    // 写入后快照检查不再过期；只重写目标快照，不新增或删除 vault 文件
    let check = hygiene::snapshot_check(vault, &today);
    assert!(!check.stale, "check: {check:?}");
    assert_eq!(check.reason, "fresh");
    assert_eq!(check.date.as_deref(), Some(today.as_str()));
    assert_eq!(vault_files(vault), files_before);

    // 同一分钟内再次写入：内容一致，不重复写盘
    let again = run_cli(&["--vault", path_str(vault), "--apply-snapshot", "--json"]);
    assert_eq!(again.status.code(), Some(0));
    let parsed: serde_json::Value =
        serde_json::from_slice(&again.stdout).expect("json should parse");
    assert_eq!(parsed["snapshot_rebuild"]["changed"], false);
    assert_eq!(parsed["snapshot_rebuild"]["written"], false);
    assert_eq!(
        fs::read_to_string(&snapshot_path).expect("read snapshot"),
        written
    );

    // 文本模式的首次写入会打印 written 摘要
    let dir = vault_fixture();
    let text = run_cli(&["--vault", path_str(dir.path()), "--apply-snapshot"]);
    assert_eq!(text.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&text.stdout);
    assert!(stdout.contains("snapshot rebuild:"), "stdout: {stdout}");
    assert!(stdout.contains("[written]"), "stdout: {stdout}");
    assert!(stdout.contains("snapshot summary:"), "stdout: {stdout}");
    // 不存在的 vault 目录是输入错误
    let missing = run_cli(&[
        "--vault",
        path_str(&dir.path().join("no-such-vault")),
        "--apply-snapshot",
    ]);
    assert_eq!(missing.status.code(), Some(2));
}
