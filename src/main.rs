use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use moonpub::app::run;
use moonpub::cli::Options;
use moonpub::error::AppError;
use moonpub::whitelist_runtime::{
    RetryControl, StderrPromptIo, command_name_for_argv, epoch_secs, load_config_for_state,
    record_block_on_failure, record_mark_added, record_success_for_command,
    run_with_confirmed_retry,
};

fn main() -> ExitCode {
    load_dotenv();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match execute(&args) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            // Only callers that explicitly opted into JSON get a machine-readable
            // failure. Text mode keeps stdout empty and stderr human-readable.
            // 缺 `--yes` 的越权拒绝走它自己的外信封（`action=refused_needs_confirmation`）：
            // `error/v1` 的顶层键集合是冻结契约，不能往里加字段。
            if args.iter().any(|arg| arg == "--json") {
                let refusal = error
                    .downcast_ref::<AppError>()
                    .and_then(AppError::refusal_json);
                match refusal {
                    Some(payload) => println!("{payload}"),
                    None => println!("{}", moonpub::protocol::error_json(&args, &error)),
                }
            }
            // 与 std 给 `Result<(), E: Debug>` 的终止实现逐字一致（`Error: {err:?}`
            // 加一个换行），只把退出码换成按失败分类的那个。写失败不 panic：
            // stderr 被关掉时，报错本身不该再炸一次。
            let _ = writeln!(std::io::stderr(), "Error: {error:?}");
            ExitCode::from(moonpub::protocol::error_exit_code(&error))
        }
    }
}

/// Parse and run in one place, so parse failures and runtime failures both go
/// through the same error-reporting path.
///
/// 40164 的本地状态记录与 TTY 一次性确认重试也只在本层发生：状态写失败只往
/// stderr 打一行“状态未记录”，不改主命令 stdout/JSON 与退出码。
fn execute(args: &[String]) -> anyhow::Result<String> {
    let options = Options::parse(args.iter().cloned())?;
    let command = command_name_for_argv(args);
    let config = load_config_for_state(options.config.as_deref());
    let env_auth = std::env::var("WECHAT_AUTH_METHOD").ok();
    let is_tty = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let state_root = Path::new("");
    let mut io = StderrPromptIo;
    let mut on_mark_added = |_: &AppError| match record_mark_added(state_root, epoch_secs()) {
        Some(notice) => write_notice(&notice),
        None => write_notice("已记录“我已加白”（不解除白名单阻塞；重新运行原命令验证是否生效）"),
    };
    let mut control = RetryControl {
        is_tty,
        json: options.json,
        io: &mut io,
        on_mark_added: &mut on_mark_added,
    };
    let mut attempt = || {
        let result = run(&options).map_err(anyhow::Error::from);
        match &result {
            Ok(_) => {
                if let Some(name) = command
                    && let Some(notice) = record_success_for_command(
                        state_root,
                        &config,
                        env_auth.as_deref(),
                        name,
                        epoch_secs(),
                    )
                {
                    write_notice(&notice);
                }
            }
            Err(error) => {
                if let Some(notice) =
                    record_block_on_failure(state_root, error, command, epoch_secs())
                {
                    write_notice(&notice);
                }
            }
        }
        result
    };
    run_with_confirmed_retry(&mut control, &mut attempt)
}

/// 状态提示只写 stderr；stdout/JSON 与退出码不受影响。
fn write_notice(notice: &str) {
    let _ = writeln!(std::io::stderr(), "{notice}");
}

/// Load `.env` files from cwd and `~/.moonpub.env`.
/// Never overwrites existing env vars — the user's shell always wins.
fn load_dotenv() {
    let mut candidates = vec![PathBuf::from(".env")];
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join(".moonpub.env"));
    }
    for path in &candidates {
        if let Ok(content) = std::fs::read_to_string(path) {
            apply_dotenv_pairs(&parse_dotenv(&content));
        }
    }
}

