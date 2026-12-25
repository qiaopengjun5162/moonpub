# 2026-12-25 X（推特）与 YouTube 文章车道 AI 声明门禁

**上下文**：用户反馈小红书已经违规并要求合规优先。AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）会自动往文章 frontmatter 写 `ai_generated: true`；公众号、小红书、长文、抖音、快手、B 站、视频号已陆续消费这个标记，复核剩余发布车道时发现 `twitter-publish --article <md>` 与 `youtube upload --article <md>`（含 `publish-all --twitter-text / --twitter-text-file` 与 `publish-all --youtube-video`）只读 `copy_risk`：预演无 AI 警告、报告无 `ai_generated`，`--execute` 照常过台账 / 读 OAuth 凭据 / 打开浏览器填表提交。更隐蔽的一处是 `publish-all` 的 YouTube 车道此前根本没把 `<article.md>` 透传给 `youtube upload`，所以即使子命令以后加了 frontmatter 判定，总控仍会漏掉。

## 意图

- **预演警告**：`--article` 指向的文章 frontmatter `ai_generated: true` 时，X 报告写 `ai_generated=true` 并打印警告，YouTube 在 `warnings:` 段打印警告，预演照常出计划。
- **自动发布硬拒**：`--execute` 在过台账 / 读凭据 / 开浏览器之前返回本地失败（X step `twitter-publish`，YouTube step `youtube`），AI 声明拒绝排在文案高危词拒绝之前；`--probe` 只读探测不拒。
- **改动边界**：不给两条命令新增 `--ai` 参数，只认 frontmatter；不改 `src/copy_risk.rs`；不把 YouTube 预演的 `--json` 契约改出 `ai_generated` 字段。

## 输入

- 依据：`src/article.rs`、`src/twitter_publish.rs`、`src/youtube/plan.rs`、`src/youtube/cli.rs`、`src/app_syndicate.rs`、`src/help.rs`；参考实现：本仓 `douyin_article` 与 `push` 的 AI 声明门禁分层。
- 前提条件：分支 `feat/xy-ai-declaration-gate`（独立 worktree `target/wt-xy-ai`），基点 `main` = `f93e890`（PR #657 合并后）；`evidence.json` 在 `f93e890` 为 FRESH（3430 passed / 83.13%）。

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
定向 nextest（article twitter youtube app_syndicate）: 383 passed, 3057 skipped
cargo fmt --all -- --check：干净
严格 clippy：0 warning
全量 nextest: 3438 passed, 2 skipped（基线 3430，本片 +8）
lint-docs --changed: Summary: 0 issues
typos: 干净（rc=0）
git diff --check: 干净（rc=0）
check-clean: 代码形态在预算内：3772 个生产函数，在册历史债 28 笔
check-invariants: 89 条（auto 88 / manual 1，上限 2）
check-gates: 14 道门禁与 check 链一致、gates.lock 指纹一致
evidence record @ b488d02（默认并行）: 3438 passed / 行覆盖 83.16% / recorded_at=2026-12-25T13:13:55Z
```

## 解释

- **为什么拒绝顺序是 AI 声明 → 文案高危词 → 台账 / 凭据 → 浏览器**：AI 声明是对整篇内容的平台治理判定，改广告法文案救不了；与小红书长文、抖音文章、公众号文章车道保持同一顺序，并用「同时给高危词与 `ai_generated: true`、断言错误信息不含广告法高危词」的测试锁死。
- **为什么抽公共 helper**：`article_ai_generated` / `ai_declaration_warning` / `ai_declaration_refusal` 放在 `src/article.rs`，让两条车道与以后新增的文章车道共用同一份 frontmatter 读取和措辞；读不到文件按 false，避免给不读文章的车道增加失败模式。
- **为什么 YouTube 车道还要改 `youtube_argv`**：`publish-all` 调 `youtube upload` 时重新构造 argv；只改 `youtube/cli.rs` 而不透传 `--article`，`publish-all --youtube-video` 永远读不到 frontmatter。这类「总控参数透传」比子命令门禁更容易漏。
- **为什么 `--probe` 不拒**：`--probe` 只做只读 DOM 快照，是排查登录态与选择器状态的诊断入口，不该被 AI 声明门禁挡住。

## 问题

- 首批 WIP 测试里 `TempDir` 误当 `PathBuf` 用（`no method named join found for struct TempDir`），把 `dir.join("demo.md")` 改成 `dir.path().join("demo.md")` 两处后通过。
- `docs/COMMANDS.md` / `docs/COMMANDS_ZH.md` 起初把 YouTube 预演也写成「设置 `ai_generated=true`」；核对 `render_preview` 后改为「预演在 `warnings:` 警告（X 报告另写 `ai_generated=true`）」，避免文档声称不存在的 JSON 字段。
- `docs/PLATFORM_RULES_ZH.md` 的 §2.1 AI 声明 bullet 已很长，追加内容时保持单条 bullet 结构，避免破坏 markdownlint 的列表规则；`./scripts/lint-docs.sh --changed` 复验 0 issues。

## 怎么解决的

1. `src/article.rs`：新增 `article_ai_generated(path)`、`ai_declaration_warning(platform)`、`ai_declaration_refusal(platform)` 与 1 条单测。
2. `src/twitter_publish.rs`：`TwitterPublishOptions` / `TwitterReport` 新增 `#[serde(default)] ai_generated`，`render_text` 追加警告，`run_twitter_publish` 在 `validate_media_exist` 与浏览器之前硬拒，新增 2 条单测。
3. `src/youtube/plan.rs` / `src/youtube/cli.rs`：`CheckedPlan` 新增 `ai_declaration_required`，`VideoPlan::check()` 读 frontmatter 并往 `warnings` 追加警告，`run_upload_capture` 在 `video_copy_risk_refusal` 之前硬拒。
4. `src/app_syndicate.rs`：新增 `twitter_ai_declaration_gate`，接入 `run_twitter_publish_command` 与 `execute_twitter`，透传 `ai_generated`；`youtube_argv` 透传解析后的 `--article`；新增 5 条集成测试与 `write_ai_article` 辅助函数。
5. 文档同步：`src/help.rs`（youtube / twitter-publish 英文 notes）、`docs/COMMANDS.md` / `docs/COMMANDS_ZH.md`、`README.md` / `README_zh.md`、`docs/PLATFORM_RULES_ZH.md`（§2.1、§3.8、§3.9、总表 X / YouTube 行、变更记录新行）、`docs/ENGINEERING_LESSONS_ZH.md` / `docs/ENGINEERING_LESSONS.md` 顶部条目、`PROGRESS.md` 本轮条目。

