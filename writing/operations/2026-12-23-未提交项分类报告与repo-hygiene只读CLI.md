# 2026-12-23 未提交项分类报告：`hygiene` 库与只读 `repo-hygiene` CLI（M2）

**上下文**：Obsidian 规格 `.codeartsdoer/specs/uncommitted_obsidian` 的 M2 切片（T009–T014）：把 git 工作区未提交项变成可复核、可复算的分类报告，区分源码/文档/署名、文章源文件、生成产物、备份、运行态杂项，并给出 ignore 补全建议与提交拆分分组。在独立 worktree `target/wt-hygiene-m2`（分支 `feat/repo-hygiene-m2`，基点 `origin/main` `9de6265`）完成，不动主工作区与其它并行会话的 worktree。

## 意图

- **只读分类**：解析 `git status --porcelain=v1 -z -uall`（`-z` 避免中文路径转义，重命名/复制跳过只含旧路径的额外 NUL 字段），按有序规则表给出 `Category` + 命中 `rule` + `Advice`（`commit` / `ignore` / `keep_tracked` / `review`），每个 `Item` 都带可解释的规则名。
- **可机读报告**：文本摘要先给 totals/categories/commit groups/ignore suggestions 再列 items；`--json` 输出 `hygiene/v1`（独立 bin 本地 schema，不注册进 `protocol/schema.rs`）。
- **ignore 建议表**：`writing/articles/.gitignore` 22 条（图片/音视频/元数据/备份/卡片与合规包目录，**不含** `*.md`）与根 `.gitignore` 8 条（`.miora`、`.arts/`、`.security/scan-config.json`、`tupian-preview-qrcode.*`、`.moonpub/{publish-ledger,newspic-preview,newspic-published}.json`、`.moonpub/wechat-image/`，**不**忽略 `.moonpub/status.jsonl`），只读检测 `already_present`。
- **提交拆分建议**：固定 5 组 `feedback` / `browser-headed` / `signature` / `artifacts-ignore` / `review`，逐项首个命中、并集等于 items；不执行任何 `git add` / `git commit`。
- **CLI 边界**：`repo-hygiene [--repo <dir>] [--json] [--strict] [--help]`，退出码 0 报告已输出 / 1 `--strict` 命中 `review` 项 / 2 输入或环境错误；不新增 `moonpub` 子命令，不动 `src/cli.rs` / `src/help.rs::COMMANDS` / MCP 契约。

## 输入

- 依据：`.codeartsdoer/specs/uncommitted_obsidian/tasks.md` T009–T014、`design.md` §3.4–§3.6 与 §四/§五、`spec.md` 需求 1–5。
- 现有代码：`src/lib.rs`（模块列表字母序）、`tests/module_boundaries.rs`（RULES / LEAVES）、`src/bin/landed-check.rs`（独立 bin 参数解析与退出码习惯）、`Cargo.toml`（serde/serde_json/tempfile 已有，无新依赖）。
- 前提条件：并行会话共用 `/Users/qiaopengjun/Code/Rust/moonpub/target`；本 worktree 设独立 `CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m2-target`，避免覆盖共享的 `target/debug/moonpub`。

```bash
cd target/wt-hygiene-m2
export CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m2-target
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run --all-features
./scripts/check-clean.sh && ./scripts/check-invariants.sh && ./scripts/check-gates.sh
./scripts/lint-docs.sh --changed && git diff --check
```

## 输出

```text
hygiene 单测 + module_boundaries: 18 tests run: 18 passed, 3270 skipped (rc=0)
cargo nextest run --all-features: 3286 tests run: 3286 passed, 2 skipped (rc=0)
cargo fmt --all -- --check: FMT_OK；严格 clippy: rc=0
check-clean: 3586 个生产函数 / 28 笔在册历史债
check-invariants: 89 条（auto 88 / manual 1，上限 2）
check-gates: 14 道门禁与 check 链一致
```

