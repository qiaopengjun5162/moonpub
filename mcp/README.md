# MoonPub MCP Server

把 [moonpub](https://github.com/qiaopengjun5162/moonpub)（本地优先的多平台发布工作台 CLI）的子命令暴露为 MCP tools，
让 Claude Desktop / Cursor / 任意 MCP client 能直接驱动发文章，而不必手写 bash。

## 设计

薄壳：每个 tool 拼出 argv → 调用 `moonpub` 二进制 → 把 stdout 作为结构化结果返回。
所有调用统一在全局位追加 `--json`（见 `src/app.rs:453`，非结构化命令也会被包成
JSON 字符串），因此 tool 拿到的始终是合法 JSON，处理统一。不重复造 JSON 解析。

实现是 [`src/bin/moonpub-mcp.rs`](../src/bin/moonpub-mcp.rs)：**纯 Rust、零额外依赖**，
只用项目已有的 `serde` / `serde_json`。MCP 的 stdio 传输就是行分隔的 JSON-RPC 2.0，
手写可控，不需要引入 MCP SDK —— 也就没有新的供应链面，`cargo deny` 无需改动。
它和 `src/bin/check-gates.rs` 一样不依赖 moonpub lib，可以单独编译。

## 安装

**从 Release 归档（推荐）：** 下载对应平台的 `moonpub-<platform>.tar.gz`（Windows 为 `.zip`），解压后同一目录里包含三个二进制：

- `moonpub`：主 CLI
- `moonpub-guard`：命令护栏 / 敏感路径 / 数据流 / 脱敏判定入口
- `moonpub-mcp`：本 MCP server（Windows 下为各自的 `.exe`）

把解压目录加入 `PATH`，或在 MCP client 配置里用绝对路径指向 `moonpub-mcp`；`moonpub-mcp` 调 `moonpub` / `moonpub-guard` 时默认按 `PATH` 查找，也可用下面的 `MOONPUB_BIN` / `MOONPUB_GUARD_BIN` 覆盖。

**从源码构建：**

```bash
cargo build --release --bin moonpub-mcp --bin moonpub-guard
# 产物：target/release/moonpub-mcp、target/release/moonpub-guard
```

也可以 `cargo install --path . --bin moonpub-mcp --bin moonpub-guard`。其它辅助/门禁 bin（如 `check-*`、`release-smoke`）不随 release 归档分发，需要时本地构建。

## 运行

```bash
moonpub-mcp          # stdio 传输，供 MCP client 连接
```

### 环境变量

| 变量 | 说明 | 默认 |
|------|------|------|
| `MOONPUB_BIN` | moonpub 可执行文件路径 | `moonpub`（需已在 PATH） |
| `MOONPUB_GUARD_BIN` | moonpub-guard 可执行文件路径（`guard` tool 用） | `moonpub-guard`（需已在 PATH） |
| `MOONPUB_ARTICLES` | 默认 articles 根目录，作为 `--articles` 传入（`guard` tool 也会转发给 `moonpub-guard`，用于读 `<articles>/.moonpub/policy.toml`） | 未设置则依赖 moonpub 自动发现（从文章路径向上找 `moonpub.toml`）；`guard` 则用内置默认策略 |
| `MOONPUB_TIMEOUT` | 单条命令超时秒数 | `300` |

> `MOONPUB_ARTICLES` 在迁移前的 Python 版本里**从未被读取**（`_build_argv` 只用 tool
> 入参），但文档和 example 配置一直说它会作为 `--articles` 传入。Rust 版本按文档的
> 承诺修好了：tool 入参优先，缺省回落到环境变量。

## 接入 MCP client

最快的路子是让 moonpub 自己出一份：

```bash
moonpub mcp-config --client claude     # 或 cursor / generic
moonpub mcp-config --client claude --json   # 结构化 mcp-config/v1
```

它会按本机实际路径打印一份可粘贴的 `mcpServers` JSON、对应客户端的配置文件位置，
以及一段可以直接粘给 AI 助手的接入提示词（重载 MCP → 调 `tools/list` 确认工具 →
再调 `doctor` / `capabilities` 检查工作区；任何 push / publish / ship / publish_all(execute=true)
之前必须征得你的明确同意）。命令只读离线，不读也不打印任何凭据。

也可以手写，把下面配置写进对应 client 的 MCP 配置文件（路径见下），注意改成你本机的绝对路径：

```json
{
  "mcpServers": {
    "moonpub": {
      "command": "/abs/path/to/moonpub-mcp",
      "env": {
        "MOONPUB_BIN": "moonpub",
        "MOONPUB_ARTICLES": "/abs/path/to/articles"
      }
    }
  }
}
```

- **Claude Desktop**：`~/Library/Application Support/Claude/claude_desktop_config.json`
- **Cursor**：`~/.cursor/mcp.json`
- 也可直接参考 `moonpub-mcp.example.json`（已填本机路径）。

## 可用 tools

诊断：`doctor` / `workspace` / `status` / `capabilities` / `layout_recipes` / `list_drafts` / `health`
发布闭环：`preflight` / `render` / `cover` / `cover_safe_zone` / `cards` / `push` / `preview` / `publish` / `ship` / `mark_ready` / `delete_draft`
跨平台：`package_all`（离线五平台合规包）/ `publish_status`（发布矩阵，只读）/ `publish_all`（默认只出预演，execute=true 才真发）/ `feedback_brief`（发布前体检，只读）
知识闭环：`loop_status`（六环节与断点，只读）/ `loop_review`（反馈复盘预演，只读；window 取 7d 或 30d，默认 30d）
浏览器自动化：`login` / `test_yulan`
创作：`new` / `write`
素材：`intake_feishu` / `intake_photos`
通用：`run`（escape hatch，执行任意子命令）
护栏：`guard`（`kind=command` / `kind=file` / `kind=flow` / `kind=op` / `kind=redact`，调用独立 `moonpub-guard` 二进制；`kind=op` 的 value 是发布操作名、可选 amount 为整数金额（字符串或整数，缺省 0，负值转复核）、`private=true` 声明携带敏感私密内容；可选参数 articles 指向 articles 根目录，moonpub-guard 会读取该目录 `.moonpub/policy.toml` 的 cmd_enabled / cmd_extra_deny / allowed_ops / amount_cap 策略，坏策略 fail-closed 退出 3；放行 `isError=false`，阻断 / 复核 / 输入错误 `isError=true`）

共 32 个。tool 名、参数名与默认值都是对外契约——MCP client 侧的 agent 靠它们拼调用，
少一个或改一个名字，调用会直接失败。新工具里除了 `publish_all`（不带 `--execute` 只出预演）
其余都是只读或离线预演；`loop_status` / `loop_review` 是知识闭环的只读入口，`loop_review`
不暴露 `--write`（要落盘复盘文档由用户在终端确认后走 `run` 显式加 `--write`）；`guard` 的 articles 参数指向项目根目录时消费 `policy.toml` 的策略开关与附加拒绝项；`publish_all` 的
`execute=true` 会真正操作外部平台，调用前必须先征得用户同意。

## 注意事项（踩坑点）

- **封面必须先 `--screenshot`**：`cover` 默认只生成预览，不会写回 frontmatter 的
  `cover` 字段；不写回会导致 `push` 报 `40007 invalid media_id`。
- **IP 白名单**：`push` 依赖微信公众号 API，出口 IP 需在公众号后台加白名单，
  否则报 `40164`。
- **`test_yulan` 需先 `login` 扫码**，且扫码后要关掉 MoonPub 自动化打开的 Chrome
  窗口以释放 profile 锁。
- 每个 tool 返回结构：`{ ok, exit_code, json, stdout, stderr }`。非结构化命令的
  `json` 为字符串；结构化命令的 `json` 为解析后的对象。失败时先看 `exit_code`/`stderr`；
  因为所有调用都带 `--json`，此时 `json` 会是 `error/v1` 对象（含 `error.code` 与
  `next_step`），不要把它误当成成功结果。全部 `error.code` 用
  `moonpub --json help errors` 在运行时枚举（MCP 里走
  `run(command="help", args="errors")`），不要在 server 里硬抄清单。
  `next_step` 一定是可执行的 `moonpub` 命令；报告里的人工提示留在
  `error.message`，不要替调用方执行那段散文。
- **`isError` 反映非放行/失败**：`tools/call` 响应的 `isError` 取子进程结果的 `ok` 反值。
  `guard` 返回放行（退出码 0）时 `isError=false`；阻断（1）、复核（2）、用法/输入错误（3）
  以及任何 moonpub tool 的非零退出、缺少二进制、超时都标 `isError=true`——调用方必须把
  `isError=true` 当作「不可执行」，不能当成正常结果继续。`guard` 的判定是确定性规则/模式
  匹配层（放行 < 复核 < 阻断，fail-closed），不构成形式化验证，真实操作仍需人工确认。
- **`guard` 的策略消费**：`guard` 转发可选参数 articles（缺省回落 `MOONPUB_ARTICLES`）为
  `moonpub-guard --articles <dir>`，后者在 `command` 判定时读取 `<dir>/.moonpub/policy.toml`：
  `cmd_extra_deny` 附加拒绝子串始终阻断（即便 `cmd_enabled=false`），`cmd_enabled=false`
  显式跳过内置命令护栏（默认开启）；`op` 判定时同一份策略的 `allowed_ops` 白名单、`amount_cap`
  上限（缺省 50）与私密外发约束（`publish` / `push` / `ship` 带 `private=true` 阻断）生效；
  策略文件不存在时回落内置默认策略，文件存在但解析失败/含未知字段/取值非法时 fail-closed
  退出 3 → `isError=true`（`file` / `flow` / `redact` 的判定不受策略改写，但坏策略同样先退 3，
  绝不静默放行）。
- **独立二进制的 `op` 子命令**：`moonpub-guard` CLI 另有 `op <发布操作> [金额] [--private]`，
  复用同一策略加载并消费 allowed_ops / amount_cap 与私密外发约束（放行 0 / 阻断 1 / 复核 2 /
  用法或坏策略 3）；MCP `guard` 通过 `kind="op"`（`value` 操作名、可选 `amount` 字符串或整数、
  `private=true`）把参数原样转发给该子命令，白名单/上限/私密判定均由 `moonpub-guard` 完成，
  MCP 薄壳不重复校验；`amount` 传非字符串/非整数（如浮点、布尔、数组）会直接报错，不会静默
  按缺省 0 放行。
- 子进程的 stdin 是 `/dev/null`（Python 版本继承 MCP 的 stdin，会让 moonpub 读到
  JSON-RPC 流）。moonpub 的命令都是参数驱动的，不需要读 stdin。

## 与 Skill 的关系

`moonpub-wechat-publish` skill 是「知识 / 流程 / 方法论」层（教 agent 怎么做、怎么
评估移植外部仓库）；本 MCP server 是「执行」层（让 agent 直接调用能力）。两者互补。

## 本地测试

```bash
cargo nextest run --all-features --bin moonpub-mcp
```

> 期望：33 passed。覆盖 argv 构造（默认 bin、注入 `--articles`、空值省略）、
> `intake_feishu` source 四种解析、`run` escape-hatch 拆分、32 个 tool 注册与
> schema、跨平台/诊断工具（`health` / `cards` / `cover_safe_zone` / `layout_recipes` /
> `package_all` / `publish_status` / `publish_all` / `feedback_brief`）与知识闭环只读工具
> （`loop_status` / `loop_review`，含 `--write` 不转发）的 argv 与必填校验、
> `guard` 五种 kind 的参数转发与错误输入拒绝（`op` 的 amount 字符串/整数接受、非法类型拒绝、
> `--private` 位）、`guard` 注入 articles 为 `--articles`、JSON-RPC 握手 / 通知不响应 /
> 未知方法 / parse error，以及**真实子进程**的超时 kill、binary not found、stdout JSON
> 解析与非零退出码及 `isError` 映射。
> 不依赖真实 `moonpub` 二进制或网络；`tests/mcp_contract.rs` 另用真实 `moonpub-guard`
> 进程验证阻断/复核的 `isError=true` 与 articles 目录下策略文件的消费（附加拒绝项阻断、
> `op` 的 allowed_ops / amount_cap / 私密外发判定与 schema 暴露 amount/private、
> 坏策略 fail-closed）；`tests/guard_policy_contract.rs` 用真实 `moonpub-guard` 验证
> `--articles` 与 `MOONPUB_ARTICLES` 的策略加载，以及 `op` 子命令的 allowed_ops / amount_cap / 私密外发判定。

## 迁移记录

2026-12-12 从 `mcp/server.py`（Python + `fastmcp>=2.0`）迁到 Rust。tool 名、参数、
返回结构与 argv 规则逐条对齐；与旧版只有两处差异，都是有意为之：

1. `MOONPUB_ARTICLES` 现在真的生效（见上）。
2. 子进程 stdin 改为 `/dev/null`。

`mcp/server.py`、`mcp/test_server.py`、`mcp/requirements.txt` 已删除，仓库里不再有
Python 运行时依赖。
