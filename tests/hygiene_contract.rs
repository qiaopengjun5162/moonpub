//! `hygiene` 契约测试：`--apply` 幂等写入、`git check-ignore` 正反样例与 CLI 只读边界。

use std::fs;
use std::path::Path;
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

fn sample_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    git_ok(root, &["-c", "init.defaultBranch=main", "init", "-q"]);
    git_ok(root, &["config", "user.email", "hygiene@example.invalid"]);
    git_ok(root, &["config", "user.name", "hygiene"]);
    git_ok(root, &["config", "commit.gpgsign", "false"]);
    git_ok(root, &["config", "core.hooksPath", "no-hooks-please"]);
    write(root, ".gitignore", "# root ignore\n*.log\n");
    write(
        root,
        "writing/articles/.gitignore",
        "*.html\n*.draft.json\n*.media_id\n*.render.json\n*.cover.png\n*.cover.html\nintro/assets/A_clean*.png\n",
    );
    write(root, "src/lib.rs", "pub fn a() {}\n");
    git_ok(root, &["add", "-A"]);
    git_ok(root, &["commit", "-qm", "init"]);
    dir
}

fn check_ignored(root: &Path, path: &str) -> bool {
    let output = git(root, &["check-ignore", "-q", "--", path]);
    match output.status.code() {
        Some(0) => true,
        Some(1) => false,
        other => panic!(
            "git check-ignore {path} unexpected exit {other:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        ),
    }
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_repo-hygiene"))
        .args(args)
        .output()
        .expect("run repo-hygiene binary")
}

#[test]
fn ignore_plan_apply_then_git_check_ignore_separates_artifacts_from_sources() {
    let dir = sample_repo();
    let root = dir.path();
    let ignored = [
        "writing/articles/21-物联网/cover.png",
        "writing/articles/21-物联网/cover.jpg",
        "writing/articles/21-物联网/pic.jpeg",
        "writing/articles/21-物联网/pic.webp",
        "writing/articles/21-物联网/pic.gif",
        "writing/articles/21-物联网/clip.mp4",
        "writing/articles/21-物联网/clip.mov",
        "writing/articles/21-物联网/voice.wav",
        "writing/articles/21-物联网/voice.mp3",
        "writing/articles/21-物联网/icon.svg",
        "writing/articles/21-物联网/meta.json",
        "writing/articles/21-物联网/copy.txt",
        "writing/articles/21-物联网/card.css",
        "writing/articles/21-物联网/deck.html",
        "writing/articles/21-物联网/old.md.bak-020955",
        "writing/articles/21-物联网/doc.pre-rewrite.md",
        "writing/articles/21-物联网/foo.copy.md",
        "writing/articles/21-物联网/.cards-olive/card.html",
        "writing/articles/09-读不下去的书就别读了-pkg/keep.md",
        "writing/articles/09-读不下去的书就别读了-pkg-v055/keep.md",
        "writing/articles/21-物联网/xhs-pkg/keep.md",
        "writing/articles/21-物联网/wechat-cards/keep.md",
        "writing/articles/21-物联网/youtube-video/keep.md",
        "参考公众号生成引流文章.miora",
        "tupian-preview-qrcode.png",
        "tupian-preview-qrcode.miora",
        ".arts/settings.json",
        ".security/scan-config.json",
        ".moonpub/publish-ledger.json",
        ".moonpub/newspic-preview.json",
        ".moonpub/newspic-published.json",
        ".moonpub/wechat-image/a.png",
    ];
    let kept = [
        "writing/articles/21-物联网/21-物联网.md",
        "writing/articles/21-物联网/发布物料包.md",
        "writing/articles/21-物联网/热门对标笔记.md",
        "writing/articles/intro/moonpub-intro.md",
        ".moonpub/status.jsonl",
    ];
    for path in ignored.iter().chain(kept.iter()) {
        write(root, path, "sample\n");
    }
    // 补全前：产物还没有被忽略（证明判据不是恒真）
    assert!(!check_ignored(root, "writing/articles/21-物联网/cover.png"));
    assert!(!check_ignored(root, ".moonpub/publish-ledger.json"));

    let outcomes = hygiene::apply_ignore_plan(root).expect("apply should succeed");
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes.iter().all(|outcome| !outcome.appended.is_empty()));
    for path in &ignored {
        assert!(check_ignored(root, path), "应被忽略却没忽略：{path}");
    }
    for path in &kept {
        assert!(!check_ignored(root, path), "不应被忽略却被忽略：{path}");
    }

    // 幂等：第二次运行不追加任何行，两个 .gitignore 字节不变
    let root_bytes = fs::read(root.join(".gitignore")).unwrap();
    let articles_bytes = fs::read(root.join("writing/articles/.gitignore")).unwrap();
    let again = hygiene::apply_ignore_plan(root).expect("second apply");
    assert!(again.iter().all(|outcome| outcome.appended.is_empty()));
    assert_eq!(fs::read(root.join(".gitignore")).unwrap(), root_bytes);
    assert_eq!(
        fs::read(root.join("writing/articles/.gitignore")).unwrap(),
        articles_bytes
    );
}

