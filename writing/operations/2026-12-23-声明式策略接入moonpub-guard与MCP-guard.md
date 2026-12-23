# 2026-12-23 声明式策略接入 `moonpub-guard` 与 MCP `guard`

**上下文**：factseal 2.3/2.4 吸收的 `src/policy.rs`（`Policy` / `decide_with_policy` / 只能收紧）与 `src/policy_state.rs`（生效状态机）自 2026-12-22 起只有库 API 与单测；`check_command_with_policy(cmd, &Policy)` 已存在但 `moonpub-guard` CLI 的 `command` 分支仍只调 `check_command_with_rules`，也不加载 `<articles>/.moonpub/policy.toml`。PROGRESS 与 `docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 都写明这是「尚未接入 CLI / MCP」的缺口。本轮把策略接进独立的 `moonpub-guard` 与 MCP `guard` tool 的实际调用路径，不动 `moonpub` 主 CLI、不新增 `moonpub` 子命令、不新增依赖。

## 意图

- `moonpub-guard` 在子命令前接受 `--articles <dir>`（优先）或环境变量 `MOONPUB_ARTICLES` 回落，指向 articles 根目录时按 `Policy::load` 读取 `<articles>/.moonpub/policy.toml`；`command` 判定改走 `check_command_with_policy`，消费 `cmd_enabled`（显式关闭时跳过内置护栏）与 `cmd_extra_deny`（附加拒绝子串始终阻断）。
- 未指定目录或策略文件不存在时沿用内置默认策略（命令护栏默认开、无附加拒绝项），默认行为与接入前完全一致；显式指定目录且策略文件损坏（解析失败、未知字段、负上限、未知操作名等）时在分发子命令前 fail-closed 退出 3，`command` / `file` / `flow` / `redact` 都不静默放行。
- MCP `guard` tool 新增可选参数 `articles`（缺省回落 `MOONPUB_ARTICLES`），由 `build_guard_argv` 转发为 `moonpub-guard --articles <dir> ...`，让真实 MCP 调用路径也能消费项目策略；`TOOLS` 数量保持 32（只补一个可选参数，不新增工具）。
- 用真实 `moonpub-guard` 与 `moonpub-mcp` 进程契约测试钉住：附加拒绝项阻断、`cmd_enabled=false` 跳过内置规则（但附加拒绝仍生效）、坏策略退 3、`--articles` 覆盖坏环境变量、`guard` tool 经 `articles` 消费策略且坏策略 `isError=true`。

## 输入

- 依据：`src/policy.rs`（`Policy::load` / `policy_path` / `PolicyError` 显示文案）、`src/guard/cmdguard.rs::check_command_with_policy`（既有单测 `policy_switch_and_extra_deny_are_applied`）、`src/bin/moonpub-guard.rs`（原 132 行）、`src/bin/moonpub-mcp.rs`（`guard` tool 定义与 `call_tool_with`）、`tests/fail_direction_contract.rs`、`tests/mcp_contract.rs`、`mcp/README.md`。
- 规格参考：`.codeartsdoer/specs/factseal_absorption/spec.md` §2.3 第 10–12 条（策略/坏策略 fail-closed/只能收紧）、§2.9 第 26–27 条（never fail open、新增能力同步契约）；§5 开放问题 4/5（先独立 `moonpub-guard` 工具 + 库函数，不新增 `moonpub` 子命令）。
- 前提条件：主工作区 `main` = `5d9a82a`，仅未跟踪 `.moonpub/`；新分支 `feat/guard-policy-wiring`，并行会话的 worktree/分支不触碰。

```bash
cargo fmt --all
cargo nextest run --all-features --bin moonpub-guard --bin moonpub-mcp \
  --test mcp_contract --test guard_policy_contract --test fail_direction_contract
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
NEXTEST_TEST_THREADS=6 cargo nextest run --all-features
./scripts/check-clean.sh
./scripts/lint-docs.sh --changed
NEXTEST_TEST_THREADS=6 ./scripts/evidence.sh record
```

## 输出

```text
定向（45 tests run: 45 passed, 0 skipped）
  moonpub-guard bin: 3 passed（旧 1 + 新增 2）
  moonpub-mcp bin:   32 passed（旧 31 + guard_argv_prepends_articles_when_present）
  mcp_contract:      3 passed（旧 2 + guard_tool_reads_policy_from_articles）
  guard_policy_contract: 4 passed
  fail_direction_contract: 3 passed
