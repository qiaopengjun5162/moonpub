# MoonPub 任务板（2026-12-14）

> 证据基线：`origin/main = 10d2e24`（#377 已于 09:49:39Z MERGED），`Cargo.toml = 0.4.53`，#365 正在提 `0.4.54`。
> 合并态实测（在 `8ee65ed` 上，非当前 main）：nextest 2097 passed / 1 skipped、行覆盖 84.47%、invariants **60 条**（main 实测值）、gates `[[` 段 10 个。
> 开放 issue 0 个；开放 PR：#365（release-please）。
> 本表所有数字都要在动手前重取一次——这个仓库两分钟内就会变（实测：`wt-receipt` 从 37 个脏路径变 0，根工作树未提交量从 +6103 涨到 +8571）。

## 0. 这份表怎么用

- **一行 = 一个 commit = 一个问题**。写不出「这一行解决的那个具体问题」的行，就不该存在。
- 每条的「怎么证明它会红」不是可选项。本项目的既有纪律是：*红线不写在提示词里，写进能被变异测试打到的代码*（`AGENTS.md`）。只有绿灯没有红色证据的 commit 不合格。
- 类型即语义：`fix` 修真实用户路径 / `test` 补会红的守卫 / `refactor` 搬家不改行为 / `feat` 新增能力 / `chore(evidence)` 重录证据 / `docs` 口径同步。
- `chore(evidence)` 必须**单独一个 commit**，永远不和功能 commit 混——`evidence.sh record` 要求工作树与 HEAD 一致，混着写会录不进真实数字。

## 0.1 实现语言铁律（本版修正）

本仓的巡检工具**一律是 `src/bin/*.rs`，`scripts/*.sh` 只做 `exec cargo run --quiet --bin <name> -- "$@"` 转发壳**（实测：`check-invariants.sh:12`、`check-gates.sh:11` 就是这个形状；2026-12-26 起 `coverage` / `evidence` / `mutants` / `supply-chain` 等编排脚本也已迁进 `src/bin/*.rs`，shell 不再保留任何逻辑，守卫见 `tests/rust_first_scripts.rs` / `invariants.toml` id=90）。

两条后果：

- 新工具写在 `src/bin/`，shell 只做转发；**不允许**新增 `scripts/*.sh` 承载判定逻辑。
- `release 只打包主二进制`，独立 bin 需本地构建，所以 CI 里必须走 `cargo run --bin`，不能假定预编译资产存在。

补充口径（与 `AGENTS.md`「## 实现语言铁律」互指）：仓库维护的脚本/工具**一律用 Rust 实现**，**禁止新增 Python 脚本（`*.py`）**——含巡检/判定工具、对账脚本、一次性验证脚本与构建/发布辅助脚本；仅「万不得已或特殊情况」可例外，且必须在 PR 描述或 `writing/operations/` 操作记录写明理由与不可替代原因，标注「需用户确认 / 登记豁免」，经用户确认并登记到 `tests/python_free_repo.rs` 的 `EXEMPT_PYTHON_PATHS` 后才可合入。守卫见 `tests/python_free_repo.rs` / `invariants.toml` id=85 与 `tests/rust_first_scripts.rs` / `invariants.toml` id=90。

## 1. 冲突模型：为什么会撞，撞在哪

三个**全局序列化点**，任何并行批次都不能同时写它们：

| 序列化点 | 冲突原因 | 排程规则 |
|---|---|---|
| `invariants.toml` | `id` 单调追加，两分支各取 61 必撞号；且 `taplo fmt --check` **不查重复键**，撞号不会在 pre-commit 红，只有 `check-invariants.sh` 报解析失败才发现（2026-12-14 实测事故） | 分支只在**文件末尾追加**新 `[[invariant]]` 块，绝不重排既有行、绝不动数组缩进（本仓口径 2 空格）；id 按泳道预留区段发号（见 §2 末列） |
| `PROGRESS.md` | 每条会话都在文件末尾追加一条，两个分支必落同一位置（已记入工程教训，#336/#340 两次事故） | push 前必跑 `git merge-tree --write-tree origin/main HEAD`；冲突时按时间顺序先上游后自己 |
| `src/help.rs` + `src/cli.rs` + 四份命令文档 | 加一个命令要同时动 `help::COMMANDS`、`cli.rs::SUBCOMMAND_JSON_COMMANDS`、`app.rs` 分支、`lib.rs` mod、README×2、`docs/COMMANDS*`×2，且 `overview_fits_on_one_screen` 的 83 上限与 `documented_command_count_lower_bound_matches_registry` 的十位区间会一起红 | **一个波次只允许一个泳道加命令**；跨 60 的那次改动单独成一个 commit，把六份文档的说法一起改 |

`src/app.rs` 是 `CODEBASE_AUDIT_ZH.md` 自己点名的「风险 1：会继续变成总控大文件」——它同时是所有新命令的执行分支落点。这是结构性事实：**加命令这件事本身就是串行的**。所以 §3 的泳道设计让大部分任务不加命令，加命令的任务集中在波次边界。

## 2. 泳道与独占路径

同泳道内**顺序执行**（它们共享文件），跨泳道**可并行**（独占路径两两不相交）。

| 泳道 | 独占可写路径 | 只读依赖 | id 预留区段 |
|---|---|---|---|
| W0 现场保全与仓库卫生 | `scripts/`、`tests/`（新增文件）、`.gitignore` | 全部 | — |
| W1 门禁自证 | `src/bin/`、`gates.toml`、`invariants.toml`、`.cargo/mutants.toml` | `Justfile` | 61–70 |
| W2 bili 收编 | `src/bili/`、`src/receipt.rs` | `src/plugin.rs` | 71–82 |
| W3 微信收编 | `src/wechat.rs`、`src/publish.rs`、`src/ship.rs`、`src/push_browser.rs`、`src/request.rs` | `src/receipt.rs` | 83–92 |
| W4 xhs 收编 | `src/xhs.rs`、`src/xhs_package.rs` | `src/receipt.rs` | 93–98 |
| W5 YouTube 新平台 | `src/youtube/`（全新目录） | `src/receipt.rs` | 99–108 |
| W6 协议层类型化 | `src/protocol/` | 所有 `--json` 消费者 | 109–116 |
| W7 Obsidian 插件 | `obsidian-plugin/` | `--json` 输出 | — |
| W8 封面 / 主题 / 版式 | `src/cover/`、`src/theme.rs`、`src/cards.rs`、`src/quote.rs`、`src/render.rs` | `src/help.rs` | — |
| W9 输入侧 | `src/intake/`、`src/memoir.rs`、`src/radar/`、`src/fetch.rs` | `src/protocol/` | 117–124 |
| W10 对外口径 | `docs/`（除红线文档）、`README*.md`、`docs/index.html` | 全部 | — |
| W11 人工证据 | `docs/first-run-evidence/`、`writing/` | — | — |

`docs/ARCHITECTURE_BOUNDARIES_ZH.md` 是 169 条红线的**唯一真源**，`AGENTS.md` 里「共 N 条、M 字节」是自指数字（实测 169 条 / 118365 字节）——这两个文件由 **W10 独占**，且必须在每次红线新增后重数，否则文档与真实条数分叉且没有任何守卫会红（既有教训）。

