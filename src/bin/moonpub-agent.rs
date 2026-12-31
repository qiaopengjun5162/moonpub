//! MoonPub Agent 文件收件箱 —— 云端 Agent 与 Mac 本地 MoonPub 的最小权限执行桥。
//!
//! 设计见 `docs/DEV_PUBLISH_TOPOLOGY_ZH.md` 与 `docs/sdd/agent-inbox/spec.md`：
//! Agent 只往收件箱写任务 JSON，本机 `moonpub-agent watch` 原子领取、按白名单
//! 拼 argv 调用本地 `moonpub`、写回回执。没有任意 shell，凭据不出本地，
//! `publish-execute` 必须带用户确认记录，缺失硬拒。
//!
//! 子命令：
//!   moonpub-agent process --inbox <dir> [--articles <dir>] [--moonpub-bin <path>]
//!   moonpub-agent watch --inbox <dir> [--articles <dir>] [--interval-secs <n>]
//!   moonpub-agent sync --repo <dir> [--no-install]
//!   moonpub-agent install-launchd --inbox <dir> --articles <dir> --repo <dir>
//!
//! 与 `moonpub-mcp` 同风格：自包含，只依赖 serde / serde_json。

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::json;

const TASK_SCHEMA: &str = "moonpub-agent-task/v1";
const RECEIPT_SCHEMA: &str = "moonpub-agent-receipt/v1";
const PLATFORMS: &[&str] = &[
    "wechat", "xhs", "douyin", "kuaishou", "bili", "channels", "youtube", "twitter", "zola",
];
const OUTPUT_LIMIT: usize = 8000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmation {
    confirmed_by_user: bool,
    confirmed_at: u64,
    quote_sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    schema: String,
    id: String,
    created_at: u64,
    expires_at: u64,
    action: String,
    #[serde(default)]
    article: Option<String>,
    #[serde(default)]
    platforms: Vec<String>,
    #[serde(default)]
    ai_generated: bool,
    #[serde(default)]
    confirmation: Option<Confirmation>,
    #[serde(default)]
    requested_by: Option<String>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !id.starts_with('.')
}

/// 文章路径约束：相对路径、位于 articles 根内、禁止 `..` 与绝对路径。
fn confined_article(articles: &Path, article: &str) -> Result<PathBuf, String> {
    let rel = Path::new(article);
    if rel.is_absolute() {
        return Err(format!("article must be relative: {article}"));
    }
    for part in rel.components() {
        match part {
            Component::Normal(_) => {}
            _ => return Err(format!("article path escapes articles root: {article}")),
        }
    }
    if article.is_empty() {
        return Err("article is empty".to_string());
    }
    Ok(articles.join(rel))
}

fn validate(task: &Task, now: u64) -> Result<(), String> {
    if task.schema != TASK_SCHEMA {
        return Err(format!("unknown schema: {}", task.schema));
    }
    if !valid_id(&task.id) {
        return Err(format!("invalid task id: {}", task.id));
    }
    if task.expires_at <= now {
        return Err("task expired".to_string());
    }
    if task.created_at > task.expires_at {
        return Err("created_at after expires_at".to_string());
    }
    for platform in &task.platforms {
        if !PLATFORMS.contains(&platform.as_str()) {
            return Err(format!("unknown platform: {platform}"));
        }
    }
    match task.action.as_str() {
        "health" => Ok(()),
        "preflight" | "feedback-brief" | "publish-dry-run" => {
            if task.article.is_none() {
                return Err(format!("{} requires article", task.action));
            }
            Ok(())
        }
        "publish-execute" => {
            if task.article.is_none() {
                return Err("publish-execute requires article".to_string());
            }
            let confirmation = task
                .confirmation
                .as_ref()
                .ok_or("publish-execute requires user confirmation record")?;
            if !confirmation.confirmed_by_user {
                return Err("publish-execute not confirmed by user".to_string());
            }
            if confirmation.quote_sha256.len() != 64
                || !confirmation
                    .quote_sha256
                    .chars()
                    .all(|c| c.is_ascii_hexdigit())
            {
                return Err("confirmation quote_sha256 must be 64 hex chars".to_string());
            }
            if confirmation.confirmed_at > now || confirmation.confirmed_at < task.created_at {
                return Err("confirmation time out of range".to_string());
            }
            Ok(())
        }
        other => Err(format!("unknown action: {other}")),
    }
}

