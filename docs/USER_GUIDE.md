# MoonPub 用户使用说明书

> **MoonPub——本地优先的多平台发布工作台：写完文章跑一下，先本地渲染预览；配置对应平台的凭据或生成离线合规包后，可以推到微信公众号草稿箱，也可以面向小红书、视频号、抖音、快手、B 站、YouTube、X（推特）和 Zola 博客准备可发布的成品。发表前仍建议打开平台后台检查草稿。**

---

## MoonPub 是什么

MoonPub 是一个本地优先的多平台发布工作台。它把 Markdown 文章或素材变成可发布的成品：本地完成排版、封面、卡片、合规包和预览；配置微信凭证后可调用微信 API 推送草稿，并通过 Chrome 自动配置部分后台选项；也支持小红书、视频号、抖音、快手、B 站、YouTube、X（推特）与 Zola 博客等发布目的地。所有写操作默认预演，最后一下发表由你点。

当前状态：**Beta / 技术用户可试用**。本地渲染不需要任何凭证；真实推送会触达微信 API；AI 写作相关命令需要你自己的 AI provider key，默认 DeepSeek，也支持 OpenAI。

如果你现在最想先解决“我到底该走哪条路径”，先看 [RECOMMENDED_WORKFLOWS_ZH.md](RECOMMENDED_WORKFLOWS_ZH.md)。那份文档把当前正式主推的三条用户路径单独拆出来了：

- 已有 Markdown 文章 → 本地预览 → 微信草稿
- 飞书秒记 → 草稿 → 预览 → 微信草稿
- 照片素材 → 草稿 → 预览 → 微信草稿

如果你现在更想先解决“MoonPub 到底应该被理解成一个什么产品，而不是一堆命令”，再看 [PRODUCT_WRAP_ZH.md](PRODUCT_WRAP_ZH.md)。那份文档把本地工作台核心、输入工作流层和用户入口层拆开了。

如果你现在其实更在意“第一次到底怎么走最不容易迷路”，直接看 [FIRST_RUN_WALKTHROUGH_ZH.md](FIRST_RUN_WALKTHROUGH_ZH.md)。那份文档把插件首页、飞书、照片和当前文章三种首次入口收成了一条最短体验路径。

如果你现在更在意“这些首次入口到底哪条已经真实打通、哪条证据还不够强”，再看 [FIRST_RUN_AUDIT_ZH.md](FIRST_RUN_AUDIT_ZH.md)。

如果你下一步准备补真实截图、录屏或样例验证，再看 [FIRST_RUN_EVIDENCE_CHECKLIST_ZH.md](FIRST_RUN_EVIDENCE_CHECKLIST_ZH.md)。仓库里也已经补了统一归档位和记录模板：`docs/first-run-evidence/README.md`、`docs/first-run-evidence/NOTES.md`，以及 4 个固定归档目录：`docs/first-run-evidence/homepage/`、`docs/first-run-evidence/feishu/`、`docs/first-run-evidence/photos/`、`docs/first-run-evidence/wechat/`。在仓库根目录运行 `moonpub evidence-status` 可以快速列出缺失证据文件。

如果你想复查 v0.4.2 的发布验证记录，看 [RELEASE_GATE_v0.4.2_ZH.md](RELEASE_GATE_v0.4.2_ZH.md)，或在仓库根目录运行 `moonpub release-check`。它只读本地门禁和证据文件，不触达微信。

---

## 命令会做什么

| 类型 | 命令 | 是否触达外部服务 | 说明 |
|------|------|------------------|------|
| 本地体验 | `init` / `new` / `render` / `preview` / `cover` / `cover-gallery` / `cover-safe-zone` / `health` | 否 | 只读写本地文件；`preview` 打开本机浏览器；`cover --screenshot` 与 `cover-gallery` 需要本机 Chrome；`cover-safe-zone` 只读 PNG、不需要 Chrome |
| 微信推送 | `push` / `update-draft` / `list-drafts` / `delete-draft` | 是，微信 API | 需要 `WECHAT_APPID` / `WECHAT_SECRET`，本机 IP 需在微信白名单 |
| 浏览器自动化 | `login` / `configure` / `ship` | 是，微信后台 + Chrome | 依赖微信后台页面；UI 变化时可能软失败 |
| 多平台发布 | `xhs-package` / `xhs-publish` / `xhs-analyze` / `xhs-keywords` / `xhs-skill-upload` / `channels-package` / `channels-image-post` / `channels-doctor` / `channels-publish` / `douyin-package` / `douyin-publish` / `kuaishou-package` / `kuaishou-publish` / `bili` / `youtube` / `twitter-publish` | 离线包默认不触网；探针 / 显式执行才会 | 离线合规包不登录、不发布；所有写操作默认预演，`--execute` 才真正执行 |
| 博客导出 | `export` | 否 | 写入本地 Zola 博客目录 |
| AI 写作 | `write` / `expand` / `polish` / `ship --ai` | 是，按配置调用 DeepSeek / OpenAI | 默认需要 `DEEPSEEK_API_KEY`；切到 OpenAI 时需要 `OPENAI_API_KEY` |

建议第一次使用先跑本地体验路径：

```bash
moonpub init
moonpub new "我的第一篇文章"
moonpub render Articles/drafts/我的第一篇文章.md
moonpub preview Articles/drafts/我的第一篇文章.md
moonpub cover Articles/drafts/我的第一篇文章.md --style literary
```

---

## 安装

