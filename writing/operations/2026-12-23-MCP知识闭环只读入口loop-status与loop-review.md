# 2026-12-23 `moonpub-mcp` 知识闭环只读入口：`loop_status` 与 `loop_review`

**上下文**：`moonpub-mcp` 已有 30 个 tool（诊断、发布闭环、跨平台、素材、护栏与 `run` escape hatch），但没有 `moonpub loop` 知识闭环的专用只读入口；`loop status --json`（`loop/v1`）与 `loop review --json`（`loop-review/v1`）已有统一契约外信封，适合薄壳转发。

## 意图

- 给 MCP tool 面增加两个知识闭环只读入口：`loop_status`（六环节与断点）与 `loop_review`（反馈复盘预演，`window` 取 7d / 30d，默认 30d）。
- `loop_review` 只转发只读预演，**不暴露也不转发** `--write`；落盘复盘文档仍需用户在终端确认后走 `run` 显式加 `--write`。
- 保持薄壳约定：不替 CLI 校验 `--window`，非法值原样转发给 `moonpub`（输出 `error/v1` 与 `unknown_option`，MCP 侧 `isError=true`）。
- 同步 `mcp/README.md` 的 tool 清单与数量（30 → 32）、`tests/mcp_contract.rs` 的契约断言与 bin 单测数（29 → 31）。

## 输入

- `src/bin/moonpub-mcp.rs`：`TOOLS`、`build_platform_family_args`、`mod tests`。
- `mcp/README.md`：「## 可用 tools」段（契约测试从中解析反引号 snake_case tool 名与「共 N 个」）与「## 本地测试」段的期望条数。
- `tests/mcp_contract.rs`：`source_tool_names()` / `documented_tool_names()` 双向对账与真实进程 `tools/list` 数量断言。
- 契约来源：`docs/COMMANDS_ZH.md` 的 `loop status --json`（`loop/v1`）、`loop review --json`（`loop-review/v1`）；`src/knowledge/cli.rs::parse_loop_command` 只接受 `7d` / `30d`。

前提条件：

- 主工作区 `main` = `91191ec`，仅未跟踪 `.moonpub/`；
- 新分支 `feat/mcp-loop-tools`，并行会话的 worktree/分支不触碰。

```bash
cargo fmt --all -- --check
cargo nextest run --all-features --bin moonpub-mcp --test mcp_contract
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
NEXTEST_TEST_THREADS=6 cargo nextest run --all-features
./scripts/check-clean.sh
./scripts/lint-docs.sh --changed
NEXTEST_TEST_THREADS=6 ./scripts/evidence.sh record
```

## 输出

```text
cargo nextest run --all-features --bin moonpub-mcp --test mcp_contract
  Summary [1.090s] 33 tests run: 33 passed, 0 skipped   (29→31 bin 单测 + 2 契约测试)
cargo nextest run --all-features
  Summary [37.887s] 3309 tests run: 3309 passed, 2 skipped
check-clean: 3632 个生产函数，在册历史债 28 笔
lint-docs --changed: mcp/README.md, 0 issues
evidence record @ 282c523: 3309 passed / 行覆盖 82.03% / recorded_at 2026-12-23T15:03:29Z
```

真实 MCP stdio 冒烟（`MOONPUB_BIN=$PWD/target/debug/moonpub MOONPUB_ARTICLES=$PWD ./target/debug/moonpub-mcp`）：

```text
tools/list → 32 个 tool；loop_status props=["articles"] required=[]；
             loop_review props=["articles","window"] required=[]
tools/call loop_status              → isError=false, exit=0, schema=loop/v1,
                                      action=reported, total_breaks=12, truncated=false
tools/call loop_review window=7d    → isError=false, exit=0, schema=loop-review/v1,
                                      action=planned, window=7d, records=37
tools/call loop_review window=90d   → isError=true, exit=2, error.code=unknown_option
```

## 解释

