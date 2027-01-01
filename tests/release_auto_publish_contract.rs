//! 发版收尾自动化契约：合并发版 PR 之后，不许再靠人记得去 publish draft。
//!
//! 2026-12-31 的 v0.4.78 事故链：发版 PR 12-28 合并 → release-please 建出 draft，
//! 但没人执行 `gh release edit --draft=false` → tag 不存在、0 资产，`latest` 停在
//! 上一版；release-please 找不到锚点，把下一个发版 PR 的 CHANGELOG 撑到 285 行。
//! 修法是 `release-please.yml` 里的 `publish-draft` job：draft 出现即发布并显式
//! dispatch `release.yml`（GITHUB_TOKEN 建的 tag 不会点燃 push/published 事件，所以
//! 只跑一个 run，不再需要手工取消重复 run）；`release.yml` 的 release job 上传完
//! 资产后显式 `gh workflow run release-asset-smoke.yml` 派发对账，不用再手动点。
//!
//! 为什么不是 `workflow_run`：2027-01-01 v0.4.80 实测，release.yml 由 publish-draft
//! 用 `--ref vX.Y.Z` 派发，run 落在 tag ref 上，而 GitHub 的 `workflow_run` 只对分支
//! ref 的 run 生效——那次 release 成功后 smoke 一条 run 都没起。所以对账必须由
//! release job 自己 dispatch（GITHUB_TOKEN 触发 workflow_dispatch 是允许的）。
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

/// 取一个以 `header` 开头的块（到下一个 job 键或文件尾）。用于 job 名与 `on:` 里的
/// 事件名重名的情况（`release.yml` 同时有 `on: release:` 与 `jobs: release:`）。
fn block_after<'a>(code: &'a str, header: &str) -> &'a str {
    let start = code
        .find(header)
        .unwrap_or_else(|| panic!("workflow 里找不到块 `{}`", header.trim()))
        + header.len();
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
fn release_job_dispatches_published_asset_smoke() {
    let code = workflow_code("release.yml");
    let release = block_after(&code, "\n  release:\n    needs: build");

    for must_contain in [
        "contents: write",
        "actions: write",
        "github.ref_name",
        "gh workflow run release-asset-smoke.yml -f \"tag=${RELEASE_TAG}\"",
    ] {
        assert!(
            release.contains(must_contain),
            "release job 里找不到「{must_contain}」：\
             资产上传完成后的自动对账派发被删了或换形状了"
        );
    }
    let upload = release
        .find("softprops/action-gh-release")
        .expect("release job 里找不到资产上传步骤");
    let dispatch = release
        .find("gh workflow run release-asset-smoke.yml")
        .expect("release job 里找不到对账派发步骤");
    assert!(
        dispatch > upload,
        "派发对账必须排在资产上传之后：太早派发时资产还没传完，对账只会看到缺资产"
    );

    let smoke = workflow_code("release-asset-smoke.yml");
    assert!(
        !smoke.contains("workflow_run:"),
        "release-asset-smoke.yml 不能挂 workflow_run：release run 落在 tag ref 上，\
         workflow_run 只对分支 ref 生效（2027-01-01 v0.4.80 实测一条 run 都没起），留着是死接线"
    );
    for must_contain in ["workflow_dispatch:", "github.event.release.tag_name"] {
        assert!(
            smoke.contains(must_contain),
            "release-asset-smoke.yml 里找不到「{must_contain}」：派发入口或 release 兜底入口丢了"
        );
    }
}
