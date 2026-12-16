//! 门禁二进制的 `main` 也要可证伪。
//!
//! 2026-12-16：scoped 变异测试在 `src/bin/check-gates.rs::main` 上留下两个存活 —
//! `replace main with ()` 和 `replace == with != in main`（那条 `a == "--selftest"`）。
//! 也就是说：把这个二进制整个换成「什么都不做、退出码 0」，或者让 `--selftest` 不再
//! 被识别，仓库里没有任何测试会红 —— 而这两件事正是本轮新规则要防的形状本身（登记了
//! 但没人跑）。`src/bin/check-gates.rs` 的单测只能证明 `check()` 这个纯函数会红，
//! 证明不了 flag 真的接到了那条路。
//!
//! 所以契约落在真实二进制上，和 `tests/directive_body_contract.rs` 同一个理由：
//! 用户与 CI 拿到的是进程退出码，不是函数返回值。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const GATES: &str = "\
[[gate]]
name = \"fmt\"
coverage = \"tool\"
why = \"cargo fmt --check 天然对坏输入红\"

[[gate]]
name = \"test\"
coverage = \"runner\"
why = \"nextest 跑全部单测，坏产物当场红\"

[[gate]]
name = \"invariants\"
coverage = \"selftest\"
script = \"scripts/check-invariants.sh\"
why = \"合成仓库逐条证明破坏场景会红\"

[[gate]]
name = \"deny\"
coverage = \"tool\"
tier = \"full\"
why = \"cargo deny 对已知坏依赖红\"
";

/// `coverage = \"selftest\"` 的脚本，能力在（文本含 `--selftest`），但下面两份
/// runner 文件都不调用它 —— 这正是本轮补的新判据要抓的形状。
const SCRIPT: &str = "#!/usr/bin/env bash\n# supports --selftest\necho ok\n";

fn justfile(with_call_site: bool) -> String {
    let call = if with_call_site {
        "    ./scripts/check-invariants.sh --selftest"
    } else {
        ""
    };
    [
        "check: fmt test invariants deny",
        "fast: fmt test invariants",
        "fmt:",
        "    cargo fmt",
        "test:",
        "    cargo nextest",
        "deny:",
        "    cargo deny check",
        "invariants:",
        call,
        "    ./scripts/check-invariants.sh",
    ]
    .iter()
    .filter(|l| !l.is_empty())
    .map(|l| (*l).to_string())
    .collect::<Vec<String>>()
    .join("\n")
        + "\n"
}

fn workflow(with_call_site: bool) -> String {
    let run = if with_call_site {
        "          ./scripts/check-invariants.sh --selftest\n          ./scripts/check-invariants.sh\n"
    } else {
        "          ./scripts/check-invariants.sh\n"
    };
    format!(
        "jobs:\n  test:\n    steps:\n      - name: Invariant guards aligned\n        run: |\n{run}"
    )
}

/// 合成一个「登记表与脚本能力都齐、只差调用点」的仓库。
/// `ci = None` 表示根本没有 `.github/workflows`：此时只该报 Justfile 半边。
fn synth_repo(name: &str, justfile_wired: bool, ci: Option<bool>) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("moonpub-check-gates-{name}-{}", std::process::id()));
    fs::create_dir_all(root.join("scripts")).expect("create scripts dir");
    fs::write(root.join("gates.toml"), GATES).expect("write gates.toml");
    fs::write(root.join("Justfile"), justfile(justfile_wired)).expect("write Justfile");
    fs::write(root.join("scripts/check-invariants.sh"), SCRIPT).expect("write script");
    if let Some(wired) = ci {
        fs::create_dir_all(root.join(".github/workflows")).expect("create workflows dir");
        fs::write(root.join(".github/workflows/build.yml"), workflow(wired))
            .expect("write workflow");
    }
    root
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_check-gates"))
        .args(args)
        .output()
        .expect("run check-gates binary")
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("check-gates exits with a code")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// `--selftest` 必须真的走自测那条路：矩阵跑完并打印 OK。
///
/// 场景数不在这里断言具体值 —— 它由 `scenario_cases()` 自己打印，抄进测试就等于
/// 每加一条场景都要改这里。
#[test]
fn selftest_flag_reaches_the_matrix_and_reports_ok() {
    let out = run(&["--selftest"]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "selftest 退出码非 0：{body}");
    assert!(
        body.contains("SELFTEST OK"),
        "`--selftest` 没走到自测矩阵（main 的分发或那条 == 判据被改坏），实际输出：{body}"
    );
    assert!(
        body.contains("  OK  "),
        "自测矩阵一条场景都没跑，说明场景表被换成了空表：{body}"
    );
}