- **为什么放在 `build_platform_family_args`**：该族已经承载 `feedback_brief`（同属本地知识/反馈读取），`loop_status` / `loop_review` 只是两条 `loop <sub>` 映射，放同一族避免为两行 argv 再起一族；函数注释同步改为「跨平台发布、打包、反馈体检与知识闭环 tools」。
- **为什么 `loop_review` 不提供 `write` 参数**：MCP 侧默认只读预演，`loop review --write` 是知识闭环唯一写盘路径；不暴露参数且映射时不读取 `write` 字段，即使调用方硬塞 `write=true` 也不会拼出 `--write`（单测 `loop_tools_stay_read_only_and_never_forward_write` 钉住）。
- **为什么非法 `window` 不在这层拦截**：`req_str` / `push_opt` 的既有约定是薄壳不替 `moonpub` 做参数校验；`moonpub loop review --window 90d` 已返回 `error/v1`（`unknown_option`、退出码 2），MCP 按 `ok` 反值映射 `isError=true`。
- **README 契约解析注意**：`documented_tool_names()` 会抓取「可用 tools」段里所有反引号 snake_case token；因此 `7d` / `30d` 不带反引号，`--write` / `--execute` 带连字符会被过滤，不会污染 tool 名字集合。

## 问题

- `mcp/README.md` 的「本地测试」段写「期望：28 passed」已过期——基线实测 bin 单测为 29 条（`--bin moonpub-mcp --test mcp_contract` 合计 31 = 29 + 2 契约测试）；本轮改为「期望：31 passed」（合计 33 = 31 + 2）并把契约测试注释同步为 31。
- 端到端冒烟里 `jq` 一行脚本因 `//` 优先级把已解析对象再 `fromjson` 报 `null (null) only strings can be parsed`；这是验证命令写错，不是 MCP 返回异常，改看原始 `content[0].text` 后确认 `isError=true` / `exit_code=2` / `error.code=unknown_option`。

## 怎么解决的

1. `src/bin/moonpub-mcp.rs`：`TOOLS` 在 `feedback_brief` 后追加 `loop_status`（`params: &[ARTICLES]`）与 `loop_review`（`window` Str + `ARTICLES`）；`build_platform_family_args` 增两条映射；文件头「30 个 tool」更新为 32 并记下 2026-12-23 新增。
2. 单测：`all_thirty_tools_are_registered` 改名 `all_registered_tools_match_the_expected_list`（expected 加两个名字、`TOOLS.len() == 32`），`tools_list_exposes_every_tool_with_a_schema` 数量改 32；新增 `loop_tools_map_to_expected_argv`（默认 / `7d` / 非法窗口原样转发）与 `loop_tools_stay_read_only_and_never_forward_write`（schema 无 `write`、硬塞 `write=true` 不出现在 argv、`loop_status` 只接 `articles`）。
3. `tests/mcp_contract.rs`：头部 30→32、28→31，真实进程 `tools/list` 断言 32。
4. `mcp/README.md`：「可用 tools」新增「知识闭环」一行，更新「共 32 个」与只读边界说明；本地测试段改「期望：31 passed」并补两个 loop tool 覆盖点。
5. 提交 `282c523` 后在干净 `src/` 树上重录 `evidence.json`，再提交 evidence 与 `PROGRESS.md`、本操作记录。

## 证据

- 代码提交：`282c523`（`feat(mcp): 知识闭环只读入口 loop_status 与 loop_review`）
- 复算命令：

```bash
cargo nextest run --all-features --bin moonpub-mcp --test mcp_contract
./scripts/evidence.sh check --at HEAD
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"loop_status","arguments":{}}}' \
  '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"loop_review","arguments":{"window":"7d"}}}' \
| env MOONPUB_BIN="$PWD/target/debug/moonpub" MOONPUB_ARTICLES="$PWD" ./target/debug/moonpub-mcp
```

## 能写成什么

MCP 工具面扩展的范式案例：薄壳如何复用已有 CLI 契约外信封、只读边界怎么用「schema 不暴露 + 映射不转发」双保险，以及「对外数量」由源码解析与文档解析双向对账的守卫方式。

## 还有没解决的

- `loop advice`（`loop-advice/v1`）、`archive` / `retention` 的只读入口与 `radar suggest` 尚未封装为 MCP tool（仍可经 `run` 调用）。
- 未跑变异测试；`publish_all execute=true` 仍只靠工具描述与接入提示词要求用户同意，MCP 侧没有强拦。
