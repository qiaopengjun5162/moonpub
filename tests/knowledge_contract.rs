//! knowledge loop M1 契约：真实二进制跑 `archive plan` → `apply` → `verify`。
//!
//! 夹具（articles 根 + 独立 vault）落在 tempdir，HOME 隔离到 tempdir，
//! vault 用 `MOONPUB_KNOWLEDGE_VAULT` 指定。真实 SF_DATALESS 文件在非 root /
//! 跨平台条件下造不出来，`skipped_dataless > 0` 的计数由
//! `src/knowledge/archive.rs` 的注入谓词单测覆盖，这里只锁字段存在且为 0。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Sandbox {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    vault: PathBuf,
}

impl Sandbox {
    fn run(&self, args: &[&str]) -> Output {
        self.run_with_env(args, &[])
    }

    fn run_with_env(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_moonpub"));
        command
            .args(args)
            .current_dir(&self.root)
            .env("HOME", self.root.join("home"))
            .env("MOONPUB_KNOWLEDGE_VAULT", &self.vault)
            .env_remove("MOONPUB_KNOWLEDGE_MAP")
            .env_remove("WECHAT_APPID")
            .env_remove("WECHAT_SECRET");
        for (key, value) in env {
            command.env(key, value);
        }
        command.output().expect("run moonpub binary")
    }

    fn archives(&self, args: &[&str]) -> Output {
        let root = self.root.display().to_string();
        let mut full = vec!["--json", "--articles", root.as_str()];
        full.extend_from_slice(args);
        self.run(&full)
    }

    fn write(&self, rel: &str, body: &str) -> PathBuf {
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture dir");
        }
        fs::write(&path, body).expect("write fixture");
        path
    }
}

fn sandbox() -> Sandbox {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("workspace");
    let vault = tmp.path().join("vault");
    fs::create_dir_all(root.join("home")).expect("create isolated HOME");
    Sandbox {
        _tmp: tmp,
        root,
        vault,
    }
}

fn json_ok(output: &Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "command failed: status={:?}\nstdout={}\nstderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("stdout must be one JSON object")
}