#[test]
fn missing_justfile_call_site_is_red_through_the_binary() {
    let root = synth_repo("justfile", false, Some(true));
    let out = run(&["--root", &root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 1, "Justfile 缺调用点必须红，实际：{body}");
    assert!(
        body.contains("Justfile 里没有任何非注释行同时调用"),
        "少了 Justfile 半边的人话原因：{body}"
    );
    assert!(
        !body.contains(".github/workflows 里没有"),
        "CI 那侧已接线，不该连带报它：{body}"
    );
    fs::remove_dir_all(&root).ok();
}

#[test]
fn missing_ci_call_site_is_a_separate_problem() {
    // Justfile 已接、CI 没接：本地绿不等于 CI 会跑，两个位置各报一条。
    let both = synth_repo("both-wired", true, Some(true));
    let out = run(&["--root", &both.display().to_string()]);
    assert_eq!(code(&out), 0, "两处都接线时应绿：{}", text(&out));
    fs::remove_dir_all(&both).ok();

    let root = synth_repo("ci", true, Some(false));
    let out = run(&["--root", &root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 1, "CI 缺调用点必须红，实际：{body}");
    assert!(
        body.contains(".github/workflows 里没有"),
        "少了 CI 半边的人话原因：{body}"
    );
    assert!(
        !body.contains("Justfile 里没有任何非注释行同时调用"),
        "Justfile 那侧已接线，不该连带报它：{body}"
    );
    fs::remove_dir_all(&root).ok();
}

/// `--root` 少了值：输入问题走退出码 2，不能和「发现对账问题」的 1 混在一起。
#[test]
fn root_without_value_exits_two() {
    let out = run(&["--root"]);
    let body = text(&out);
    assert_eq!(code(&out), 2, "--root 缺参数应是输入问题：{body}");
    assert!(
        body.contains("--root 需要一个目录参数"),
        "报错没说清：{body}"
    );
}

/// 坏输入（没有 gates.toml / 没有 Justfile）走退出码 2，且说清是输入问题。
#[test]
fn unreadable_repository_exits_two() {
    let root =
        std::env::temp_dir().join(format!("moonpub-check-gates-empty-{}", std::process::id()));
    fs::create_dir_all(&root).expect("create empty dir");
    let out = run(&["--root", &root.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 2, "空仓库应是输入问题：{body}");
    assert!(
        body.contains("[check-gates] 输入问题"),
        "报错没说清：{body}"
    );
    fs::remove_dir_all(&root).ok();
}

/// 真实仓库自己必须过这道门禁（CI 跑的正是这条）。
#[test]
fn the_real_repository_passes_its_own_gate() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = run(&["--root", &repo.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "真实仓库的 gates.toml 对账红了：{body}");
    assert!(body.contains("[check-gates] OK"), "没有成功行：{body}");
}

// ---------- 审计者自己也要有人看着 ----------
//
// `gates.toml` 故意不登记 `check-gates.sh`：挂进表就得给它登记「怎么证明会红」，
// 而那个证明又要有人证明 —— 无限递归（2026-12-16 那轮的「诚实边界」② 记的就是这个）。
// 递归的出路不是让审计者审自己，而是把这条判据搬到**另一个执行者**手里：nextest 与
// `check-gates.sh` 是两个独立进程，CI 删掉那行不会让下面这条测试跟着变哑。

/// 与 `src/bin/check-gates.rs::mentions_selftest` 同形，但**故意不复用**：被审计者
/// 出具自己的清白证明等于把两个洞绑成一个 —— 那个判据一旦退化，「别人有没有被跑」和
/// 「审计者自己有没有被跑」会一起静默变绿。这里要的是一份独立副本（跳过整行注释 +
/// `selftest` 按 token 匹配，所以 `--selftest` 与裸子命令 `xhs-evidence.sh selftest`
/// 两种写法都算）。
fn calls_selftest(workflows: &str, script: &str) -> bool {
    non_comment_lines(workflows).any(|line| line.contains(script) && carries_selftest_token(line))
}

/// 「调用了这个脚本，且那一行没有 `selftest` token」—— 量仓库的那条也得留在 CI 里，
/// 否则只剩自测、真实对账反而没人跑。
fn calls_without_selftest(workflows: &str, script: &str) -> bool {
    non_comment_lines(workflows).any(|line| line.contains(script) && !carries_selftest_token(line))
}

fn non_comment_lines(workflows: &str) -> impl Iterator<Item = &str> {
    workflows
        .lines()
        .map(str::trim)
        .filter(move |line| !line.starts_with('#'))
}

fn carries_selftest_token(line: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric())
        .any(|token| token == "selftest")
}

/// 真仓库的 CI 文本：`.github/workflows/*.yml|yaml` 全拼，与 `check-gates` 取的是同一批文件。
fn real_workflows() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    let mut buf = String::new();
    for entry in fs::read_dir(&dir).expect("read .github/workflows") {
        let path = entry.expect("workflow entry").path();
        let yaml = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".yml") || n.ends_with(".yaml"));
        if yaml {
            buf.push_str(&fs::read_to_string(&path).expect("read workflow"));
            buf.push('\n');
        }
    }
    buf
}

