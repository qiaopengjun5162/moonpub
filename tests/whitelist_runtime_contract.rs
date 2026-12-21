//! 40164 运行时状态记录与受限一次性确认重试的命令层契约。
//!
//! 覆盖：状态写入与降级（4.1）、FailurePhase 门控与 TTY 一次性确认（4.2）、
//! 阶段门控/非交互/敏感值扫描（4.3），以及默认拒绝 D11 的退化入口（7.2）。

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use moonpub::config::Config;
use moonpub::error::AppError;
use moonpub::wechat_whitelist::{
    BrowserAssistReceipt, FailurePhase, StateLoad, WHITELIST_STATE_FILE, WhitelistReceiptStore,
    WhitelistStateStore,
};
use moonpub::whitelist_runtime::{
    Confirmation, PromptIo, RetryControl, parse_confirmation, prompt_confirmation,
    record_success_for_command, run_with_confirmed_retry, should_prompt_retry,
};

const TOKEN_OK: &str = r#"{"access_token":"TOK","expires_in":7200}"#;
const DELETE_OK: &str = r#"{"errcode":0,"errmsg":"ok"}"#;
const IP_BLOCKED: &str = r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4, not in whitelist"}"#;

struct WechatFixture {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl WechatFixture {
    fn start(responses: Vec<&'static str>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture");
        let port = listener.local_addr().expect("fixture addr").port();
        listener.set_nonblocking(true).expect("nonblocking");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let responses: Arc<Mutex<VecDeque<&'static str>>> =
            Arc::new(Mutex::new(responses.into_iter().collect()));
        let reqs = Arc::clone(&requests);
        let stop_thread = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            while !stop_thread.load(Ordering::Relaxed) && Instant::now() < deadline {
                match listener.accept() {
                    Ok((stream, _)) => {
                        serve_one(stream, &responses, &reqs);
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
}

impl Drop for WechatFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve_one(
    mut stream: TcpStream,
    responses: &Arc<Mutex<VecDeque<&'static str>>>,
    requests: &Arc<Mutex<Vec<String>>>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let path = parts.next().unwrap_or("").to_owned();
    let path = path.split('?').next().unwrap_or("").to_owned();
    let mut content_length = 0usize;
    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            Ok(0) => break,
            Ok(_) if header.trim().is_empty() => break,
            Ok(_) => {
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    content_length = value.trim().parse().unwrap_or(0);
                }
            }
            Err(_) => break,
        }
    }
    if content_length > 0 {
        let mut body = vec![0u8; content_length];
        let _ = reader.read_exact(&mut body);
    }
    requests
        .lock()
        .expect("requests lock")
        .push(format!("{method} {path}"));
    let body = responses
        .lock()
        .expect("responses lock")
        .pop_front()
        .unwrap_or(r#"{"errcode":0,"errmsg":"ok"}"#);
    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn workspace(name: &str) -> std::path::PathBuf {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.keep();
    fs::create_dir_all(root.join("home")).expect("home dir");
    let _ = fs::write(root.join(".keep"), name);
    root
}

fn run_binary(
    cwd: &Path,
    args: &[&str],
    extra_env: &[(&str, &str)],
    stdin_data: Option<&str>,
) -> Output {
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
        .env("HOME", cwd.join("home"));
    for (key, value) in extra_env {
        command.env(key, value);
    }
    match stdin_data {
        Some(data) => {
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = command.spawn().expect("spawn moonpub");
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(data.as_bytes());
            }
            child.wait_with_output().expect("wait moonpub")
        }
        None => {
            command.stdin(Stdio::null());
            command.output().expect("run moonpub")
        }
    }
}

fn state_path(cwd: &Path) -> std::path::PathBuf {
    cwd.join(".moonpub").join(WHITELIST_STATE_FILE)
}

fn load_state(cwd: &Path) -> moonpub::wechat_whitelist::WhitelistState {
    match WhitelistStateStore::new(cwd).load() {
        StateLoad::Loaded(state) => state,
        other => panic!("expected loaded state, got {other:?}"),
    }
}

fn encoded_args(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn wechat_env<'a>(base: &'a str, secret: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("WECHAT_APPID", "appid"),
        ("WECHAT_SECRET", secret),
        ("WECHAT_API_BASE", base),
    ]
}

fn whitelist_error(phase: FailurePhase) -> anyhow::Error {
    anyhow::Error::new(AppError::WechatIpWhitelist {
        errcode: 40164,
        current_ip: Some("1.2.3.4".to_owned()),
        message: "get_access_token errcode=40164: invalid ip 1.2.3.4, not in whitelist".to_owned(),
        phase,
    })
}

struct ScriptedIo {
    answers: VecDeque<String>,
    prompts: Vec<String>,
}

impl ScriptedIo {
    fn new(answers: &[&str]) -> Self {
        Self {
            answers: answers.iter().map(|line| (*line).to_owned()).collect(),
            prompts: Vec::new(),
        }
    }
}

impl PromptIo for ScriptedIo {
    fn ask(&mut self, prompt: &str) -> Confirmation {
        self.prompts.push(prompt.to_owned());
        parse_confirmation(&self.answers.pop_front().unwrap_or_default())
    }
}

// ── 4.1 状态记录 ─────────────────────────────────────────────────────────────

#[test]
fn successful_appsecret_call_records_state_and_clears_blocked() {
    let root = workspace("success-clears");
    let store = WhitelistStateStore::new(&root);
    store
        .record_block(Some("9.9.9.9"), 40164, "push", 100)
        .expect("seed blocked state");
    assert!(load_state(&root).whitelist_blocked);

    let fixture = WechatFixture::start(vec![TOKEN_OK, DELETE_OK]);
    let output = run_binary(
        &root,
        &["delete-draft", "abc123"],
        &wechat_env(fixture.base(), "secret"),
        None,
    );

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("已删除草稿: abc123"));
    assert_eq!(
        fixture.requests(),
        vec!["GET /cgi-bin/token", "POST /cgi-bin/draft/delete"]
    );
    assert!(state_path(&root).is_file(), "success must write state");
    let state = load_state(&root);
    assert!(
        !state.whitelist_blocked,
        "real success clears blocked state"
    );
    assert!(state.last_success_at.is_some());
    assert_eq!(state.current_ip.as_deref(), Some("9.9.9.9"));
    assert_eq!(state.previous_ip, None, "clearing must not rotate old IP");
    assert_eq!(state.last_command.as_deref(), Some("delete-draft"));
    fs::remove_dir_all(root).ok();
}

#[test]
fn whitelist_state_write_failure_does_not_change_command_exit() {
    let root = workspace("write-failure");
    fs::write(root.join(".moonpub"), "a file blocks .moonpub dir").expect("blocker");

    let fixture = WechatFixture::start(vec![TOKEN_OK, DELETE_OK]);
    let output = run_binary(
        &root,
        &["delete-draft", "abc123"],
        &wechat_env(fixture.base(), "secret"),
        None,
    );
    assert!(
        output.status.success(),
        "state failure must not fail success"
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("已删除草稿: abc123"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("状态未记录"),
        "expected soft state notice in stderr: {stderr}"
    );

    let fixture = WechatFixture::start(vec![IP_BLOCKED]);
    let output = run_binary(
        &root,
        &["--json", "delete-draft", "abc123"],
        &wechat_env(fixture.base(), "secret"),
        None,
    );
    assert_eq!(output.status.code(), Some(78), "40164 keeps exit code 78");
    assert_eq!(fixture.requests(), vec!["GET /cgi-bin/token"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("状态未记录"), "JSON must stay clean");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(value["error"]["code"], "wechat_ip_whitelist_blocked");
    assert_eq!(value["error"]["exit_code"], 78);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("状态未记录"), "stderr: {stderr}");
    fs::remove_dir_all(root).ok();
}

#[test]
fn non_wechat_command_does_not_touch_state() {
    let root = workspace("non-wechat");
    let output = run_binary(&root, &["status"], &[], None);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !state_path(&root).exists(),
        "status is not a WeChat API command and must not write state"
    );
    let cfg = Config::default();
    for command in ["doctor", "wechat-health", "status", "version"] {
        assert!(
            record_success_for_command(&root, &cfg, None, command, 1).is_none(),
            "{command} must not record whitelist success"
        );
    }
    assert!(!root.join(".moonpub").exists());
    fs::remove_dir_all(root).ok();
}

// ── 4.2 / 7.2 确认提示与一次性重试 ───────────────────────────────────────────

#[test]
fn confirmation_prompt_reads_injected_io_and_parses_only_documented_answers() {
    for (answer, expected) in [
        ("y\n", Confirmation::Retry),
        ("YES\n", Confirmation::Retry),
        (" m \n", Confirmation::MarkAdded),
        ("n\n", Confirmation::Decline),
        ("\n", Confirmation::Decline),
        ("", Confirmation::Decline),
        ("anything\n", Confirmation::Decline),
    ] {
        let mut input = std::io::Cursor::new(answer.as_bytes().to_vec());
        let mut output = Vec::new();
        assert_eq!(
            prompt_confirmation("retry? ", &mut input, &mut output),
            expected,
            "answer={answer:?}"
        );
        assert_eq!(String::from_utf8_lossy(&output), "retry? ");
    }
}

#[test]
fn token_phase_40164_retries_once_after_tty_confirmation() {
    let mut attempts = 0;
    let mut io = ScriptedIo::new(&["y\n"]);
    let mut on_mark_added = |_: &AppError| panic!("mark-added must not fire for y");
    let mut control = RetryControl {
        is_tty: true,
        json: false,
        io: &mut io,
        on_mark_added: &mut on_mark_added,
    };

    let result = run_with_confirmed_retry(&mut control, || {
        attempts += 1;
        if attempts == 1 {
            Err(whitelist_error(FailurePhase::BeforeSideEffects))
        } else {
            Ok("retried-and-succeeded")
        }
    });

    assert_eq!(result.expect("retry succeeds"), "retried-and-succeeded");
    assert_eq!(attempts, 2);
    assert_eq!(io.prompts.len(), 1);
}

#[test]
fn after_side_effects_40164_never_retries() {
    let mut attempts = 0;
    let mut io = ScriptedIo::new(&["y\n"]);
    let mut on_mark_added = |_: &AppError| panic!("mark-added must not fire");
    let mut control = RetryControl {
        is_tty: true,
        json: false,
        io: &mut io,
        on_mark_added: &mut on_mark_added,
    };

    let error = run_with_confirmed_retry(&mut control, || {
        attempts += 1;
        Err::<&str, _>(whitelist_error(FailurePhase::AfterSideEffects))
    })
    .expect_err_anyhow();

    assert!(matches!(
        error.downcast_ref::<AppError>(),
        Some(AppError::WechatIpWhitelist { .. })
    ));
    assert_eq!(attempts, 1);
    assert!(io.prompts.is_empty(), "after-side-effects must not prompt");
}

#[test]
fn second_40164_never_prompts_again() {
    let mut attempts = 0;
    let mut io = ScriptedIo::new(&["y\n", "y\n"]);
    let mut on_mark_added = |_: &AppError| panic!("mark-added must not fire");
    let mut control = RetryControl {
        is_tty: true,
        json: false,
        io: &mut io,
        on_mark_added: &mut on_mark_added,
    };

    let error = run_with_confirmed_retry(&mut control, || {
        attempts += 1;
        Err::<&str, _>(whitelist_error(FailurePhase::BeforeSideEffects))
    })
    .expect_err_anyhow();

    assert!(matches!(
        error.downcast_ref::<AppError>(),
        Some(AppError::WechatIpWhitelist { .. })
    ));
    assert_eq!(attempts, 2, "at most one confirmed retry");
    assert_eq!(io.prompts.len(), 1, "second failure must not prompt again");
}

#[test]
fn json_and_non_tty_never_prompt_or_retry() {
    for (is_tty, json) in [(true, true), (false, false), (false, true)] {
        let mut attempts = 0;
        let mut io = ScriptedIo::new(&["y\n"]);
        let mut on_mark_added = |_: &AppError| panic!("mark-added must not fire");
        let mut control = RetryControl {
            is_tty,
            json,
            io: &mut io,
            on_mark_added: &mut on_mark_added,
        };
        let error = run_with_confirmed_retry(&mut control, || {
            attempts += 1;
            Err::<&str, _>(whitelist_error(FailurePhase::BeforeSideEffects))
        })
        .expect_err_anyhow();
        assert_eq!(attempts, 1, "tty={is_tty} json={json}");
        assert!(
            io.prompts.is_empty(),
            "tty={is_tty} json={json} must not prompt"
        );
        assert!(!should_prompt_retry(
            &whitelist_error(FailurePhase::BeforeSideEffects),
            is_tty,
            json
        ));
        drop(error);
    }

    // 管道 + `y\n`：非 TTY 下不提示、不重试、不消费 stdin。
    let root = workspace("pipe-no-retry");
    let fixture = WechatFixture::start(vec![IP_BLOCKED, TOKEN_OK]);
    let output = run_binary(
        &root,
        &["delete-draft", "abc123"],
        &wechat_env(fixture.base(), "secret"),
        Some("y\n"),
    );
    assert_eq!(output.status.code(), Some(78));
    assert_eq!(fixture.requests(), vec!["GET /cgi-bin/token"]);
    assert!(output.stdout.is_empty(), "text mode keeps stdout empty");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("[y/N]"), "must not prompt: {stderr}");

