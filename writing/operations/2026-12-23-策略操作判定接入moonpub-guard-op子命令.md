# 2026-12-23 策略操作判定接入 `moonpub-guard op` 子命令

**上下文**：上一片把 `cmd_enabled` / `cmd_extra_deny` 接进 `moonpub-guard command` 与 MCP `guard` 后，`src/policy.rs` 的 `allowed_ops` / `amount_cap` 与 `decide_with_policy` 仍只有库 API 与单测，没有任何命令行或调用方能消费；`docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 的诚实边界明确写着它未接入。本轮把发布操作判定接到独立 `moonpub-guard` 的 `op` 子命令，不新增 `moonpub` 子命令、不改 MCP `TOOLS`、不新增依赖。

## 意图

- `moonpub-guard [--articles <dir>] op <发布操作> [金额] [--private]` 复用已有的子命令前 `--articles` / `MOONPUB_ARTICLES` 策略加载（缺文件回落默认、坏策略退 3），调用 `decide_with_policy(&OperationRequest, &Policy)`；输出沿用三态判定与退出码（放行 0 / 阻断 1 / 复核 2 / 用法或坏策略 3）。
- 金额缺省 0；负值原样交给内核转复核；非整数、多余参数、未知 `--` 选项按用法错误退 3；未知操作名经 `OpKind::from_name` 归 `Other`，白名单外转复核，不静默放行。
- 用 bin 单测与真实 `moonpub-guard` 二进制契约测试钉住：默认策略下 `preview` 放行、`delete_draft` 转复核、超上限与 `--private` 私密外发阻断、负值复核；自定义 `allowed_ops` / `amount_cap` 同时生效；坏策略 `op` 也先于子命令 fail-closed。

## 输入

- 依据：`src/policy.rs`（`Policy::load` / `decide_with_policy` / `OpKind::from_name` / `OperationRequest`）、`src/bin/moonpub-guard.rs`（`split_global_options` / `load_policy` / `run`）、`tests/guard_policy_contract.rs`、`tests/fail_direction_contract.rs`、`docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 与 `mcp/README.md`。
- 规格参考：`.codeartsdoer/specs/factseal_absorption/spec.md` §2.3 第 10–12 条（策略只影响判定门面、坏策略 fail-closed、只能收紧）、§2.9 第 26 条（never fail open）、§5 开放问题 4/5（独立 `moonpub-guard` 工具 + 库函数，不新增 `moonpub` 子命令）。
- 前提条件：主工作区 `main` = `a51e547`（PR #624 已合并、工作区仅 `.moonpub/` 未跟踪）；新分支 `feat/guard-policy-op`。

```bash
cargo fmt --all
NEXTEST_TEST_THREADS=6 cargo nextest run --all-features --bin moonpub-guard --test guard_policy_contract
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
NEXTEST_TEST_THREADS=6 cargo nextest run --all-features
./scripts/check-clean.sh
./scripts/lint-docs.sh --changed
NEXTEST_TEST_THREADS=6 ./scripts/evidence.sh record
```

## 输出

```text
定向（9 tests run: 9 passed, 0 skipped）
  moonpub-guard bin: 4 passed（旧 3 + op_subcommand_consumes_allowed_ops_amount_cap_and_private）
  guard_policy_contract: 5 passed（旧 4 + op_subcommand_wires_allowed_ops_amount_cap_and_private_content）
cargo fmt --all -- --check: FMT_OK；严格 clippy: 0 warning
全量 nextest: 3325 tests run: 3325 passed, 2 skipped（基线 3323 + 2）
check-clean: 3649 个生产函数 / 在册历史债 28 笔
lint-docs --changed: 0 issues
evidence record @ 8accca9: 3325 passed / 行覆盖 82.09% / recorded_at 2026-12-23T16:13:20Z
```

真实二进制冒烟（每行 `rc | 输出`）：

```text
# 临时 articles 目录自定义策略 allowed_ops=["preview"] / amount_cap=2
--articles <dir> op preview            -> rc=0 ALLOW
--articles <dir> op preview 3          -> rc=1 BLOCK: 操作「preview」的数值 3 超过策略上限 2
--articles <dir> op publish 1          -> rc=2 REVIEW: 操作「publish」不在策略白名单，转人工复核
# 默认策略（无 articles）
op preview                             -> rc=0 ALLOW
op delete_draft                        -> rc=2 REVIEW: 操作「delete_draft」不在策略白名单
op publish 51                          -> rc=1 BLOCK: 操作「publish」的数值 51 超过策略上限 50
op publish --private                   -> rc=1 BLOCK: 待处理内容含敏感/私密信息，禁止外发
op publish -1                          -> rc=2 REVIEW: 数值为负，转人工复核
op unmapped_op                         -> rc=2 REVIEW: 操作「other」不在策略白名单
op publish abc                         -> rc=3 FAIL-CLOSED: 金额必须是整数：「abc」；用法：...
# 坏策略 amount_cap=-5
--articles <dir> op preview            -> rc=3 FAIL-CLOSED: 策略取值非法（拒绝按宽松默认运行）：amount_cap 不能为负：-5
```