/// 判据不是恒真：三种坏形状必须判否，两种写法必须判是。抄一条真仓库里没有的形状也算
/// 数 —— 这条测试的唯一职责是「下面那两条真仓库断言不是空气」。
#[test]
fn the_call_site_rule_is_not_vacuously_true() {
    assert!(
        calls_selftest("      ./scripts/x.sh --selftest\n", "x.sh"),
        "带标志的正常调用必须算"
    );
    assert!(
        calls_selftest("      ./scripts/x.sh selftest\n", "x.sh"),
        "裸子命令写法仓库里在用，必须算"
    );
    assert!(
        !calls_selftest("      # ./scripts/x.sh --selftest\n", "x.sh"),
        "整行注释不是调用点，判是等于把删掉的接线读成还在"
    );
    assert!(
        !calls_selftest("      ./scripts/x.sh\n", "x.sh"),
        "只调用不带 selftest 不算（那是量仓库，不是证明尺会红）"
    );
    assert!(
        !calls_selftest("      ./scripts/other.sh --selftest\n", "x.sh"),
        "别的脚本行上的 selftest token 不算"
    );
    assert!(
        !calls_without_selftest("      ./scripts/x.sh --selftest\n", "x.sh"),
        "只有自测那行时，量仓库的调用点视为缺失"
    );
    assert!(
        calls_without_selftest(
            "      ./scripts/x.sh --selftest\n      ./scripts/x.sh\n",
            "x.sh"
        ),
        "两行都在时才算两条都有"
    );
}

/// 审计者的两条调用点必须在 CI 里：`--selftest`（证明这把尺本身会红）与不带标志的那条
/// （真的量本仓库）。少任一条，本轮接的那三道门禁之外没人会发现。
#[test]
fn the_auditor_itself_is_wired_in_ci() {
    let wf = real_workflows();
    assert!(
        !wf.is_empty(),
        ".github/workflows 里一个 yml/yaml 都没读到，判据在此恒假而不是恒真"
    );
    assert!(
        calls_selftest(&wf, "scripts/check-gates.sh"),
        "CI 里没有任何非注释行同时调用 scripts/check-gates.sh 与 selftest —— 审计者自己的 \
         16 个场景没人跑，删掉它目前只有人工评审会发现"
    );
}

/// 只跑自测、不跑真实对账，同样等于没跑：量仓库那条也必须留在 CI 里。
#[test]
fn the_auditor_also_runs_the_real_reconciliation_in_ci() {
    let wf = real_workflows();
    assert!(
        calls_without_selftest(&wf, "scripts/check-gates.sh"),
        "CI 里只有 `check-gates.sh --selftest` 而没有不带标志的那条 —— 真实仓库的 gates.toml \
         对账就不会在任何 runner 里执行（本轮修的正是这一类形状）"
    );
}
