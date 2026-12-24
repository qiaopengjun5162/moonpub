# 2026-12-25 AI 写作管线产物自动声明：`write` / `draft-from-inbox` / `polish` / `expand` / `ship --ai` 强制写 frontmatter `ai_generated: true`

**上下文**：用户反馈小红书账号已经违规并要求合规优先。上一片（#644）把 `xhs-longform` / `publish-all --xhs-longform` 的 `--execute` 接到 frontmatter `ai_generated: true` 门禁上，但声明全靠手工填：`moonpub write`、`draft-from-inbox`（含 `intake-* --draft`）、`polish`、`expand`、`ship --ai` 落盘的文件没有这个字段，AI 生成的文章直接交给 `xhs-longform --execute` 会被当成人工内容照常自动发布。AI 生成声明最不该依赖模型自报或用户记忆。

## 意图

- **写侧与读侧成对**：有 `ai_generated` 门禁就检查所有 AI 产物落盘点，`write` / `draft-from-inbox` / `polish` / `expand` / `ship --ai` 五条保存路径在写盘前由命令强制写入 `ai_generated: true`。
- **不靠模型自报**：声明由命令写入；已有 `ai_generated: false` 会被改回 `true`，没有 frontmatter 就补一段，重复标记幂等。
- **不破坏已有闸门**：空白内容原样返回（保留 `write_article_content` 的空回复闸门），保留 BOM 与前导空白；`expand` 保留原 frontmatter 的 title / digest / tags。
- **改动边界**：不动 `photo-vision`（只向 Inbox 文件追加核对段，不改文章归属）与 `humanize` 离线规则；`xhs-package` 仍不读 frontmatter；`publish-all` 仍无 `--ai` 参数；不改 `src/copy_risk.rs`。

## 输入

- 依据：`src/article.rs`（手写 frontmatter 解析器与 `Frontmatter.ai_generated`）、`src/ai_workflow.rs`（五个 AI 写盘点与 `write_article_content` 空回复闸门）、`src/xhs_longform.rs`（读侧门禁与 `run_xhs_longform` 预演 / 执行）、`src/help.rs`、`src/ship.rs`（`ship --ai` 写回后立即走 `ship_article` 门禁）。
- 前提条件：分支 `feat/ai-writing-ai-generated-mark`（独立 worktree `target/wt-xhs-longform`，避开主工作树并行会话的未提交改动），基点 `main` = `67876cb`（PR #644 合并后）。

```bash
cargo fmt --all
cargo nextest run --all-features ai_workflow article::tests
cargo nextest run --all-features ai_workflow::tests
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
定向 nextest: 83 passed（ai_workflow / article::tests）；复跑 ai_workflow::tests 21 passed
cargo fmt --all -- --check：干净
严格 clippy：0 warning
全量 nextest: 3397 passed, 2 skipped（基线 3388，新增 9 条）
check-clean: 代码形态在预算内：3729 个生产函数，在册历史债 28 笔
lint-docs --changed: Summary: 0 issues in 0 files
typos: 干净（rc=0）
git diff --check: 干净（rc=0）
check-invariants: 89 条（auto 88 / manual 1，上限 2）
check-gates: 14 道门禁与 check 链一致、gates.lock 指纹一致
evidence record @ 3dc168d（默认并行）: 3397 passed / 行覆盖 82.84% / recorded_at=2026-12-24T18:16:54Z
```

## 解释

- **为什么声明写在工具侧**：平台治理公告禁止 AI 生成内容自动发布，而模型回复不可信、用户也会忘记写；`mark_ai_generated` 放在 `src/article.rs`，把「如何改写 frontmatter」做成纯函数并单测，五个落盘点都只调它一处，避免每条路径各拼一套字符串。
- **为什么覆盖 `false` 而不是只补缺**：模型回复里可能自带 `ai_generated: false`，而落盘后的文件由 AI 生成；已有声明一律强制改 `true`，保证门禁方向不被模型输出反写。
- **为什么空白内容原样返回**：`write_article_content` 用 `content.trim().is_empty()` 拦空回复；如果补 frontmatter 把空串变成非空，空回复就会绕过落盘闸门把用户文章清空。两条既有空回复测试（`a_blank_ai_reply_never_blanks_*`）钉住这个边界。
- **为什么 `ship --ai` 的测试让 `ship_article` 立刻失败**：`ship_ai_article` 先润色写回、再 `ship_article`；用 `[wechat] auto_publish = true` + `account_type = "verified"` 让 `ship_article` 第一道门禁（`auto_publish_copy_risk_gate`）在生成封面 / 触网之前以 `BuildFailed{step:"ship"}` 返回，即可无网络断言写回文件已带 `ai_generated: true`。
- **为什么 `photo-vision` 不打标**：它只是把图像模型的可见信息追加到 Inbox 素材供人工核对，不生成文章正文，也不决定文章是否由 AI 写作。

## 问题

1. `draft-from-inbox` 的 AI 回复可能原本带自己的 frontmatter（包括 `theme: mist` 等）；`mark_ai_generated` 保留其余行、只处理 `ai_generated:` 行，不重排 frontmatter 字段顺序。
2. `expanded_article_output` 先保留原 frontmatter、再追加扩展正文；`mark_ai_generated` 在外层调用，因此原 frontmatter 的 title / digest / tags 原样保留，只多一行声明。
3. 手改删除声明或把 `ai_generated` 改回 `false` 仍可绕过门禁——工具只能替正常路径写声明，无法证明文章不是 AI 生成。