当前公开可下载的二进制见 [Releases](https://github.com/qiaopengjun5162/moonpub/releases)；下面的链接用 `latest` 别名自动指向最新 release，不用手动改版本号。每个压缩包都配同名 `.sha256`，建议先校验再安装。

**macOS / Linux**（推荐）：

```bash
curl -L https://github.com/qiaopengjun5162/moonpub/releases/latest/download/moonpub-macos-arm64.tar.gz | tar xz
sudo mv moonpub /usr/local/bin/
```

macOS Intel 用户把文件名换成 `moonpub-macos-amd64.tar.gz`；Linux 用户换成对应的 `moonpub-linux-amd64.tar.gz` 或 `moonpub-linux-arm64.tar.gz`。

**Homebrew**：
Homebrew 支持还在准备中，当前推荐直接下载 release 或使用 Cargo。

**Windows**：从 [Releases](https://github.com/qiaopengjun5162/moonpub/releases) 下载 zip，解压 `moonpub.exe`，加入 PATH。PR CI 已验证源码构建的 Windows 二进制无凭证路径；已发布 zip 仍建议先按 [WINDOWS_SMOKE_CHECKLIST_ZH.md](WINDOWS_SMOKE_CHECKLIST_ZH.md) 自检。

---

## 配置

在你的文章目录下运行：

```bash
moonpub init   # 生成 moonpub.toml
```

编辑 `moonpub.toml`：

```toml
[articles]
root = "/你的文章目录路径"

[wechat]
appid = "wx..."
author = "你的公众号作者名"
theme = "geek"        # default | warm | dark | geek | geek-black | blueprint | ai-lab | paper | magazine | notebook | classic | forest | sunset | ocean | mono | editorial | zen | newsletter | academic | cyber | letter | mist | gallery | moonlit | porcelain | fieldnote | monokai | dracula | nord | one-dark | gruvbox

[brand]
# 可选：全站默认封面风格。文章没写 cover_style / theme 时用，避免静默落到偏黄的 editorial
cover_style = "geek-black"
# 可选：封面分类小标，文章可用 frontmatter cover_tag 覆盖
# cover_tag = ""

[blog]
# 如果没有博客，删掉这几行即可
kind = "zola"
root = "/你的博客路径"
# category = "随笔"   # 可选；导出到博客时写进分类（不填就不写）

[template]
name = "寻月阁标准结尾"   # 可选；供 configure / ship 自动插入模板

[ai]
provider = "deepseek"      # deepseek | openai
model = "deepseek-chat"    # 可选，默认按 provider 推荐模型
```

设置微信凭证（二选一）：

```bash
# 方式1：环境变量
export WECHAT_APPID=wx***
export WECHAT_SECRET=你的secret

# 方式2：.env 文件（在文章目录下）
echo 'WECHAT_APPID=wx***' > .env
echo 'WECHAT_SECRET=你的secret' >> .env
```

首次使用需要扫码登录一次。后续日常发布应复用 MoonPub 的持久浏览器登录态，不应该每篇文章都重新登录：

```bash
moonpub login
```

如果你不想复用 MoonPub 默认保存的浏览器登录态，而是想用一次性的隔离环境，可以显式加上：

```bash
moonpub login --temporary-profile
```

这个模式会启用临时 Chrome profile，不会读取或写回持久 session，所以通常需要重新扫码。

如果 `configure` / `push` 后的后台自动化在 headless 模式下发现登录态不可复用，会直接提示你先执行 `moonpub login` 或改用 `moonpub configure --headed` 扫码；它不会在不可见浏览器里等待二维码。

---

## 核心流程

### 流程一：已有完整文章 → 推送草稿

```
写 Markdown → ship → 微信草稿箱
```

```bash
moonpub new "我的文章标题"                    # 创建文章模板
# 编辑 Articles/drafts/我的文章标题.md
moonpub render Articles/drafts/我的文章标题.md  # 预览
moonpub preview Articles/drafts/我的文章标题.md # 浏览器看效果
moonpub ship Articles/drafts/我的文章标题.md    # 推进到可人工确认发布
```

`ship` 会调用微信 API 并控制 Chrome，把文章推到草稿箱并移动到 `Articles/ready/`。第一次真实发布前，建议先用 `push --render` 推到草稿箱，再手动检查草稿。

### 流程二：微信读书笔记 → AI 展开 → 发布

```
微信读书划线 → 导入 Obsidian → expand → ship → 微信草稿箱
```

```bash
# 1. 把笔记复制到 Articles/drafts/
# 2. AI 展开（默认需要 DEEPSEEK_API_KEY；也支持改用 OpenAI）
moonpub expand Articles/drafts/且听风吟.md
# 3. 预览
moonpub render Articles/drafts/且听风吟.md
moonpub preview Articles/drafts/且听风吟.md
# 4. 推进到可人工确认发布
moonpub ship Articles/drafts/且听风吟.md
```

### 流程三：一个想法 → AI 写作 → 发布

```bash
moonpub write "写一篇关于《活着》的读书笔记"
# AI 生成文章到 Articles/drafts/
moonpub ship Articles/drafts/写一篇关于活着-的读书笔记.md
```

---

## 命令速查

### 日常使用

| 命令 | 说明 |
|------|------|
| `moonpub new "标题"` | 创建文章模板 |
| `moonpub write "想法"` | AI 从想法生成文章 |
| `moonpub draft-from-inbox Inbox/Feishu/demo.md --preview --no-open` | 从 Inbox 素材生成可编辑草稿，只生成本地预览 HTML，并提示下一步 push 命令 |
| `moonpub draft-from-inbox Inbox/Feishu/demo.md --push` | 从 Inbox 素材生成可编辑草稿，并直接继续执行 `push --render` 推到微信草稿 |
| `moonpub expand notes.md` | AI 展开读书笔记 |
| `moonpub polish draft.md` | AI 润色文章 |
| `moonpub intake feishu minutes.txt --draft --preview --no-open` | 导入飞书秒记，继续生成草稿，并只生成本地预览 HTML |
| `moonpub intake feishu --latest --draft --push` | 导入最近一条飞书妙记，生成草稿后直接继续执行 `push --render` |
| `moonpub intake feishu --minute-token <token>` | 从飞书妙记拉取逐字稿到 `Inbox/Feishu/` |
| `moonpub intake feishu --latest --draft --preview` | 导入我拥有的最近一条飞书妙记，并继续生成草稿和本地预览 |
| `moonpub intake feishu --query <关键词> --draft --preview --no-open` | 搜索飞书妙记、导入第一条结果，并只生成本地预览 HTML |
| `moonpub intake photos photos/day1 photos/day2 --draft --preview --no-open` | 导入一组真实照片到 `Inbox/Photos/`，继续生成草稿，并只生成本地预览 HTML |
| `moonpub intake photos photos/day1 --analyze-images --draft --preview --no-open` | 显式将最多 5 张图片发送给 OpenAI 提取可见信息，再生成需要人工核对的照片草稿 |
| `moonpub ship article.md` | 一键发布全流程 |
| `moonpub ship article.md --ai` | 润色 + 一键发布 |
| `moonpub render article.md` | 渲染 HTML |
| `moonpub preview article.md --no-open` | 只确认本地 HTML 预览文件路径，不打开浏览器 |
| `moonpub cover article.md --style ink` | 生成封面 |
| `moonpub cover-gallery article.md` | 把全部封面风格渲成一张带编号的样张总览图，用来挑风格 |
| `moonpub cover-safe-zone article.md` | 检查封面在公众号横版/方图裁切下会不会切掉标题，写出带裁切框的预览图 |
| `moonpub health writing/articles` | 一次巡检全部文章（硬伤 / 警告分层 + 问题分布），并列出「推了没记发」的稿子；跳过 iCloud dataless 占位符并报告数量 |

飞书链路默认推荐保守模式：先到“可编辑草稿 + 本地预览”，也就是 `intake feishu ... --draft --preview`。只有你显式加 `--push` 时，才会继续执行等价于 `push --render` 的快速路径，把内容推进到微信草稿。

飞书秒记生成草稿时，会优先按 `spoken-note` 口述随记配方组织内容：`theme: mist`，并尽量使用 `intro`、`letter-card`、`summary`、`closing-card`。这条路径更适合保留口语感和现场感，而不是把随口记录强行拔高成长篇观点文。

2026-07-01 已做过一次真实链路验证，不只是单元测试：

- `moonpub --articles "<Obsidian 路径>" --json intake feishu --latest --draft --preview --no-open`
  真实成功返回了 `inbox_path`、`draft_path`、`html_path`
- `moonpub --articles "<Obsidian 路径>" --json intake feishu --latest --draft --push`
  真实成功推进到微信草稿，并在后台自动完成原创/赞赏/留言/创作来源/预览发送，最终返回 `pushed: true`、`stage: "ready"` 和真实 `media_id`

这里也顺手记住两个 CLI 细节：

- 当前入口参数是 `--articles <path>`，不是 `--vault`
- 自动化 / 插件推荐写成 `moonpub --json <command>`；为降低手工使用摩擦，结构化工作流和发现命令也兼容 `moonpub <command> --json`
- 发微信公众号后台预览前，可以先跑 `moonpub wechat-health` 检查浏览器自动化登录态；它不会发草稿，也不会修改后台设置

这些工作流 / 发现命令在 `--json` 下会返回结构化字段，方便脚本、插件和后续 Agent 直接接力，而不是再从纯文本里反解析。推荐把 `--json` 放在子命令前；下面这些命令也接受后置 `--json` 作为兼容写法：

- `doctor`：`command`、`schema_version: "doctor/v1"`、`moonpub_version`、`articles_root`、`config_status`、`capabilities_summary`、`warnings`、`next_step`、`next_command`；只检查本地首次使用环境，不触发微信 API，也不打开 Chrome
- `workspace`：`command`、`schema_version: "workspace/v1"`、`workspace_kind`、`entry_path`、`entry_path_label`、`total_articles`、`stage_counts`、`stages`、`capabilities`、`next_command`、`next_step`、`skipped_dataless`（跳过的 iCloud dataless 占位符数；每个 stage 也带自己的 `skipped_dataless`）
- `workflow-registry`：`command`、`source`、`workflows`；每条工作流包含 `id`、`package`、`status`、`owner`、`safe_start_command`、`next_command`、`user_value`、风险标记、生产边界、证据状态和文档入口，用于插件 / App / Agent 发现正式路径
- `evidence-status`：`command`、`base_dir`、`passed`、`required_count`、`present_count`、`missing_count`、`missing_paths`、`sections`、`next_step`、`next_command`；只检查 v0.4.2 证据文件是否存在，不打开图片、不读取图片内容，也不替代人工脱敏审查；加 `--strict` 时缺少必需证据文件会非零退出，适合 release 脚本或 CI 门禁
- `release-check`：`command`、`release_version`、`repo_root`、`passed`、`checks`、`next_step`、`next_command`；聚合 v0.4.2 release gate 文档勾选状态和证据文件状态；加 `--strict` 时任一 gate 未完成会非零退出
- `wechat-checklist`：`command`、`source`、`boundary`、`sections`、`next_command`、`next_step`；本地只读公众号内容复盘清单，用于在 `preview` 或 `push` 前检查账号定位、选题稳定、标题入口、完读体验和运营红线
- `layout-recipes`：`command`、`guide`、`theme_groups`、`theme_spotlights`、`recipes`；`theme_groups` 适合做主题分组选择器，`theme_spotlights` 会突出 `geek-black` / `blueprint` / `ai-lab` 等重点主题，每个配方包含 `id`、`title`、`best_for`、`themes`、`blocks`
- `layout-audit`：`command`、`html_path`、`passed`、`errors`、`warnings`、`next_step`；用于推微信草稿前检查 HTML 是否含有公众号编辑器高风险标签、属性或 CSS
- `wechat-health`：`command`、`schema_version: "wechat-health/v1"`、`status`、`profile_mode`、`session_file`、`session_file_exists`、`current_url`、`next_command`、`next_step`；用于判断微信公众号浏览器登录态是否还能复用
- `status`：`command`、`schema_version: "status/v1"`、`stages`、`next_command`、`next_step`、`skipped_dataless`；每个 stage 下会带 `stage`、`count`、`files`、`skipped_dataless`，而每个文件项会带 `file`、`slug`、`latest_status`、`latest_detail`
- `check`：`command`、`article_path`、`html_path`、`draft_json_path`、`media_id_path`、`has_markdown`、`has_html`、`has_draft_json`、`has_media_id`、`publishable`、`next_command`、`next_step`
- `preflight`：`command`、`article_path`、`html_path`、`draft_json_path`、`media_id_path`、`passed`、`checks`、`next_command`、`next_step`；用于触达微信 API 前做本地发布质量门，不打开 Chrome
- `preview`：`command`、`article_path`、`html_path`、`opened_browser`、`next_command`
- `push`：`command`、`article_path`、`media_id`、`stage`、`next_step`
- `draft-from-inbox`：`command`、`input_path`、`draft_path`、可选 `html_path`、`action`、`next_command`；加 `--push` 时还会带 `pushed`、`media_id`、`stage`、`next_step`
- `intake feishu ... --draft`：`command`、`inbox_path`、`draft_path`、可选 `html_path`、`action`、`next_command`；加 `--push` 时还会带 `pushed`、`media_id`、`stage`、`next_step`
- `intake photos ... --draft`：`command: "intake-photos"`、`inbox_path`、`draft_path`、可选 `html_path`、`action`、`next_command`；加 `--push` 时也会带 `pushed`、`media_id`、`stage`、`next_step`

如果你现在做的不是直接用 CLI，而是要做插件、App 或 Agent 入口，建议继续看 [AGENT_PROTOCOL_ZH.md](AGENT_PROTOCOL_ZH.md)。那份文档把 `workspace` / `status` / `check` / 动作命令 / `capabilities` 这几层的职责拆开了。

如果你现在做的是产品收口、入口排序或路线判断，也建议一起看 [PRODUCT_WRAP_ZH.md](PRODUCT_WRAP_ZH.md)。那份文档会先把 MoonPub 现在应该怎样被理解讲清楚，再决定入口层要怎么继续补。

除此之外，其它命令的 `--json` 仍是兼容模式的 `{"output":"..."}`。

这里有两种“预览”，不要混淆：

- `moonpub preview`、`moonpub intake feishu ... --draft --preview` 或 `moonpub draft-from-inbox ... --preview` 指的是本地 HTML 预览，用来先检查排版和内容。
- 微信公众号后台的“预览发送到手机”属于 `configure` / `ship` 阶段，是文章已经推入微信草稿后的后台操作。

`--push` 只在已经生成草稿的链路上生效：`draft-from-inbox --push` 或 `intake feishu ... --draft --push`。它会等价执行后续的 `moonpub push <draft.md> --render`，因此和本地 `--preview` 是互斥的；如果你想先人工看一眼、去 AI 味、补图或多改几轮，继续走默认的本地 `--preview` 路径更合适。推入微信草稿后，再和其它文章一样走 `configure` 里的微信公众号后台预览。

如果你的目标是和项目里其它文章完全一致的微信公众号发布节奏，推荐流程是：

1. `intake feishu ... --draft --preview`
2. 人工修改 / `polish` / `humanize`（可选）
3. 确认本地预览没问题后执行 `push --render`
4. 再像其它文章一样执行 `configure` / `ship`
5. 微信公众号后台预览发送到手机
6. 发布

如果你走的是飞书官方秒记链路，也就是 `--minute-token`、`--latest`、`--query` 这几种方式，那么重复导入同一条秒记时会按统一 Inbox 元数据里的 `external_id` 复用并更新原 `Inbox/Feishu/*.md`；飞书当前也会继续保留 `minute_token` 这个来源专属字段，兼容旧文件和来源追踪。后续重复生成草稿时也会复用同一份草稿文件，不再因为“已存在”直接中断。

照片链路现在也有正式入口：`intake photos <文件或目录...>`。默认模式会先把一组真实照片文件归档到 `Inbox/Photos/`，根据文件路径、文件大小和修改时间生成一份尽量实事求是的素材稿，再继续复用 `draft-from-inbox`、`--preview`、`--push` 这一整条后续工作流。若需要基于照片本身的可见信息整理，显式加 `--analyze-images`：它只支持 `[ai] provider = "openai"`，最多发送 5 张 jpg/jpeg/png/webp 图片，单张 8 MiB、合计 20 MiB；结果会写回 Inbox 并标为“需人工核对”，不自动推进微信草稿。

微信公众号归档输入源已经记录为后续方向，但还不是正式命令。若后续实现，第一步只做用户显式提供的公开文章 URL -> `Inbox/WechatArchive/` -> 草稿和本地预览，不默认抓历史列表，也不保存 cookie、`pass_ticket`、`uin` 或 token；安全边界见 [WECHAT_ARCHIVE_WORKFLOW_ZH.md](WECHAT_ARCHIVE_WORKFLOW_ZH.md) 中文 / [WECHAT_ARCHIVE_WORKFLOW.md](WECHAT_ARCHIVE_WORKFLOW.md) English。

Khoj 式本地知识助手已经记录为长期参考，但还不是正式命令。若后续实现，第一步只做 MoonPub 管理目录内的只读搜索，并返回来源文件；不触发微信 API、不打开浏览器、不写回原文。安全边界见 [KHOJ_REFERENCE_ZH.md](KHOJ_REFERENCE_ZH.md)。

Identity Skill 式参考图驱动视觉流程已经记录为长期参考，但还不是正式命令。若后续用于官网、插件首页、本地 App 首屏或封面样张，第一步应先做内容 brief、参考图、素材拆分和视觉 QA 台账；不把 MoonPub 扩成个人网站生成器。安全边界见 [IDENTITY_SKILL_REFERENCE_ZH.md](IDENTITY_SKILL_REFERENCE_ZH.md)。

Ian Handdrawn PPT 式中文手绘解释图流程已经记录为长期参考，但还不是正式命令。若后续用于文章封面或正文解释图，第一步应先做只读配图蓝图，再由用户确认、本地生成资产、生成 contact sheet 做视觉 QA；不默认每篇文章都生图，也不让图像生成成为发布前置依赖。安全边界见 [IAN_HANDDRAWN_PPT_REFERENCE_ZH.md](IAN_HANDDRAWN_PPT_REFERENCE_ZH.md)。

AstrBot 式 README / 产品上手表达已经记录为长期参考，但不是产品转向。若后续用于 MoonPub 对外 README，应优先补入口聚合、支持矩阵、安装路径分层、路线图和反馈路径；不把 MoonPub 包装成聊天机器人框架、模型路由平台或 Web 管理后台。安全边界见 [ASTRBOT_README_REFERENCE_ZH.md](ASTRBOT_README_REFERENCE_ZH.md)。

Horizon 式雷达和日报流水线已经记录为长期参考，但还不是正式抓取或分发能力。若后续增强 `radar`，第一步应先做只读候选排序、去重评分、来源索引和本地日报草稿；不默认后台抓取、邮件群发或自动推进微信草稿。安全边界见 [HORIZON_REFERENCE_ZH.md](HORIZON_REFERENCE_ZH.md)。

### 一次性配置

| 命令 | 说明 |
|------|------|
| `moonpub init` | 创建 moonpub.toml |
| `moonpub login` | 微信扫码登录 |
| `moonpub login --temporary-profile` | 用一次性隔离 profile 登录，不复用已保存 session |
| `moonpub configure moban --headed` | 单独调试微信模板插入 |
| `moonpub configure --temporary-profile --headed` | 用隔离 profile 调试后台自动化 |
| `moonpub configure --headed --evidence-dir docs/first-run-evidence/wechat` | 为 v0.4.2 release gate 保存真实微信后台取证截图，提交前仍需人工脱敏 |
| `moonpub step-test --temporary-profile --headed` | 用隔离 profile 跑完整交互测试链路 |

### AI 功能

| 命令 | 说明 |
|------|------|
| `moonpub write "想法"` | 从零生成（写文章） |
| `moonpub expand notes.md` | 笔记展开（重组内容） |
| `moonpub polish draft.md` | 润色优化（改进表达） |

### `ship` 做了什么

```
cover → render → push API → configure 浏览器 → export 博客
  ↓        ↓         ↓            ↓              ↓
封面截图  排版渲染  推送草稿  自动设置配置项   导出Zola
```

**configure 具体配置项**：

| 步骤 | 状态 |
|------|:--:|
| 原创声明 | ✅ |
| 赞赏 | ✅ |
| 留言 | ✅ |
| 创作来源 | ✅ 个人观点，仅供参考 |
| 预览 | ✅ `configure` 默认自动发送；首次需提供接收微信号，成功后自动记住；未配置时提示并跳过 |
| 合集 | ⏸ 跳过（手动选） |

---

## AI 命令区别

`expand` 和 `polish` 和 `ship --ai` 不是一个东西：

| 命令 | 输入 | 输出 | 用途 |
|------|------|------|------|
| `expand` | 读书笔记碎片 | 完整文章 | 结构性重组 |
| `polish` | 完整文章 | 润色后文章 | 改进措辞 |
| `ship --ai` | 完整文章 | 润色 + 一键发布 | 一键推进到可确认发布 |

**使用建议**：

- 微信读书笔记 → `expand`
- 自己写的草稿 → `polish` 或 `ship --ai`

---

## 封面风格

22 种可选（`warm` / `serif` / `editorial` 偏黄，不推荐；完整清单见 `moonpub layout-recipes`，可先跑 `moonpub cover-gallery article.md` 一次看全部样张）：

```bash
moonpub ship article.md --style clean      # 白底简洁
moonpub ship article.md --style warm       # 暖色
moonpub ship article.md --style ink        # 水墨留白
moonpub ship article.md --style sunset     # 日落暖橙
moonpub ship article.md --style forest     # 森林绿
moonpub ship article.md --style workflow   # 项目工作流：素材 -> MoonPub -> 手机预览
moonpub ship article.md --style literary   # 深色文学风（默认）
moonpub ship article.md --style dark       # 深蓝黑
moonpub ship article.md --style minimal    # 极简
moonpub ship article.md --style serif      # 衬线典雅
moonpub ship article.md --style gradient   # 紫粉渐变
```

**书名笔记有书封图**：微读导入的笔记 frontmatter 里自带 `cover: https://...`，moonpub 会自动下载上传微信作为封面。

**自己指定封面**：在 frontmatter 里加一行：

```yaml
cover: /path/to/your-image.png
```

**不想每篇都写封面风格**：在 `moonpub.toml` 的 `[brand]` 里配一次 `cover_style`，
之后所有没写 `cover_style` / `theme` 的文章都用它。优先级是
`--style` > frontmatter `cover_style` > frontmatter `theme` > `[brand].cover_style` > `editorial`。
建议配一个非黄风格（如 `geek-black`），否则最后的 `editorial` 是暖米褐底、在禁用色系里。
`[brand].cover_tag` 同理是封面分类小标的全站默认值，frontmatter `cover_tag` 可覆盖。
**不写 `cover_tag` 就不渲染小标**：各封面模板不再自带「读书笔记」「READING NOTES」这类写死标签，避免替作者给内容定性。

`moonpub cover article.md --square --screenshot` 会额外出一张 1080×1080 分享方卡，
标题取 frontmatter `cover_title`；字数（4–10 字）、句读标点、疑问式开头会提示但不拦生成。

---

## 文章格式

最小可用文章：

```markdown
---
title: 文章标题
digest: 120字以内的摘要（可选，不填则微信自动抓取；超了 push 会自动截断并加省略号，源文件不变）
tags: [标签1, 标签2]
---

正文内容，标准 Markdown 语法。

## 二级标题

- 列表
- **加粗** *斜体*

> 引用文字

:::intro
开场导语，抓读者注意力
:::

:::summary
结尾总结
:::
```

**Block 模板**（可选）：`:::intro` / `:::callout` / `:::steps` / `:::summary` / `:::book-info` / `:::figure` / `:::checklist` / `:::key-points` / `:::pull-quote` / `:::cover` / `:::letter-card` / `:::scene-card` / `:::closing-card` / `:::compact-links` / `:::photo-grid` / `:::meta-strip` / `:::quote-card` / `:::divider` / `:::concept-card` / `:::emotion-card`

**正文主题**：在 `moonpub.toml` 的 `[wechat].theme` 或文章 frontmatter 里设置 `theme`：

```yaml
theme: classic
```

当前可选：`default` / `warm` / `dark` / `geek` / `geek-black` / `blueprint` / `ai-lab` / `paper` / `magazine` / `notebook` / `classic` / `forest` / `sunset` / `ocean` / `mono` / `editorial` / `zen` / `newsletter` / `academic` / `cyber` / `letter` / `mist` / `gallery` / `moonlit` / `porcelain` / `fieldnote` / `monokai` / `dracula` / `nord` / `one-dark` / `gruvbox`。

其中 `monokai` / `dracula` / `nord` / `one-dark` / `gruvbox` 是移植自经典代码编辑器的深色配色方案，适合技术随笔、极客表达和代码密集型文章；因为是深色底，长文请先在手机上预览确认阅读舒适度。

生活合集、照片记录和私人随笔可以优先试 `moonlit` / `forest` / `porcelain`：`moonlit` 更适合「闲月隐林」这类克制开篇，`forest` 更适合照片和散步留档，`porcelain` 更适合清爽慢读。照片多的时候，可以用 `:::meta-strip` 先交代日期地点，再用 `:::photo-grid` 放两列照片组。

技术文章默认用 `geek` 会更稳妥；如果想要“极客黑”的终端感，可以把正文设为 `theme: geek-black`，封面命令用 `--style geek-black`。系统设计或协议说明可以试 `blueprint`，AI 工程实验和 Agent 工作流可以试 `ai-lab`。

如果你想直接套一组成熟结构，看 [LAYOUT_RECIPES_ZH.md](LAYOUT_RECIPES_ZH.md)：里面按生活随笔、静谧开篇、口述随记、合集开篇、记忆留档、照片记录、日更贴图、读书笔记、技术文章、AI 工程笔记、系统设计复盘、日报周报和透明信源简报给了主题与 Block 组合。透明信源简报适合 AI 早报和官方 release 汇总，重点是每条消息都保留来源链接和可信度，不把 MoonPub 变成后台抓取器。

如果你想先确认文章是否真的适合推进到公众号，可以在排版前跑：

```bash
moonpub wechat-checklist
moonpub --json wechat-checklist
```

它只输出本地清单，不读取文章、不调用 AI、不触达微信。清单会提醒你先看账号定位、选题是否稳定、标题是否像入口、正文是否能读完，以及是否碰到刷量、伪原创、版权和画像污染这类运营红线。

命令行里也可以查看同一份主题分组、重点主题和配方索引：

```bash
moonpub layout-recipes
moonpub --json layout-recipes
```

排版后如果想先做一轮公众号兼容性检查，可以跑：

```bash
moonpub layout-audit article.html
moonpub --json layout-audit article.html
```

普通 Markdown 的标题、首段导语、段落、行内高亮 / 删除线、引用、分割线、带 caption 的图片、表格、无序 / 有序 / 任务列表和三反引号代码块会自动渲染成微信兼容的 inline CSS 排版；需要更强视觉块时再使用上面的 `:::` Block 模板。

---

## 常见问题

### IP 不在白名单

```
errcode=40164: invalid ip
```

→ 去 [微信公众平台 → 基本配置 → IP 白名单](https://mp.weixin.qq.com) 添加 IP。

如果每次错误里的 IP 都不同，说明公网出口或代理节点在变化。先关闭旋转代理或固定稳定出口，再重试并只添加最新的 `current IP`；持续添加旧 IP 不能解决下一次出口变化。

### AI provider 报错

→ 默认走 DeepSeek。去 [platform.deepseek.com](https://platform.deepseek.com) 注册获取 key，写入 `.env`：

```
DEEPSEEK_API_KEY=sk-***
```

→ 如果 `[ai].provider = "openai"`，则改为：

```
OPENAI_API_KEY=sk-***
```

### Chrome 找不到

→ macOS 自带 Chrome。Linux：`apt install chromium-browser`。Windows：自动搜 Program Files。

### 某一步软失败（⚠）

→ 不影响发布。微信编辑器偶尔 UI 变化，加 `--headed` 看具体问题：

```bash
moonpub configure --headed
```

---

## Obsidian 插件

当前仓库里已经有实验性的 Obsidian 插件入口，但它更适合被理解为：

**在 Obsidian 里调用本地 MoonPub CLI 的快捷入口。**

启用后，左侧 Ribbon 会出现 MoonPub 图标，点击即可打开 `MoonPub 首页工作台`。它也会继续注册 9 个命令：

- `打开 MoonPub 首页`
- `查看整体文章池状态`
- `检查当前文章状态`
- `导入最近一条飞书妙记并生成草稿预览`
- `导入最近一条飞书妙记并推进到微信草稿`
- `导入当前图片所在目录并生成照片草稿预览`
- `预览文章`
- `发布到微信公众号`
- `AI 润色后发布到公众号`

安装方式：

1. 先确保本机已经安装好 `moonpub`
2. 把 `obsidian-plugin/` 目录复制到 vault 的 `.obsidian/plugins/moonpub/`
3. 在插件目录里执行 `npm install && npm run build`
4. 回到 Obsidian 启用 `MoonPub`
5. 如有需要，在插件设置中补 `MoonPub 可执行文件路径`、`Articles 根目录` 和 `微信预览接收人`

左侧 Ribbon 图标、`打开 MoonPub 首页` 和 `查看整体文章池状态` 会先调用 `moonpub --json doctor` 做本地可用性诊断，再调用 `moonpub --json workflow-registry` 展示正式工作流、安全起点和风险边界，调用 `moonpub --json evidence-status` 展示 v0.4.2 证据状态，调用 `moonpub --json release-check` 展示 v0.4.2 发布门禁，最后调用 `moonpub --json workspace` 判断整个工作区该走哪条入口、文章池里当前有哪些阶段、下一步推荐先做什么，而不只是查询当前打开文件。

推荐优先点左侧 MoonPub 图标打开首页，命令面板入口作为备选。真实 vault 里其它插件偶尔会影响命令面板列表，Ribbon 入口能让首次使用路径更稳。

插件会用 `moonpub --json doctor` 做最低兼容性检查；如果 PATH 里的 `moonpub` 是旧版本，只能跑 `--help`、不支持 `doctor` / `workspace`，插件会提示升级或让你在设置里填写 v0.4.2+ 二进制路径。本仓库开发时可以直接填 `target/debug/moonpub` 的绝对路径。

如果插件找不到 `moonpub` CLI，或者飞书 / 照片入口缺少 `Articles 根目录`，现在也会打开一个简短的修复工作台，告诉你该安装 CLI、填写可执行文件路径，还是先补 Articles 根目录。

插件现在还会把 `moonpub --json doctor`、`moonpub --json workflow-registry` 和 `moonpub --json workspace` 结果继续展开成一个简短的工作台弹窗，而不是只留一条压缩 Notice。这样用户在 Obsidian 里能更直观看到：

- CLI 是否可用
- Articles 根目录和本地配置状态
- 当前正式工作流、安全起点和风险边界
- v0.4.2 证据状态、缺失数量和部分缺失路径
- v0.4.2 发布门禁状态、未完成 gate 和下一步命令
- 当前推荐入口
- drafts / ready / published 的阶段数量
- 推荐下一步命令
- 哪些能力会联网或打开 Chrome

正式工作流区域现在也会把契约变成可点击的安全入口：当前文章会先检查或预览，飞书和照片会先生成草稿与本地预览；`wechat-draft` 只提示边界，不会从首页直接推进到微信草稿。

这个工作区工作台现在也开始更像插件首页，而不只是状态面板。你也可以直接从里面继续点：

- 检查当前文章
- 预览当前文章
- 导入最近飞书妙记
- 导入当前图片目录

插件首页现在还会根据你当前打开的内容给出更贴近上下文的推荐：

- 打开的是 Markdown：更推荐先检查当前文章
- 打开的是图片：更推荐先导入当前图片目录
- 没有打开文件或打开的是别的文件：会提示你先回到更合适的入口

它现在还会把“第一次建议步骤”直接列出来，把“当前更适合走哪条路径”再往前推进一层，变成“现在建议你先做什么、再做什么、最后再做什么”。

`检查当前文章状态` 打开的当前文章工作台现在也提供继续操作按钮：可以复制下一步命令、直接预览当前文章、执行 `preflight` 发布前检查；当 HTML 已经存在时，可以执行 `layout-audit` 排版审计；当 `draft.json` 已经存在时，也可以显式选择推进到微信草稿。排版审计和发布前检查都只读本地产物，不触发微信 API；审计结果弹窗里可以再手动打开 HTML 预览；微信动作仍然不会自动触发，点击前会继续走发布前风险提示。

如果你不是从现有 Markdown 开始，而是从飞书妙记起步，插件现在也开始提供两条素材入口：

- `导入最近一条飞书妙记并生成草稿预览`
- `导入最近一条飞书妙记并推进到微信草稿`

它们分别直连：

- `moonpub --articles <path> --json intake feishu --latest --draft --preview`
- `moonpub --articles <path> --json intake feishu --latest --draft --push`

前者更适合作为默认保守路径，后者更适合作为显式快速路径。这样你在 Obsidian 里不必先切回终端，也能直接起飞书主推工作流。

两条飞书路径都会先弹出确认窗口。它会明确说明：完整飞书转写将发送到当前配置的 AI provider 生成草稿；默认预览路径不触达微信公众号或 Chrome，快速路径则会继续创建微信草稿。

导入完成后插件会先展示结果工作台；点击“打开草稿”才会切换到生成的 Markdown。这样草稿、HTML 预览和推荐下一步不会因自动切换标签页而消失。

飞书入口执行完成后，插件现在还会继续打开一个“飞书结果工作台”弹窗，专门展示：

- Inbox 路径
- Draft 路径
- 本地 HTML 预览路径
- 是否已经推进到微信草稿
- 推荐下一步动作

而且这个结果工作台现在已经不是纯展示页了。你可以直接从里面继续：

- 打开草稿
- 检查草稿
- 预览草稿
- 复制下一步命令
- 发布前检查
- 排版审计（仅当这次已经生成本地 HTML 预览）
- 继续推进到微信草稿

发布前检查会调用 `moonpub --json preflight <draft.md>`，聚合检查本地产物、排版审计和 `.media_id` 状态；排版审计会调用 `moonpub --json layout-audit <html>`，只检查本地 HTML 的公众号编辑器兼容风险。这两个动作都不触发微信 API，也不会自动打开浏览器；审计结果弹窗里可以再手动打开 HTML 预览。这样这条链路在插件里不再只是“跑完一条命令”，而是开始变成一个更像工作流结果页的入口。

照片链路现在也开始有第一条正式插件入口：`导入当前图片所在目录并生成照片草稿预览`。

它适合你当前已经在 Obsidian 里打开一张图片，希望直接把“这张图片所在目录”当成一批生活素材整理成草稿的场景。插件会继续调用：

- `moonpub --articles <path> --json intake photos <当前图片所在目录> --draft --preview`

然后和飞书一样先展示结果工作台；你可以显式打开草稿，再继续检查和预览。

在执行前，照片入口也会要求确认。当前版本只把图片文件路径、文件名、大小和修改时间写入 Inbox 并发送这份素材清单给 AI provider，图片像素不会上传；默认路径不会触达微信公众号或 Chrome。需要图像内容理解时，单独选择 `视觉分析当前图片目录并生成照片草稿预览`，并在第二个确认窗口核对上传范围和 OpenAI-only 限制。

`检查当前文章状态` 现在也会把 `moonpub --json check <article.md>` 结果展开成当前文章工作台，而不是只显示一行 `publishable / html / draft_json / media_id / next`。这样你在 Obsidian 里能直接看到：

- 当前是否已经可继续发布
- Markdown / HTML / `draft.json` / `media_id` 是否齐全
- 相关产物路径
- 当前文章是否显式配置正文 `theme`，以及最终实际使用哪套 `effective_theme`
- 当前最推荐的下一步动作

如果当前文章没有显式 `theme`，工作台会直接展示它最终继承的是 `moonpub.toml` 的 `[wechat].theme` 还是默认 `theme: default`；它也会根据 `effective_theme` 提供“复制当前 theme”和“复制匹配封面命令”。技术文章想走极客黑时，可以直接点“复制极客黑 theme”，再粘到文章 frontmatter。

插件现在还会在执行“发布到微信公众号”前，先用 `moonpub --json capabilities` 做一层轻量提示：

- 这次操作会不会联网
- 会不会打开或控制 Chrome
- 通常依赖哪些环境变量或配置项

这个提示不会只因为 Obsidian 进程里没看到 `WECHAT_APPID` / `WECHAT_SECRET` 就直接拦住你。因为 MoonPub CLI 自己还会继续读取项目 `.env` 和 `~/.moonpub.env`，最终是否能发布成功，以 CLI 的真实运行结果为准。插件调用开发构建时会以仓库根目录为工作目录；调用正式二进制时会以 Articles 根目录为工作目录，所以 AI 和微信凭据都不必复制到插件设置。

第一次点"发布到微信公众号"时，如果还没有配置预览接收人，插件会弹出阻塞式引导窗口让你直接填写个人微信号（保存到插件设置，并通过 `WECHAT_PREVIEW_TO` 传给 CLI），不需要回终端跑 `test-yulan`；也可以选择"跳过预览直接发布"，本次只推草稿和配置后台、不发手机预览。

推荐第一次先用：

- 左侧 MoonPub 图标，或 `打开 MoonPub 首页`
- 如果你从飞书素材开始：`导入最近一条飞书妙记并生成草稿预览`
- 如果你从照片素材开始：先打开一张图片，再执行 `导入当前图片所在目录并生成照片草稿预览`
- `检查当前文章状态`
- `预览文章`

确认本地排版没问题后，再执行：

- `发布到微信公众号`

现在第一步里的左侧 MoonPub 图标和 `打开 MoonPub 首页` 已经开始承担“插件首页”的角色。实际使用时，你完全可以先点它，再从工作台里继续进入飞书、照片或当前文章路径。

插件详细说明和边界见：

- [../obsidian-plugin/README.md](../obsidian-plugin/README.md)

---

## 更多

- [GitHub](https://github.com/qiaopengjun5162/moonpub)
- [上手教程](GETTING_STARTED.md)
- [首页](https://paxonqiao.com/moonpub/)
- [问题反馈](https://github.com/qiaopengjun5162/moonpub/issues)

---

> MoonPub — 本地优先的多平台发布工作台。
插件现在还会把 `moonpub --json doctor`、`moonpub --json workflow-registry` 和 `moonpub --json workspace` 结果继续展开成一个卡片化的工作台弹窗（`moonpub-card` + `moonpub-action-row`），从上到下依次展示“当前文件”“工作区概览”“推荐下一步 + 首次建议”“工作流”“v0.4.2 证据/门禁”“操作入口”“触达微信提醒”，而不是只留一条压缩 Notice。这样用户在 Obsidian 里能更直观看到：
