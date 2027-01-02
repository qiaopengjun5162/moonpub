//! `doctor` / `wechat-health` 诊断只读、通道矩阵与白名单视图的命令层契约。
//!
//! 覆盖 5.1–5.3 与 6.3 的对外口径：默认诊断不发微信 API、不启动浏览器、
//! 不创建配置目录；`wechat_channels` 与 `resolve_channel` / `COOKIE_AUTH_COMMANDS`
//! 同源；缺失/阻塞/损坏状态可区分且不编造 IP；`wechat-health` 默认只读本地会话文件，
//! 只有显式 `--headed` 才走既有浏览器探测；输出与状态不含凭据。

use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use moonpub::config::{COOKIE_AUTH_COMMANDS, Config, WECHAT_CHANNEL_COMMANDS, resolve_channel};
use moonpub::wechat_whitelist::{WHITELIST_STATE_FILE, WhitelistStateStore};

const EXPECTED_CHANNELS: &[&str] = &[
    "push",
    "ship",
    "delete-draft",
    "list-drafts",
    "update-draft",
    "wechat-image",
    "test-yulan",
    "publish-tupian",
];

/// 本地微信 API 桩：记录 `METHOD path`（去掉 query）并按队列回放响应。
struct RequestCounter {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    responses: Arc<Mutex<VecDeque<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RequestCounter {
    fn start() -> Self {
        Self::start_with(Vec::new())
    }

