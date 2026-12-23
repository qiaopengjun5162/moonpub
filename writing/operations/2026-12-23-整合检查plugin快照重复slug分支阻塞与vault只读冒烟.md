# 2026-12-23 整合检查：插件/快照/重复 slug/分支阻塞与 vault 只读冒烟（M4）

**上下文**：Obsidian 规格 `.codeartsdoer/specs/uncommitted_obsidian` 的 M4 切片（T018–T022）：在 M2 只读报告（#617）与 M3 `--apply` 幂等写入（#618）之上，新增四项整合检查并接进 `repo-hygiene` CLI：`plugin_check`（仓库与 vault 插件版本/署名/`node_modules`，不读 dataless manifest）、`snapshot_check`（`30-INDEX/文章管线体检.md` 7 天过期阈值）、`duplicate_slugs`（`Articles/drafts` ∩ `Articles/ready`）、`branch_switch_blockers`（切换目标分支的冲突文件与三选项，不执行 switch/stash）。在独立 worktree `target/wt-hygiene-m4`（分支 `feat/repo-hygiene-m4`）完成，**全部只读、不写 vault、不切分支、不实际写 `.gitignore`**。

## 意图

- **只读整合**：四项检查只读文件/目录项与只读 git 命令；vault 侧 `manifest.json` 与体检快照先判 dataless 占位符，命中则不读内容（真实 vault 实测 0.115s 返回）。
- **CLI 合并结构**：`--check all|hygiene|plugin|health|branch`（默认 `all`）、`--vault <dir>`、`--target <branch>`（默认 `main`）；省略 `--vault` 跳过 plugin/health/duplicate；`--json` 输出 `hygiene/v1` 报告顶层 + 条件性子对象 `plugin` / `snapshot` / `duplicates` / `branch_switch`。
- **`--strict` 口径**：hygiene 存在 `Review` 项，或 `!plugin.in_sync`、`!plugin.author_ok`、`snapshot.stale`、`!branch.can_switch` 时退出 1（design §3.5）；**duplicates 不计入 strict**（设计括注只列 stale/blockers/author_ok/in_sync；重复 slug 属人工判断项，报告里全量列出）。
- **字段兼容**：分支检查子对象键名用 `branch_switch` 而非 `branch`——报告顶层已有 `branch`（当前分支名字符串），`insert_json` 现在遇到已有键直接报错拒覆盖，避免静默改写既有字段。

## 输入

- 依据：`.codeartsdoer/specs/uncommitted_obsidian/tasks.md` T018–T022、`design.md` §3.4/§3.5/D7/D8/D10、`spec.md` 2.3–2.5。
- 现有代码：`src/hygiene.rs`（`parse_status_porcelain_z` / `status_entries` / `git_output` / `git_text` / `build_report`）、`src/bin/repo-hygiene.rs`、`tests/hygiene_contract.rs`。
- 前置：基于 `origin/main` `144a6b7`（#618 合并后）。独立 `CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m4-target`。

```bash
cd target/wt-hygiene-m4
export CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m4-target
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run --all-features -E 'test(hygiene) | binary(hygiene_contract) | binary(hygiene_checks_contract) | binary(module_boundaries)'
cargo nextest run --all-features
./scripts/check-clean.sh && ./scripts/check-invariants.sh && ./scripts/check-gates.sh
CARGO_TARGET_DIR=$CARGO_TARGET_DIR ./scripts/evidence.sh record
```

## 输出

- 限定测试 `test(hygiene) | binary(hygiene_contract) | binary(hygiene_checks_contract) | binary(module_boundaries)`：**35 passed**（含新增库单测 5 条、CLI 契约测试 4 条）。
- 真实 vault 只读冒烟（T022）：

