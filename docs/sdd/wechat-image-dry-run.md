# 规格：`wechat-image --dry-run` 离线预演

- 状态：实现中
- 日期：2026-12-29
- 关联：`docs/PUBLISH_RETRO_2026-12-29_MOONPUB_ARCH_ZH.md`、
  `docs/SPEC_DRIVEN_PUBLISH_ZH.md`、`docs/SDD_STANDARD_ZH.md`

## 1. 背景与目标

2026-12-29 架构图贴图补录闭环发现：`wechat-image` 没有离线
dry-run，默认建草稿走网络；`--ai --publish` 只能靠硬拒验证；
`preflight` 是文章导向，贴图归档必然在 html/draft 项失败。
发布完成定义要求先 dry-run 预演、合规与 AI 标识逐平台确认，
贴图车道缺这一步，等于卖点没在自己身上验证。

目标：`wechat-image --dry-run` 只跑本地校验并输出回执，
不换 token、不建草稿、不发任何网络请求。

## 2. 用户与场景

- 创作者/Agent 在真实建草稿或发表前，先预演一张贴图素材。
- 场景：AI 生成架构图贴图，标题/描述已定，先验证再走
  MoonPub 建草稿、人工确认、后台勾选 AI 声明发表。

## 3. 范围与非目标

- 范围：`wechat-image` 新增 `--dry-run` 开关、本地校验、
  文本与 `--json` 回执、help/README/COMMANDS 同步。
- 非目标：不改默认建草稿/预览/群发行为；不做 cookie 贴图；
  不改 `preflight` 文章口径；不真实发布任何内容。

## 4. 功能要求

| 编号 | 需求 | 优先级 |
| --- | --- | --- |
| REQ-1 | `--dry-run` 必须只跑 copy_risk、标题、AI 标识、图片校验并输出回执与计划 | 必须 |
| REQ-2 | dry-run 不允许换 token、上传素材、建草稿、发预览、群发或写草稿留档 | 必须 |
| REQ-3 | 违规必须明确失败：空标题、图片不合规、广告法高危词、`--ai --publish`、本地同标题侧车已声明 AI 但本次未给 `--ai` | 必须 |
| REQ-4 | 正常素材必须通过；`--ai`（无 `--publish`）通过但回执必须标明发表时勾选平台 AI 声明 | 必须 |
| REQ-5 | `--json` 回执必须含 `dry_run: true`、`network: false`、`draft_created: false`、图片数、AI 声明状态与计划步骤 | 必须 |
| REQ-6 | 闸门顺序必须与既有车道一致：AI 标识在 copy_risk 之前 | 必须 |

## 5. 非功能要求

- 安全：dry-run 不读凭证、不要求配置；回执不含凭证。
- 合规：高危词在 dry-run 即硬拒（比草稿路径更严），
  因为 dry-run 是发表前闸门，通过即代表可进入人工确认。
- 兼容：既有参数与默认行为不变；`--dry-run` 默认关。

## 6. 接口与数据

```bash
moonpub wechat-image <image>... --title <title> [--text <body>] \
  [--publish] [--ai] --dry-run [--json]
```

`--publish` 与 `--dry-run` 同给表示「预演群发意图」：
只校验、不群发；`--ai --publish --dry-run` 必须失败。
回执计划：上传永久素材 → 建 newspic 草稿 → 手机预览 →
人工确认后发表（AI 内容在后台勾选声明）。

## 7. 验收标准（可执行，能失败）

| 编号 | 对应 REQ | 验收检查 | 证据形式 |
| --- | --- | --- | --- |
| AC-1 | REQ-1/4/5 | 正常 jpg + 标题 + `--ai --dry-run` 通过，JSON 含 `dry_run/network/draft_created` 与计划 | 单测 |
| AC-2 | REQ-3 | 标题含广告法高危词时 dry-run 失败并指名命中 | 单测 |
| AC-3 | REQ-3/6 | `--ai --publish --dry-run` 失败，且报 AI 声明而非 copy_risk | 单测 |
| AC-4 | REQ-3 | 本地同标题侧车声明 AI、未给 `--ai` 时失败并提示补 `--ai` | 单测 |
| AC-5 | REQ-3 | 空标题、坏扩展名、图片不存在时失败 | 单测 |
| AC-6 | REQ-2 | dry-run 函数不构造 client、不写草稿目录（无网络 seam） | 代码结构 + 单测 |
| AC-7 | REQ-1 | CLI 解析 `--dry-run`，默认关，未知开关仍报错 | 单测 |

## 8. 任务拆分

1. CLI：`Command::WechatImage` 与解析器加 `dry_run`。
2. 核心：`wechat_image` 加离线校验与回执（文本/JSON）。
3. 入口：`app` 在加载配置前分支 dry-run。
4. 文档：help、README、README_zh、COMMANDS、COMMANDS_ZH。
5. 验证：相关单测、fmt、clippy、CI。

## 9. 风险、回滚、迁移

- 风险：dry-run 高危词硬拒比草稿路径严，可能让只想建草稿
  的人误以为不能建草稿。回执与 help 必须写明这是发表前闸门口径。
- 回滚：删除 `--dry-run` 解析与分支即恢复原行为，无数据迁移。

## 10. 证据与沉淀

- 证据：单测名、CI 结果、PR 链接回填本规格状态。
- 沉淀：贴图发布前先 dry-run，纳入发布完成定义执行链；
  失败轨迹与 lesson 按既有规范记录。
