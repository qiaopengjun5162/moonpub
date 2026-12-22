//! 承诺台账契约：判定逻辑在 `src/bin/check-promises.rs`，这里在进程边界验证
//! 真实退出码与输出，防「登记了但没人跑」或「检查器被换成恒绿」的假象。
//!
//! 覆盖：真实仓库通过 + `--selftest` 全拦住；合成仓库里「PROVED 只给启发式」
//! 「测试函数被改名」「门禁证据指向不存在门禁」经真实二进制必须退出 1；
//! 输入文件缺失必须 fail-closed 退出 2。

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_check-promises"))
        .args(args)
        .output()
        .expect("run check-promises binary")
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("check-promises exits with a code")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 合成仓库：健康台账能过；后续每个测试各自搬坏一件东西看它是否变红。
fn fixture(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "moonpub-check-promises-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("tests")).expect("create fixture dir");
    fs::write(
        root.join("gates.toml"),
        "[[gate]]\nname = \"clean\"\ncoverage = \"selftest\"\nscript = \"scripts/check-clean.sh\"\nwhy = \"fixture gate entry for promises contract test\"\n",
    )
    .expect("write gates.toml");
    fs::write(root.join("tests/a.rs"), "#[test]\nfn real_test() {}\n").expect("write test file");
    fs::write(
        root.join("evidence.tsv"),
        "id\tkind\tref\tstatement\nE1\theuristic\t启发式声明\t自测声明\nE2\ttest\ttests/a.rs::real_test\t真实测试\nE3\tgate\tclean\t门禁证据\n",
    )
    .expect("write evidence.tsv");
    fs::write(
        root.join("promises.tsv"),
        "id\tlevel\tstatus\tpromise\tevidence\nP1\tsystem\tPROVED\t健康承诺\tE2,E3\nP2\trule\tHEURISTIC\t启发式承诺\tE1\n",
    )
    .expect("write promises.tsv");
    root
}

#[test]
fn real_repository_passes_and_selftest_is_green() {
    let root = repo_root();
    let out = run(&["--root", &root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "真实仓库承诺台账核对红了：{body}");
    assert!(body.contains("[check-promises] OK"), "缺少成功行：{body}");

    let st = run(&["--selftest"]);
    let st_body = text(&st);
    assert_eq!(code(&st), 0, "--selftest 退出码非 0：{st_body}");
    assert!(
        st_body.contains("[selftest] OK"),
        "--selftest 没走自测矩阵：{st_body}"
    );
    assert!(
        st_body.contains("PROVED 只给启发式证据必须拒")
            && st_body.contains("测试函数被改名必须拒")
            && st_body.contains("门禁证据在 gates.toml 中不存在必须拒"),
        "自测输出应逐条说明场景名：{st_body}"
    );
}

#[test]
fn forged_claims_missing_tests_and_missing_gates_are_red_through_the_binary() {
    let root = fixture("ledger");
    let root_arg = root.display().to_string();
    let healthy = run(&["--root", &root_arg]);
    assert_eq!(code(&healthy), 0, "健康合成台账应通过：{}", text(&healthy));

    // 把 PROVED 承诺的证据换成只有启发式的那条：必须红并指出不匹配。
    fs::write(
        root.join("promises.tsv"),
        "id\tlevel\tstatus\tpromise\tevidence\nP1\tsystem\tPROVED\t注水承诺\tE1\nP2\trule\tHEURISTIC\t启发式承诺\tE1\n",
    )
    .expect("write forged promises");
    let forged = run(&["--root", &root_arg]);
    let forged_body = text(&forged);
    assert_eq!(code(&forged), 1, "注水 PROVED 必须红：{forged_body}");
    assert!(
        forged_body.contains("PROVED") && forged_body.contains("只含启发式"),
        "报错要说清是 PROVED 与启发式证据不匹配：{forged_body}"
    );

    // 恢复健康台账，再把证据引用的测试函数改名：必须红。
    fs::write(
        root.join("promises.tsv"),
        "id\tlevel\tstatus\tpromise\tevidence\nP1\tsystem\tPROVED\t健康承诺\tE2,E3\nP2\trule\tHEURISTIC\t启发式承诺\tE1\n",
    )
    .expect("restore promises");
    fs::write(
        root.join("tests/a.rs"),
        "#[test]\nfn real_test_renamed() {}\n",
    )
    .expect("rename test");
    let renamed = run(&["--root", &root_arg]);
    let renamed_body = text(&renamed);
    assert_eq!(code(&renamed), 1, "测试函数改名必须红：{renamed_body}");
    assert!(
        renamed_body.contains("未找到测试"),
        "报错要指出被删除/改名的测试：{renamed_body}"
    );

    // 恢复测试文件，再把 gate 证据指向不存在的门禁：必须红。
    fs::write(root.join("tests/a.rs"), "#[test]\nfn real_test() {}\n").expect("restore test");
    fs::write(
        root.join("evidence.tsv"),
        "id\tkind\tref\tstatement\nE1\theuristic\t启发式声明\t自测声明\nE2\ttest\ttests/a.rs::real_test\t真实测试\nE3\tgate\tghost_gate\t门禁证据\n",
    )
    .expect("point gate evidence to ghost");
    let ghost = run(&["--root", &root_arg]);
    let ghost_body = text(&ghost);
    assert_eq!(code(&ghost), 1, "不存在的门禁证据必须红：{ghost_body}");
    assert!(
        ghost_body.contains("不在 gates.toml"),
        "报错要指出门禁不在登记表：{ghost_body}"
    );
}

#[test]
fn missing_input_files_fail_closed_with_exit_two() {
    let root = fixture("missing");
    fs::remove_file(root.join("promises.tsv")).expect("remove promises.tsv");
    let out = run(&["--root", &root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 2, "输入缺失必须 fail-closed 退出 2：{body}");
    assert!(
        body.contains("FAIL-CLOSED"),
        "fail-closed 输出要说明输入问题：{body}"
    );

    let unknown = run(&["--bogus-flag"]);
    assert_eq!(code(&unknown), 2, "未知参数必须退出 2");
}
