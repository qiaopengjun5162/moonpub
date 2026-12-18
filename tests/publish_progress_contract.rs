//! `--progress ndjson` 契约：显式要求时每步进度以 NDJSON 写 stderr；默认不输出，
//! 保证既有命令输出逐字不变。这是"进度感知"真正生效的进程边界证据——只看编译通过
//! 证明不了事件真的发出来。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn workspace(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("moonpub-progress-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Articles/drafts")).expect("create temp workspace");
    fs::create_dir_all(root.join("home")).expect("create isolated HOME");
    root
}

fn run(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_moonpub"))
        .args(args)
        .current_dir(cwd)
        .env("HOME", cwd.join("home"))
        .env_remove("WECHAT_APPID")
        .env_remove("WECHAT_SECRET")
        .output()
        .expect("run moonpub binary")
}

#[test]
fn progress_ndjson_emits_events_to_stderr() {
    let root = workspace("ndjson");
    fs::write(root.join("Articles/drafts/demo.md"), "# 标题\n").expect("write md");

    // 不带 --execute：默认只出计划（dry-run），也会为每个平台发一条 skipped 进度事件。
    let output = run(
        &root,
        &[
            "publish-all",
            "Articles/drafts/demo.md",
            "--progress",
            "ndjson",
        ],
    );
    assert!(
        output.status.success(),
        "publish-all 失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    let events: Vec<&str> = stderr
        .lines()
        .filter(|line| line.trim_start().starts_with('{'))
        .collect();
    assert!(!events.is_empty(), "应至少有一条进度事件：{stderr}");

    let first: serde_json::Value =
        serde_json::from_str(events[0]).expect("每条进度事件必须是合法 JSON 行");
    assert_eq!(first["schema_version"], "progress-event/v1");
    assert_eq!(first["flow"], "publish");
    assert!(first["step"].is_string());

    fs::remove_dir_all(root).ok();
}

#[test]
fn progress_is_silent_by_default() {
    let root = workspace("silent");
    fs::write(root.join("Articles/drafts/demo.md"), "# 标题\n").expect("write md");

    let output = run(&root, &["publish-all", "Articles/drafts/demo.md"]);
    assert!(output.status.success());

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("progress-event/v1"),
        "默认（不带 --progress）不该有任何进度事件，否则破坏既有输出：{stderr}"
    );

    fs::remove_dir_all(root).ok();
}
