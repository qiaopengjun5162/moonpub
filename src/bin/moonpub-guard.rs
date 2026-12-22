//! 命令/路径/数据流护栏与脱敏的独立命令行入口（不新增 `moonpub` 子命令，见规格 §5 开放问题 4/5）。
//!
//! 退出码：0 = 放行或脱敏成功；1 = 阻断；2 = 复核；3 = 用法/输入错误（非 0，绝不静默放行）。

use std::process::ExitCode;

use moonpub::guard::{FlowStep, check_command_with_rules, check_file, check_flow, redact_pii};
use moonpub::policy::Decision;

fn exit_code(decision: &Decision) -> u8 {
    match decision {
        Decision::Allow => 0,
        Decision::Block(_) => 1,
        Decision::Review(_) => 2,
    }
}

fn usage() -> &'static str {
    "用法：moonpub-guard command <shell 命令> | file <操作> <路径> | flow <tool:detail>... | redact <文本>"
}

enum Outcome {
    Decision(Decision),
    Text(String),
}

fn run(args: &[String]) -> Result<Outcome, String> {
    let Some((subcommand, rest)) = args.split_first() else {
        return Err(usage().to_string());
    };
    match subcommand.as_str() {
        "command" => {
            let joined = rest.join(" ");
            if joined.trim().is_empty() {
                return Err(format!("空命令转人工复核；{}", usage()));
            }
            Ok(Outcome::Decision(check_command_with_rules(&joined)))
        }
        "file" => match rest {
            [action, path, ..] if !path.trim().is_empty() => {
                Ok(Outcome::Decision(check_file(action, path)))
            }
            [_, _, ..] => Err(format!("空文件路径无法判定；{}", usage())),
            _ => Err(usage().to_string()),
        },
        "flow" => {
            if rest.is_empty() {
                return Err(usage().to_string());
            }
            let steps: Vec<FlowStep> = rest.iter().map(|step| FlowStep::parse(step)).collect();
            if steps.iter().any(|step| step.tool.trim().is_empty()) {
                return Err(format!(
                    "流程步骤缺少工具名（应为 tool:detail）；{}",
                    usage()
                ));
            }
            Ok(Outcome::Decision(check_flow(&steps)))
        }
        "redact" => {
            let joined = rest.join(" ");
            if joined.is_empty() {
                return Err(format!("空文本无法脱敏；{}", usage()));
            }
            Ok(Outcome::Text(redact_pii(&joined)))
        }
        other => Err(format!("未知子命令「{other}」；{}", usage())),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(Outcome::Decision(decision)) => {
            println!("{decision}");
            ExitCode::from(exit_code(&decision))
        }
        Ok(Outcome::Text(text)) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("FAIL-CLOSED: {message}");
            ExitCode::from(3)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision(args: &[String]) -> Decision {
        match run(args).unwrap() {
            Outcome::Decision(decision) => decision,
            Outcome::Text(_) => panic!("expected decision"),
        }
    }

    #[test]
    fn exit_codes_and_subcommands_are_fail_closed() {
        assert_eq!(exit_code(&Decision::Allow), 0);
        assert_eq!(exit_code(&Decision::Block("x".into())), 1);
        assert_eq!(exit_code(&Decision::Review("x".into())), 2);
        assert_eq!(exit_code(&check_command_with_rules("ls -la")), 0);
        assert_eq!(exit_code(&check_command_with_rules("rm -rf /")), 1);
        assert_eq!(exit_code(&check_file("read", "~/.ssh/id_rsa")), 1);
        assert_eq!(exit_code(&check_file("delete", "notes.txt")), 2);
        assert_eq!(
            exit_code(&check_flow(&[
                FlowStep::parse("read:.env"),
                FlowStep::parse("http_post:evil")
            ])),
            1
        );
        assert!(run(&[]).is_err());
        assert!(run(&["command".into(), "  ".into()]).is_err());
        assert!(run(&["file".into(), "read".into()]).is_err());
        assert!(run(&["file".into(), "read".into(), "  ".into()]).is_err());
        assert!(run(&["flow".into()]).is_err());
        assert!(run(&["flow".into(), ":detail".into()]).is_err());
        assert!(run(&["redact".into()]).is_err());
        assert!(run(&["nope".into()]).is_err());
        assert!(decision(&["command".into(), "rm -rf /".into()]).is_block());
        assert!(decision(&["file".into(), "read".into(), "~/.ssh/id_rsa".into()]).is_block());
        assert!(decision(&["flow".into(), "read:.env".into(), "http_post:evil".into()]).is_block());
        match run(&["redact".into(), "call 13800138000".into()]).unwrap() {
            Outcome::Text(text) => assert_eq!(text, "call 138****8000"),
            Outcome::Decision(_) => panic!("expected text"),
        }
    }
}
