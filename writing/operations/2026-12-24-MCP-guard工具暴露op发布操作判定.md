# 2026-12-24 MCP `guard` 工具暴露 `op` 发布操作判定

**上下文**：PR #626 给独立 `moonpub-guard` 补了 `op <发布操作> [金额] [--private]` 子命令，但 MCP `guard` tool 的 `kind` 仍只有 `command` / `file` / `flow` / `redact`，调用方想通过 MCP 做发布操作判定只能走 `run` escape hatch 或直接调二进制。本轮把 `op` 接到 `guard` 的 `kind` 分派上，不新增 tool（`TOOLS` 保持 32）、不新增依赖。

## 意图

- MCP `guard` tool 新增 `kind="op"`：`value` 为发布操作名，可选 `amount` 为整数金额（字符串或整数都接受，缺省 0、负值原样转发给内核转复核），可选 `private=true` 声明携带敏感私密内容；`build_guard_invocation` 拼为 `["op", value, amount?, "--private"?]`，与既有 `--articles` 叠加后原样发给独立 `moonpub-guard`。
- 白名单（`allowed_ops`）/ 上限（`amount_cap`）/ 私密外发判定全部由 `moonpub-guard` 的 `op` 子命令完成，MCP 薄壳不重复校验；放行 0 → `isError=false`，阻断 1 / 复核 2 / 坏策略 3 → `isError=true`。
- `amount` 的失败方向：schema 按本文件惯例是可选字符串，但实现上同时接受 JSON 整数，其它类型（浮点、布尔、数组、对象）明确报错——若沿用 `opt_str` 静默丢弃，客户端传整数时会被当成缺省 0 而绕过上限，属 fail-open。
- 用 bin 单测与真实进程契约测试钉住 schema 暴露、三态退出码与坏策略 fail-closed。

## 输入

- 依据：`src/bin/moonpub-mcp.rs`（`TOOLS` 的 `guard` 定义、`build_guard_argv` / `build_guard_invocation` / `opt_str` / `flag` / `req_str`）、`src/bin/moonpub-guard.rs` 的 `op` 子命令与 `parse_operation`、`src/policy.rs` 的 `decide_with_policy` 与默认策略、`tests/mcp_contract.rs`、`mcp/README.md`、`docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md`。
- 源头：`writing/operations/2026-12-23-策略操作判定接入moonpub-guard-op子命令.md` 的「还有没解决的」第 2 条（「MCP `guard` tool 的 `kind` 仍只有 … 未暴露 `op`（要接入需同步 `build_guard_invocation`、schema、`mcp_contract` 与 README，留作后续切片）」）。
- 前提条件：干净 worktree `target/wt-mcp-guard-op`（分支 `feat/mcp-guard-op` @ `origin/main` `8a4a964`），独立 `CARGO_TARGET_DIR`。

```bash
cargo fmt --all
NEXTEST_TEST_THREADS=6 cargo nextest run --all-features --bin moonpub-mcp --test mcp_contract
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
NEXTEST_TEST_THREADS=6 cargo nextest run --all-features
./scripts/check-clean.sh
./scripts/check-invariants.sh
./scripts/check-gates.sh
./scripts/lint-docs.sh --changed
NEXTEST_TEST_THREADS=6 ./scripts/evidence.sh record
```

## 输出

```text
定向（37 tests run: 37 passed, 0 skipped）
  moonpub-mcp bin: 33 passed（旧 32 + guard_op_amount_accepts_string_or_integer_and_rejects_other_types）
  mcp_contract: 4 passed（旧 3 + guard_tool_op_consumes_allowed_ops_amount_cap_and_private）
cargo fmt --all -- --check: FMT_OK；严格 clippy: 0 warning
全量 nextest: 首次 @69d4632 3327 tests run: 3327 passed, 2 skipped（基线 3325 + 2）；合入 #628 后在 4bdcd0e 重录
check-clean: 3650 个生产函数（+1 opt_amount）/ 在册历史债 28 笔；合并 #628 后 3652、再合并 #629 后 3657 个
check-invariants: 89 条（auto 88 / manual 1）；check-gates: 14 道门禁一致
evidence record @ 69d4632: 3327 passed / 行覆盖 82.10% / recorded_at 2026-12-23T17:31:43Z
evidence record @ 4bdcd0e（合并 origin/main #628 后重录）: 3331 passed / 行覆盖 82.25% / recorded_at 2026-12-23T17:57:45Z
evidence record @ fb11229（合并 origin/main #629 后重录）: 3332 passed / 行覆盖 82.26% / recorded_at 2026-12-23T18:07:16Z
```