## 3. 波次

```
波次 1（现在就能开工，四条泳道零交叉）
  W0 · W7 · W8 · W5(仅设计+目录骨架，等人类 OAuth 前置)
波次 2（依赖 W0 的 T001–T004 判据工具落地）
  W1 · W2 · W9
波次 3（依赖 W2 的 trait 形状定稿）
  W3 · W4 · W5(实现)
波次 4（独占 src/protocol/，不与 2/3 并行）
  W6
波次 5（贯穿，但每个波次末集中做一次）
  W10 · W11
```

---

## 4. 任务表

### W0 · 现场保全与仓库卫生（不加命令，零交叉）

| ID | 问题（具体、有证据） | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T001 | 根工作树落后 main 62 个提交、`Cargo.toml` 仍 0.4.46，却有 52 文件 +8571 行未提交；一次 `git clean -fd` 就没了 | 已建 `refs/snapshot/bili-wip-2026-12-14` = `8ce5b86e`（不碰索引/工作树/钩子）；本行把该动作固化成 `src/bin/wip-snapshot.rs` + `scripts/wip-snapshot.sh` 转发壳 | 在造了 3 个未跟踪文件的合成仓库里跑：`git for-each-ref refs/snapshot/` 非空，且 `git status --porcelain` 与 `git diff --cached` 逐字节不变 | — |
| T002 | squash 落地后 `ahead` 数与 `git cherry` 的 patch-id 都不能判「合没合」：本轮实测 `feat/publish-receipt-contract`（已合并为 #374）仍报 3/3 未落地 | **已做**：`src/bin/landed-check.rs` + `scripts/landed-check.sh` 转发壳。三层：`ahead==0` → 内容层对分支动过的每个文件做 **三向 blob 比对**（merge-base / 分支尖 / base 尖）→ 仅在内容判不了时用标题层佐证。状态 `CLEAN` / `LANDED(content\|title\|fuzzy)` / `SUPERSEDED` / `BACKLOG` | `--selftest` 9 个场景（含 `--json` 形状契约）+ **三个变异探测**：砍掉修改侧判据→场景 7 红；砍掉内容等价→场景 2 红；把 merge-base 换成 base 尖→场景 2b/3/5 全红 | T001 |
| T003 | 80 个本地分支里真积压只有两处，其余是僵尸——但僵尸掩盖了真信号（本轮工具实测见 §8） | `landed-check.rs --hygiene`：列可删分支（state 为 `LANDED(*)` + 未被 worktree 检出），**只列不删** | 断言 `feat/publish-receipt-contract` 在可删列表；`docs/a21-receipt-mutants`（有未落地改动）不在 | T002 |
| T004 | 13 个 worktree 中 `wt-syndicate` 与 `wt-wiki` 的检出分支已名存实亡（前者被从 `chore/evidence-a285338` 切到 `main`），没人知道哪个还活着 | 同 bin 补 worktree 占用面报告：脏路径数、最后 commit 日期、是否被开放 PR 使用 | `wt-receipt`（曾对应 OPEN PR #377）不得进「可回收」列表 | T003 |
| T005 | `wt-clean` 里有未跟踪的 `src/bin/check-clean.rs`（代码形态棘轮门禁，见 §W1），未进任何分支，一次切分支就丢 | 把它提交到 `codex/clean-code-gate` 并开 PR，或明确作废 | 提交后 `git -C target/wt-clean status --porcelain -uall` 无该文件 | T001 |
| T006 | `writing/assets/2026-12-13-radar-proxy-03-site-stats.py` 已在 main 里被跟踪，是仓库内唯一的 `.py`，与「一次性脚本也先写 Rust」的方向（`refactor/invariants-rust`、`refactor/xhs-evidence-rust`、`feat/rust-native-tooling`）相反 | **已处理（2026-12-20）**：脚本已 Rust 化为 `src/bin/site-stats.rs`（遵 §0.1），旧 `.py` 删除 | 守卫见 `tests/python_free_repo.rs`：`no_tracked_python_files` / `no_workspace_python_files_except_external_skills`；`git ls-files '*.py'` 为空 | — |
| T007 | 本轮取证暴露：复用 shell 的 `for` 循环里 `$b` 与 zsh 函数目录名串台，输出不可信；三次长命令静默丢输出 | 把「长命令必须重定向到 `target/*.log` 再读」写进 `AGENTS.md` 常用验证段之外的一处操作性条款（避免与 W10 撞 `docs/`） | 文档 lint 通过；`./scripts/lint-docs.sh --changed` | — |
| T008 | 本地 `main` 分支停在 `a285338`，落后 `origin/main`（现 `10d2e24`），任何从本地 `main` 起的新 worktree 都会一开始就落后 | `landed-check.rs --sync-main`：`fetch` + `--ff-only`，被占用或脏时明确报错而不是强切 | 合成场景：main 被某 worktree 检出且脏时，退出码非 0 且头指针不变 | T004 |
| T009 | `feat/preflight-links` 远端分支在 squash 合并后仍存在（被 `wt-wiki` 检出，`--delete-branch` 会连带删 worktree），远端残留污染后续 PR 的分支候选列表 | 先 `git worktree remove target/wt-wiki`，再删远端分支；顺序写进 `landed-check.rs --gc` | `gh api repos/.../branches/feat/preflight-links` 返回 404 | T003,T004 |
| T010 | 没有一条门禁保证 `scripts/*.sh` 的写法安全，而 #377 刚修的正是 `/bin/bash 3.2` 里 `$VAR` 紧贴全角标点被算进变量名的崩行 | `tests/shell_portability.rs` 已随 #377 落地（10d2e24），本行只补一条：转发壳必须保持 `exec cargo run --quiet --bin <name> -- "$@"` 单行形状，出现判定逻辑即红；**已补（2026-12-26）**：`tests/rust_first_scripts.rs` 递归扫描全仓维护用 shell 脚本与 `.githooks/` hook（跳过历史取证快照 `writing/assets/` 与构建缓存），含 `if` 分支或幽灵 bin 都会红（登记在 `invariants.toml` id=90） | 在转发壳里塞一个 `if [[ ]]` → 测试红 | T011 |

