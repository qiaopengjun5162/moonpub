//! CLI 输出契约增量纯校验（吸收 quicknode qn「退出码 5=需确认、非 TTY 自动
//! JSON、stdout/stderr 分流」形状）。
//!
//! 只借形状，不引依赖、不复制上游代码；上游未逐行核验。
//! 现状：退出码正本 `protocol/error.rs`（0/1/2/65/66/69/77/78，5 未占用），
//! 需确认拒绝已有 refusal_json 信封但退出码借道 2；本模块只定增量契约，
//! 不改 main 接线。`agent_cli_contract` 把 5 写成「外部」与真实口径不一致，
//! 接线时须同步修正为「需人工确认」。

/// 需人工确认的专属退出码：与用法错误 2 区分，Agent 只看 `$?` 即可分支。
pub const CONFIRMATION_EXIT_CODE: i32 = 5;
/// 已占用/预留的稳定退出码集合（protocol 现有 + 5 预留确认）。
pub const KNOWN_EXIT_CODES: &[i32] = &[0, 1, 2, 5, 65, 66, 69, 77, 78];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Json,
    Human,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeDecision {
    pub mode: OutputMode,
    /// 显式人类格式却在非 TTY 输出时为 true：须向 stderr 警告。
    pub warn_human_in_pipe: bool,
}

/// 输出模式判定：显式 `--json` 恒 JSON；未指定时非 TTY 自动 JSON、TTY 人类。
pub fn decide_output_mode(stdout_is_tty: bool, json_flag: bool, human_flag: bool) -> ModeDecision {
    if json_flag {
        return ModeDecision {
            mode: OutputMode::Json,
            warn_human_in_pipe: false,
        };
    }
    if human_flag {
        return ModeDecision {
            mode: OutputMode::Human,
            warn_human_in_pipe: !stdout_is_tty,
        };
    }
    if stdout_is_tty {
        ModeDecision {
            mode: OutputMode::Human,
            warn_human_in_pipe: false,
        }
    } else {
        ModeDecision {
            mode: OutputMode::Json,
            warn_human_in_pipe: false,
        }
    }
}

/// 退出码映射校验：需确认必须为 5，非确认不得占用 5，未知码拒绝。
pub fn validate_exit_code(confirmation_required: bool, exit_code: i32) -> Result<(), Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    if !KNOWN_EXIT_CODES.contains(&exit_code) {
        errors.push(format!("exit code {exit_code} is not a known stable code"));
    }
    if confirmation_required && exit_code != CONFIRMATION_EXIT_CODE {
        errors.push(format!(
            "confirmation required must exit {CONFIRMATION_EXIT_CODE}, got {exit_code}"
        ));
    }
    if !confirmation_required && exit_code == CONFIRMATION_EXIT_CODE {
        errors.push("exit code 5 is reserved for confirmation required".into());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmationFlow {
    pub stdout_is_tty: bool,
    pub mode: OutputMode,
    /// 确认提示实际写入的通道："stderr" / "stdout" / "none"。
    pub prompt_channel: String,
    pub interactive_prompt: bool,
    pub stdout_payload: String,
    pub exit_code: i32,
}

/// 确认流程分流校验：提示只走 stderr、非 TTY 不交互提问、
/// JSON 模式 stdout 为带 refused_needs_confirmation 的单 JSON 对象。
pub fn validate_confirmation_flow(flow: &ConfirmationFlow) -> Result<(), Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    if let Err(mut code_errors) = validate_exit_code(true, flow.exit_code) {
        errors.append(&mut code_errors);
    }
    if flow.prompt_channel == "stdout" {
        errors.push("confirmation prompt must go to stderr, not stdout".into());
    }
    if flow.interactive_prompt && !flow.stdout_is_tty {
        errors.push("non-TTY must not prompt interactively; exit 5 instead".into());
    }
    if flow.mode == OutputMode::Json {
        let payload = flow.stdout_payload.trim();
        let single_object =
            payload.starts_with('{') && payload.ends_with('}') && !payload.contains('\n');
        if !single_object {
            errors.push("JSON mode stdout must be a single JSON object".into());
        }
        if !payload.contains("refused_needs_confirmation") {
            errors.push("JSON mode stdout must carry action=refused_needs_confirmation".into());
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub fn validate_no_bypass(bypass: bool) -> Result<(), Vec<String>> {
    if bypass {
        Err(vec![
            "bypass confirmation/output contract is never allowed".into(),
        ])
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow() -> ConfirmationFlow {
        ConfirmationFlow {
            stdout_is_tty: false,
            mode: OutputMode::Json,
            prompt_channel: "stderr".into(),
            interactive_prompt: false,
            stdout_payload: "{\"action\":\"refused_needs_confirmation\"}".into(),
            exit_code: CONFIRMATION_EXIT_CODE,
        }
    }

    #[test]
    fn json_flag_always_json() {
        let decision = decide_output_mode(true, true, false);
        assert_eq!(decision.mode, OutputMode::Json);
        assert!(!decision.warn_human_in_pipe);
    }

    #[test]
    fn non_tty_auto_json() {
        let decision = decide_output_mode(false, false, false);
        assert_eq!(decision.mode, OutputMode::Json);
    }

    #[test]
    fn tty_defaults_human() {
        let decision = decide_output_mode(true, false, false);
        assert_eq!(decision.mode, OutputMode::Human);
        assert!(!decision.warn_human_in_pipe);
    }

    #[test]
    fn explicit_human_in_pipe_warns() {
        let decision = decide_output_mode(false, false, true);
        assert_eq!(decision.mode, OutputMode::Human);
        assert!(decision.warn_human_in_pipe);
    }

    #[test]
    fn confirmation_must_exit_five() {
        assert!(validate_exit_code(true, 5).is_ok());
        assert!(validate_exit_code(true, 2).is_err());
        assert!(validate_exit_code(true, 0).is_err());
    }

    #[test]
    fn five_reserved_and_unknown_codes_rejected() {
        assert!(validate_exit_code(false, 5).is_err());
        assert!(validate_exit_code(false, 3).is_err());
        assert!(validate_exit_code(false, 65).is_ok());
        assert!(validate_exit_code(false, 1).is_ok());
    }

    #[test]
    fn valid_confirmation_flow_passes() {
        assert!(validate_confirmation_flow(&flow()).is_ok());
    }

    #[test]
    fn prompt_on_stdout_rejected() {
        let mut bad = flow();
        bad.prompt_channel = "stdout".into();
        assert!(validate_confirmation_flow(&bad).is_err());
    }

    #[test]
    fn non_tty_interactive_prompt_rejected() {
        let mut bad = flow();
        bad.interactive_prompt = true;
        assert!(validate_confirmation_flow(&bad).is_err());
    }

    #[test]
    fn json_stdout_shape_and_bypass_rejected() {
        let mut bad = flow();
        bad.stdout_payload = "please confirm?".into();
        assert!(validate_confirmation_flow(&bad).is_err());
        let mut wrong_action = flow();
        wrong_action.stdout_payload = "{\"action\":\"published\"}".into();
        assert!(validate_confirmation_flow(&wrong_action).is_err());
        assert!(validate_no_bypass(true).is_err());
        assert!(validate_no_bypass(false).is_ok());
    }
}