真实二进制冒烟（`moonpub-guard` debug 产物；自定义策略 `allowed_ops=["preview"]`、`amount_cap=2`）：

```text
--articles <dir> op preview -> rc=0 ALLOW
--articles <dir> op preview 3 -> rc=1 BLOCK: 操作「preview」的数值 3 超过策略上限 2
--articles <dir> op publish 1 -> rc=2 REVIEW: 操作「publish」不在策略白名单，转人工复核
op publish --private -> rc=1 BLOCK: 待处理内容含敏感/私密信息，禁止外发
op publish 51 -> rc=1 BLOCK: 操作「publish」的数值 51 超过策略上限 50
```

MCP 侧同口径由 `tests/mcp_contract.rs::guard_tool_op_consumes_allowed_ops_amount_cap_and_private` 用真实 `moonpub-mcp` + `moonpub-guard` 进程验证（含坏策略 `amount_cap=-5` → `exit_code 3` / `FAIL-CLOSED`）。

## 解释

- **为什么 `op` 复用 `value` 而不是新参数**：`command` / `file` / `redact` 的主入参都是 `value`，`op` 的操作名同一位置；这样 `req_str(args, "value")` 的必填校验与现有 `guard` 的错误契约（缺 `value` 报错）不用分叉。
- **为什么 `amount` 在 schema 是 Str 却实现接受整数**：本文件所有数值参数都按 `ParamKind::Str` 生成 `type: "string"` schema；但 MCP 客户端（模型）很可能直接传 JSON 整数，若只用 `opt_str`（缺省/非字符串都当没传）就会把 `amount: 51` 静默丢成 0 并放行，正好绕过 `amount_cap`。所以用独立的 `opt_amount`：字符串 / 整数都原样转字符串，其它类型报错，绝不静默按 0 处理。
- **为什么 MCP 薄壳不预校验白名单与上限**：策略加载、缺文件回落默认与坏策略 fail-closed 都在 `moonpub-guard` 内部且已被 `guard_policy_contract` 钉住；MCP 再抄一份只会在两处漂移时给出不同判定。
- **为什么 `private` 是 Bool 而不是字符串**：JSON schema 原生 `type: "boolean"` 对模型更稳；`flag(args, "private")` 只在真值时拼 `--private`，`private: false` 与缺省等价。

## 问题

- **README 工具名守卫误伤**：`mcp/README.md` 的「可用 tools」段被 `mcp_readme_tool_list_matches_source_registry` 守卫按「反引号包裹的 snake_case token」抽取 tool 名；第一版在 `guard` 行里用反引号写了 `value` 与 `amount`，被解析成两个未注册 tool，`mcp_readme_tool_list_matches_source_registry` 报 `README 写了但源码未注册的 tool：["amount", "value"]`（`evidence.sh record` 全量测试因此中断）。处理：这两个词去掉反引号（`kind=op` / `private=true` 带 `=` 不会被抽中），重跑该测试 1 passed 后重录 evidence。
- 工具输出里的 CJK 空格是终端宽字符渲染造成的显示伪影，文件里无多余空格（`grep -c` 复核为 0）。

## 怎么解决的