cargo fmt --all -- --check: FMT_OK；严格 clippy: 0 warning
全量 nextest: 3317 tests run: 3317 passed, 2 skipped（基线 3309 + 8）
check-clean: 3635 个生产函数，在册历史债 28 笔
lint-docs --changed: docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md、mcp/README.md，0 issues
evidence record @ ec99f93: 3317 passed / 行覆盖 82.05% / recorded_at 2026-12-23T15:34:55Z
```

真实二进制冒烟（临时 articles 目录写 `.moonpub/policy.toml`）：

```text
policy cmd_extra_deny=["production-db"]:
  moonpub-guard --articles <dir> command "psql production-db -c 'select 1'"
    -> BLOCK: policy-extra-deny: 命中策略附加拒绝项 `production-db`  rc=1
  moonpub-guard --articles <dir> command "ls -la"
    -> ALLOW  rc=0
  MOONPUB_ARTICLES=<dir> moonpub-guard command "psql production-db"
    -> BLOCK: policy-extra-deny: ...  rc=1
policy amount_cap=-5（坏策略）:
  moonpub-guard --articles <dir> command "ls -la"
    -> FAIL-CLOSED: 策略取值非法（拒绝按宽松默认运行）：amount_cap 不能为负：-5  rc=3
MCP stdio（MOONPUB_GUARD_BIN=target/debug/moonpub-guard）:
  guard {kind:command, value:"psql production-db -c select 1", articles:<dir>}
    -> ok=false, exit_code=1, stdout="BLOCK: policy-extra-deny: ..."
  guard {kind:command, value:"ls -la", articles:<dir>}
    -> isError=false, ok=true, exit_code=0, ALLOW
  guard {kind:command, value:"ls -la", articles:<dir>}（坏策略）
    -> isError=true, exit_code=3, stderr="FAIL-CLOSED: 策略取值非法..."
```

## 解释

- **为什么 `--articles` 放子命令前**：`command` 之后所有 token 都是 shell 命令（`rest.join(" ")`），若把选项放后面会被当成命令内容；`split_global_options` 只在遇到第一个非选项 token（子命令）前剥离 `--articles`，子命令之后原样保留，因此 `moonpub-guard command ls -la` 的既有行为不变（无 flag 时默认策略等价于原来的 `check_command_with_rules`）。
- **为什么坏策略对所有子命令都先报错**：规格 §2.9 要求 never fail open；显式给了 articles 根目录说明调用方声明了策略，若此时静默回退默认或只让 `command` 报错，`file` / `flow` / `redact` 会给出「看起来正常」的结果。把策略加载放在子命令分发前，让坏策略统一退 3（stderr `FAIL-CLOSED`）。
- **为什么环境变量缺失时不读当前目录的 `policy.toml`**：避免在任意 cwd 下被无关目录的策略意外接管；只有显式 `--articles` 或 `MOONPUB_ARTICLES` 才读盘，与 MCP 迁移「`MOONPUB_ARTICLES` 是项目根」的约定一致。
- **为什么 MCP 只加参数不加工具**：`guard` tool 已存在，问题只是它不转发 articles；`build_guard_argv` 与 `build_argv` 对称（`[bin, (--articles, dir)?, ...]`），tool 数量与 `tools/list` 契约不变，避免为同一能力再造一个名字。
- **为什么测试里给 `fail_direction_contract::run_guard` 清掉 `MOONPUB_ARTICLES`**：接入后 guard 会读该环境变量，开发者本机若导出它会让旧的默认判定测试依赖外部状态；显式 `env_remove` 保证确定性。
- **为什么保留 `tests/fail_direction_contract.rs` 里 `Policy::load` 库层断言**：CLI 契约测试证明「进程边界读到策略并影响判定」，库层断言证明 `Policy::parse` / `load` 的坏数据方向，两者不重复。

## 问题

- 首次编译失败：`Outcome` 没有 `Debug`，单测里 `run(...).unwrap_err()` 需要 `T: Debug`；给 `Outcome` 补 `#[derive(Debug)]`。
- 写单测时一度把 `args_cleanup(&mut 0)` 这类未定义调用和重复 `overridden` 写进草稿，被编辑工具报错/自查发现，重写为干净的 `argv` helper + 断言。
- `tests/guard_policy_contract.rs` 注释里一度把「articles 根目录」误写成「arts 根目录」，已改回。
- 并行会话可能占用共享 `target/`，本轮只改 bin 与测试，未另设 `CARGO_TARGET_DIR`，无冲突。

