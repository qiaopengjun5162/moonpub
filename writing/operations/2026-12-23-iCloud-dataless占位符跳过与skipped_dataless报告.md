# 2026-12-23 iCloud dataless 占位符：跳过 SF_DATALESS 并在 status / workspace / health 报告 skipped_dataless

**上下文**：Obsidian 规格 `.codeartsdoer/specs/uncommitted_obsidian` 的 M1 切片（T003–T008）：用户的 Obsidian vault 放在 iCloud Drive、约 43200 个文件里 36318 个是 dataless 占位符时 `moonpub status` 跑满 60 秒超时。前置能力 `src/system.rs::is_dataless_placeholder` 与 `read_dir_skipping` 已由并行会话的 knowledge_loop M0 落地，本轮把它接到四个消费者（`bundle` / `status` / `protocol` / `health`）并补输出字段、测试与文档。在独立 worktree `target/wt-dataless-scan`（分支 `feat/status-dataless-skip`，基点 `origin/main` `a1b3b17`）完成，不动主工作区与其它并行会话的 worktree。

## 意图

- **读目录、读文件都不碰 dataless**：`status` 列阶段目录、读 `.status.jsonl`、读 `<slug>.media_id`，`health` 递归 `walk` 与读 `waiting` 的 `media_id`，遇到 `SF_DATALESS` 一律跳过，不触发云端按需下载。
- **跳过的数量要可见**：`status --json` / `workspace --json` 顶层与每个 stage 增加 `skipped_dataless`（恒存在，0 也输出）；`workspace` 文本在总数 > 0 时打印一行，`status` 文本在每个 stage 后打印 `⚠ skipped N iCloud dataless files (not downloaded)`；`health --json` 加 `skipped_dataless`，文本在首行后给出警告。
- **schema 兼容**：`status/v1`、`workspace/v1` 的 `schema_version` 不变，新增字段放在既有字段之后；不新增门禁、不改 `invariants.toml` 编号。
- **测试可注入**：临时目录造不出真实 `SF_DATALESS` 文件，公开入口默认用真实探测，内部函数接受 `is_dataless: impl Fn(&Path) -> bool` 供单测注入闭包。

## 输入

- 依据：`.codeartsdoer/specs/uncommitted_obsidian/tasks.md` T003–T008 与 `design.md` §3.1–§3.3（注：设计稿写 `DirScan` / `read_dir_skipping_dataless`，实际 `src/system.rs` 已落地为 `is_dataless_placeholder` 与 `read_dir_skipping(dir, skip) -> (Vec<PathBuf>, usize)`，本轮直接适配现有实现，不改 `src/system.rs`）。
- 现有代码：`src/status.rs`、`src/bundle.rs`、`src/health.rs`、`src/protocol/workspace.rs`、`src/protocol/next.rs`、`tests/status_contract.rs`，以及已存在的 `src/system.rs` dataless 函数。
- 前提条件：并行会话正在共享的 `/Users/qiaopengjun/Code/Rust/moonpub/target` 上构建；本 worktree 必须设 `CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-dataless-target`，否则共享的 `target/debug/moonpub` 会被覆盖。

```bash
cd target/wt-dataless-scan
export CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-dataless-target
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run --all-features
./scripts/check-clean.sh && ./scripts/check-invariants.sh && ./scripts/check-gates.sh
./scripts/lint-docs.sh --changed && git diff --check
```

## 输出

```text
cargo nextest run --all-features: 3276 tests run: 3276 passed, 2 skipped (rc=0)
status_contract: 6 passed（含新增 status_and_workspace_json_expose_zero_skipped_dataless）
```

## 解释

- **为什么用闭包注入**：`SF_DATALESS` 是 macOS 文件系统标志位，普通临时目录没法构造。公开入口 `read_media_id_file` / `collect_articles` / `read_statuses` / `list_markdown_files` 默认传 `crate::system::is_dataless_placeholder`，内部 `*_skipping` 变体接受判据闭包，单测按路径/文件名模拟。
- **为什么 status 只计 `.md`、health 文件与目录都计**：`status` 的消费者是文章列表，非 `.md`（`.html`、`draft.json`、`media_id`）被跳过不算「漏了文章」；`health` 是整棵 vault 的巡检，任何 dataless 文件或目录都意味着内容没下载、扫描不完整，所以一起计数。阶段目录本身 dataless 时 `status` 记 1（整个阶段不可读），目录不存在记 0。
- **为什么 `health` 的 `waiting.media_id` 改走 `bundle::read_media_id_file`**：原先直接 `fs::read_to_string` 会在 `.media_id` 是 dataless 时触发下载；复用 bundle 入口后该文件按「未推送」处理，与 `check` / `status` 口径一致。
- **为什么 `skipped_dataless == 0` 时文本不打印**：正常仓库不该多出一行噪音；JSON 字段恒存在，便于脚本不需要判空。`status` 的警告只在对应 stage > 0 时打印，不聚合到全仓。

