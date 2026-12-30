# 开发与发布拓扑：代码在哪写，发布在哪跑

- 日期：2026-12-29
- 背景：云端 Agent 在自己的 VM 开发、经 GitHub 合并；用户 Mac 本地仓库落后 main，且 Agent 没有 Mac 的 shell 执行权。结果是发布链路断裂，曾出现绕过 MoonPub 浏览器直发的违规。硬规则：所有发布必须走 MoonPub，真实发布用来测试、验证、优化 MoonPub。

## 结论

| 环节 | 位置 | 理由 |
| --- | --- | --- |
| 开发 | Agent VM | 算力与工具链齐全，不占用用户 Mac |
| 代码真源 | GitHub main | PR、CI、审查都在这里；本地仓库只是执行副本 |
| CI | GitHub Actions | 与合并门禁同源 |
| 素材与知识库 | Mac 本地 Obsidian（iCloud） | 本地优先，素材不出用户设备 |
| 发布执行 | Mac 本地 MoonPub | 平台凭据、登录态、浏览器会话只留本地 |
| Agent 到本地的桥 | 文件收件箱 + `moonpub-agent` | 最小权限：只允许白名单动作，不给任意 shell |

一句话：**云端写代码，GitHub 定版，Mac 本地执行发布，文件任务与回执是唯一通道。**

## 候选方案对比

| 方案 | 安全 | 可靠性 | 维护成本 | 一次性授权 | 与本地优先契合 |
| --- | --- | --- | --- | --- | --- |
| 文件收件箱（选定） | 高：白名单动作、路径约束、回执审计 | 中：依赖 iCloud 同步延迟 | 低：一个 Rust 二进制加 launchd | 本地装一次常驻任务 | 高 |
| SSH 到 Mac | 低：等于交出整机 shell | 高 | 中：密钥与端口维护 | 开 Remote Login 加密钥 | 低 |
| Tailscale 加本地服务 | 中：需 HTTPS 与令牌管理 | 高 | 高：常驻服务、证书、连接器 | 装 Tailscale 并批准设备 | 中 |
| GitHub self-hosted runner | 低：仓库工作流可在 Mac 上任意执行 | 高 | 中 | 注册 runner | 低 |
| Hermes 转发指令 | 未知：接口未核实、目录未授权 | 未知 | 中 | 授权隐藏目录 | 中 |
| launchd 定时 pull 加 install | 高 | 高 | 低 | 本地装一次 | 高，但只解决更新不解决执行 |

选定组合：文件收件箱负责执行，launchd 定时同步负责让本地 MoonPub 跟上 main。Hermes 保留为本地助手与首次安装的执行者，不做未核实的指令通道。SSH 与 self-hosted runner 因权限过大否决；Tailscale 留作以后需要低延迟时的升级项。

## 任务与回执协议

收件箱目录（建议放在 Obsidian 库内，Agent 已有文件写入权）：

```text
Articles/.moonpub/agent-inbox/
  pending/      Agent 写 <id>.task.json
  processing/   本地原子领取后移入
  done/         成功回执 <id>.receipt.json
  failed/       失败或拒绝回执
```

任务示例（dry-run 默认，execute 必须带用户确认记录）：

```json
{
  "schema": "moonpub-agent-task/v1",
  "id": "2026-12-29-example-001",
  "created_at": 1798529000,
  "expires_at": 1798532600,
  "action": "publish-dry-run",
  "article": "ready/example.md",
  "platforms": ["wechat", "xhs"],
  "ai_generated": true,
  "requested_by": "muse"
}
```

动作白名单：`health`、`preflight`、`feedback-brief`、`publish-dry-run`、`publish-execute`。未知字段、未知动作、未知平台、路径逃逸、过期任务一律拒绝并写失败回执。`publish-execute` 还必须带 `confirmation`（用户确认标记、确认时间、确认原文哈希），缺失硬拒。`publish-dry-run` 拼 `--explain`，`publish-execute` 绝不拼 `--explain`（`publish-all --explain` 会先于 `--execute` 短路成只渲染计划，确认后的执行会变成空转）。

## 本地常驻与同步

首次在 Mac 本地执行一次（由 Hermes 或用户授权后完成，之后全自动）：

```bash
moonpub-agent install-launchd \
  --inbox "$HOME/Library/Mobile Documents/com~apple~CloudDocs/ObsidianMain/Articles/.moonpub/agent-inbox" \
  --articles "$HOME/Library/Mobile Documents/com~apple~CloudDocs/ObsidianMain/Articles" \
  --repo "$HOME/Code/Rust/moonpub"
```

它生成两个 launchd 任务：`com.moonpub.agent` 常驻轮询收件箱；`com.moonpub.sync` 每小时同步本地仓库（只允许 fast-forward，工作区脏或分叉时拒绝并留日志，绝不覆盖本地改动），同步成功后 `cargo install --path .` 更新本地二进制。

## 分阶段计划

1. 已实现：`moonpub-agent` 任务校验、白名单映射、原子领取、回执、sync、watch、launchd 生成。
2. 待用户一次性授权：Mac 本地首次安装常驻任务；确认收件箱目录位置。
3. 验收：Agent 写一个 dry-run 任务，本地执行并回执，Agent 读回执汇报；再写一个无确认的 execute 任务，验证被硬拒。
4. 后续：本地确认弹窗强化 execute 授权；需要低延迟时再评估 Tailscale 通道。

## 安全边界

- 任务与回执不含任何凭据；平台密钥与登录态只在 Mac 本地。
- 桥不执行任意命令：argv 由白名单动作拼装，文章路径约束在 articles 根内。
- 可撤销：卸载 launchd 任务即断开通道，删除收件箱目录即清除全部待办。
- 可审计：每个任务与回执都留在 Obsidian 库内，可回看谁请求、执行了什么、结果如何。