/// 把 dotenv 文本解析成 `(key, value)` 序列（保留行序）：空行与 `#` 注释跳过，
/// 无 `=` 的行跳过，value 去掉首尾空白与双引号。
fn parse_dotenv(content: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, val)) = line.split_once('=') {
            let key = key.trim();
            let val = val.trim().trim_matches('"').trim();
            pairs.push((key.to_owned(), val.to_owned()));
        }
    }
    pairs
}

/// 把解析出的键值写进进程环境；已存在的变量（shell 导出或更早的 `.env` 行）不覆盖。
fn apply_dotenv_pairs(pairs: &[(String, String)]) {
    for (key, val) in pairs {
        // 显式优先级守卫：shell 已导出或更早的 .env 行已设置的变量不被覆盖；
        // 按文件顺序应用，所以重复键总是第一行生效。
        if std::env::var(key).is_ok() {
            continue;
        }
        // SAFETY: we have not spawned any threads yet, this runs before CLI parsing
        unsafe {
            std::env::set_var(key, val);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 记录-回放对账：在隔离的 cwd 与 HOME 下真实跑 `load_dotenv`，把输出录成表。
    /// 覆盖：cwd `.env` 解析、`$HOME/.moonpub.env` 兜底、重复键第一行生效、
    /// shell 已有变量不被覆盖、引号与空白修剪、无 `=` 行跳过。
    #[test]
    fn load_dotenv_matches_the_recorded_golden_table() {
        let root = tempfile::tempdir().unwrap();
        let cwd = root.path().join("cwd");
        let home = root.path().join("home");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            cwd.join(".env"),
            "# comment\n\nMOONPUB_DOTENV_TEST_A = \"from cwd\"\nMOONPUB_DOTENV_TEST_B=first\nMOONPUB_DOTENV_TEST_B=second\nMOONPUB_DOTENV_TEST_C=  spaced  \nNO_EQUALS_LINE\nMOONPUB_DOTENV_TEST_PRESET=from file\n",
        )
        .unwrap();
        std::fs::write(
            home.join(".moonpub.env"),
            "MOONPUB_DOTENV_TEST_A=from home\nMOONPUB_DOTENV_TEST_H=\"home only\"\n",
        )
        .unwrap();

        let keys = [
            "MOONPUB_DOTENV_TEST_A",
            "MOONPUB_DOTENV_TEST_B",
            "MOONPUB_DOTENV_TEST_C",
            "MOONPUB_DOTENV_TEST_H",
            "MOONPUB_DOTENV_TEST_PRESET",
        ];
        for key in keys {
            // SAFETY: 本测试是 bin 里唯一的测试，且 nextest 每个测试独立进程。
            unsafe { std::env::remove_var(key) };
        }
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::set_var("MOONPUB_DOTENV_TEST_PRESET", "from shell");
            std::env::set_current_dir(&cwd).unwrap();
        }

        load_dotenv();

        let got: Vec<(&str, Option<String>)> =
            keys.iter().map(|k| (*k, std::env::var(k).ok())).collect();
        let got_refs: Vec<(&str, Option<&str>)> =
            got.iter().map(|(k, v)| (*k, v.as_deref())).collect();
        let expected: Vec<(&str, Option<&str>)> = vec![
            ("MOONPUB_DOTENV_TEST_A", Some("from cwd")),
            ("MOONPUB_DOTENV_TEST_B", Some("first")),
            ("MOONPUB_DOTENV_TEST_C", Some("spaced")),
            ("MOONPUB_DOTENV_TEST_H", Some("home only")),
            ("MOONPUB_DOTENV_TEST_PRESET", Some("from shell")),
        ];
        assert_eq!(got_refs, expected);
        assert_eq!(
            std::env::var("MOONPUB_DOTENV_TEST_PRESET").as_deref(),
            Ok("from shell"),
            "shell 已导出的变量不得被 .env 覆盖"
        );
        assert_eq!(
            std::env::var("MOONPUB_DOTENV_TEST_B").as_deref(),
            Ok("first"),
            "重复键按文件顺序第一行生效"
        );
        assert!(std::env::var("NO_EQUALS_LINE").is_err());
    }
}
