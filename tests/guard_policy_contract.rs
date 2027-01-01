//! 声明式策略接入 `moonpub-guard` 的真实二进制契约。
//!
//! 覆盖：未给 articles 时使用内置默认策略；articles 根目录缺 `.moonpub/policy.toml` 时回落默认；
//! `cmd_extra_deny` 附加拒绝项阻断、`cmd_enabled = false` 显式跳过内置护栏但附加拒绝仍生效；
//! 坏策略（负上限、未知字段）对任何子命令都 fail-closed 退出 3；`MOONPUB_ARTICLES` 回落与
//! `--articles` 显式覆盖（优先级）；`op` 子命令按 `allowed_ops` / `amount_cap` 与私密内容外发约束判定；
//! `policy tighten` 校验只能收紧、`policy status` 按三层门禁判定是否生效。
//!
//! 边界：只证明策略文件经真实 CLI 被读取并影响 `command` 判定，不证明规则覆盖率，也不构成
//! 形式化验证；`Policy` 的库层严格解析由 `tests/fail_direction_contract.rs` 与 `src/policy.rs`
//! 单测覆盖。

use std::path::Path;
use std::process::{Command, Output};

fn run_guard(args: &[&str], env_articles: Option<&Path>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_moonpub-guard"));
    command.args(args);
    match env_articles {
        Some(dir) => {
            command.env("MOONPUB_ARTICLES", dir);
        }
        None => {
            command.env_remove("MOONPUB_ARTICLES");
        }
    }
    command.output().expect("spawn moonpub-guard")
}

fn write_policy(dir: &Path, text: &str) {
    let path = dir.join(".moonpub").join("policy.toml");
    std::fs::create_dir_all(path.parent().expect("policy parent")).expect("mkdir");
    std::fs::write(path, text).expect("write policy");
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

#[test]
fn default_policy_and_missing_policy_file_match_builtin_rules() {
    let allow = run_guard(&["command", "ls", "-la"], None);
    assert_eq!(exit_of(&allow), 0, "{}", stderr_of(&allow));
    assert!(stdout_of(&allow).contains("ALLOW"), "{}", stdout_of(&allow));

    let block = run_guard(&["command", "rm", "-rf", "/"], None);
    assert_eq!(exit_of(&block), 1);
    assert!(stdout_of(&block).contains("BLOCK"), "{}", stdout_of(&block));

    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().to_str().expect("utf8 path");
    let allow = run_guard(&["--articles", root, "command", "ls -la"], None);
    assert_eq!(
        exit_of(&allow),
        0,
        "缺 policy.toml 应回落默认策略：{}",
        stderr_of(&allow)
    );
    let block = run_guard(&["--articles", root, "command", "rm -rf /"], None);
    assert_eq!(exit_of(&block), 1, "默认策略下 rm -rf / 必须阻断");
}

#[test]
fn policy_extra_deny_blocks_and_disabled_guards_skip_builtin_rules() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().to_str().expect("utf8 path");
    write_policy(dir.path(), "cmd_extra_deny = [\"production-db\"]\n");

    let blocked = run_guard(
        &[
            "--articles",
            root,
            "command",
            "psql production-db -c 'select 1'",
        ],
        None,
    );
    assert_eq!(exit_of(&blocked), 1, "{}", stdout_of(&blocked));
    assert!(
        stdout_of(&blocked).contains("BLOCK"),
        "{}",
        stdout_of(&blocked)
    );
    assert!(
        stdout_of(&blocked).contains("policy-extra-deny"),
        "{}",
        stdout_of(&blocked)
    );

    let allow = run_guard(&["--articles", root, "command", "ls -la"], None);
    assert_eq!(exit_of(&allow), 0, "{}", stderr_of(&allow));

    let disabled_dir = tempfile::tempdir().expect("tempdir");
    let disabled_root = disabled_dir.path().to_str().expect("utf8 path");
    write_policy(
        disabled_dir.path(),
        "cmd_enabled = false\ncmd_extra_deny = [\"production-db\"]\n",
    );
    let allow = run_guard(&["--articles", disabled_root, "command", "rm -rf /"], None);
    assert_eq!(
        exit_of(&allow),
        0,
        "cmd_enabled=false 显式跳过内置护栏：{}",
        stdout_of(&allow)
    );
    let blocked = run_guard(
        &["--articles", disabled_root, "command", "psql production-db"],
        None,
    );
    assert_eq!(
        exit_of(&blocked),
        1,
        "附加拒绝项在 cmd_enabled=false 时仍生效：{}",
        stdout_of(&blocked)
    );
}

