# MoonPub

![Build](https://github.com/qiaopengjun5162/moonpub/actions/workflows/build.yml/badge.svg)
![Release](https://img.shields.io/github/v/release/qiaopengjun5162/moonpub?label=release)
![Rust Version](https://img.shields.io/badge/rust-%3E%3D1.88-blue)
![License](https://img.shields.io/badge/license-MIT-green)

**本地优先的多平台发布工作台：写一次，发到每个你自己的渠道。**

一个跑在你自己机器上的 Rust 二进制，把 Markdown、飞书秒记、照片组或视频，变成可以发布到微信公众号、小红书、视频号、抖音、快手、B 站、YouTube、X（推特）和 Zola 博客的成品——封面、卡片、合规包、回执都在本地完成。它不会替你按下发表：最后那一下仍由你点。

**为 Agent 时代而建，面向技术用户与严肃创作者。** AI 可以起草和排版，但发布仍需要
确定性的控制平面：写操作前 dry-run 预演、逐平台合规包与 AI 内容标识闸门、可审计的
回执、稳定的错误契约，以及 Agent 可安全调用的 MCP / JSON 接口。验证闸门可以失败——
这正是它的价值。MoonPub 就是这个控制平面，本地优先。

## MoonPub 是什么（以及不是什么）

MoonPub 是一个**本地优先的多平台发布工作台**——不是托管 SaaS，也不是另一个内容平台。草稿、配置、Cookie 和 token 全部留在你的机器上：没有服务器、没有账号、不上传。

- **不是「自媒体平台」**：那是内容最终到达的地方（公众号、小红书、抖音……）。MoonPub 在它们的上游，站在你自己这一侧、发布按钮之前。
- **不是无人值守发文机器人**：写操作默认预演；浏览器自动化在你显式选择之前停在最终发布按钮前，最后一下由你点。
- **是工作台**：一条内容流水线——输入 → 草稿 → 排版（主题、封面、卡片图、各平台合规包）→ 发布或交付 → 回执——用一套发布协议、一份错误契约和一份给插件/脚本/Agent 的 JSON 接口，在各平台之间共用。

当前支持的目的地（各有已写入文档的风险等级，见 [docs/COMMANDS_ZH.md](docs/COMMANDS_ZH.md)）：

| 目的地 | MoonPub 做什么 |
| --- | --- |
| 微信公众号 | 渲染、封面、API 推草稿、浏览器辅助后台设置（原创/赞赏/留言/创作来源）、手机预览发送、图片消息 |
| 小红书 | 卡片拆分 + `--png` 截图、离线合规包、`--probe` DOM 检查、显式 `--execute` 发布、只读账号诊断与关键词建议 |
| 视频号 | 离线上传包/图片消息包、登录体检、`--probe` / 离线计划 / 显式 `--execute` 发布 |
| 抖音 | 离线图文合规包；`douyin-publish --probe` / `--execute` 填表并停在发表前（浏览器默认无头，首次扫码/观察加 `--headed`） |
| 快手 | 离线合规包（剥离 EXIF/GPS、SHA-256 清单）；`kuaishou-publish --probe` / `--execute` 填表并停在发表前（默认无头，首次扫码/观察加 `--headed`；不传时自动加音乐与按内容匹配热点；图文链路已 2026-12-16 真机校准；视频链路选择器仍来自第三方开源实现，首次先 `--probe`） |
| B 站 | 搜索 / 热门 / 视频详情 / UP 主数据；`bili submit` 与 `bili images` 默认预演 |
| YouTube | 有 OAuth 凭据时走官方 Data API v3；否则走 Studio 上传自动化——默认预演 |
| X（推特） | 在独立 Chrome profile 里通过 x.com 发帖框发文字 + 最多 4 张图或 1 个视频（`twitter-publish`）；默认预演 / `--probe` / `--execute`；浏览器默认无头，首次登录/观察加 `--headed` |
| Zola 博客 | 本地文件导出 |

还有这些也在盒子里：飞书秒记、照片组与视频的素材摄入；`radar` / `wiki` / `fetch` 用于选题与调研；可选的 AI 写作命令（`write` / `expand` / `polish` / `humanize`）；Obsidian 插件与 MCP server；31 套正文主题、22 套封面风格与 20 种 Block 模板。

## 先看效果（30 秒，不需要公众号账号）

```bash
moonpub init --yes
moonpub new "我为什么开始每天读书"
moonpub status      # 照抄它打印出来的路径
moonpub render Articles/drafts/我为什么开始每天读书.md
moonpub preview Articles/drafts/我为什么开始每天读书.md
```

`preview` 会在浏览器里打开排好版的文章。这几条只读写本地文件，不调用微信 API，
也不发布任何内容。还没装？先看下一节 [安装](#安装)，一条命令的事。

## 安装

**从源码安装（始终可用，无需单独下载）：**

```bash
cargo install --git https://github.com/qiaopengjun5162/moonpub
```

**预编译二进制：** 从 [Releases](https://github.com/qiaopengjun5162/moonpub/releases) 页面下载最新的 `moonpub-<平台>` 压缩包（macOS / Linux / Windows），解压后把 `moonpub` 放到 `PATH` 里：

```bash
# 例：macOS Apple Silicon
curl -L https://github.com/qiaopengjun5162/moonpub/releases/latest/download/moonpub-macos-arm64.tar.gz | tar xz
sudo mv moonpub /usr/local/bin/
```

macOS Intel 换 `moonpub-macos-amd64.tar.gz`；Linux 换 `moonpub-linux-*.tar.gz`；Windows 从 [Releases](https://github.com/qiaopengjun5162/moonpub/releases) 下载 zip 并把 `moonpub.exe` 加进 PATH。

归档同时包含 `moonpub-guard`（命令护栏 / 脱敏）与 `moonpub-mcp`（MCP server，见 [mcp/README.md](mcp/README.md)）；只用 `moonpub` 时不必额外配置。

## 工作流程

```mermaid
flowchart LR
    A[Markdown / 飞书秒记 / 照片 / 视频] --> B[草稿与素材摄入]
    B --> C[渲染、封面、卡片、合规包]
    C --> D[本地预览与预演]
    D --> E{要发到哪个目的地?}
    E -->|公众号凭证| F[推微信草稿]
    E -->|其它平台| G[合规包 / 预演计划 / 显式执行]
    F --> H[后台辅助配置 / 手机预览]
    G --> H
    H --> I[用户确认发表]
```

## 然后发布（可选）

在跑发布命令前，先按这几个前置打算一下，能省掉大多数「第一次发不出去」的坑：

- **凭证**：`ship` 默认用 `WECHAT_APPID` + `WECHAT_SECRET` 走微信官方 API。这两个值从公众号后台「开发 → 基本配置」拿。
- **IP 白名单**：默认模式下，调用 API 的机器公网 IP 必须在公众号后台的 IP 白名单里，否则报 `40164 invalid ip`。出口 IP 不固定（家用宽带、代理、流量都算）时，别急着反复加白名单，改用下面的 cookie 会话模式更省事。
- **扫码登录**：`ship` 推完草稿会做后台辅助配置并发送手机预览，需要本机有 Chrome 且先扫码登录一次（`moonpub login`，登录态通常几天到几周有效）。
- **接收人**：手机预览要发给哪个微信号，用 `--to <wxid>`、`WECHAT_PREVIEW_TO` 或首次运行后自动记住的 `.moonpub/preview_to`。不想先配也没关系，预览步骤会提示一次并跳过，不影响草稿。

配置好凭证并推送到公众号草稿：

```bash
export WECHAT_APPID=wx***
export WECHAT_SECRET=你的secret
moonpub ship Articles/drafts/我为什么开始每天读书.md --style literary
```

`ship` 会完成：封面 → 渲染 → 推微信草稿 → 后台辅助配置 → 发送手机预览。最终发表仍需你在微信后台点确认。

不想碰 IP 白名单时，把认证方式切成 cookie 会话模式（复用 `moonpub login` 的浏览器会话，不走 `api.weixin.qq.com`，因此不查白名单）：

```toml
[wechat]
auth_method = "cookie"   # appsecret（默认，需 IP 白名单）| cookie（浏览器会话，绕开白名单）
```

```bash
moonpub login
moonpub push Articles/drafts/我为什么开始每天读书.md --render   # cookie 模式下不需要 WECHAT_SECRET
```

cookie 会话会过期，报 `session not ready` 时重新 `moonpub login` 即可。完整说明见下方「绕开 IP 白名单：cookie 会话模式」。

## 项目状态

MoonPub 当前处于 **Beta / 技术用户可试用** 阶段。

如果你能配置微信公众号 AppID / AppSecret，并愿意在发布前检查草稿，它已经可以用于真实工作流。没有微信凭证时，也可以先跑本地渲染和预览路径，确认排版、Block 模板和封面效果。

最新的公开 release 见 [Releases](https://github.com/qiaopengjun5162/moonpub/releases) 页面：GitHub 已完成五个平台打包和归档 smoke，本机也已从 Releases 下载 macOS ARM64 资产、校验 SHA-256 并跑通无凭证 smoke。

Windows 用户现在也可以先试用：PR CI 已验证源码构建的 Windows 二进制可跑通无凭证路径，release workflow 也会在发布前自动验证打包后的 zip；如果你想在自己的 Windows 机器上额外复核，再按 [docs/WINDOWS_SMOKE_CHECKLIST_ZH.md](docs/WINDOWS_SMOKE_CHECKLIST_ZH.md) 跑一次本地 smoke。

MoonPub 不是无人值守发布机器人，也不是群控工具。稳定核心是本地渲染、各平台离线合规包/预演计划与微信官方 API 草稿推送；浏览器自动化是辅助驾驶，用来减少各平台后台里的重复点击，最终发布仍由用户自己确认。除微信外，小红书、视频号、抖音、快手、B 站、YouTube、X（推特）与 Zola 导出也已接入，具体能力与风险等级见 [docs/COMMANDS_ZH.md](docs/COMMANDS_ZH.md)。

## 你是哪类用户

如果你现在还没耐心先看完整 README，可以先按自己属于哪一类用户来选路径：

### 1. 你已经有 Markdown 文章

走这条：

- `已有 Markdown 文章 → 本地预览 → 微信草稿`

适合你，如果你已经在 Obsidian / Markdown 里写好了文章，只是想把它排版后推进到公众号草稿。

### 2. 你现在只有飞书秒记 / 语音转写素材

走这条：

- `飞书秒记 → 草稿 → 预览 → 微信草稿`

适合你，如果你现在拿到的还不是文章，而是一段原始素材，想先整理成草稿，再决定是否继续发布。

### 3. 你主要在 Obsidian 里操作，不想先打开终端

走这条：

- `Obsidian 插件入口 → 预览文章 / 一键发布`

适合你，如果你想直接在 Obsidian 里调用本地 `moonpub`，少切一次终端。

### 4. 你现在主要想整理一组生活照片

走这条：

- `照片素材 → 草稿 → 预览 → 微信草稿`

适合你，如果你想先把一组照片沉淀成草稿，而不是继续散落在相册里。

这四类路径的正式说明分别在：

- [docs/USER_ONBOARDING_ZH.md](docs/USER_ONBOARDING_ZH.md) 中文 / [docs/USER_ONBOARDING.md](docs/USER_ONBOARDING.md) English
- [docs/RECOMMENDED_WORKFLOWS_ZH.md](docs/RECOMMENDED_WORKFLOWS_ZH.md) 中文 / [docs/RECOMMENDED_WORKFLOWS.md](docs/RECOMMENDED_WORKFLOWS.md) English
- [docs/FIRST_RUN_WALKTHROUGH_ZH.md](docs/FIRST_RUN_WALKTHROUGH_ZH.md) 中文 / [docs/FIRST_RUN_WALKTHROUGH.md](docs/FIRST_RUN_WALKTHROUGH.md) English
- [docs/PRODUCT_WRAP_ZH.md](docs/PRODUCT_WRAP_ZH.md) 中文 / [docs/PRODUCT_WRAP.md](docs/PRODUCT_WRAP.md) English
- [docs/SPONSORSHIP_ZH.md](docs/SPONSORSHIP_ZH.md) 中文 / [docs/SPONSORSHIP.md](docs/SPONSORSHIP.md) English — 公益核心、可选赞助与不跨越的边界
- [docs/EXECUTION_PLAN_ZH.md](docs/EXECUTION_PLAN_ZH.md) 中文 / [docs/EXECUTION_PLAN.md](docs/EXECUTION_PLAN.md) English
- [docs/KNOWN_LIMITS_ZH.md](docs/KNOWN_LIMITS_ZH.md) 中文 / [docs/KNOWN_LIMITS.md](docs/KNOWN_LIMITS.md) English
- [docs/PLATFORM_RULES_ZH.md](docs/PLATFORM_RULES_ZH.md) 各平台发布规则、限制、合规与真实发布台账
- [docs/PLATFORM_ADAPTER_CONFORMANCE_ZH.md](docs/PLATFORM_ADAPTER_CONFORMANCE_ZH.md) 平台适配统一接口（南向接口）、自测用例集与一致性分级
- [docs/PLATFORM_ADAPTER_REGISTRY_ZH.md](docs/PLATFORM_ADAPTER_REGISTRY_ZH.md) 存量平台适配器描述符与 L0-L3 暂定定级，机器可读版见 [docs/platform-adapters.json](docs/platform-adapters.json)
- [docs/PLATFORM_PROBE_REPORT_ZH.md](docs/PLATFORM_PROBE_REPORT_ZH.md) SB-PROBE 真机分类报告规范（X / YouTube 由 L0 升 L1 的分类枚举、报告形状与判据），机器可读版见 [docs/platform-probe-report.schema.json](docs/platform-probe-report.schema.json)
- [docs/RELEASE_PREP_ZH.md](docs/RELEASE_PREP_ZH.md) 下一版发版准备：0.4.78 之后范围、发版前检查、真机复测状态与诚实边界
- [docs/AGENT_PROTOCOL_ZH.md](docs/AGENT_PROTOCOL_ZH.md) 中文 / [docs/AGENT_PROTOCOL.md](docs/AGENT_PROTOCOL.md) English
- [docs/SKILL_DEPLOYMENT_ZH.md](docs/SKILL_DEPLOYMENT_ZH.md) 仓库内 Skill 清单、部署目标、预演与回滚
- [obsidian-plugin/README.md](obsidian-plugin/README.md)

当前限制：

- `push` / `ship` 会触达微信 API，`login` / `configure` 会打开或控制 Chrome。
- 浏览器自动化依赖微信后台实时页面，微信改 DOM 或文案时，部分配置步骤可能软失败。
- 浏览器自动化不绕过扫码、验证码、平台审核、账号权限或最终人工确认。
- Homebrew tap 尚未发布，当前推荐使用 release 二进制或 Cargo 安装。
- `write` / `expand` / `polish` / `ship --ai` 是可选 AI 功能（支持配置 DeepSeek、OpenAI 等 provider）；核心渲染和推送流程不依赖 AI。

```bash
moonpub render article.md
moonpub preview article.md
moonpub ship article.md --style literary
moonpub twitter-publish tweet.txt-cover.png --text-file tweet.txt  # X 预演：校验 280 加权与媒体规则，不开浏览器
moonpub twitter-publish tweet.txt-cover.png --text-file tweet.txt --probe    # 只读抓 X 发帖框页面结构
moonpub twitter-publish tweet.txt-cover.png --text-file tweet.txt --execute  # 在独立 profile 里发一条推文（默认无头；首次登录/观察加 --headed）
```

## v0.4.1 演示效果

下面两张图来自 v0.4.1 release 二进制生成的本地演示素材，没有读取或触达真实微信凭证。

![MoonPub 本地文章预览](docs/assets/launch/01-preview.png)

![MoonPub literary 风格封面](docs/assets/launch/02-cover.png)

## 快速开始

上手指南按需取用：

- 10 分钟上手（安装、初始化、三条路径、插件、命令速查）：[docs/USER_ONBOARDING_ZH.md](docs/USER_ONBOARDING_ZH.md)
- 最短首次体验路径（插件首页 → 飞书 / 照片 / 当前文章）：[docs/FIRST_RUN_WALKTHROUGH_ZH.md](docs/FIRST_RUN_WALKTHROUGH_ZH.md) 中文 / [docs/FIRST_RUN_WALKTHROUGH.md](docs/FIRST_RUN_WALKTHROUGH.md) English
- 命令详细说明：[docs/USER_GUIDE.md](docs/USER_GUIDE.md)；三条工作流：[docs/RECOMMENDED_WORKFLOWS_ZH.md](docs/RECOMMENDED_WORKFLOWS_ZH.md)
- 全部命令参考（含 JSON 契约与排障）：[docs/COMMANDS_ZH.md](docs/COMMANDS_ZH.md)
- 路径验证程度与证据：[docs/FIRST_RUN_AUDIT_ZH.md](docs/FIRST_RUN_AUDIT_ZH.md)、[docs/FIRST_RUN_EVIDENCE_CHECKLIST_ZH.md](docs/FIRST_RUN_EVIDENCE_CHECKLIST_ZH.md)，或跑 `moonpub evidence-status`
- 发布验证记录：[docs/RELEASE_GATE_v0.4.2_ZH.md](docs/RELEASE_GATE_v0.4.2_ZH.md)，或跑 `moonpub release-check`
- Obsidian 插件首页与工作台：[obsidian-plugin/README.md](obsidian-plugin/README.md)（需要支持 `moonpub --json doctor` 的 v0.4.2+ CLI）
- 项目介绍稿与选题：[docs/MOONPUB_INTRO_ARTICLE_ZH.md](docs/MOONPUB_INTRO_ARTICLE_ZH.md)、[docs/CONTENT_SERIES_ZH.md](docs/CONTENT_SERIES_ZH.md)；排障经验：[docs/ENGINEERING_LESSONS_ZH.md](docs/ENGINEERING_LESSONS_ZH.md)

`moonpub wechat-checklist` 是本地只读的公众号内容复盘清单（定位、选题、标题、完读、红线），不触发微信 API、不打开 Chrome、不调用 AI。

如果你不确定本地环境是否已经能开始，先跑：

```bash
moonpub doctor
moonpub --json doctor
```

`doctor` 只做本地可用性诊断，不触达微信 API，也不会打开 Chrome；它还会打印 8 个微信命令的通道矩阵和本地白名单诊断（状态路径 `.moonpub/wechat-whitelist-state.json`）。

### 不需要微信凭证：先本地体验

```bash
moonpub init                         # 创建 moonpub.toml
moonpub new "我的第一篇文章"          # 创建文章（带 frontmatter 模板）
moonpub new "图文教程示例" --template tutorial  # 教程骨架：步骤 + 预期结果 + 排错表
moonpub render Articles/drafts/我的第一篇文章.md
moonpub preview Articles/drafts/我的第一篇文章.md
moonpub cover Articles/drafts/我的第一篇文章.md --style literary
```

如果全局 `[footer]` 默认是极简结尾，但某一篇项目介绍、活动或社群文章需要完整社群结尾，可以在该文章 frontmatter 显式覆盖：

```yaml
footer_variant: community
footer_qrcode: Context/assets/qrcode-group.png
footer_qrcode_note: "请先关注我的微信公众号，再长按下方二维码入群。\n若二维码过期，请在公众号后台回复 加群 获取最新二维码。"
```

`footer_qrcode` 按 Articles 根目录解析。只引用本地真实二维码，仓库占位图不能用于真实社群结尾；`footer_qrcode_note` 可单篇覆盖二维码上方说明文字，双引号里的 `\n` 会渲染成换行。未声明覆盖的文章继续使用全局 footer 配置。

如果标题里有空格，文件名会把空格转成 `-`；后续命令以 `moonpub new` 打印出的路径为准。

### 需要微信凭证：推送到草稿

```bash
export WECHAT_APPID=wx***
export WECHAT_SECRET=your_secret
moonpub login
moonpub push Articles/drafts/我的第一篇文章.md --render
```

或者一键发布：

```bash
moonpub ship Articles/drafts/我的第一篇文章.md --style literary
```

### 只发一张图：公众号「贴图」

微信把纯图片消息叫「贴图」（newspic）：正文是纯文本，最多 20 张图，首张自动当封面。
不需要写文章，直接把图片发到草稿箱并预览到手机：

```bash
moonpub wechat-image 图片.jpg --title 周末随手拍 --text 走上山顶，风很大
```

发表前先离线预演（不换 token、不建草稿、不联网，只跑标题/图片/
广告法高危词/AI 标识校验并输出回执与计划；AI 生成图加 `--ai`）：

```bash
moonpub wechat-image 图片.jpg --title 周末随手拍 --ai --dry-run
```

默认**只建草稿 + 发手机预览，不群发**；确认样式后再决定发布。接收人取自 `--to`、
`WECHAT_PREVIEW_TO` 或 `.moonpub/preview_to`。要真正群发（需认证号）才显式加 `--publish`：

```bash
moonpub wechat-image 图片.jpg --title 周末随手拍 --publish
```

此命令默认走 appsecret 通道（需要 `WECHAT_APPID` + `WECHAT_SECRET` 与 IP 白名单），
和 cookie 模式的文章推送不同。cookie 模式目前（Phase 1/2）还没有贴图实现：当
`[wechat].auth_method = "cookie"` 或 `WECHAT_AUTH_METHOD=cookie` 时，`wechat-image`
会在调用 `/cgi-bin/token` 之前明确报 `cookie_auth_unsupported`（退出码 78、零请求、不静默
回落到 appsecret），并给出替代路径 `moonpub test-yulan --tupian --title <title>` 与
`moonpub publish-tupian --title <title>`。

### 绕开 IP 白名单：cookie 会话模式

默认 `push` 用 `WECHAT_SECRET` 换 `access_token`，而微信要求调用 IP 在公众号后台的
**IP 白名单**里（否则报 `40164 invalid ip ... not in whitelist`）。如果你的出口 IP
经常变化、或你就是不想碰白名单，可以改用 **cookie 会话模式**：

```toml
[wechat]
auth_method = "cookie"   # appsecret（默认，需配 IP 白名单）| cookie（浏览器会话，绕开白名单）
```

原理：复用 `moonpub login` 保存的浏览器会话（`~/.config/moonpub/session.json`），
从登录后的后台 URL 取出网页 `token`，再用这套 cookie 调 `mp.weixin.qq.com` 的草稿接口——
**完全不走 `api.weixin.qq.com`，因此不查 IP 白名单**，在任何网络下都能推。

使用前先确保登录态有效：

```bash
moonpub login          # 扫码一次，保存会话
moonpub push Articles/ready/我的文章.md --render
```

> ⚠️ cookie 会话会过期（通常几天到几周）。一旦推送报
> `WeChat cookie session not ready ... 请先 moonpub login 重新扫码`，重新 `moonpub login` 即可。
> cookie 模式下 `push` 不再需要 `WECHAT_SECRET`。

### IP 白名单故障自愈与本地状态

默认 appsecret 通道遇到微信 `40164 invalid ip` 时，MoonPub 不再把它混进通用 `push_failed`：错误独立成 `wechat_ip_whitelist_blocked`（退出码 78、`retryable=false`）。`error/v1` 只在这种情况下追加 `errcode`、`current_ip`、`channel`、`configured_auth_method`、`retryable`、`drift_detected`、`suggested_actions[]`（顺序固定为 `stabilize_egress` → `add_to_whitelist` → `rerun_command` → `switch_channel`，按需出现），`next_step` 是安全重建后的原命令，否则回落到 `moonpub doctor`。`current_ip` 只来自本次微信错误文本，不会用本机探测或 `expected_egress_ip` 冒充。

**40164 永不自动重试。** 只有在交互终端（stdin 和 stdout 都是 TTY）且不带 `--json`、失败发生在产生副作用之前的阶段（如 token 阶段）时，才会提示一次：`y` 对同一个操作最多重试一次（第二次 40164 不再提示）；`m` 只记录「我已加白」到 `user_marked_added_at`，不解除阻塞也不重试；`n` / 回车 / EOF 视为否。非 TTY 与 `--json` 不提示、不等待、不重试。

你可以在 `.env` 或 `moonpub.toml` 的 `[wechat]` 里配置两个白名单诊断设置（环境变量 `WECHAT_EXPECTED_EGRESS_IP` / `WECHAT_WHITELIST_POLICY` 优先）：

- `expected_egress_ip`：期望的稳定公网出口 IP 字面量（IPv4/IPv6），只用来判断出口是否漂移，不会当作 `current_ip`；
- `whitelist_policy`：`guide`（默认，只给手工引导）或 `browser_assist`（仅表示允许后续阶段的辅助入口，不会自动启动浏览器）。

非法取值会以 `invalid_config`（退出码 78）直接报错并点名 key。

`moonpub doctor` 与 `moonpub wechat-health` 都会追加同一份本地诊断：8 个微信命令的通道矩阵（`configured_auth_method` / 可选 `env_override` / `resolved_channel` / `cookie_supported`）与当前白名单状态。两者默认只读本地文件，不调微信 API、不打开浏览器；`wechat-health --headed` 才走既有的浏览器会话探测。

本地状态落在 `.moonpub/wechat-whitelist-state.json`，浏览器辅助回执落在 `.moonpub/wechat-whitelist-receipts.jsonl`（最多保留最近 50 条）。Phase 1 不新增 `wechat-whitelist` 命令；要清空白名单诊断，直接删除 `.moonpub/wechat-whitelist-state.json`，保留回执 `.moonpub/wechat-whitelist-receipts.jsonl` 即可，下次 `doctor` 会回到无观测状态。这两个文件都只影响本地状态/审计，不影响远端账号与白名单。

## 配置

```bash
moonpub init    # 创建默认 moonpub.toml
```

```toml
[articles]
root = "/path/to/ObsidianMain"

[wechat]
appid = "wx..."
author = "寻月隐君"
theme = "geek"                 # default | warm | dark | geek | geek-black | blueprint | ai-lab | paper | magazine | notebook | classic | forest | sunset | ocean | mono | editorial | zen | newsletter | academic | cyber | letter | mist | gallery | moonlit | porcelain | fieldnote | monokai | dracula | nord | one-dark | gruvbox
account_type = "personal"      # personal | verified | service | wecom
auto_publish = false            # 推荐保持 false，最终发布由人工确认
thumb_media_id = ""             # 默认封面图 media_id（ship 会自动上传刷新）
qrcode = "Context/assets/qrcode.png"
# 仓库里的 Context/assets/qrcode.png 是不可扫码占位图。
# 真实二维码请放在本地未跟踪路径后再配置，或把 qrcode 留空隐藏社群二维码区。

[footer]
enabled = true
variant = "community" # community | minimal
title = "加入「我的社群」"
description = "欢迎每一位对技术保持热爱与好奇心的朋友。"
rules = "· 亮出身份，以诚会友\n· 专注技术，言之有物\n· 君子之交，和而不同\n· 广告勿扰，保持纯粹"
qrcode = "Context/assets/qrcode.png"
qrcode_note = "请先关注我的微信公众号，再长按下方二维码入群。\n若二维码过期，请在公众号后台回复 加群 获取最新二维码。"
follow_image = ""
follow_text = "点个「赞」让我知道你喜欢，点个「推荐」让更多人看到。"
divider = "— · —"

# variant = "minimal" 时只保留 follow_image / follow_text。
# qrcode 留空时只跳过二维码图片；社群标题、介绍、规则和入群提示仍可显示。

[blog]
kind = "zola"
root = "/path/to/blog"
# category = "随笔"   # 可选；导出到博客时写进分类，不填就不写分类

[template]
name = "寻月阁标准结尾" # 可选；供 moonpub configure moban / ship 自动插入

[ai]
provider = "deepseek"      # deepseek | openai
model = "deepseek-chat"    # 可选，默认按 provider 推荐模型
# api_key = "sk-..."       # 可选；更推荐用 DEEPSEEK_API_KEY / OPENAI_API_KEY
```

**优先级:** 环境变量 > .env 文件 > moonpub.toml

## 一键发布 (ship)

`ship` 命令把文章推进到“微信后台可人工确认发布”的状态：

```bash
moonpub ship article.md --style literary
```

流程：封面截图 → 渲染 HTML → API 推送草稿 → 浏览器自动化配置 → 发送手机预览 → 导出博客 → 人工检查并发布

`ship` 现在会自动调用 `configure`，完成原创声明、赞赏、留言、创作来源、模板插入等后台配置，并默认发送手机预览。你跑一个命令，文章就到了手机上。

```bash
moonpub configure                    # 配置后台设置，并默认发送手机预览
moonpub configure yulan             # 同上（显式指定 preview 步骤）
moonpub test-yulan --to <你的微信号> # 单独发送后台预览
```

第一次让 `configure` 发送手机预览时，需要告诉 MoonPub 发给谁（`--to <你的微信号>`、`WECHAT_PREVIEW_TO` 环境变量，或之前保存的 `.moonpub/preview_to`）。成功一次后自动记住，以后 `configure` / `test-yulan` 不再需要输入。如果没有配置接收人，预览发送步骤会提示一次并跳过，configure 的其它步骤仍继续完成。

支持 22 种封面 style，完整清单和适用场景跑 `moonpub layout-recipes` 或 `moonpub help cover`。其中 `editorial` / `swiss` / `swiss-dark` / `aurora` / `riso` / `noir` / `bauhaus` 是**内容驱动、少文字**的封面（分类小标 + 大标题 + 小作者，配色构图由标题和摘要确定性推导，同一篇永远同一张）；`ai-art` 走 OpenAI 图片生成，需要 `[ai] provider = "openai"` 和 `OPENAI_API_KEY`；其余为固定版式风格。

首版验收清单见 [docs/RELEASE_CHECKLIST.md](docs/RELEASE_CHECKLIST.md)；产品定位见 [docs/PRODUCT_WRAP_ZH.md](docs/PRODUCT_WRAP_ZH.md)；长期路线见 [ROADMAP.md](ROADMAP.md)。更多文档入口集中在文末「参考资料」。

## 浏览器自动化 (CDP)

API 推送后，MoonPub 通过 Chrome DevTools Protocol 辅助完成微信草稿的重复配置：原创声明、赞赏、留言、创作来源、可选的模板插入，并默认发送手机预览。第一次发送手机预览时需要提供接收微信号，之后自动记住；未配置接收人时预览步骤会提示一次并跳过，其它配置步骤仍继续完成。

这是本地辅助驾驶，不是绕过平台：

- 用户自己扫码登录，MoonPub 只复用本地浏览器会话。
- 不绕过验证码、审核、权限限制或账号风控。
- 最终发布仍由用户在微信后台人工确认。
- 微信后台页面变化时，自动化步骤应软失败，不能影响 API 草稿推送主流程。

首次需扫码登录一次（打开浏览器）：

```bash
moonpub login
```

发文前可以先做一次浏览器自动化体检，不发草稿、不改后台设置，只确认当前持久登录态能不能继续复用：

```bash
moonpub wechat-health
moonpub --json wechat-health
moonpub wechat-health --headed
moonpub configure --headed --evidence-dir docs/first-run-evidence/wechat
```

默认的 `wechat-health` 只读本地会话文件（`session_source: file` / `none`），不调微信 API、不打开浏览器；只有显式加 `--headed` 时才走既有的浏览器探测（`session_source: browser`）。它同时输出与 `doctor` 同源的 `whitelist` 诊断。

如果输出 `status: ready`，说明可以继续走 `configure` / 微信后台预览发送；如果输出 `status: needs_login`，先跑 `moonpub login` 重新扫码一次。日常流程不需要每次都跑 `login`，只有微信登录态过期、换机器、清理 profile 或账号风控导致 session 失效时才需要重新扫码。

如果要为 v0.4.2 release gate 留存真实微信后台截图，可以显式运行：

```bash
moonpub configure --headed --evidence-dir docs/first-run-evidence/wechat
```

它会保存 `wechat-draft-created.png`、`configure-headed.png` 和 `preview-sent.png`。这些文件提交前必须人工检查并脱敏；`evidence-status` 只检查文件是否存在，不判断图片是否安全。

如果提示 `persistent Chrome profile is already in use`，说明 MoonPub 的独立 Chrome profile 已经被另一个自动化浏览器窗口占用。先关闭现有 MoonPub 自动化 Chrome 窗口再重试；如果只是临时验证，也可以加 `--temporary-profile` 走一次性隔离环境。

如果你不想复用 MoonPub 默认保存的浏览器登录态，而是想用一次性的隔离环境，可以显式加上 `--temporary-profile`。该模式会使用临时 Chrome profile，不读写持久 session，通常需要重新扫码。`push` / `publish --target wechat-draft` 也支持这个参数；这时微信 API 推草稿本身不变，只有推送成功后的公众号后台自动化改用隔离 profile。

有可复用 session 后，日常后台配置默认静默 headless；如果 session 不可复用，headless 命令会直接提示你先刷新登录态，不会在看不见二维码的后台窗口里等待扫码：

```bash
moonpub configure                    # 全部步骤
moonpub configure zanshang chuangzuo # 指定步骤
moonpub configure moban --headed     # 单独调试模板插入
moonpub configure --headed           # 调试：可见浏览器 + 截图
moonpub configure --headed --evidence-dir docs/first-run-evidence/wechat # 保存 release 证据截图
moonpub configure --temporary-profile --headed # 使用一次性隔离 profile 调试
moonpub step-test --temporary-profile --headed # 用隔离 profile 跑完整交互测试
moonpub test-yulan --to <你的微信号> # 单独调试微信后台预览发送
moonpub test-yulan --title "草稿标题" --to <你的微信号>
```

如果你在 `moonpub.toml` 中配置了 `[template].name`，`configure` / `ship` 会在预览前自动尝试插入对应微信后台模板；未配置时该步骤会软跳过。

当前自动化状态：

| 步骤 | 状态 |
|------|------|
| 原创声明 | ✅ |
| 赞赏 | ✅ |
| 留言 | ✅ |
| 创作来源 | ✅ |
| 预览 | ✅ |
| 合集 | ⏸ 已禁用 |

## Block 模板系统

在 Markdown 中使用 `:::blockname` 语法：

```markdown
:::book-info
title: 书名
author: 作者
cover: https://...
publisher: 出版社
rating: 8.1
:::

:::intro
1-3 句话导语，迅速抓住读者
:::

:::callout
label: 核心结论
这里写你最想让读者带走的一句话
:::

:::steps
1. 第一步说明
2. 第二步说明
3. 第三步说明
:::

:::summary
结尾总结
:::

:::key-points
- 先给结论
- 再补证据
:::

:::pull-quote
source: 作者或书名

值得被放大的金句。
:::

:::scene-card
label: 路上
place: 月下林边

这里写一段当天真实发生的小场景，适合放在照片或生活记录前面。
:::

:::meta-strip
date: 2026-07-03
place: 河边小路
weather: 晚风
mood: 安静

这里放一条实事求是的当日备注。
:::

:::photo-grid
- /photos/run-1.jpg | 雨后的树影
- /photos/run-2.jpg | 回家的路
:::

:::closing-card
label: 慢慢来

给文章一个温柔收束，不要突然结束。
:::

:::compact-links
- 01 | 短标题 | 来源｜短说明 | https://example.com/source
:::
```

支持的 20 种 Block：`book-info` / `intro` / `callout` / `steps` / `summary` / `figure` / `checklist` / `key-points` / `pull-quote` / `cover` / `letter-card` / `scene-card` / `closing-card` / `compact-links` / `photo-grid` / `meta-strip` / `quote-card` / `divider` / `concept-card` / `emotion-card`

## 正文排版主题

`moonpub render` / `moonpub ship` 会按 `[wechat].theme` 或文章 frontmatter `theme` 渲染正文。当前有 31 套正文主题：

| 主题 | 适合场景 |
|------|----------|
| `default` | 通用白底简洁 |
| `warm` | 暖色阅读、随笔 |
| `dark` | 深色强调、短文 |
| `geek` | 技术文章、代码块 |
| `geek-black` | 极客黑、终端感、AI / Rust / Web3 工程文章 |
| `blueprint` | 系统设计、架构复盘、协议说明 |
| `ai-lab` | AI 实验、Agent 工作流、产品工程笔记 |
| `paper` | 读书笔记、长文 |
| `magazine` | 观点专栏、杂志感 |
| `notebook` | 笔记整理、教程 |
| `classic` | 经典衬线、书评 |
| `forest` | 安静长文、生活思考 |
| `sunset` | 暖色观点、个人表达 |
| `ocean` | 清爽教程、知识解释 |
| `mono` | 黑白专注、短文快读 |
| `editorial` | 编辑部风格、开篇更有仪式感 |
| `zen` | 安静克制、慢读随笔 |
| `newsletter` | 周报、信息流、合集更新 |
| `academic` | 研究笔记、结构化论证 |
| `cyber` | 高对比技术文章、发布稿 |
| `letter` | 信笺随笔、开篇短笺、私人表达 |
| `mist` | 安静生活记录、细腻长文、慢读随笔 |
| `gallery` | 图文展陈、照片记录、生活合集 |
| `moonlit` | 月下隐林、克制私密、合集开篇 |
| `porcelain` | 瓷白留白、蓝灰长文、清爽慢读 |
| `fieldnote` | 生活手记、照片留档、散步随记 |
| `monokai` | Monokai 代码配色、技术随笔、极客表达 |
| `dracula` | Dracula 夜色、暗色系技术长文 |
| `nord` | Nord 冷调、克制的工程笔记 |
| `one-dark` | One Dark 编辑器感、代码密集型文章 |
| `gruvbox` | Gruvbox 复古暖调、终端怀旧风 |

如果你不想从 31 套主题和 20 种 Block 里慢慢试，可以直接看 [微信文章排版配方](docs/LAYOUT_RECIPES_ZH.md)，里面按生活随笔、静谧开篇、口述随记、合集开篇、记忆留档、照片记录、日更贴图、读书笔记、技术文章、AI 工程笔记、系统设计复盘、日报周报和透明信源简报给了可复制结构。

也可以直接在命令行查看主题分组、重点主题和配方索引：

```bash
moonpub layout-recipes
moonpub --json layout-recipes
```

排版后如果想先做一轮公众号兼容性检查，可以跑：

```bash
moonpub layout-audit article.html
moonpub --json layout-audit article.html
```

普通 Markdown 的标题、首段导语、段落、行内高亮 / 删除线、引用、分割线、带 caption 的图片、表格、无序 / 有序 / 任务列表和三反引号代码块都会渲染成微信兼容的 inline CSS 排版。

正文图不用自己先转格式：微信只收 jpg/png、单张不超过 1 MB，`push` / `ship` 上传前会自动把 SVG/SVGZ 光栅化成 2x PNG（Mermaid、流程图、矢量图标直接放就行）、gif/webp 取首帧转 PNG、超过 1 MB 的图降采样重编码到放得下。源文件不会被改动，转换只在推送时发生在临时文件里，`preflight` 会提前告诉你哪几张会被转换。

## 去 AI 味

```bash
moonpub humanize article.md              # 单独处理
moonpub render --humanize article.md     # render 时一并处理
```

7 阶段规则处理：填充短语 → AI 词汇（套话过渡词直接删，不换皮）→ 排比打破 → 修饰简化 → 通用结论（连同句末标点一起删）→ 破折号清理 → 逐行标点清理（保留缩进与 `---` 分隔线）

## 封面生成

```bash
moonpub cover article.md                      # 默认 editorial 风格（内容驱动、少文字）
moonpub cover article.md --style swiss        # 瑞士网格：大留白 + 超大粗体标题
moonpub cover article.md --style swiss-dark   # 同一套网格的深色版：近黑底 + 薄荷强调
moonpub cover article.md --style aurora       # 极光渐变：深夜底 + 柔和光晕
moonpub cover article.md --style riso         # 丝网印刷：纸底双色套印 + 噪点
moonpub cover article.md --style noir         # 黑白电影：条纹光 + 胶片齿孔
moonpub cover article.md --style bauhaus      # 包豪斯几何：原色圆 / 方 / 三角
moonpub cover article.md --style dark         # 固定版式：深色风格
moonpub cover article.md --screenshot         # 同时生成 PNG
moonpub cover article.md --square --screenshot # 同时出 1080×1080 分享方卡（用 cover_title 短标题）
moonpub cover-gallery article.md              # 22 个风格一次渲成一张样张总览图
```

22 个风格只靠名字选不出来，`moonpub cover-gallery` 会把同一篇文章按全部模板各渲一格、缩到一半拼成一张 `*.cover-gallery.png`，每格左上角标着 `01 editorial` 这样的编号，图例按同一顺序印在终端里。它只用一张图回答「这篇文章配哪个封面好看」，且不会在文章目录里留一堆 `.cover.html`。`--styles swiss,noir` 只看几个，`--cols 2` 放大格子。`ai-art` 不在总览里——那格要真调文生图 API，每次出的图都不一样。

900×500 的原图看着完整，公众号按 900×383（列表横图）或 500×500（分享方图）裁完却可能切掉标题。`moonpub cover-safe-zone article.md` 检查现有封面，写出 `*.cover-safe-zone.png`（把三种裁切框叠在图上），并逐个视图报出内容被裁掉的百分比。这是像素启发式、不是文字识别，渐变背景封面请肉眼核对预览图。只报 warn、绝不拦发布；`--json` 给结构化结论。

风格总共 22 个，完整清单在 `moonpub layout-recipes`（文本与 `--json` 的 `cover_styles` 都有）。写错名字会直接失败，不会静默换模板：`moonpub cover` 与 `moonpub ship` 都以 `unknown cover style: <name>` 退出并给出最近的名字，`moonpub preflight` 也会判 fail。注意正文主题名（`notebook` / `paper` 等）不能当封面风格用——两套清单不通用。

封面相关的 frontmatter 字段：

```yaml
cover_title: 第一个提交 4967 行       # 封面主标题，留短；缺省回落到 title
cover_subtitle: 四个多月后只剩 131 行  # 封面副标题；缺省回落到 digest
cover_style: swiss                   # 封面风格，独立于正文 theme
cover: ./my-cover.jpg                 # 直接指定封面图，设置后 ship 不再生成
```

`cover` 和 `ship` 共用同一条解析链：标题 `cover_title` → `title` → 正文第一个 `#` 标题 → 第一行有效正文 → 文件名；风格 `--style` → `cover_style` → `theme` → `editorial`。两条命令对同一篇文章出同一张封面。即使标题最终为空，也会把摘要提到主标题位置，不再渲染 `无标题` 这种占位字样。

## 引文/书摘版式（`layout: quote`）

一句话、一段书摘这类「内容本身不能动、只要排干净」的短文，`moonpub quote` 生成**纯文字**文章时会自动带上 `layout: quote`。这套版式把排版从主题里摘出来写进渲染器：正文 20px、行高 1.8、深灰 `rgb(62,62,62)`、两端对齐；书名 24px 蓝字居中，作者/译者 20px 同色；正文前一张 23% 宽的墨枝饰图；出处 16px 灰字。它**不吃 `theme` 的配色，也不挂页脚**——这类读书号文末本来就没有推广尾巴。

配套 frontmatter 字段（只在这个版式下生效）：

```yaml
layout: quote                           # 开启引文版式，必须逐字为 quote
heading: 人生智慧录                      # 文内大字（通常是书名）；留空不输出
subheading: ［德］叔本华　著　胡百华　译      # 文内副行；留空不输出
header_image: head-book.png             # 题头图（本文目录下的相对路径），push 时自动上传图床
ornament: my-branch.png                 # 饰图覆盖；留空用内置墨枝图（渲染时落盘为 quote-ornament.png）
```

三条边界：`heading` / `subheading` 不会被 `title` 自动顶替（书名是用户给的，不是推导出来的）；正文里一旦出现图片会**回落普通主题并打印提示**（引文版式没有照片分段的位置）；`layout` 只认精确的 `quote`，拼错按普通文章渲染，不会悄悄换掉整篇排版。

日常最短路径只要两样东西——文字和一张封面图：

```bash
moonpub quote '<原文>' --source '<出处>' --cover book.jpg \
  --heading '<书名>' --subheading '<作者/译者>'
moonpub render Articles/drafts/<slug>.md
moonpub push   Articles/drafts/<slug>.md
```

`--cover` 用那一张图派生两份产物：`<slug>.cover.png`（1175×500，`push` 当草稿缩略图）和 `<slug>.头图.png`（480×480，书名上方的题头图，自动写进 `header_image:`）。派生只做「等比放大到盖住目标框再居中裁切」这件确定性的事，选哪一块构图由你那张图决定；想换构图就换图，或事后 `moonpub cover` 重做。

## 飞书发布流程

对于已经进入“生成草稿”这条链路的飞书内容，推荐固定区分成两种后续模式：

- 默认保守模式：`moonpub intake feishu ... --draft --preview`
- 显式快速模式：`moonpub intake feishu ... --draft --push`

飞书秒记生成草稿时，会优先按 `spoken-note` 口述随记排版来组织内容：`theme: mist`，并尽量使用 `intro`、`letter-card`、`summary`、`closing-card`。这样跑步、散步、随口记录不会一上来被写成过度包装的长文。

默认推荐先停在“可编辑草稿 + 本地预览”，确认内容、语气、配图都没问题后，再继续推进。只有你明确想直接推进到微信草稿时，才加 `--push`。

2026-07-01 的最新真实验证结果：

- `moonpub --articles "<Obsidian 路径>" --json intake feishu --latest --draft --preview --no-open` 已成功跑通到 `Inbox/Feishu`、`Articles/drafts` 和本地 HTML 预览输出。
- `moonpub --articles "<Obsidian 路径>" --json intake feishu --latest --draft --push` 已成功跑通到微信草稿创建、自动配置原创/赞赏/留言/创作来源，并完成微信公众号后台“预览发送到手机”。

注意两个实际使用细节：

- 当前项目入口参数是 `--articles <path>`，不是 `--vault`
- 插件和脚本推荐使用全局前置 `--json`，例如 `moonpub --json workspace`；结构化工作流 / 发现命令也兼容后置 `--json`，例如 `moonpub workspace --json`

这里有两个“预览”阶段，不是一回事：

- 本地预览：`moonpub preview <article.md>` 或 `intake feishu ... --draft --preview`
- 微信公众号后台预览：文章已经进入微信草稿后，在 `configure` / `ship` 里执行的“预览发送到手机”

飞书内容一旦进入微信草稿，后半段就和其它文章完全一致：`configure` / `ship` -> 微信公众号后台预览 -> 人工发布。

## 全部命令

一行一命令。单命令用法跑 `moonpub help <command>`，全部 `error/v1` 错误码跑
`moonpub help errors`；完整参考（行为说明、JSON 输出契约、排障）见
[docs/COMMANDS_ZH.md](docs/COMMANDS_ZH.md)。

### 快速上手

| 命令 | 作用 |
| --- | --- |
| `moonpub init` | 创建示例 moonpub.toml |
| `moonpub doctor` | 检查首次使用前的本地环境 |
| `moonpub workspace` | 概览工作区并推荐下一步命令 |
| `moonpub status` | 列出 drafts / ready / published 中的文章 |
| `moonpub help` | 看命令列表、单命令用法或错误码清单 |
| `moonpub version` | 显示版本号 |

### 写作

| 命令 | 作用 |
| --- | --- |
| `moonpub new` | 创建带 frontmatter 模板的新文章 |
| `moonpub quote` | 把一句话做成短文；加 `--photos <文件夹>` 附照片合集（逐字保留，不编造出处） |
| `moonpub memoir` | 把一个文件夹的照片做成回忆录文章（读拍摄时间，只写可确认的事实） |
| `moonpub write` | 从想法生成文章（AI）；落盘时 frontmatter 强制写入 `ai_generated: true` |
| `moonpub expand` | 读书笔记展开成完整文章（AI）；保留原 frontmatter 并写入 `ai_generated: true`；`--suggest` 只产出可审查建议稿与 diff，不覆盖原文 |
| `moonpub polish` | AI 润色 + 去 AI 味；重写后的文件写入 `ai_generated: true`；`--suggest` 只产出可审查建议稿与 diff，不覆盖原文 |
| `moonpub apply-suggestion` | 离线审阅建议稿 diff，校验原文指纹后可用 `--confirm` 显式写回 |
| `moonpub humanize` | 离线去除 AI 写作痕迹 |
| `moonpub draft-from-inbox` | 从 Inbox 素材生成可编辑草稿；生成的草稿强制带 `ai_generated: true` 与最小 Inbox 溯源（`draft_from`、`draft_action`、来源定位字段） |

### 渲染与审阅

| 命令 | 作用 |
| --- | --- |
| `moonpub render` | 生成 HTML 和 draft.json |
| `moonpub check` | 检查文章包 md / html / draft.json 三件套 |
| `moonpub draft-audit` | 只读草稿自检：来源可追溯、AI 草稿的人工 `ai_reviewed` 标记与发布前产物（不调 API、不开浏览器、不写文件） |
| `moonpub preflight` | 发布前本地只读质量门（`--strict` 让失败非零退出；`--links` 额外探外链可达性，只警告不拦，默认关以保证离线） |
| `moonpub health` | 一次巡检全部文章并列出草稿箱待发稿（`--strict` 有硬伤才非零） |
| `moonpub layout-audit` | 检查微信 HTML 编辑器兼容风险 |
| `moonpub layout-recipes` | 列出排版配方和推荐主题 |
| `moonpub preview` | 浏览器打开本地 HTML 预览 |
| `moonpub cover` | 从 frontmatter 生成封面 |
| `moonpub cards` | 把文章拆成小红书式竖版卡片 + 发布文案；`--png` 用本机 Chrome 截成 1080×1440 卡片图；`--style classic/sunset/ocean/midnight` 选卡片配色（三套内置渐变色系，只改颜色不改排版） |
| `moonpub photo-article` | 按 EXIF 拍摄时间分组生成照片文章 Markdown；图注只写事实，带素材来源清单 |
| `moonpub xhs-package` | 本地把照片归档或 `cards --png` 的卡片目录（`--cards`）打成小红书合规包（图片统一转 jpg、日期/标签硬守卫、外链/导流守卫含无协议头裸域名、语境类禁词可用 `--allow-terms` 豁免并留痕；`--ai`（或 `--article` 文章 frontmatter `ai_generated: true`，AI 写作命令自动写入）标记 AI 生成内容，`xhs-publish --execute` 会拒该包，需人工 App 内发布并勾选 AI 声明；`checks.json.copy_risk` 的 `high-risk` 命中同样让 `xhs-publish --execute` 拒绝（`notice` 只警告）；不登录不上传） |
| `moonpub channels-package` | 本地用 ffprobe 把已有视频打成视 频号合规包（规格 + 文案导流红线校验，含裸域名；`compliance.json` 另写非阻断 `copy_risk` 段，`channels-publish --execute` 对 `high-risk` 命中在开浏览器前拒绝）；`--ai` 写 `compliance.json.ai_declaration_required=true` 并在 README 的 SOP 补 AI 声明步骤，`channels-publish --execute` 对该包在开浏览器前硬拒（预演照常出计划并警告，旧包缺字段按 false）；不登录不上传不发布 |
| `moonpub channels-image-post` | 本地把 `cards --png` 卡片或图片目录打成视频号图文动态合规包（张数/宽高比/禁 GIF + 文案导流红线校验，含裸域名；`compliance.json` 另写非阻断 `copy_risk` 段（文案 + 短标题），`channels-publish --execute` 对 `high-risk` 命中在开浏览器前拒绝）；`--ai` 写 `compliance.json.ai_declaration_required=true` 并在人工复核清单补 AI 声明项，`channels-publish --execute` 对该包在开浏览器前硬拒；不登录 不上传不发布 |
| `moonpub kuaishou-package` | 本地把图片/视频打成快手合规包： 剥 EXIF/GPS、SHA-256 清单、外链（含裸域名）/联系方式/坐标守卫、AI 声明标记（`--ai` 或 `--article` frontmatter `ai_generated: true` 写 `checks.json.ai_declaration_required=true`，`kuaishou-publish --execute` 对该包在开浏览器前硬拒）；`checks.json` 另写非阻断 `copy_risk` 段，`kuaishou-publish --execute` 对 `high-risk` 命中在开浏览器前拒绝（记录与重扫即将填入的 description 去重合并）；全程离线，由人发布 |
| `moonpub douyin-package` | 本地把图片/视频打成抖音图文合规包 ：剥 EXIF/GPS、SHA-256 清单、平台一手图片数/大小约束 + 标题 20 字符硬闸（编辑器 提示）+ 按内容指定的 --music 搜索词 + 标注来源的正文/话题守卫（外链含裸域名）；`checks.json` 另写非阻断 `copy_risk` 段，`douyin-publish --execute` 对 `high-risk` 命中在开浏览器前拒绝（记录与重扫标题/caption.txt 去重合并）；`--ai` 或 `--article` frontmatter `ai_generated: true` 写 `checks.json.ai_declaration_required=true`，`douyin-publish --execute` 对该包在开浏览器前硬拒（预演与 `--probe` 仍可跑并多打印一行警告）；全程离线，由人在 creator.douyin.com 发布 |
| `moonpub package-all` | 一份素材一次出五平台离线包（`xhs` / `douyin` / `kuaishou` / `channels-image-post` / `bili`）：读取文章的 `cards --png` 卡片目录与可选 `publish-copy.md`，显式参数优先且来源如实记账、不代写标题/正文/标签、各平台门禁原样执行（`--allow-terms` 只转发给小红书与视频号）；`--ai` 或文章 frontmatter `ai_generated: true` 标记全部平台包并记进 `manifest.json` 的 `inputs.ai_generated`；写 `<out>/manifest.json`（`package-all/v1`）并给出下一步 `publish-all --material <目录>` 预演命令（xhs/douyin/kuaishou/channels/bili；快手走填表车道、默认停在人工点发布前，加 `--kuaishou-confirm-publish` 才点发布；B 站经 `--bili-package` 发图文动态，回执保持 PackageReady 直到 `mark-published`；B 站包另写非阻断 `copy_risk` 段，`--bili-package --execute` 合并记录与重扫 `text.txt` 的 `high-risk` 命中并在传图前拒绝；`--ai` / frontmatter `ai_generated: true` 打出的包带 `ai_declaration_required=true`，抖音 / 快手 / B 站发布侧 `--execute` 同样在开浏览器 / 传图前硬拒） |
| `moonpub douyin-publish` | 在独立浏览器 profile 里把抖音合规包填进投稿表单：默认只规划，`--probe` 只读 DOM 诊断，`--execute` 填好并设置自主声明/音乐（按包内 manifest.music 搜索，缺省取默认/热门第一首）/热点（从标题、话题、正文派生最多 3 个搜索词，优先匹配当前可见的平台热榜；`MOONPUB_DOUYIN_HOT_TOPIC` 可指定单个词）/合集/话题标签（封面保留默认第一张图）但**停在发布前**；`--confirm-publish` 才真发（按钮文案硬闸、等短信/设备验证、内容管理页核验），但没有平台侧证据时也不宣称已发布（选择器来自真机校准记录，见 `help douyin-publish`）。`--execute` 对 `high-risk` 广告法命中在开浏览器前拒绝（记录与重扫标题/caption.txt 去重合并，`notice` 只警告）。`checks.json.ai_declaration_required=true` 的 AI 声明包同样在开浏览器前拒绝（AI 拒绝优先于文案高危词拒绝；预演与 `--probe` 仍可跑并多打印一行警告）；请人工在抖音创作者中心发布并勾选平台 AI 声明。浏览器默认无头运行，加 `--headed` 才显示窗口便于首次扫码或观察。传 `--article` 可过统一发布台账闸门并入账 |
| `moonpub kuaishou-publish` | 在独立浏览器 profile 里把快手合规包填进投稿表单：默认只规划，`--probe` 只读 DOM 诊断，`--execute` 上传图片/单条视频并填标题、正文与最多 3 个话题，填完后的设置不传时默认自动启用——`--music <关键词\|auto\|none>`（搜索并添加第一条结果；不传或 `auto`/根据内容最多按内容试 3 个词，都找不到时回退默认热门音乐第一首；`none`/`off` 关闭音乐）、`--hotspot <关键词\|auto\|none>`（关联第一条匹配热点；不传或 `auto`/根据内容按内容最多试 3 次并优先匹配当前热榜，全不匹配就不关联并打印热榜；`none`/`off` 关闭热点）、`--declare <声明>`（如 `个人观点` → `个人观点，仅供参考`）——但**停在发布前**；`--confirm-publish` 才真发（按钮文案硬闸、等短信/设备验证、确认弹窗、视频管理页核验），但没有平台侧证据时也不宣称已发布。浏览器默认无头运行，加 `--headed` 才显示窗口便于首次扫码或观察。图文链路（上传 / 填描述 / 点发布 / 视频管理页核验 / 音乐、热点、作者声明设置）已于 2026-12-16 用真实账号跑通，选择器来自第三方开源实现（dreammis/social-auto-upload、huiguyy/kuaishou-fill）+ 该次真机校准；视频链路尚未真机校准，首次请先 `--probe`；见 `help kuaishou-publish`。`--execute` 对 `high-risk` 广告法命中在开浏览器前拒绝（记录与重扫即将填入的 description 去重合并，`notice` 只警告）。`checks.json.ai_declaration_required=true` 的 AI 声明包同样在开浏览器前拒绝（AI 拒绝优先于文案高危词拒绝，`--declare` 不豁免；预演与 `--probe` 仍可跑并多打印一行警告）；请人工在快手创作者中心发布并勾选平台 AI 声明。传 `--article` 可过统一发布台账闸门并入账 |
| `moonpub xhs-publish` | 自动发布合规包里的小红书笔记；`--probe` 为只读 DOM 诊断（有风险，见 `help xhs-publish`；已验证/未验证清单见 `docs/XHS_PUBLISH_ZH.md`）。`--execute` 会拒绝 `--ai` 包与广告法高危词（除 `checks.json` 外还独立重扫每篇 `note.md`）。传 `--article` 可过统一发布台账闸门并入账 |
| `moonpub xhs-analyze` | 只读诊断自己小红书账号：笔记指标（观看 / 点赞 / 收藏 / 评论 / 分享）、发布时段与标题长度分桶、Top 笔记；不点任何发布控件 |
| `moonpub xhs-skill-upload` | 把本地 Agent Skill（含 `SKILL.md` 的目录或 `.zip`）上传到小红书 RedSkill；默认预演（只做本地校验与确定性打包，不开浏览器），`--execute` 驱动真实两步上传页并点发布；成功只认页面 toast，不声称审核通过；名称 / 简介 / 详细介绍会重扫广告法高危词（`copy_risk_high`），名称 / 简介 / 详细介绍 / 场景标签还会按与 `xhs-longform` 共用的词表重扫站外导流与联系方式（`diversion_hits`）：预演警告，`--execute` 在开浏览器前拒绝 |
| `moonpub douyin-article` | 把一篇 Markdown 文章填进抖音创作中心「文章」（长图文）编辑器：默认预演（只离线把 Markdown 渲染成 tiptap 子集 HTML，校验标题 30 / 摘要 30 / 正文 20000 字符 / 最多 5 个话题与本地图片、封面文件）；`--execute` 打开文章页填标题/摘要/正文、经工具栏图片选择器逐张插入正文卡片图、上传封面与可选头图、逐个确认精确匹配的平台真实 `#话题`、默认按阅读友好热门挑配乐（`--music auto`：按文章主题搜索候选，排除动感/卡点/DJ 等高节奏曲风，按安静/钢琴曲/纯音乐等关键词 + 抖音使用人数 + 1–3 分钟时长打分；`--music <关键词>` 自定义搜索词，`--music none` 跳过；配乐步骤失败会直接报错，不会静默无音乐），回读表单后**停在发布前**；`--confirm-publish`（必须同时给 `--execute`）才点真正的发布按钮并到内容管理页做现场判定；回执永不宣称 Published（统一台账最高只记 PackageReady，请本人核对后用 `mark-published` 落账）；抖音 profile 默认 `~/.config/moonpub/douyin-chrome-profile`（第二个抖音号用 `MOONPUB_DOUYIN_PROFILE_DIR` 指向独立目录，支持 `~/` 前缀）；每次预演都重扫标题/摘要/正文/话题的广告法词并把 `high-risk` 命中写入 `copy_risk_high` 与警告，`--execute` 对残留 `high-risk` 命中在开浏览器前拒绝（`notice` 只警告）；文章 frontmatter `ai_generated: true`（AI 写作命令自动写入）时预演照常返回并警告、报告顶层写 `ai_generated=true`，`--execute` 在开浏览器前硬拒（AI 拒绝优先于文案高危词拒绝），请人工在抖音创作中心发布并勾选平台 AI 声明；同一组字段还会重扫站外导流与联系方式（`plan.diversion_hits`，共享导流词表 + 裸域名），`--execute` 在文案高危词闸之后、开浏览器之前硬拒 |
| `moonpub xhs-longform` | 把 Markdown 文章通过小红书「写长文 → 从文件导入」发成长文笔记；默认预演（清洗 Markdown、校验标题/描述限制、广告法高危词只警告并写入 `copy_risk_high`，`--ai` 或 frontmatter `ai_generated: true` 声明 AI 生成内容时警告并写 `ai_generated=true`，AI 写作命令会自动写这个标记，站外导流/联系方式（链接、裸域名、微信/二维码/电话等词）只警告并写入 `diversion_hits`），`--execute` 在过台账与开浏览器之前对 AI 声明、高危词与导流硬拒、过小红书发布台账、导入清洗后的 `.md` 并点发布；成功只认页面正向证据，统一台账保留此前的小红书链接、把长文链接写进 detail |
| `moonpub twitter-publish` | 在独立 Chrome profile 里通过 x.com/compose/post 发文字 + 最多 4 张图或 1 个视频：默认预演，`--probe` 只读 DOM 快照，`--execute` 真发；浏览器默认无头运行，加 `--headed` 才显示窗口便于首次登录、观察或人工核对；文字上限 280 加权字符（中文按 2、链接按 23），图片与视频不能混放；只有 `CreateTweet` 响应带回推文 id 且回读一致才记 Published。传 `--article` 可过统一发布台账闸门并入账，并读取 frontmatter `ai_generated: true`（预演警告并写 `ai_generated=true`，`--execute` 在过台账或开浏览器前拒绝，排在文案高危词拒绝之前）；文案里的广告法 `high-risk` 命中在预演写入 `copy_risk_high` 并警告，`--execute` 在开浏览器前拒绝 |

### 发布与平台后台

| 命令 | 作用 |
| --- | --- |
| `moonpub login` | 一次性扫码登录微信后台 |
| `moonpub wechat-health` | 检查浏览器会话是否可复用；默认只读本地会话文件，`--headed` 才走浏览器探测；同时输出本地白名单诊断 |
| `moonpub channels-doctor` | 只读检查视频号登录态（不自动发布） |
| `moonpub channels-publish` | 视频号：`--probe` 只读 DOM 探测；`<package-dir>` 离线发布计划（带 `ai_declaration_required`，AI 声明包给出警告）；`<package-dir> --execute` 显式 opt-in 自动发布（校准门禁 + 发表按 钮安全闸；`--execute` 遇 `ai_declaration_required=true`（排在文案高危词拒绝之前）或 `copy_risk` 的 `high-risk` 命中在开浏览器前拒绝，含重扫 `copy.txt`/`title.txt`）。传 `--article` 可过统一发布台账闸门并入账 |
| `moonpub push` | 推送草稿并移动到 ready/；AI 生成/辅助文章（`ai_content: generated\|assisted`，旧 `ai_generated: true` 等价 generated）未在 `ai_declared` 声明 `wechat` 时在渲染 / 换 token / 开浏览器前硬拒（AI 拒绝排在文案高危词拒绝之前，其他平台声明不能替代）；已声明只建草稿并警告手动发表时勾选平台 AI 声明，`auto_publish`（非 personal）仍拒 AI 内容与广告法高危词，纯人工不拦、未标记只提示 |
| `moonpub publish` | 通用发布入口 |
| `moonpub wechat-image` | 把本地图片发成公众号「贴图」消息，默认只建草稿并发手机预览；cookie 模式目前会在 token 前明确报 `cookie_auth_unsupported`；换 token 前重扫 `--title` 与 `--text`（`--publish` 遇广告法高危词即拒，默认草稿路径仅警告并在 `--json` 输出 `copy_risk_high[]`，`notice` 级只警告）；`--ai` 声明贴图含 AI 生成成分：`--publish` 在换 token 前硬拒（排在广告法高危词之前），草稿路径照常成功、打印警告、`--json` 写 `ai_declaration_required` 并落 `.draft.meta.json` 侧车 |
| `moonpub update-draft` | 更新已有微信草稿；不因文案拒绝，但标题 / 摘要 / 正文的广告法高危词与 frontmatter `ai_generated: true` 以警告形式报出（本命令不群发） |
| `moonpub ship` | 封面 + 渲染 + 推送 + 配置 + 导出；`--ai` 先润色并写回，frontmatter 写入 `ai_generated: true`；AI 生成/辅助未在 `ai_declared` 声明 `wechat` 时在生成封面和任何网络请求之前硬拒（AI 拒绝排在文案高危词拒绝之前，`ship --ai` 须预先写 `ai_declared: wechat`）；已声明只建草稿并警告，自动群发仍拒 AI 内容 |
| `moonpub configure` | 自动配置后台设置并预览发送 |
| `moonpub step-test` | 交互式浏览器自动化测试 |
| `moonpub test-zanshang` | 只测试赞赏步骤 |
| `moonpub test-chuangzuo` | 只测试创作来源步骤 |
| `moonpub test-yulan` | 只测试后台预览发送步骤 |
| `moonpub publish-tupian` | 从后台「贴图」tab 发表一条贴图草稿；打开浏览器前重扫 `--title` 并合并本地 `.moonpub/wechat-image` 同标题留档，命中广告法高危词即拒（`notice` 级只警告）；同标题 `.draft.meta.json` 侧车声明 `ai_declaration_required`（`wechat-image --ai` 写入）时也在打开浏览器前硬拒（`--force` 不豁免，排在广告法高危词之前） |
| `moonpub inspect-tupian` | 只读检查一条贴图草稿（设置、图片数、预览回执） |
| `moonpub list-drafts` | 列出所有微信草稿 |
| `moonpub delete-draft` | 按 media_id 删除草稿 |
| `moonpub mark-ready` | 移动文章包到 Articles/ready |
| `moonpub mark-published` | 在指定平台把文章标记为已发布（默认 `wechat`，同时把文章包移动到 Articles/published）并写入统一发布台账 |
| `moonpub publish-status` | 跨平台发布矩阵（全部文章或单篇）：哪些已发布、包就绪、仅预演、未发布；台账为空时公众号回退读 Articles/published（`--json` 输出 publish-status/v1） |
| `moonpub publish-all` | 全平台统一发布：跳过已发布与待人工/待核实的条目， 其余只出计划或 `--execute` 真发，输出各平台结果与台账状态；`--material <目录>`  从 `package-all` 的 `manifest.json` 自动推导离线包，`--xhs-longform` / `--douyin-article` 直接用文章正文车道（`--xhs-longform` 在文章 frontmatter `ai_generated: true` 或标题/描述/话题/正文命中站外导流、文案高危词时硬拒 `--execute`；`--douyin-article` 在文章 frontmatter `ai_generated: true`、文案高危词或站外导流命中时同样硬拒 `--execute`，AI 拒绝优先于文案高危词拒绝），`--twitter-media` 配 `--twitter-text` / `--twitter-text-file` 接入 X（推特）（共用文案高危词门禁），`--youtube-video` 配 `--youtube-title` / `--youtube-desc` / `--youtube-privacy` 接入 YouTube 上传车道（共用文案高危词门禁）；`--explain` 只打印逐平台计划（动作 + 规则码 + 原因），即使带 `--execute` 也不执行（`--json` 输出 publish-plan/v1，普通模式仍为 publish-all/v1） |
| `moonpub feedback` | 发布后闭环：`add` 录入指标，`list` 看每篇每平台的最新快照，`report` 复盘平台均值与文章榜单（`--window 7d\|30d` 追加窗口内首尾快照增长），`brief` 发布前体检，`sync-xhs <report.json>` 按台账 note id 导入 `xhs-analyze --json` 报告（`--match-title` 才启用标题兜底，`--apply` 才写入，同一 UTC 日跳过；不开浏览器、不写平台） |
| `moonpub archive` | 向 Obsidian vault 衔接归档：`plan` 扫描可追溯条目、校验 frontmatter 与断链，并把封签计划写到 `<articles>/.moonpub/archive-plan-*.json`；`apply --plan <file> --yes` 重新验签，写入带 marker 的归档副本（`lifecycle: 存档` + `archived_from`），并在 `_archive_manifest.json` 记录幂等键，重复 apply 不增条目、不覆盖已存在目标（缺 `--yes` 退出码 2、输出 `action: refused_needs_confirmation` 外信封且零写）；`verify` 只读检查缺字段、断链与重复条目（`--json` 输出 archive-plan/v1、archive-result/v1、archive-verify/v1；所有 knowledge JSON 外信封都带 `schema`/`version`/`action`/`next_command`/`requires_confirmation`/`redacted`）。目标目录取内置类别映射，可用 `MOONPUB_KNOWLEDGE_VAULT` / `MOONPUB_KNOWLEDGE_MAP` 覆盖 |
| `moonpub retention` | 源资产 / 派生产物分级：`scan` 按一张有序策略表把本地产物归入 git / obsidian / discard / manual（每条保留都挂闭集理由），被 markdown 链接、发布台账或 feedback 记录引用的产物受保护，凭据文件只提示不删，dataless 云占位文件跳过并计数，并把封签报告写到 `<articles>/.moonpub/retention-report-*.json`；发布台账不可信（旧格式 / 链校验失败 / 不可读）时按 fail-closed 降级：报告带 `ledger_warning`、所有丢弃候选改判 `manual`（`basis: manual.ledger-untrusted`）而不是整轮报错；`apply --report <file> --yes` 重新验签、二次复核引用后只删超期且无引用的丢弃档（缺 `--yes` 退出码 2、输出 `action: refused_needs_confirmation` 且零写；`--json` 输出 retention-report/v1、retention-result/v1） |
| `moonpub loop` | 输入→输出→存档→复盘→优化→重构的闭环：`status` 从本地台账、feedback、归档清单与 vault 教训目录实时算出六环节记录与断点（`published_without_feedback`、`lesson_without_guard`）；`review --window 7d\|30d` 预演反馈复盘（每条带 `observed_at` 与 `missing`，`--write` 才落到 vault 复盘目录）；`advice` 列出分级为建议或待观察的候选（`--json` 输出 loop/v1、loop-review/v1、loop-advice/v1） |
| `moonpub export` | 通用导出入口 |
| `moonpub youtube` | 发布视频到 YouTube：有 OAuth 凭据就走官方 Data API v3 ，没有就落到独立 Chrome profile 的 Studio 上传页（默认预演；标题 / 描述 / 标签命中广告法 `high-risk` 在预演警告、`--execute` 在读凭据或开浏览器前拒绝；`--article` frontmatter `ai_generated: true` 预演警告、`--execute` 在读凭据或开浏览器前拒绝，排在文案高危词拒绝之前） |

`moonpub youtube` 自己选路线：`YOUTUBE_CLIENT_ID` + `YOUTUBE_CLIENT_SECRET` +
一个 refresh token 三样齐了就走官方 YouTube Data API v3，缺任何一样就退到 Studio
上传页。`youtube status` 一个请求都不发，也不打印任何凭据值；`youtube auth` 在本机
监听回调跑完 Google 授权页，把 refresh token 存到
`~/.config/moonpub/youtube-oauth.json`（权限 0600）。`youtube upload` 不加
`--execute` 一个请求都不发，`--privacy` 默认 `private`。自动化车道默认无头运行
（`--headed` 才打开可见窗口，便于首次登录或人工核对），只填标题与描述——`--tag`
标签由 API 车道写入，尚未接入 Studio 自动化。自动化车道即使带了
`--execute`，对 `--privacy public` 也不会按发布按钮——Studio 页面结构未在真实账号上
度量过，所以它只填好字段、停在按钮之前。标题 / 描述 / 标签里的广告法 `high-risk`
命中（与 `xhs-publish` 共用扫描器）在预演 `warnings:` 段列出；`--execute`（含
`publish-all --youtube-video ... --execute`）在读凭据或开浏览器之前以本地构建失败
拒绝，`notice` 级只警告。

`moonpub feedback` 把「发布之后」和「下一篇之前」接成一个闭环。指标由你查看平台
后台后手工录入：记录以 append-only JSONL 落在
`<articles>/.moonpub/feedback.jsonl`（可用 `MOONPUB_FEEDBACK_PATH` 覆盖），按
`(slug, platform)` 关联统一发布台账——省略 `--url` 时 `add` 会回填台账里已记录的
链接。`list` 与 `report` 对每篇每个平台只取最新一条快照。没有拿到的指标保持未知、
不当 0：没填观看数的记录不参与平均观看与互动率，不会把整体互动率虚高；互动量 =
点赞 + 收藏 + 评论，分享单列。发布后先录
`moonpub feedback add <article.md> --platform xhs --views 1200 --likes 30 --comments 5`，
准备下一轮时跑 `moonpub feedback report`，再发之前用
`moonpub feedback brief <article.md>` 做体检。发布过程经验单独用
`moonpub feedback lesson add` 记录（改了什么 / 为什么 / 结果 / 下次规范，
不要求附带指标），append-only 落
`<articles>/.moonpub/publish-lessons.jsonl`；`brief` 会按目标平台回流适用
规范（本平台优先、通用其次），「抖音图文必须配音乐」这类规范下次自动出现。

### 导入与研究

| 命令 | 作用 |
| --- | --- |
| `moonpub fetch` | 抓取微信文章（headless Chrome）或公开 http/https 网页文章（无 Cookie GET + 离线正文提取），输出标题、作者与正文；不登录、不带 Cookie、不绕访问控制、不执行 JavaScript |
| `moonpub intake` | 导入飞书秒记 / 妙记或照片到 Inbox |
| `moonpub radar` | 存储并分析平台热点样本（含低粉爆文对标排名） |
| `moonpub extract` | 拆解公开链接或本地素材：元数据、文稿、封面/视频/音频、可选 AI 摘要 / 黄金 3 秒钩子 / 脚本改写 / 翻译 / OCR，以及可选离线 `--blueprint` 做同款节拍槽位蓝图、`--check-blueprint` 回填文案校验、`--export-cards` 卡片稿导出、`--export-brief` 写作简报导出与 `--contact-sheet` ffmpeg 关键帧拼图预览（不去水印、不绕过访问控制） |
| `moonpub bili` | 读取 B 站搜索 / 热门 / 视频详情，读取自己的创作中心数据，投稿视频、发图文动态或专栏长文（默认预演）；`--execute` 对 `high-risk` 广告法命中（极限词 / 效果承诺）、`bili article` 源文件 frontmatter `ai_generated: true`（含 `--draft-only`）与 `bili article` 站外导流 / 联系方式命中（含 `--draft-only`）在读凭据、碰网络之前硬拒（顺序：AI 声明 → 文案高危词 → 站外导流） |
| `moonpub xhs-keywords` | 读小红书搜索下拉词：从一个种子词出发读联想词；只读、不登录，默认开真实浏览器窗口，跑在一次性 Chrome profile 上；按句式给每个词打本地意图标签，判不出的留在 `unknown` |
| `moonpub wiki import` | 把 IDE 的 repowiki 导出导入 `docs/wiki/`，变成可提交的 Markdown |

`moonpub fetch <url>` 读取一篇公开文章：微信链接仍走 headless Chrome，普通 http/https 网页走无 Cookie GET 与离线 HTML 阅读器，输出 `title` / `author` / `body`。它不登录、不带 Cookie、不绕付费墙/验证码/反爬，也不执行 JavaScript；超过 8 MiB 的响应、非 UTF-8 内容与纯 JS 渲染页面会给出明确失败提示。

`moonpub extract` 借鉴 DouSnap 的拆解工作流，但按本地优先的边界重写：远端链接走
本机已安装的 `yt-dlp` 取平台公开元数据、字幕、封面、视频与音频；本地输入支持图片、
图片目录、视频/音频文件以及 `.srt` / `.vtt` / `.md` / `.txt` 文稿。本地 ASR 只在显式
提供 `--whisper-model <path>`（或 `WHISPER_MODEL`）时启动；AI 产物（`--ai` /
`--summary` / `--hooks <n>` / `--script` / `--translate <lang>` / `--ocr`）默认关闭，
显式开启后走已配置的 `[ai]` 通道。产物写到 `--out` 或 `output/extract/<slug>/`
（metadata / manifest `extract/v1` / README / transcript / 媒体 / AI 文件），AI 文案会
做广告法高危词提示（只警告），命令不去水印、不绕过访问控制。加 `--blueprint`
走纯离线规则（不调用 AI）额外产出 `blueprint.json` / `blueprint.md`
（`extract-blueprint/v1`）：一条 cue 一个节拍槽位，含估算结束时间与建议字数上限、
恒留空的 `new_text`（不自动抄参考原文）、显式 `not_recovered` 缺口与三段审核清单。
`--check-blueprint <blueprint.json>` 离线校验已填 `new_text`：漏填槽位、广告法高危词、
站外导流/联系方式为阻断错误；超字数、语境词、与参考句连续重合 ≥12 字为提示；
`--strict` 仅对阻断错误非零退出。`--export-cards <blueprint.json>` 复用同一门禁，
把通过校验的槽位导出成 `moonpub cards` 可直接消费的文案稿（一拍一卡：首拍进
`:::intro` / 封面，其余为 `## 第 N 拍`）；`--declare-ai` 只在 frontmatter 写
`ai_generated: true`（不调用 AI），`--title` 覆盖卡片标题。`--export-brief <blueprint.json>`
复用同一门禁导出 Markdown 写作简报（默认 `<blueprint>.brief.md`），按顺序列出每拍已填
文案、字数预算与写作提醒，不回显 `ref_text`；可交给 `moonpub draft-from-inbox` 或复制进
`moonpub write`。`--contact-sheet` 在本地视频
（或远端链接加 `--media video`）上用本机 `ffmpeg` 等间隔抽帧，写出 `contact-sheet.png`
（tile 拼图，默认 9 帧，`--sheet-frames 1..=16`）与 `contact-sheet.md`（每格约时间点），
辅助人工核对画面分镜；只做抽样帧，不去水印、不绕过访问控制。例如：

```bash
moonpub extract https://v.douyin.com/abc --media cover --ai --out output/extract/demo
```

`moonpub wiki import` 读 IDE 仓库 wiki 的 Markdown 那半（`.qoder/repowiki/zh/content`；
它被 gitignore 是因为导出里带托管索引和一个会过期的 `last_commit_id`），按导出页
逐篇写到 `docs/wiki/`。每篇都记下它引用的每个文件的 blake3 哈希，`file://` 链接会
被改写成仓库相对链接，你写在 `<!-- wiki:end -->` 标记之后的内容下次导入不会被覆盖。
`--from <dir>` / `--out <dir>` 换输入输出位置，`--dry-run` 只出报告不写盘。

`moonpub bili` 走的是 B 站 **Web 接口**，不是官方开放平台：官方投稿 API 需要企业资质，
而第三方 B 站 API 文档项目已在 2026-01 被下架。公开只读不需要任何凭证；
`whoami` / `stat` / `submit --execute` / `images --execute` 才读 `BILI_COOKIE`。
`bili submit` 和 `bili images` 不加 `--execute` 一个请求都不发。`--execute` 会重扫真正要发出去的
文案（`submit`：标题/简介/标签；`images`：动态正文；`article`：标题 + 正文 Markdown），对
`high-risk` 广告法命中在读凭据、碰网络之前硬拒，`notice` 级只警告。账号风险自负。

公众号发布链路共用同一套广告法 `copy_risk` 闸（`src/copy_risk.rs`）：`push` / `ship` 重扫
生效标题、非空摘要与正文 Markdown，`[wechat] auto_publish` 开启且账号非 personal 时
`high-risk` 命中在换 token 前以 `AppError::BuildFailed` 拒绝（`ship` 更早，在生成封面之前），
只建草稿时照常推送并追加警告，`update-draft` 不拒但警告；`wechat-image` 重扫 `--title`
与 `--text`（`--publish` 即拒，默认草稿路径警告并在 `--json` 写 `copy_risk_high[]`）；
`publish-tupian` 在打开浏览器前重扫 `--title` 并合并本地同标题 `.moonpub/wechat-image`
留档正文；`notice` 级只警告。`wechat-image --ai` 声明贴图含 AI 生成成分时，`--publish` 在
换 token 前硬拒（排在文案高危词拒绝之前），草稿路径照常成功、打印警告并在
`.moonpub/wechat-image/<stem>.draft.meta.json` 落侧车；`publish-tupian` 对同标题 AI 侧车在
打开浏览器前硬拒（`--force` 不豁免），需人工在公众号后台发表并勾选平台「AI 生成」内容声明。

### 集成与发布门禁

| 命令 | 作用 |
| --- | --- |
| `moonpub capabilities` | 列出内置 target 能力和风险元数据 |
| `moonpub mcp-config` | 打印本机 MCP 客户端配置与 AI 助手接入提示词（只读离线） |
| `moonpub workflow-registry` | 列出插件 / App / Agent 工作流契约 |
| `moonpub wechat-checklist` | 本地只读公众号内容复盘清单 |
| `moonpub evidence-status` | 检查 release 证据文件是否齐全 |
| `moonpub release-check` | 汇总 release gate 状态 |

全局 flag（放在命令前面）：`--articles <path>` / `--config <moonpub.toml>` / `--json`。

## 开发

```bash
cargo fmt
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run
```

使用 `cargo nextest`，不是 `cargo test`。

## 架构

- Zero AI dependencies — 所有转换完全离线、确定性的
- CLI 解析: `src/cli.rs`
- 配置: `src/config.rs`
- 文章 / frontmatter 工具: `src/article.rs`
- WeChat API 客户端: `src/wechat.rs` (ureq, 零 SDK)
- Markdown → HTML: `src/markdown.rs`
- Block 模板: `src/illustrate.rs`
- CDP 自动化原语: `src/cdp.rs`
- 编辑器自动化步骤: `src/publish_steps.rs`
- 浏览器自动化编排: `src/publish.rs`
- 去 AI 味: `src/humanize.rs`
- 封面生成: `src/cover.rs`
- 所有样式 inline CSS，微信兼容

## 贡献

使用 PR-first 工作流。创建 `codex/<short-topic>` 分支，保持改动聚焦，运行 `cargo clippy` 和 `cargo nextest`，推送分支，向 `main` 发起 PR。详见 [CONTRIBUTING.md](CONTRIBUTING.md)。

## 参考资料

- [docs/SPONSORSHIP_ZH.md](docs/SPONSORSHIP_ZH.md) 中文 / [docs/SPONSORSHIP.md](docs/SPONSORSHIP.md) English — 商业模式：公益核心 + 可选赞助
- [docs/LOOPFORGE_LESSONS_ZH.md](docs/LOOPFORGE_LESSONS_ZH.md) — LoopForge 理念对照：借鉴门禁与教训沉淀，拒绝云端代发
- [docs/REFERENCES.md](docs/REFERENCES.md) — 30+ 参考项目文档
- [docs/BROWSER_AUTOMATION.md](docs/BROWSER_AUTOMATION.md) — 浏览器自动化参考
- [docs/KHOJ_REFERENCE_ZH.md](docs/KHOJ_REFERENCE_ZH.md) — Khoj 本地知识助手参考边界
- [docs/IDENTITY_SKILL_REFERENCE_ZH.md](docs/IDENTITY_SKILL_REFERENCE_ZH.md) — Identity Skill 参考图驱动视觉流程边界
- [docs/IAN_HANDDRAWN_PPT_REFERENCE_ZH.md](docs/IAN_HANDDRAWN_PPT_REFERENCE_ZH.md) — Ian Handdrawn PPT 中文手绘解释图参考边界
- [docs/ASTRBOT_README_REFERENCE_ZH.md](docs/ASTRBOT_README_REFERENCE_ZH.md) — AstrBot README 产品上手表达参考边界
- [docs/HORIZON_REFERENCE_ZH.md](docs/HORIZON_REFERENCE_ZH.md) — Horizon 雷达和自动化日报参考边界

## License

MIT

## 贡献者

<!-- ALL-CONTRIBUTORS-LIST:START - Do not remove or modify this section -->
<!-- prettier-ignore-start -->
<!-- markdownlint-disable -->
<table>
  <tbody>
    <tr>
      <td align="center" valign="top" width="14.28%"><a href="https://github.com/qiaopengjun5162"><img src="https://avatars.githubusercontent.com/u/124650229?v=4?s=100" width="100px;" alt="Paxon Qiao 乔鹏军"/><br /><sub><b>Paxon Qiao 乔鹏军</b></sub></a><br /><a href="https://github.com/qiaopengjun5162/moonpub/commits?author=qiaopengjun5162" title="Code">💻</a> <a href="#doc-qiaopengjun5162" title="Documentation">📖</a> <a href="#ideas-qiaopengjun5162" title="Ideas">🤔</a> <a href="#projectManagement-qiaopengjun5162" title="Project Management">📆</a></td>
    </tr>
  </tbody>
</table>
<!-- markdownlint-restore -->
<!-- prettier-ignore-end -->
<!-- ALL-CONTRIBUTORS-LIST:END -->
这个工作台现在也开始更像插件首页：首页、当前文章工作台、飞书/照片结果工作台、发布前检查和排版审计工作台已经统一为卡片化布局（`moonpub-card` + `moonpub-action-row`），视觉上更一致。你可以直接从左侧 MoonPub 图标或 `打开 MoonPub 首页` 进去，它会先读取 `doctor --json` 展示 CLI、Articles 根目录和本地配置状态，再继续点“检查当前文章”“预览当前文章”“导入最近飞书妙记”“导入当前图片目录”，而不需要先回命令面板重新找入口。
如果你主要在 Obsidian 里写作，也可以看 [obsidian-plugin/README.md](obsidian-plugin/README.md)。插件文件随 Release 发布为 `moonpub-obsidian-plugin-vX.Y.Z.zip`（含 `main.js`、`manifest.json`、`styles.css`），可以通过 BRAT 安装或手动复制到 `.obsidian/plugins/moonpub/`。当前插件虽然仍处于实验性阶段，但它现在已经不只是“第三个入口”，而是开始提供一个真正的首页式入口：你可以先点击左侧 MoonPub 图标打开 `MoonPub 首页工作台`，再从里面继续进入当前文章、飞书或照片这些上下文路径；命令面板里的 `打开 MoonPub 首页` 仍然保留为备选入口。插件需要能支持 `moonpub --json doctor` 的 CLI，如果 PATH 里优先命中旧版 `moonpub`，请在插件设置里填写 v0.4.2+ 二进制路径。
