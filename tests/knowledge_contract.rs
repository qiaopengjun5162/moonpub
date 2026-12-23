//! knowledge loop 契约：真实二进制跑 `archive plan` → `apply` → `verify`（M1）
//! 、`retention scan` → `apply`（M2）、`loop status` / `review` / `advice`（M3）
//! 与 M4 的越权拒绝外信封（无 `--yes` 的 apply → `action=refused_needs_confirmation`）。
//!
//! 夹具（articles 根 + 独立 vault）落在 tempdir，HOME 隔离到 tempdir，
//! vault 用 `MOONPUB_KNOWLEDGE_VAULT` 指定。真实 SF_DATALESS 文件在非 root /
//! 跨平台条件下造不出来，`skipped_dataless > 0` 的计数由
//! `src/knowledge/archive.rs` 与 `src/knowledge/retention.rs` 的注入谓词单测覆盖，
//! 这里只锁字段存在且为 0。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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
            .env_remove("MOONPUB_FEEDBACK_PATH")
            .env_remove("MOONPUB_PUBLISH_LEDGER")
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

    fn retention(&self, args: &[&str]) -> Output {
        self.archives(args)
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

fn find_item<'a>(scan: &'a serde_json::Value, path: &str) -> &'a serde_json::Value {
    scan["items"]
        .as_array()
        .expect("items array")
        .iter()
        .find(|item| item["path"] == path)
        .unwrap_or_else(|| panic!("missing item {path} in {scan}"))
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

    // 缺 --yes：非零、零写（vault 不创建），输出与成功同 schema 的拒绝外信封
    let refused = json_failure(&sandbox.archives(&["archive", "apply", "--plan", plan_path]));
    assert_eq!(refused["schema"], "archive-result/v1", "{refused}");
    assert_eq!(refused["version"], "1", "{refused}");
    assert_eq!(refused["action"], "refused_needs_confirmation", "{refused}");
    assert_eq!(refused["requires_confirmation"], true);
    assert_eq!(refused["redacted"], true);
    assert_eq!(refused["confirmed"], 0, "{refused}");
    assert_eq!(refused["conflicts"], 0, "{refused}");
    let refusal_next = refused["next_command"].as_str().expect("next_command");
    assert!(refusal_next.contains(plan_path), "{refusal_next}");
    assert!(refusal_next.contains("--yes"), "{refusal_next}");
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