### W1 · 门禁自证（独占 `src/bin/` + `gates.toml` + `invariants.toml`）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T011 | ~~PR #377 OPEN / BLOCKED~~ **已完成**：#377 于 2026-12-14T09:49:39Z MERGED，main tip = `10d2e24`，`tests/shell_portability.rs` 已进 main | 无需再做；本行改判为「合并态复验」：在 `10d2e24` 上重跑 check-invariants / check-gates / 全量 nextest，把 #377 引入的 check 链新依赖与 `gates.toml` 登记对账 | 少登记一道 check 依赖 → check-gates 红 | — |
| T012 | `tests/shell_portability.rs` 是字节扫描 + `bash -n` 双轨，注释自己承认「3.2 独有的写法它抓不到，那由字节扫描负责」——但没证明它在**没有 bash 3.2** 的 runner 上仍能抓到那一类 | 用注入式夹具补一条：假 bash 不可用时字节扫描仍须独立生效（不能因 `bash -n` 跳过而整组变绿） | 把「找不到 bash 就 `return`」写进测试 → 该守卫必须红 | T011 |
| T013 | `check-gates.sh` 是审计者却不进 `check` 链（自证会无限递归），于是「谁对账审计者」只能靠它自己的 `--selftest`；但 `--selftest` 的 8 个场景没有任何东西保证它们不退化 | 给 `check-gates.sh --selftest` 加一条 CI 步骤显式跑它，并在 `gates.toml` 里以 `manual`+`why` 登记「审计者由自身 selftest 自证」 | 删掉 CI 里那一步 → check-gates 的 `runner` 类型条目会红 | T011 |
| T014 | `invariants.toml` 已到 60 条，`kind=manual` 受 `max_manual` 上限约束，但**上限是多少、还剩几格**没有任何输出 | **已补（2026-12-26）**：`check-invariants.rs` 结束时打印 `auto/manual/max_manual` 与剩余 manual 额度，并加 `summary_line` 单测 | 把 `max_manual` 调成 0 必须红（合成仓库跑 `--selftest`） | — |
| T015 | `check-invariants.sh` 抓到了 `duplicate key 'also'`，但这条能力没有被自测覆盖：删了它，下次撞号还是只有 CI 里那一次机会 | **已补（2026-12-26）**：`--selftest` 增加「重复键」场景，必须报 `解析失败`；场景数已随实现增至 13 | 故意让检查器吞掉解析错误时该场景红 | T014 |
| T016 | `taplo fmt --check` 不查重复键（已建记忆），而 pre-commit 里 taplo 是唯一碰 TOML 的钩子——TOML 语义正确性完全依赖 `check-invariants.sh` 一个消费者 | 给 `gates.toml` 里 TOML 相关条目补 `tool` 说明，并确认 `check-toml`（pre-commit）能抓重复键；若不能，补一条 Rust 检查（`toml` crate 解析） | 造一份含重复键的 `gates.toml`，观察是哪一道先红、是否有一道会红 | T015 |
| T017 | ~~被 `docs/a21-receipt-mutants` 阻塞~~ **阻塞已解除**：它就是 #380（`1a1f429`，已合），但 #380 只落了差量范围修正，未碰下面的输出项，且本任务必须建在它之上 | 只补 #380 没碰的部分：输出「计划数 / 已跑 / 并发占用提示」，检测到同机已有 cargo-mutants 进程时打印一次警告（不阻断） | 起一个假进程占位，脚本必须打出警告行；`--list` 数与 `mutants.json` planned 一致 | T011,#380 |
| T018 | 并行度超过 4 会把慢测试从 6 秒拖到 22 秒，使「已抓住的变异体」被 SIGTERM 误判成超时（`AGENTS.md` 明写，但没有门禁守默认值） | **已补（2026-12-26）**：`mutants.rs` 把并行度上限钉成 `MAX_JOBS = 4` 常量；默认 CPU 与显式 `-j` 统一走 `resolve_jobs`，显式传 `-j > 4` 时打印警告并封顶到 4，单测锁住边界值与 `jobs_explicit` 标记 | 传 `-j 8` 时实际生效值 ≤4；`resolve_jobs("8", true)` 返回 4 且带警告 | T017 |
| T019 | `coverage.sh` 卡的是 Lines 列，但 `cargo llvm-cov report` 三列百分比同屏，引用错列会得出不同结论（既有教训明写） | **已补（2026-12-26）**：`coverage.rs` 不再把门槛交给 `--fail-under-lines`，而是捕获 summary 输出，按表头识别 `Lines` 分组的 `Cover` 列（`header_columns` + `line_coverage_from_summary`），输出显式标注 `[gate column: Lines]`；单测用列序重排的假表证明仍取 Lines 而非 Regions/Functions | 造一份列序不同的假输出（Lines 组排第一），`line_coverage_from_summary` 仍返回 81.67% 而不是 80.47% / 78.17% | — |
| T020 | 覆盖率下限 78%，实测 84.47%，**余量 6.5 个点没有任何棘轮**：一次只删测试不改代码的 PR 照样绿 | 引入「只减不增」的覆盖率棘轮：把实测值写进一个账本文件，低于账面红、高于账面要求同步 | `--selftest`：账本 84、实测 83 必须红 | T019 |
| T021 | 变异测试与覆盖率都只能证明「这行执行过/改错有人发现」，`tests/module_boundaries.rs` 的依赖自检「别把那条删掉，删了整组规则会变成恒真」同样没有对账 | **已补（2026-12-27）**：把扫描与规则判定改为可传根目录的 `scan_in` / `boundary_violations_for`；新增 `boundary_rules_fail_for_a_synthetic_violation_repo` 用临时仓库注入 `provenance -> ship` 禁用边，断言规则必须报红且无害 `provenance -> theme` 边放行；登记到 `invariants.toml` id=2 的 `also` | 注掉违规边判定后合成仓库测试必须红；删掉无害放行对照会留下只报不判的假绿风险 | — |
| T022 | ~~落地该工具~~ **已被别的会话实装**：2026-12-14T18:30 分支 `codex/clean-code-gate`（提交 `0fe452d`，**未合并**）已完成 `src/bin/check-clean.rs` + `clean.toml` + `scripts/check-clean.sh` + `gates.toml` 登记 + `invariants.toml` id=60 + `Justfile` 的 `clean` 挂进 `fast`/`check` + CI 一步 + 16 场景 `--selftest`。**但它的 merge-base 是 `7922170`（早于 #377），那个 id=60 已被 #377 的 `shell_portability` 占走** | 本任务改判为「等它合并后复验」：合并时必须把它的 id 抬到 **61**，并核对登记的 `why` 与 `--selftest` 标志真的被 `check-gates.sh` 认账，不重复实现 | 不新增证据；它的三条反向场景已写在自己的 `--selftest` 里。但 `git merge-tree --write-tree origin/main 0fe452d` 实测 `Justfile` 与 `invariants.toml` **双双 CONFLICT** | 已被 `codex/clean-code-gate` 占，排在它合并之后 |
| T119 | `check-invariants.sh` **不查重复 id**：`grep -n 'duplicate\|uniq -d\|重复' scripts/check-invariants.sh` 零命中。两个分支各取 id=60 时 `taplo fmt --check` 也不拦（它不查语义），手工和完只要两块 `[[invariant]]` 都留下，门禁全绿而 id 不再唯一——而 id 是报告与追溯的引用键 | **已补（2026-12-26）**：`check-invariants.rs` 的 `id_problems` 显式检测重复 id 并列出重复次数与 title；`--selftest` 增加「id 重复」场景并断言 detail 含「重复」和两个 title | 去掉重复诊断后 `--selftest` 因 detail 不含「重复」而红 | T015 |