    let root = workspace("json-no-retry");
    let fixture = WechatFixture::start(vec![IP_BLOCKED, TOKEN_OK]);
    let output = run_binary(
        &root,
        &["--json", "delete-draft", "abc123"],
        &wechat_env(fixture.base(), "secret"),
        Some("y\n"),
    );
    assert_eq!(output.status.code(), Some(78));
    assert_eq!(fixture.requests(), vec!["GET /cgi-bin/token"]);
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(value["error"]["code"], "wechat_ip_whitelist_blocked");
    assert_eq!(value["error"]["exit_code"], 78);
    assert_eq!(value["error"]["errcode"], 40164);
    // current_ip 只能来自本次微信错误文本，不拿期望出口或历史值冒充。
    assert_eq!(value["error"]["current_ip"], "1.2.3.4");
    assert_eq!(value["error"]["channel"], "appsecret");
    assert_eq!(value["error"]["configured_auth_method"], "appsecret");
    assert_eq!(value["error"]["retryable"], false);
    assert_eq!(value["error"]["drift_detected"], false);
    let actions = value["error"]["suggested_actions"]
        .as_array()
        .expect("suggested_actions must be an array");
    let kinds: Vec<&str> = actions
        .iter()
        .filter_map(|action| action["kind"].as_str())
        .collect();
    let rank = |kind: &str| match kind {
        "stabilize_egress" => 0,
        "add_to_whitelist" => 1,
        "rerun_command" => 2,
        "switch_channel" => 3,
        other => panic!("unexpected suggested action kind: {other}"),
    };
    let ranks: Vec<usize> = kinds.iter().map(|kind| rank(kind)).collect();
    assert!(
        ranks.windows(2).all(|pair| pair[0] < pair[1]),
        "suggested_actions must follow the documented order: {kinds:?}"
    );
    assert_eq!(
        kinds.first().copied(),
        Some("add_to_whitelist"),
        "no drift -> add_to_whitelist must be first: {kinds:?}"
    );
    assert!(kinds.contains(&"rerun_command"), "{kinds:?}");
    assert!(kinds.contains(&"switch_channel"), "{kinds:?}");
    let next_step = value["next_step"].as_str().expect("next_step is a string");
    assert!(next_step.starts_with("moonpub "), "{next_step}");
    assert_ne!(next_step, "moonpub wechat-health");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("[y/N]"), "must not prompt: {stderr}");
    fs::remove_dir_all(root).ok();
}

