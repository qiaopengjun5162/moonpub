# 2026-12-22 吸收 factseal 2.9：失败方向与 MCP 接口契约

**上下文**：延续 factseal 吸收任务（`qiaopengjun5162/factseal`，MIT；本地规格 `.codeartsdoer/specs/factseal_absorption/spec.md` 27 条 EARS）。前几轮已落地 2.1/2.2 回执封签 + 台账链、2.3/2.4 策略与状态机、2.5 命令护栏与敏感路径守卫、2.6 脱敏、2.7 承诺台账与反注水核对、2.8 第 25 条 `gates.lock`（EARS 1–25），累计 25 条；本轮补齐最后一节 §2.9：失败方向（EARS 26）与 CLI / MCP 接口一致性约束（EARS 27），累计 27/27。

## 意图

- 所有护栏 / 门禁 / 校验能力在解析失败、数据缺失、超限、未知版本时给出更严结果（阻断 / 复核 / 报错 / 非零退出），禁止静默放行；把这条「失败方向」做成进程边界与库层双面契约测试。
- 给 MCP 侧补上护栏工具：新增 `guard` tool 调独立 `moonpub-guard` 二进制（`kind = command | file | flow | redact`），放行 `isError=false`，阻断 / 复核 / 输入错误一律 `isError=true`；任何其他 tool 非零退出同样标 `isError=true`。
- 新增 MCP 工具同步 `moonpub-mcp` 的 `TOOLS` 注册表、`mcp/README.md` 工具清单与 `tests/mcp_contract.rs` 契约测试；按规格 §5 开放问题的建议不新增 `moonpub` 子命令，因此 4 份命令文档与 `help::COMMANDS` 不动。
- 不新增外部依赖、不新增 Python；不动 `clean.toml` 里 `build_args` 的行数债务（guard 分支独立成 `build_guard_invocation`）。

## 输入

修改 `src/guard/cmdguard.rs`、`src/guard/flowguard.rs`、`src/bin/moonpub-guard.rs`、`src/bin/moonpub-mcp.rs`、`tests/mcp_contract.rs`、`mcp/README.md`、`promises.tsv`、`evidence.tsv`、`invariants.toml`（id=88）、`docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md`、`PROGRESS.md` 与本文件；新增 `tests/fail_direction_contract.rs`。独立 worktree `target/wt-factseal-adopt`，分支 `feat/factseal-adopt`，基点 `origin/main` `18ede96`；主工作区未触碰。

## 输出

```text
src/guard/cmdguard.rs         check_file：路径 trim 为空 → Review("empty-path: ...")，不再放行
src/guard/flowguard.rs        scan_flow：步骤 tool trim 为空 → Review("flow-step-missing-tool: ...")
src/bin/moonpub-guard.rs      CLI 层先拦坏输入：空文件路径 / 空 tool 步骤 → Err（exit 3，stderr FAIL-CLOSED）
tests/fail_direction_contract.rs  进程边界 + 库层 3 条契约测试
src/bin/moonpub-mcp.rs        TOOLS 21→22（新增 guard tool，调用独立 moonpub-guard，env MOONPUB_GUARD_BIN）
                              tools/call 响应 isError = !result.ok；单测 26 条
tests/mcp_contract.rs         22 个 tool / 26 个 bin 单测；新增真实进程 guard isError 契约测试
mcp/README.md                 安装/环境变量/工具清单/注意事项/本地测试期望同步（22 个 tool）
promises.tsv / evidence.tsv   新增 P9、P10 与 E23–E27（10 条承诺 / 27 条证据）
invariants.toml               新增 id=88
```

## 解释

