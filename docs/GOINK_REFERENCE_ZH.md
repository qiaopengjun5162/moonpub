# Goink 参考结论

这份文档记录 MoonPub 对 [sigpanic/goink](https://github.com/sigpanic/goink) 的参考结论。

## 它解决什么问题

Goink 是本地优先的 AI 长篇写作系统。其核心是结构化创作状态、可确认的正文修改、本地语义检索和写后自检，不是公众号发布工具。

MoonPub 的目标不同：把作者已有的 Markdown、飞书妙记和照片素材整理为可审查草稿，再推进到公众号草稿。因此只吸收适合本地发布工作流的原则，不复制产品形态或代码。

## 可以吸收

### 1. 修改必须可审查

MoonPub 现有 `polish` / `expand` 会直接写回文章。**已于 2026-12-27 落地保守路径**：`polish` / `expand --suggest` 复用同一 AI 提示与通道，但只写 `<stem>.suggestion.md`（`ai_generated: true` + `suggestion_for` / `suggestion_action` / 原文 SHA-256 `suggestion_base_hash`）与 `<stem>.suggestion.diff`（确定性统一 diff），原文一字节不动；`apply-suggestion <suggestion.md>` 默认离线只读、校验指纹并展示 diff，`--confirm` 才在原文未变时写回并写入 `ai_reviewed: true` 人工确认声明。建议稿、diff 与 `draft-audit` 共同适用于飞书口述稿和照片草稿；默认不让 AI 覆盖作者原文，平台 AI 声明与发布前手机预览人工确认仍不可省略。

### 2. 来源与处理记录可追溯

`InboxMetadata` 已记录 `source`、`external_id`、`source_title` 和时间。**已于 2026-12-27 落地最小草稿处理元数据**：`draft-from-inbox` 在草稿 frontmatter 写入 `draft_from`（相对 Inbox 路径）与 `draft_action: draft-from-inbox`，并复制 Inbox 已有的来源定位字段（`source`、`source_title`、`external_id`、`source_url`、`original_file`、`captured_at`、`minute_token`）；不编造、不覆盖草稿已有字段、不引入数据库，且可沿 `draft-audit` 与 `--suggest` / `apply-suggestion` 链路保留。

### 3. 发布前后有明确检查点

MoonPub 已有 `layout-audit`、`preflight`、微信后台人工确认。**已于 2026-12-27 落地只读 `moonpub draft-audit <article.md>`**：检查 frontmatter 是否保留来源（`source` 加 `external_id` / `source_title` / `source_url` / `original_file`）、`ai_generated: true` 草稿是否有人工 `ai_reviewed: true` 复核标记，并复用 `preflight` 的 HTML / draft.json / 封面 / 渲染溯源 / 排版审计 / `copy_risk` / `ai_flavor` 检查；不加载配置、不写文件、不调 AI、不调用微信 API、不开浏览器、不自动发表。

### 4. 本地优先与显式确认

本地 Markdown 继续是唯一正文资产。AI 调用、草稿写回、微信草稿推进都必须由显式动作触发；最终发表始终保留人工确认。

## 不应吸收

- 不把 MoonPub 变成长篇小说状态管理系统，不引入角色、伏笔、世界观、读者认知等领域模型。
- 不为近期路线引入本地向量数据库、ONNX 模型或语义检索基础设施；当前瓶颈是首次体验和发布可信度，不是搜索能力。
- 不复制 Goink 的 Go/Wails/React 实现。Goink 使用 AGPL-3.0，MoonPub 为 MIT，必须保持实现与许可隔离。
- 不做 AI 自主写回、自动维护或自动最终发表。

## 后续优先级

当 v0.4.2 的真实首次体验证据与 release 资产门禁完成后，优先顺序是：

1. ~~`polish` / `expand` 的可审查建议稿或 diff~~ **已落地（2026-12-27）**。
2. ~~只读 `draft-audit`，复用现有本地质量门~~ **已落地（2026-12-27）**。
3. ~~草稿处理记录的最小元数据，不引入数据库~~ **已落地（2026-12-27）**。

在此之前，继续优先补齐插件首页、飞书和照片的真实首次体验证据。