/// 白名单动作到 moonpub argv 的映射。dry-run 永不带 `--execute`。
fn argv_for(task: &Task, articles: &Path) -> Result<Vec<String>, String> {
    let article_path = match &task.article {
        Some(article) => Some(
            confined_article(articles, article)?
                .to_string_lossy()
                .into_owned(),
        ),
        None => None,
    };
    let platforms = task.platforms.join(",");
    let argv = match task.action.as_str() {
        "health" => vec![
            "--json".into(),
            "health".into(),
            articles.to_string_lossy().into_owned(),
        ],
        "preflight" => vec!["--json".into(), "preflight".into(), article_path.unwrap()],
        "feedback-brief" => {
            let mut argv = vec![
                "--json".into(),
                "feedback".into(),
                "brief".into(),
                article_path.unwrap(),
            ];
            if task.platforms.len() == 1 {
                argv.push("--platform".into());
                argv.push(task.platforms[0].clone());
            }
            argv
        }
        "publish-dry-run" => {
            let mut argv = vec![
                "--json".into(),
                "publish-all".into(),
                article_path.unwrap(),
                "--explain".into(),
            ];
            if !platforms.is_empty() {
                argv.push("--platforms".into());
                argv.push(platforms);
            }
            argv
        }
        "publish-execute" => {
            let mut argv = vec!["--json".into(), "publish-all".into(), article_path.unwrap()];
            if !platforms.is_empty() {
                argv.push("--platforms".into());
                argv.push(platforms);
            }
            argv.push("--execute".into());
            argv
        }
        other => return Err(format!("unknown action: {other}")),
    };
    Ok(argv)
}

fn truncate(text: &str) -> String {
    if text.len() <= OUTPUT_LIMIT {
        return text.to_string();
    }
    let mut end = OUTPUT_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…[truncated]", &text[..end])
}

struct Receipt {
    status: &'static str,
    argv: Vec<String>,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    error: Option<String>,
}

fn write_receipt(inbox: &Path, task: &Task, receipt: &Receipt) -> std::io::Result<PathBuf> {
    let dir = inbox.join(if receipt.status == "done" {
        "done"
    } else {
        "failed"
    });
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.receipt.json", task.id));
    let body = json!({
        "schema": RECEIPT_SCHEMA,
        "id": task.id,
        "action": task.action,
        "status": receipt.status,
        "argv": receipt.argv,
        "exit_code": receipt.exit_code,
        "stdout": truncate(&receipt.stdout),
        "stderr": truncate(&receipt.stderr),
        "error": receipt.error,
        "ai_generated": task.ai_generated,
        "requested_by": task.requested_by,
        "finished_at": now_unix(),
    });
    fs::write(&path, serde_json::to_string_pretty(&body).unwrap())?;
    Ok(path)
}

fn receipt_exists(inbox: &Path, id: &str) -> bool {
    ["done", "failed"]
        .iter()
        .any(|dir| inbox.join(dir).join(format!("{id}.receipt.json")).exists())
}

/// 处理一个已领取的任务文件，返回回执状态。
fn run_task(
    inbox: &Path,
    articles: &Path,
    moonpub_bin: &str,
    task: &Task,
    now: u64,
) -> &'static str {
    if receipt_exists(inbox, &task.id) {
        let receipt = Receipt {
            status: "failed",
            argv: vec![],
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            error: Some("duplicate task id: receipt already exists".into()),
        };
        // 不覆盖已有回执，只报告拒绝。
        let _ = receipt;
        return "duplicate";
    }
    let rejected = |error: String| {
        let receipt = Receipt {
            status: "failed",
            argv: vec![],
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            error: Some(error),
        };
        let _ = write_receipt(inbox, task, &receipt);
        "failed"
    };
    if let Err(error) = validate(task, now) {
        return rejected(error);
    }
    let argv = match argv_for(task, articles) {
        Ok(argv) => argv,
        Err(error) => return rejected(error),
    };
    match Command::new(moonpub_bin).args(&argv).output() {
        Ok(output) => {
            let ok = output.status.success();
            let receipt = Receipt {
                status: if ok { "done" } else { "failed" },
                argv,
                exit_code: output.status.code(),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                error: None,
            };
            let _ = write_receipt(inbox, task, &receipt);
            receipt.status
        }
        Err(error) => rejected(format!("cannot run {moonpub_bin}: {error}")),
    }
}

