# MoonPub Roadmap

MoonPub 的长期方向是本地优先的多平台发布工作台：写一次，发到每个你自己的渠道，最后一下由你点；而不是云端代发 SaaS 或自媒体平台。

核心原则：

- 本地运行优先：文章、配置和凭证默认留在用户机器上。
- 官方 API 优先：能用稳定 API 的平台优先接入，网页自动化只做辅助。
- 人工确认优先：不绕过扫码、验证码、平台审核、账号权限或最终发布确认。
- 插件化优先：先把核心能力做成可扩展接口，再做完整 App。

## 现状

当前源码版本：v0.4.70。 <!-- x-release-please-version：发版时由 release-please 自动改写，勿手改 -->

最新公开 release 资产已下载校验（2026-12-22，11 个资产，含 checksum 逐字节比对与真实渲染冒烟）；具体版本见 GitHub Latest。

当前定位：Beta / 技术用户可试用。

已经完成：

- Markdown / Obsidian 到微信公众号 HTML 和 draft JSON。
- 23 种封面风格（含 `swiss-dark` / `paper-red`）、本地预览截图素材，以及 32 套正文主题 / 20 种 Block。
- 微信官方 API 草稿创建、更新、图片上传。
- 多平台发布目的地：小红书（合规包 + 探针/显式发布 + 只读诊断）、视频号（上传包/图片消息包 + 探针/显式发布）、抖音（离线图文包 + 探针/显式发布）、快手（离线合规包）、B 站（只读查询 + 默认预演投稿）、YouTube（官方 API 车道 / Studio 自动化车道，默认预演）、X（推特）（独立 Chrome profile 里的 x.com 发帖框车道，默认预演）。
- 多平台统一发布协议（预演 / 凭据 / 执行 / 回执）与平台间零依赖的模块边界守卫。
- 输入与智能入口：`intake`（飞书秒记 / 照片 / 视频链接）、`radar` / `wiki` / `fetch`、AI 写作命令（`write` / `expand` / `polish` / `humanize`）、Obsidian 插件与 MCP server。
- CDP 浏览器辅助配置原创、赞赏、留言、创作来源和预览；`wechat-health` 可提前检查持久登录态，headless 登录态失效会快速提示恢复。
- Zola 导出。
- macOS / Linux / Windows release 资产。
- Obsidian 插件首页雏形，已接入当前文章、飞书和照片三条首次入口。
- `layout-audit` 质量门和 `layout-recipes` 排版配方发现入口。
- `cover-gallery`：把 23 个封面风格一次渲成一张带编号角标的样张总览图（contact sheet），
  选风格不用再连着渲二十多次、逐个文件翻。
- 已记录微信公众号归档输入源设计：先从用户显式提供的公开 URL 进入 Inbox，并参考外部归档器把已知 URL、历史列表、订阅增量、代理历史和浏览增强分成不同风险层；Phase 1 进一步收窄为链接到标准 Markdown、图片下载显式开启、本地 HTML fallback，不急着做高风险批量历史抓取。
- 已记录 `yichen-skills` 参考融合地图：吸收草稿优先、dry-run、私有 vault、closeout/audit 等产品原则，不复制外部代码，也不把高风险平台抓取做进主线。
- 已记录 `khoj-ai/khoj` 参考融合地图：吸收本地优先知识层、多入口共享协议和带来源引用的助手边界；近期不把 MoonPub 扩成完整二脑、向量搜索系统或聊天 SaaS。
- 已记录 `Sac-Y/identity-skill` 参考融合地图：吸收参考图驱动、素材拆分、阻塞确认和视觉 QA 台账；近期不把 MoonPub 扩成个人网站生成器。
- 已记录 `helloianneo/ian-handdrawn-ppt` 参考融合地图：吸收文章封面 / 正文解释图的叙事蓝图、语义版式、短文字质量门和 contact sheet QA；近期不把 MoonPub 扩成 PPT 生成器，也不让图像生成成为发布前置依赖。
- 已记录 `AstrBotDevs/AstrBot` README 参考融合地图：吸收第一屏入口聚合、支持矩阵、安装路径分层、路线图和社区承接；近期不把 MoonPub 扩成聊天机器人框架或 Web 管理后台。
- 已记录 `Thysrael/Horizon` 参考融合地图：吸收多源素材去重、评分、来源保留、日报草稿和可解释候选；近期不把 MoonPub 扩成新闻抓取平台、邮件分发系统或自动资讯站。

