//! 40164 运行时状态记录与受限一次性确认重试（命令/入口层）。
//!
//! 职责边界：
//! - `wechat.rs` 只生产错误，不知道 TTY、命令或本地状态；
//! - `wechat_whitelist` 保持零内部依赖的纯叶子；
//! - 这里把「40164 失败/真实成功事实写入本地状态」「仅 TTY 且非 `--json` 的
//!   `BeforeSideEffects` 一次性确认重试」做成可注入、可单测的小函数，供
//!   `src/main.rs` 调用。
//!
//! 状态写入永远不是主命令成功与否的条件：写/锁失败只返回一行给调用方
//! 打到 stderr 的脱敏提示，主命令 stdout/JSON 与退出码保持原样。

use std::io::{BufRead, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::{Config, WECHAT_CHANNEL_COMMANDS, resolve_channel};
use crate::error::AppError;
use crate::wechat_whitelist::{Channel, WhitelistStateStore, WhitelistStoreError};

/// 唯一一次确认提示文案（只在 TTY 且非 `--json` 时出现）。
pub const RETRY_PROMPT: &str = "已加入白名单后重试一次？[y/N]（m：仅记录“我已加白”，不重试） ";

/// 用户在 40164 确认提示里的选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    /// `y` / `yes`：对同一操作再调用一次（最多一次）。
    Retry,
    /// `m`：只记录“我已加白”的时间戳，不解除阻塞、不重试。
    MarkAdded,
    /// 其余输入（含回车、`n`、EOF、读失败）：不重试。
    Decline,
}

/// `y`/`yes` 视为确认；`m` 视为已加白标记；其余一律不重试。
pub fn parse_confirmation(answer: &str) -> Confirmation {
    match answer.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => Confirmation::Retry,
        "m" => Confirmation::MarkAdded,
        _ => Confirmation::Decline,
    }
}

/// 写提示并读一行；EOF / 读失败 / IO 写失败都不 panic，一律当「否」。
pub fn prompt_confirmation(
    prompt: &str,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
) -> Confirmation {
    let _ = write!(output, "{prompt}");
    let _ = output.flush();
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) | Err(_) => Confirmation::Decline,
        Ok(_) => parse_confirmation(&line),
    }
}

/// 提示 I/O 注入点：生产实现写 stderr、读 stdin，测试注入脚本化答案。
pub trait PromptIo {
    fn ask(&mut self, prompt: &str) -> Confirmation;
}

/// 真实终端：提示写 stderr（文本模式 stdout 保持为空），答案从 stdin 读。
pub struct StderrPromptIo;

impl PromptIo for StderrPromptIo {
    fn ask(&mut self, prompt: &str) -> Confirmation {
        let stdin = std::io::stdin();
        let mut input = stdin.lock();
        let stderr = std::io::stderr();
        let mut output = stderr.lock();
        prompt_confirmation(prompt, &mut input, &mut output)
    }
}

/// 该错误是否允许进入一次性确认重试：只认 `BeforeSideEffects` 的 40164。
pub fn is_confirmed_retry_candidate(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<AppError>(),
        Some(AppError::WechatIpWhitelist { phase, .. }) if phase.allows_confirmed_retry()
    )
}

/// 只有交互终端（stdin/stdout 均为 TTY）且非 `--json` 才允许提示。
pub fn should_prompt_retry(error: &anyhow::Error, is_tty: bool, json: bool) -> bool {
    is_tty && !json && is_confirmed_retry_candidate(error)
}

/// 驱动一次性确认重试所需的上下文与回调。
pub struct RetryControl<'a> {
    pub is_tty: bool,
    pub json: bool,
    pub io: &'a mut dyn PromptIo,
    /// 用户选 `m` 时调用；只写“我已加白”时间戳，不解除阻塞、不重试。
    pub on_mark_added: &'a mut dyn FnMut(&AppError),
}

