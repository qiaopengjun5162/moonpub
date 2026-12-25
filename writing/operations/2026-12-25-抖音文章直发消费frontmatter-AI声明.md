# 2026-12-25 抖音文章直发消费 frontmatter AI 声明

**上下文**：用户反馈小红书已经违规并要求合规优先。前几片把 AI 声明门禁铺到了 `xhs-longform`、AI 写作管线、小红书 / 抖音 / 快手 / B 站 / 视频号离线包与发布侧；盘点剩余缺口时发现抖音「文章」直发车道 `douyin-article`（含 `publish-all --douyin-article`）只有 `copy_risk` 门禁，从未读文章 frontmatter 的 `ai_generated: true`（AI 写作命令会强制写入）：AI 写的文章预演无 AI 警告、报告无 `ai_generated`，`--execute` 照常打开浏览器填表（加 `--confirm-publish` 还会点发布）。本轮开头顺带处置上一窗口遗留的证据重录 PR #655：核实 `origin/main` `3de6ac0`（#654）自身证据已 FRESH（3422 passed / 行覆盖 83.08%），判定 #655 冗余并关闭、清理临时分支。

## 意图

- **预演可见**：`douyin-article` 读 frontmatter `ai_generated`，为真时往 `warnings` 追加一条警告，报告顶层写 `ai_generated=true`，预演照常 `passed=true`（不翻 `overall_passed`）。
- **执行硬拒**：`--execute` 在打开浏览器之前拒（`Preflight`），且 AI 拒绝排在 `copy_risk` 文案高危词拒绝之前；拒绝顺序与小红书长文一致：AI 声明 → 文案高危词 → 浏览器。
- **总控不可旁路**：`publish-all --douyin-article --execute` 复用同一 `run_douyin_article`，用总控入口测试钉住。
- **改动边界**：不改 `src/copy_risk.rs`；`douyin-article` 没有 `--ai` 参数，只认 frontmatter `ai_generated: true`；不扫正文里手写的「本文由 AI 生成」文字。

## 输入

- 依据：`src/douyin_article.rs`、`src/app_syndicate.rs`、`src/help.rs`、`src/article.rs`（`parse_frontmatter` 的 `ai_generated` 真值解析）；参考实现：`src/xhs_longform.rs` 的 AI 声明门禁。
- 前提条件：分支 `feat/douyin-article-ai-declaration-gate`（独立 worktree `target/wt-xhs-longform`），基点 `origin/main` = `3de6ac0`（PR #654 合并后）。

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run --all-features
./scripts/check-clean.sh
./scripts/lint-docs.sh --changed
typos -c _typos.toml
git diff --check
./scripts/check-invariants.sh
./scripts/check-gates.sh
./scripts/evidence.sh record
```

## 输出

```text
定向 nextest（douyin_article）: 21 passed
定向 nextest（publish_all_douyin_article）: 1 passed
cargo fmt --all -- --check：干净
严格 clippy：0 warning
全量 nextest: 3425 passed, 2 skipped（基线 3422，新增 3 条）
check-clean: 代码形态在预算内：3763 个生产函数，在册历史债 28 笔
lint-docs --changed: Summary: 0 issues
typos: 干净（rc=0）
git diff --check: 干净（rc=0）
check-invariants: 89 条（auto 88 / manual 1，上限 2）
check-gates: 14 道门禁与 check 链一致、gates.lock 指纹一致
evidence record @ 1b30049（默认并行）: 3425 passed / 行覆盖 83.10% / 源码哈希 d65fedab6b7dbad3021d842f1c13631d464a2783b7245299a8fe0939203bceb0 / recorded_at=2026-12-25T12:01:24Z
```

## 解释

- **为什么预演不拒**：与小红书长文 / 各平台包一致——预演是给作者看的计划，多一条警告、报告顶层多 `ai_generated` 字段让人知道这是 AI 声明内容、`--execute` 会被拒；硬拒只在 `--execute`，且发生在开浏览器之前。
- **为什么 AI 拒绝排在 `copy_risk` 之前**：AI 声明是平台治理判定（改文案救不了），与 `xhs-longform` 的顺序一致；测试里标题带「最佳方案」且 `ai_generated: true` 时，断言错误含「AI 生成内容」且不含「广告法」，另测 `execute_ai_declaration_gate(false)` 放行、`article_ai_generated_warning(false)` 为 `None`。
- **为什么 `report_from` 改收 `&PreparedPlan`**：`ai_generated` 是在 `build_plan` 解析 frontmatter 时得出的，跟着 `PreparedPlan` 走比在报告侧二次解析少一份真相；`DouyinArticleReport` 用 `#[serde(default)]` 保持既有 JSON 消费方兼容。
- **为什么 `publish-all` 不用另写闸门**：它本来就调 `run_douyin_article`，测试在总控入口（`app_syndicate::execute_platform(&ctx, Platform::Douyin)`）断言 `AppError::BuildFailed { step: "douyin-article", ... }`，保证编排层不能旁路。

## 问题