仍未完成：

- 真实微信账号回归截图和短录屏仍未归档。
- 插件首页、飞书、照片三条首次体验证据仍未补齐。
- 浏览器自动化真实 UI 回归覆盖仍偏人工。
- 插件化平台接口。
- Obsidian 插件正式发布流程。
- WordPress / Ghost 等多平台发布。
- 本地 App / Pro 版产品形态。
- 微信公众号归档输入源仍未实现为正式命令；当前只保留安全边界和路线设计，且不默认实现代理历史、浏览增强、评论/指标采集或系统代理修改。
- `preflight` 已实现为发布前只读聚合质量门；当前会复用文章包检查和 `layout-audit`，并给出下一步命令，不触发微信 API 或浏览器自动化。

## v0.4.2: 真实微信回归

目标：把 v0.4.1 从“本地闭环已验证”推进到“真实微信公众号草稿路径更可信、证据可复查”。

范围：

- 保留 `moonpub login` 作为显式扫码刷新命令。
- 保留 `wechat-health` 作为发文前浏览器自动化预检。
- 保留 headless fail-fast 行为：不可见窗口不等待用户扫码。
- 用真实凭证和 IP 白名单完成微信草稿路径人工回归。
- 补微信草稿、`configure --headed`、后台预览发送截图，隐藏 AppSecret、access token、手机号和账号隐私。
- 补首次体验证据：插件首页、飞书结果工作台、照片结果工作台。
- 完成 macOS release 二进制、Windows zip、无凭证本地路径 smoke。

不做：

- 不默认点击最终发表。
- 不把文案升级为生产稳定。
- 不新增高维护平台。
- 不拆飞书为单独项目。

## v0.5: 插件化核心

目标：把 MoonPub 从单一 CLI 命令集合整理成可扩展的本地发布内核。

设计草案见 [docs/PLUGIN_ARCHITECTURE_ZH.md](docs/PLUGIN_ARCHITECTURE_ZH.md)。

优先扩展点：

- `PlatformPublisher`：发布到微信公众号、WordPress、Ghost、静态博客等平台。
- `Renderer`：微信 HTML、博客 Markdown、未来可能的富文本目标。
- `CoverTheme`：封面模板和品牌样式扩展。
- `ExportTarget`：Zola、Hugo、WordPress、Ghost。
- `Hook`：发布前检查、发布后导出、通知、归档。

设计约束：

- 插件默认不读取真实凭据，凭据仍通过环境变量、本地 `.env` 或本地配置提供。
- 插件失败必须可诊断，不能吞掉发布错误。
- 微信浏览器自动化不开放成“绕过平台”的扩展点。

## v0.6: Obsidian 插件正式化

目标：把已有 `obsidian-plugin/` 从实验入口打磨成正式写作入口。

优先体验：

- 从当前笔记直接运行 `render` / `preview` / `cover` / `check`。
- 清晰展示文章当前状态：drafts / ready / published。
- 调用本地 `moonpub` 二进制，不在插件内重新实现发布逻辑。
- 只在用户明确触发时调用 `push` / `ship`。
- 明确提示哪些命令会触达微信 API 或打开 Chrome。

不做：

- 不在插件里保存 AppSecret。
- 不把 Obsidian 插件描述成全自动发布机器人。
- 不在插件里绕过微信后台确认。

## v0.7: 多平台发布

> 现状（2026-12-22）：小红书、视频号、抖音、快手、B 站、YouTube、X（推特）已落地；Zola 导出已有；WordPress / Ghost 仍待评估。

目标：在微信之外接入低风险、官方 API 或文件系统友好的平台。

优先级：

1. Zola / Hugo：静态博客导出，维护成本低。
2. WordPress：官方 REST API，适合内容站和技术用户。
3. Ghost：官方 Admin API，适合独立博客和 newsletter。
4. 其它平台：知乎、掘金、小红书、B 站专栏等只做研究，不作为第一批承诺。

