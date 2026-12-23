# 2026-12-23 ignore 补全：`--apply` 幂等写入与 `git check-ignore` 正反样例（M3）

**上下文**：Obsidian 规格 `.codeartsdoer/specs/uncommitted_obsidian` 的 M3 切片（T015–T017）：在 M2 只读报告（`hygiene` 库 + `repo-hygiene` CLI，PR #617）基础上，提供显式 `--apply` 把缺失的 ignore 规则幂等追加到 `.gitignore` / `writing/articles/.gitignore`，并用 `git check-ignore` 正反样例证明补全后的规则能忽略产物且不误伤 `.md` 源。在独立 worktree `target/wt-hygiene-m3`（分支 `feat/repo-hygiene-m3`，基点 `origin/main` `cb870e3`）完成，**只实现与测试，不实际写仓库 `.gitignore`**。

## 意图

- **默认只读、显式写入**：不带 `--apply` 仍只输出报告与 ignore 建议（`--json` 也只在 `--apply` 时出现 `apply` 字段）；带 `--apply` 才写盘，且只写仓库根 `.gitignore` 与 `writing/articles/.gitignore`。
- **幂等 marker 块**：缺失模式写进 `# moonpub repo-hygiene ignore` 块；已有 marker 时插到 marker 行后连续非空行末尾（首个空行前），没有 marker 时保留原内容字节为前缀、空一行后追加 marker 块；无缺失模式不写盘（字节不变）。
- **写入安全**：`--apply` 只接受 git 仓库根（`git rev-parse --show-toplevel` + `canonicalize` 后必须等于传入路径）；拒符号链接目标；目标文件父目录最近存在祖先 `canonicalize` 后必须在仓库根内；非 UTF-8 文件拒绝改写。
- **正反样例**：补全后 32 条产物/备份/运行态路径 `git check-ignore -q` 返回 0；5 条 `.md` 源与 `.moonpub/status.jsonl` 返回 1；补全前先断言产物未忽略，证明判据不是恒真。

## 输入

- 依据：`.codeartsdoer/specs/uncommitted_obsidian/tasks.md` T015–T017、`design.md` D12 与 §3.4/§3.5、`spec.md` 需求 17。
- 现有代码：`src/hygiene.rs`（`ignore_suggestions` / `pattern_present` / `ARTICLE_IGNORE_RULES` / `ROOT_IGNORE_RULES`）、`src/bin/repo-hygiene.rs`（`Args` / `parse_args` / `main`）、`tests/module_boundaries.rs`（`hygiene` 规则已含 `system`）。
- 前提条件：并行会话共用 `/Users/qiaopengjun/Code/Rust/moonpub/target`；本 worktree 设独立 `CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m3-target`，避免覆盖共享的 `target/debug/moonpub`。

```bash
cd target/wt-hygiene-m3
export CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m3-target
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run --all-features -E 'test(hygiene) | binary(hygiene_contract) | binary(module_boundaries)'
cargo nextest run --all-features
./scripts/check-clean.sh && ./scripts/check-invariants.sh && ./scripts/check-gates.sh
git diff -- .gitignore writing/articles/.gitignore
```

## 输出

```text
hygiene 单测 14 + hygiene_contract 4 + module_boundaries 8: 26 tests run: 26 passed (rc=0)
cargo nextest run --all-features: 3294 tests run: 3294 passed, 2 skipped (rc=0)
cargo fmt --all -- --check: FMT_OK；严格 clippy: rc=0
check-clean: 3598 个生产函数 / 28 笔在册历史债
check-invariants: 89 条（auto 88 / manual 1，上限 2）
check-gates: 14 道门禁与 check 链一致
git diff -- .gitignore writing/articles/.gitignore: 0 行（未实际写仓库 .gitignore）
```

`--help` 新增行与文本报告冒烟：

```text
--apply        把缺失的 ignore 规则幂等追加到 .gitignore / writing/articles/.gitignore
repo-hygiene --repo . 输出 modified: 2, untracked: 1, total: 3（本 worktree 改动自身）
```

## 解释

- **为什么把建议表里的 `.miora` 改成 `*.miora`**：gitignore 里无斜杠的 pattern 只按 basename 精确匹配，`.miora` 只匹配名为 `.miora` 的文件，不匹配仓库里实际存在的 `参考公众号生成引流文章.miora`；契约测试第一次跑就报「应被忽略却没忽略：参考公众号生成引流文章.miora」。改成 `*.miora` 后，现有根 `.gitignore` 的 `/*.miora` 因 `pattern_present` 去前导 `/` 的等价规则被判 present，不会重复追加。
- **为什么 `--apply` 要对 `--repo` 做 `canonicalize` 比对仓库根**：报告读取（`build_report`）允许子目录和相对路径，但写盘不能；否则从子目录调用时 `repo.join(".gitignore")` 会落到子目录、或经 `..`/符号链接逃出仓库根。`safe_ignore_target` 再对目标本身与最近存在祖先各做一次符号链接/越界检查，形成两级边界。
- **为什么 marker 块插在首个空行前**：允许用户把 marker 块放在文件中间并继续在下面写别的规则；追加只动 marker 块本身（marker 行后连续非空行末尾），原有其它字节保持为前缀/后缀，不重排、不去注释。
- **为什么 `--apply` 先跑一遍 `ignore_apply_plan` 打印计划再执行**：T015 要求「写前输出 diff 摘要」；文本模式先打印每个文件将要追加的模式（或无缺失时打印 `nothing to apply`），再真正写入并打印 `applied` 汇总；`--json` 模式只输出最终 `{"schema":"hygiene/v1","apply":[...]}`，避免混入非 JSON 文本。
- **为什么没有 `--apply` 时 `--strict` 也不碰 `.gitignore`**：契约测试 `cli_strict_without_apply_exits_one_only_on_review_items` 锁住「有 review 项退 1、但 `.gitignore` 字节不变」，防止以后把 `--apply` 偷渡进报告路径。