## 问题

- 共享 `CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target` 跑 `status_contract` 失败：输出 JSON 里 `skipped_dataless` 为 Null。排查发现并行会话在共享 target 里跑了 `cargo test --lib`，覆盖了 `CARGO_BIN_EXE_moonpub` 指向的 `target/debug/moonpub`；同时 `serde_json::Value` 未开 `preserve_order` 时打印按键名排序，造成「JSON 键被排序」的假象。改用独立 `CARGO_TARGET_DIR` 后 6/6 通过。
- 设计稿与已落地实现的函数签名不一致（无 `DirScan`、`read_dir_skipping` 返回元组且吞掉读目录错误），按「适配现有实现」处理；`list_markdown_files_skipping` 从原先 `AppError::Io` 变为读目录失败软失败返回空+0。

## 怎么解决的

1. `src/bundle.rs`：抽出 `read_media_id_file_skipping(path, is_dataless)`，入口先判 dataless 返回 `Ok(None)`；生产入口传 `crate::system::is_dataless_placeholder`；加单测 `a_dataless_media_id_reads_as_not_pushed`。
2. `src/status.rs`：`StatusStageReport` 加 `skipped_dataless`；`read_statuses` / `list_markdown_files` 改为走 `*_skipping` 变体，`list_markdown_files_skipping` 用 `system::read_dir_skipping` 只计 dataless `.md`；`format_status` 在 stage > 0 时追加警告行；加 4 条单测。
3. `src/protocol/workspace.rs` 与 `src/protocol/next.rs`：`stage_json` / `status_json` / `workspace_json` 输出 `skipped_dataless`，`workspace_text` 总数 > 0 时打印一行；补 7 处测试字面量并加 `status_and_workspace_json_expose_skipped_dataless`。
4. `src/health.rs`：新增 `CollectedArticles { articles, skipped_dataless }`，`walk` 跳过并计数 dataless 文件与目录，`HealthReport` 加 `skipped_dataless` 并进文本警告与 JSON；`waiting.media_id` 改走 `bundle::read_media_id_file`；适配 3 处旧测试、加 2 条新单测。
5. `tests/status_contract.rs`：新增真实二进制契约测试 `status_and_workspace_json_expose_zero_skipped_dataless`。
6. 文档同步：`docs/COMMANDS.md` / `COMMANDS_ZH.md`、`docs/USER_GUIDE.md`、`docs/AGENT_PROTOCOL*.md`、`docs/wiki/命令行参考/命令行参考.md`、`docs/ENGINEERING_LESSONS*.md`、`PROGRESS.md`。
7. 验证：独立 target 目录跑 nextest 全量、fmt、严格 clippy、`check-clean` / `check-invariants` / `check-gates`、`lint-docs --changed`、`git diff --check`、taplo check。

## 证据

- PR：<https://github.com/qiaopengjun5162/moonpub/pull/PRNUM>
- 提交：见 PR commits
- 复算命令：

```bash
cd target/wt-dataless-scan
export CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-dataless-target
cargo nextest run --all-features
cargo nextest run --all-features --test status_contract
./scripts/check-clean.sh && ./scripts/check-invariants.sh && ./scripts/check-gates.sh
./scripts/lint-docs.sh --changed && git diff --check
./scripts/evidence.sh check
```

## 能写成什么

「跳过不等于忽略」：面对 iCloud 的 dataless 占位符，最危险的不是慢，而是静默丢文件或静默触发下载——真正要守的是「遍历前先判标志位 + 跳过的数量要出现在文本与 JSON 里 + 读单个文件也走同一判据」。测试用闭包注入，把「没法在临时目录造出的文件系统状态」变成可回归的单测。

## 还有没解决的

1. 真实 iCloud vault（43200 文件 / 36318 dataless）未在本轮重跑；测试用闭包模拟 dataless，未验证真实 `st_flags` 路径在 macOS 上的端到端耗时。
2. 未跑变异测试（`./scripts/mutants.sh`）。
3. `list_markdown_files_skipping` 读目录失败从 `AppError::Io` 变为软失败空+0，这是按设计稿口径接受的语义变化，现有测试未覆盖该失败分支。
4. 其它仍直接 `fs::read_dir` / 读文件的消费者未在本轮排查（如 `doctor`、`check` 之外的工具）；后续新遍历入口需按 `ENGINEERING_LESSONS` 新条目的防复发约束接入 `system::read_dir_skipping`。