判断标准：

- 是否有稳定官方 API。
- 是否允许本地用户自带凭证。
- 是否能保留人工确认边界。
- 是否不会把维护成本推到不可控。

## v1.0: 产品化和商业化

目标：在核心流程真实稳定后，探索可持续商业模式。

> 商业化边界已单独收口到 [docs/SPONSORSHIP_ZH.md](docs/SPONSORSHIP_ZH.md) 中文 / [docs/SPONSORSHIP.md](docs/SPONSORSHIP.md) English。核心结论：公益核心 + 可选赞助，MIT 与免费核心不变；赞助非对价，不换功能、优先权或服务承诺。**下面全是方向草案，不是承诺、不是路线图、不是倒计时**；任何一项真正启动前，先在 issue 公开「收费什么、免费什么、边界怎么保证」，并把结论写回该文档。

可行方向（草案，均未承诺）：

- 开源核心：CLI、本地渲染、基础微信草稿推送继续免费。
- 可选付费层：高级主题、封面模板、批量发布、多账号管理、平台插件。
- 模板市场：公众号排版主题、封面风格、文章结构模板。
- 工作室版：多账号、发布审核、协作记录、团队配置。
- 服务收入：为自媒体团队配置 Obsidian + MoonPub + 博客 + 公众号工作流（按配置工时收费，不卖代发）。

不做（硬边界，不因商业化讨论松动）：

- 云端托管 AppSecret / 凭证。
- 云端代发公众号文章、替用户运营账号。
- 以绕过平台审核、扫码、风控或自动最终发表作为卖点。
- 把已经进入免费核心的能力改成收费点。
- 把赞助包装成会员等级、积分或特权体系。

## 当前下一步

1. 补齐 v0.4.2 release gate：真实微信截图 / 录屏、首次体验证据、release smoke。
2. 把回归发现的问题收敛到 v0.4.2，但不新增平台或自动最终发表。
3. 按 `docs/PLUGIN_ARCHITECTURE_ZH.md` 拆出 v0.5 插件化核心的第一批内部接口。
4. 梳理 `obsidian-plugin/` 的安全边界、配置体验和正式发布清单。
5. 评估 `docs/WECHAT_ARCHIVE_WORKFLOW_ZH.md`：如果要做公众号归档，先做单篇公开 URL -> Inbox，不做自动历史抓取。
6. 继续评估是否把 `preflight` 接入 Obsidian 当前文章工作台，作为 `push` 前的显式发布质量门。
7. 参考 `docs/KHOJ_REFERENCE_ZH.md`，把 `search` / `ask` 只作为更后面的可选知识层研究；如启动，第一步必须只读、返回来源、不触发发布链路。
8. 参考 `docs/IDENTITY_SKILL_REFERENCE_ZH.md`，如果要重做官网、插件首页、本地 App 首屏或封面样张，先走 brief -> 参考图 -> 素材拆分 -> QA 台账的小闭环，不直接写页面。
9. 参考 `docs/IAN_HANDDRAWN_PPT_REFERENCE_ZH.md`，如果要做文章封面组、正文解释图或配图建议，先走内容语义 -> 视觉蓝图 -> 用户确认 -> 本地资产 -> contact sheet QA，不默认自动生图或直接推进发布。
10. 参考 `docs/ASTRBOT_README_REFERENCE_ZH.md`，如果继续打磨 README 首屏，优先做用户分层、支持矩阵、推荐入口和反馈路径，不提前包装未实现平台或生态市场。
11. 参考 `docs/HORIZON_REFERENCE_ZH.md`，如果增强 `radar` 或日报能力，先做只读候选、去重评分、来源索引和本地草稿，不默认联网抓取、邮件分发或推微信草稿。

如果当前讨论的重点不是“版本号往前推多少”，而是“项目现在到底该怎么定位、飞书路线是否拆分、先做什么后做什么”，请先看 [docs/PRODUCT_EVALUATION_ZH.md](docs/PRODUCT_EVALUATION_ZH.md)。它是基于当前代码和文档现状写的整体评估与阶段计划。