```text
$ repo-hygiene --repo /Users/qiaopengjun/Code/Rust/moonpub \
    --vault "$HOME/Library/Mobile Documents/com~apple~CloudDocs/ObsidianMain" \
    --check all --json > target/vault-smoke-all.json
RC=0   墙钟 0.115s
plugin: repo_version=0.4.2, vault_manifest_dataless=true, vault_version=null,
        in_sync=false, author_repo="Paxon Qiao", author_ok=false, node_modules_present=true
snapshot: path=30-INDEX/文章管线体检.md, date=2026-09-06, age_days=108, stale=true, reason=stale
duplicates: []   （对照 ls：drafts 7 个 .md、ready 84 个 .md，交集确实为 0）
branch_switch: target=main, can_switch=true, blockers=[], merged_branches=[feat/tutorial-guide-absorb]
$ find "$VAULT" -newer target/vault-smoke-marker -type f | wc -l
0
```

- 门禁：`check-clean` **3632 个生产函数 / 28 笔在册债**；`check-invariants` **89 条（auto 88 / manual 1）**；`check-gates` **14 道一致**；严格 clippy 0 warning；`cargo fmt --all -- --check` 通过。

## 解释

- `plugin_check`：读仓库 `obsidian-plugin/manifest.json` 与 vault `.obsidian/plugins/moonpub/manifest.json`；vault 侧先调注入的 dataless 判定，命中则 `vault_manifest_dataless=true` 且不读内容；`in_sync = repo_version.is_some() && repo_version == vault_version`；`author_ok = author_repo == "寻月隐君"`；`node_modules_present = repo.join("obsidian-plugin/node_modules").exists()`；缺文件/解析失败/版本不一致/署名不一致/缺 `node_modules` 都进 `notes`，不 panic。
- `snapshot_check`：`30-INDEX/文章管线体检.md` 优先取含 `生成时间` 行的 `YYYY-MM-DD`，否则全文首个合法日期；自实现 `days_from_civil`/`civil_from_days`（Hinnant 算法）做日期差，`age_days > 7` 为 `stale`；`reason` 取 `fresh`/`stale`/`unparsable`/`missing`/`dataless`/`unreadable`；库函数 `today` 由参数注入，CLI 用 `today_ymd()`（UTC 日期）。
- `duplicate_slugs`：只 `read_dir` 目录项取 `.md` 文件名 stem，`BTreeSet` 交集天然按 slug 排序，不读内容。
- `branch_switch_blockers`：`git status --porcelain=v1 -z -uall` 取 tracked 修改/untracked 集合；tracked ∩ `git diff --name-only -z HEAD <target>`，untracked ∩ `git ls-tree -r --name-only -z <target>`；另用 `git branch --merged <target>` 列已合并本地分支（排除 target 与当前分支）；`options` 无阻塞 1 条、有阻塞 3 条（保留改动切换/暂存后切换/等待并发会话）；目标分支不存在返回错误 → CLI rc=2。
- CLI：`Checks::has_findings` 汇总 strict 判据；`report_json` 在 `hygiene/v1` 顶层上按 `--check` 条件插入子对象；`insert_json` 拒绝覆盖已有键。

## 问题

- 首次限定测试 33 项中 2 项失败：`cli_check_all_...` 断言 `parsed["branch"] == "feat"` 与 `parsed["branch"]["target"] == "main"` 矛盾——**报告顶层 `branch` 是当前分支名字符串，检查子对象同名 `branch` 把它覆盖了**。修法：子对象改键名 `branch_switch`，`insert_json` 增加撞名拒覆盖守卫；契约测试与 HELP 同步。另 3 条失败是夹具里 `git switch -cq feat` 被 git 误解析（`fatal: invalid reference: feat`），改为 `git switch -c feat`。
- 严格 clippy 报 `clippy::collapsible_if`：`extract_snapshot_date` 里嵌套 `if line.contains("生成时间") { if let Some(date) ... }` 改成 let-chain。
- 审查时发现 `parse_ymd_exact` 对 10 字节但含多字节字符的串切片可能落在字符边界外 panic：改为先按字节校验 4 位数字-2 位数字-2 位数字形状再切片，单测补 `"一二三a"`（10 字节）与 `"2026-12-2"` 两条。
- 未变基前用旧基点（缺 #619 非阻塞修复）跑全量 nextest，命中已知偶发 `wechat_whitelist_contract::wechat_image_default_appsecret_flow_stays_unchanged`；变基到含 #619 的 `origin/main` 后重录证据重跑全量。

## 怎么解决的

