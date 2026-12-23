//! 规范驱动门禁契约：判定逻辑在 `src/bin/spec-lint.rs`，这里经真实二进制验证退出码与
//! 输出，防「判定被换成恒绿」或「仓库规格文档悄悄退化了却没人红」。
//!
//! 覆盖：仓库跟踪的 `docs/superpowers/specs/*.md` 全部满足最低结构（默认档与门禁实际
//! 运行的 `--strict` 两者都验，且显式传 `--root` 指向仓库根做路径核验）；`--selftest` 全过；
//! 合成目录里缺验收节的规格必须退出 1 并点名 `acceptance`；目录不存在或为空目录必须退出
//! 2（输入错，而不是门禁红）；引用不存在的仓库路径默认档只提示、`--strict` 计入失败、
//! `--root` 下探针存在时放行；`--advice` 打印质量提示但永不改退出码（`--strict` 也不阻断），
//! 验收强键优先 / 占位符残留 / 风险节空壳三类扩展提示在真实二进制上同样只提示不阻断；
//! H1 文档标题不能冒充目标 / 范围 / 验收节，围栏代码块里的列表项不算验收条目；
//! setext 下划线式标题能承接必需节，围栏与行内代码里的「不包含」不算边界。

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_spec-lint"))
        .args(args)
        .output()
        .expect("run spec-lint binary")
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("spec-lint exits with a code")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn repo_specs_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/superpowers/specs")
}

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "moonpub-spec-lint-contract-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create fixture dir");
    dir
}

#[test]
fn tracked_specs_satisfy_minimum_structure() {
    let dir = repo_specs_dir();
    let root = env!("CARGO_MANIFEST_DIR");
    let out = run(&["--dir", &dir.display().to_string(), "--root", root]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "仓库规格文档不满足最低结构：{body}");
    assert!(body.contains("[spec-lint] OK"), "缺少成功行：{body}");
    assert!(
        body.contains("[OK] 2026-06-25-markdown-fence-renderers-design.md"),
        "没有扫到已知规格文档：{body}"
    );
    assert_eq!(
        body.matches("[OK] ").count(),
        body.lines()
            .filter(|l| l.trim_start().starts_with("[OK] ") || l.trim_start().starts_with("[FAIL] "))
            .count(),
        "存在缺必需节的规格：{body}"
    );

    let strict = run(&[
        "--dir",
        &dir.display().to_string(),
        "--root",
        root,
        "--strict",
    ]);
    let strict_body = text(&strict);
    assert_eq!(
        code(&strict),
        0,
        "仓库规格文档在 --strict 下不通过（边界或仓库路径引用缺失）：{strict_body}"
    );
    assert!(
        strict_body.contains("0 条建议"),
        "仓库规格文档在 --strict 下仍有建议项：{strict_body}"
    );
}

#[test]
fn selftest_is_green_through_the_binary() {
    let out = run(&["--selftest"]);
    let body = text(&out);
    assert_eq!(code(&out), 0, "--selftest 退出码非 0：{body}");
    assert!(body.contains("[selftest] OK"), "没走自测矩阵：{body}");
}