/// 对同一操作至多重试一次。
///
/// - 首次失败若不在可重试阶段 / 非 TTY / `--json`，直接返回原错误（零提示零重试）；
/// - 用户确认 `y` 才再调用一次，第二次失败无论结果如何都不再提示；
/// - 用户选 `m` 只触发 `on_mark_added` 后返回原错误；
/// - 不改变原参数（如 `--publish`）语义，重试使用同一 `attempt` 闭包。
pub fn run_with_confirmed_retry<T, F>(
    control: &mut RetryControl<'_>,
    mut attempt: F,
) -> Result<T, anyhow::Error>
where
    F: FnMut() -> Result<T, anyhow::Error>,
{
    let first = attempt();
    let error = match first {
        Ok(value) => return Ok(value),
        Err(error) => error,
    };
    if !should_prompt_retry(&error, control.is_tty, control.json) {
        return Err(error);
    }
    match control.io.ask(RETRY_PROMPT) {
        Confirmation::Retry => attempt(),
        Confirmation::MarkAdded => {
            if let Some(app_error) = error.downcast_ref::<AppError>() {
                (control.on_mark_added)(app_error);
            }
            Err(error)
        }
        Confirmation::Decline => Err(error),
    }
}

/// Unix epoch 秒（本地状态统一时间格式，不引入额外时间依赖）。
pub fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn state_failure_notice(error: &WhitelistStoreError) -> String {
    match error {
        WhitelistStoreError::LockTimeout { .. } => "状态未记录（并发占用）".to_owned(),
        other => format!("状态未记录：{other}"),
    }
}

/// 本次 argv 对应的命令名（与 `error/v1.command` 同源）。
///
/// `--help` / `-h` 触发的帮助页不算业务命令（避免 `push --help` 被记成一次成功调用）。
pub fn command_name_for_argv(argv: &[String]) -> Option<&str> {
    if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
        return None;
    }
    crate::protocol::infer_command(argv)
}

/// 与命令层一致的配置读取：没有 `--config` 时退回默认配置。
pub fn load_config_for_state(path: Option<&Path>) -> Config {
    path.and_then(|path| Config::load(path).ok())
        .unwrap_or_default()
}

/// 40164 失败时写本地状态。返回 `Some(notice)` 表示写入失败，调用方只打 stderr。
pub fn record_block_on_failure(
    root: &Path,
    error: &anyhow::Error,
    command: Option<&str>,
    now: u64,
) -> Option<String> {
    let Some(AppError::WechatIpWhitelist {
        errcode,
        current_ip,
        ..
    }) = error.downcast_ref::<AppError>()
    else {
        return None;
    };
    WhitelistStateStore::new(root)
        .record_block(
            current_ip.as_deref(),
            *errcode,
            command.unwrap_or("unknown"),
            now,
        )
        .err()
        .map(|error| state_failure_notice(&error))
}

/// 仅对通道矩阵内且解析为 appsecret 的命令，在真实成功后记录成功事实。
///
/// cookie 通道、只读诊断命令（`doctor`/`wechat-health`）及非微信命令都不触碰状态。
pub fn record_success_for_command(
    root: &Path,
    cfg: &Config,
    env_auth_method: Option<&str>,
    command: &str,
    now: u64,
) -> Option<String> {
    let known = WECHAT_CHANNEL_COMMANDS
        .iter()
        .copied()
        .find(|name| *name == command)?;
    if resolve_channel(cfg, env_auth_method, known).resolved_channel != Channel::Appsecret {
        return None;
    }
    WhitelistStateStore::new(root)
        .record_success(known, now)
        .err()
        .map(|error| state_failure_notice(&error))
}

