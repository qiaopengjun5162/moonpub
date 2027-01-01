//! 命令/路径/数据流护栏与脱敏的独立命令行入口（不新增 `moonpub` 子命令，见规格 §5 开放问题 4/5）。
//!
//! 声明式策略来自 `<articles>/.moonpub/policy.toml`：articles 根目录来自子命令前的
//! `--articles <dir>`（优先）或环境变量 `MOONPUB_ARTICLES`；两者都未指定时用内置默认策略。
//! 显式指定的策略文件存在但解析失败/取值非法时 fail-closed（退出码 3），只有文件不存在才回落默认。
//! `command` 判定消费策略的 `cmd_enabled` / `cmd_extra_deny`；`op` 判定消费 `allowed_ops` /
//! `amount_cap` 与敏感内容外发约束（`decide_with_policy`）；`policy tighten` 用当前策略校验
//! 提议策略只能收紧（`validate_tighten`），`policy status` 按三层门禁判定记录是否生效
//! （`PolicyRecord::is_effective`）。
//!
//! 退出码：0 = 放行或脱敏成功；1 = 阻断；2 = 复核；3 = 用法/输入错误或策略坏数据（非 0，绝不静默放行）。

use std::path::Path;
use std::process::ExitCode;

use moonpub::guard::{FlowStep, check_command_with_policy, check_file, check_flow, redact_pii};
use moonpub::policy::{
    Decision, OpKind, OperationRequest, Policy, decide_with_policy, validate_tighten,
};
use moonpub::policy_state::{PolicyRecord, PolicyStatus};

fn exit_code(decision: &Decision) -> u8 {
    match decision {
        Decision::Allow => 0,
        Decision::Block(_) => 1,
        Decision::Review(_) => 2,
    }
}

fn usage() -> &'static str {
    "用法：moonpub-guard [--articles <dir>] command <shell 命令> | file <操作> <路径> | flow <tool:detail>... | op <发布操作> [金额] [--private] | policy tighten <提议策略.toml> | policy status <状态记录.json> | redact <文本>"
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

/// 读取子命令的文件输入：读不到按用法/输入错误 fail-closed（不静默回落）。
fn read_input_file(path: &str, label: &str) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|err| format!("无法读取{label}「{path}」：{err}；{}", usage()))
}

/// 读取并严格解析提议策略：坏 TOML / 取值非法一律 Err（fail-closed）。
fn parse_proposed_policy(path: &str) -> Result<Policy, String> {
    let text = read_input_file(path, "提议策略文件")?;
    Policy::parse(&text)
        .map_err(|err| format!("提议策略解析失败（fail-closed）：{err}；{}", usage()))
}

/// 读取并解析状态记录 JSON：坏 JSON / 未知状态一律 Err（fail-closed）。
fn parse_policy_record(path: &str) -> Result<PolicyRecord, String> {
    let text = read_input_file(path, "状态记录")?;
    serde_json::from_str::<PolicyRecord>(&text)
        .map_err(|err| format!("状态记录 JSON 非法（fail-closed）：{err}；{}", usage()))
}

/// `policy tighten`：只收紧或相等放行；任一项放宽阻断并逐条点名放宽项。
fn policy_tighten_decision(current: &Policy, proposed: &Policy) -> Decision {
    match validate_tighten(current, proposed) {
        Ok(()) => Decision::Allow,
        Err(violations) => {
            let details: Vec<String> = violations.iter().map(ToString::to_string).collect();
            Decision::Block(format!(
                "策略变更放宽 {} 项：{}",
                details.len(),
                details.join("；")
            ))
        }
    }
}