- **两处实测 fail-open 的根因与修法**：`check_file("read", "")` 既不命中敏感标记，又落进 `KNOWN_ACTIONS` 分支返回放行（`delete` 与未知 action 原本就转复核，漏的是 read / write 等已知动作配空路径）；`FlowStep::parse(":detail")` 的 tool 为空字符串，`scan_flow` 里没有分支命中就落到放行。现在两处都在库层 trim 为空即转 Review；CLI `moonpub-guard` 在调库前直接把这两类输入判成用法错误（exit 3），输出 `FAIL-CLOSED:` 前缀，两侧给出的是「更严结果」而非放行。
- **失败方向契约测试两面覆盖**：`tests/fail_direction_contract.rs` 一面用 `CARGO_BIN_EXE_moonpub-guard` 真实进程验证坏输入退出 3 且 stdout 不含 `ALLOW`（含 `&[]`、空 command、缺参、空路径、空 tool、空 flow、空 redact、未知子命令），以及超长命令 / 深包装 / 解码后危险命令阻断（并留 `ls -la` 放行基线反恒红）；另一面直接调库 API 验证 `parse_rules` / `check_command_against_rules` / `deobfuscate_bounded` / `Policy::parse` / `Policy::load` / `verify_tagged` / `parse_receipt_json` / `gate_active` 对坏数据返回 `Err` 或更严判定。
- **MCP `guard` 为什么走独立二进制**：`moonpub-mcp` 是薄壳、不依赖 lib；guard 有自己的退出码语义（0 放行 / 1 阻断 / 2 复核 / 3 输入错误），不像 `moonpub --json` 那样输出统一信封。因此 `guard` tool 拼 `moonpub-guard` 的 argv（`command <value>`、`file <action|read> <value>`、`flow` 按 `\n`/`,` 拆非空步骤、`redact <value>`），由 `MOONPUB_GUARD_BIN` 指定路径（默认 `moonpub-guard`），`isError = !result.ok` 覆盖放行之外的全部结果（含缺二进制、超时）。
- **文档契约**：`TOOLS` 是工具清单真源；`tests/mcp_contract.rs` 按 `\n    Tool {` 解析并与 `mcp/README.md`「## 可用 tools」段双向对账（名字与数量），README 中 kind 取值写成 `kind=command` 等含 `=`/`-`/大写形式，避免被该解析器误抓成 tool 名。
- **EARS 27 的「若新增 CLI 命令或 MCP 工具」分支**：本轮只新增 MCP 工具，没新增 `moonpub` 子命令，因此不改 4 份命令文档与 `help::COMMANDS`、不触发命令数文档守卫。

## 问题

> **现象**：护栏的兜底方向没有集中契约可证——空路径配已知文件动作、缺工具名的流程步骤这两处实测会落回放行（fail-open）；同时 MCP 客户端拿到的 `tools/call` 响应一律 `isError: false`，阻断 / 复核和参数错误对模型来说与成功无异，模型可能继续执行被拦下的那一步。

## 怎么解决的