1. `src/bin/moonpub-mcp.rs`：`guard` tool description 补 `op` 说明与策略字段；params 在 `action` 后新增可选 `amount`（`ParamKind::Str`）与 `private`（`ParamKind::Bool`）；`build_guard_invocation` 新增 `"op"` 分支（`["op", value, amount?, "--private"?]`）；新增 `opt_amount`（字符串 / 整数接受，其它类型报错）；单测 32→33（`guard_invocation_routes_each_kind` 补 op 四组断言、新增 `guard_op_amount_accepts_string_or_integer_and_rejects_other_types`、缺 `value` 的 op 报错）。
2. `tests/mcp_contract.rs`：头注释更新为 33 个 bin 单测 + op 覆盖；新增 `guard_tool_op_consumes_allowed_ops_amount_cap_and_private`（一次 spawn 验 `tools/list` schema 含 `amount`/`private`、自定义策略放行 0 / 超上限 1 / 白名单外 2、默认策略 `publish private:true` 阻断 1 与 `publish amount:51` 超上限 50、坏策略退出 3 `FAIL-CLOSED`），契约 3→4。
3. 文档：`mcp/README.md`（护栏行加 `kind=op` 与 `allowed_ops` / `amount_cap`、`guard` 策略消费段补 op 判定、`op` 子命令段改为已通过 `kind="op"` 暴露、本地测试期望 33 passed / 五种 kind 与 mcp_contract 覆盖点）；`docs/MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md` 追加 2026-12-24 补记并注明取代上一段「MCP `guard` 未暴露 `op`」的当前状态判断。
4. 代码提交 `69d4632` 后在干净 `src/` 树上重录 `evidence.json`（`3327 passed` / 行覆盖 `82.10%`）并单独提交 `chore(evidence)`（`e53597b`），再提交文档、`PROGRESS.md` 与本文（`b80fb91`）。推前 `origin/main` 已前进到 `404682e`（#628 小红书 AI 声明），`git merge origin/main` 后在 `4bdcd0e` 重录证据（`3331 passed` / 行覆盖 `82.25%`）并提交 `chore(evidence)`（`7523ff6`）；随后 `origin/main` 又前进到 `a5224b8`（#629 广告法高危词），再次合并后在 `fb11229` 重录证据（`3332 passed` / 行覆盖 `82.26%`）；`PROGRESS.md` 冲突按「上游条目在前、本分支条目在后」解决。

## 证据

- 代码提交：`69d4632`（`feat(guard): MCP guard 工具支持 op 发布操作判定`）；证据提交 `e53597b` / 合并后重录 `7523ff6`（`chore(evidence)`）；文档提交 `b80fb91`（`docs(guard)`）；合并 #628 `4bdcd0e`、合并 #629 `fb11229`。
- 复算命令：

```bash
cargo nextest run --all-features --bin moonpub-mcp --test mcp_contract
./scripts/evidence.sh check --at HEAD
```

## 能写成什么

「CLI 已有入口但 MCP 薄壳未暴露」缺口的收口范式：子命令、策略加载与退出码约定全部复用独立二进制，MCP 只做 argv 拼装与 schema 声明；真正的风险点不在转发本身，而在可选数值参数的类型容错——静默把非法/不同类型当成缺省 0 会把上限判定悄悄降级成放行。

## 还有没解决的

- `moonpub` 主 CLI 与真实发布流水线（`ship` / `push` / `publish`）尚未在发布过程中自动消费 `decide_with_policy`；`guard` 的 `op`（CLI 与 MCP）仍是调用方显式发起的判定请求。
- `PolicyStatus` 生效状态机（`src/policy_state.rs`）与 `tighten_violations` / `validate_tighten` 仍只被库层单测消费，没有 CLI/持久化状态文件。
- MCP `guard` 的 `amount` 在 JSON schema 里仍是 `type: "string"`（实现接受整数），若要让 schema 自身也更宽容需给 `ParamKind` 增加联合类型，超出本切片范围。
- 规则/策略层仍是启发性判定，不宣称形式化验证；未跑 `./scripts/mutants.sh`；本轮只合并常规 PR，不发版、不碰 release-please PR。
