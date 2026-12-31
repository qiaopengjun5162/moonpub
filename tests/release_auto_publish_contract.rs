//! 发版收尾自动化契约：合并发版 PR 之后，不许再靠人记得去 publish draft。
//!
//! 2026-12-31 的 v0.4.78 事故链：发版 PR 12-28 合并 → release-please 建出 draft，
//! 但没人执行 `gh release edit --draft=false` → tag 不存在、0 资产，`latest` 停在
//! 上一版；release-please 找不到锚点，把下一个发版 PR 的 CHANGELOG 撑到 285 行。
//! 修法是 `release-please.yml` 里的 `publish-draft` job：draft 出现即发布并显式
//! dispatch `release.yml`（GITHUB_TOKEN 建的 tag 不会点燃 push/published 事件，所以
//! 只跑一个 run，不再需要手工取消重复 run）；`release.yml` 成功后由 `workflow_run`
//! 自动接上资产对账，不用再手动 `gh workflow run release-asset-smoke.yml`。
//!
//! 测试只看 workflow 的**非注释正文**（注释可以解释历史坑，不算真实执行），并且只钉
//! 住「机制还在」：删掉 `publish-draft` 或把 `release-please` job 加上 `if:` 跳过某次
//! push，都会在这里变红。

use std::fs;
use std::path::Path;

fn workflow_code(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".github/workflows")
        .join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {name}: {e}"));
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 取一个 job 的代码块（`  job-name:` 到下个同缩进键或文件尾），只在块内做断言，
/// 避免把别的 job 的同名命令当成本 job 的。
fn job_block<'a>(code: &'a str, job: &str) -> &'a str {
    let marker = format!("\n  {job}:\n");
    let start = code
        .find(&marker)
        .unwrap_or_else(|| panic!("workflow 里找不到 job `{job}`"))
        + marker.len();
    let rest = &code[start..];
    let end = rest
        .match_indices("\n  ")
        .find(|(idx, _)| {
            let after = &rest[idx + 3..];
            !after.starts_with(' ') && after.contains(':')
        })
        .map(|(idx, _)| idx)
        .unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn merged_release_pr_publishes_draft_and_dispatches_release() {
    let code = workflow_code("release-please.yml");

    // release-please 必须在每次 push main 上都跑：加了 `if:` 跳过合并发版 PR 那次
    // push，draft 就不会生成（2026-11-19 踩过，见 workflow 注释）。
    let rp = job_block(&code, "release-please");
    assert!(
        !rp.lines().any(|line| line.trim_start().starts_with("if:")),
        "release-please job 不能在 push main 上加 if: 条件：跳过合并发版 PR 那次 run，draft 就不会生成"
    );

    let publish = job_block(&code, "publish-draft");
    assert!(
        publish.contains("needs: release-please"),
        "publish-draft 必须排在 release-please 之后，否则 draft 还没建出来就去找 release"
    );
    for must_contain in [
        "contents: write",
        "actions: write",
        "gh release edit \"${tag}\" --draft=false",
        "gh workflow run release.yml --ref \"${tag}\"",
        "--jq '.isDraft'",
    ] {
        assert!(
            publish.contains(must_contain),
            "publish-draft job 里找不到「{must_contain}」：\
             发版 PR 合并后自动发布 draft 与触发资产构建的机制被删了或换形状了"
        );
    }
}

#[test]
fn asset_smoke_follows_a_successful_release_run() {
    let code = workflow_code("release-asset-smoke.yml");
    for must_contain in [
        "workflow_run:",
        "workflows: [\"release\"]",
        "github.event.workflow_run.conclusion == 'success'",
        "github.event.workflow_run.head_branch",
    ] {
        assert!(
            code.contains(must_contain),
            "release-asset-smoke.yml 里找不到「{must_contain}」：\
             资产上传完成后的自动对账被删了，或不再只跟成功的 release run 走"
        );
    }
}