## 证据

- 复算命令：

```bash
cargo nextest run --all-features
./scripts/evidence.sh check --at HEAD
```

- 新增测试：

```text
article::tests::article_ai_generated_reads_frontmatter_and_defaults_false_for_missing_or_unflagged
twitter_publish::tests::dry_run_ai_declaration_warns_and_carries_field
twitter_publish::tests::execute_refuses_ai_declaration_before_high_risk_copy_risk
app_syndicate::tests::twitter_publish_command_refuses_frontmatter_ai_declaration_before_copy_risk
app_syndicate::tests::publish_all_twitter_refuses_frontmatter_ai_declaration
app_syndicate::tests::youtube_upload_dry_run_warns_on_frontmatter_ai_declaration
app_syndicate::tests::youtube_upload_command_refuses_frontmatter_ai_declaration_before_copy_risk
app_syndicate::tests::publish_all_youtube_refuses_frontmatter_ai_declaration
```

## 能写成什么

「同一份 frontmatter 声明铺到多平台后，最容易漏的是总控参数透传」小切片：子命令门禁与 `publish-all` 的 argv 转发清单必须一起核对，否则门禁在单命令里全绿、从总控入口却完全不触发；顺带讲清 `--probe` 只读诊断与 `--execute` 硬拒的边界。

## 还有没解决的

- YouTube 预演只在 `warnings:` 段警告，没有往 `--json` 加 `ai_generated` 字段；X 报告带 `ai_generated=true`。
- X 无官方 AI 声明勾选框，需人工在 x.com 发布时自行标注 AI 生成内容；YouTube 需人工在 Studio 按平台要求勾选「修改或合成内容」声明。
- 未真机复测拒绝路径（纯本地判定，拒绝发生在过台账 / 读凭据 / 开浏览器之前）。
- 未跑 `./scripts/mutants.sh`（不改 `src/copy_risk.rs`）。
- 本轮只合并常规 PR，不发版、不碰 release-please PR 与并行会话 PR。