#[test]
fn interactive_mark_added_only_sets_timestamp() {
    let root = workspace("mark-added");
    let store = WhitelistStateStore::new(&root);
    store
        .record_block(Some("1.2.3.4"), 40164, "push", 100)
        .expect("seed blocked state");
    let mut marked = 0;
    let mut attempts = 0;
    let mut io = ScriptedIo::new(&["m\n"]);
    let mut on_mark_added = |_: &AppError| {
        marked += 1;
        assert!(moonpub::whitelist_runtime::record_mark_added(&root, 200).is_none());
    };
    let mut control = RetryControl {
        is_tty: true,
        json: false,
        io: &mut io,
        on_mark_added: &mut on_mark_added,
    };

    let error = run_with_confirmed_retry(&mut control, || {
        attempts += 1;
        Err::<&str, _>(whitelist_error(FailurePhase::BeforeSideEffects))
    })
    .expect_err_anyhow();
    assert!(matches!(
        error.downcast_ref::<AppError>(),
        Some(AppError::WechatIpWhitelist { .. })
    ));
    assert_eq!(attempts, 1, "`m` must not trigger a network retry");
    assert_eq!(io.prompts.len(), 1);
    assert_eq!(marked, 1);

    let state = load_state(&root);
    assert_eq!(state.user_marked_added_at, Some(200));
    assert!(state.whitelist_blocked, "mark-added must not clear blocked");
    assert_eq!(state.last_errcode, Some(40164));
    assert_eq!(state.last_success_at, None);
    assert_eq!(state.current_ip.as_deref(), Some("1.2.3.4"));
    fs::remove_dir_all(root).ok();
}