1. `src/hygiene.rs`：新增整合检查段（`REPO_PLUGIN_MANIFEST`/`VAULT_PLUGIN_MANIFEST`/`AUTHOR_EXPECTED`/`SNAPSHOT_REL`/`SNAPSHOT_STALE_DAYS` 常量，`PluginCheck`/`plugin_check`/`plugin_check_with`/`read_manifest_value`/`manifest_string`，`SnapshotCheck`/`snapshot_check`/`snapshot_check_with`/`extract_snapshot_date`/`find_date`/`parse_ymd_exact`/`days_from_civil`/`civil_from_days`/`today_ymd`，`DuplicateSlug`/`duplicate_slugs`/`markdown_slugs`，`BranchCheck`/`branch_switch_blockers`/`verify_branch_exists`/`split_nul`/`merged_local_branches`/`branch_options`）；新增 5 条单测覆盖正反样例（版本一致/不一致/缺 `node_modules`/dataless 注入不读、快照 stale/fresh/unparsable/missing/dataless、日期互逆与非法日期、5 个同名 slug + 空交、分支阻塞/只读/已合并分支/目标不存在）。
2. `src/bin/repo-hygiene.rs`：`CheckKind`、`Args{vault,check,target,...}`、`parse_args`；`Checks`/`has_findings`/`run_checks`；`print_plugin`/`print_snapshot`/`print_duplicates`/`print_branch`/`print_checks`；`insert_json`/`report_json`；`main` 按 `--check` 运行并输出文本或 JSON，`--strict` 命中 `has_review_items || checks.has_findings` 退出 1，检查错误退出 2。
3. `tests/hygiene_checks_contract.rs`（新建，4 条 CLI 契约测试）：`blocked_fixture`（插件一致署名规范、快照 2020-01-01 过期、1 个重复 slug、`feat` 分支脏 `src/a.rs` 与 `main` 冲突）与 `clean_fixture`（全绿）上验证 all/选择性子集/省略 `--vault`/未知 `--check` 与不存在 `--target` rc=2/文本各区段/`--strict` 命中与放行，并断言 vault 文件清单与快照内容、仓库工作区状态保持不变。
4. 文档同步：`PROGRESS.md` 末尾追加、本操作记录。

## 证据

- PR：<https://github.com/qiaopengjun5162/moonpub/pull/620>
- 证据重录（变基到 `origin/main` `144a6b7` 后）：提交 `3b9796c`，全量 **3307 passed / 2 skipped**、行覆盖 **82.02%**、`source_hash` `a3e74621…`、`recorded_at` `2026-12-23T13:34:56Z`
- 复算命令：

```bash
cd target/wt-hygiene-m4
export CARGO_TARGET_DIR=/Users/qiaopengjun/Code/Rust/moonpub/target/wt-hygiene-m4-target
cargo nextest run --all-features -E 'test(hygiene) | binary(hygiene_contract) | binary(hygiene_checks_contract) | binary(module_boundaries)'
./scripts/check-clean.sh && ./scripts/check-invariants.sh && ./scripts/check-gates.sh
./scripts/lint-docs.sh --changed && git diff --check
./scripts/evidence.sh check --at HEAD
```

## 能写成什么

「别让新字段吃掉旧字段」：给既有结构化输出追加检查子对象时，最隐蔽的破坏不是报错而是同名覆盖——报告里的 `branch` 是当前分支名字符串，新加的「分支收尾检查」也想叫 `branch`，JSON 真值断言第一次就把这层矛盾掀出来；用 `insert_json` 撞名即错把这类问题钉在工具层，再靠契约测试同时断言旧字段仍是字符串、新对象另有其名。

## 还有没解决的

1. vault 专用分类规则与 M5（T023 体检快照重算、T024 `--apply` 细分）默认不做，需用户确认；快照重算会写 vault，属外部目录修改。
2. `duplicates` 不计入 `--strict`（按 design §3.5 的口径），重复 slug 只在报告里列出。
3. 本轮未实际写仓库 `.gitignore`、未对 vault 执行任何写操作。
4. 未跑变异测试（`./scripts/mutants.sh`）。
5. 本轮只合并常规 PR，不发版、不碰 release-please PR。