### W2 · bili 收编到中立契约（独占 `src/bili/`、`src/receipt.rs`；MULTIPLATFORM 第六节步骤 2）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T023 | `Risk` 现在住在 `src/bili/mod.rs`，而 `invariants.toml` id=48 的三条守卫符号钉在 `src/bili/mod.rs::` 路径上——**单独抬 `Risk` 会静默挖空一条红线** | 把 `Risk` 与 `PublishCapability` 一起上移到中立层，同批改 id=48 三条守卫符号路径 | 先只搬 `Risk` 不改守卫 → `check-invariants.sh` 必须红（这是本任务的正例自测） | T022 |
| T024 | `PublishCapability` 的 `preview` / `execute` 拆分只是设计草案，没有类型约束 | 在 `src/receipt.rs` 定义 trait（`preview`/`execute`/`capability`），先不接任何平台 | 空实现编译不过（缺方法即红） | T023 |
| T025 | 新红线 1：`preview` 不得发起网络请求（`MULTIPLATFORM` §7 待登记） | 给 bili 实现 `preview` 并复用现有 `render_plan`；登记 id=71，守卫用打 `MockWechat` 式本地假服务的计数断言 | 在 `preview` 里塞一次 `agent.call()` → 计数断言红 | T024 |
| T026 | 新红线 2：`execute` 只能在 `risk.mutates()` 且显式 `--execute` 下被调；`reachability == PackageOnly` 时即便有 `--execute` 也不许调写接口 | 在工作流层加闸门；登记 id=72 | 去掉 `mutates()` 判定 / 把 `PackageOnly` 分支放开，两个变异各打一条守卫红 | T025 |
| T027 | 新红线 3：`published()` 只能由平台真实状态置位，`PackageReady` 恒 false；「接口没报错」不等于发布成功 | 实现 `Execution` 映射；登记 id=73 | 把 `PackageReady` 的 `published()` 改成 `true` → 直接断言红 | T024 |
| T028 | 写通道一个重试都不许（bili 投稿重复提交是真实事故面），现在靠注释与 review 守 | `execute` 内部禁重试：把重试环拆出来并加计数守卫 | 注入一次重试 → 计数 >1 红 | T026 |
| T029 | Cookie 只发创作中心域，泄漏到其它域是凭据事故 | 加一条按 host 白名单发 cookie 的守卫（复用 `tests/http_policy.rs` 的凭据脱敏窗口口径） | 把 cookie 挂到非创作中心 host → 红 | T028 |
| T030 | 标题 ≤80 字、`tid`/`copyright` 必填这些平台硬约束散落在实现里 | 抽成 `capability()` 声明 + 一份契约测试 | 改成 81 字仍通过 → 红 | T029 |
| T031 | 视频生成属于第二期：本泳道只处理「已有 mp4 → 发布」，但根工作树正在写 `src/bili/subtitle.rs`（未跟踪），有越界风险 | 确认字幕属于「发布已有视频」还是「生成内容」，把边界写进 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 一条红线（走 W10 提交） | 人工判断项，无机器判据（登记为 `kind=manual` 并写 `why`/`review`） | T023 |
| T032 | 根工作树的 bili 图文投稿（`image_post.rs`）改动量最大，却落在落后 62 个提交的树上 | 从快照 `8ce5b86e` 里切出仅 `src/bili/*` 的最小 diff，rebase 到当前 main 单独成 PR | 落地后 `git diff --stat origin/main -- src/bili` 为空 | T001,T023 |
| T033 | bili 现有 `render_plan` 与 `submit` 是两条路径，收编后 `preview` 必须复用前者而不是新写一份 | 改造 `preview` 走 `render_plan`，删掉重复拼装 | 变异 `render_plan` 里的关键字段 → `preview` 输出测试必须红 | T025 |
| T034 | 变异测试没证明过「预演不发请求」这条会被抓到（`MULTIPLATFORM` §9 要求"被变异测试抓到过，不是只见过绿"） | 对本泳道新守卫跑 `./scripts/mutants.sh`，把存活变异写进 `.cargo/mutants.toml` 的 `exclude_re` 并逐条写理由 | 结论数 == `mutants.json` planned 数（#374 修过的对账） | T025–T030 |
| T035 | `tests/module_boundaries.rs` 要证明 `bili` 与 `wechat`/`xhs` 平级互不相认；收编后 `receipt.rs` 是共同依赖，边界表要更新 | 更新边界断言，允许依赖 `receipt`、禁止依赖其它平台模块 | 在 `bili` 里 `use crate::wechat` → 红 | T024 |
| T036 | 收编后 `bili submit` 的终端输出与 `--json` 形状可能漂移，用户脚本会断 | 字节级钉住 `--json` 输出形状（照 `xhs_receipt_wire_shape_is_never_renamed_by_the_contract` 的做法，写完整 JSON 字面量） | 改任一字段名 → 红 | T027 |

### W3 · 微信收编（独占 `src/wechat.rs`、`src/publish.rs`、`src/ship.rs`、`src/push_browser.rs`）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T037 | 微信草稿的 `published` 语义未定：本方案暂按 `Mutating` + `published=false`（草稿已建、非已发布），但 `MULTIPLATFORM` §8 明写这条**需要人拍板** | 取得人类决策并写回 §8，再定实现 | 无机器判据（人类前置） | T027 |
| T038 | 微信草稿创建走 API，后台配置走 CDP，两条路径的合成回执未定义 | `wechat` 实现 `PublishCapability`：`preview` = API dry-run 组包，`execute` = `add_draft` | 在 `preview` 里真调 API → 计数红 | T037 |
| T039 | 新增微信 API 端点必须同时加一条打 `MockWechat` 的测试（`AGENTS.md` 铁律），收编会引入端点调用重排 | 为每个被收编的端点补/对 `MockWechat` 测试 | 删一条 mock 测试 → 对应端点守卫红 | T038 |
| T040 | 浏览器自动化那部分**不能用单测假装覆盖**（同一铁律），但回执里的 `Skipped` 需要能表达「CDP 软失败」 | 把 CDP 步骤的软失败映射成 `Skipped{code}`，不动 API 主流程 | 让 CDP 步骤返回 Err 时 `report.passed` 仍为 true 且草稿已建 | T039 |
| T041 | 保存后必须 `location.reload()` 复核（`step_fucha`），重载后页面状态才是成功标准；但 `ship` 的成功判定目前混用了「点了没报错」 | `ship` 的成功只认 `step_fucha` 的真实落库状态 | 把 `step_fucha` 结果丢弃仍报成功 → 红 | T040 |
| T042 | 原创弹窗的作者信息异步加载，未就绪就确认会被「作者不能为空且不超过8个字」拦截且弹窗不关 | 显式等待可见 `input.js_author` 就绪 + 校验失败重试（重试只允许发生在 UI 侧，不算写通道重试，需在注释与守卫里分开命名） | 假页面延迟注入作者字段，脚本必须等到而不是提前确认 | T041 |
| T043 | Vue 模型忽略 JS 合成点击（`isTrusted=false`）：picker 弹窗的「确认」必须走 CDP 可信鼠标事件；`position:fixed` 弹窗 `offsetParent` 为 null，可见性要用 `getClientRects().length` | 把这条判据抽成一个共用 helper，禁止各处自己写可见性判断 | 把 helper 换回 `offsetParent` 判断 → 弹窗类守卫红 | T042 |
| T044 | 保存前必须关闭残留弹窗，否则整轮设置不落库；这条只有人工回归能验 | 加一条「保存按钮不可点时先关弹窗再重试一次」的可观测日志 + 人工回归项进 W11 清单 | 人工判据（记 `kind=manual`） | T043 |
| T045 | preview-send 必须显式提供接收微信号（`--to` / `WECHAT_PREVIEW_TO` / `.moonpub/preview_to`），未配置时应提示一次并软跳过，不阻断 configure | 用 `Skipped{code:"no_preview_recipient"}` 表达，替掉现在的文本提示 | 未配置接收人时 configure 仍 pass 且回执里有该 code | T040 |
| T046 | `MOONPUB_DEBUG_PROXY=1` 必须打脱敏 URL，不能打 `access_token` query；cookie 通道走 `agent_direct` 恒定直连所以没有那行日志 | 加一条日志形状守卫：出现 `access_token=` 即红 | 把 redact 关掉 → 守卫红 | T039 |

