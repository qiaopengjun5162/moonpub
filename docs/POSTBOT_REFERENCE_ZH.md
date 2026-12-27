# PostBot「内容同步助手」核对与 MoonPub 取舍

> 来源：Huahuazo（[@Huahuazo](https://x.com/Huahuazo)）分享的 X 帖：[原帖](https://x.com/Huahuazo/status/2137025929318727760)
> 项目仓库：[gitcoffee-os/postbot](https://github.com/gitcoffee-os/postbot) · SDK 仓库：`postbot-sdk` · CLI 仓库：`postbot-cli`
> 核对日期：2026-12-27（星标、许可证、README 与源码包入口均用 `gh api` 与仓库原文核对；本轮**未安装、未运行** PostBot，也未复制其源码/提示词/模板/资产）

## 1. 帖子说了什么，实测核对结果

帖子核心说法：PostBot 开源、支持多平台内容同步、不需要 AI API Key / Token。核对结果如下：

| 核对项 | 帖子/宣传说法 | 仓库实测（2026-12-27） |
| --- | --- | --- |
| 开源仓库 | 「开源」 | `gitcoffee-os/postbot`，GitHub 元数据标 **Apache-2.0**，但仓库实际 `LICENSE` 是**修改版 Apache-2.0「GitCoffee Open Source License」**（见 §2，限制多租户运营与前端标识，不可当作标准 Apache-2.0 直接搬） |
| 仓库热度与形态 | 多平台内容同步助手 | TypeScript + Plasmo 浏览器扩展；约 **1902 stars / 266 forks**；创建于 2025-05-30，最近推送 2026-12-26，默认分支 `main`，核对时 7 个 open issues |
| 版本口径 | README 标题「PostBot 内容同步助手 v1.5.0」 | `package.json` 的 `version` 是 **1.6.0**；README 同时警示当前为快速迭代开发版，稳定版看 `v1.1.20` 分支——版本号自述与包元数据不一致 |
| 内容类型 | 多平台内容同步 | README 列出文章/笔记/动态/图片/视频/音频，输入为 HTML / Markdown；国内平台覆盖微信、微博、头条、小红书、知乎、百家号、企鹅号、视频号、抖音、快手、B 站，并称可扩展 X / Facebook / Instagram / TikTok / YouTube / LinkedIn 等国际平台 |
| 核心发布是否要 AI Key | 「不需要 AI API Key / Token」 | README 写明社区版默认核心发布**不依赖 AI API Key/Token**，AI 与多引擎（Playwright / PageAgent / OpenClaw / Hermes Agent / DeepSeek Harness）为可选；仓库中仍引用云端点 `postbot.exmay.com` / `postbot-dev.exmay.com` 与 `/exmay/postbot/media/publish` 路径——「不需要 AI Key」不等于「完全离线、不连云端」 |
| 本地登录态与阅读器 | 本地复用浏览器登录状态、内置智能网页阅读器 | 仓库确实是浏览器扩展薄壳，发布动作通过扩展注入已登录页面完成（`chrome.scripting.executeScript`），阅读器依赖 `@mozilla/readability`；但核心实现不在本仓库，而在 `@gitcoffee-os/*` npm 包里（见 §3） |
| 生态 | 插件 / SDK / API / MCP / CLI / AI Skills | 仓库外确有 `postbot-sdk` 与 `postbot-cli` 仓库；本轮只核对主仓库与许可证，未逐一验证外部包质量与维护状态 |

## 2. 许可证与合规审计（为什么不能直接搬代码）

仓库 `LICENSE` 不是标准 Apache-2.0，而是 **GitCoffee Open Source License**（修改版 Apache-2.0 附加条款），版权行为 `Copyright (c) 2025 GitCoffee All Rights Reserved.`：

1. **§1a 多租户限制**：未经 PostBot 书面授权，不得使用其源码运营多租户环境（一个 tenant 对应一个 workspace）。MoonPub 是 MIT 许可的可分发 CLI，若复制其代码进仓，下游无法继承「标准 MIT 可商用分发」的简单预期。
2. **§1b 前端标识限制**：使用其前端时不得移除或修改 LOGO / 水印 / 作者 / 版权信息（不涉及前端的使用不适用）。
3. **§2 贡献者授权**：贡献者同意生产者可酌情收紧或放宽开源协议，且贡献代码可用于商业目的（含云业务运营）。这给下游二次集成带来额外不确定性。
4. **结论**：**不能把 PostBot 的 TS/JS 源码、提示词、模板、品牌资产复制进 MoonPub**。本轮只吸收不依赖其表达的高层产品思想，用 Rust 独立实现；参考文档记录出处与边界，不产生衍生代码。

## 3. 仓库架构核对（只读参考，不复制）

- **外壳**：仓库本身是 Plasmo 浏览器扩展薄壳，核心逻辑通过 `@gitcoffee-os/*` npm 包分发，例如 `postbot-media`、`postbot-content-reader`、`postbot-content-transform`、`postbot-publisher-cn` / `postbot-publisher-it` / `postbot-publisher-industry`、`postbot-ai-adapter`、`postbot-publish-engine`。
- **智能阅读器**：`src/media/reader/index.ts` 克隆页面文档（先移除扩展自己的 `postbot-container`），交给 `@mozilla/readability`（v0.6.0）解析；若用户在页面上有选区，优先用选区内容覆盖；解析不到时用默认阅读器兜底。`default.reader.ts` 按顺序查找 `article`、`[role="main"]`、`.post-content`、`.article-content`、`.entry-content`、`.content`、`.post`、`.article`、`main`、`#content`、`#main-content`、`.main-content` 里文本最多的元素，最后退回 `document.body`。
- **发布器分发**：publisher entries 按 `article` / `moment` / `video` / `audio` 分类，等标签页完成后通过 `chrome.scripting.executeScript` 执行对应平台的发布脚本，注入 AI 选择器重定向 shim，并记录自动发布终态；平台元数据包含 `platformName` / `code` / `site` / `homepage` / `mediaInfoUrl` / `faviconUrl` / `icon` / `tags` / `sort` / `status`。
- **图片处理**：`image.handler.ts` 复用 `getDocument/getImgElements/handleContentImage` 收集内容图片。以上均为对公开仓库结构的阅读记录，MoonPub 未复制其中任何实现。

## 4. 与 MoonPub 现状对照

| 能力层 | PostBot 做法 | MoonPub 现状 | 本轮取舍 |
| --- | --- | --- | --- |
| 本地复用浏览器登录态 | 浏览器扩展直接注入已登录页面，避免云端存账号 | 已有独立 Chrome profile、CDP 自动化与各平台 `--execute` 车道；公众号/小红书/视频号/抖音等按平台分别登录与确认 | 不引入浏览器扩展分发；继续坚持本地配置与显式确认 |
| 一次编辑多平台适配分发 | 平台自动适配与一键同步发布 | `channels-*` / `xhs-*` / `douyin-*` / `bili` / `youtube` 等各自离线合规包与预演，最后一下由用户确认 | 不搬「一键自动发布」；保留发布前人工确认与 AI/合规门禁 |
| 内置智能网页阅读器 | Readability + 选区覆盖 + 默认选择器兜底，提取网页正文 | `fetch` 原来只支持微信（Chrome headless）；`extract` 面向视频/音频/字幕等公开素材，普通网页文章提取是缺口 | **本轮落地**：给 `fetch <url>` 补普通公开 http/https 网页的离线正文提取 |
| 素材库 / 云端发布引擎 | 云端媒体库与发布路径、多引擎 Agent | 本地优先、无云端素材托管；无浏览器扩展发布引擎 | 明确不引入 |

## 5. 本轮落地：`moonpub fetch <url>` 的公开网页阅读器

为吸收「智能网页阅读器」这一最小且与 MoonPub 架构相容的切片，本轮独立实现 `src/web_reader.rs` 并扩展 `src/fetch.rs`（clean-room Rust，未使用 `@mozilla/readability` 源码，也未新增依赖）：

- **入口与分类**：`url_util::normalize_http_url` 只接受 http/https，裸域名或 `host:port` 补 `https://`，显式拒绝 `mailto:` / `tel:` / `javascript:` / `ftp:` / `data:` 等非 HTTP scheme；微信仍走 Chrome headless，X/Twitter 仍返回需要 JavaScript 的明确错误，其余公开网页走 Web 分支。
- **请求边界**：通过 `http_client::fetch_with_ua` 复用统一超时与代理策略，发送固定 UA 与 `Accept-Language`，**不带 Cookie、不登录、不执行 JS、不绕付费墙/验证码/反爬**；沿用 8 MiB 响应体上限，截断时直接报错，不基于残缺 HTML 抽取正文；非 UTF-8 与明显非 HTML 响应直接报错。
- **离线解析**：自有轻量 tokenizer + DOM 树（限制嵌套深度与节点数，容忍未闭合/错位标签），跳过 `script` / `style` / `noscript` / `template` / `nav` / `header` / `footer` / `aside` / `form` 等噪音节点与 `hidden` / `aria-hidden` / `display:none` / 常见噪声 class/id；解析 `og:title` / `twitter:title`、`<title>`、`<h1>` 与 `author` / `article:author` / `rel="author"`；按文本长度、链接密度、段落数、标点与语义 class 给候选容器打分，选中后渲染成段落文本（`<br>` 换行、`<li>` 输出带连字符的列表项），解码常见命名与数字实体，并去掉与标题重复的首段。
- **明确不做**：不提取图片/视频/音频，不做浏览器渲染，不登录抓取，不绕访问控制；JS 渲染的单页应用、需要登录或付费墙后的页面会如实失败并提示可能原因；多文章首页/列表页的启发式选主可能只选到其中一块。保持 `fetch` 的既有输出格式 `title / author / body`，微信路径与 CLI 参数不变。

## 6. 未搬清单与后续候选

- **不搬**：PostBot 的 TS/Plasmo 扩展代码、发布器脚本、AI 选择器 shim、模板/提示词、云端点接入，以及「打开已登录浏览器自动完成各平台发布」的扩展分发方式。
- **后续候选（需单独评估与让用户确认）**：
  1. 阅读器与 `extract` / `draft-from-inbox` 衔接（把抓到的正文写成待编辑草稿），本轮不做落盘写入；
  2. 选区/本地 HTML 文件读取（用户手动保存的页面或无网络页面），本轮只处理已返回的公开 HTML；
  3. 多文章列表页的主文章选择启发式改进，需更多真实页面样本与独立测试。