#[test]
fn non_tty_never_prompts_mark_added() {
    let mut attempts = 0;
    let mut marked = 0;
    let mut io = ScriptedIo::new(&["m\n"]);
    let mut on_mark_added = |_: &AppError| marked += 1;
    let mut control = RetryControl {
        is_tty: false,
        json: false,
        io: &mut io,
        on_mark_added: &mut on_mark_added,
    };
    let error = run_with_confirmed_retry(&mut control, || {
        attempts += 1;
        Err::<&str, _>(whitelist_error(FailurePhase::BeforeSideEffects))
    })
    .expect_err_anyhow();
    assert!(!error.to_string().is_empty());
    assert_eq!(attempts, 1);
    assert!(io.prompts.is_empty());
    assert_eq!(marked, 0);

    let root = workspace("pipe-mark-added");
    let store = WhitelistStateStore::new(&root);
    store
        .record_block(Some("9.9.9.9"), 40164, "push", 100)
        .expect("seed blocked state");
    let fixture = WechatFixture::start(vec![IP_BLOCKED, TOKEN_OK]);
    let output = run_binary(
        &root,
        &["delete-draft", "abc123"],
        &wechat_env(fixture.base(), "secret"),
        Some("m\n"),
    );
    assert_eq!(output.status.code(), Some(78));
    assert_eq!(fixture.requests(), vec!["GET /cgi-bin/token"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("[y/N]"), "must not prompt: {stderr}");
    let state = load_state(&root);
    assert!(state.whitelist_blocked);
    assert_eq!(state.user_marked_added_at, None);
    assert_eq!(state.current_ip.as_deref(), Some("1.2.3.4"));
    fs::remove_dir_all(root).ok();
}

// ── 4.3 安全与输出契约 ───────────────────────────────────────────────────────

#[test]
fn outputs_state_and_receipts_never_contain_credentials() {
    let root = workspace("no-secrets");
    let fixture = WechatFixture::start(vec![
        r#"{"access_token":"TOKEN_SENTINEL_123","expires_in":7200}"#,
        DELETE_OK,
    ]);
    let output = run_binary(
        &root,
        &["delete-draft", "abc123"],
        &wechat_env(fixture.base(), "SECRET_SENTINEL_456"),
        None,
    );
    assert!(output.status.success());
    let state_raw = fs::read_to_string(state_path(&root)).expect("state file");
    for text in [
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
        state_raw,
    ] {
        assert!(!text.contains("SECRET_SENTINEL_456"));
        assert!(!text.contains("TOKEN_SENTINEL_123"));
    }

    let fixture = WechatFixture::start(vec![IP_BLOCKED]);
    let output = run_binary(
        &root,
        &["--json", "delete-draft", "abc123"],
        &wechat_env(fixture.base(), "SECRET_SENTINEL_789"),
        None,
    );
    assert_eq!(output.status.code(), Some(78));
    let state_raw = fs::read_to_string(state_path(&root)).expect("state file");
    for text in [
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
        state_raw,
    ] {
        assert!(!text.contains("SECRET_SENTINEL_789"));
    }
    fs::remove_dir_all(root).ok();
}

#[test]
fn command_name_for_argv_ignores_help_pages() {
    assert_eq!(
        moonpub::whitelist_runtime::command_name_for_argv(&encoded_args(&[
            "delete-draft",
            "--help"
        ])),
        None
    );
    assert_eq!(
        moonpub::whitelist_runtime::command_name_for_argv(&encoded_args(&[
            "--articles",
            "/tmp",
            "delete-draft",
            "abc123"
        ])),
        Some("delete-draft")
    );
}

// ── 7.2 退化入口：不新增命令，清空状态走文档指引 ─────────────────────────────

#[test]
fn clear_docs_match_file_paths() {
    let state_rel = WhitelistStateStore::new("")
        .state_path()
        .to_string_lossy()
        .replace('\\', "/");
    let receipts_rel = WhitelistReceiptStore::new("")
        .receipts_path()
        .to_string_lossy()
        .replace('\\', "/");

    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (doc, clear_words) in [
        ("README.md", &["delete", "remove"][..]),
        ("README_zh.md", &["删除"][..]),
        ("docs/COMMANDS.md", &["delete", "remove"][..]),
        ("docs/COMMANDS_ZH.md", &["删除"][..]),
    ] {
        let text =
            fs::read_to_string(repo_root.join(doc)).unwrap_or_else(|e| panic!("read {doc}: {e}"));
        assert!(text.contains(&state_rel), "{doc} must name {state_rel}");
        assert!(
            text.contains(&receipts_rel),
            "{doc} must name {receipts_rel}"
        );
        assert!(
            clear_words.iter().any(|word| text.contains(word)),
            "{doc} must document how to clear the state file"
        );
    }

    let help_root = workspace("clear-docs-help");
    for command in ["doctor", "wechat-health"] {
        let output = run_binary(&help_root, &["help", command, "--json"], &[], None);
        assert!(
            output.status.success(),
            "help {command} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            text.contains(&state_rel),
            "help {command} must name {state_rel}"
        );
        assert!(
            text.contains("delete"),
            "help {command} must name the clearing action"
        );
    }
    fs::remove_dir_all(&help_root).ok();

    // 按文档删除状态文件：诊断回到无观测，回执仍在。
    let root = workspace("clear-behavior");
    let state_store = WhitelistStateStore::new(&root);
    state_store
        .record_block(Some("1.2.3.4"), 40164, "push", 100)
        .expect("seed blocked state");
    let receipt_store = WhitelistReceiptStore::new(&root);
    receipt_store
        .append_receipt(&BrowserAssistReceipt::initial(
            "wechat-whitelist",
            "1.2.3.4",
            100,
        ))
        .expect("seed receipt");
    fs::remove_file(state_path(&root)).expect("delete state file");

    assert!(matches!(state_store.load(), StateLoad::Missing));
    assert_eq!(receipt_store.load_receipts().len(), 1);
    let output = run_binary(&root, &["doctor", "--json"], &[], None);
    assert!(
        output.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let payload: serde_json::Value = serde_json::from_slice(&output.stdout).expect("doctor json");
    assert_eq!(payload["whitelist"]["state_readable"], true);
    assert_eq!(payload["whitelist"]["whitelist_blocked"], false);
    assert!(payload["whitelist"].get("current_ip").is_none());
    fs::remove_dir_all(root).ok();
}

trait ExpectErrAnyhow<T> {
    fn expect_err_anyhow(self) -> anyhow::Error;
}

impl<T> ExpectErrAnyhow<T> for Result<T, anyhow::Error> {
    fn expect_err_anyhow(self) -> anyhow::Error {
        match self {
            Ok(_) => panic!("expected error, got ok"),
            Err(error) => error,
        }
    }
}
