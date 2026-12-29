# 规格：Agent 文件收件箱（本地执行桥）

- 状态：实现中
- 日期：2026-12-29
- 关联：[开发与发布拓扑](../../DEV_PUBLISH_TOPOLOGY_ZH.md)

## 1. 业务意图

- 目标：让云端 Agent（Muse）只能通过文件任务请求 Mac 本地 MoonPub 执行，凭据与登录态不出本地。
- 价值：发布必须走 MoonPub 真实测试验证；没有本地执行桥时，Agent 容易绕过 MoonPub 直发平台。
- 范围：任务校验、白名单动作映射、原子领取、回执、本地同步更新、launchd 常驻模板。
- 非目标：不提供任意 shell；不远程登录 Mac；不保存或传输任何平台凭据；不替代人工确认。

## 2. 需求（REQ）

| 编号 | 需求 | 优先级 |
| --- | --- | --- |
| REQ-1 | 任务文件为 JSON，schema 固定为 `moonpub-agent-task/v1`，未知字段拒绝 | 必须 |
| REQ-2 | 动作白名单：`health`、`preflight`、`feedback-brief`、`publish-dry-run`、`publish-execute` | 必须 |
| REQ-3 | `publish-execute` 必须带用户确认记录（确认标记、确认时间、确认原文哈希），缺失或过期硬拒 | 必须 |
| REQ-4 | 文章路径必须位于 articles 根目录内，禁止绝对路径与 `..` 逃逸 | 必须 |
| REQ-5 | 平台名白名单校验，禁止把任意字符串透传给 CLI | 必须 |
| REQ-6 | 任务原子领取（rename 到 processing），同 id 已有回执时拒绝重复执行 | 必须 |
| REQ-7 | 每任务写回执 JSON：动作、argv、退出码、输出截断、时间；回执不含凭据 | 必须 |
| REQ-8 | `sync` 只做 fast-forward 更新：工作区脏或分叉时拒绝，不覆盖本地改动 | 必须 |
| REQ-9 | `watch` 常驻轮询 pending 目录；`install-launchd` 生成并加载 launchd 任务 | 应该 |

## 3. 约束

- 平台差异：本桥只映射 `publish-all` 的平台集合，不新增平台语义；逐平台闸门仍由 MoonPub 本体执行。
- 合规闸门：AI 标识、高危词等检查在 MoonPub 本体内，桥不得绕过；dry-run 是默认动作。
- 人工确认点：`publish-execute` 前用户在对话中明确确认，Agent 把确认时间与原文哈希写入任务；桥校验后才执行。
- 数据与凭证：任务与回执只含文章相对路径、平台、动作与输出摘要；平台凭据只留本地配置与登录态。
- 兼容：新增独立二进制 `moonpub-agent`，不改既有 CLI/MCP/JSON 契约。

## 4. 验收（AC）

| 编号 | 对应 REQ | 验收检查 | 证据形式 |
| --- | --- | --- | --- |
| AC-1 | REQ-1/2 | 未知动作、未知字段、错误 schema 的任务被拒绝且不执行 | 单元测试 |
| AC-2 | REQ-3 | 无确认记录的 `publish-execute` 被拒绝；有确认才映射出 `--execute` | 单元测试 |
| AC-3 | REQ-4/5 | `../` 路径与未知平台被拒绝 | 单元测试 |
| AC-4 | REQ-6/7 | 任务处理后回执落盘，同 id 重投不重复执行 | 单元测试 |
| AC-5 | REQ-8 | 脏工作区的 sync 计划被拒绝 | 单元测试 |
| AC-6 | REQ-9 | launchd plist 内容含 watch 命令与收件箱路径 | 单元测试 |

## 5. 风险与未决

- 确认记录由 Agent 写入，桥无法独立验证用户原话；靠对话审计与回执留痕，后续可加本地确认弹窗。
- iCloud 同步延迟会让任务到达变慢；收件箱放 Obsidian 库内时需接受秒级到分钟级延迟。
- launchd 首次加载需在 Mac 本地执行一次安装命令（由 Hermes 或用户授权后完成）。