/// `policy status`：三层门禁（active ∧ 证明引用非空 ∧ 回执绑定）齐才放行，否则阻断并列出缺失层。
fn policy_status_decision(record: &PolicyRecord) -> Decision {
    if record.is_effective() {
        return Decision::Allow;
    }
    let mut reasons = Vec::new();
    if record.status != PolicyStatus::Active {
        reasons.push(format!("状态为 {} 而非 active", record.status.as_str()));
    }
    if record
        .proof_ref
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
    {
        reasons.push("缺少证明引用".to_owned());
    }
    if !record.receipt_bound {
        reasons.push("回执未绑定当前版本".to_owned());
    }
    Decision::Block(format!("规则未生效：{}", reasons.join("；")))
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
        "policy" => match rest {
            [mode, path] if mode == "tighten" => Ok(Outcome::Decision(policy_tighten_decision(
                &policy,
                &parse_proposed_policy(path)?,
            ))),
            [mode, path] if mode == "status" => Ok(Outcome::Decision(policy_status_decision(
                &parse_policy_record(path)?,
            ))),
            [mode, ..] if mode == "tighten" || mode == "status" => Err(format!(
                "policy {mode} 需要且只接受一个文件参数；{}",
                usage()
            )),
            [mode, ..] => Err(format!("未知 policy 模式「{mode}」；{}", usage())),
            [] => Err(format!(
                "policy 需要 tighten 或 status 与一个文件参数；{}",
                usage()
            )),
        },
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

    #[test]
    fn policy_subcommand_consumes_tighten_validator_and_effective_gate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_str().expect("utf8 path");
        write_policy(
            dir.path(),
            "allowed_ops = [\"preview\"]\namount_cap = 2\ncmd_extra_deny = [\"production-db\"]\n",
        );
        let write_file = |name: &str, content: &str| -> String {
            let path = dir.path().join(name);
            std::fs::write(&path, content).expect("write fixture");
            path.to_str().expect("utf8 path").to_owned()
        };

        // 只收紧与相等都放行（降上限、加拒绝项都算收紧）；四类放宽逐项点名，同时放宽按项数汇总。
        let tighter = write_file(
            "tighter.toml",
            "allowed_ops = [\"preview\"]\namount_cap = 1\ncmd_extra_deny = [\"production-db\", \"prod-db\"]\n",
        );
        let allowed = decision(&argv(&["--articles", root, "policy", "tighten", &tighter]));
        assert!(allowed.is_allow(), "{allowed}");

        let raised = write_file(
            "raised.toml",
            "allowed_ops = [\"preview\"]\namount_cap = 5\ncmd_extra_deny = [\"production-db\"]\n",
        );
        let raised_decision = decision(&argv(&["--articles", root, "policy", "tighten", &raised]));
        assert!(raised_decision.is_block(), "{raised_decision}");
        assert!(
            raised_decision
                .to_string()
                .contains("amount_cap 由 2 升高为 5"),
            "{raised_decision}"
        );

        let added = write_file(
            "added.toml",
            "allowed_ops = [\"preview\", \"delete_draft\"]\namount_cap = 2\ncmd_extra_deny = [\"production-db\"]\n",
        );
        let added_decision = decision(&argv(&["--articles", root, "policy", "tighten", &added]));
        assert!(added_decision.is_block(), "{added_decision}");
        assert!(
            added_decision
                .to_string()
                .contains("allowed_ops 新增允许项：delete_draft"),
            "{added_decision}"
        );

        let disabled = write_file(
            "disabled.toml",
            "allowed_ops = [\"preview\"]\namount_cap = 2\ncmd_enabled = false\ncmd_extra_deny = [\"production-db\"]\n",
        );
        let disabled_decision =
            decision(&argv(&["--articles", root, "policy", "tighten", &disabled]));
        assert!(disabled_decision.is_block(), "{disabled_decision}");
        assert!(
            disabled_decision
                .to_string()
                .contains("cmd_enabled 由开改为关"),
            "{disabled_decision}"
        );

        let deny_removed = write_file(
            "deny_removed.toml",
            "allowed_ops = [\"preview\"]\namount_cap = 2\n",
        );
        let deny_decision = decision(&argv(&[
            "--articles",
            root,
            "policy",
            "tighten",
            &deny_removed,
        ]));
        assert!(deny_decision.is_block(), "{deny_decision}");
        assert!(
            deny_decision
                .to_string()
                .contains("cmd_extra_deny 移除拒绝项：production-db"),
            "{deny_decision}"
        );

        let all = write_file(
            "all.toml",
            "allowed_ops = [\"preview\", \"delete_draft\"]\namount_cap = 5\ncmd_enabled = false\n",
        );
        let all_decision = decision(&argv(&["--articles", root, "policy", "tighten", &all]));
        assert!(all_decision.is_block(), "{all_decision}");
        assert!(
            all_decision.to_string().contains("放宽 4 项"),
            "{all_decision}"
        );

        // 提议策略坏/缺、参数错误都 fail-closed。
        let bad_toml = write_file("bad.toml", "amount_cap = -1\n");
        let bad = run(
            &argv(&["--articles", root, "policy", "tighten", &bad_toml]),
            None,
        )
        .unwrap_err();
        assert!(bad.contains("提议策略解析失败"), "{bad}");
        let missing_proposed = dir
            .path()
            .join("missing.toml")
            .to_str()
            .expect("utf8 path")
            .to_owned();
        let missing_err = run(
            &argv(&["--articles", root, "policy", "tighten", &missing_proposed]),
            None,
        )
        .unwrap_err();
        assert!(
            missing_err.contains("无法读取提议策略文件"),
            "{missing_err}"
        );
        assert!(run(&argv(&["policy"]), None).is_err());
        assert!(run(&argv(&["policy", "tighten"]), None).is_err());
        assert!(run(&argv(&["policy", "tighten", "a", "b"]), None).is_err());
        assert!(run(&argv(&["policy", "unknown", "a"]), None).is_err());

        // 状态记录：三层门禁齐全放行，缺任一层阻断并点名，坏输入 fail-closed。
        let effective = write_file(
            "effective.json",
            r#"{"status":"active","proof_ref":"gate:policy","receipt_bound":true}"#,
        );
        let ok = decision(&argv(&["policy", "status", &effective]));
        assert!(ok.is_allow(), "{ok}");

        let missing_proof = write_file(
            "missing-proof.json",
            r#"{"status":"active","receipt_bound":true}"#,
        );
        let no_proof = decision(&argv(&["policy", "status", &missing_proof]));
        assert!(no_proof.is_block(), "{no_proof}");
        assert!(no_proof.to_string().contains("缺少证明引用"), "{no_proof}");

        let blank_proof = write_file(
            "blank-proof.json",
            r#"{"status":"active","proof_ref":"  ","receipt_bound":true}"#,
        );
        let blank = decision(&argv(&["policy", "status", &blank_proof]));
        assert!(blank.is_block(), "{blank}");
        assert!(blank.to_string().contains("缺少证明引用"), "{blank}");

        let stale = write_file(
            "stale.json",
            r#"{"status":"active","proof_ref":"gate:policy","receipt_bound":false}"#,
        );
        let stale_decision = decision(&argv(&["policy", "status", &stale]));
        assert!(stale_decision.is_block(), "{stale_decision}");
        assert!(
            stale_decision.to_string().contains("回执未绑定当前版本"),
            "{stale_decision}"
        );

        let draft = write_file("draft.json", r#"{"status":"draft"}"#);
        let draft_decision = decision(&argv(&["policy", "status", &draft]));
        assert!(draft_decision.is_block(), "{draft_decision}");
        assert!(
            draft_decision
                .to_string()
                .contains("状态为 draft 而非 active"),
            "{draft_decision}"
        );
        assert!(
            draft_decision.to_string().contains("缺少证明引用"),
            "{draft_decision}"
        );
        assert!(
            draft_decision.to_string().contains("回执未绑定当前版本"),
            "{draft_decision}"
        );

        let bad_json = write_file("bad.json", "{not json");
        let bad_record = run(&argv(&["policy", "status", &bad_json]), None).unwrap_err();
        assert!(bad_record.contains("状态记录 JSON 非法"), "{bad_record}");
        let unknown_status = write_file("unknown.json", r#"{"status":"bogus"}"#);
        assert!(run(&argv(&["policy", "status", &unknown_status]), None).is_err());
        let missing_record = dir
            .path()
            .join("missing.json")
            .to_str()
            .expect("utf8 path")
            .to_owned();
        let missing_record_err =
            run(&argv(&["policy", "status", &missing_record]), None).unwrap_err();
        assert!(
            missing_record_err.contains("无法读取状态记录"),
            "{missing_record_err}"
        );
        assert!(run(&argv(&["policy", "status"]), None).is_err());
        assert!(run(&argv(&["policy", "status", &effective, "extra"]), None).is_err());

        // 坏策略仍在本二进制统一入口先 fail-closed，policy 子命令也不静默放行。
        let bad_dir = tempfile::tempdir().expect("tempdir");
        let bad_root = bad_dir.path().to_str().expect("utf8 path");
        write_policy(bad_dir.path(), "amount_cap = -5\n");
        let err = run(
            &argv(&["--articles", bad_root, "policy", "status", &effective]),
            None,
        )
        .unwrap_err();
        assert!(err.contains("策略取值非法"), "{err}");
    }
}
