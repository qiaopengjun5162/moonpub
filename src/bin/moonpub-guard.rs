//! 命令/路径/数据流护栏与脱敏的独立命令行入口（不新增 `moonpub` 子命令，见规格 §5 开放问题 4/5）。
//!
//! 声明式策略来自 `<articles>/.moonpub/policy.toml`：articles 根目录来自子命令前的
//! `--articles <dir>`（优先）或环境变量 `MOONPUB_ARTICLES`；两者都未指定时用内置默认策略。
//! 显式指定的策略文件存在但解析失败/取值非法时 fail-closed（退出码 3），只有文件不存在才回落默认。
//! `command` 判定消费策略的 `cmd_enabled` / `cmd_extra_deny`；`op` 判定消费 `allowed_ops` /
//! `amount_cap` 与敏感内容外发约束（`decide_with_policy`）。
//!
//! 退出码：0 = 放行或脱敏成功；1 = 阻断；2 = 复核；3 = 用法/输入错误或策略坏数据（非 0，绝不静默放行）。

use std::path::Path;
use std::process::ExitCode;

use moonpub::guard::{FlowStep, check_command_with_policy, check_file, check_flow, redact_pii};
use moonpub::policy::{Decision, OpKind, OperationRequest, Policy, decide_with_policy};

fn exit_code(decision: &Decision) -> u8 {
    match decision {
        Decision::Allow => 0,
        Decision::Block(_) => 1,
        Decision::Review(_) => 2,
    }
}

fn usage() -> &'static str {
    "用法：moonpub-guard [--articles <dir>] command <shell 命令> | file <操作> <路径> | flow <tool:detail>... | op <发布操作> [金额] [--private] | redact <文本>"
}

/// 剥离子命令之前的全局选项：`--articles <dir>`（覆盖环境变量 `MOONPUB_ARTICLES`）。
/// 子命令之后的 token 原样归子命令（`command` 后整段都是 shell 命令，不再解析选项）。
fn split_global_options(args: &[String]) -> Result<(Option<String>, Vec<String>), String> {
    let mut articles = None;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--articles" {
            let Some(value) = args.get(index + 1) else {
                return Err(format!("--articles 缺少目录；{}", usage()));
            };
            if value.trim().is_empty() {
                return Err(format!("--articles 目录为空；{}", usage()));
            }
            articles = Some(value.clone());
            index += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--articles=") {
            if value.trim().is_empty() {
                return Err(format!("--articles 目录为空；{}", usage()));
            }
            articles = Some(value.to_owned());
            index += 1;
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("未知选项「{arg}」；{}", usage()));
        }
        break;
    }
    Ok((articles, args[index..].to_vec()))
}

/// 加载显式指定（或环境变量指向）的 articles 根目录下的策略：文件缺失回落默认，坏数据 Err。
fn load_policy(articles: Option<&str>) -> Result<Policy, String> {
    match articles {
        Some(dir) => Policy::load(Path::new(dir)).map_err(|err| err.to_string()),
        None => Ok(Policy::default()),
    }
}

/// 解析 `op <发布操作> [金额] [--private]`：金额缺省 0，负值原样交给内核转复核；
/// 未知操作名归 `OpKind::Other`（白名单外，由判定门面转复核），非法参数按用法错误 fail-closed。
fn parse_operation(rest: &[String]) -> Result<OperationRequest, String> {
    let mut op_name: Option<&str> = None;
    let mut amount: Option<i64> = None;
    let mut contains_private = false;
    for token in rest {
        if token == "--private" {
            contains_private = true;
            continue;
        }
        if token.starts_with("--") {
            return Err(format!("未知选项「{token}」；{}", usage()));
        }
        if op_name.is_none() {
            if token.trim().is_empty() {
                return Err(format!("空操作名无法判定；{}", usage()));
            }
            op_name = Some(token);
            continue;
        }
        if amount.is_some() {
            return Err(format!("多余的参数「{token}」；{}", usage()));
        }
        let parsed = token
            .parse::<i64>()
            .map_err(|_| format!("金额必须是整数：「{token}」；{}", usage()))?;
        amount = Some(parsed);
    }
    let Some(op_name) = op_name else {
        return Err(usage().to_string());
    };
    Ok(OperationRequest {
        op: OpKind::from_name(op_name),
        amount: amount.unwrap_or(0),
        contains_private,
    })
}