    fn start_with(responses: Vec<&str>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture");
        let port = listener.local_addr().expect("fixture addr").port();
        listener.set_nonblocking(true).expect("nonblocking");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let responses: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(
            responses.into_iter().map(str::to_owned).collect(),
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let reqs = Arc::clone(&requests);
        let queue = Arc::clone(&responses);
        let stop_flag = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            while !stop_flag.load(Ordering::Relaxed) && Instant::now() < deadline {
                match listener.accept() {
                    Ok((stream, _)) => {
                        record_one(stream, &reqs, &queue);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            requests,
            responses,
            stop,
            handle: Some(handle),
        }
    }

    fn base(&self) -> &str {
        &self.base
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("requests lock").clone()
    }

    fn remaining_responses(&self) -> usize {
        self.responses.lock().expect("responses lock").len()
    }
}

impl Drop for RequestCounter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn request_summary(first_line: &str) -> String {
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let path = target.split('?').next().unwrap_or(target);
    format!("{method} {path}")
}

fn record_one(
    mut stream: TcpStream,
    requests: &Arc<Mutex<Vec<String>>>,
    responses: &Arc<Mutex<VecDeque<String>>>,
) {
    // 从 nonblocking listener accept 的 socket 在 macOS 上会继承 O_NONBLOCK：
    // 刚 accept、请求字节还没到时 read 立刻 WouldBlock，旧写法 unwrap_or(0) 会把
    // 这次空读记成一条空请求（" "）并回默认响应，高负载并行全量里偶发假红。
    // 与 whitelist_runtime_contract / mock_wechat 的夹具一样显式切回阻塞。
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let mut text = String::new();
    for _ in 0..8 {
        let mut buf = [0u8; 2048];
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(read) => {
                text.push_str(&String::from_utf8_lossy(&buf[..read]));
                if text.contains('\n') {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let first_line = text.lines().next().unwrap_or("");
    requests
        .lock()
        .expect("requests lock")
        .push(request_summary(first_line));
    let body = responses
        .lock()
        .expect("responses lock")
        .pop_front()
        .unwrap_or_else(|| {
            r#"{"access_token":"TOK","expires_in":7200,"errcode":0,"errmsg":"ok"}"#.to_owned()
        });
    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn workspace(name: &str) -> PathBuf {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.keep();
    fs::create_dir_all(root.join("home")).expect("home dir");
    let _ = fs::write(root.join(".keep"), name);
    root
}

/// 一个「目录」当作可执行文件路径：它一定存在（chromiumoxide 的 `CHROME`
/// 只接受磁盘上存在的路径），但绝不能被 spawn 成进程，因此只要有浏览器启动
/// 尝试就必然失败。用它把「默认路径不启动浏览器」变成可证伪断言。
fn fake_chrome(root: &Path) -> String {
    let dir = root.join("fake-chrome");
    fs::create_dir_all(&dir).expect("fake chrome dir");
    dir.to_string_lossy().into_owned()
}

fn run_binary(cwd: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_moonpub"));
    command
        .args(args)
        .current_dir(cwd)
        .env_remove("WECHAT_APPID")
        .env_remove("WECHAT_SECRET")
        .env_remove("WECHAT_AUTH_METHOD")
        .env_remove("WECHAT_WHITELIST_POLICY")
        .env_remove("WECHAT_EXPECTED_EGRESS_IP")
        .env_remove("WECHAT_PREVIEW_TO")
        .env_remove("WECHAT_API_BASE")
        .env_remove("CHROME")
        .env_remove("CHROME_BIN")
        .env_remove("DEEPSEEK_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("AI_API_KEY")
        .env("HOME", cwd.join("home"))
        .stdin(Stdio::null());
    for (key, value) in extra_env {
        command.env(key, value);
    }
    command.output().expect("run moonpub")
}

fn run_ok_json(cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> serde_json::Value {
    let output = run_binary(cwd, args, env);
    assert!(
        output.status.success(),
        "args={args:?} stderr={} stdout={}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON ({err}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn run_ok_text(cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let output = run_binary(cwd, args, env);
    assert!(
        output.status.success(),
        "args={args:?} stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("stdout utf8")
}

fn state_path(cwd: &Path) -> PathBuf {
    cwd.join(".moonpub").join(WHITELIST_STATE_FILE)
}

fn write_session(root: &Path, content: &str) {
    let path = root.join("home/.config/moonpub/session.json");
    fs::create_dir_all(path.parent().expect("session parent")).expect("create config dir");
    fs::write(path, content).expect("write session");
}

fn line_with_prefix<'a>(text: &'a str, prefix: &str) -> &'a str {
    text.lines()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("no line starting with {prefix:?} in:\n{text}"))
}

// ── 5.3 只读与零网络/零浏览器 ────────────────────────────────────────────────

#[test]
fn doctor_and_wechat_health_make_zero_http_or_cdp_calls() {
    let root = workspace("zero-calls");
    let fixture = RequestCounter::start();
    let chrome = fake_chrome(&root);
    let env = [
        ("WECHAT_API_BASE", fixture.base()),
        ("CHROME", chrome.as_str()),
        ("WECHAT_APPID", "wx_appid"),
        ("WECHAT_SECRET", "appsecret-value"),
    ];

    let doctor = run_ok_json(&root, &["doctor", "--json"], &env);
    assert_eq!(doctor["command"], "doctor");
    assert_eq!(doctor["wechat_channels"].as_array().map(Vec::len), Some(8));
    let _ = run_ok_text(&root, &["doctor"], &env);

    let health = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(health["command"], "wechat-health");
    assert_eq!(health["schema_version"], "wechat-health/v1");
    assert_ne!(health["session_source"], "browser");
    assert!(matches!(
        health["status"].as_str(),
        Some("ready" | "needs_login" | "unknown")
    ));
    let health_text = run_ok_text(&root, &["wechat-health"], &env);
    assert!(health_text.contains("session_source: "), "{health_text}");

    // cookie 通道只是通道解析，不应在诊断时发起任何 API 调用。
    let cookie_env = [
        ("WECHAT_API_BASE", fixture.base()),
        ("CHROME", chrome.as_str()),
        ("WECHAT_AUTH_METHOD", "cookie"),
    ];
    let doctor_cookie = run_ok_json(&root, &["doctor", "--json"], &cookie_env);
    assert!(
        doctor_cookie["wechat_channels"]
            .as_array()
            .expect("channels")
            .iter()
            .all(|entry| entry["resolved_channel"] == "cookie")
    );
    let health_cookie = run_ok_json(&root, &["wechat-health", "--json"], &cookie_env);
    assert_ne!(health_cookie["session_source"], "browser");

    assert_eq!(
        fixture.requests(),
        Vec::<String>::new(),
        "doctor/wechat-health 默认不得发起任何 HTTP 请求"
    );
    assert!(
        !root.join(".moonpub").exists(),
        "只读诊断不得创建 .moonpub 状态目录"
    );
    assert!(
        !root.join("home/.config/moonpub").exists(),
        "默认 wechat-health 不得创建会话目录或启动浏览器"
    );
    fs::remove_dir_all(root).ok();
}

#[test]
fn doctor_whitelist_distinguishes_missing_blocked_success_and_corrupt_states() {
    let root = workspace("state-states");
    let env: [(&str, &str); 0] = [];

    let missing = run_ok_json(&root, &["doctor", "--json"], &env);
    let whitelist = &missing["whitelist"];
    assert_eq!(whitelist["schema_version"], "wechat-whitelist-state/v1");
    assert_eq!(whitelist["state_readable"], true);
    assert_eq!(whitelist["whitelist_blocked"], false);
    assert_eq!(
        whitelist["state_path"],
        format!(".moonpub/{WHITELIST_STATE_FILE}")
    );
    assert!(whitelist.get("current_ip").is_none());
    assert!(whitelist.get("unreadable_reason").is_none());
    let baseline_warnings = missing["warnings"].clone();

    let store = WhitelistStateStore::new(&root);
    store
        .record_block(Some("203.0.113.7"), 40164, "wechat-image", 1_000)
        .expect("seed blocked state");
    let blocked = run_ok_json(&root, &["doctor", "--json"], &env);
    let whitelist = &blocked["whitelist"];
    assert_eq!(whitelist["state_readable"], true);
    assert_eq!(whitelist["whitelist_blocked"], true);
    assert_eq!(whitelist["current_ip"], "203.0.113.7");
    assert_eq!(whitelist["last_errcode"], 40164);
    assert_eq!(whitelist["last_observed_at"], 1_000);
    assert_eq!(whitelist["last_command"], "wechat-image");
    assert_eq!(blocked["warnings"], baseline_warnings);

    // 真实成功只记成功时间并清阻塞，不得编造 IP。
    fs::remove_file(state_path(&root)).expect("remove state before success seed");
    store
        .record_success("push", 2_000)
        .expect("seed success state");
    let success = run_ok_json(&root, &["doctor", "--json"], &env);
    let whitelist = &success["whitelist"];
    assert_eq!(whitelist["state_readable"], true);
    assert_eq!(whitelist["whitelist_blocked"], false);
    assert_eq!(whitelist["last_success_at"], 2_000);
    assert_eq!(whitelist["last_command"], "push");
    assert!(whitelist.get("current_ip").is_none());
    assert!(whitelist.get("last_errcode").is_none());

    // 损坏状态：如实标注不可读、不编造 IP、也不把阻塞当解除。
    fs::write(state_path(&root), "{not-json").expect("corrupt state");
    let corrupt = run_ok_json(&root, &["doctor", "--json"], &env);
    let whitelist = &corrupt["whitelist"];
    assert_eq!(whitelist["state_readable"], false);
    assert_eq!(whitelist["whitelist_blocked"], true);
    assert!(whitelist.get("current_ip").is_none());
    assert!(
        whitelist["unreadable_reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty()),
        "unreadable state must explain why: {whitelist}"
    );
    assert_eq!(corrupt["warnings"], baseline_warnings);
    let text = run_ok_text(&root, &["doctor"], &env);
    assert!(text.contains("状态不可读"), "{text}");
    assert!(text.contains("不视为已解除"), "{text}");
    fs::remove_dir_all(root).ok();
}

#[test]
fn doctor_warnings_count_is_independent_of_state_file_and_whitelist_env() {
    let root = workspace("warnings-stable");
    let baseline = run_ok_json(
        &root,
        &["doctor", "--json"],
        &[("WECHAT_EXPECTED_EGRESS_IP", "203.0.113.9")],
    );
    let warnings = baseline["warnings"].clone();
    assert!(warnings.is_array());

    let store = WhitelistStateStore::new(&root);
    store
        .record_block(Some("198.51.100.4"), 40164, "push", 100)
        .expect("seed blocked");
    let blocked = run_ok_json(
        &root,
        &["doctor", "--json"],
        &[("WECHAT_EXPECTED_EGRESS_IP", "203.0.113.9")],
    );
    assert_eq!(blocked["warnings"], warnings);

    fs::write(state_path(&root), "broken").expect("corrupt state");
    let corrupt = run_ok_json(
        &root,
        &["doctor", "--json"],
        &[("WECHAT_EXPECTED_EGRESS_IP", "203.0.113.9")],
    );
    assert_eq!(corrupt["warnings"], warnings);

    for env in [
        vec![("WECHAT_AUTH_METHOD", "cookie")],
        vec![("WECHAT_WHITELIST_POLICY", "browser_assist")],
        vec![
            ("WECHAT_WHITELIST_POLICY", "browser_assist"),
            ("WECHAT_EXPECTED_EGRESS_IP", "203.0.113.9"),
        ],
    ] {
        let report = run_ok_json(&root, &["doctor", "--json"], &env);
        assert_eq!(
            report["warnings"], warnings,
            "env {:?} must not add warnings",
            env
        );
    }

    // 配置齐全且 Articles/ 存在时警告为空，损坏状态也不新增 warning。
    fs::write(root.join("moonpub.toml"), "[wechat]\nappid = \"wx123\"\n").expect("config");
    fs::create_dir_all(root.join("Articles")).expect("Articles dir");
    let clean = run_ok_json(&root, &["doctor", "--json"], &[]);
    assert_eq!(clean["config_status"], "found");
    assert_eq!(clean["warnings"].as_array().map(Vec::len), Some(0));
    assert_eq!(clean["whitelist"]["state_readable"], false);
    fs::remove_dir_all(root).ok();
}

// ── 5.1 通道矩阵 ──────────────────────────────────────────────────────────────

fn assert_channels_match_resolve(
    channels: &serde_json::Value,
    cfg: &Config,
    env_auth_method: Option<&str>,
) {
    let entries = channels.as_array().expect("wechat_channels array");
    assert_eq!(entries.len(), EXPECTED_CHANNELS.len());
    for (entry, command) in entries.iter().zip(EXPECTED_CHANNELS) {
        let expected = serde_json::to_value(resolve_channel(cfg, env_auth_method, command))
            .expect("serialize resolution");
        assert_eq!(entry, &expected, "channel entry for {command} drifted");
    }
}

#[test]
fn doctor_channel_matrix_matches_cookie_auth_commands() {
    let root = workspace("channels");
    assert_eq!(WECHAT_CHANNEL_COMMANDS, EXPECTED_CHANNELS);

    let default_cfg = Config::default();
    let default = run_ok_json(&root, &["doctor", "--json"], &[]);
    assert_channels_match_resolve(&default["wechat_channels"], &default_cfg, None);
    let entries = default["wechat_channels"].as_array().expect("channels");
    for (entry, command) in entries.iter().zip(EXPECTED_CHANNELS) {
        assert_eq!(entry["command"], *command);
        assert_eq!(entry["configured_auth_method"], "appsecret");
        assert_eq!(entry["resolved_channel"], "appsecret");
        assert_eq!(
            entry["cookie_supported"],
            COOKIE_AUTH_COMMANDS.contains(command),
            "cookie_supported for {command} must follow COOKIE_AUTH_COMMANDS"
        );
        assert!(
            entry.get("env_override").is_none(),
            "env_override must be omitted when unset: {entry}"
        );
    }
    let wechat_image = entries
        .iter()
        .find(|entry| entry["command"] == "wechat-image")
        .expect("wechat-image row");
    assert_eq!(
        wechat_image["cookie_supported"], false,
        "Phase 3 前 wechat-image 不得宣称支持 cookie"
    );

    let cookie_env = run_ok_json(
        &root,
        &["doctor", "--json"],
        &[("WECHAT_AUTH_METHOD", "cookie")],
    );
    assert_channels_match_resolve(&cookie_env["wechat_channels"], &default_cfg, Some("cookie"));
    for entry in cookie_env["wechat_channels"].as_array().expect("channels") {
        assert_eq!(entry["configured_auth_method"], "appsecret");
        assert_eq!(entry["env_override"], "cookie");
        assert_eq!(entry["resolved_channel"], "cookie");
    }

    // toml 配置 cookie，且 env 覆盖优先。
    fs::write(
        root.join("moonpub.toml"),
        "[wechat]\nauth_method = \"cookie\"\n",
    )
    .expect("write config");
    let toml_cfg =
        Config::from_toml("[wechat]\nauth_method = \"cookie\"\n").expect("valid test config");
    let toml_only = run_ok_json(&root, &["doctor", "--json"], &[]);
    assert_channels_match_resolve(&toml_only["wechat_channels"], &toml_cfg, None);
    for entry in toml_only["wechat_channels"].as_array().expect("channels") {
        assert_eq!(entry["configured_auth_method"], "cookie");
        assert_eq!(entry["resolved_channel"], "cookie");
        assert!(entry.get("env_override").is_none());
    }
    let overridden = run_ok_json(
        &root,
        &["doctor", "--json"],
        &[("WECHAT_AUTH_METHOD", "appsecret")],
    );
    assert_channels_match_resolve(&overridden["wechat_channels"], &toml_cfg, Some("appsecret"));
    let push = &overridden["wechat_channels"][0];
    assert_eq!(push["command"], "push");
    assert_eq!(push["configured_auth_method"], "cookie");
    assert_eq!(push["env_override"], "appsecret");
    assert_eq!(push["resolved_channel"], "appsecret");
    fs::remove_dir_all(root).ok();
}

#[test]
fn doctor_text_keeps_existing_lines_and_appends_whitelist_and_channels() {
    let root = workspace("doctor-text");
    fs::write(root.join("moonpub.toml"), "[wechat]\nappid = \"wx123\"\n").expect("config");
    fs::create_dir_all(root.join("Articles")).expect("Articles dir");
    let env = [("WECHAT_SECRET", "appsecret-value")];

    let json = run_ok_json(&root, &["doctor", "--json"], &env);
    let text = run_ok_text(&root, &["doctor"], &env);
    assert!(text.starts_with("doctor\n  moonpub_version: "), "{text}");
    let capabilities = json["capabilities_summary"]
        .as_array()
        .expect("capabilities")
        .iter()
        .map(|value| value.as_str().expect("capability"))
        .collect::<Vec<_>>()
        .join(" / ");
    let expected_lines = [
        format!(
            "  moonpub_version: {}",
            json["moonpub_version"].as_str().unwrap()
        ),
        format!(
            "  articles_root: {}",
            json["articles_root"].as_str().unwrap()
        ),
        "  config_status: found".to_owned(),
        format!("  capabilities: {capabilities}"),
        format!("  wechat_auth: {}", json["wechat_auth"].as_str().unwrap()),
        format!("  ai_status: {}", json["ai_status"].as_str().unwrap()),
        "  warnings: none".to_owned(),
        format!("  next: {}", json["next_command"].as_str().unwrap()),
        format!("  next_step: {}", json["next_step"].as_str().unwrap()),
    ];
    for line in &expected_lines {
        assert!(
            text.lines().any(|candidate| candidate == line),
            "missing existing doctor line {line:?} in:\n{text}"
        );
    }
    let next_step_line = text
        .lines()
        .position(|line| line == expected_lines[8].as_str())
        .expect("next_step line");
    let appended: Vec<&str> = text.lines().skip(next_step_line + 1).collect();
    assert!(
        appended[0].starts_with("  白名单："),
        "whitelist line must be appended after existing lines: {appended:?}"
    );
    assert_eq!(appended[1], "  通道：");
    let channel_lines = &appended[2..];
    assert_eq!(channel_lines.len(), EXPECTED_CHANNELS.len());
    for (line, command) in channel_lines.iter().zip(EXPECTED_CHANNELS) {
        assert!(
            line.starts_with(&format!(
                "    {command}: appsecret（配置 appsecret；cookie "
            )),
            "unexpected channel line: {line}"
        );
    }
    assert!(
        text.contains("    wechat-image: appsecret（配置 appsecret；cookie 不支持）"),
        "{text}"
    );
    fs::remove_dir_all(root).ok();
}

#[test]
fn doctor_and_wechat_health_reject_invalid_whitelist_settings_as_invalid_config() {
    let root = workspace("invalid-settings");

    for (var, value, key) in [
        ("WECHAT_WHITELIST_POLICY", "bogus", "whitelist_policy"),
        (
            "WECHAT_EXPECTED_EGRESS_IP",
            "999.1.1.1",
            "expected_egress_ip",
        ),
    ] {
        for args in [&["doctor", "--json"][..], &["wechat-health", "--json"][..]] {
            let output = run_binary(&root, args, &[(var, value)]);
            assert_eq!(output.status.code(), Some(78), "args={args:?}");
            let payload: serde_json::Value =
                serde_json::from_slice(&output.stdout).expect("error json");
            assert_eq!(payload["error"]["code"], "invalid_config");
            assert_eq!(payload["error"]["exit_code"], 78);
            let message = payload["error"]["message"].as_str().expect("message");
            assert!(message.contains(key), "{message}");
            assert!(message.contains(value), "{message}");
        }
    }

    fs::write(
        root.join("moonpub.toml"),
        "[wechat]\nwhitelist_policy = \"auto\"\n",
    )
    .expect("config");
    let output = run_binary(&root, &["doctor", "--json"], &[]);
    assert_eq!(output.status.code(), Some(78));
    let payload: serde_json::Value = serde_json::from_slice(&output.stdout).expect("error json");
    assert_eq!(payload["error"]["code"], "invalid_config");
    assert!(
        payload["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("whitelist_policy"))
    );

    // 合法设置生效，且期望出口 IP 不得被当成当前 IP。
    fs::remove_file(root.join("moonpub.toml")).expect("remove invalid config");
    let env = [
        ("WECHAT_WHITELIST_POLICY", "browser_assist"),
        ("WECHAT_EXPECTED_EGRESS_IP", "203.0.113.9"),
    ];
    let doctor = run_ok_json(&root, &["doctor", "--json"], &env);
    assert_eq!(doctor["whitelist"]["expected_egress_ip"], "203.0.113.9");
    assert!(doctor["whitelist"].get("current_ip").is_none());
    let health = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(health["whitelist"], doctor["whitelist"]);
    fs::remove_dir_all(root).ok();
}

// ── 5.2 默认只读与 --headed 探测 ──────────────────────────────────────────────

#[test]
fn wechat_health_default_is_local_readonly() {
    let root = workspace("health-readonly");
    let fixture = RequestCounter::start();
    let chrome = fake_chrome(&root);
    let env = [
        ("WECHAT_API_BASE", fixture.base()),
        ("CHROME", chrome.as_str()),
    ];

    write_session(
        &root,
        r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"v","expires":4000000000,"session":false}]"#,
    );
    let ready = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(ready["status"], "ready");
    assert_eq!(ready["session_source"], "file");
    assert_eq!(ready["session_file_exists"], true);
    assert_eq!(ready["current_url"], "about:blank");
    assert_eq!(ready["next_command"], "moonpub configure --headed");
    let ready_text = run_ok_text(&root, &["wechat-health"], &env);
    assert!(ready_text.contains("  status: ready"), "{ready_text}");
    assert!(
        ready_text.contains("  session_source: file"),
        "{ready_text}"
    );
    assert_eq!(fixture.requests(), Vec::<String>::new());

    write_session(
        &root,
        r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"v","expires":1,"session":false}]"#,
    );
    let expired = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(expired["status"], "needs_login");
    assert_eq!(expired["session_source"], "file");
    assert_eq!(expired["next_command"], "moonpub login");

    write_session(&root, "not-json");
    let unknown = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(unknown["status"], "unknown");
    assert_eq!(unknown["session_source"], "file");

    fs::remove_dir_all(root.join("home/.config/moonpub")).expect("remove session dir");
    let missing = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(missing["status"], "needs_login");
    assert_eq!(missing["session_source"], "none");
    assert_eq!(missing["session_file_exists"], false);
    assert!(
        !root.join("home/.config/moonpub").exists(),
        "只读健康检查不得创建 ~/.config/moonpub"
    );
    assert_eq!(fixture.requests(), Vec::<String>::new());
    fs::remove_dir_all(root).ok();
}

#[test]
fn wechat_health_whitelist_matches_doctor_view() {
    let root = workspace("health-matches-doctor");
    let env: [(&str, &str); 0] = [];

    let doctor = run_ok_json(&root, &["doctor", "--json"], &env);
    let health = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(health["whitelist"], doctor["whitelist"]);

    let store = WhitelistStateStore::new(&root);
    store
        .record_block(Some("198.51.100.4"), 40164, "wechat-image", 500)
        .expect("seed blocked");
    let doctor = run_ok_json(&root, &["doctor", "--json"], &env);
    let health = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(health["whitelist"], doctor["whitelist"]);
    assert_eq!(health["whitelist"]["whitelist_blocked"], true);
    assert_eq!(health["whitelist"]["current_ip"], "198.51.100.4");
    let doctor_text = run_ok_text(&root, &["doctor"], &env);
    let health_text = run_ok_text(&root, &["wechat-health"], &env);
    assert_eq!(
        line_with_prefix(&health_text, "  白名单："),
        line_with_prefix(&doctor_text, "  白名单：")
    );

    fs::write(state_path(&root), "corrupt").expect("corrupt state");
    let doctor = run_ok_json(&root, &["doctor", "--json"], &env);
    let health = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(health["whitelist"], doctor["whitelist"]);
    assert_eq!(health["whitelist"]["state_readable"], false);
    assert_eq!(health["whitelist"]["whitelist_blocked"], true);
    let doctor_text = run_ok_text(&root, &["doctor"], &env);
    let health_text = run_ok_text(&root, &["wechat-health"], &env);
    assert_eq!(
        line_with_prefix(&health_text, "  白名单："),
        line_with_prefix(&doctor_text, "  白名单：")
    );
    fs::remove_dir_all(root).ok();
}

#[test]
fn wechat_health_headed_keeps_browser_probe() {
    let root = workspace("health-headed");
    let fixture = RequestCounter::start();
    let chrome = fake_chrome(&root);
    let env = [
        ("WECHAT_API_BASE", fixture.base()),
        ("CHROME", chrome.as_str()),
    ];

    // 默认路径只读本地：即使 CHROME 不可执行也照样成功。
    let readonly = run_ok_json(&root, &["wechat-health", "--json"], &env);
    assert_eq!(readonly["schema_version"], "wechat-health/v1");
    assert_eq!(readonly["session_source"], "none");

    // 显式 --headed 才走既有浏览器探测：浏览器启动失败必须暴露为错误。
    let headed = run_binary(
        &root,
        &["wechat-health", "--headed", "--temporary-profile", "--json"],
        &env,
    );
    assert!(
        !headed.status.success(),
        "headed probe must attempt to launch the browser: {}",
        String::from_utf8_lossy(&headed.stdout)
    );
    assert_ne!(headed.status.code(), Some(0));
    let payload: serde_json::Value =
        serde_json::from_slice(&headed.stdout).expect("headed error json");
    assert_eq!(payload["schema_version"], "error/v1");
    assert_eq!(payload["command"], "wechat-health");
    assert_eq!(payload["error"]["code"], "push_failed");
    let message = payload["error"]["message"].as_str().expect("error message");
    assert!(
        message.contains("launch:"),
        "headed failure must point at browser launch: {message}"
    );
    assert_eq!(fixture.requests(), Vec::<String>::new());
    fs::remove_dir_all(root).ok();
}

#[test]
fn diagnostics_never_leak_secrets() {
    let root = workspace("no-secrets");
    write_session(
        &root,
        r#"[{"domain":".weixin.qq.com","name":"slave_sid","value":"session-cookie-value-XYZ","expires":4000000000,"session":false}]"#,
    );
    let store = WhitelistStateStore::new(&root);
    store
        .record_block(Some("198.51.100.4"), 40164, "push", 500)
        .expect("seed blocked");
    let env = [
        ("WECHAT_SECRET", "server-secret-value-XYZ"),
        ("WECHAT_AUTH_METHOD", "cookie"),
        ("WECHAT_APPID", "wx_appid"),
    ];

    let mut outputs = String::new();
    outputs.push_str(&run_ok_text(&root, &["doctor"], &env));
    outputs.push_str(&run_ok_text(&root, &["wechat-health"], &env));
    outputs.push_str(&run_ok_text(&root, &["doctor", "--json"], &env));
    outputs.push_str(&run_ok_text(&root, &["wechat-health", "--json"], &env));
    assert!(
        !outputs.contains("server-secret-value-XYZ"),
        "diagnostic output leaked WECHAT_SECRET"
    );
    assert!(
        !outputs.contains("session-cookie-value-XYZ"),
        "diagnostic output leaked session cookie value"
    );
    assert!(
        !outputs.contains("access_token"),
        "diagnostic output leaked access_token text"
    );
    let state = fs::read_to_string(state_path(&root)).unwrap_or_default();
    assert!(!state.contains("server-secret-value-XYZ"));
    assert!(!state.contains("session-cookie-value-XYZ"));
    fs::remove_dir_all(root).ok();
}

// ── 6.x wechat-image 通道接入 ────────────────────────────────────────────────

fn write_fake_image(root: &Path) -> String {
    let png = root.join("photo.png");
    fs::write(&png, b"fake-png-bytes").expect("write image");
    png.to_string_lossy().into_owned()
}

fn assert_cookie_unsupported(output: &Output, requests: &[String], root: &Path) {
    assert_eq!(output.status.code(), Some(78));
    let payload: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("error json stdout");
    assert_eq!(payload["schema_version"], "error/v1");
    assert_eq!(payload["command"], "wechat-image");
    assert_eq!(payload["error"]["code"], "cookie_auth_unsupported");
    assert_eq!(payload["error"]["exit_code"], 78);
    let message = payload["error"]["message"].as_str().expect("message");
    assert!(
        message.contains("cookie mode does not cover `wechat-image`"),
        "{message}"
    );
    assert!(message.contains("moonpub test-yulan --tupian"), "{message}");
    assert!(message.contains("moonpub publish-tupian"), "{message}");
    let next_step = payload["next_step"].as_str().expect("next_step");
    assert!(next_step.starts_with("moonpub "), "{next_step}");
    assert!(next_step.contains("test-yulan --tupian"), "{next_step}");
    assert_eq!(
        requests,
        Vec::<String>::new(),
        "cookie 拒绝前不得发任何请求"
    );
    assert!(
        !root.join(".moonpub/wechat-image").exists(),
        "cookie 拒绝前不得创建草稿目录"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    for leaked in ["appsecret-value", "access_token"] {
        assert!(!stdout.contains(leaked), "stdout leaked {leaked}: {stdout}");
        assert!(!stderr.contains(leaked), "stderr leaked {leaked}: {stderr}");
    }
}

#[test]
fn wechat_image_cookie_channel_fails_before_any_http_request() {
    let root = workspace("wechat-image-cookie");
    let fixture = RequestCounter::start();
    let image = write_fake_image(&root);

    // env cookie 通道：即使有 appsecret 凭据也不得回落，零 HTTP、零草稿目录。
    let env = [
        ("WECHAT_API_BASE", fixture.base()),
        ("WECHAT_AUTH_METHOD", "cookie"),
        ("WECHAT_APPID", "wx_appid"),
        ("WECHAT_SECRET", "appsecret-value"),
    ];
    let output = run_binary(
        &root,
        &[
            "wechat-image",
            image.as_str(),
            "--title",
            "周末",
            "--text",
            "正文",
            "--json",
        ],
        &env,
    );
    assert_cookie_unsupported(&output, &fixture.requests(), &root);

    // toml cookie 配置：未设置 env 覆盖时同样前置失败。
    fs::write(
        root.join("moonpub.toml"),
        "[wechat]\nauth_method = \"cookie\"\n",
    )
    .expect("write config");
    let env = [
        ("WECHAT_API_BASE", fixture.base()),
        ("WECHAT_APPID", "wx_appid"),
        ("WECHAT_SECRET", "appsecret-value"),
    ];
    let output = run_binary(
        &root,
        &["wechat-image", image.as_str(), "--title", "周末", "--json"],
        &env,
    );
    assert_cookie_unsupported(&output, &fixture.requests(), &root);
    assert!(!root.join(".moonpub").exists());
    fs::remove_dir_all(root).ok();
}

#[test]
fn wechat_image_default_appsecret_flow_stays_unchanged() {
    let root = workspace("wechat-image-default");
    let fixture = RequestCounter::start_with(vec![
        r#"{"access_token":"TOK","expires_in":7200}"#,
        r#"{"errcode":0,"media_id":"IMG_1"}"#,
        r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
        r#"{"errcode":0,"errmsg":"ok"}"#,
    ]);
    let image = write_fake_image(&root);
    let env = [
        ("WECHAT_API_BASE", fixture.base()),
        ("WECHAT_APPID", "wx_appid"),
        ("WECHAT_SECRET", "appsecret-value"),
    ];
    let payload = run_ok_json(
        &root,
        &[
            "wechat-image",
            image.as_str(),
            "--title",
            "周末",
            "--text",
            "正文",
            "--to",
            "wxid_1",
            "--json",
        ],
        &env,
    );
    assert_eq!(
        fixture.requests(),
        vec![
            "GET /cgi-bin/token",
            "POST /cgi-bin/material/add_material",
            "POST /cgi-bin/draft/add",
            "POST /cgi-bin/message/mass/preview",
        ]
    );
    assert_eq!(fixture.remaining_responses(), 0);
    let mut keys: Vec<&str> = payload
        .as_object()
        .expect("json object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "ai_declaration_required",
            "command",
            "copy_risk_high",
            "draft_json",
            "draft_media_id",
            "image_media_ids",
            "preview_to",
            "publish_id",
        ]
    );
    assert_eq!(payload["command"], "wechat-image");
    assert_eq!(
        payload["ai_declaration_required"], false,
        "默认不带 --ai 时不得声明 AI 生成"
    );
    assert_eq!(
        payload["copy_risk_high"],
        serde_json::json!([]),
        "clean copy must report no high-risk hits"
    );
    assert_eq!(payload["draft_media_id"], "DRAFT_1");
    assert_eq!(payload["image_media_ids"], serde_json::json!(["IMG_1"]));
    assert_eq!(payload["preview_to"], "wxid_1");
    assert!(payload["publish_id"].is_null(), "默认不得群发");
    let draft_json = payload["draft_json"].as_str().expect("draft_json");
    assert!(
        draft_json.starts_with(".moonpub/wechat-image"),
        "{draft_json}"
    );
    let body = fs::read_to_string(root.join(draft_json)).expect("draft json on disk");
    assert!(body.contains("\"article_type\": \"newspic\""), "{body}");
    assert!(body.contains("IMG_1"), "{body}");
    fs::remove_dir_all(root).ok();
}

#[test]
fn wechat_image_env_override_of_toml_cookie_still_uses_appsecret() {
    let root = workspace("wechat-image-env-override");
    fs::write(
        root.join("moonpub.toml"),
        "[wechat]\nauth_method = \"cookie\"\n",
    )
    .expect("write config");
    let fixture = RequestCounter::start_with(vec![
        r#"{"access_token":"TOK","expires_in":7200}"#,
        r#"{"errcode":0,"media_id":"IMG_1"}"#,
        r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
    ]);
    let image = write_fake_image(&root);
    let env = [
        ("WECHAT_API_BASE", fixture.base()),
        ("WECHAT_AUTH_METHOD", "appsecret"),
        ("WECHAT_APPID", "wx_appid"),
        ("WECHAT_SECRET", "appsecret-value"),
    ];
    let payload = run_ok_json(
        &root,
        &["wechat-image", image.as_str(), "--title", "周末", "--json"],
        &env,
    );
    assert_eq!(
        fixture.requests(),
        vec![
            "GET /cgi-bin/token",
            "POST /cgi-bin/material/add_material",
            "POST /cgi-bin/draft/add",
        ]
    );
    assert_eq!(payload["command"], "wechat-image");
    assert_eq!(payload["preview_to"], serde_json::Value::Null);
    assert!(payload["publish_id"].is_null());
    fs::remove_dir_all(root).ok();
}