#[test]
fn corrupt_policy_fails_closed_for_every_subcommand() {
    for bad in [
        "amount_cap = -5\n",
        "unknown_field = 1\n",
        "allowed_ops = [\"not_an_op\"]\n",
    ] {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().to_str().expect("utf8 path");
        write_policy(dir.path(), bad);
        for args in [
            vec!["--articles", root, "command", "ls -la"],
            vec!["--articles", root, "file", "read", "notes.txt"],
            vec!["--articles", root, "redact", "call 13800138000"],
        ] {
            let output = run_guard(&args, None);
            assert_eq!(
                exit_of(&output),
                3,
                "坏策略 {bad:?} 对 {args:?} 必须退出 3，stdout={}",
                stdout_of(&output)
            );
            assert!(
                !stdout_of(&output).contains("ALLOW"),
                "坏策略不得静默放行：{args:?} -> {}",
                stdout_of(&output)
            );
            assert!(
                stderr_of(&output).contains("FAIL-CLOSED"),
                "stderr 应标 FAIL-CLOSED：{}",
                stderr_of(&output)
            );
        }
    }
    let missing = run_guard(&["--articles"], None);
    assert_eq!(exit_of(&missing), 3);
    assert!(stderr_of(&missing).contains("FAIL-CLOSED"));
}

#[test]
fn env_falls_back_and_explicit_flag_overrides_it() {
    let bad_dir = tempfile::tempdir().expect("tempdir");
    write_policy(bad_dir.path(), "amount_cap = -5\n");
    let err = run_guard(&["command", "ls -la"], Some(bad_dir.path()));
    assert_eq!(
        exit_of(&err),
        3,
        "环境变量指向坏策略时应 fail-closed：{}",
        stdout_of(&err)
    );
    assert!(stderr_of(&err).contains("FAIL-CLOSED"));

    let good_dir = tempfile::tempdir().expect("tempdir");
    let good_root = good_dir.path().to_str().expect("utf8 path");
    write_policy(good_dir.path(), "cmd_extra_deny = [\"production-db\"]\n");
    let overridden = run_guard(
        &["--articles", good_root, "command", "psql production-db"],
        Some(bad_dir.path()),
    );
    assert_eq!(
        exit_of(&overridden),
        1,
        "--articles 应覆盖坏环境变量：{}",
        stderr_of(&overridden)
    );
    assert!(stdout_of(&overridden).contains("policy-extra-deny"));

    let ok = run_guard(
        &["--articles", good_root, "command", "ls -la"],
        Some(bad_dir.path()),
    );
    assert_eq!(exit_of(&ok), 0, "{}", stderr_of(&ok));
}