#[test]
fn cli_apply_is_idempotent_and_dry_run_never_writes_gitignore() {
    let dir = sample_repo();
    let root = dir.path();
    let root_path = root.to_str().expect("utf-8 temp path");
    let before_root = fs::read(root.join(".gitignore")).unwrap();
    let before_articles = fs::read(root.join("writing/articles/.gitignore")).unwrap();

    let json_out = run_cli(&["--repo", root_path, "--json"]);
    assert_eq!(json_out.status.code(), Some(0));
    let parsed: serde_json::Value =
        serde_json::from_slice(&json_out.stdout).expect("report json should parse");
    assert_eq!(parsed["schema"], "hygiene/v1");
    assert!(parsed["ignore_suggestions"].is_array());
    assert_eq!(fs::read(root.join(".gitignore")).unwrap(), before_root);
    assert_eq!(
        fs::read(root.join("writing/articles/.gitignore")).unwrap(),
        before_articles
    );
    let text_out = run_cli(&["--repo", root_path]);
    assert_eq!(text_out.status.code(), Some(0));
    assert_eq!(fs::read(root.join(".gitignore")).unwrap(), before_root);
    assert_eq!(
        fs::read(root.join("writing/articles/.gitignore")).unwrap(),
        before_articles
    );

    let apply_once = run_cli(&["--repo", root_path, "--apply", "--json"]);
    assert_eq!(apply_once.status.code(), Some(0));
    let applied: serde_json::Value =
        serde_json::from_slice(&apply_once.stdout).expect("apply json should parse");
    assert_eq!(applied["schema"], "hygiene/v1");
    let outcomes = applied["apply"].as_array().expect("apply array");
    assert_eq!(outcomes.len(), 2);
    assert!(
        outcomes
            .iter()
            .all(|outcome| !outcome["appended"].as_array().unwrap().is_empty())
    );
    let after_root = fs::read(root.join(".gitignore")).unwrap();
    let after_articles = fs::read(root.join("writing/articles/.gitignore")).unwrap();
    assert_ne!(after_root, before_root);
    assert_ne!(after_articles, before_articles);
    let root_text = String::from_utf8(after_root.clone()).unwrap();
    assert!(root_text.contains(hygiene::IGNORE_MARKER));
    assert!(!root_text.contains(".moonpub/status.jsonl"));

    let apply_twice = run_cli(&["--repo", root_path, "--apply", "--json"]);
    assert_eq!(apply_twice.status.code(), Some(0));
    let applied_again: serde_json::Value =
        serde_json::from_slice(&apply_twice.stdout).expect("second apply json");
    assert!(
        applied_again["apply"]
            .as_array()
            .unwrap()
            .iter()
            .all(|outcome| outcome["appended"].as_array().unwrap().is_empty())
    );
    assert_eq!(fs::read(root.join(".gitignore")).unwrap(), after_root);
    assert_eq!(
        fs::read(root.join("writing/articles/.gitignore")).unwrap(),
        after_articles
    );
    let apply_text = run_cli(&["--repo", root_path, "--apply"]);
    assert_eq!(apply_text.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&apply_text.stdout);
    assert!(stdout.contains("nothing to apply"), "stdout: {stdout}");
}

#[test]
fn cli_apply_rejects_nested_repo_path_and_non_git_directory() {
    let dir = sample_repo();
    let root = dir.path();
    let nested = root.join("src");
    let nested = nested.to_str().unwrap();
    let before = fs::read(root.join(".gitignore")).unwrap();
    let nested_out = run_cli(&["--repo", nested, "--apply"]);
    assert_eq!(nested_out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&nested_out.stderr);
    assert!(stderr.contains("仓库根"), "stderr: {stderr}");
    assert_eq!(fs::read(root.join(".gitignore")).unwrap(), before);

    let outside = tempfile::tempdir().unwrap();
    let outside_path = outside.path().to_str().unwrap();
    let non_git = run_cli(&["--repo", outside_path, "--apply"]);
    assert_eq!(non_git.status.code(), Some(2));
    assert!(!outside.path().join(".gitignore").exists());
}

#[test]
fn cli_strict_without_apply_exits_one_only_on_review_items() {
    let dir = sample_repo();
    let root = dir.path();
    let root_path = root.to_str().unwrap();
    let clean = run_cli(&["--repo", root_path, "--strict"]);
    assert_eq!(clean.status.code(), Some(0));
    write(root, "scratch.bin", "x");
    let before = fs::read(root.join(".gitignore")).unwrap();
    let strict = run_cli(&["--repo", root_path, "--strict"]);
    assert_eq!(strict.status.code(), Some(1));
    assert_eq!(fs::read(root.join(".gitignore")).unwrap(), before);
}