#[test]
fn retention_scan_classifies_and_apply_deletes_only_confirmed_discard() {
    let sandbox = sandbox();
    let html = sandbox.write("output/x.html", "<h1>x</h1>");
    sandbox.write("Inbox/note.md", "# note\n");
    sandbox.write("writing/operations/2026-12-22.md", "# operation\n");
    sandbox.write(".env", "DEMO=1\n");
    sandbox.write("src/main.rs", "fn main() {}\n");

    let scan = json_ok(&sandbox.retention(&["retention", "scan"]));
    assert_eq!(scan["schema"], "retention-report/v1");
    assert_eq!(scan["version"], "1");
    assert_eq!(scan["action"], "planned");
    assert_eq!(scan["requires_confirmation"], true);
    assert_eq!(scan["redacted"], true);
    assert_eq!(scan["skipped_dataless"], 0);
    assert_eq!(
        scan["root"],
        fs::canonicalize(&sandbox.root)
            .expect("canonical root")
            .display()
            .to_string()
    );
    assert_eq!(
        scan["totals"],
        serde_json::json!({"git": 1, "obsidian": 2, "discard": 1, "manual": 1}),
        "{scan}"
    );
    assert_eq!(scan["total_items"], 5, "{scan}");
    assert_eq!(scan["truncated_items"], 0);
    let html_size = fs::metadata(&html).expect("html meta").len();
    assert_eq!(scan["reclaimable_bytes"], html_size);
    assert_eq!(scan["credential_hints"], serde_json::json!([".env"]));
    assert_eq!(scan["seal"].as_str().map(str::len), Some(64));

    let discard = find_item(&scan, "output/x.html");
    assert_eq!(discard["kind"], "derived");
    assert_eq!(discard["tier"], "discard");
    assert!(discard.get("reason").is_none(), "{scan}");
    assert_eq!(discard["basis"], "derived.output");
    for kept in ["Inbox/note.md", "writing/operations/2026-12-22.md"] {
        let item = find_item(&scan, kept);
        assert_eq!(item["kind"], "source");
        assert_eq!(item["tier"], "obsidian");
        assert_eq!(item["reason"], "only-copy");
        assert_eq!(item["basis"], "source.authored");
    }
    let source = find_item(&scan, "src/main.rs");
    assert_eq!(source["tier"], "git");
    assert_eq!(source["reason"], "only-copy");
    assert_eq!(source["basis"], "source.project");
    let credential = find_item(&scan, ".env");
    assert_eq!(credential["tier"], "manual");
    assert_eq!(credential["basis"], "runtime.credential");

    let report_path = scan["report_path"]
        .as_str()
        .expect("report_path")
        .to_owned();
    assert!(Path::new(&report_path).is_file());
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&report_path).expect("read report"))
            .expect("report json");
    assert_eq!(report["seal"], scan["seal"]);
    let next_command = scan["next_command"].as_str().expect("next_command");
    assert!(next_command.contains(&report_path), "{next_command}");
    assert!(next_command.contains("--yes"), "{next_command}");

    // 缺 --yes：非零、零写，输出与成功同 schema 的拒绝外信封
    let reports_before = list_files(&sandbox.root.join(".moonpub")).len();
    let refused =
        json_failure(&sandbox.retention(&["retention", "apply", "--report", &report_path]));
    assert_eq!(refused["schema"], "retention-result/v1", "{refused}");
    assert_eq!(refused["version"], "1", "{refused}");
    assert_eq!(refused["action"], "refused_needs_confirmation", "{refused}");
    assert_eq!(refused["requires_confirmation"], true);
    assert_eq!(refused["redacted"], true);
    assert_eq!(refused["deleted"], 0, "{refused}");
    assert_eq!(refused["reclaimed_bytes"], 0, "{refused}");
    let refusal_next = refused["next_command"].as_str().expect("next_command");
    assert!(refusal_next.contains(&report_path), "{refusal_next}");
    assert!(refusal_next.contains("--yes"), "{refusal_next}");
    assert_eq!(
        list_files(&sandbox.root.join(".moonpub")).len(),
        reports_before,
        "缺 --yes 不得新增任何文件"
    );
    assert!(html.is_file(), "缺 --yes 不得删除任何文件");

    // 带 --yes：只删超期且无引用的丢弃档
    let applied =
        json_ok(&sandbox.retention(&["retention", "apply", "--report", &report_path, "--yes"]));
    assert_eq!(applied["schema"], "retention-result/v1");
    assert_eq!(applied["version"], "1");
    assert_eq!(applied["action"], "applied");
    assert_eq!(applied["deleted"], 1, "{applied}");
    assert_eq!(applied["reclaimed_bytes"], html_size);
    assert_eq!(applied["skipped_dataless"], 0);
    assert_eq!(applied["skipped_not_due"], 0);
    assert_eq!(applied["skipped_missing"], 0);
    assert_eq!(applied["skipped_not_regular"], 0);
    assert_eq!(applied["redacted"], true);
    assert!(!html.exists(), "output/x.html 应被删除");
    for kept in [
        "Inbox/note.md",
        "writing/operations/2026-12-22.md",
        "src/main.rs",
        ".env",
    ] {
        assert!(sandbox.root.join(kept).is_file(), "{kept} 不得被删");
    }

    // 同一报告重复 apply：已删项计 skipped_missing，其余不动
    let again =
        json_ok(&sandbox.retention(&["retention", "apply", "--report", &report_path, "--yes"]));
    assert_eq!(again["deleted"], 0, "{again}");
    assert_eq!(again["reclaimed_bytes"], 0);
    assert_eq!(again["skipped_missing"], 1);
    assert_eq!(again["skipped_not_due"], 0);
}

#[test]
fn retention_scan_degrades_to_manual_when_publish_ledger_is_legacy() {
    let sandbox = sandbox();
    let html = sandbox.write("output/legacy.html", "<h1>legacy</h1>");
    let published = sandbox.write("output/post-1.html", "<h1>1</h1>");
    sandbox.write(
        ".moonpub/publish-ledger.json",
        r#"{"entries":[{"slug":"post-1","platform":"wechat","execution":"published","detail":"published","at":1}]}"#,
    );

    let scan = json_ok(&sandbox.retention(&["retention", "scan"]));
    assert_eq!(scan["schema"], "retention-report/v1");
    assert_eq!(scan["action"], "planned");
    assert_eq!(scan["totals"]["discard"], 0, "{scan}");
    assert_eq!(scan["reclaimable_bytes"], 0, "{scan}");
    let warning = scan["ledger_warning"]
        .as_str()
        .expect("legacy ledger warning");
    assert!(warning.contains("旧格式"), "{warning}");

    let degraded = find_item(&scan, "output/legacy.html");
    assert_eq!(degraded["tier"], "manual", "{scan}");
    assert_eq!(degraded["basis"], "manual.ledger-untrusted", "{scan}");
    assert!(degraded.get("reason").is_none(), "{scan}");
    let protected = find_item(&scan, "output/post-1.html");
    assert_eq!(protected["tier"], "obsidian", "{scan}");
    assert_eq!(protected["reason"], "published", "{scan}");

    let report_path = scan["report_path"]
        .as_str()
        .expect("report_path")
        .to_owned();
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&report_path).expect("read report"))
            .expect("report json");
    assert_eq!(report["ledger_warning"], warning);

    let applied =
        json_ok(&sandbox.retention(&["retention", "apply", "--report", &report_path, "--yes"]));
    assert_eq!(applied["action"], "applied", "{applied}");
    assert_eq!(applied["deleted"], 0, "{applied}");
    assert!(html.is_file(), "降级报告不得删除任何文件");
    assert!(published.is_file());
}

