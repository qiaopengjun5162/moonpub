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