1. 首次跑新增的两条 `--execute` 测试都失败：`Preflight("缺少封面图：抖音文章要求封面…")`——`--execute` 路径的 `build_plan` 先校验封面，还没走到 AI 闸。修复：两条测试在跑 `--execute` 前写 `demo.cover.png`（与既有 execute 测试同法），重跑通过；顺带证明「封面校验 → AI 闸 → copy_risk 闸 → 浏览器」的实际顺序。
2. 处置 PR #655 时 `gh pr close 655 --delete-branch` 删分支报 `fatal: 'main' is already used by worktree at '/Users/qiaopengjun/Code/Rust/moonpub'`（本 worktree 无法 checkout main）。修复：手动 `git push origin --delete chore/evidence-reland-651`，再 `git checkout --detach origin/main` 后 `git branch -D`；确认 open PR 只剩 #606。
3. 文档同步时终端长行输出会把中文显示成带假空格（如「预 演」），直接用终端输出拼 SearchReplace 的 `original_text` 会匹配失败；改用 Read 工具取精确原文。

## 怎么解决的

1. `src/douyin_article.rs`：`DouyinArticleReport` 新增 `#[serde(default)] pub ai_generated: bool`，`PreparedPlan` 新增 `ai_generated: bool`；新增 `article_ai_generated_warning(ai_generated) -> Option<String>` 与 `execute_ai_declaration_gate(ai_generated) -> Result<(), String>`；`build_plan` 读 `front.ai_generated`，为真时往 `warnings` 追加警告；`report_from` 改收 `&PreparedPlan` 并把 `ai_generated` 写进报告；`run_douyin_article` 在 `if !opts.execute` 早退之后、`execute_copy_risk_gate` 之前调 `execute_ai_declaration_gate`（`Preflight`）。新增测试 `frontmatter_ai_declaration_warns_on_preview_and_refuses_execute_before_browser`、`ai_refusal_takes_precedence_over_copy_risk_refusal`。
2. `src/app_syndicate.rs`：新增测试 `publish_all_douyin_article_refuses_frontmatter_ai_declaration_before_browser`（总控入口，断言 `step: "douyin-article"`）。
3. `src/help.rs`：`douyin-article` 新增 AI 声明 note（纯英文），`publish-all` 直发车道 note 的 `--douyin-article` 补同一门禁（含 AI 拒绝先于文案高危词拒绝）。
4. 文档同步：`docs/PLATFORM_RULES_ZH.md`（总表抖音行、§2.1 AI 声明 bullet、§3.4 文章直发 bullet、变更记录新行）、`docs/COMMANDS_ZH.md` / `docs/COMMANDS.md`（douyin-article、publish-all、AI 生成内容 bullet 三处）、`README_zh.md` / `README.md`（`douyin-article` 与 `publish-all` 行）、`docs/ENGINEERING_LESSONS_ZH.md` / `docs/ENGINEERING_LESSONS.md` 顶部新增条目。
5. 门禁全绿后提交 `1b30049`，在干净 `src/` 树默认并行跑 `./scripts/evidence.sh record` 一次通过；随后提交 `evidence.json`、`PROGRESS.md` 与本文。

## 证据

- 代码提交：`1b30049`（`feat(douyin-article): 文章直发消费 frontmatter AI 声明，--execute 在开浏览器前硬拒`）
- evidence：`1b30049` 上重录，`tests_passed=3425`、`peak_tests=3425`、`line_coverage=83.10`、`recorded_at=2026-12-25T12:01:24Z`、源码哈希 `d65fedab6b7dbad3021d842f1c13631d464a2783b7245299a8fe0939203bceb0`
- 新增测试：
  - `douyin_article::tests::frontmatter_ai_declaration_warns_on_preview_and_refuses_execute_before_browser`
  - `douyin_article::tests::ai_refusal_takes_precedence_over_copy_risk_refusal`
  - `app_syndicate::tests::publish_all_douyin_article_refuses_frontmatter_ai_declaration_before_browser`
- 复算命令：

```bash
cargo nextest run --all-features
./scripts/evidence.sh record
./scripts/evidence.sh check --at HEAD
```

## 能写成什么

「编排层不旁路」小切片：一个直发车道的门禁要同时钉住三个位置——`build_plan` 里的警告与报告字段、`run_*` 里 `--execute` 的硬拒顺序、`publish-all` 总控入口的同一道闸；再加一条「AI 拒绝错误里不能出现广告法文案」的优先级断言，才说明两道闸真的按顺序串起来，而不是谁先谁后碰运气。

## 还有没解决的

- 只认 frontmatter `ai_generated: true`（`douyin-article` 没有 `--ai` 参数）；正文里手写的「本文由 AI 生成」文字不扫。
- 未真机复测拒绝路径（门禁在开浏览器之前，纯本地判定，单测覆盖到返回 `Preflight` 与 `BuildFailed` 为止）。
- B 站直发车道（`bili submit` 等）目前仍只有 `copy_risk`、未消费文章 frontmatter `ai_generated`，留作后续切片核实入口。
- 未跑 `./scripts/mutants.sh`（不改 `src/copy_risk.rs`）。
- 本轮只合并常规 PR，不发版、不碰 release-please PR 与并行会话 PR。