#[test]
fn op_subcommand_wires_allowed_ops_amount_cap_and_private_content() {
    // 默认策略（无 articles）：preview 放行、delete_draft 转复核、超上限与私密外发阻断。
    let allow = run_guard(&["op", "preview"], None);
    assert_eq!(exit_of(&allow), 0, "{}", stderr_of(&allow));
    assert!(stdout_of(&allow).contains("ALLOW"), "{}", stdout_of(&allow));

    let draft = run_guard(&["op", "delete_draft"], None);
    assert_eq!(exit_of(&draft), 2, "{}", stdout_of(&draft));
    assert!(
        stdout_of(&draft).contains("REVIEW"),
        "{}",
        stdout_of(&draft)
    );

    let over_cap = run_guard(&["op", "publish", "51"], None);
    assert_eq!(exit_of(&over_cap), 1, "{}", stdout_of(&over_cap));
    assert!(
        stdout_of(&over_cap).contains("超过策略上限"),
        "{}",
        stdout_of(&over_cap)
    );

    let private = run_guard(&["op", "publish", "--private"], None);
    assert_eq!(exit_of(&private), 1, "{}", stdout_of(&private));
    assert!(
        stdout_of(&private).contains("禁止外发"),
        "{}",
        stdout_of(&private)
    );

    let negative = run_guard(&["op", "publish", "-1"], None);
    assert_eq!(exit_of(&negative), 2, "{}", stdout_of(&negative));

    let usage = run_guard(&["op", "publish", "abc"], None);
    assert_eq!(exit_of(&usage), 3);
    assert!(stderr_of(&usage).contains("FAIL-CLOSED"));

    // 自定义策略文件：白名单与上限同时生效。
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().to_str().expect("utf8 path");
    write_policy(dir.path(), "allowed_ops = [\"preview\"]\namount_cap = 2\n");
    let not_allowed = run_guard(&["--articles", root, "op", "publish", "1"], None);
    assert_eq!(exit_of(&not_allowed), 2, "{}", stdout_of(&not_allowed));
    let at_cap = run_guard(&["--articles", root, "op", "preview", "2"], None);
    assert_eq!(exit_of(&at_cap), 0, "{}", stderr_of(&at_cap));
    let over_custom = run_guard(&["--articles", root, "op", "preview", "3"], None);
    assert_eq!(exit_of(&over_custom), 1, "{}", stdout_of(&over_custom));

    // 坏策略在读盘后、子命令分发前 fail-closed，op 也不能静默放行。
    let bad_dir = tempfile::tempdir().expect("tempdir");
    let bad_root = bad_dir.path().to_str().expect("utf8 path");
    write_policy(bad_dir.path(), "amount_cap = -5\n");
    let bad = run_guard(&["--articles", bad_root, "op", "preview"], None);
    assert_eq!(exit_of(&bad), 3, "{}", stdout_of(&bad));
    assert!(!stdout_of(&bad).contains("ALLOW"));
    assert!(stderr_of(&bad).contains("FAIL-CLOSED"));
}

