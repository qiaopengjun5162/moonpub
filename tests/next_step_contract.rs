//! `next_step` 单一源契约：`status` 与 `workspace` 必须派生同一个"下一步"。
//!
//! 两处若各推一份，方向总在漂移——用户在一个界面看到要 `render`，在另一个看到要
//! `check`。这里在进程边界上用同一份工作区快照跑两个命令，断言 `next_command` /
//! `next_step` 逐字相同（两者都经 `protocol::next::compute` → `status::next_action`）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn workspace(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("moonpub-next-src-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("Articles/drafts")).expect("create temp workspace");
    // 隔离 HOME：本机可能真有 ~/.config/moonpub，否则分支会随本机状态飘。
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

fn json(output: &Output) -> serde_json::Value {
    assert!(output.status.success(), "command failed: {:?}", output);
    serde_json::from_slice(&output.stdout).expect("stdout must be one JSON object")
}

/// status 与 workspace 对同一工作区必须给出完全相同的 next_command / next_step。
fn assert_same_next(cwd: &Path) {
    let status = json(&run(cwd, &["--json", "status"]));
    let workspace = json(&run(cwd, &["--json", "workspace"]));
    assert_eq!(
        status["next_command"], workspace["next_command"],
        "status 与 workspace 的 next_command 不一致：{status} vs {workspace}"
    );
    assert_eq!(
        status["next_step"], workspace["next_step"],
        "status 与 workspace 的 next_step 不一致：{status} vs {workspace}"
    );
    assert!(
        status["next_command"]
            .as_str()
            .expect("next_command is a string")
            .starts_with("moonpub "),
        "next_command 必须是可直接运行的 moonpub 命令：{status}"
    );
}

#[test]
fn status_and_workspace_share_the_same_next_step() {
    // 空工作区 → new
    let empty = workspace("empty");
    assert_same_next(&empty);
    fs::remove_dir_all(empty).ok();

    // 未渲染草稿 → render（同时钉住阶梯本身没被改坏）
    let draft = workspace("draft");
    fs::write(draft.join("Articles/drafts/a.md"), "# 标题\n").expect("write draft md");
    let status = json(&run(&draft, &["--json", "status"]));
    assert_eq!(
        status["next_command"], "moonpub render Articles/drafts/a.md",
        "未渲染草稿的下一步应是 render：{status}"
    );
    assert_same_next(&draft);
    fs::remove_dir_all(draft).ok();

    // 已渲染未推 → check
    let rendered = workspace("rendered");
    fs::write(rendered.join("Articles/drafts/a.md"), "# 标题\n").expect("write md");
    fs::write(rendered.join("Articles/drafts/a.html"), "<p>x</p>").expect("write html");
    assert_same_next(&rendered);
    fs::remove_dir_all(rendered).ok();
}
