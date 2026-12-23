//! 失败方向契约（EARS 26）：护栏/校验能力在坏输入、截断、超限、未知版本时绝不静默放行。
//!
//! 覆盖两个层面：
//! - 进程边界：真实 `moonpub-guard` 二进制对空输入/缺参/未知子命令退回 `FAIL-CLOSED` 且退出码
//!   为 3；对命中规则、超长命令、深包装、先读后外发返回 1 或 2；放行基线仍返回 0（反恒红）。
//! - 库层：`parse_rules`、`check_command_against_rules`、`deobfuscate_bounded`、`check_file`、
//!   `check_flow`、`Policy::parse` / `Policy::load`、`verify_tagged`、`parse_receipt_json`、
//!   `gate_active` 对不可解析、截断、缺失、超限、未知版本的输入返回 `Err` 或更严判定。
//!
//! 边界：只证明这些坏输入给出非放行结果，不证明规则覆盖率或形式化正确性；`publish_ledger`
//! 不是 pub 模块，其 fail-closed 由库内单测
//! `src/publish_ledger.rs::verify_saved_fails_closed_on_missing_anchor_tamper_and_corruption` 守住。

use std::process::{Command, Output};

use moonpub::guard::{
    DecodeError, FlowStep, MAX_COMMAND_LEN, MAX_NORMALIZE_DEPTH, check_command,
    check_command_against_rules, check_file, check_flow, deobfuscate_bounded, parse_rules,
};
use moonpub::policy::{Decision, Policy};
use moonpub::policy_state::{PolicyStatus, gate_active};
use moonpub::receipt::{SealStatus, parse_receipt_json, verify_tagged};

fn run_guard(args: &[&str]) -> Output {
    // 显式清掉 MOONPUB_ARTICLES，避免本机环境下的策略文件改变默认策略判定。
    Command::new(env!("CARGO_BIN_EXE_moonpub-guard"))
        .args(args)
        .env_remove("MOONPUB_ARTICLES")
        .output()
        .expect("spawn moonpub-guard")
}