只读冒烟（`repo-hygiene --json`，运行前后 `git status --porcelain -uall | wc -l` 不变）：

```text
worktree 自身（feat/repo-hygiene-m2 @ 9de6265）: modified=2 untracked=2 total=4 = git status 4
  categories: source=4，其余 0；commit_groups: feedback=2 / review=2
  ignore_suggestions: 30 条中 24 条 missing（writing/articles 22 条全 missing + 根 .miora、.security/scan-config.json）
moonpub 主工作区（只读）: modified=0 untracked=1 total=1 = git status 1
Obsidian vault（只读，0.3s）: modified=32 untracked=1094 total=1126 = git status -uall 1126
  categories: other=1120 / backup=4 / source=2；skipped_dataless=0；运行前后计数不变
```

## 解释

- **为什么先 `git rev-parse --show-toplevel` 再 `git status`**：`build_report(repo)` 接受子目录或相对路径，`git status` 的路径始终相对仓库根；用 `.gitignore` 检测也必须落到仓库根，避免子目录调用时读错文件。非 git 目录返回错误由 CLI 以退出码 2 报出。
- **为什么 `-z` 解析要显式跳过重命名旧路径字段**：临时 git 仓库实测 `git status --porcelain=v1 -z -uall` 对重命名输出 `XY <新路径>\0<旧路径>\0`，旧路径字段不带 `XY` 前缀；不跳过会多出一条被当作未跟踪项的「条目」，总数与 `git status -uall` 对不上。
- **规则表为什么按「先已跟踪、再未跟踪备份 → 运行态 → `writing/articles/` → 新源码/文档 → 兜底」排序**：备份文件名可能就在 `writing/articles/` 下（`x.md.bak-020955`），运行态 `.miora` 可能落在任何目录；先判更具体的坏味道再判目录归属，保证 `Backup/Runtime` 不会被文章目录规则抢走。未跟踪的源码/文档（新文件）归 `Source`/`Docs` + `Commit`，比设计稿多覆盖的一步，理由是新文件同样是要入库的改动而不是需人工判断的杂项。
- **为什么 `.moonpub/status.jsonl` 已跟踪给 `KeepTracked`、未跟踪给 `Ignore`**：它是团队共享的发布状态日志，已跟踪就不该靠忽略规则「假装没改」；未跟踪说明是某台机器的本地状态，按运行态忽略。其它已跟踪的修改（源码/文档/署名）都是 `Commit`。
- **为什么 `commit_groups` 固定输出 5 组（含空组）**：空组让机器消费方拿到稳定形状，也让人一眼看到「这轮没有署名改动」；`review` 不隐藏任何无法归组的项，总和恒等于 `items.len()`。
- **为什么 `--strict` 只看 `Advice::Review`**：M2 阶段报告的 finding 只有「需人工确认的未提交项」一类；M4 接入插件/体检/分支检查后再并入 `stale` / `blockers` / `author_ok=false` / `in_sync=false`。

## 问题

- 严格 clippy 报 `clippy::byte_char_slices`：`xy != [b'?', b'?']` 可写成 `xy != *b"??"`，改掉后 clippy 通过。
- `GetTerminalOutput` 偶发 `ide timeout`（40504），不是命令失败；后台 nextest 结果以日志末尾 `rc=` 行与 Summary 为准。
- 设计稿的 `commit_groups` 举例把 `feedback` 写成「`src/feedback*`、`src/cli.rs`、`src/help.rs`、`src/lib.rs`、`tests/module_boundaries.rs`、`clean.toml` 与相关文档中的 feedback 行」；本轮按路径集合实现（外加 `README*.md`、`docs/COMMANDS*.md`、`PROGRESS.md`），新增的 `src/hygiene*.rs` 与 bin 不属于任何专项组，落进 `review`（不隐藏），等 M4/T026 的 `hygiene` 组建议再细分。

## 怎么解决的

