//! 共享提交前钩子接入契约（qiaopengjun5162/shared-hooks 规格 AC-3 / AC-4 / AC-6）：
//! - 根目录 `hk.pkl` 必须钉共享仓的 **tag**，不能跟分支（AC-4）；
//! - `mise.toml` 声明 `hk` 与 `taplo`（AC-3 / AC-6）；
//! - `.pre-commit-config.yaml` 不再叠装同一格式化检查（移除 `cargo-fmt` / `taplo-format`），
//!   但 clippy 与 typos 等重检查保留（AC-3）；
//! - 原生 `commit-msg` 钩子仍在（`install-git-hooks.sh` 仍负责 Conventional Commits）。
//!
//! 这些断言只比较文本事实，不联网、不调用 hk；真实行为（部分提交隔离未暂存改动）
//! 由 shared-hooks 仓自带的 `scripts/test-partial-commit.sh` 实测，结果记在 PR 里。

use std::fs;
use std::path::Path;

fn repo_file(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {name}: {e}"))
}

#[test]
fn hk_config_amends_shared_repo_at_a_pinned_tag() {
    let text = repo_file("hk.pkl");
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("amends "))
        .unwrap_or("")
        .trim();
    let expected_prefix = "amends \"hk:/git/github.com/qiaopengjun5162/shared-hooks@v";
    assert!(
        line.starts_with(expected_prefix),
        "hk.pkl 必须 amends 共享仓 qiaopengjun5162/shared-hooks 并钉 tag（AC-4），当前：{line:?}"
    );
    let suffix = line
        .strip_prefix(expected_prefix)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or("");
    let (version, path) = suffix.split_once('/').unwrap_or((suffix, ""));
    assert!(
        version.split('.').count() == 3
            && version.chars().all(|c| c.is_ascii_digit() || c == '.')
            && !version.is_empty(),
        "hk.pkl 钉的必须是 vX.Y.Z 形式的 tag，不能是分支（AC-4），当前：{version:?}"
    );
    assert_eq!(
        path, "hk/rust.pkl",
        "hk.pkl 应引用共享仓的 Rust 配置 hk/rust.pkl"
    );
}

#[test]
fn mise_declares_hk_and_taplo_versions() {
    let text = repo_file("mise.toml");
    for must_contain in ["[tools]", "hk = \"2.19.0\"", "taplo = \"0.10.0\""] {
        assert!(
            text.contains(must_contain),
            "mise.toml 缺少「{must_contain}」：hk 与 taplo 版本声明（AC-3 / AC-6）被删了"
        );
    }
}

#[test]
fn pre_commit_config_drops_duplicate_formatters_keeps_heavy_checks() {
    let text = repo_file(".pre-commit-config.yaml");
    let code: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for dropped in ["id: cargo-fmt", "id: taplo-format"] {
        assert!(
            !code.contains(dropped),
            ".pre-commit-config.yaml 里还有「{dropped}」：与共享 hk 钩子叠装了同一格式化检查（AC-3）"
        );
    }
    for kept in ["id: cargo-clippy", "id: typos"] {
        assert!(
            code.contains(kept),
            ".pre-commit-config.yaml 里找不到「{kept}」：重检查必须保留在 pre-commit（AC-3）"
        );
    }
}

#[test]
fn native_commit_msg_hook_and_installer_stay() {
    let hook = repo_file(".githooks/commit-msg");
    assert!(
        hook.contains("check-commits"),
        ".githooks/commit-msg 不再转发到 check-commits：hk 只管格式化，提交信息校验不能丢"
    );
    let checker = repo_file("src/bin/check-commits.rs");
    assert!(
        checker.contains("Conventional Commits") && checker.contains("feat"),
        "check-commits 不再校验 Conventional Commits 类型集合"
    );
    let installer = repo_file("src/bin/install-git-hooks.rs");
    assert!(
        installer.contains("\"commit-msg\""),
        "install-git-hooks 不再安装 commit-msg：hk install 只接 pre-commit，提交信息钩子会没人装"
    );
}
