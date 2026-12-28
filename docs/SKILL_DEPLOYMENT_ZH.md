# MoonPub Skill 部署清单

> 吸收自华为云实验五「Skill 驱动的一键部署」：Skill 不是散落在各台机器上的
> 提示词，而是**有清单、有预演、有回执、可回滚**的部署单元。本文是仓库内
> Skill 的唯一部署口径；新增 Skill 先登记到这里，再谈安装到哪台机器。

## 仓库内 Skill 清单

| Skill | 路径 | 用途 | 触发 |
| --- | --- | --- | --- |
| moonpub-wechat-publish | `.workbuddy/skills/moonpub-wechat-publish/` | 链接/文本 → 公众号草稿、封面、推送、手机预览；外部仓库借鉴评估 | 「发到公众号」「转成公众号草稿」 |
| moonpub-pr-merge | `.workbuddy/skills/moonpub-pr-merge/` | 隔离 worktree 解 PR 冲突、合并树上重跑门禁、CI 绿后合并 | 「解决冲突」+ PR 链接、PR 显示 CONFLICTING |

清单外 Skill（本机 `~/.workbuddy/skills/`、Hermes 里装的微信读书等）不归
本仓库部署，本文不替它们背书；要纳入先把目录进仓库并登记上表。

## 部署到哪里

| 目标 | 方式 | 说明 |
| --- | --- | --- |
| WorkBuddy（本机） | 仓库 `.workbuddy/skills/` 即源，同步到 `~/.workbuddy/skills/` | 同步前先预演（见下），不要手工拷一半 |
| Hermes（本机） | 把 Skill 目录登记进 Hermes 的 skill 目录 | 与 Obsidian 内容源、MoonPub 确定性发布链配合：Hermes 编排，Skill 给流程，MoonPub 出回执 |
| Claude Code / Codex 等编码 Agent | 指向仓库内路径，或按其 skill 目录约定软链 | 软链优于复制：复制必漂移，改了仓库忘了本机那份 |
| 小红书 Skill Hub（对外） | `moonpub xhs-skill-upload <skill-dir>` 预演 → 确认后 `--execute` | 对外发布是写操作，最后一下由人确认；名称/简介超限用 frontmatter `display_name` / `description_zh` |

## 部署前预演（不许跳）

1. **结构预演**：`moonpub xhs-skill-upload .workbuddy/skills/<name> --json`
   默认不打开浏览器、不联网，校验名称/简介/详细介绍/标签与打包清单；
   缓存噪音（`__pycache__`、`.pyc`、`.DS_Store`）会被打包器跳过，
   预演报告里确认没把本地文件带出去。
2. **内容自查**：Skill 正文里不许有真实凭据、cookie、账号 ID、本地绝对
   路径里的私人信息；命令示例与当前 CLI 对得上（`moonpub help <命令>`）。
3. **版本**：frontmatter 带 `version`，改动流程语义就升版；对外上传同名
   Skill 时版本号必须前进，平台会以「Skill ID 已被占用」拒绝原地覆盖。

## 部署后验证

- 在目标 Agent 里用触发语实测一次（如「把这条链接转成公众号草稿」），
  确认它走的是 Skill 流程而不是自由发挥。
- 写操作仍走 MoonPub 的 dry-run / 合规包 / 回执，Skill 不得绕过
  「最后一下由人确认」。
- 对外上传后记录平台返回的 Skill ID 与版本，写回本文清单的备注，
  下次升版有据可查。

## 回滚

- 本机：删掉同步/软链的那份，仓库源不动；Agent 回到无 Skill 状态。
- 对外：平台侧下架或升版覆盖；已发布内容不受 Skill 回滚影响，
  发布台账以 `moonpub publish-status` 为准，不以 Skill 状态为准。

## 新增 Skill 的登记要求

1. 目录进 `.workbuddy/skills/<name>/`，`SKILL.md` frontmatter 含
   `name`、`display_name`、`description_zh`、`version`。
2. 在上表登记一行：路径、用途、触发语。
3. 预演通过后才部署；部署目标与验证结果记进当轮操作记录。