## 怎么解决的

1. `src/bin/moonpub-guard.rs`：头注释补策略加载约定；`usage()` 增 `[--articles <dir>]`；新增 `split_global_options`（识别 `--articles` / `--articles=<dir>`、拒空值/缺值与未知选项前缀）与 `load_policy`（`Some(dir) => Policy::load`，`None => Policy::default()`）；`run` 改签名为 `run(args, env_articles)` 并先加载策略、`command` 改调 `check_command_with_policy`；`main` 读取 `MOONPUB_ARTICLES`；单测改为传 `None` 并新增 `explicit_articles_flag_loads_policy_and_overrides_env` 与 `bad_policy_fails_closed_before_any_subcommand`（1→3 条）。
2. `src/bin/moonpub-mcp.rs`：`guard` tool 描述补 articles 与策略说明，`params` 增可选 `articles`；新增 `build_guard_argv`（`[guard_bin, ("--articles", dir)?, ...build_guard_invocation]`）；`call_tool_with` 把 articles 计算提到分支之前（tool 参数优先、`MOONPUB_ARTICLES` 回落），guard 走 `build_guard_argv`、其余走 `build_argv`；新增 `guard_argv_prepends_articles_when_present` 单测（31→32）。
3. `tests/guard_policy_contract.rs`（新建）：4 条真实二进制契约（默认策略/缺文件回落、附加拒绝与 `cmd_enabled=false`、坏策略对 `command`/`file`/`redact` fail-closed + `--articles` 缺值、`MOONPUB_ARTICLES` 回落与 `--articles` 覆盖）。
4. `tests/mcp_contract.rs`：头注释 31→32 并注明策略消费；新增 `guard_tool_reads_policy_from_articles` 真实进程测试（附加拒绝阻断 → `isError=true`/`exit_code=1`/`policy-extra-deny`；`ls -la` 放行 → `isError=false`；重写坏策略后 `ls -la` → `isError=true`/`exit_code=3`/`FAIL-CLOSED`）。
5. `tests/fail_direction_contract.rs::run_guard` 增 `.env_remove("MOONPUB_ARTICLES")`。
6. 文档：`mcp/README.md`（环境变量表、`guard` 行、「共 32 个」段、注意事项策略消费条目、本地测试期望 31→32 与覆盖点）、`docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md`（追加 2026-12-23 补记，明确取代旧条目的「尚未接入」状态判断）、`PROGRESS.md` 与本文。
7. 代码提交 `ec99f93` 后在干净 `src/` 树上重录 `evidence.json`，再提交 evidence 与文档。

## 证据

- 代码提交：`ec99f93`（`feat(guard): 声明式策略接入 moonpub-guard 与 MCP guard`）
- 复算命令：

```bash
cargo nextest run --all-features --bin moonpub-guard --bin moonpub-mcp \
  --test mcp_contract --test guard_policy_contract --test fail_direction_contract
./scripts/evidence.sh check --at HEAD
```

## 能写成什么

「库 API 已就绪但未接入调用路径」类缺口的收口范式：独立工具如何在不破坏默认行为的前提下消费声明式配置、坏配置如何先于业务分支 fail-closed，以及 MCP 薄壳怎样只补参数/argv 而不扩 tool 面。

## 还有没解决的

- `Policy` 的 `allowed_ops` / `amount_cap`（`decide_with_policy`）与 `PolicyStatus` 生效状态机仍未接入 `moonpub-guard` 或发布链路，`moonpub` 主 CLI 也未消费策略；本轮只接了 `command` 判定的 `cmd_enabled` / `cmd_extra_deny`。
- `file` / `flow` / `redact` 的判定结果不被策略改写（仅坏策略 fail-closed）。
- 规则/模式层仍是启发式，不宣称形式化验证；未跑变异测试与覆盖率（只重录了 `evidence.json`）。
- 本轮只合并常规 PR，不发版、不碰 release-please PR；未顺手修正 `docs/KNOWN_LIMITS_ZH.md` 里过时的 `publish-all` twitter 说明（留作后续 docs 小切片）。