#[test]
fn policy_subcommand_wires_tighten_and_effective_status() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().to_str().expect("utf8 path");
    write_policy(
        dir.path(),
        "allowed_ops = [\"preview\"]\namount_cap = 2\ncmd_extra_deny = [\"production-db\"]\n",
    );
    let write_fixture = |name: &str, content: &str| -> String {
        let path = dir.path().join(name);
        std::fs::write(&path, content).expect("write fixture");
        path.to_str().expect("utf8 path").to_owned()
    };

    let tighter = write_fixture(
        "tighter.toml",
        "allowed_ops = [\"preview\"]\namount_cap = 1\ncmd_extra_deny = [\"production-db\"]\n",
    );
    let allow = run_guard(&["--articles", root, "policy", "tighten", &tighter], None);
    assert_eq!(exit_of(&allow), 0, "{}", stderr_of(&allow));
    assert!(stdout_of(&allow).contains("ALLOW"), "{}", stdout_of(&allow));

    let looser = write_fixture(
        "looser.toml",
        "allowed_ops = [\"preview\", \"delete_draft\"]\namount_cap = 5\ncmd_enabled = false\n",
    );
    let block = run_guard(&["--articles", root, "policy", "tighten", &looser], None);
    assert_eq!(exit_of(&block), 1, "{}", stderr_of(&block));
    for needle in [
        "BLOCK",
        "放宽 4 项",
        "amount_cap 由 2 升高为 5",
        "allowed_ops 新增允许项：delete_draft",
        "cmd_enabled 由开改为关",
        "cmd_extra_deny 移除拒绝项：production-db",
    ] {
        assert!(
            stdout_of(&block).contains(needle),
            "缺 {needle}：{}",
            stdout_of(&block)
        );
    }

    let bad_proposed = write_fixture("bad.toml", "amount_cap = -1\n");
    let bad = run_guard(
        &["--articles", root, "policy", "tighten", &bad_proposed],
        None,
    );
    assert_eq!(exit_of(&bad), 3, "{}", stdout_of(&bad));
    assert!(!stdout_of(&bad).contains("ALLOW"));
    assert!(stderr_of(&bad).contains("FAIL-CLOSED"));

    let missing_proposed = dir.path().join("missing.toml");
    let missing = run_guard(
        &[
            "--articles",
            root,
            "policy",
            "tighten",
            missing_proposed.to_str().expect("utf8 path"),
        ],
        None,
    );
    assert_eq!(exit_of(&missing), 3, "{}", stdout_of(&missing));
    assert!(stderr_of(&missing).contains("FAIL-CLOSED"));

    let effective = write_fixture(
        "effective.json",
        r#"{"status":"active","proof_ref":"gate:policy","receipt_bound":true}"#,
    );
    let ok = run_guard(&["policy", "status", &effective], None);
    assert_eq!(exit_of(&ok), 0, "{}", stderr_of(&ok));
    assert!(stdout_of(&ok).contains("ALLOW"), "{}", stdout_of(&ok));

    let missing_proof = write_fixture(
        "missing-proof.json",
        r#"{"status":"active","receipt_bound":true}"#,
    );
    let blocked = run_guard(&["policy", "status", &missing_proof], None);
    assert_eq!(exit_of(&blocked), 1, "{}", stdout_of(&blocked));
    assert!(
        stdout_of(&blocked).contains("缺少证明引用"),
        "{}",
        stdout_of(&blocked)
    );

    let stale = write_fixture(
        "stale.json",
        r#"{"status":"active","proof_ref":"gate:policy","receipt_bound":false}"#,
    );
    let stale_out = run_guard(&["policy", "status", &stale], None);
    assert_eq!(exit_of(&stale_out), 1, "{}", stdout_of(&stale_out));
    assert!(
        stdout_of(&stale_out).contains("回执未绑定当前版本"),
        "{}",
        stdout_of(&stale_out)
    );

    let draft = write_fixture("draft.json", r#"{"status":"draft"}"#);
    let draft_out = run_guard(&["policy", "status", &draft], None);
    assert_eq!(exit_of(&draft_out), 1, "{}", stdout_of(&draft_out));
    assert!(
        stdout_of(&draft_out).contains("状态为 draft 而非 active"),
        "{}",
        stdout_of(&draft_out)
    );

    let bad_json = write_fixture("bad.json", "{not json");
    let bad_record = run_guard(&["policy", "status", &bad_json], None);
    assert_eq!(exit_of(&bad_record), 3, "{}", stdout_of(&bad_record));
    assert!(stderr_of(&bad_record).contains("FAIL-CLOSED"));

    let bad_dir = tempfile::tempdir().expect("tempdir");
    write_policy(bad_dir.path(), "amount_cap = -5\n");
    let bad_policy = run_guard(
        &[
            "--articles",
            bad_dir.path().to_str().expect("utf8 path"),
            "policy",
            "status",
            &effective,
        ],
        None,
    );
    assert_eq!(exit_of(&bad_policy), 3, "{}", stdout_of(&bad_policy));
    assert!(stderr_of(&bad_policy).contains("FAIL-CLOSED"));

    for args in [
        vec!["policy"],
        vec!["policy", "tighten"],
        vec!["policy", "tighten", "a", "b"],
        vec!["policy", "mystery", "a"],
    ] {
        let usage = run_guard(&args, None);
        assert_eq!(exit_of(&usage), 3, "{args:?} -> {}", stdout_of(&usage));
        assert!(stderr_of(&usage).contains("FAIL-CLOSED"));
    }
}