### W4 · xhs 收编收尾（独占 `src/xhs.rs`、`src/xhs_package.rs`）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T047 | #374 只把 `published` 收成 `Execution::Published`，xhs 的 `skipped` 仍是自有形状 | 映射到共享 `Skipped`，保持 JSON 字段名不变（`xhs_receipt_wire_shape_is_never_renamed_by_the_contract` 钉着） | 改任一字段名 → 字节级断言红 | T027 |
| T048 | xhs 无对外发布 API，走 CDP，`Reachability` 应声明为什么？「PackageOnly」还是「BrowserOnly」未定 | 定 `capability()` 声明并登记红线（走 W1 id=94） | 声明与实现路径不一致 → 守卫红 | T047 |
| T049 | 单篇 ≤18 图、3:4、EXIF/GPS 剥离、文案过滤、台账去重，这些纪律散在实现里 | 逐条抽成 `capability()` 字段 + 契约测试 | 把 18 改成 19 → 红 | T048 |
| T050 | `xhs-package` 的封面 CDN 路径依赖 `filetransfer?action=upload_material&type=image` 必须带 `writetype=doublewrite&groupid=1`，否则只有数字 fileid | 加一条 URL 参数完整性守卫 | 去掉 `writetype` → 红 | T049 |
| T051 | 不要用 fileid 拼造 CDN URL（`operate_appmsg` 报 ret=-1） | 断言 `cdn_url` 为空时不许回退到拼造，而是显式 `Skipped` | 把空 `cdn_url` 换成拼造值 → 红 | T050 |
| T052 | 台账去重依赖 `.moonpub/status.jsonl`（根工作树现在就有它的未提交改动），并行任务同时写会互相踩 | 明确该文件是运行时状态而非源码：加 `.gitignore` 或改用 append-only + 冲突容忍 | 两个进程同时追加不丢行 | T001 |
| T053 | `xhs_analyze` 在 main 已存在（`src/app.rs`/`cli.rs`/`lib.rs` 命中），但它是否属于 Publish 组存疑——纯调研类命令应与 radar/bili 同组放 `help::Group::Import` | 复核分组并加守卫：Import 组命令不得声明 mutating | 把 `xhs-analyze` 挪进 Publish 组 → 红 | — |
| T054 | 对本泳道新守卫跑变异测试 | 同 T034 | 结论数 == planned 数 | T047–T051 |

### W5 · YouTube 新平台（独占全新目录 `src/youtube/`；**这是架构成立与否的判据**）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T055 | 人类前置未完成：Google Cloud 项目 + 启用 API v3 + OAuth 同意屏幕 + client id/secret + 真实视频文件。这一步 Agent 不能代劳 | 记为阻塞项并写清前置清单（唯一非代码任务） | 人工确认 | — |
| T056 | 新红线 4：`youtube` 适配器不得读取 bili / xhs / 微信的凭据文件（平级隔离的延伸） | 建 `src/youtube/` 空模块 + `lib.rs` mod，先只登记 id=99 与守卫 | 在 youtube 里 `use crate::bili` → `module_boundaries` 红 | T055 |
| T057 | OAuth 2.0 才能上传，API key 不行 | `auth.rs` 只做 token 交换，凭据只从环境变量 / `.env` 读 | 传 API key 时明确拒绝而不是静默失败 | T056 |
| T058 | `videos.insert` 上传有**独立配额桶**（默认每天/每分钟 100 次，每次 1 单位），与其它端点共享的每天 10000 单位不是一个池 | `capability()` 里声明配额模型，`--dry-run` 打印预计消耗 | 把两桶混为一谈 → 契约测试红 | T057 |
| T059 | 2026-11-02 起未验证 API 项目上传的视频不再强制 private；这条会漂 | 把「查证日期 + 依据 URL」写进模块注释，并让 `Reachability` 声明可独立改 | 人工判据 + 文档 | T058 |
| T060 | `snippet`/`status` 元数据结构与微信/小红书的字段完全不同，硬塞统一 struct 会退化 | 元数据留在 `youtube::` 内部，只把结果收成 `PublishReceipt` | 把平台专有码写进 `detail` → §8 待定红线的守卫红 | T056 |
| T061 | **判据**：新增平台时对 `src/bili`/`src/xhs`/`src/wechat.rs` 的 diff 必须为 0（注册项除外） | 加一条 CI 守卫：`youtube` 分支 PR 里出现这三处文件变更即红（`src/lib.rs`/`src/cli.rs` 注册项白名单） | 在 `wechat.rs` 加一行注释 → 红 | T060 |
| T062 | `tests/module_boundaries.rs` 要覆盖 `youtube` 且证明零横向依赖 | 补边界表条目 | 同 T056 | T061 |
| T063 | 新命令 `youtube` 要进注册表：`help::COMMANDS`（56 → 57）、`cli.rs::SUBCOMMAND_JSON_COMMANDS`、`app.rs` 分支、四份命令文档、`overview_fits_on_one_screen` 的 83 上限 | **本波次唯一允许加命令的 commit**，集中改完 | `every_registered_command_is_recognized_by_parser` 与 `human_facing_command_lists_cover_every_command` | T061 |
| T064 | 对本泳道新守卫跑变异测试 | 同 T034 | 结论数 == planned | T063 |