#[test]
fn retention_refuses_when_a_discard_item_is_referenced_since_scan() {
    let sandbox = sandbox();
    let linked = sandbox.write("output/linked.html", "<h1>linked</h1>");
    let scan = json_ok(&sandbox.retention(&["retention", "scan"]));
    let report_path = scan["report_path"]
        .as_str()
        .expect("report_path")
        .to_owned();
    sandbox.write(
        "Inbox/ref.md",
        "---\nlinks: [\"output/linked.html\"]\n---\n\nref\n",
    );

    let refused = json_failure(&sandbox.retention(&[
        "retention",
        "apply",
        "--report",
        &report_path,
        "--yes",
    ]));
    assert_eq!(refused["schema_version"], "error/v1", "{refused}");
    assert_eq!(refused["error"]["code"], "build_failed", "{refused}");
    assert!(linked.is_file(), "被引用的待删项不得被删");
}

#[test]
fn retention_apply_refuses_tampered_report_and_keeps_files() {
    let sandbox = sandbox();
    let html = sandbox.write("output/y.html", "<h1>y</h1>");
    let scan = json_ok(&sandbox.retention(&["retention", "scan"]));
    let report_path = PathBuf::from(scan["report_path"].as_str().expect("report_path"));
    let raw = fs::read_to_string(&report_path).expect("read report");
    let tampered = raw.replacen("derived.output", "derived.outputT", 1);
    assert_ne!(raw, tampered);
    fs::write(&report_path, tampered).expect("tamper report");

    let refused = json_failure(&sandbox.retention(&[
        "retention",
        "apply",
        "--report",
        report_path.to_str().expect("report path"),
        "--yes",
    ]));
    assert_eq!(refused["error"]["code"], "build_failed", "{refused}");
    assert!(html.is_file(), "验签失败不得删除任何文件");
}