fn json_failure(output: &Output) -> serde_json::Value {
    assert!(
        !output.status.success(),
        "command unexpectedly succeeded: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).expect("failure stdout must be one JSON object")
}

fn operation_md(external_id: &str, source_ref: Option<&str>, links: &[&str]) -> String {
    let source_ref_line = source_ref
        .map(|value| format!("source_ref: {value}\n"))
        .unwrap_or_default();
    let links_line = links
        .iter()
        .map(|id| format!("\"{id}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "---\ncategory: 操作记录\nsource: operation-record\nexternal_id: {external_id}\n\
         {source_ref_line}created: 2026-12-22\nlifecycle: 工作\nlinks: [{links_line}]\n\
         ---

# 操作记录

正文第一段。
"
    )
}

fn list_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

#[test]
fn plan_apply_verify_round_trip_is_idempotent() {
    let sandbox = sandbox();
    sandbox.write(
        "writing/operations/2026-12-22.md",
        &operation_md("op-1", Some("writing/operations/2026-12-22.md"), &[]),
    );

    let plan = json_ok(&sandbox.archives(&["archive", "plan"]));
    assert_eq!(plan["schema"], "archive-plan/v1");
    assert_eq!(plan["version"], "1");
    assert_eq!(plan["action"], "planned");
    assert_eq!(plan["requires_confirmation"], true);
    assert_eq!(plan["redacted"], true);
    assert_eq!(plan["skipped_dataless"], 0);
    assert_eq!(plan["broken_links"], serde_json::json!([]));
    let entries = plan["entries"].as_array().expect("entries array");
    assert_eq!(entries.len(), 1, "{plan}");
    assert_eq!(entries[0]["path"], "writing/operations/2026-12-22.md");
    assert_eq!(entries[0]["action"], "archive");
    assert_eq!(entries[0]["target"], "30-INDEX/operations/2026-12-22.md");
    assert_eq!(entries[0]["idempotency_key"], "operation-record:op-1");
    assert_eq!(entries[0]["missing_fields"], serde_json::json!([]));
    assert_eq!(entries[0]["entry"]["category"], "operation");
    let plan_path = plan["plan_path"].as_str().expect("plan_path string");
    assert!(Path::new(plan_path).is_file(), "计划文件必须落盘");
    assert_eq!(plan["seal"].as_str().map(str::len), Some(64));
    let next_command = plan["next_command"].as_str().expect("next_command");
    assert!(next_command.contains(plan_path), "{next_command}");
    assert!(next_command.contains("--yes"), "{next_command}");

    // 缺 --yes：非零、零写（vault 不创建）
    let refused = json_failure(&sandbox.archives(&["archive", "apply", "--plan", plan_path]));
    assert_eq!(refused["schema_version"], "error/v1");
    assert_eq!(refused["error"]["code"], "missing_value");
    assert!(!sandbox.vault.exists(), "缺 --yes 不得写 vault");

    // 带 --yes：真正写 vault 与 manifest
    let applied = json_ok(&sandbox.archives(&["archive", "apply", "--plan", plan_path, "--yes"]));
    assert_eq!(applied["schema"], "archive-result/v1");
    assert_eq!(applied["action"], "applied");
    assert_eq!(applied["confirmed"], 1, "{applied}");
    assert_eq!(applied["skipped_already_archived"], 0);
    assert_eq!(applied["skipped_dataless"], 0);
    assert_eq!(applied["conflicts"], 0);
    assert_eq!(applied["requires_confirmation"], false);

    let archived_path = sandbox.vault.join("30-INDEX/operations/2026-12-22.md");
    let archived = fs::read_to_string(&archived_path).expect("archived copy");
    assert!(archived.contains("lifecycle: 存档"), "{archived}");
    assert!(
        archived.contains("archived_from: \"writing/operations/2026-12-22.md\""),
        "{archived}"
    );
    assert!(archived.contains("<!-- archive:begin -->"), "{archived}");
    assert!(archived.contains("<!-- archive:end -->"), "{archived}");
    assert!(archived.contains("正文第一段。"), "{archived}");

    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(sandbox.vault.join("_archive_manifest.json")).expect("manifest"),
    )
    .expect("manifest json");
    assert_eq!(manifest["entries"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        manifest["entries"][0]["idempotency_key"],
        "operation-record:op-1"
    );
    assert_eq!(
        manifest["entries"][0]["target"],
        "30-INDEX/operations/2026-12-22.md"
    );

    // 二次 plan → apply：条目已归档，manifest 不增，归档副本不被改写
    let replan = json_ok(&sandbox.archives(&["archive", "plan"]));
    let replan_path = replan["plan_path"].as_str().expect("replan path");
    let second = json_ok(&sandbox.archives(&["archive", "apply", "--plan", replan_path, "--yes"]));
    assert_eq!(second["confirmed"], 0, "{second}");
    assert_eq!(second["skipped_already_archived"], 1, "{second}");
    let manifest_after: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(sandbox.vault.join("_archive_manifest.json")).expect("manifest"),
    )
    .expect("manifest json");
    assert_eq!(manifest_after["entries"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        fs::read_to_string(&archived_path).expect("archived copy"),
        archived,
        "已归档副本不得被第二次 apply 改写"
    );

    let verified = json_ok(&sandbox.archives(&["archive", "verify"]));
    assert_eq!(verified["schema"], "archive-verify/v1");
    assert_eq!(verified["action"], "reported");
    assert_eq!(verified["checked"], 1, "{verified}");
    assert_eq!(verified["missing_fields"], serde_json::json!([]));
    assert_eq!(verified["broken_links"], serde_json::json!([]));
    assert_eq!(verified["duplicates"], serde_json::json!([]));
}

#[test]
fn missing_source_ref_and_broken_links_are_reported_and_never_written() {
    let sandbox = sandbox();
    sandbox.write("Inbox/bad.md", &operation_md("op-bad", None, &["ghost-id"]));

    let plan = json_ok(&sandbox.archives(&["archive", "plan", "--scope", "Inbox"]));
    let entries = plan["entries"].as_array().expect("entries array");
    assert_eq!(entries.len(), 1, "{plan}");
    assert_eq!(entries[0]["path"], "Inbox/bad.md");
    assert_eq!(entries[0]["action"], "source_missing");
    assert_eq!(
        entries[0]["missing_fields"],
        serde_json::json!(["source_ref"])
    );
    assert!(entries[0]["entry"].is_null(), "{plan}");
    assert_eq!(entries[0]["target"], "");
    assert_eq!(entries[0]["idempotency_key"], "operation-record:op-bad");
    assert_eq!(
        plan["broken_links"],
        serde_json::json!(["Inbox/bad.md -> ghost-id"]),
        "{plan}"
    );
    let plan_path = plan["plan_path"].as_str().expect("plan_path");

    let applied = json_ok(&sandbox.archives(&["archive", "apply", "--plan", plan_path, "--yes"]));
    assert_eq!(applied["confirmed"], 0, "{applied}");
    assert!(!sandbox.vault.exists(), "待人工项不得写入 vault");
    assert!(
        list_files(&sandbox.root)
            .iter()
            .all(|path| !path.starts_with(&sandbox.vault)),
        "vault 目录下不应出现任何文件"
    );

    let verified = json_ok(&sandbox.archives(&["archive", "verify", "--scope", "Inbox"]));
    assert_eq!(verified["checked"], 1, "{verified}");
    assert_eq!(
        verified["missing_fields"],
        serde_json::json!(["Inbox/bad.md: source_ref"]),
        "{verified}"
    );
    assert_eq!(
        verified["broken_links"],
        serde_json::json!(["Inbox/bad.md -> ghost-id"]),
        "{verified}"
    );
}

#[test]
fn tampered_plan_and_bad_directory_map_are_refused_and_write_nothing() {
    let sandbox = sandbox();
    sandbox.write(
        "writing/operations/2026-12-22.md",
        &operation_md("op-1", Some("writing/operations/2026-12-22.md"), &[]),
    );

    let bad_map = {
        let root = sandbox.root.display().to_string();
        sandbox.run_with_env(
            &["--json", "--articles", &root, "archive", "plan"],
            &[("MOONPUB_KNOWLEDGE_MAP", "nope=Articles/x")],
        )
    };
    let refused_map = json_failure(&bad_map);
    assert_eq!(
        refused_map["error"]["code"], "invalid_config",
        "{refused_map}"
    );
    assert!(!sandbox.vault.exists(), "非法目录映射不得写 vault");

    let plan = json_ok(&sandbox.archives(&["archive", "plan"]));
    let plan_path = PathBuf::from(plan["plan_path"].as_str().expect("plan_path"));
    let raw = fs::read_to_string(&plan_path).expect("read plan");
    fs::write(
        &plan_path,
        raw.replacen("30-INDEX/operations", "30-INDEY/operations", 1),
    )
    .expect("tamper plan");
    let tampered = json_failure(&sandbox.archives(&[
        "archive",
        "apply",
        "--plan",
        plan_path.to_str().expect("plan path"),
        "--yes",
    ]));
    assert_eq!(tampered["error"]["code"], "build_failed", "{tampered}");
    assert!(!sandbox.vault.exists(), "验签失败不得写 vault");
}