### W6 · 协议层类型化（独占 `src/protocol/`；**不得与 W2/W3/W4 并行**）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T065 | `CODEBASE_AUDIT` 风险 2：`--json` 输出「主要是手写 JSON 字符串，而不是 serde 结构体」，字段一致性靠测试而不是类型系统兜 | 先做盘点：列出 `src/protocol/` 里所有手写拼接点，产出一张表（纯 `docs` commit，不改代码） | 表里的数量 == `grep` 实测数量（由脚本对账） | — |
| T066 | 手写字符串没有 schema 版本，插件/Agent 无法判兼容 | 给每个 `--json` 输出补 `schema` 字段（先只加，不改结构） | 删 `schema` → 契约测试红 | T065 |
| T067 | 挑最稳定的一个命令（`workspace`）先转结构体 | 用 serde 替手写，保持字节级输出不变 | 完整 JSON 字面量断言（照 xhs 的做法） | T066 |
| T068 | 逐个迁移 `status` / `check` / `capabilities`，**每迁一个单独 commit** | 同 T067 | 同 T067 | T067 |
| T069 | 错误契约（`src/protocol/error.rs`）与 `exit_code` 注册表的关系没写清：根工作树现在正在改这个文件 | 等根工作树落地后再动；先登记为待办 | 人工 | T068 |
| T070 | `json_error_contract.rs` 是集成测试，覆盖不到「某命令漏挂 error 注册」 | 加一条从注册表出发的穷举测试 | 新增一个未登记的错误码 → 红 | T069 |
| T071 | 协议层越稳定，`AGENTS_PROTOCOL` 文档越需要与代码同源 | 用 `documented_command_count_lower_bound_matches_registry` 同款做法：文档里的 N 从代码取，不硬编码 | 命令数跨区间不改文档 → 红 | T070 |
| T072 | `--json` 输出里的路径必须脱敏（插件首页已有此纪律） | 加脱敏守卫到协议层，而不是各命令自己做 | 输出绝对家目录路径 → 红 | T068 |
| T073 | `preflight --json` 的 `checks` 三元（id/status/message）是本轮新加的，形状未进注册表 | 登记进协议 schema | 改 id 字面量 → 红 | T066 |
| T074 | 迁移完成后删掉旧的手写 builder，但 `src/protocol.rs` 与 `src/protocol/` 可能并存 | 确认唯一入口（红线：`src/protocol.rs` 是唯一协议 builder 入口，不许把 builder 塞回 `src/app.rs`） | 在 `app.rs` 里拼 JSON → 守卫红 | T068–T073 |

### W7 · Obsidian 插件（独占 `obsidian-plugin/`；可与任何 Rust 任务并行）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T075 | `CODEBASE_AUDIT` 风险 3：插件重要性已升到首页，验证手段没跟上——缺 Obsidian DOM 层交互测试 | 补 `workflow-ui.test.mjs` 的 DOM 层用例（三种上下文：无当前文件 / Markdown / 图片） | 删掉上下文分支 → 用例红 | — |
| T076 | 飞书 / 照片的确认窗口与结果工作台按钮没有端到端回归 | 补确认窗口 → 结果工作台的状态迁移测试 | 把按钮回调改名 → 红 | T075 |
| T077 | 单实例替换已有回归，但「旧模态关闭后再打开新实例」只在 Node 侧测 | 补连续开合的场景序列 | 允许并存两个实例 → 红 | T076 |
| T078 | M3 唯一未勾的一条：「再有一个真实入口继续复用这层协议」——插件是候选 | 把插件的某条入口从自拼流程改为消费 `workspace --json` | 协议字段缺失时插件必须显式报错而非静默降级 | T075 |
| T079 | 社区市场暂缓（`KNOWN_LIMITS`），BRAT 安装路径是唯一推荐 | 校核 BRAT 文档与实际 `manifest.json` 一致 | 版本号/ID 不符 → 新增一致性测试红 | — |
| T080 | 插件不得保存 AppSecret（`ROADMAP` v0.6 不做项） | 加一条静态扫描：插件源码里出现 secret 字段名即红 | 注入一个 `appSecret` 字段 → 红 | T079 |
| T081 | 插件只在用户明确触发时调 `push`/`ship`，且必须提示哪些命令触达微信 API 或打开 Chrome | 风险 target 的展示逻辑加断言 | 把 mutating target 渲染成无提示 → 红 | T078 |
| T082 | `preflight` 是否接入插件当前文章工作台（`ROADMAP` 当前下一步 6）未决 | 出一页评估（做/不做/怎么做），不写代码 | 人工判据 | T081 |
| T083 | 改插件要同时跑 `cd obsidian-plugin && npm ci && npm test && npm run build`（`AGENTS.md` 附加验证） | 把这条写进 PR 模板的检查项，并确认 CI 真跑 | 删 CI 步骤 → CI 红 | T075 |
| T084 | 正式化清单（v0.6）没有落地的检查表 | 写 `obsidian-plugin/` 的发布清单，含 `evidence-status --strict` 关联 | 清单缺项 → 人工 review | T079–T082 |

### W8 · 封面 / 主题 / 版式（独占 `src/cover/`、`src/theme.rs`、`src/cards.rs`、`src/quote.rs`、`src/render.rs`）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T085 | `feat/literati-cover` 有 10 个脏文件全在 `src/cover/*` 与 `docs/index.html`/`demo/`，未提交、未开 PR，与 main 的 #368/#376 成果可能重叠 | 逐文件判定：已被覆盖的丢弃，仍独有的切成小 PR | 判定表随 commit 附 | — |
| T086 | 配色红线（禁用黄色系）只有两份判据：`src/theme.rs::YELLOWISH_THEMES` 与 `src/cover/mod.rs::YELLOWISH_STYLES`，三个消费者从它取 | 复核两份清单与三个消费者（安装向导、`layout-recipes`、隐式回退提示）仍一致 | 三道闸门 `no_recipe_recommends_a_disabled_yellow_theme` 等必须都在 | T085 |
| T087 | 封面 22 种、主题 31 种、Block 20 种这些对外数字由 `landing_page_catalog_numbers_match_source_registries` 对 `STYLE_NAMES` 数组 | 新增/删除风格时该测试自动对账——确认 `docs/index.html` 没有手抄副本 | 手抄一个数字 → 红 | T086 |
| T088 | 封面改完不能只看 900×500，还要核 900×383 横版裁切、500×500 方形裁切、约 360px 缩略图；判定是像素启发式不是文字识别 | 把 `cover-safe-zone` 的三种视图判据补上「渐变背景必须肉眼复核」的显式 warn 输出 | 造一张文字跑出安全区的合成封面 → 越界比例非 0 | T087 |
| T089 | `preflight` 只把 safe-zone 当 warn，不硬拦发布（这是设计选择，已记 `AGENTS.md`） | 加一条测试锁住「warn 不影响 `passed`」，防止有人顺手改成 fail | 把它改成 fail → `preflight` 既有测试红 | T088 |
| T090 | `cards --png` / `xhs-package --cards`（#376）引入 `src/card_html.rs`（542 行），与封面渲染的关系未写进红线 | 明确 `card_html` 是否允许依赖 `cover`，写进 `module_boundaries` | 加一条非法依赖 → 红 | T089 |
| T091 | `layout: quote` 的分界「引文不带页脚、普通文章带页脚」由测试锁，但 `--cover` 输入路径（#368）加了新分支 | 复核该分界在 `--cover` 路径下仍成立 | 引文带二维码 → 红 | T090 |
| T092 | 本泳道新守卫跑变异测试 | 同 T034 | 结论数 == planned | T085–T091 |

