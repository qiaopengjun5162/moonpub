//! `check-actions` 门禁二进制的进程边界契约。
//!
//! 理由与 `tests/gates_selftest_contract.rs` 同一条，且这次是被变异测试逼出来的：
//! 2026-12-17 的 scoped 变异轮（`--module bin/check-actions`，首轮 108 个变异体）在
//! `src/bin/check-actions.rs` 的 `main` 上留下 5 条存活 ——
//! `replace main with ()`、`a == "--selftest"` 反向、`a == "--root"` 反向、
//! 以及 `args.get(idx + 1)` 的 `+→-` / `+→*` 两条。也就是说：把这个二进制整个换成
//! 「什么都不做、退出码 0」，或者让 `--selftest` / `--root` 不再被识别，仓库里没有任何
//! 测试会红。而 `just check` 与 CI 拿到的正是这个二进制的退出码，不是 `check()` 的返回值。
//!
//! 所以这里刻意**只走进程**：不 `use` 被测模块（bin 也 import 不到），断言的是
//! 退出码 + 输出文本，形状与 CI 里那句 `./scripts/check-actions.sh` 完全一致。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// 已登记 action + 可解析插值：这道门禁的「绿」长这样。
///
/// 形状直接取自 `check-actions.rs` 自测矩阵里那条「正常插值 → 放行」，不再自己发明
/// YAML 结构 —— 自测已证明这个形状退 0，这里要证的只是 `main` 把它送到了进程边界。
const CLEAN: &str = "jobs:\n  j:\n    if: ${{ github.ref == 'refs/heads/main' }}\n    steps:\n      - uses: actions/checkout@v5\n        run: |\n          echo \"${{ runner.os }}\"\n";

/// 同一棵树，只把版本回退到 node20 的 `@v4`（第 4 行）。
const BAD_ACTION: &str = "jobs:\n  j:\n    steps:\n      - uses: actions/checkout@v4\n        run: |\n          echo ok\n";

/// 已登记 action，但 `run: |` 块里有个空插值（第 6 行）。
const EMPTY_EXPR: &str = "jobs:\n  j:\n    steps:\n      - uses: actions/checkout@v5\n        run: |\n          echo \"${{ }}\"\n";

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_check-actions"))
        .args(args)
        .output()
        .expect("run check-actions binary")
}

fn code(out: &Output) -> i32 {
    out.status
        .code()
        .expect("check-actions exits with a code, not a signal")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// 造一个只有 `.github/workflows/x.yml` 的仓库根；`body` 为空表示连 workflow 目录都没有。
fn synth_repo(name: &str, body: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "moonpub-check-actions-{name}-{}",
        std::process::id()
    ));
    fs::remove_dir_all(&root).ok();
    if body.is_empty() {
        fs::create_dir_all(&root).expect("create root");
        return root;
    }
    let wf = root.join(".github").join("workflows");
    fs::create_dir_all(&wf).expect("create workflows dir");
    fs::write(wf.join("x.yml"), body).expect("write workflow");
    root
}