/// 扫描 pending，原子领取并逐个处理，返回处理计数。
fn process_inbox(inbox: &Path, articles: &Path, moonpub_bin: &str) -> usize {
    let pending = inbox.join("pending");
    let processing = inbox.join("processing");
    if fs::create_dir_all(&pending).is_err() || fs::create_dir_all(&processing).is_err() {
        return 0;
    }
    let mut entries: Vec<PathBuf> = match fs::read_dir(&pending) {
        Ok(read) => read
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(".task.json"))
            })
            .collect(),
        Err(_) => return 0,
    };
    entries.sort();
    let mut handled = 0;
    for path in entries {
        let claimed = processing.join(path.file_name().unwrap());
        if fs::rename(&path, &claimed).is_err() {
            continue; // 已被别的进程领取
        }
        handled += 1;
        let parsed: Result<Task, String> = fs::read_to_string(&claimed)
            .map_err(|e| e.to_string())
            .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()));
        match parsed {
            Ok(task) => {
                run_task(inbox, articles, moonpub_bin, &task, now_unix());
            }
            Err(error) => {
                let fallback = Task {
                    schema: TASK_SCHEMA.into(),
                    id: claimed
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("invalid")
                        .trim_end_matches(".task")
                        .to_string(),
                    created_at: 0,
                    expires_at: u64::MAX,
                    action: "invalid".into(),
                    article: None,
                    platforms: vec![],
                    ai_generated: false,
                    confirmation: None,
                    requested_by: None,
                };
                if valid_id(&fallback.id) && !receipt_exists(inbox, &fallback.id) {
                    let receipt = Receipt {
                        status: "failed",
                        argv: vec![],
                        exit_code: None,
                        stdout: String::new(),
                        stderr: String::new(),
                        error: Some(format!("invalid task json: {error}")),
                    };
                    let _ = write_receipt(inbox, &fallback, &receipt);
                }
            }
        }
        let _ = fs::remove_file(&claimed);
    }
    handled
}

/// sync 前置判定：纯函数，便于测试。脏工作区一律拒绝。
fn sync_plan(porcelain: &str) -> Result<Vec<Vec<String>>, String> {
    if !porcelain.trim().is_empty() {
        return Err("working tree dirty: refuse to sync, local changes preserved".into());
    }
    Ok(vec![
        vec!["fetch".into(), "origin".into(), "main".into()],
        vec!["merge".into(), "--ff-only".into(), "origin/main".into()],
    ])
}

fn run_in(dir: &Path, program: &str, args: &[String]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(format!(
            "{program} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn sync_repo(repo: &Path, install: bool) -> Result<String, String> {
    if !repo.join(".git").exists() {
        return Err(format!("not a git repo: {}", repo.display()));
    }
    let porcelain = run_in(repo, "git", &["status".into(), "--porcelain".into()])?;
    for step in sync_plan(&porcelain)? {
        run_in(repo, "git", &step)?;
    }
    let head = run_in(
        repo,
        "git",
        &["rev-parse".into(), "--short".into(), "HEAD".into()],
    )?;
    if install {
        run_in(
            repo,
            "cargo",
            &[
                "install".into(),
                "--path".into(),
                ".".into(),
                "--locked".into(),
            ],
        )?;
    }
    Ok(format!("synced to {}", head.trim()))
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// 解析本地 `moonpub` 可执行文件：显式 `--moonpub-bin` 优先；否则找当前二进制旁
/// 的 `moonpub`（`cargo install` 把两个 bin 装在同一目录，launchd 的 PATH 只有
/// `/usr/bin:/bin:/usr/sbin:/sbin`，裸 `moonpub` 必然 ENOENT）。
fn resolve_moonpub_bin(flag: Option<String>) -> String {
    if let Some(path) = flag.filter(|p| !p.is_empty()) {
        return path;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("moonpub")))
        .filter(|sibling| sibling.is_file())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|| "moonpub".to_owned())
}

fn plist(label: &str, args: &[String], interval: Option<u64>, path_env: Option<&str>) -> String {
    let mut body = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
    );
    body.push_str(&format!(
        "  <key>Label</key>\n  <string>{}</string>\n  <key>ProgramArguments</key>\n  <array>\n",
        xml_escape(label)
    ));
    for arg in args {
        body.push_str(&format!("    <string>{}</string>\n", xml_escape(arg)));
    }
    body.push_str("  </array>\n  <key>RunAtLoad</key>\n  <true/>\n");
    if let Some(path) = path_env {
        body.push_str(&format!(
            "  <key>EnvironmentVariables</key>\n  <dict>\n    <key>PATH</key>\n    <string>{}</string>\n  </dict>\n",
            xml_escape(path)
        ));
    }
    match interval {
        Some(secs) => {
            body.push_str(&format!(
                "  <key>StartInterval</key>\n  <integer>{secs}</integer>\n"
            ));
        }
        None => body.push_str("  <key>KeepAlive</key>\n  <true/>\n"),
    }
    body.push_str("</dict>\n</plist>\n");
    body
}