### W9 · 输入侧（独占 `src/intake/`、`src/memoir.rs`、`src/radar/`、`src/fetch.rs`）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T093 | `feat/intake-video`（接 vkh，已归档逐字稿不重复转写）判为 BACKLOG，但其独有源文件为 0、main 已命中 `vkh` 标记——需内容级判定是否已落地 | 用 `scripts/landed-check.sh` 判，若已落地则删分支，否则补 PR | 判定结果可复算 | T002 |
| T094 | `fix/title-readability-check`（radar 标题「看得懂」两道检测）同上 | 同上 | 同上 | T002 |
| T095 | M4 唯一未勾的一条：飞书入口继续收口成更完整的流程说明或 UI 入口 | 出收口方案（文档 + 一个入口改动），或明确作废 | 人工 | — |
| T096 | `radar` 的 velocity 复扫实测只落在 `writing/` 操作记录，没有可重跑的证据链 | 把复扫做成一条可重复的只读命令 + 证据输出 | 断网时命令必须软失败而不是假数据 | T094 |
| T097 | `memoir` 的第二步（接草稿箱 + 封面）等用户看过效果再定（`PROGRESS.md` 自述） | 记为等待人类判据，不排代码任务 | 人工 | — |
| T098 | 照片 intake 的 HEIC 明确跳过并提示（微信不收、本构建跨平台不解码）——这条边界没有守卫 | 加一条：HEIC 出现在集合里必须产生可见 `Skipped` 而非静默丢弃 | 把提示改成静默 → 红 | — |
| T099 | 照片素材的「文件时间（非拍摄时间）」标注是事实纪律，改错就是编造 | 变异测试直接打这条（已有受控变异记录，需固化成守卫） | 把文案改成「拍摄时间」→ 测试红 | T098 |
| T100 | 本泳道新守卫跑变异测试 | 同 T034 | 结论数 == planned | T093–T099 |

### W10 · 对外口径与红线文档（独占 `docs/`、`README*`；**每波次末集中做一次，波次内串行**）

| ID | 问题 | 这一个 commit 做什么 | 怎么证明它会红 | 依赖 |
|---|---|---|---|---|
| T101 | `AGENTS.md` 的「共 N 条、M 字节」是手抄，**今天没有任何守卫引用它**（2026-12-14 实测：`git grep` 遍 `tests/` 与 `src/bin/`，无一处出现 `ARCHITECTURE_BOUNDARIES_ZH` 的条数/字节）。main 此刻恰好一致（实测 169 条 / 118365 字节，与 AGENTS.md 两处说法相符），纯靠人肉对齐 | **本 commit 的交付物就是那条守卫本身**：从 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 取真值（`grep -c '^- '` / `wc -c`），对 `AGENTS.md` 两处说法（索引段 + 「唯一真源」句）逐字符断言 | 把红线文档删一行不改 AGENTS.md → 红；改 AGENTS.md 数字 → 红（照 `documented_command_count_lower_bound_matches_registry` 的做法：真值从源文件取，不硬编码） | — |
| T102 | `docs/PROGRESS.md` 是重定向存根，禁止抄版本号或完成度摘要（三条由 `tests/doc_version_contract.rs` 锁） | 复核该存根仍干净 | 抄一个版本号 → 测试红 | T101 |
| T103 | `ROADMAP.md` 的「当前源码版本」必须等于 `Cargo.toml` 的 `version` | 加进同一条契约测试（若尚未覆盖） | 改一边不改另一边 → 红 | T102 |
| T104 | 活文档里的安装链接一律 `releases/latest/download/<asset>`，禁止 `releases/download/vX.Y.Z`（2026-11-06 修过一次仍漏三份） | 全仓 grep 一次，快照文档白名单同步进 `doc_version_contract.rs` | 在非快照文档写死版本 → 红 | T103 |
| T105 | `docs/moonpub.rb` 是带真实 sha256 的 Homebrew 模板，没有对应 release 资产时不能只改版本号和 URL | 加一条 sha256 与 release 资产存在性的对账（可 `manual`） | 人工判据 | T104 |
| T106 | 命令数从 56 涨到跨 60 时，README×2 / COMMANDS×2 / AGENTS 的「50+」说法同时过期 | T063 落地后紧跟一个 docs commit 统一改说法 | `documented_command_count_lower_bound_matches_registry` | T063 |
| T107 | `KNOWN_LIMITS_ZH.md` 的 `--links` 非确定性描述要保留实测例子（第二次把 `example.com` 报成 `unreachable`） | 复核描述与实现一致，不写成 bug | 人工 | — |
| T108 | `docs/COMMANDS*` 与 README 的命令示例由 `tests/readme_commands.rs` 从真实 README 抽 `moonpub ...` 喂给 `Options::parse` | 复核新增命令的示例能被解析 | 写一个不存在的 flag → 红 | T106 |
| T109 | 每次加新对外数字都要照「登记在注册表、由测试对账」做，不能只写进文档 | 立一份「对外数字登记表」条款，列出现有的两类（catalog 数字、命令数） | 手写一个新数字不加守卫 → review 拦（`manual`） | T101 |
| T110 | 修真实用户路径/隐私/发布/跨平台问题后，必须按模板补「现象/根因/修复/防复发/证据」 | 本轮 taplo 不查重复键的教训已补，检查本波次是否还有只留在聊天里的结论 | 清单核对 | T101–T109 |

### W11 · 人工证据与发布（独占 `docs/first-run-evidence/`、`writing/`；**不可机器化的部分**）

| ID | 问题 | 这一个 commit 做什么 | 验收 | 依赖 |
|---|---|---|---|---|
| T111 | `PROGRESS.md` 明确「不要把本地单元测试通过写成真实微信端验证通过」，但当前 main 之后的真实回归未做 | 跑一轮真实微信回归并脱敏归档（藏 AppSecret/token/手机号） | `evidence-status --strict` 过 | — |
| T112 | 首次体验三条入口（插件首页、飞书工作台、照片工作台）证据是 11 份旧归档，`--links`、`cards` 之后未更新 | 重跑并补新证据 | `release-check --strict` 过 | T111 |
| T113 | 对外主推 release 前必须**下载 release 资产**跑 smoke，源码构建二进制不能替代 | 对 0.4.54（#365 落地后）下载资产做五平台 smoke | 逐字节 checksum + 渲染 smoke | T112 |
| T114 | release smoke 里 `new <title>` 生成的文件名保留大小写，后续 `render`/`check` 路径必须完全一致，工作流统一用小写连字符 | 复核 workflow 里的标题形态 | CI 绿 | T113 |
| T115 | 所有会编译 Rust 的 CI job 必须显式 `env: RUSTFLAGS: ""`（`target-cpu=native` 会在不同 runner CPU 上以 SIGILL 随机崩） | 新增 job 时照抄；本行做一次全量核对 | 列出三个 job 的该行存在性 | T113 |
| T116 | 微信 40164 invalid ip：以本次错误里的 `current IP` 为准，不能让用户无限累积历史 IP | 复核错误提示文案是否按此口径 | 人工核对文案 | T111 |
| T117 | `evidence.sh record` 要求工作树与 HEAD 一致，合并态证据常在最后一刻过期 | 把「合并后立即重录」写进 PR 落地流程 | 每条 PR 合并后有一个独立 `chore(evidence)` commit | T020 |
| T118 | 本波次全部落地后重跑合并态验证（不能只看 CI，CI 跑的是变基基线） | 建临时 worktree checkout 新 main，跑 check-invariants / check-gates / 全量 nextest / 真实二进制冒烟 | 数字与文档一致 | 全部 |

---

## 5. 进度可观测：每条任务影响哪一格