## 怎么解决的

1. `src/article.rs`：新增 `pub(crate) fn mark_ai_generated(md: &str) -> String`（空白原样返回；保留 BOM / 前导空白；无 frontmatter 前置 `---\nai_generated: true\n---\n\n`；有 frontmatter 则把已有 `ai_generated:` 行改为 `ai_generated: true`，缺则追加）；新增 3 条测试 `mark_ai_generated_inserts_declaration_into_existing_frontmatter` / `mark_ai_generated_overrides_false_and_is_idempotent` / `mark_ai_generated_prepends_frontmatter_keeps_bom_and_passes_blanks_through`。
2. `src/ai_workflow.rs`：`write_article`、`draft_from_inbox`、`polish_article`、`expand_article`、`ship_ai_article` 五处写盘前调用 `mark_ai_generated`；新增 6 条测试：`write_article_marks_generated_article_as_ai_generated`、`draft_from_inbox_marks_draft_as_ai_generated`、`polish_article_marks_rewritten_file_as_ai_generated`、`expand_article_keeps_original_frontmatter_and_marks_ai_generated`、`ship_ai_article_writes_ai_mark_before_ship_gate`、`write_article_output_trips_xhs_longform_ai_gate`（端到端：`write` 产物直接喂 `run_xhs_longform`，预演 `report.ai_generated == true` 且有 AI 警告，`execute: true` 返回 `XhsLongformError::Preflight`）。
3. `src/help.rs`：`write` / `expand` / `polish` / `draft-from-inbox` / `ship` notes 与 `xhs-longform` / `publish-all` direct lane notes 补纯英文说明（不触发 CJK 守卫）。
4. 文档同步：`docs/COMMANDS.md` / `docs/COMMANDS_ZH.md`（AI 写作命令段、xhs-longform / publish-all 行为说明、ship 表行）、`docs/PLATFORM_RULES_ZH.md`（§2.1 AI 声明 bullet、§3.3 长文直发 bullet、变更记录）、`docs/XHS_PUBLISH_ZH.md`（§2 长文 AI 声明行、§5、§6）、`README.md` / `README_zh.md`（Writing 表、`xhs-longform` 与 `ship` 行）、`docs/ENGINEERING_LESSONS_ZH.md` / `docs/ENGINEERING_LESSONS.md` 顶部新增条目（并修正上一片「不自动打标」边界的时点表述）。
5. 门禁全绿后提交 `3dc168d`（11 files, +362/-35），在干净 `src/` 树默认并行跑 `./scripts/evidence.sh record` 一次通过；随后提交 `evidence.json`、`PROGRESS.md` 与本文。

## 证据

- 代码提交：`3dc168d`（`feat(ai): AI 写作管线产物强制写入 ai_generated 声明`）
- evidence：`3dc168d` 上重录，`tests_passed=3397`、`peak_tests=3397`、`line_coverage=82.84`、`recorded_at=2026-12-24T18:16:54Z`
- 新增测试：
  - `article::tests::mark_ai_generated_inserts_declaration_into_existing_frontmatter`
  - `article::tests::mark_ai_generated_overrides_false_and_is_idempotent`
  - `article::tests::mark_ai_generated_prepends_frontmatter_keeps_bom_and_passes_blanks_through`
  - `ai_workflow::tests::write_article_marks_generated_article_as_ai_generated`
  - `ai_workflow::tests::draft_from_inbox_marks_draft_as_ai_generated`
  - `ai_workflow::tests::polish_article_marks_rewritten_file_as_ai_generated`
  - `ai_workflow::tests::expand_article_keeps_original_frontmatter_and_marks_ai_generated`
  - `ai_workflow::tests::ship_ai_article_writes_ai_mark_before_ship_gate`
  - `ai_workflow::tests::write_article_output_trips_xhs_longform_ai_gate`
- 复算命令：

```bash
cargo nextest run --all-features ai_workflow article::tests
./scripts/evidence.sh record
./scripts/evidence.sh check --at HEAD
```

## 能写成什么

「合规门禁的读侧与写侧必须成对」小切片：有了 frontmatter AI 门禁，还得回头检查所有 AI 产物落盘点都写声明，否则门禁只拦得住记得手工声明的用户；声明由工具写、覆盖模型自带的 `false`，并保证空内容原样穿过标记函数，不把空回复变非空绕过落盘闸门。

## 还有没解决的

- 不覆盖 `xhs-package` 读 frontmatter、不给 `publish-all` 加 `--ai` flag；手改删声明或改 `false` 由作者负责。
- 未真机复测长文发布成功路径（本轮运行门禁的拒绝路径仍只覆盖到本地 `Preflight` / `BuildFailed`）。
- 未跑 `./scripts/mutants.sh`（本轮只加声明函数与落盘调用，未改 `src/copy_risk.rs`）。
- 本轮只合并常规 PR，不发版、不碰 release-please PR 与并行会话 PR。