## 问题

- 契约测试首次失败：`应被忽略却没忽略：参考公众号生成引流文章.miora`——建议表写 `.miora` 而实际文件名带前缀，gitignore 语义只匹配 basename 精确名；改 `*.miora` 并同步 4 处单测断言后 26 项全过。
- 严格 clippy 报 `clippy::collapsible_if`：`symlink_metadata` 的嵌套 `if let Ok(meta) ... { if meta.file_type().is_symlink() ... }` 改成 let-chain 后通过。
- 全量 nextest 首次 `3097 passed / 1 failed`：`wechat_whitelist_contract::wechat_image_default_appsecret_flow_stays_unchanged` 偶发失败，单跑 `binary(wechat_whitelist_contract)` 13/13 通过，重跑全量 3294 通过（历史 PROGRESS 已有同类记录）。

## 怎么解决的

1. `src/hygiene.rs`：新增 `IGNORE_MARKER`、`IgnorePlan`、`IgnoreApplyOutcome`；`ignore_plan`（按 `[writing/articles/.gitignore, .gitignore]` 固定顺序归并缺失模式）、`ignore_apply_plan`（校验仓库根后只读返回计划）、`apply_ignore_plan`（无缺失不写盘，有缺失走安全路径写入并返回实际追加）；私有 `canonical_repo_root` / `safe_ignore_target` / `write_ignore_append` / `append_missing_patterns` / `insert_into_marker_block` / `append_marker_block`；`ROOT_IGNORE_RULES` 第一项 `.miora` → `*.miora`。新增 4 条单测：首次写入保留原字节且第二次幂等、已有 marker 块时插到块末、拒绝嵌套路径与非 git 目录、拒绝符号链接目标（`cfg(unix)`）。
2. `src/bin/repo-hygiene.rs`：`HELP` 加 `--apply` 与只写两个 `.gitignore` 的边界说明；`Args` / `parse_args` 加 `--apply`；新增 `print_apply_plan` / `print_apply_outcomes` / `run_apply(repo, json)`，错误打印到 stderr 返回 2；`main` 在 `resolve_repo` 后按 `parsed.apply` 走 `run_apply` 并退出。
3. `tests/hygiene_contract.rs`（新建，4 个测试）：`ignore_plan_apply_then_git_check_ignore_separates_artifacts_from_sources`（补全前正反断言 → apply → 32 条产物/备份/运行态 `check-ignore` 0、5 条 `.md` 与 `.moonpub/status.jsonl` 1 → 第二次 apply 幂等字节不变）；`cli_apply_is_idempotent_and_dry_run_never_writes_gitignore`（无 `--apply` 文本/JSON 均不写盘且 schema 为 `hygiene/v1`；`--apply --json` 两次幂等；文本第二次含 `nothing to apply`）；`cli_apply_rejects_nested_repo_path_and_non_git_directory`（嵌套路径与外部目录 rc=2、stderr 含「仓库根」、不落盘）；`cli_strict_without_apply_exits_one_only_on_review_items`。
4. 文档同步：`PROGRESS.md` 末尾追加、本操作记录。

## 证据

- PR：<https://github.com/qiaopengjun5162/moonpub/pull/618>
- 提交：见 PR commits
- 合并 `origin/main`（#619 youtube 非阻塞空读修复）后本分支与 main 在 `PROGRESS.md`（末尾双方各追加一条，保留两条）与 `evidence.json` 冲突；变基后重录证据：提交 `f35b042`，全量 **3298 passed / 2 skipped**、行覆盖 **81.94%**、`source_hash` `7e9531b0…`、`recorded_at` `2026-12-23T13:11:11Z`。
- 复算命令：

```bash
cd target/wt-hygiene-m3
export CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m3-target
cargo nextest run --all-features -E 'test(hygiene) | binary(hygiene_contract) | binary(module_boundaries)'
cargo nextest run --all-features
./scripts/check-clean.sh && ./scripts/check-invariants.sh && ./scripts/check-gates.sh
git diff -- .gitignore writing/articles/.gitignore
./scripts/lint-docs.sh --changed && git diff --check
./scripts/evidence.sh check
```

## 能写成什么

「写盘权限要单独赚」：只读报告可以吃子目录、任意相对路径，写入却必须证明「你给的就是仓库根」——`canonicalize` 对仓库根与传入路径做全等比对、目标文件与最近存在祖先各查一次符号链接与越界，再用 marker 块保证幂等与原有字节不变；测试里先用 `git check-ignore` 证明补全前确实没忽略、补全后产物全忽略且 `.md` 源全保住，负向样例和正向样例成对出现，判定器才不是恒真检查。

## 还有没解决的

1. M4（T018–T022）：`plugin_check` / `snapshot_check` / `duplicate_slugs` / `branch_switch_blockers` 与 CLI `--check` / `--vault` / `--target` 尚未实现；`--strict` 目前仍只看 `Advice::Review`。
2. 本轮未实际对仓库执行 `--apply`（按 T015/T017 只实现与测试）；真实仓库补全 `.gitignore` 需用户确认后单独执行并在 PR 里审阅 diff。
3. 未跑变异测试（`./scripts/mutants.sh`）。
4. vault 专用分类规则与 M5（T023 体检快照重算、T024 `--apply` 细分）默认不做，需用户确认。