/// 全绿的仓库必须退 0，并且**说出对上了什么**：沉默的 0 与「什么都没检查」在 CI 日志里
/// 长得一样，而 `replace main with ()` 变异体留下的正是前者。
#[test]
fn a_registered_repo_exits_zero_and_says_so() {
    let root = synth_repo("clean", CLEAN);
    let out = run(&[&root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "全绿的仓库被 judging 成非 0：{body}");
    assert!(
        body.contains("[check-actions] OK"),
        "退码对了但没报告内容，说明 main 可能整个是空壳：{body}"
    );
    fs::remove_dir_all(&root).ok();
}

/// `--selftest` 必须真的接到自测矩阵。
///
/// 这一条同时钉住 `main` 里那条 `a == "--selftest"`（反向写法会让 `--selftest` 被当成
/// 仓库根路径，退 2）与 `selftest()` 的退码换算（换成常量 0 会让自测恒绿）。
/// 场景数不在这里断言具体值：它由自测自己打印，抄进测试就等于每加一条场景都要改这里。
#[test]
fn selftest_flag_reaches_the_matrix_and_reports_ok() {
    let out = run(&["--selftest"]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "`--selftest` 退出码非 0：{body}");
    assert!(
        body.contains("selftest OK"),
        "`--selftest` 没走到自测矩阵（main 的分发或那条 == 判据被改坏）：{body}"
    );
    assert!(
        body.contains("  OK  "),
        "自测矩阵一条场景都没跑，说明场景表被换成了空表：{body}"
    );
    assert!(
        !body.contains("FAILED"),
        "自测矩阵里有条场景没按预期反应：{body}"
    );
}

/// 未登记的 action：退 1，且必须点名到 `文件:行`。
///
/// 行号是被断言的一部分 —— `scan` 里 `n + 1` 改成 `n * 1` 会让行号整体变成 0，退码和
/// 「有个 FAIL 段落」都不受影响，只有精确断言拦得住（实测该变异体存活过一轮）。
#[test]
fn unregistered_action_is_red_and_names_the_file_and_line() {
    let root = synth_repo("bad-action", BAD_ACTION);
    let out = run(&[&root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 1, "未登记的 action 没有让门禁红：{body}");
    assert!(
        body.contains(".github/workflows/x.yml:4"),
        "报告没指到 `文件:4`（路径拼接或 1-based 行号被改坏）：{body}"
    );
    assert!(
        body.contains("actions/checkout@v4"),
        "报告没点名具体 action：{body}"
    );
    fs::remove_dir_all(&root).ok();
}

/// 空插值：退 1，并且落在插值那一段而不是 action 那一段。
#[test]
fn empty_interpolation_is_red_and_names_the_line() {
    let root = synth_repo("empty-expr", EMPTY_EXPR);
    let out = run(&[&root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 1, "空插值没有让门禁红：{body}");
    assert!(
        body.contains("插值表达式是空的"),
        "退码红了但没说清是插值问题（`failure_report` 的段落开关被改坏）：{body}"
    );
    assert!(
        body.contains(".github/workflows/x.yml:6"),
        "插值报告没指到 `文件:6`：{body}"
    );
    assert!(
        !body.contains("不在允许清单"),
        "只有插值有问题，却把 action 段落也点亮了：{body}"
    );
    fs::remove_dir_all(&root).ok();
}

/// 位置参数与 `--root` 必须是同一个 root：shim 传的是前者，人敲的是后者。
#[test]
fn positional_root_and_root_flag_agree() {
    let root = synth_repo("agree", BAD_ACTION);
    let p = root.display().to_string();
    let positional = run(&[p.as_str()]);
    let flagged = run(&["--root", p.as_str()]);
    assert_eq!(
        code(&positional),
        code(&flagged),
        "`--root X` 与位置参数 X 退码不同：\n{}`\n{}`",
        text(&positional),
        text(&flagged)
    );
    assert_eq!(code(&flagged), 1, "两种写法都该红：{}", text(&flagged));
    fs::remove_dir_all(&root).ok();
}

/// `--root` 必须覆盖位置参数，且取的是它**后面**那一个。
///
/// 这条是 `main` 里两个 `+` 变异体的主目标：`args.get(idx + 1)` 写成 `idx - 1`（debug
/// 下 panic → 退 101，release 下回绕成 None）或 `idx * 1`（拿到 `"--root"` 自己 → 退 2）
/// 都会在这里红；把 `a == "--root"` 反过来，root 会变成 `"--root"` 字符串，同样红。
#[test]
fn root_flag_overrides_the_positional_argument() {
    let good = synth_repo("override-good", CLEAN);
    let bad = synth_repo("override-bad", BAD_ACTION);
    let out = run(&[
        &good.display().to_string(),
        "--root",
        &bad.display().to_string(),
    ]);
    let body = text(&out);
    assert_eq!(
        code(&out),
        1,
        "`--root` 没盖住位置参数（取错了值或判据反向）：{body}"
    );
    assert!(
        body.contains("actions/checkout@v4"),
        "盖住了 root，但报的不是 `--root` 指定的那份 workflow：{body}"
    );
    fs::remove_dir_all(&good).ok();
    fs::remove_dir_all(&bad).ok();
}

/// `--root` 缺值必须是输入错（退 2）并说明原因，不能静默按 `.` 跑下去。
///
/// 消息文本在这里是判据的一部分：`idx + 1` 改成 `idx * 1` 后 root 会变成 `"--root"`，
/// 退码仍是 2，只有这条消息能区分两者。
#[test]
fn missing_root_value_says_so() {
    let out = run(&["--root"]);
    let body = text(&out);
    assert_eq!(code(&out), 2, "`--root` 缺参数没被当成输入错：{body}");
    assert!(
        body.contains("--root 缺参数"),
        "退码对了，但没说出是 `--root` 缺参数：{body}"
    );
}

/// 没有 workflow 目录是**输入错**（退 2），不是通过（0）也不是发现违规（1）。
///
/// 退 0 的形状最危险：CI 会绿着通过一道什么都没检查的门禁。
#[test]
fn repository_without_workflows_is_bad_input_not_a_pass() {
    let root = synth_repo("no-workflows", "");
    let out = run(&[&root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 2, "缺 workflow 目录没被判成输入错：{body}");
    assert!(
        body.contains("没有 workflow 目录"),
        "退码对了但没说清缺什么：{body}"
    );
    fs::remove_dir_all(&root).ok();
}

/// 目录存在、但一份 YAML 都没有 → `scan` 收不到任何 `uses:`，同样是输入错。
///
/// 这条钉住 `workflow_files` 的扩展名过滤：把 `== Some(ext)` 反向写成 `!=`，在有 `.md`
/// / `.yml.bak` 干扰的目录里照样收得到 `.yml`（第一轮实测 `69:64` 存活），单靠上一条
/// 空目录场景测不出来。真正的判据是「只收 yml/yaml，且 yml 组在前」。
#[test]
fn directory_with_no_yaml_files_is_bad_input() {
    let root = synth_repo("no-yaml", "");
    let wf: &Path = &root.join(".github").join("workflows");
    fs::create_dir_all(wf).expect("create workflows dir");
    fs::write(wf.join("notes.md"), "uses: actions/checkout@v5\n").expect("write md");
    fs::write(wf.join("x.yml.bak"), "uses: actions/checkout@v5\n").expect("write bak");
    let out = run(&[&root.display().to_string()]);
    let body = text(&out);
    assert_eq!(
        code(&out),
        2,
        "非 YAML 文件被当成 workflow 收了进来：{body}"
    );
    assert!(
        body.contains("一条 uses: 都没找到"),
        "空清单没有被明确报告（退 2 的理由说错了）：{body}"
    );
    fs::remove_dir_all(&root).ok();
}
