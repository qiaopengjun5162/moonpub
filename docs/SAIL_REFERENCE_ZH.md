# Sail 演讲学习借鉴清单（RustChinaConf 2026：用 Rust 重建 Spark）

这份文档记录 MoonPub 对 Rust 社区演讲《02 Heran Lin-深入 Sail：用 Rust 重建 Spark》的调研结论，
参照 `docs/TYRChen_REFERENCE_ZH.md` / `docs/GOINK_REFERENCE_ZH.md` 的写法：先核实来源与许可证，
再说清楚哪些思想适配 MoonPub、哪些已移植、哪些刻意不移植、哪些不该吸收。

## 来源与调研方法

- **视频**：<https://www.bilibili.com/video/BV1tSk6zJEme>（Rust语言中文社区，RustChinaConf 2026 深圳，
  《02 Heran Lin-深入 Sail：用 Rust 重建 Spark》，约 28 分钟）
- **演讲者**：Heran Lin（LakeSail）
- **项目**：[`lakehq/sail`](https://github.com/lakehq/sail)，许可证 **Apache-2.0**
- **调研日期**：2026-12-16
- **方法**：
  1. 用 B 站 API 取音频，本地 `whisper-cli`（ggml-small）转写为 622 行逐字稿，逐段读演讲内容；
  2. shallow clone `lakehq/sail` 读 README 与 docs 核对术语与结构；
  3. 以 `origin/main`（`12ba12b`）的 MoonPub 源码为底座逐条对照，**只借思想、独立实现**，不复制代码。

## 演讲在讲什么

Sail 是 Spark 的 Rust 重写：兼容 Spark Connect（gRPC/Protobuf）协议端点，让既有 PySpark 作业零改动加速。
工程上值得记的几条：

- **逻辑计划 / 物理计划 / 执行分离**，计划是纯数据，能被解释、能被检查；执行器只消费计划。
- **端到端 Rust native + Arrow 列存/向量化**，PyO3 内嵌 Python 零拷贝；自研 SQL parser
  （struct/enum AST + trait + procedural macros + chumsky 组合子）。
- **actor 无锁控制面**（tokio mpsc、`receive(&mut self)`）；job → stage → partition → task → attempt 分层，
  task region / task slot / slot sharing。
- **pipeline shuffle vs blocking shuffle**：前者 Arrow Flight 内存交换、region 内一任务失败全重试；
  后者对象存储 + no-hub reducer 预聚合（200 万小文件合成 2000 对象），失败隔离。
- **MERGE 生成文件级元数据再 commit 原子更新 manifest**；扁平 async Catalog trait + system catalog；
  OpenTelemetry。
- 基准（TPC-H 100GB 单机）：Spark 534.78s vs Sail 52.81s，峰值内存 72GB vs 26GB，spill 115GB vs 0GB。

## 对照结论

| Sail 的做法 | MoonPub 现状（`12ba12b`） | 判断 |
|---|---|---|
| 计划与执行分离，计划可解释、可检查 | `publish-all` 在 `run_publish_all` 循环内现场判断每个平台跳过还是执行；跳过/执行/原因与真正执行逻辑写在同一处 | **真差距，本轮已移植** |
| 稳定规则码，让「为什么跳过」可审计 | 跳过原因只有一句自由文本，机器没法稳定判别 | **真差距，本轮已移植**（`PlanEntry.rule`） |
| 计划生成与执行共用同一份计划（解释不许与实际执行分叉） | 原先没有独立的计划视图 | **真差距，本轮已移植**（`--explain` 消费同一个 `plan_publish_all`） |
| 逻辑计划 / 物理计划多层 IR | MoonPub 是单机 CLI，动作只有「做/不做」；引入多层 IR 是过度设计 | 不适配，不照搬 |
| Arrow / DataFusion / PyO3 / SQL parser | MoonPub 是纯 Rust CLI，无 DataFrame/SQL 需求 | 不适用 |
| actor 控制面 / stage-partition-task-attempt 调度 | MoonPub 没有分布式任务调度；单进程顺序调用平台实现已足够 | 不适用 |
| pipeline / blocking shuffle、对象存储 | 无 | 不适用 |
| job → task → attempt 历史与重试状态机 | 当前只有单次执行与台账终态；写 attempt 历史会扩大数据模型而无现有消费者 | 暂缓 |
| manifest 原子 commit（文件级元数据 → commit） | 台账已有临时文件 + rename 原子写（`Ledger::save`），理念已具备 | 已具备 |
| system catalog / 可查询活跃状态 | `publish-status` + `publish-ledger.json` 已覆盖 | 已具备 |
| 兼容既有协议端点 | 平台自动化本身即兼容真实后台页面 | 已具备 |

## 本轮已移植

### 1. `publish-all` 计划层与执行分离（`src/publish_plan.rs`）

借鉴 Sail「计划是纯数据、执行只消费计划」的思想，把 `publish-all` 的平台决策抽成独立纯函数层：

- `plan_publish_all(slug, platforms, ledger, ledger_path, ignore_ledger, args) -> PublishPlan`：
  **只读调用方传入的台账快照、台账路径与 `PublishAllArgs`**，不读环境变量、不碰文件系统、不碰平台实现/
  浏览器/网络。由 `tests/module_boundaries.rs` 的 `publish_plan` 规则守住依赖边界。
- 每个平台输出 `PlanEntry { platform, action: Execute | Skip, rule, reason }`，
  规则码固定四档、按优先级判定：
  1. 台账规则（非 `ignore_ledger` 时）：`Published` → `already_published`；
     `PackageReady` → `already_package_ready`；`Previewed` 不拦；
  2. 缺输入 → `missing_input`（沿用原有逐平台 flag 提示文案，从 `app_syndicate.rs` 原样搬入）；
  3. 否则 → `inputs_ready`（`Execute`）。
- 原 `missing_input` / `bili_missing` / `already_published_reason` / `package_ready_reason` 随之迁入计划层，
  `app_syndicate.rs` 删掉旧 `publish_one_platform` 与散落的判断函数，只遍历 `plan.entries` 执行。

**刻意不移植**：多层 IR（逻辑/物理计划）与尝试历史状态机。MoonPub 的计划只有「执行/跳过」二态加规则码，
再抽象一层没有消费者。

### 2. `--explain` 与 `publish-plan/v1`（`src/cli.rs` / `src/app_syndicate.rs`）

- `publish-all` 新增 `--explain`：走**同一份** `plan_publish_all` 结果，只渲染后直接返回；
  即使同时带 `--execute` 也**零副作用**（不打请求、不建目录、不改台账）。
- `--json` 输出 `publish-plan/v1`：`schema/article/slug/execute_requested/ignore_ledger/entries`，
  entry 含 `platform/action/rule/reason`；文本输出给出 header、`共 N 个平台：X 个将执行，Y 个跳过`
  以及逐行 `[执行|跳过 · rule] 平台（id）：reason`。
- 普通运行遍历同一份计划：`Skip` 出原语义的 skipped 回执、`Execute` 且无 `--execute` 出 `dry_run` 回执、
  `Execute` 且带 `--execute` 才调平台实现——解释与执行不可能分叉。
- 现有 `publish-all/v1` 输出形状不变，未带 `--explain` 的行为与文案保持原样。

## 不应吸收

- 不把 MoonPub 改造成查询引擎或调度系统：Arrow / DataFusion / SQL parser / Spark Connect / shuffle /
  actor 控制面都来自「分布式计算引擎」的问题域，与「本地 Markdown → 多平台发布 CLI」不重叠。
- 不引入 PyO3 / 内嵌 Python：MoonPub 的工具链、测试与发布物都是纯 Rust 单二进制。
- 不照搬多级计划 IR 与 attempt 历史：没有对应消费者时，数据模型扩大只会增加维护面。
- 不因为 Sail 快十倍就照搬它的基准驱动优化（列存、向量化、无落盘交换）——MoonPub 的瓶颈不在吞吐。

## 验证证据

2026-12-16 落地（`feat/sail-ideas`，基于 `origin/main` `12ba12b`，合并 `origin/main` `da2e149` 后的树 `d19a90b` 复测）：

- 全量 `env -u WECHAT_APPID -u WECHAT_SECRET cargo nextest run --all-features`：**2569 passed / 2 skipped**
  （新增 `publish_plan` 8 个规则测试、`cli::publish_all_explain_defaults_false_and_flag_turns_it_on`、
  `app_syndicate::publish_all_explain_json_reports_rules_and_never_executes` /
  `publish_all_explain_text_lists_actions_rules_and_counts` /
  `publish_all_execute_reaches_platform_instead_of_dry_run`；合并前同一批新增测试所在树为 2566 passed）。
- `./scripts/mutants.sh --lib --jobs 4`：**36 个变异体 = 31 caught / 0 missed / 0 timeout / 5 unviable**。
  首轮存活过 1 个（`PlanAction::Execute if !args.execute` 改成 `if true`：带 `--execute` 仍出 `dry_run` 而没有测试会红），
  补 `publish_all_execute_reaches_platform_instead_of_dry_run` 后全部抓住，未新增 `.cargo/mutants.toml` 排除条目。
- `./scripts/merge-gates.sh`：**11 passed / 0 failed / 0 warned**（fmt、严格 clippy、nextest、
  check-invariants、check-gates、check-clean、check-actions、git diff --check、lint-docs --changed 全部 PASS）。
- `./scripts/check-invariants.sh`：**75 条（auto 74 / manual 1，上限 2）**；新登记 id=75。
- `./scripts/check-clean.sh`：**2241 个生产函数，在册历史债 35 笔**（未新增债；合并树实测）。
- `./scripts/lint-docs.sh --changed`：**0 issues**（10 个 Markdown 文件）。
- 诚实边界：只跑了单测与仓库门禁，未在真实平台账号/浏览器上重跑 `publish-all --execute`；
  平台执行体（`execute_platform` 及其下游）行为未改，仍靠各平台既有测试与既有真机证据。