#[test]
fn hermes_without_tty_and_minimal_path_is_refused_and_executes_only_after_yes() {
    let sandbox = sandbox();
    let html = sandbox.write("output/agent.html", "<h1>agent</h1>");
    sandbox.write("Inbox/note.md", "# note\n");

    let scan = json_ok(&sandbox.retention(&["retention", "scan"]));
    let report_path = scan["report_path"]
        .as_str()
        .expect("report_path")
        .to_owned();
    let root = sandbox.root.display().to_string();

    // Hermes 场景：子进程无 TTY（stdin=null、TERM=dumb）、精简 PATH、未带 --yes
    let mut command = Command::new(env!("CARGO_BIN_EXE_moonpub"));
    command
        .args([
            "--json",
            "--articles",
            root.as_str(),
            "retention",
            "apply",
            "--report",
            report_path.as_str(),
        ])
        .current_dir(&sandbox.root)
        .env("HOME", sandbox.root.join("home"))
        .env("MOONPUB_KNOWLEDGE_VAULT", &sandbox.vault)
        .env("PATH", "/usr/bin:/bin")
        .env("TERM", "dumb")
        .stdin(Stdio::null())
        .env_remove("MOONPUB_KNOWLEDGE_MAP")
        .env_remove("MOONPUB_FEEDBACK_PATH")
        .env_remove("MOONPUB_PUBLISH_LEDGER")
        .env_remove("WECHAT_APPID")
        .env_remove("WECHAT_SECRET");
    let refused_output = command.output().expect("run moonpub binary");
    assert_eq!(
        refused_output.status.code(),
        Some(2),
        "退出码复用 protocol::error_exit_code（missing_value → 2）"
    );
    let refused = json_failure(&refused_output);
    assert_eq!(refused["schema"], "retention-result/v1", "{refused}");
    assert_eq!(refused["action"], "refused_needs_confirmation", "{refused}");
    assert_eq!(refused["requires_confirmation"], true);
    assert_eq!(refused["redacted"], true);
    assert_eq!(refused["deleted"], 0, "{refused}");
    assert!(html.is_file(), "越权拦截必须零写（不得删除文件）");
    let next_command = refused["next_command"].as_str().expect("next_command");
    assert!(next_command.contains(&report_path), "{next_command}");
    assert!(next_command.contains("--yes"), "{next_command}");

    // 人类确认后（--yes）仍按计划执行
    let applied =
        json_ok(&sandbox.retention(&["retention", "apply", "--report", &report_path, "--yes"]));
    assert_eq!(applied["action"], "applied", "{applied}");
    assert_eq!(applied["deleted"], 1, "{applied}");
    assert!(!html.exists(), "带 --yes 应删除超期丢弃项");
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// 手写旧格式（无审计链）台账：`Ledger::load` 会读入并给出 legacy 警告。
fn ledger_json(entries: &[(&str, &str, i64)]) -> String {
    let entries = entries
        .iter()
        .map(|(slug, platform, at)| {
            format!(
                "{{\"slug\":\"{slug}\",\"platform\":\"{platform}\",\"execution\":\"published\",\"detail\":\"published\",\"at\":{at}}}"
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{{\"entries\":[{entries}]}}")
}

#[test]
fn loop_status_reports_published_without_feedback_and_skips_feedback_without_publish() {
    let sandbox = sandbox();
    let now = now_secs();
    sandbox.write("Inbox/idea.md", "# idea\n");
    sandbox.write(
        ".moonpub/publish-ledger.json",
        &ledger_json(&[("gap", "wechat", now - 100)]),
    );
    sandbox.write(
        ".moonpub/feedback.jsonl",
        &format!(
            "{{\"slug\":\"has\",\"title\":\"has\",\"platform\":\"xhs\",\"views\":100,\"likes\":5,\"recorded_at\":{}}}\n\
             {{\"slug\":\"orphan\",\"title\":\"orphan\",\"platform\":\"bili\",\"views\":10,\"likes\":1,\"recorded_at\":{}}}\n",
            now - 40,
            now - 30
        ),
    );

    let status = json_ok(&sandbox.archives(&["loop", "status"]));
    assert_eq!(status["schema"], "loop/v1");
    assert_eq!(status["version"], "1");
    assert_eq!(status["action"], "reported");
    assert_eq!(status["redacted"], true);
    assert_eq!(status["total_breaks"], 1, "{status}");
    assert_eq!(status["truncated"], false);
    let breaks = status["breaks"].as_array().expect("breaks array");
    assert_eq!(breaks.len(), 1, "{status}");
    assert_eq!(breaks[0]["kind"], "published_without_feedback");
    assert_eq!(breaks[0]["slug"], "gap");
    assert_eq!(breaks[0]["platform"], "wechat");
    assert_eq!(breaks[0]["observed_at"], (now - 100) as u64);
    assert!(
        status["ledger_warning"]
            .as_str()
            .is_some_and(|warning| warning.contains("旧格式")),
        "legacy 台账警告必须透传：{status}"
    );
    let stages = status["stages"].as_array().expect("stages array");
    let ids: Vec<&str> = stages
        .iter()
        .filter_map(|stage| stage["stage"].as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "input", "output", "archive", "review", "optimize", "refactor"
        ],
        "{status}"
    );
    assert_eq!(stages[0]["broken"], false, "Inbox 有文件，输入不断链");
    assert_eq!(stages[1]["broken"], false, "台账有已发布，输出不断链");
    assert_eq!(stages[2]["broken"], true, "没有归档清单，存档断链");
    assert_eq!(stages[3]["broken"], false, "有反馈快照，总结经验不断链");
}

#[test]
fn loop_review_dry_run_writes_nothing_and_write_marks_observed_at_and_missing() {
    let sandbox = sandbox();
    let now = now_secs();
    sandbox.write(
        ".moonpub/publish-ledger.json",
        &ledger_json(&[("partial", "wechat", now - 50), ("gap", "wechat", now - 40)]),
    );
    sandbox.write(
        ".moonpub/feedback.jsonl",
        &format!(
            "{{\"slug\":\"partial\",\"title\":\"partial\",\"platform\":\"wechat\",\"views\":50,\"recorded_at\":{}}}\n",
            now - 30
        ),
    );

    let dry = json_ok(&sandbox.archives(&["loop", "review", "--window", "7d"]));
    assert_eq!(dry["schema"], "loop-review/v1");
    assert_eq!(dry["version"], "1");
    assert_eq!(dry["action"], "planned");
    assert_eq!(dry["window"], "7d");
    assert_eq!(dry["write"], false);
    assert_eq!(dry["requires_confirmation"], true);
    assert_eq!(dry["redacted"], true);
    let path = dry["path"].as_str().expect("path");
    assert!(path.contains("vault"), "复盘必须落到 vault：{path}");
    assert!(
        path.ends_with("30-INDEX/reviews/loop-review-7d.md"),
        "{path}"
    );
    assert!(!sandbox.vault.exists(), "dry-run 不得写 vault");
    let records = dry["records"].as_array().expect("records array");
    let partial = records
        .iter()
        .find(|record| record["slug"] == "partial")
        .expect("partial record");
    assert_eq!(partial["observed_at"], (now - 30) as u64);
    let missing = partial["missing"].as_array().expect("missing array");
    assert!(missing.iter().any(|name| name == "likes"), "{partial}");
    assert!(
        !missing.iter().any(|name| name == "views"),
        "views 有值不得标 missing：{partial}"
    );
    let gap = records
        .iter()
        .find(|record| record["slug"] == "gap")
        .expect("gap record");
    assert_eq!(gap["missing"], serde_json::json!(["feedback"]));
    assert_eq!(gap["observed_at"], (now - 40) as u64);

    let written = json_ok(&sandbox.archives(&["loop", "review", "--window", "7d", "--write"]));
    assert_eq!(written["action"], "written", "{written}");
    assert_eq!(written["write"], true);
    assert_eq!(written["requires_confirmation"], false);
    let body = fs::read_to_string(path).expect("review markdown");
    assert!(body.contains("category: 复盘"), "{body}");
    assert!(body.contains("source: loop-review"), "{body}");
    assert!(body.contains("observed_at"), "{body}");
    assert!(body.contains("| partial | wechat |"), "{body}");
    assert!(body.contains("likes"), "{body}");
    assert!(body.contains("| feedback |"), "{body}");
}

#[test]
fn loop_advice_grades_suggested_and_watch_with_evidence_threshold() {
    let sandbox = sandbox();
    let empty = json_ok(&sandbox.archives(&["loop", "advice"]));
    assert_eq!(empty["schema"], "loop-advice/v1");
    assert_eq!(empty["version"], "1");
    assert_eq!(empty["action"], "reported");
    assert_eq!(empty["redacted"], true);
    let candidates = empty["candidates"].as_array().expect("candidates array");
    assert_eq!(candidates.len(), 1, "{empty}");
    assert_eq!(candidates[0]["id"], "refactor-sample");
    assert_eq!(candidates[0]["status"], "watch");
    assert_eq!(candidates[0]["missing_evidence"], true);
    assert_eq!(candidates[0]["evidence"], serde_json::json!([]));

    let now = now_secs();
    sandbox.write(
        ".moonpub/publish-ledger.json",
        &ledger_json(&[("gap", "wechat", now - 100)]),
    );
    let lessons = sandbox.vault.join("30-INDEX/lessons");
    fs::create_dir_all(&lessons).expect("create lessons dir");
    fs::write(
        lessons.join("only-words.md"),
        "# 教训\n\n只有文字，没有机制。\n",
    )
    .expect("write lesson");
    fs::write(
        lessons.join("guarded.md"),
        "# 教训\n\n守卫：tests/knowledge_contract.rs 钉住。\n",
    )
    .expect("write guarded lesson");

    let advice = json_ok(&sandbox.archives(&["loop", "advice"]));
    let candidates = advice["candidates"].as_array().expect("candidates array");
    let gap = candidates
        .iter()
        .find(|candidate| candidate["id"] == "feedback-gap")
        .expect("feedback-gap candidate");
    assert_eq!(gap["status"], "suggested", "{gap}");
    assert_eq!(gap["missing_evidence"], false);
    assert_eq!(gap["evidence"], serde_json::json!(["ledger:gap:wechat"]));
    let lesson = candidates
        .iter()
        .find(|candidate| candidate["id"] == "lesson-guard")
        .expect("lesson-guard candidate");
    assert_eq!(lesson["status"], "suggested", "{lesson}");
    assert_eq!(lesson["missing_evidence"], false);
    assert_eq!(
        lesson["evidence"],
        serde_json::json!(["30-INDEX/lessons/only-words.md"]),
        "有守卫机制的教训不得进入建议证据：{lesson}"
    );
}