fn install_launchd(
    inbox: &Path,
    articles: &Path,
    repo: &Path,
    moonpub_bin: &str,
) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_string_lossy().into_owned();
    let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
    let agents = PathBuf::from(&home).join("Library/LaunchAgents");
    fs::create_dir_all(&agents).map_err(|e| e.to_string())?;
    // launchd 只给 `/usr/bin:/bin:/usr/sbin:/sbin`；sync job 要调 cargo、watch job
    // 要调 moonpub，所以把用户工具目录写进 plist 的 PATH。
    let path_env = format!(
        "{home}/.cargo/bin:{home}/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
    );
    let jobs = [
        (
            "com.moonpub.agent",
            vec![
                exe.clone(),
                "watch".into(),
                "--inbox".into(),
                inbox.to_string_lossy().into_owned(),
                "--articles".into(),
                articles.to_string_lossy().into_owned(),
                "--moonpub-bin".into(),
                moonpub_bin.to_owned(),
            ],
            None,
        ),
        (
            "com.moonpub.sync",
            vec![
                exe,
                "sync".into(),
                "--repo".into(),
                repo.to_string_lossy().into_owned(),
            ],
            Some(3600),
        ),
    ];
    let mut installed = Vec::new();
    for (label, args, interval) in jobs {
        let path = agents.join(format!("{label}.plist"));
        fs::write(&path, plist(label, &args, interval, Some(&path_env)))
            .map_err(|e| e.to_string())?;
        let _ = Command::new("launchctl")
            .args(["unload", &path.to_string_lossy()])
            .output();
        let output = Command::new("launchctl")
            .args(["load", &path.to_string_lossy()])
            .output()
            .map_err(|e| format!("launchctl load failed: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "launchctl load {label} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        installed.push(label.to_string());
    }
    Ok(format!("installed launchd jobs: {}", installed.join(", ")))
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
}

fn usage() -> &'static str {
    "usage: moonpub-agent <process|watch|sync|install-launchd> [--inbox <dir>] [--articles <dir>] [--repo <dir>] [--moonpub-bin <path>] [--interval-secs <n>] [--no-install]"
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first().cloned() else {
        eprintln!("{}", usage());
        std::process::exit(64);
    };
    let inbox = PathBuf::from(flag(&args, "--inbox").unwrap_or_default());
    let articles = PathBuf::from(flag(&args, "--articles").unwrap_or_default());
    let moonpub_bin = resolve_moonpub_bin(flag(&args, "--moonpub-bin"));
    let result: Result<String, String> = match command.as_str() {
        "process" => {
            if inbox.as_os_str().is_empty() {
                Err("--inbox required".into())
            } else {
                let handled = process_inbox(&inbox, &articles, &moonpub_bin);
                Ok(format!("handled {handled} task(s)"))
            }
        }
        "watch" => {
            if inbox.as_os_str().is_empty() {
                Err("--inbox required".into())
            } else {
                let interval: u64 = flag(&args, "--interval-secs")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(10);
                loop {
                    process_inbox(&inbox, &articles, &moonpub_bin);
                    std::thread::sleep(Duration::from_secs(interval.max(1)));
                }
            }
        }
        "sync" => match flag(&args, "--repo") {
            Some(repo) => sync_repo(Path::new(&repo), !args.iter().any(|a| a == "--no-install")),
            None => Err("--repo required".into()),
        },
        "install-launchd" => {
            let repo = flag(&args, "--repo").unwrap_or_default();
            if inbox.as_os_str().is_empty() || articles.as_os_str().is_empty() || repo.is_empty() {
                Err("--inbox, --articles and --repo required".into())
            } else {
                install_launchd(&inbox, &articles, Path::new(&repo), &moonpub_bin)
            }
        }
        _ => Err(usage().into()),
    };
    match result {
        Ok(message) => println!("{message}"),
        Err(error) => {
            eprintln!("moonpub-agent: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn task(action: &str) -> Task {
        Task {
            schema: TASK_SCHEMA.into(),
            id: "t-1".into(),
            created_at: 100,
            expires_at: 200,
            action: action.into(),
            article: Some("ready/a.md".into()),
            platforms: vec!["wechat".into()],
            ai_generated: true,
            confirmation: None,
            requested_by: Some("muse".into()),
        }
    }

    #[test]
    fn unknown_action_and_schema_are_rejected() {
        assert!(validate(&task("shell"), 150).is_err());
        let mut bad = task("preflight");
        bad.schema = "other/v9".into();
        assert!(validate(&bad, 150).is_err());
        assert!(validate(&task("preflight"), 250).is_err(), "expired");
    }

    #[test]
    fn execute_requires_user_confirmation() {
        assert!(validate(&task("publish-execute"), 150).is_err());
        let mut confirmed = task("publish-execute");
        confirmed.confirmation = Some(Confirmation {
            confirmed_by_user: true,
            confirmed_at: 140,
            quote_sha256: "a".repeat(64),
        });
        assert!(validate(&confirmed, 150).is_ok());
        let argv = argv_for(&confirmed, Path::new("/articles")).unwrap();
        assert!(argv.iter().any(|a| a == "--execute"));
    }

    #[test]
    fn dry_run_never_carries_execute() {
        let argv = argv_for(&task("publish-dry-run"), Path::new("/articles")).unwrap();
        assert!(!argv.iter().any(|a| a == "--execute"));
        assert!(argv.iter().any(|a| a == "publish-all"));
    }

    #[test]
    fn execute_never_carries_explain() {
        let mut confirmed = task("publish-execute");
        confirmed.confirmation = Some(Confirmation {
            confirmed_by_user: true,
            confirmed_at: 140,
            quote_sha256: "a".repeat(64),
        });
        let argv = argv_for(&confirmed, Path::new("/articles")).unwrap();
        assert!(argv.iter().any(|a| a == "--execute"));
        // publish-all 里 `--explain` 会先于 `--execute` 短路成只渲染计划，
        // 一旦同时传两个，确认后的发布任务会静默变成空转。
        assert!(
            !argv.iter().any(|a| a == "--explain"),
            "publish-execute must not pass --explain: {argv:?}"
        );
        let dry = argv_for(&task("publish-dry-run"), Path::new("/articles")).unwrap();
        assert!(dry.iter().any(|a| a == "--explain"));
    }

    #[test]
    fn path_escape_and_unknown_platform_are_rejected() {
        let mut escape = task("preflight");
        escape.article = Some("../secret.md".into());
        assert!(argv_for(&escape, Path::new("/articles")).is_err());
        escape.article = Some("/etc/passwd".into());
        assert!(argv_for(&escape, Path::new("/articles")).is_err());
        let mut platform = task("publish-dry-run");
        platform.platforms = vec!["evil;rm".into()];
        assert!(validate(&platform, 150).is_err());
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let text = r#"{"schema":"moonpub-agent-task/v1","id":"t","created_at":1,"expires_at":9,"action":"health","shell":"rm -rf /"}"#;
        assert!(serde_json::from_str::<Task>(text).is_err());
    }

    #[test]
    fn duplicate_id_is_not_reexecuted() {
        let dir = std::env::temp_dir().join(format!("moonpub-agent-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("done")).unwrap();
        fs::write(dir.join("done/t-1.receipt.json"), "{}").unwrap();
        let status = run_task(&dir, Path::new("/articles"), "false", &task("health"), 150);
        assert_eq!(status, "duplicate");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejected_task_writes_failed_receipt() {
        let dir =
            std::env::temp_dir().join(format!("moonpub-agent-test-rej-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let status = run_task(
            &dir,
            Path::new("/articles"),
            "false",
            &task("publish-execute"),
            150,
        );
        assert_eq!(status, "failed");
        let receipt: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("failed/t-1.receipt.json")).unwrap())
                .unwrap();
        assert_eq!(receipt["status"], "failed");
        assert!(receipt["error"].as_str().unwrap().contains("confirmation"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dirty_tree_refuses_sync() {
        assert!(sync_plan(" M src/main.rs\n").is_err());
        let plan = sync_plan("").unwrap();
        assert!(plan.iter().any(|step| step.contains(&"--ff-only".into())));
    }

    #[test]
    fn plist_carries_watch_command() {
        let body = plist(
            "com.moonpub.agent",
            &["/bin/moonpub-agent".into(), "watch".into()],
            None,
            Some("/Users/x/.cargo/bin:/usr/bin:/bin"),
        );
        assert!(body.contains("com.moonpub.agent"));
        assert!(body.contains("<string>watch</string>"));
        assert!(body.contains("KeepAlive"));
        assert!(body.contains("<key>EnvironmentVariables</key>"));
        assert!(
            body.contains("<string>/Users/x/.cargo/bin:/usr/bin:/bin</string>"),
            "plist 必须把用户工具目录写进 PATH，否则 launchd 下找不到 cargo/moonpub：{body}"
        );
    }

    #[test]
    fn explicit_moonpub_bin_wins_and_empty_flag_falls_back() {
        assert_eq!(
            resolve_moonpub_bin(Some("/custom/bin/moonpub".into())),
            "/custom/bin/moonpub"
        );
        assert!(!resolve_moonpub_bin(Some(String::new())).is_empty());
    }
}