1. `src/hygiene.rs`（新建）：常量 `SCHEMA = "hygiene/v1"`；枚举 `Category`（8 变体）/ `Advice`（4 变体）与 `ALL_CATEGORIES`；`RawStatus` / `Item` / `CommitGroup` / `IgnoreSuggestion` / `HygieneReport`；`parse_status_porcelain_z`（空输入、末尾 NUL、残片跳过、重命名/复制跳过旧路径、`??` 判未跟踪）；`status_entries`；`classify_path` 有序规则表；`ignore_suggestions` + `pattern_present`（精确/去前导 `/`/去尾 `/` 等价）；`commit_groups` 五组分区；`build_report`（预填 8 类零计数、`skipped_dataless: 0`）；`has_review_items`；10 条单测（解析三种边界、分类正例 12 / 反例 18、ignore 建议正反与无 gitignore 全 missing、分组互不重叠无漏、临时 git 仓库 `build_report` 计数与 `git status -uall` 一致且运行前后不变 + 改 status.jsonl→KeepTracked、非 git 目录报错、`has_review_items` 正反）。
2. `src/bin/repo-hygiene.rs`（新建）：手写参数解析（`--repo` / `--json` / `--strict` / `--help`）、`resolve_repo` 缺省用 `git rev-parse --show-toplevel`、文本与 pretty JSON 输出、退出码 0/1/2。
3. `src/lib.rs`：在 `http_client` 后追加 `pub mod hygiene;`。
4. `tests/module_boundaries.rs`：RULES 追加 `hygiene` 规则（禁止认识 app\*、cdp、cli、http_client、protocol、publish\*、push\*、render、ship、status、wechat\*、xhs、youtube），守住「只读分类库只该认识 git 输出、本地文件与 system」。
5. 文档同步：`PROGRESS.md` 末尾追加、本操作记录。

## 证据

- PR：<https://github.com/qiaopengjun5162/moonpub/pull/待回填>
- 提交：见 PR commits
- 复算命令：

```bash
cd target/wt-hygiene-m2
export CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m2-target
cargo nextest run --all-features -E 'test(hygiene) | binary(module_boundaries)'
cargo nextest run --all-features
./scripts/check-clean.sh && ./scripts/check-invariants.sh && ./scripts/check-gates.sh
cargo run --quiet --bin repo-hygiene -- --repo . --json
cargo run --quiet --bin repo-hygiene -- --repo "$HOME/Library/Mobile Documents/com~apple~CloudDocs/ObsidianMain" --json
./scripts/lint-docs.sh --changed && git diff --check
./scripts/evidence.sh check
```

## 能写成什么

「报告先可解释，再谈处置」：把未提交项分类做成带规则名的纯函数 + 只读报告，中文路径用 `-z` 不被转义、重命名条目按旧路径字段跳过、ignore 建议只读检测 `already_present`——「只读」不是口号，而是每个函数都不写盘、不调 `git add`，这样才敢在真实 mono 仓库和 iCloud vault 上直接跑。

## 还有没解决的

1. M3（T015–T017）：`--apply` 幂等写入与 `git check-ignore` 正反样例本轮未做；本轮未实际写仓库 `.gitignore`。另注意根 `.gitignore` 现有 `/*.miora` 与建议表 `.miora` 按精确行判定为 `missing`，`--apply` 时需评估是否等同匹配以免追加重复规则。
2. M4（T018–T022）：`plugin_check` / `snapshot_check` / `duplicate_slugs` / `branch_switch_blockers` 与 CLI `--check` / `--vault` / `--target` 尚未实现；`--strict` 目前只看 `Advice::Review`。
3. vault 路径（`Articles/`、`10-RAW/`、`Attachments/` 等）不在 moonpub 仓库的规则表内，1126 项中 1120 项落 `other/review`——报告能给出分项计数，但 vault 专用分类规则尚未设计。
4. 未跑变异测试（`./scripts/mutants.sh`）。