#[test]
fn synthetic_missing_acceptance_is_red_with_named_rule() {
    let dir = fixture("missing-acceptance");
    fs::write(
        dir.join("spec.md"),
        "# 示例\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- Out of Scope：不改发布链路\n",
    )
    .expect("write spec");
    let out = run(&["--dir", &dir.display().to_string()]);
    let body = text(&out);
    assert_eq!(code(&out), 1, "缺验收节必须退出 1：{body}");
    assert!(body.contains("[FAIL]"), "缺少失败行：{body}");
    assert!(body.contains("acceptance"), "没点名缺失的节：{body}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn strict_turns_warnings_red_through_the_binary() {
    let dir = fixture("strict-warn");
    fs::write(
        dir.join("spec.md"),
        "# 示例\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n覆盖命令行入口。\n\n## 成功标准\n\n1. 门禁通过。\n",
    )
    .expect("write spec");
    let lenient = run(&["--dir", &dir.display().to_string()]);
    assert_eq!(
        code(&lenient),
        0,
        "默认档缺建议项不应红：{}",
        text(&lenient)
    );
    let strict = run(&["--dir", &dir.display().to_string(), "--strict"]);
    assert_eq!(
        code(&strict),
        1,
        "--strict 下缺建议项必须红：{}",
        text(&strict)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_or_empty_dir_is_input_error_not_gate_red() {
    let missing = run(&[
        "--dir",
        &std::env::temp_dir()
            .join("moonpub-spec-lint-does-not-exist")
            .display()
            .to_string(),
    ]);
    assert_eq!(
        code(&missing),
        2,
        "不存在的目录必须是退出 2：{}",
        text(&missing)
    );

    let empty = fixture("empty");
    let out = run(&["--dir", &empty.display().to_string()]);
    assert_eq!(code(&out), 2, "空目录必须是退出 2：{}", text(&out));
    assert!(
        text(&out).contains("没有 *.md"),
        "没说明空目录原因：{}",
        text(&out)
    );
    let _ = fs::remove_dir_all(&empty);

    let unknown = run(&["--bogus-flag"]);
    assert_eq!(
        code(&unknown),
        2,
        "未知参数必须是退出 2：{}",
        text(&unknown)
    );

    let missing_root = run(&["--root"]);
    assert_eq!(
        code(&missing_root),
        2,
        "--root 缺参数必须是退出 2：{}",
        text(&missing_root)
    );
}

#[test]
fn broken_repo_path_warns_by_default_and_strict_blocks_it() {
    let dir = fixture("broken-path-specs");
    let root = fixture("broken-path-root");
    fs::write(
        dir.join("spec.md"),
        "# 示例\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/ghost.rs`\n- Out of Scope：不改发布链路\n\n## Acceptance Criteria\n\n1. 全量门禁通过。\n",
    )
    .expect("write spec");
    let root_arg = root.display().to_string();
    let lenient = run(&["--dir", &dir.display().to_string(), "--root", &root_arg]);
    let lenient_body = text(&lenient);
    assert_eq!(
        code(&lenient),
        0,
        "引用不存在的仓库路径默认档只提示：{lenient_body}"
    );
    assert!(
        lenient_body.contains("仓库路径不存在") && lenient_body.contains("src/ghost.rs"),
        "没点名不存在的仓库路径：{lenient_body}"
    );

    let strict = run(&[
        "--dir",
        &dir.display().to_string(),
        "--root",
        &root_arg,
        "--strict",
    ]);
    assert_eq!(
        code(&strict),
        1,
        "--strict 下引用不存在的仓库路径必须红：{}",
        text(&strict)
    );

    let probe = root.join("src/ghost.rs");
    fs::create_dir_all(probe.parent().expect("probe parent")).expect("create probe dir");
    fs::write(&probe, "// probe\n").expect("write probe");
    let resolved = run(&[
        "--dir",
        &dir.display().to_string(),
        "--root",
        &root_arg,
        "--strict",
    ]);
    assert_eq!(
        code(&resolved),
        0,
        "路径在 --root 下存在时 --strict 必须放行：{}",
        text(&resolved)
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn advice_is_printed_only_with_flag_and_never_blocks() {
    let dir = fixture("advice-specs");
    let root = fixture("advice-root");
    let probe = root.join("src/demo.rs");
    fs::create_dir_all(probe.parent().expect("probe parent")).expect("create probe dir");
    fs::write(&probe, "// probe\n").expect("write probe");
    fs::write(
        dir.join("spec.md"),
        "# 质量提示样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Acceptance Criteria\n\n1. 界面尽量清晰友好。\n2. `src/demo.rs` 有单测覆盖。\n3. 用户觉得好用。\n",
    )
    .expect("write spec");
    let root_arg = root.display().to_string();
    let dir_arg = dir.display().to_string();

    let quiet = run(&["--dir", &dir_arg, "--root", &root_arg, "--strict"]);
    let quiet_body = text(&quiet);
    assert_eq!(code(&quiet), 0, "质量提示不该阻断 --strict：{quiet_body}");
    assert!(
        !quiet_body.contains("质量提示"),
        "未加 --advice 不该打印质量提示：{quiet_body}"
    );

    let advised = run(&[
        "--dir", &dir_arg, "--root", &root_arg, "--strict", "--advice",
    ]);
    let advised_body = text(&advised);
    assert_eq!(
        code(&advised),
        0,
        "--advice 只提示、不改退出码：{advised_body}"
    );
    assert!(
        advised_body.contains("质量提示") && advised_body.contains("模糊词"),
        "--advice 没打印模糊词提示：{advised_body}"
    );
    assert!(
        advised_body.contains("验收条目缺可核对线索"),
        "--advice 没打印不可核对条目：{advised_body}"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn h1_title_and_fenced_blocks_cannot_fake_sections_through_the_binary() {
    let dir = fixture("section-guard-specs");
    fs::write(
        dir.join("spec.md"),
        "# 目标与范围与验收\n\n只有文档标题，没有节标题。\n",
    )
    .expect("write h1 spec");
    let h1 = run(&["--dir", &dir.display().to_string()]);
    let h1_body = text(&h1);
    assert_eq!(code(&h1), 1, "H1 不该满足必需节：{h1_body}");
    assert!(
        h1_body.contains("缺必需节 [goal, scope, acceptance]"),
        "没点名 H1 不能充当必需节：{h1_body}"
    );

    let fenced_dir = fixture("fenced-acceptance-specs");
    fs::write(
        fenced_dir.join("spec.md"),
        "# 围栏验收样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- Out of Scope：不改发布链路\n\n## Acceptance Criteria\n\n```text\n1. 围栏里的条目不是验收项\n```\n",
    )
    .expect("write fenced spec");
    let fenced = run(&["--dir", &fenced_dir.display().to_string()]);
    let fenced_body = text(&fenced);
    assert_eq!(
        code(&fenced),
        1,
        "围栏里的列表项不该满足验收条目：{fenced_body}"
    );
    assert!(
        fenced_body.contains("缺必需节 [acceptance_items]"),
        "没点名围栏条目不算验收条目：{fenced_body}"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&fenced_dir);
}

#[test]
fn advice_extended_hints_stay_unblocking_through_the_binary() {
    let dir = fixture("advice-extended-specs");
    let root = fixture("advice-extended-root");
    let probe = root.join("src/demo.rs");
    fs::create_dir_all(probe.parent().expect("probe parent")).expect("create probe dir");
    fs::write(&probe, "// probe\n").expect("write probe");
    fs::write(
        dir.join("spec.md"),
        "# 强键验收样本\n\n## Goal\n\nTODO 补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Testing Strategy\n\n1. 跑格式化检查。\n2. 跑风格检查。\n\n## Risks\n\n暂无。\n\n## Acceptance Criteria\n\n1. 界面清晰。\n2. `src/demo.rs` 有单测覆盖。\n",
    )
    .expect("write spec");
    let root_arg = root.display().to_string();
    let dir_arg = dir.display().to_string();

    let advised = run(&[
        "--dir", &dir_arg, "--root", &root_arg, "--strict", "--advice",
    ]);
    let advised_body = text(&advised);
    assert_eq!(
        code(&advised),
        0,
        "扩展质量提示只提示、不阻断 --strict：{advised_body}"
    );
    assert!(
        advised_body.contains("模糊词 [清晰]"),
        "没打印模糊词：{advised_body}"
    );
    assert!(
        advised_body.contains("验收条目缺可核对线索 [1]"),
        "验收序号应从 Acceptance Criteria 起算（不把 Testing Strategy 算进去）：{advised_body}"
    );
    assert!(
        advised_body.contains("占位符残留 [TODO]"),
        "没打印占位符残留：{advised_body}"
    );
    assert!(
        advised_body.contains("风险节为空或敷衍"),
        "没打印风险节空壳：{advised_body}"
    );

    let solid_dir = fixture("advice-solid-specs");
    fs::write(
        solid_dir.join("spec.md"),
        "# 写实样本\n\n## Goal\n\n补齐输出，行内 `TODO` 只是示例。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\n## Risks And Mitigations\n\n### 风险 1：发布链路回退\n\n改动不触碰发布命令，回滚只需还原单个开关。\n\n## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖。\n",
    )
    .expect("write solid spec");
    let solid = run(&[
        "--dir",
        &solid_dir.display().to_string(),
        "--root",
        &root_arg,
        "--strict",
        "--advice",
    ]);
    let solid_body = text(&solid);
    assert_eq!(code(&solid), 0, "写实样本 --strict 应放行：{solid_body}");
    assert!(
        !solid_body.contains("质量提示"),
        "写实样本不该有质量提示：{solid_body}"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&solid_dir);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn setext_headings_work_and_fenced_boundary_words_are_ignored_through_the_binary() {
    let dir = fixture("setext-specs");
    fs::write(
        dir.join("spec.md"),
        "Spec 标题\n==========\n\nGoal\n----\n\n补齐输出。\n\nScope\n-----\n\n- In Scope：改 `src/demo.rs`\n- Out of Scope：不改发布链路\n\nAcceptance Criteria\n-------------------\n\n1. `src/demo.rs` 有单测覆盖。\n",
    )
    .expect("write setext spec");
    let root = fixture("setext-root");
    let probe = root.join("src/demo.rs");
    fs::create_dir_all(probe.parent().expect("probe parent")).expect("create probe dir");
    fs::write(&probe, "// probe\n").expect("write probe");
    let root_arg = root.display().to_string();
    let setext = run(&[
        "--dir",
        &dir.display().to_string(),
        "--root",
        &root_arg,
        "--strict",
    ]);
    let setext_body = text(&setext);
    assert_eq!(
        code(&setext),
        0,
        "setext 标题应满足必需节与建议项：{setext_body}"
    );

    let fenced_dir = fixture("fenced-boundary-specs");
    fs::write(
        fenced_dir.join("spec.md"),
        "# 围栏边界样本\n\n## Goal\n\n补齐输出。\n\n## Scope\n\n- In Scope：改 `src/demo.rs`\n\n```text\n不包含：这行在围栏代码块里\n```\n\n示例里的 `不包含` 只是演示。\n\n## Acceptance Criteria\n\n1. `src/demo.rs` 有单测覆盖。\n",
    )
    .expect("write fenced boundary spec");
    let strict = run(&[
        "--dir",
        &fenced_dir.display().to_string(),
        "--root",
        &root_arg,
        "--strict",
    ]);
    let strict_body = text(&strict);
    assert_eq!(
        code(&strict),
        1,
        "围栏与行内代码里的不包含不算边界，--strict 必须红：{strict_body}"
    );
    assert!(
        strict_body.contains("boundary"),
        "没点名缺 boundary：{strict_body}"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&fenced_dir);
    let _ = fs::remove_dir_all(&root);
}