| 现有格子 | 当前判断 | 推进它的任务 |
|---|---|---|
| 核心 CLI / 配置 / 状态 90% | 命令完整，错误提示与 dry-run 待改 | T063、T073、T081 |
| 渲染 / Block / Theme 95% | 已能产出微信 HTML | T085–T092 |
| WeChat API 推送 85% | 仍需更多错误场景文档 | T037–T046、T116 |
| CDP 浏览器自动化 89% | 合集/发表仍未启用 | T040–T044、T076 |
| 安装 / Release 100% | 资产已校验 | T113–T115 |
| 文档 / 教程 100% | 口径活文档 | T101–T110 |
| 测试 / CI / 审计 89% | 门禁齐 | T011–T022、T034/054/064/092/100 |
| 代码结构 92% | 拆分进行中 | T061、T065–T074、T090 |
| **对外承诺「技术用户 Beta」** | v1.0 产品化仅 55–60% | W11 全条 |

## 6. 需要人类拍板、Agent 不许自行推进的（7 条）

1. 微信草稿到底算「改了平台状态」还是「本地准备」→ 决定 T037/T038 的回执语义。
2. `PublishReceipt::detail` 要不要卡死「一句话 + 下一步」并禁止平台专有码（T060）。
3. YouTube 的 Google Cloud / OAuth 前置（T055）。
4. X 按量付费预算（纯文本约 $0.015/条、带 URL 约 $0.20/条）；快手的**企业主体**；抖音代发的**党政机关/事业单位**资质——这三处不是技术问题。
5. `Reachability` 要不要加「定期复核」提醒机制，还是接平台时现查。
6. 契约是否泛化到输入侧（现方案刻意不做，若做应另起一份文档）。
7. 插件是否接 `preflight`（T082）。

## 7. 已知失效风险（引用本表前必读）

- 本表所有文件路径与数字取自 `10d2e24`。根工作树在取证期间从 +6103 涨到 +8571 行、`wt-receipt` 从 37 个脏路径变 0，`#377` 从 OPEN/BLOCKED 到 MERGED 也发生在写本表的几分钟里 —— **并行会话正在写，本表任何一行动手前都要重取一次状态**。
- 「独占路径」只在有人真的按泳道建 worktree 时成立。同一分支上跨泳道改动，整张表失效。
- T063 是全表唯一一次加命令；如果别的任务也想加命令，必须排在 T063 之后并重新核对 83 上限与十位区间。

## 8. T002 落地后新增的事实（2026-12-14，工具实测，不是推测）

首次取证时对 82 个本地分支跑 `landed-check --base origin/main`（11 秒，base = `10d2e24`）：13 CLEAN、46 已落地、**21 SUPERSEDED**、**2 BACKLOG**。同一条命令在 19:10 复跑（base 已到 `9286076`，7 秒）变成 **12 CLEAN、46 已落地、21 需人工确认、3 BACKLOG**，再跑一次（base = `1a1f429`）是 **12 CLEAN、47 已落地、21 需人工确认、3 BACKLOG**（83 个分支，多出来那条是本分支自己）—— 数字随 main 前移而变，引用本节任何一格前先重跑一次（§7 的失效风险在半小时内兑现了两次）。

- **三条 BACKLOG：一条是人工对账漏的真积压，两条是正在做的活（其中一条是本分支自己）。** 今天我曾结论「真积压只有 4 处」，那个数偏低——工具翻出 main 至今没有、内容却在分支上的东西：
  1. `codex/full-article-cover-ai-automation`：`docs/superpowers/plans/2026-06-26-full-article-cover-and-ai-cover.md` 与 `.../specs/2026-06-26-...-design.md` 两个文件 main 上没有（同目录兄弟文件都在）。
  2. ~~`docs/a21-receipt-mutants`~~ → **已随 #380 落地，不再是积压**（见下方冲突一）。历史上它带的是 `scripts/mutants.sh` +21/−5（提交 `3a980a2`）与 `docs/TEST_COVERAGE_ZH.md`。
  3. `codex/clean-code-gate`：19:10 那次复跑新增的一条，内容就是 §3 W1 里 T022 的那批文件。**它不是积压，是活跃分支还没合**——这条恰好说明 BACKLOG 的正确用法是「先看它是不是正在做的活」，不是「立刻捡回来」。
  4. 本分支自己（`feat/landed-check`）也被报 BACKLOG 3，三条就是本 PR 还没进 main 的三个新文件——工具判得了自己。
- **⚠ 冲突一（已自愈，18:54）：`scripts/mutants.sh` 的那条占主分支已落地。** `docs/a21-receipt-mutants` 就是 **#380**（提交 `1a1f429`，“变异差量档按 merge-base 取”），合并后重跑 landed-check：已落地数 46 → **47**，该分支从 BACKLOG 里直接消失。工具报的是「正在做的活」，不是「需要挖回来的死代码」——这正是它该有的行为。T017/T018 的**阻塞解除**，但口径要改：#380 只落了差量范围修正（实测 `git show 1a1f429 -- scripts/mutants.sh` 里搜不到 planned/计划/并发/pgrep 任何一项），“输出计划数与并发占用提示”仍是空白，T017 只能在 #380 之后接手，不能重做。
- **⚠ 冲突已扩大：W1 门禁组的三个独占文件正在被另一条分支同时改。** 18:30 新开的 `codex/clean-code-gate`（提交 `0fe452d`，未合并）实装的正是 T022 定义的全部内容：`src/bin/check-clean.rs` + `clean.toml` 账本 + `scripts/check-clean.sh` + `gates.toml` 登记 + `invariants.toml` id=60 + `Justfile` 把 `clean` 挂进 `fast`/`check`（**8 道变 9 道**）+ CI 加一步 + 16 场景 `--selftest`。两个可复算的取证结果：① `git merge-tree --write-tree origin/main 0fe452d` 报 `Justfile` 与 `invariants.toml` **CONFLICT**；② 它的 merge-base 是 `7922170`（早于 #377），而 #377 已经把 `invariants.toml` 的 **id=60** 用给了 `shell_portability`——它再写 id=60 就是撞号，合并时必须抬到 61。更麻烦的是 `check-invariants.sh` 根本没有重复 id 检查（已立 T119）。后果逐条：T022 改判为「等它合并后复验」，不要重复实现；T013/T015/T016 要动的 `gates.toml`、`check-gates.sh` 对账表、`invariants.toml` 全在它射程内，必须排在它之后；任何后续任务加 `invariants.toml` 条目一律从 **id=61** 起（§1 的撞号警告现在有了第一个真实占用者）。
- 21 条 SUPERSEDED 不是工具能力不足：这些分支落后 main 数十个提交，主线后来把几乎每个文件都改了，两边都动过的文件**机器确实证明不了**。我之前承诺 T003 “把僵尸分支列为可删”在这里做不到——可删集合只能取 `LANDED(*)`，剩下的必须人工过一遍。这条已同步改到 T003。
- 工具的边界：它只看**已提交的分支内容**。根工作树的未提交面、`feat/literati-cover` 的 10 个脏文件全不在它视野里——那是 T001/T005 的职责。（本段首稿写的「`wt-clean` 里未跟踪的 `check-clean.rs`」已在 18:30 变成 `codex/clean-code-gate` 上的已提交内容，正好被工具从“未跟踪”改判成“BACKLOG”——边界在动，不是它在错。）