/// 用户选 `m` 时只写 `user_marked_added_at`；不解除 `whitelist_blocked`。
pub fn record_mark_added(root: &Path, now: u64) -> Option<String> {
    WhitelistStateStore::new(root)
        .record_user_marked_added(now)
        .err()
        .map(|error| state_failure_notice(&error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::mock_wechat::MockWechat;
    use crate::test_helpers::{create_file, temp_root};
    use crate::wechat::WechatClient;
    use crate::wechat_whitelist::FailurePhase;
    use std::collections::VecDeque;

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

    fn whitelist_error(phase: FailurePhase) -> anyhow::Error {
        anyhow::Error::new(AppError::WechatIpWhitelist {
            errcode: 40164,
            current_ip: Some("1.2.3.4".to_owned()),
            message: "get_access_token errcode=40164: invalid ip 1.2.3.4, not in whitelist"
                .to_owned(),
            phase,
        })
    }

    fn image_request(images: &[std::path::PathBuf]) -> crate::wechat_image::ImagePostRequest<'_> {
        crate::wechat_image::ImagePostRequest {
            images,
            title: "周末",
            text: "正文",
            to: None,
            publish: false,
            ai_generated: false,
        }
    }

    #[test]
    fn prompt_confirmation_reads_y_m_and_eof() {
        let mut output = Vec::new();
        let mut input = std::io::Cursor::new(b"y\n".to_vec());
        assert_eq!(
            prompt_confirmation(RETRY_PROMPT, &mut input, &mut output),
            Confirmation::Retry
        );
        assert!(String::from_utf8_lossy(&output).contains("[y/N]"));

        let mut input = std::io::Cursor::new(b" M \n".to_vec());
        let mut output = Vec::new();
        assert_eq!(
            prompt_confirmation(RETRY_PROMPT, &mut input, &mut output),
            Confirmation::MarkAdded
        );

        let mut input = std::io::Cursor::new(Vec::new());
        let mut output = Vec::new();
        assert_eq!(
            prompt_confirmation(RETRY_PROMPT, &mut input, &mut output),
            Confirmation::Decline
        );
    }

    #[test]
    fn token_phase_40164_confirmed_retry_succeeds_without_duplicate_side_effects() {
        let root = temp_root("wl-runtime-retry-ok").unwrap();
        let img = root.join("photo.jpg");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");
        let mock = MockWechat::start([
            r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4, not in whitelist"}"#,
            r#"{"access_token":"TOK","expires_in":7200}"#,
            r#"{"errcode":0,"media_id":"IMG_1"}"#,
            r#"{"errcode":0,"media_id":"DRAFT_1"}"#,
            r#"{"errcode":0,"errmsg":"ok"}"#,
            r#"{"errcode":0,"publish_id":"PUB_1"}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());
        let images = vec![img];
        let mut attempts = 0;
        let mut io = ScriptedIo::new(&["y\n"]);
        let mut on_mark_added = |_: &AppError| panic!("mark-added must not fire for y");
        let mut control = RetryControl {
            is_tty: true,
            json: false,
            io: &mut io,
            on_mark_added: &mut on_mark_added,
        };

        let outcome = run_with_confirmed_retry(&mut control, || {
            attempts += 1;
            let publish_request = crate::wechat_image::ImagePostRequest {
                images: &images,
                title: "周末",
                text: "正文",
                to: Some("wxid_1"),
                publish: true,
                ai_generated: false,
            };
            crate::wechat_image::run_image_post_with(
                &client,
                &drafts,
                Some("wxid_1"),
                publish_request,
            )
            .map_err(anyhow::Error::from)
        })
        .expect("second attempt succeeds");

        assert_eq!(attempts, 2);
        assert_eq!(io.prompts.len(), 1);
        assert_eq!(outcome.draft_media_id, "DRAFT_1");
        assert_eq!(outcome.preview_to.as_deref(), Some("wxid_1"));
        assert_eq!(outcome.publish_id.as_deref(), Some("PUB_1"));
        let requests = mock.wait_for(6);
        let paths: Vec<&str> = requests.iter().map(|request| request.path()).collect();
        assert_eq!(
            paths,
            vec![
                "/cgi-bin/token",
                "/cgi-bin/token",
                "/cgi-bin/material/add_material",
                "/cgi-bin/draft/add",
                "/cgi-bin/message/mass/preview",
                "/cgi-bin/freepublish/submit",
            ],
            "a token-phase 40164 must not repeat upload/draft/preview/publish after confirmation"
        );
        assert_eq!(mock.request_count(), 6);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn second_40164_never_prompts_again_and_never_replays_further() {
        let root = temp_root("wl-runtime-retry-twice").unwrap();
        let img = root.join("photo.jpg");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");
        let mock = MockWechat::start([
            r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4, not in whitelist"}"#,
            r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4, not in whitelist"}"#,
            r#"{"access_token":"MUST_NOT_BE_USED","expires_in":7200}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());
        let images = vec![img];
        let mut attempts = 0;
        let mut io = ScriptedIo::new(&["y\n", "y\n"]);
        let mut on_mark_added = |_: &AppError| panic!("mark-added must not fire for y");
        let mut control = RetryControl {
            is_tty: true,
            json: false,
            io: &mut io,
            on_mark_added: &mut on_mark_added,
        };

        let error = run_with_confirmed_retry(&mut control, || {
            attempts += 1;
            crate::wechat_image::run_image_post_with(&client, &drafts, None, image_request(&images))
                .map_err(anyhow::Error::from)
        })
        .expect_err("second 40164 must fail");

        assert!(matches!(
            error.downcast_ref::<AppError>(),
            Some(AppError::WechatIpWhitelist { .. })
        ));
        assert_eq!(attempts, 2, "at most one confirmed retry");
        assert_eq!(io.prompts.len(), 1, "second failure must not prompt again");
        assert_eq!(mock.request_count(), 2);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn after_side_effects_40164_never_prompts_or_retries() {
        let root = temp_root("wl-runtime-after-side-effects").unwrap();
        let img = root.join("photo.jpg");
        create_file(&img, "").unwrap();
        let drafts = root.join("drafts");
        let mock = MockWechat::start([
            r#"{"access_token":"TOK","expires_in":7200}"#,
            r#"{"errcode":40164,"errmsg":"invalid ip 1.2.3.4, not in whitelist"}"#,
            r#"{"errcode":0,"media_id":"MUST_NOT_BE_USED"}"#,
        ]);
        let client = WechatClient::with_base_url("app", "secret", mock.base_url());
        let images = vec![img];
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
            crate::wechat_image::run_image_post_with(&client, &drafts, None, image_request(&images))
                .map_err(anyhow::Error::from)
        })
        .expect_err("mid-flow 40164 must fail without retry");

        assert!(matches!(
            error.downcast_ref::<AppError>(),
            Some(AppError::WechatIpWhitelist {
                phase: FailurePhase::AfterSideEffects,
                ..
            })
        ));
        assert_eq!(attempts, 1);
        assert!(io.prompts.is_empty());
        assert_eq!(mock.request_count(), 2, "upload failure must not replay");
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn state_helpers_soft_fail_and_never_touch_non_wechat_commands() {
        let root = temp_root("wl-runtime-helpers").unwrap();
        let cfg = Config::default();
        assert!(
            record_success_for_command(&root, &cfg, None, "doctor", 1).is_none(),
            "doctor is read-only"
        );
        assert!(
            record_success_for_command(&root, &cfg, Some("cookie"), "push", 1).is_none(),
            "cookie channel must not clear appsecret blocked state"
        );
        assert!(
            !root.join(".moonpub").exists(),
            "skipped commands must not create state"
        );
        assert!(record_success_for_command(&root, &cfg, None, "push", 7).is_none());
        let state = match WhitelistStateStore::new(&root).load() {
            crate::wechat_whitelist::StateLoad::Loaded(state) => state,
            other => panic!("expected loaded state, got {other:?}"),
        };
        assert!(!state.whitelist_blocked);
        assert_eq!(state.last_success_at, Some(7));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn write_failure_returns_a_notice_instead_of_panicking() {
        let root = temp_root("wl-runtime-write-fail").unwrap();
        create_file(&root.join(".moonpub"), "not a directory").unwrap();
        let notice = record_mark_added(&root, 1).expect("write failure must be reported");
        assert!(notice.contains("状态未记录"));
        let notice = record_block_on_failure(
            &root,
            &whitelist_error(FailurePhase::BeforeSideEffects),
            Some("push"),
            1,
        )
        .expect("write failure must be reported");
        assert!(notice.contains("状态未记录"));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn parse_confirmation_accepts_only_documented_answers() {
        for retry in ["y", "Y", "yes", " YES ", "y\n"] {
            assert_eq!(parse_confirmation(retry), Confirmation::Retry, "{retry}");
        }
        for mark in ["m", " M ", "m\n"] {
            assert_eq!(parse_confirmation(mark), Confirmation::MarkAdded, "{mark}");
        }
        for decline in ["", "n", "no", "maybe", "ym", "1"] {
            assert_eq!(
                parse_confirmation(decline),
                Confirmation::Decline,
                "{decline}"
            );
        }
    }

    #[test]
    fn should_prompt_retry_requires_tty_non_json_and_retry_candidate() {
        let candidate = whitelist_error(FailurePhase::BeforeSideEffects);
        let late = whitelist_error(FailurePhase::AfterSideEffects);
        let other = anyhow::anyhow!("network glitch");
        assert!(should_prompt_retry(&candidate, true, false));
        assert!(!should_prompt_retry(&candidate, true, true));
        assert!(!should_prompt_retry(&candidate, false, false));
        assert!(!should_prompt_retry(&candidate, false, true));
        assert!(!should_prompt_retry(&late, true, false));
        assert!(!should_prompt_retry(&other, true, false));
        assert!(is_confirmed_retry_candidate(&candidate));
        assert!(!is_confirmed_retry_candidate(&late));
        assert!(!is_confirmed_retry_candidate(&other));
    }

    #[test]
    fn run_with_confirmed_retry_covers_success_decline_and_mark_added() {
        {
            let mut io = ScriptedIo::new(&[]);
            let mut on_mark = |_: &AppError| panic!("success must not mark added");
            let mut control = RetryControl {
                is_tty: true,
                json: false,
                io: &mut io,
                on_mark_added: &mut on_mark,
            };
            let mut attempts = 0;
            let ok = run_with_confirmed_retry(&mut control, || {
                attempts += 1;
                Ok::<u32, anyhow::Error>(7)
            })
            .expect("first success returns without prompting");
            assert_eq!(ok, 7);
            assert_eq!(attempts, 1);
            assert!(io.prompts.is_empty());
        }
        {
            let mut io = ScriptedIo::new(&["n\n"]);
            let mut on_mark = |_: &AppError| panic!("decline must not mark added");
            let mut control = RetryControl {
                is_tty: true,
                json: false,
                io: &mut io,
                on_mark_added: &mut on_mark,
            };
            let mut attempts = 0;
            let error = run_with_confirmed_retry(&mut control, || {
                attempts += 1;
                Err::<u32, anyhow::Error>(whitelist_error(FailurePhase::BeforeSideEffects))
            })
            .expect_err("decline must surface the original error");
            assert!(matches!(
                error.downcast_ref::<AppError>(),
                Some(AppError::WechatIpWhitelist { .. })
            ));
            assert_eq!(attempts, 1);
            assert_eq!(io.prompts.len(), 1);
            assert_eq!(io.prompts[0], RETRY_PROMPT);
        }
        {
            let mut io = ScriptedIo::new(&["m\n"]);
            let mut marks: Vec<String> = Vec::new();
            {
                let mut on_mark = |error: &AppError| marks.push(format!("{error}"));
                let mut control = RetryControl {
                    is_tty: true,
                    json: false,
                    io: &mut io,
                    on_mark_added: &mut on_mark,
                };
                let mut attempts = 0;
                let error = run_with_confirmed_retry(&mut control, || {
                    attempts += 1;
                    Err::<u32, anyhow::Error>(whitelist_error(FailurePhase::BeforeSideEffects))
                })
                .expect_err("mark-added must surface the original error");
                assert!(matches!(
                    error.downcast_ref::<AppError>(),
                    Some(AppError::WechatIpWhitelist { .. })
                ));
                assert_eq!(attempts, 1);
                assert_eq!(io.prompts.len(), 1);
            }
            assert_eq!(marks.len(), 1);
            assert!(marks[0].contains("40164"), "{marks:?}");
        }
    }

    #[test]
    fn epoch_and_command_name_helpers_are_conservative() {
        assert!(epoch_secs() > 1_600_000_000);
        let argv =
            |args: &[&str]| -> Vec<String> { args.iter().map(|arg| (*arg).to_owned()).collect() };
        assert_eq!(
            command_name_for_argv(&argv(&["push", "a.md"])),
            Some("push")
        );
        assert_eq!(
            command_name_for_argv(&argv(&["--config", "moonpub.toml", "push"])),
            Some("push")
        );
        assert_eq!(command_name_for_argv(&argv(&["push", "--help"])), None);
        assert_eq!(command_name_for_argv(&argv(&["push", "-h"])), None);
        assert_eq!(command_name_for_argv(&argv(&[])), None);
        assert_eq!(
            state_failure_notice(&WhitelistStoreError::LockTimeout { waited_ms: 150 }),
            "状态未记录（并发占用）"
        );
        let other = state_failure_notice(&WhitelistStoreError::Validation("bad".to_owned()));
        assert!(other.contains("状态未记录"), "{other}");
        assert!(other.contains("bad"), "{other}");
    }

    #[test]
    fn load_config_for_state_reads_file_and_falls_back_to_default() {
        let root = temp_root("wl-runtime-config").unwrap();
        let cfg_path = root.join("moonpub.toml");
        create_file(&cfg_path, "[wechat]\nauthor = \"WL Author\"\n").unwrap();
        let loaded = load_config_for_state(Some(&cfg_path));
        assert_eq!(loaded.wechat_author.as_deref(), Some("WL Author"));
        assert_ne!(loaded, Config::default());
        assert_eq!(
            load_config_for_state(Some(&root.join("missing.toml"))),
            Config::default()
        );
        assert_eq!(load_config_for_state(None), Config::default());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn state_helpers_record_block_mark_added_and_ignore_other_errors() {
        let root = temp_root("wl-runtime-block").unwrap();
        let other = anyhow::anyhow!("network glitch");
        assert!(record_block_on_failure(&root, &other, Some("push"), 1).is_none());
        assert!(
            !root.join(".moonpub").exists(),
            "non-whitelist errors must not create state"
        );
        let notice = record_block_on_failure(
            &root,
            &whitelist_error(FailurePhase::BeforeSideEffects),
            None,
            13,
        );
        assert!(notice.is_none());
        let state = match WhitelistStateStore::new(&root).load() {
            crate::wechat_whitelist::StateLoad::Loaded(state) => state,
            other => panic!("expected loaded state, got {other:?}"),
        };
        assert!(state.whitelist_blocked);
        assert_eq!(state.current_ip.as_deref(), Some("1.2.3.4"));
        assert_eq!(state.last_errcode, Some(40164));
        assert_eq!(state.last_observed_at, Some(13));
        assert_eq!(state.last_command.as_deref(), Some("unknown"));

        assert!(record_mark_added(&root, 21).is_none());
        let state = match WhitelistStateStore::new(&root).load() {
            crate::wechat_whitelist::StateLoad::Loaded(state) => state,
            other => panic!("expected loaded state, got {other:?}"),
        };
        assert_eq!(state.user_marked_added_at, Some(21));
        assert!(
            state.whitelist_blocked,
            "mark-added must not clear blocking"
        );
        std::fs::remove_dir_all(root).ok();
    }
}