## 解释

- **为什么叫 `op` 而不是扩 `command` / `file`**：`allowed_ops` 的取值是发布工作台动作（`preview` / `publish` / `push` / `ship` / `delete_draft`），与 shell 命令、文件读写不是同一语义；独立子命令让白名单与上限只影响发布动作判定，不改变 `command` / `file` 的既有规则。
- **为什么用 `decide_with_policy` 而不是直接调内核**：规格 §2.3 要求策略只影响判定门面；`op` 走门面即可拿到「白名单外转复核 + 上限传入内核」两项语义，不需要改 `decide_base_code`。
- **为什么未知操作名是复核而不是用法错误**：`OpKind::from_name` 的既有契约把未知值归 `Other` 并默认转复核（更严但可人工放行）；直接退 3 会把「模型拼错操作名」变成硬失败，而保底仍是退出码 2 非放行。参数格式错误（缺操作名、非整数金额、未知 `--` 选项）仍退 3。
- **为什么金额缺省 0**：`preview` 这类动作没有数量语义，省掉必填参数；要测上限时显式传数值（如 `op preview 2`），负值保留给内核转复核而不在 CLI 抢先拒绝。
- **为什么 `--private` 也放进本切片**：`decide_with_policy` 的第三类阻断是「私密内容外发」，没有入口参数就测不到这条门面规则；只加一个布尔标志，不改 `OperationRequest` 结构。

## 问题

- 首次提交被 pre-commit 的 `typos` 钩子拦下：单测里故意拼错的未知操作名（拼写近似 publish）被字典自动纠正成 `publish`（钩子直接改了工作树文件），那条断言从「未知操作转复核」退化成「白名单内放行」，测试会假绿。处理：改用 `unmapped_op`（不触发拼写字典、仍归 `OpKind::Other`），重新运行定向测试 4 passed 后再提交。这是 `_typos.toml` 里 `pn` / `serch` / `APPn` / `THM` 同一类误伤，本轮没有新增白名单条目。
- 首次 SearchReplace 在文件尾部留下多余空行，`cargo fmt --all` 后恢复。

## 怎么解决的

1. `src/bin/moonpub-guard.rs`：头注释补充 `op` 消费 `allowed_ops` / `amount_cap` / 敏感内容外发约束；`usage()` 增 `op <发布操作> [金额] [--private]`；新增 `parse_operation`（缺省金额 0、负值交回内核、非整数/多余参数/未知 `--` 选项退 3 用法错误）；`run` 新增 `op` 分支调用 `decide_with_policy(&parse_operation(rest)?, &policy)`；单测 3→4（新增 `op_subcommand_consumes_allowed_ops_amount_cap_and_private`）。
2. `tests/guard_policy_contract.rs`：头注释补 `op` 覆盖说明；新增 `op_subcommand_wires_allowed_ops_amount_cap_and_private_content`（默认策略三态、自定义 `allowed_ops`/`amount_cap`、用法错误退 3、坏策略 fail-closed），契约 4→5。
3. 文档：`docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 追加 2026-12-23 第二段补记并注明取代上一段「`allowed_ops`/`amount_cap` 仍未接入」的状态判断；`mcp/README.md` 注意事项补独立二进制 `op` 子命令说明并更新本地测试覆盖点。
4. 代码提交 `8accca9` 后在干净 `src/` 树上重录 `evidence.json`（`3325 passed` / 行覆盖 `82.09%`），再提交 evidence、`PROGRESS.md` 与本文。

## 证据

- 代码提交：`8accca9`（`feat(guard): moonpub-guard op 子命令接入 allowed_ops 与 amount_cap`）
- 复算命令：

```bash
cargo nextest run --all-features --bin moonpub-guard --test guard_policy_contract
./scripts/evidence.sh check --at HEAD
```

## 能写成什么

「库 API 已就绪但无调用方」缺口的又一种收口：在既有独立工具上补一个显式入口子命令消费声明式策略的剩余字段，判定函数、策略加载与退出码约定全部复用，测试用真实二进制钉住策略改变判定与坏策略 fail-closed。

## 还有没解决的

- `moonpub` 主 CLI 与真实发布流水线（`ship` / `push` / `publish`）尚未在发布过程中自动消费 `decide_with_policy`；`op` 仍是调用方（Agent / 脚本 / 人）显式调用的判定入口。
- MCP `guard` tool 的 `kind` 仍只有 `command` / `file` / `flow` / `redact`，未暴露 `op`（要接入需同步 `build_guard_invocation`、schema、`mcp_contract` 与 README，留作后续切片）。
- `PolicyStatus` 生效状态机（`src/policy_state.rs`）与 `tighten_violations` / `validate_tighten` 仍只被库层单测消费，没有 CLI/持久化状态文件。
- 规则/策略层仍是启发性判定，不宣称形式化验证；未跑变异测试；本轮只合并常规 PR，不发版、不碰 release-please PR。