1. 修库层 fail-open：`check_file` 入口判 `path.trim().is_empty()` → `Decision::Review("empty-path: ...")`；`scan_flow` 入口判 `step.tool.trim().is_empty()` → `Decision::Review("flow-step-missing-tool: ...")`，各补单测断言（含 `sensitive_path_guard_blocks_reads_and_reviews_deletes` 追加空路径断言、新增 `step_without_tool_name_is_review_not_allow`）。
2. 修 CLI 层：`src/bin/moonpub-guard.rs` 的 `file` 分支改 `[action, path, ..] if !path.trim().is_empty()`，否则 `Err`；`flow` 分支解析步骤后任一 `tool` 为空即 `Err`；bin 单测追加 `file read "  "` 与 `flow ":detail"` 均 Err。
3. 新增 `tests/fail_direction_contract.rs` 3 条契约测试（坏输入退出 3 且不 ALLOW；超限 / 恶意输入阻断或复核且留放行基线；库层坏输入 Err 或更严判定，覆盖规则 / 策略 / 封签 / 回执 / 三层门禁 / 空路径 / 空步骤）。`publish_ledger` 不是 pub 模块，其 fail-closed 由库内单测 `verify_saved_fails_closed_on_missing_anchor_tamper_and_corruption` 守住，写进文件头边界。
4. `src/bin/moonpub-mcp.rs`：`TOOLS` 新增 `guard`（`kind` / `value` 必填、`action` 可选）；新增独立 `build_guard_invocation`（空 flow 列表、未知 kind 均 Err）；`call_tool` 改为 `call_tool_with(name, arguments, moonpub_bin, guard_bin) -> Result<(String, bool), String>`，`is_error = !result.ok`，`tools/call` 响应写 `"isError": is_error`；单测新增 3 条（guard 各 kind 路由、坏参数与空 flow 拒绝、非零结果标 `isError=true`），`all_twenty_two_tools_are_registered` 与 list schema 断言 22。
5. `tests/mcp_contract.rs`：新增 `call_mcp_lines`（spawn 真实 `CARGO_BIN_EXE_moonpub-mcp`，env `MOONPUB_GUARD_BIN=env!("CARGO_BIN_EXE_moonpub-guard")`）与 `guard_tool_marks_non_allow_decisions_as_mcp_errors`（tools/list 22 含 guard；`ls -la` 放行 `isError=false`；`rm -rf /` 阻断 `isError=true` 且含 `exit_code: 1`；`file delete notes.txt` 复核 `isError=true` 且含 `exit_code: 2`；先读 `.env` 后外发 flow `isError=true` 含 `exit_code: 1`；redact `isError=false` 且输出掩码）。
6. 文档与台账：`mcp/README.md` 同步安装（加 `--bin moonpub-guard`）、release 资产、`MOONPUB_GUARD_BIN`、工具清单「共 22 个」与 `guard` 说明、`isError` 说明、本地测试期望 26 passed；`promises.tsv` 追加 P9 / P10，`evidence.tsv` 追加 E23–E27；`invariants.toml` 追加 id=88（`gate = "test"`，`also` 4 条，长 `why` 写明 fail-open 修复、两面契约、MCP isError 与边界）；`docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 补记 2.9；`PROGRESS.md` 追加条目、新增本文件。

## 证据

- 定向测试：`cargo nextest run --all-features --bin moonpub-mcp --bin moonpub-guard --test mcp_contract --test fail_direction_contract` **32 passed / 0 skipped**（含 `mcp_readme_tool_list_matches_source_registry`、`guard_tool_marks_non_allow_decisions_as_mcp_errors`、3 条 fail_direction 与全部 guard / mcp 单测）。
- 全量门禁（同一棵树，`just fast` 退出码 0）：`cargo fmt --all -- --check`；`taplo fmt --option reorder_keys=true --check`；严格 clippy 0 warning；`cargo nextest run --all-features` **3029 tests run：3029 passed / 2 skipped**；typos rc=0；`./scripts/check-invariants.sh --selftest` 11 场景 + 量仓库 **88 条（auto 87 / manual 1，上限 2）**；`./scripts/check-clean.sh --selftest` 17+2 场景 + 量仓库 **3061 个生产函数 / 29 笔在册债**；`./scripts/check-promises.sh --selftest` **12 场景全拦住** + 量仓库 **10 条承诺 / 27 条证据 三方一致**；`./scripts/xhs-evidence.sh selftest` 12 场景；`./scripts/check-actions.sh --selftest` 全过；`./scripts/mutants.sh --selftest` 18 场景；`./scripts/release-smoke.sh --selftest` 13 场景。
- 单独复跑：`./scripts/check-gates.sh` **13 道门禁与 check 链一致、gates.lock 指纹一致**；`./scripts/supply-chain.sh`（钉死版本 cargo-deny）→ `advisories ok, bans ok, licenses ok, sources ok`（未新增依赖）；`./scripts/lint-docs.sh --changed` **0 issues**；`git diff --check` 通过。
- 合入主干后复跑（`4b0dd3a` 合并树，`origin/main` `e3e6193`）：`just fast` 退出码 0，其中 `cargo nextest run --all-features` **3060 tests run：3060 passed / 2 skipped**、`./scripts/check-invariants.sh` 88 条、`./scripts/check-clean.sh` **3088 个生产函数 / 29 笔在册债**、`./scripts/check-promises.sh` 10 条承诺 / 27 条证据；`./scripts/check-gates.sh` 13 道 + gates.lock 指纹一致；`./scripts/supply-chain.sh` 四项 ok；`./scripts/lint-docs.sh --changed` 12 文件 0 issues；`git diff --check` 通过。合并冲突两处均人工合入：`PROGRESS.md` 保留 origin/main 的 Phase 2 与 v0.4.65 条目并追加本分支条目；`tests/module_boundaries.rs` 同位置保留 `guard` 与 `whitelist_assist` 两条独立 Rule。
- 复算命令：

```bash
cd target/wt-factseal-adopt
cargo nextest run --all-features --bin moonpub-mcp --bin moonpub-guard --test mcp_contract --test fail_direction_contract
just fast
./scripts/check-gates.sh && ./scripts/lint-docs.sh --changed && git diff --check
```

## 能写成什么

「坏输入不是例外，而是常态。」一条护栏真正可靠的标志，不是它认得多少危险命令，而是它认不出来的时候往哪边倒——空路径、缺工具名、截断回执、旧算法版本，全都倒向更严的一侧。MCP 那边也一样：被拦下的时候别只说「我执行过了」，要诚实地说 `isError: true`。

## 还有没解决的

1. 规格 27 条 EARS 累计 27/27 全部落地，改动已提交：`d76c731`（`feat(factseal): 吸收 factseal 可信闸门（回执封签/台账链/策略/护栏/脱敏/承诺台账）`）与 `4b0dd3a`（`chore(merge): 合入 origin/main e3e6193（解 PROGRESS.md 与 module_boundaries 冲突）`）；分支 `feat/factseal-adopt` 推送并开 PR。
2. 不宣称已形式化验证；规则 / 模式匹配护栏仍是启发式层（P8 HEURISTIC）。
3. `publish_ledger` 非 pub，其 fail-closed 仅由库内单测 `verify_saved_fails_closed_on_missing_anchor_tamper_and_corruption` 守住，未纳入集成契约测试。
4. `guard` 只返回判定 / 脱敏文本，尚未接入任何真实 Agent 调用路径；`isError` 映射由集成测试对真实 `moonpub-guard` 进程验证，缺二进制 / 超时分支由 bin 单测（`true` / `false` 模拟退出码）覆盖。
5. 未跑变异测试与覆盖率；`clean.toml` 未新增债务（`build_args` 行数未动，guard 分支在独立函数里）。
6. 按规格 §5 不新增 `moonpub` 子命令，4 份命令文档与 `help::COMMANDS` 未改。