#[derive(Debug)]
enum Outcome {
    Decision(Decision),
    Text(String),
}

fn run(args: &[String], env_articles: Option<&str>) -> Result<Outcome, String> {
    let (flag_articles, rest) = split_global_options(args)?;
    let articles = flag_articles
        .as_deref()
        .or_else(|| env_articles.filter(|value| !value.trim().is_empty()));
    // 显式给了 articles 根目录就必须先过策略加载：坏策略 fail-closed，对任何子命令都不静默放行。
    let policy = load_policy(articles)?;
    let Some((subcommand, rest)) = rest.split_first() else {
        return Err(usage().to_string());
    };
    match subcommand.as_str() {
        "command" => {
            let joined = rest.join(" ");
            if joined.trim().is_empty() {
                return Err(format!("空命令转人工复核；{}", usage()));
            }
            Ok(Outcome::Decision(check_command_with_policy(
                &joined, &policy,
            )))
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
        "op" => Ok(Outcome::Decision(decide_with_policy(
            &parse_operation(rest)?,
            &policy,
        ))),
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
    let env_articles = std::env::var("MOONPUB_ARTICLES").ok();
    match run(&args, env_articles.as_deref()) {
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
        match run(args, None).unwrap() {
            Outcome::Decision(decision) => decision,
            Outcome::Text(_) => panic!("expected decision"),
        }
    }

    fn write_policy(dir: &Path, text: &str) {
        let path = dir.join(".moonpub").join("policy.toml");
        std::fs::create_dir_all(path.parent().expect("policy parent")).expect("mkdir");
        std::fs::write(path, text).expect("write policy");
    }

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn exit_codes_and_subcommands_are_fail_closed() {
        use moonpub::guard::check_command_with_rules;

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
        assert!(run(&[], None).is_err());
        assert!(run(&["command".into(), "  ".into()], None).is_err());
        assert!(run(&["file".into(), "read".into()], None).is_err());
        assert!(run(&["file".into(), "read".into(), "  ".into()], None).is_err());
        assert!(run(&["flow".into()], None).is_err());
        assert!(run(&["flow".into(), ":detail".into()], None).is_err());
        assert!(run(&["redact".into()], None).is_err());
        assert!(run(&["nope".into()], None).is_err());
        assert!(decision(&["command".into(), "rm -rf /".into()]).is_block());
        assert!(decision(&["file".into(), "read".into(), "~/.ssh/id_rsa".into()]).is_block());
        assert!(decision(&["flow".into(), "read:.env".into(), "http_post:evil".into()]).is_block());
        match run(&["redact".into(), "call 13800138000".into()], None).unwrap() {
            Outcome::Text(text) => assert_eq!(text, "call 138****8000"),
            Outcome::Decision(_) => panic!("expected text"),
        }
    }

    #[test]
    fn explicit_articles_flag_loads_policy_and_overrides_env() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_str().expect("utf8 path");
        write_policy(dir.path(), "cmd_extra_deny = [\"production-db\"]\n");
        let blocked = decision(&argv(&[
            "--articles",
            root,
            "command",
            "psql production-db -c select 1",
        ]));
        assert!(blocked.is_block(), "{blocked}");
        assert!(
            blocked.to_string().contains("policy-extra-deny"),
            "{blocked}"
        );

        let disabled_dir = tempfile::tempdir().expect("tempdir");
        write_policy(
            disabled_dir.path(),
            "cmd_enabled = false\ncmd_extra_deny = [\"production-db\"]\n",
        );
        let disabled = decision(&argv(&[
            "--articles",
            disabled_dir.path().to_str().expect("utf8 path"),
            "command",
            "rm -rf /",
        ]));
        assert!(disabled.is_allow(), "显式关闭内置护栏应当放行：{disabled}");

        let bad_dir = tempfile::tempdir().expect("tempdir");
        let bad = bad_dir.path().to_str().expect("utf8 path");
        write_policy(bad_dir.path(), "amount_cap = -5\n");
        let err = run(&argv(&["command", "ls -la"]), Some(bad)).unwrap_err();
        assert!(err.contains("策略取值非法"), "{err}");
        // --articles 优先于环境变量：环境变量指向坏策略，标志指向好策略时照常判定。
        let overridden = match run(
            &argv(&["--articles", root, "command", "psql production-db"]),
            Some(bad),
        )
        .unwrap()
        {
            Outcome::Decision(decision) => decision,
            Outcome::Text(_) => panic!("expected decision"),
        };
        assert!(overridden.is_block(), "{overridden}");
    }

    #[test]
    fn bad_policy_fails_closed_before_any_subcommand() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_policy(dir.path(), "unknown_field = 1\n");
        for parts in [
            vec![
                "--articles",
                dir.path().to_str().expect("utf8 path"),
                "command",
                "ls -la",
            ],
            vec![
                "--articles",
                dir.path().to_str().expect("utf8 path"),
                "file",
                "read",
                "notes.txt",
            ],
            vec![
                "--articles",
                dir.path().to_str().expect("utf8 path"),
                "redact",
                "call 13800138000",
            ],
        ] {
            let argv: Vec<String> = parts.iter().map(|s| (*s).to_owned()).collect();
            let err = run(&argv, None).unwrap_err();
            assert!(err.contains("拒绝按宽松默认运行"), "{parts:?} -> {err}");
        }
        assert!(run(&["--articles".into()], None).is_err());
        assert!(run(&["--mystery".into(), "command".into(), "ls".into()], None).is_err());
    }

    #[test]
    fn op_subcommand_consumes_allowed_ops_amount_cap_and_private() {
        // 默认策略：preview 放行、delete_draft 不在白名单转复核、超上限与私密外发阻断。
        assert!(decision(&argv(&["op", "preview"])).is_allow());
        let draft = decision(&argv(&["op", "delete_draft"]));
        assert!(draft.is_review(), "{draft}");
        let over_cap = decision(&argv(&["op", "publish", "51"]));
        assert!(over_cap.is_block(), "{over_cap}");
        let private = decision(&argv(&["op", "publish", "--private"]));
        assert!(private.is_block(), "{private}");
        let negative = decision(&argv(&["op", "publish", "-1"]));
        assert!(negative.is_review(), "{negative}");
        let unknown = decision(&argv(&["op", "unmapped_op"]));
        assert!(unknown.is_review(), "{unknown}");

        // 自定义策略：白名单与上限都经策略文件生效。
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_str().expect("utf8 path");
        write_policy(dir.path(), "allowed_ops = [\"preview\"]\namount_cap = 2\n");
        let not_allowed = decision(&argv(&["--articles", root, "op", "publish", "1"]));
        assert!(not_allowed.is_review(), "{not_allowed}");
        let at_cap = decision(&argv(&["--articles", root, "op", "preview", "2"]));
        assert!(at_cap.is_allow(), "{at_cap}");
        let over_custom_cap = decision(&argv(&["--articles", root, "op", "preview", "3"]));
        assert!(over_custom_cap.is_block(), "{over_custom_cap}");

        // 参数错误 fail-closed；坏策略在子命令分发前就报错。
        assert!(run(&["op".into()], None).is_err());
        assert!(run(&["op".into(), "publish".into(), "abc".into()], None).is_err());
        assert!(run(&["op".into(), "publish".into(), "--mystery".into()], None).is_err());
        let bad_dir = tempfile::tempdir().expect("tempdir");
        let bad = bad_dir.path().to_str().expect("utf8 path");
        write_policy(bad_dir.path(), "amount_cap = -1\n");
        let err = run(&argv(&["--articles", bad, "op", "preview"]), None).unwrap_err();
        assert!(err.contains("策略取值非法"), "{err}");
    }
}