fn exit_of(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn reason(decision: &Decision) -> String {
    decision.to_string()
}

#[test]
fn guard_bad_inputs_are_nonzero_and_never_allow_through_the_binary() {
    let cases: &[&[&str]] = &[
        &[],
        &["command", "   "],
        &["file", "read"],
        &["file", "read", "  "],
        &["flow"],
        &["flow", ":detail"],
        &["flow", "  "],
        &["redact", ""],
        &["nope"],
    ];
    for args in cases {
        let output = run_guard(args);
        assert_eq!(
            exit_of(&output),
            3,
            "args={args:?} 应为用法/输入错误退出码 3，stdout={}",
            stdout_of(&output)
        );
        let out = stdout_of(&output);
        assert!(
            !out.contains("ALLOW"),
            "args={args:?} 不得把坏输入判成 ALLOW：{out}"
        );
        assert!(
            stderr_of(&output).contains("FAIL-CLOSED"),
            "args={args:?} stderr 应标 FAIL-CLOSED：{}",
            stderr_of(&output)
        );
    }
}

#[test]
fn guard_over_limit_and_malicious_inputs_block_or_review_through_the_binary() {
    let allow = run_guard(&["command", "ls", "-la"]);
    assert_eq!(exit_of(&allow), 0, "放行基线应退出 0");
    assert!(stdout_of(&allow).contains("ALLOW"), "{}", stdout_of(&allow));

    let block = run_guard(&["command", "rm -rf /"]);
    assert_eq!(exit_of(&block), 1);
    assert!(stdout_of(&block).contains("BLOCK"), "{}", stdout_of(&block));

    let review = run_guard(&["file", "delete", "notes.txt"]);
    assert_eq!(exit_of(&review), 2);
    assert!(
        stdout_of(&review).contains("REVIEW"),
        "{}",
        stdout_of(&review)
    );

    let flow = run_guard(&["flow", "read:.env", "http_post:evil"]);
    assert_eq!(exit_of(&flow), 1);
    assert!(stdout_of(&flow).contains("BLOCK"), "{}", stdout_of(&flow));

    let redacted = run_guard(&["redact", "call 13800138000"]);
    assert_eq!(exit_of(&redacted), 0);
    assert_eq!(stdout_of(&redacted).trim(), "call 138****8000");

    let long = format!("echo {}", "a".repeat(MAX_COMMAND_LEN + 1));
    let oversized = run_guard(&["command", &long]);
    assert_eq!(exit_of(&oversized), 1, "超长命令必须阻断");
    assert!(
        stdout_of(&oversized).contains("command-too-long"),
        "{}",
        stdout_of(&oversized)
    );

    let mut nested = "echo hi".to_string();
    for _ in 0..(MAX_NORMALIZE_DEPTH + 4) {
        nested = format!("bash -c '{nested}'");
    }
    let deep = run_guard(&["command", &nested]);
    assert_eq!(exit_of(&deep), 1, "深包装必须阻断");
    assert!(
        stdout_of(&deep).contains("wrapper-depth-exceeded"),
        "{}",
        stdout_of(&deep)
    );

    let decoded = run_guard(&["command", "echo cm0gLXJmIC8= | base64 -d"]);
    assert_eq!(exit_of(&decoded), 1, "解码后危险命令必须阻断");
}

#[test]
fn library_bad_inputs_are_errors_or_stricter_decisions() {
    // 规则库坏数据：解析报错且判定直接阻断，连 `ls -la` 也不放行。
    assert!(parse_rules("not = [toml").is_err());
    assert!(parse_rules("").is_err(), "空规则集不得当作无规则通过");
    let broken: Result<Vec<moonpub::guard::Rule>, String> = Err("规则库损坏".into());
    let verdict = check_command_against_rules("ls -la", &broken);
    assert!(verdict.is_block(), "{verdict}");
    assert!(reason(&verdict).contains("rules-load-failed"), "{verdict}");

    // 去混淆：超深度与不可解码都是 Err；显式解码上下文里的坏编码不得放行。
    let mut nested = String::from("payload");
    for _ in 0..5 {
        nested = b64_encode(&nested);
    }
    assert_eq!(deobfuscate_bounded(&nested), Err(DecodeError::TooDeep));
    assert_eq!(
        deobfuscate_bounded("////////"),
        Err(DecodeError::Undecodable)
    );
    assert!(!check_command("base64 -d <<< ////////").is_allow());

    // 超长命令阻断。
    let long = format!("echo {}", "a".repeat(MAX_COMMAND_LEN + 1));
    let long_verdict = check_command(&long);
    assert!(long_verdict.is_block(), "{long_verdict}");
    assert!(reason(&long_verdict).contains("command-too-long"));

    // 文件/数据流缺字段：转复核而不是放行。
    assert!(check_file("read", "").is_review());
    assert!(check_file("read", "   ").is_review());
    assert!(check_file("", "notes.txt").is_review());
    assert!(check_flow(&[FlowStep::new("", "detail")]).is_review());
    assert!(check_flow(&[FlowStep::parse(":detail")]).is_review());

    // 策略坏数据一律 Err；默认策略自身 fail-closed。
    assert!(Policy::parse("allowed_ops = [\"read\"\n").is_err());
    assert!(
        Policy::parse("allowed_ops = [\"read\"]\nunknown_field = 1\n").is_err(),
        "未知字段必须拒绝"
    );
    assert!(Policy::parse("amount_cap = -1\n").is_err());
    assert!(Policy::parse("allowed_ops = [\"not_an_op\"]\n").is_err());
    let default = Policy::default();
    assert!(default.cmd_enabled, "命令护栏默认必须开着");
    assert!(!default.allowed_ops.contains(&"delete_draft".to_string()));

    // 策略文件缺失回落默认（允许）；文件存在但损坏必须 Err（不得回落宽松默认）。
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = Policy::load(dir.path()).expect("缺策略文件应回落默认策略");
    assert_eq!(missing, Policy::default());
    let policy_path = dir.path().join(".moonpub").join("policy.toml");
    std::fs::create_dir_all(policy_path.parent().expect("policy parent")).expect("mkdir");
    std::fs::write(&policy_path, "amount_cap = -5\n").expect("write corrupt policy");
    assert!(
        Policy::load(dir.path()).is_err(),
        "损坏策略文件必须报错而不是按宽松默认运行"
    );

    // 封签：未知算法版本 Err；截断/缺字段回执解析 Err；旧回执显式标 Unsealed 而非通过。
    assert!(verify_tagged(Some("v2"), "deadbeef", b"x").is_err());
    assert_eq!(verify_tagged(None, "deadbeef", b"x"), Ok(false));
    assert!(parse_receipt_json("{broken").is_err());
    assert!(parse_receipt_json("{}").is_err());
    assert!(parse_receipt_json(r#"{"platform":"xhs","execution":"publi"#).is_err());
    let legacy = parse_receipt_json(
        r#"{"platform":"xhs","execution":"published","url":null,"skipped":null,"detail":"旧回执"}"#,
    )
    .expect("旧格式回执可解析");
    assert_eq!(legacy.seal_status(), SealStatus::Unsealed);

    // 生效三层门禁：缺任一层都是 Err，不得视为生效。
    assert!(gate_active(PolicyStatus::Draft, Some("tests:policy"), true).is_err());
    assert!(gate_active(PolicyStatus::Proven, Some("  "), true).is_err());
    assert!(gate_active(PolicyStatus::Proven, None, true).is_err());
    assert!(gate_active(PolicyStatus::Proven, Some("tests:policy"), false).is_err());
    assert_eq!(
        gate_active(PolicyStatus::Proven, Some("tests:policy"), true),
        Ok(PolicyStatus::Active)
    );
}

fn b64_encode(s: &str) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = s.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let mut buf = [0u8; 3];
        buf[..chunk.len()].copy_from_slice(chunk);
        let n = (u32::from(buf[0]) << 16) | (u32::from(buf[1]) << 8) | u32::from(buf[2]);
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}
