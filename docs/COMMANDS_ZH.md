# MoonPub 命令参考

每个 `moonpub` 命令的 flag 级参考。一行一命令的紧凑表在 [README_zh.md](../README_zh.md)；
命令自身的帮助页直接用：

```bash
moonpub help             # 按分组看命令列表
moonpub help <command>   # 单命令用法与说明
moonpub help errors      # 全部 error/v1 错误码与示例下一步
moonpub --json help      # 机器可读命令注册表（help/v1）
moonpub --json help errors  # 机器可读错误码注册表
```

下面的命令全集以 `src/help.rs`（唯一真相源）为准，测试会保证本文件、
两份 README 和注册表不漏命令。

## 全局 flag（放在命令前面）

```
--articles <path>    存放 Articles/ 的工作区根目录（默认当前目录）
--config <path>      配置文件（默认 <root>/moonpub.toml）
--json               机器可读输出
```

配置发现与参数顺序无关：未显式给 `--config` 时，先在工作区根目录找
`moonpub.toml`，再从所有「像路径」的参数逐个向上找（真实存在的路径优先）。
flag 的值（`render --author Alice a.md`）、子命令名（`intake photos --draft
a.jpg`）都不会被当成查找锚点，因此把 flag 挪到文章前面不会静默改变作者或主题。

## 快速上手

```
moonpub init [moonpub.toml] [--yes]   创建示例 moonpub.toml
moonpub doctor                        检查首次使用前的本地环境
moonpub workspace                     概览工作区并推荐下一步命令
moonpub status                        列出 drafts / ready / published 中的文章
moonpub help [<command> | errors]     命令列表、单命令用法或错误码清单
moonpub version                       显示版本号
```

`init` 在终端里会进入交互向导；加 `--yes`（或 stdin 非交互）时直接写默认示例配置、
不等待输入。它永远不会覆盖已存在的 `moonpub.toml`。

`status` 每篇文章打印一行**工作区相对路径**（`Articles/drafts/<slug>.md`），
可以原样粘进下一条命令；状态标注（如 `[rendered] ok`）跟在路径后面、空一个空格，
所以「第一个空白前的 token」永远是一个合法参数。已经推到草稿箱的文章，这一行还会
多带一段 `media_id: <id>`——`update-draft` / `delete-draft` 就用这个 id，而它是
工具生成的，屏幕上没有第二处能给出它。这个 id 每次都从 `<slug>.media_id` 读，
**不看状态日志**：日志是追加的，先 `push` 再 `render` 的话，只看最新一条就会把
「文章已经躺在微信草稿箱里」这件事整个藏起来。末尾的 `next:` / `step:` 与
`status --json` 的 `next_command` / `next_step` 同源，空工作区时指向
`moonpub new`。

iCloud vault 里未下载到本机的占位符（`SF_DATALESS`）会被跳过而不是读取；有跳过
的阶段会打印 `⚠ skipped N iCloud dataless files (not downloaded)`，同样数量也体现在
`status --json` / `workspace --json` 的 `skipped_dataless` 字段（恒存在，没跳过时为
`0`）。

这套写法是全命令统一的：`new`、`render`、`check`（文本与 JSON）、`preview`
（文本与 JSON）、`preflight`、`push` 印工作区内的路径时都是这个相对形式，
所以同一篇文章在每条命令、两种输出模式下只有**一个**字符串。工作区外的路径
（用户显式指定的别处文章）原样保留绝对形式——裁成一串 `../..` 只会更难核对。

## 写作

```
moonpub new <title> [--template tutorial]
                                      创建带 frontmatter 模板的新文章；
                                      --template tutorial 套用图文教程骨架
                                      （定位、前置条件、带预期与兜底的分步、
                                      三列排错表、FAQ 与附录）
moonpub quote <一句话> [--source <出处>] [--photos <文件夹>]
                    [--cover <图片>] [--heading <书名>] [--subheading <作者>]
                                      把一句话做成短文（逐字保留，不编造出处）；
                                      --cover 用你给的那一张图同时派生 1175×500 封面
                                      缩略图和 480×480 文内题头图；
                                      --heading / --subheading 是文内书名行和作者行，
                                      原样写入，绝不由标题推导；
                                      --photos 在引文后附一个只写事实的照片合集；
                                      纯文字引文自动带 `layout: quote`（固定书摘版式）
moonpub memoir <dir> --name <合集名> [--out <目录>]
                                      把文件夹里的照片做成回忆录文章（读拍摄时间，只写事实）
moonpub write <idea>                  从想法生成文章（AI）
moonpub expand <article.md> [--suggest]
                                      把读书笔记展开成完整文章（AI）
moonpub polish <article.md> [--suggest]
                                      AI 润色 + 去 AI 味
moonpub apply-suggestion <建议稿.md> [--confirm]
                                      离线审阅建议 diff，仅显式 --confirm 才写回
moonpub humanize <article.md>         离线去除 AI 写作痕迹
moonpub draft-from-inbox <inbox.md> [--preview] [--no-open] [--push]
                                      从 Inbox 素材生成可编辑草稿
```

`write` / `expand` / `polish` / `draft-from-inbox` 需要 AI API key
（`DEEPSEEK_API_KEY` 或 `OPENAI_API_KEY`）；`humanize` 完全离线，会直接删掉套话过渡词（`总而言之` / `综上所述`，不换皮成另一个套话），通用结论连同句末标点一起删，并在破折号收敛后做最终逐行标点清理（保留缩进、列表与 `---` 分隔线）。
`draft-from-inbox` 默认推荐 `--preview` 保守路径；只有显式 `--push`
才快进到微信草稿推送。

每条 AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` /
`ship --ai`）都会在落盘文件的 frontmatter 里强制写入 `ai_generated: true`：已有声明
会被改回 `true`，没有 frontmatter 就补一段。声明由命令自己写，不靠模型在回复里
自报，所以产物不需要手工加 `--ai` 就会触发下游门禁（例如 `xhs-longform --execute`）；
`photo-vision` 只向 Inbox 文件追加核对段，不打这个标。

`draft-from-inbox` 还会在草稿 frontmatter 里留下最小处理记录：`draft_from`（相对
Inbox 路径）与 `draft_action: draft-from-inbox`，并复制 Inbox 已有的来源定位字段
（`source`、`source_title`、`external_id`、`source_url`、`original_file`、
`captured_at`、`minute_token`），草稿已有同名键时不覆盖、Inbox 没有的值不编造；不引入
数据库。`moonpub draft-audit <article.md>` 读同一组定位字段检查 `source_provenance`，
这些元数据在 `--suggest` / `apply-suggestion` 链路中会保留。

`polish --suggest` / `expand --suggest` 是保守的可审查路径：复用同样的 AI 提示和通道，
但**不覆盖** `<article.md>`，改写为 `<stem>.suggestion.md`（带 `ai_generated: true` 与
`suggestion_for` / `suggestion_action` / 原文 SHA-256 `suggestion_base_hash`）和
`<stem>.suggestion.diff`（确定性统一 diff，3 行上下文；超过 1500 行退成整文件替换清单）；
已有建议产物存在时直接拒绝、不静默覆盖。`apply-suggestion <建议稿.md>` 默认离线只读：
校验元数据与目标原文指纹，展示 diff 预览而不写文件；只有 `--confirm` 才在原文未变的
前提下把人工审阅后的正文写回（去掉三条建议元数据键），并写入 `ai_reviewed: true`
作为人工确认声明，建议稿与 diff 保留作证据。程序检查不构成事实或合规背书；平台 AI
声明与发布前手机预览人工确认仍不可省。

AI 调用失败报的是 AI 通道自己的错，不再是「推送失败」：`[ai] provider` 写了不
支持的名字是 `ai_config_invalid`（退出码 78，`moonpub doctor` 的 `ai_status:`
一行会提前说破），key 没设是 `missing_env_var`（退出码 78，直接点明变量名），
provider 拒了这次请求是 `ai_request_failed`，消息里带的是平台在状态体里自己写的
那句话（`error.message`，有 `code` 再附 `(code: …)`）。那段正文是不可信的服务端
文本，进终端前会去标签、截到 200 字符、过一道 URL 凭据脱敏。平台把回答切一半的
情况（`finish_reason` 是 `length` 或 `content_filter`）报 `ai_output_truncated`
且不写任何文件：这几条命令拿到结果就直接覆盖原文，半截文章是数据丢失，不是初稿。
报错里同时给出 moonpub 带上去的输出上限和平台报的实际产出 token 数。平台回
HTTP 200 但正文为空（或只有空白字符）同样当失败，报 `ai_request_failed` 且不
落盘——它说自己讲完了、却一个字都没给，而这几个出口拿到空串就是清空文件。这条
判据挂在通道出口，六条消费路径（含 `draft` 那条会覆盖已有草稿）都拿不到空正文。
每次成功的调用往 **stderr** 打一行回执（`ai: model=… finish=stop tokens a+b=c`），stdout 契约
不变；平台没告诉我们的字段直接不印，不会写成「未知」。

`new <title>` / `write <idea>` 接受自由文本：命令后的所有词会用空格拼成完整标题 ，
所以 `moonpub new 我的 第一篇 文章` 不加引号也能保留整句。未知 flag 会报错，
不会混进标题；后置 `--json` 仍然兼容。`help` 最多接受一个主题，多余参数会被拒绝 。

`new` 的 `--template` 只有 `default` 与 `tutorial` 两个值：前者保持原来的
`:::intro` / `:::summary` 空白骨架，后者套用《图文教程制作指南》的骨架（见
`docs/TUTORIAL_GUIDE_REFERENCE_ZH.md`）。拼错的名字与重复的 `--template` 都报错，
不会静默退回默认模板。

## 渲染与审阅

```
moonpub render <article.md> [--author <name>] [--thumb <media_id>]
                                      生成 <slug>.html 和 <slug>.draft.json
moonpub check <article.md>            检查文章包 md / html / draft.json 三件套
moonpub draft-audit <article.md>      只读草稿自检：来源可追溯、AI 复核标记与产物齐全
moonpub preflight <article.md> [--strict] [--links]
                                      发布前本地只读质量门：三件套 + 排版审计 + 下一步
moonpub health [<目录>] [--strict]    一次巡检全部文章；列出「推过但没记发表」的草稿
                                      （跳过 iCloud dataless 占位符并报告数量）
moonpub layout-audit <html>           检查微信 HTML 的编辑器兼容风险
moonpub layout-recipes                列出排版配方和推荐主题
moonpub preview <article.md> [--no-open]
                                      在浏览器打开本地 HTML 预览
moonpub cover <article.md> [--style <name>] [--screenshot] [--square]
                                      从文章 frontmatter 生成封面；
                                      --square 用 cover_title 出 1080×1080 分享方卡
moonpub cover-gallery <article.md> [--out <png>] [--styles a,b] [--cols <n>]
                                      把所有封面风格渲成一张样张总览图
moonpub cover-safe-zone <article.md> [--out <png>]
                                      检查封面在公众号三种裁切下是否切掉内容
moonpub cards <article.md> [--png] [--style <name>]
                                      把文章拆成小红书式竖版卡片；
                                      默认只出 card-plan + publish-copy，
                                      --png 用本机 Chrome 截 1080×1440 出 <slug>.cards/
                                      （01 恒为封面，摘要里的 `cards: N` 是内页数）
                                      --style classic|sunset|ocean|midnight 选卡片配色
                                      （默认 classic 保留浅色网格 + 文章 theme 主色）
                                      装不下则整轮硬失败（退出码 65）：逐张报实测溢出像素，
                                      并删掉残图与上一轮的 manifest.json
moonpub photo-article --src <目录> [--src <目录2>] --out <目录> [--group day|night] [--gps-precision N] [--titles-file f.json] [--dry-run]
                                      按拍摄时间分组；图注只写事实，附素材来源清单
```

### 小红书合规包生成与自动发布（有风险，见说明）

```
moonpub xhs-package <归档目录> --out <目录> [--article index.md] [--titles 标题一|标题二] [--title-base 标题] [--copy-file 文案.txt] [--tags 夜拍|星空] [--fit keep|fill|pad] [--max-images N] [--bg #rrggbb] [--cards <slug>.cards] [--allow-terms 微信|公众号] [--ai] [--confirm-inducement-risk]
                                      本地打包：jpeg/png/webp 统一转 jpg，正文日期必须来自图注事实，不登录不上传
                                      （文案扫导流/联系方式红线，含不带协议头的裸域名）
                                      --cards 把图源换成 `cards --png` 的卡片目录（不需要 assets/）
                                      --ai 标记内容含 AI 生成成分：写 compliance.json.ai_generated 与
                                      每篇 checks.json.ai_declaration_required，README 补「已勾选平台 AI 声明」
                                      清单；xhs-publish --execute 会拒绝该包（治理公告禁止 AI 生成内容
                                      自动发布），请人工在小红书 App 内发布并勾选 AI 声明；
                                      --article 文件的 frontmatter `ai_generated: true` 不传 --ai
                                      也写同一份声明（图文 / 卡片 / 视频包都读）

moonpub channels-package <video.mp4> --out <目录> [--copy-file 文案.txt] [--allow-terms a|b] [--ai]
                                      本地视频号合规包：ffprobe 校验真实规格
                                      （3s–8h、≤2GB、宽高比 0.33–3.0、禁 GIF/HDR；H.265/低分辨率为提醒），
                                      文案扫导流/联系方式红线（含裸域名）；compliance.json 另写非阻断
                                      `copy_risk` 段，`channels-publish --execute` 对 high-risk 命中在开浏览器前
                                      拒绝；--ai 写 compliance.json.ai_declaration_required=true 并在
                                      README 的 SOP 补「已勾选平台 AI 声明」步骤，channels-publish
                                      --execute 对 AI 声明包同样在开浏览器前拒绝；不登录不上传不发布。

moonpub channels-image-post <图片目录> --out <目录> [--copy-file 文案.txt] [--title-file 短标题.txt] [--allow-terms a|b] [--ai]
                                      本地视频号图文动态合规包：吃 `cards --png` 产物（按 manifest 顺序）
                                      或普通图片目录；硬校验 ≤18 张、宽高比 0.33–3.0、禁 GIF；
                                      20MB/文案/短标题只提醒（官方未公布或数值冲突）。
                                      文案与短标题扫导流红线（含裸域名）；compliance.json 另写非阻断
                                      `copy_risk` 段（文案 + 短标题），`channels-publish --execute` 对
                                      high-risk 命中在开浏览器前拒绝；--ai 写
                                      compliance.json.ai_declaration_required=true 并在人工复核
                                      清单补「已勾选平台 AI 声明」项，channels-publish --execute 对
                                      AI 声明包同样在开浏览器前拒绝；图片内容需人工复核；不登录不上传不发布。

moonpub xhs-publish <package-dir> --note <note-01> | --all [--execute] [--probe] [--headed] [--temporary-profile] [--article <article.md>]
                                      发布合规包里的图文笔记；默认只预检不发布
                                      同一份内容或同一份源素材发过、或 24 小时内已达上限（默认 2 篇）会被台账拦下
                                      --execute 遇到 ai_generated 或 copy_risk high-risk 命中会在开浏览器前拒绝

moonpub xhs-analyze [--limit N] [--headed] [--temporary-profile]
                                      只读诊断自己账号的笔记：观看 / 点赞 / 收藏 / 评论 / 分享、
                                      发布时段分布、标题长度分桶

moonpub xhs-skill-upload <skill-dir-or-zip> [--name <name>] [--skill-id <id>] [--intro <text>] [--details <text>|--details-file <file>] [--version <ver>] [--tag <tag> ...] [--execute] [--headed] [--temporary-profile]
moonpub xhs-longform <article.md> [--title <text>] [--desc <text>] [--tags <a,b>] [--ai] [--execute] [--headed] [--temporary-profile]
moonpub douyin-article <article.md> [--title <text>] [--summary <text>] [--tags <a,b>] [--cover <img>] [--head-image <img>] [--music <keywords|auto|none>] [--execute] [--confirm-publish] [--headed]
                                      把本地 Agent Skill（含 SKILL.md 的目录或 .zip）上传到
                                      小红书 RedSkill；默认预演，只做本地校验与打包；
                                      --execute 才打开真实上传页并点发布，成功只认页面 toast，
                                      不声称审核通过或已上架。
```

### 快手合规包（全程离线，由人发布）

```
moonpub kuaishou-package <素材目录> --out <目录> [--title 标题] [--caption-file 文案.txt] [--tags a|b] [--max-images N] [--ai]
                                      本地打包：manifest.json 的 publish_action 恒为 none，
                                      另出 caption.txt / checks.json / README.md 与清洗后的 assets/
                                      不登录、不上传、不发布；图片转 jpg 并剥掉 EXIF/GPS，
                                      视频只复制并记 SHA-256、绝不转码。--ai 写 checks.json
                                      ai_declaration_required=true 并在 README 加 AI 声明条目；
                                      kuaishou-publish --execute 对该包在开浏览器前硬拒（预演照常规划）。
                                      外链（含裸域名）/联系方式/坐标（含裸经纬度数值对）命中即检查不通过；
                                      日期只标注需人工核实。checks.json 另写非阻断 `copy_risk` 段
                                      （扫 caption.txt）；`kuaishou-publish --execute` 对 high-risk 命中在
                                      开浏览器前拒绝（记录与重扫即将填入的 description 去重合并），
                                      notice 级只警告。
```

### 抖音合规包（离线）

```
moonpub douyin-package <素材目录> --out <目录> [--title 标题] [--caption-file 文案.txt] [--tags a|b] [--music 关键词] [--max-images N] [--ai]
                                     本地打包抖音图文：manifest.json 的 publish_action 恒为 none，
                                     另出 caption.txt / checks.json / README.md 与清洗后的 assets/。
                                     不登录、不上传、不发布；图片转 jpg 剥掉 EXIF/GPS，视频只复制记 SHA-256。
                                     图片张数/大小取抖音一手接口口径（≤30 张 / ≤20MB）；
                                     标题超过 20 个字符判检查不通过（2026-12-16 编辑器提示
                                     「标题内容仅支持20 个字符」）；--music 按内容指定音乐搜索词写入
                                     manifest.music（缺省时发布侧从默认/热门列表选第一首）；
                                     正文/话题数仍取第三方口径交集并标注来源。
                                     外链（含裸域名）/联系方式命中即检查不通过；日期只标注需人工核实。
                                     checks.json 另写非阻断 `copy_risk` 段（扫 caption.txt）；
                                     `douyin-publish --execute` 对 high-risk 命中在开浏览器前拒绝
                                     （记录与重扫标题/caption.txt 去重合并），notice 级只警告。
                                     --ai（或 --article frontmatter ai_generated: true）写 checks.json
                                     ai_declaration_required=true，douyin-publish --execute 在开浏览器前硬拒
                                                                          （AI 拒绝优先于文案高危词拒绝；预演与 --probe 仍可跑并多打印一行警告）。
```

### 抖音浏览器填表（停在发布前）

```
moonpub douyin-publish <合规包目录> [--execute] [--probe] [--confirm-publish] [--headed] [--article <article.md>]
                                     只接受 checks 通过的 douyin-package/v1 包；标题超过 20 个字符在开浏览器前拒绝。
                                     生成计划前对实际要填的 caption.txt 与标题重扫硬禁词（二维码/收款码/外链/裸域名等），
                                     打包后手改包内文案也拦得住；xhs-publish / channels-publish / kuaishou-publish 同理。
                                     --execute 遇到 `checks.json.copy_risk` 记录或重扫标题/caption.txt 发现的
                                     high-risk 广告法命中，在开浏览器之前直接拒绝（记录与重扫去重合并）；
                                     notice 级只警告。checks.json.ai_declaration_required=true（AI 声明包）同样在
                                     开浏览器之前直接拒绝（AI 拒绝优先于文案高危词拒绝）；预演与 --probe 仍可跑，
                                     文本多打印一行「警告：…」；请人工在抖音创作者中心发布并勾选平台 AI 声明，
                                     或确认素材并非 AI 生成后重新打包（不要带 --ai）。
                                     默认只规划、不开浏览器；--probe 只读诊断登录态/版式，不填不点，
                                     截图落 <包>/publish-log/；--execute 用独立 Chrome profile 打开
                                     creator.douyin.com，切图文 tab、上传图片（页面内失败重试）、
                                     填标题/正文（逐段输入 + 真实回车键）、逐个把话题确认为真标签，并软失败地
                                     设置自主声明/音乐（manifest.music 或默认/热门第一首）/关联热点（从标题、
                                     话题、正文派生最多 3 个搜索词，优先匹配当前可见的平台热榜；MOONPUB_DOUYIN_HOT_TOPIC
                                     可指定单个词）/合集，**停在发布前**（封面保留默认第一张图，不点「编辑封面」）；
                                     默认无头运行（不开可见窗口）；加 --headed 才显示窗口，便于观察或首次扫码登录，
                                     无头模式缺登录态会快速失败并提示加 --headed；--confirm-publish（需同时给
                                     --execute）才进入发布分支：发布前先校验 URL / 标题 / 每段正文，
                                     发布按钮文案硬闸、点发布、最多 5 分钟等
                                     短信/设备验证（绝不自动解）、按标题核验内容管理页，但无平台侧证据时
                                     回执绝不宣称已发布。遇验证码/频控立即停并保留现场。
                                     选择器集中在源码常量、来自 2026-08-28 真机记录与 2026-12-15/16/17 真机校准，
                                     首次使用先跑 --probe。
```

### 快手浏览器填表（停在发布前）

```
moonpub kuaishou-publish <合规包目录> [--execute] [--confirm-publish] [--probe] [--headed] [--article <article.md>] [--music <关键词|auto|none>] [--hotspot <关键词|auto|none>] [--declare <声明>]
                                     只接受 checks 通过的 kuaishou-package/v1 包
                                     （publish_action=none、passed=true、forbidden_is_hard_gate）。
                                     --execute 遇到 `checks.json.copy_risk` 记录或重扫即将填入的
                                     description 发现的 high-risk 广告法命中，在开浏览器之前直接拒绝
                                     （记录与重扫去重合并）；notice 级只警告。
                                     checks.json.ai_declaration_required=true（AI 声明包）同样在开浏览器之前直接拒绝
                                     （AI 拒绝优先于文案高危词拒绝；--declare 内容为AI生成 不豁免这道闸）；
                                     预演与 --probe 仍可跑并多打印一行「警告：…」；请人工在快手创作者中心发布并勾选
                                     平台 AI 声明，或确认素材并非 AI 生成后重新打包（不要带 --ai）。
                                     默认只规划、不开浏览器；--probe 只读诊断登录态/版式，不填不点，
                                     截图落 <包>/publish-log/；--execute 用独立 Chrome profile
                                     （kuaishou-chrome-profile）打开 cp.kuaishou.com，切图文 tab
                                     （或上传单条视频）、带重试上传素材、填描述（标题 + 正文 +
                                     最多 3 个话题），**停在发布前**。默认无头运行（不开可见窗口）；加
                                     --headed 才显示窗口，便于观察或首次扫码登录，无头模式缺登录态会
                                     快速失败并提示加 --headed。填完后可选设置项（各自软失败并打印原因；
                                     音乐与热点不传时默认启用）：--music 按关键词搜索音乐并添加第一条结果
                                     （`auto` / 根据内容 / 自动——默认：从标题、话题、正文提取最多 3 个搜索词，
                                     全找不到时回退到音乐抽屉默认列表第一首热门音乐；`none` / `off` 关闭音乐）；
                                     --hotspot 关联第一条匹配热点（`auto`——默认：按内容最多试 3 个关键词，
                                     优先匹配当前热榜的话题/ASCII 词/4 字以上公共子串，打印当前热榜，
                                     3 次都无匹配就不关联；`none` / `off` 关闭热点关联）；
                                     --declare 从 内容为AI生成 / 演绎情节，仅供娱乐 / 个人观点，仅供参考 /
                                     素材来源于网络 中唯一匹配并选作者声明（如 --declare 个人观点）。
                                     --confirm-publish（需同时给
                                     --execute）才进入发布分支：发布按钮文案硬闸、点发布、最多
                                     5 分钟等短信/设备验证（绝不自动解）、确认 AntD 确认弹窗、
                                     按标题核验视频管理页，但无平台侧证据时回执绝不宣称已发布。
                                     封面/合集/定时发布不自动改。选择器来自第三方开源实现
                                     （dreammis/social-auto-upload、huiguyy/kuaishou-fill）+ 2026-12-16
                                     真机校准（图文链路：上传 / 填描述 / 点发布 / 视频管理页核验
                                     已跑通，新版点发布后直接跳管理页、无弹窗时不再盲点确认；视频链路
                                     未真机校准）——首次使用先跑 --probe。
```

行为说明：

- `xhs-analyze` 是只读命令：只打开笔记管理页、滚动列表、读后台返回的指标，
  不点任何发布 / 编辑 / 删除控件，不发任何互动。列表接口是签名接口——页内裸
  `fetch` 同一 URL 返回 406（2026-12-13 实测）——所以实现是让页面自己发请求、
  用 CDP 读响应体。`--limit N` 是篇数不是页数（页面每次请求 10 篇）；读到够数
  或连续两次滚动没等到新页就收手。单篇深度指标（曝光、封面点击率、小时曲线）
  在另一个签名接口里，页面入口没验出来，所以本命令不提供。

- `xhs-skill-upload` 默认预演（不打开浏览器、不联网）：校验本地 skill 目录或
  `.zip`（根目录 `SKILL.md`、字段长度、单文件 10MB / 总大小 30MB、页面 8 个
  场景标签）并打印提交计划。目录会在本地打成确定性 stored zip（固定时间戳、
  条目排序、跳过 `.git` / `__MACOSX` / `__pycache__` / `.pytest_cache` /
  `.mypy_cache` / `.ruff_cache` / `.DS_Store` / `Thumbs.db` / `*.pyc` / `*.pyo`、
  拒绝符号链接）；已有 zip 校验 EOCD、条目 CRC 与 SKILL.md 后原样上传。表单默认值：
  名称取 `display_name`（或 `displayName`）> `name` > 目录名，简介取 `description_zh`
  （或 `descriptionZh`）> `description`，详细介绍取正文；flag 覆盖一切，超限报错会
  点明可用哪个 flag 与 frontmatter key。`--execute` 打开
  `https://creator.xiaohongshu.com/new/skill-hub`、点「上传Skill」、用
  `DOM.setFileInputFiles` 注入 zip、用可信鼠标点击加原生 setter 填写两步表单、
  切换 `--tag` 指定的标签并点「发布Skill」。只实现了原创来源分支（2026-12-17
  未校准 repost，探测到被选中就拒绝）。成功只认页面 toast（`发布成功` /
  `发布新版本成功`），回执只写 `submitted`，**不写「审核通过」或「已上架」**。
  打开浏览器之前的失败归本地构建失败（退出码 65，`--json` 代码
  `build_failed`）；进入浏览器会话后的失败报 `--json` 代码 `xhs_skill_upload_failed`
  （退出码 1），不再借用微信通道形状的 `automation_failed`。恢复登录态时，
  首次导航停在空白 / `about:` / `chrome://` / `/login` 满 1.5 秒会重放一次创作者页导航；
  场景标签在 8 秒预算内轮询等待渲染；平台返回含「文件格式」的失败 toast 会追加提示，
  检查 skill 包内是否有 `.template` 这类不支持的扩展名。名称 / 简介 / 详细介绍会按
  `copy_risk` 重扫广告法高危词：预演打印警告并在 `--json` 输出 `copy_risk_high[]`，
  `--execute` 遇到 `high-risk` 命中在打开浏览器之前以本地构建失败（`build_failed`，
  step `xhs-skill-upload`）拒绝，`notice` 级只警告。名称 / 简介 / 详细介绍 / 场景标签
  还会按与 `xhs-longform` 共用的导流词表（含裸域名）重扫站外导流与联系方式：
  预演打印警告并在 `--json` 输出 `diversion_hits[]`，`--execute` 在文案高危词闸之后、
  打开浏览器之前硬拒。`--json` 返回 `xhs-skill-upload/v1` 报告。不接统一发布台账：
  它上传的是 skill 包，不是文章。

- `xhs-longform` 默认预演（不打开浏览器、不联网）：读取文章、去 frontmatter、
  清洗 Markdown（`:::intro` / `:::callout` / `:::pull-quote` 转成 `>` 引用，
  `:::key-points` 输出加粗的划重点标题，其它 `:::` 围栏去围栏保留内容，图片行
  整行移除并把移除张数写进警告；代码围栏原样保留），再按小红书限制校验标题与
  描述/话题，全程不碰平台。标题取 `--title` > frontmatter `title` > 文件名（与
  `xhs-publish` 同一套计长规则，上限 20 单位）；描述取 `--desc` > frontmatter
  `digest`；话题取 `--tags`（`,` / `，` / `;` / `；` / 空白分隔，去 `#`）>
  frontmatter `tags`；描述 + 话题合计不超过 1000 字符且至少一项非空。预演同时用
  与 `xhs-publish` 相同的 `copy_risk` 扫描器重扫标题 / 非空描述 / 每个话题 /
  清洗后正文，只收 `high-risk` 命中：命中的预演照常返回 `passed=true`，多输出一条
  警告并把列表写进 `xhs-longform/v1` 报告的 `copy_risk_high[]`；`--execute` 在过
  台账与打开浏览器之前硬拒（本地构建失败，`build_failed`），`notice` 级只警告。
  声明 AI 生成内容用 `--ai`（或 frontmatter `ai_generated: true`，`publish-all
  --xhs-longform` 也读 frontmatter）：预演照常返回 `passed=true`，多一条警告并在
  `xhs-longform/v1` 报告写 `ai_generated=true`；`--execute` 在过台账与打开浏览器之前
  硬拒（本地构建失败，step `xhs-longform`）——平台治理公告禁止 AI 生成内容自动发布，
  请人工在小红书 App 内发布并勾选「AI 生成内容」声明；AI 拒绝优先于文案高危词拒绝。
  AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）会
  自动把 `ai_generated: true` 写进 frontmatter，产物不手工声明也会进这道门禁。
  站外导流与联系方式也进同一道门禁：标题 / 非空描述 / 每个话题 / 清洗后正文里的
  `http://`、`https://`、`www.`、裸域名（如 `github.com`，走共享的
  `bare_domains` 检测）以及二维码 / 微信 / 私聊 / 私信 / 电话 / 手机号 / `+86`
  等词，预演照常返回 `passed=true`，多一条警告并把列表写进 `xhs-longform/v1`
  报告的 `diversion_hits[]`；`--execute` 在过台账与打开浏览器之前硬拒（本地构建
  失败，step `xhs-longform`），排在 AI 声明拒绝与文案高危词拒绝之后。
  `--execute` 先过小红书发布台账（同标题+正文指纹去重、滚动 24h 配额，默认
  2 篇/天；`MOONPUB_XHS_IGNORE_LEDGER=1` 可显式绕过），再用 CDP 可信鼠标事件点
  「写长文」tab（页面忽略 JS 合成点击）、用 `DOM.setFileInputFiles` 把清洗后的
  `.md` 注入 `input.file-input`、等导入编辑器出现正文后点「下一步」，在设置页
  填标题与描述编辑器（`Input.insertText`，话题前发真回车），最后点可见的「发布」
  按钮。成功只认与 `xhs-publish` 相同的正向证据（成功文案或跳转
  `/publish/success`）；否则记为「未确认」并在 `publish-log/xhs-longform/`
  留截图与状态文件。发布成功在 xhs 台账记 `longform-<slug>`；统一发布台账记
  `Published`，若该文章此前已有小红书链接（例如先发过的短图文）则保留旧链接、
  把长文新链接写进 `detail`。打开浏览器之前的失败归本地构建失败（退出码 65，
  `--json` 代码 `build_failed`）；进入浏览器会话后的失败为自动化错误。`--json`
  返回 `xhs-longform/v1` 报告。

- `douyin-article` 默认预演（不打开浏览器、不联网）：把文章渲染成抖音文章编辑器的
  tiptap 子集 HTML（h2-h4 标题、段落、列表、`:::intro` / `:::callout` /
  `:::pull-quote` 转引用、`:::key-points` 输出加粗划重点标题、其它 `:::` 去围栏保留
  内容、分割线跳过、代码块每行一段、`**粗体**` 转 strong；编辑器 schema 没有
  链接与代码 mark），并校验标题 30 单位、摘要 30 单位、正文 20000 字符、最多
  5 个话题，不碰平台。正文图片按文章目录 → `<stem>.cards/<文件名>` → `../ready/`
  逐级查找；封面默认 `<stem>.cover.{png,jpg,jpeg}`（文章旁或 `../ready/`），
  `--cover` 可覆盖，`--execute` 必须有封面。`--music` 默认 `auto`：按文章主题
  生成几组查询（科技 / 阅读 / 生活启发式），合并候选后排除动感 / 节奏 / 卡点 /
  DJ / 说唱 / 摇滚 / 鬼畜 / 电音等不适合阅读的曲风，再按阅读友好关键词（钢琴曲 /
  纯音乐 / 安静 / 思考 / 专注 / 阅读 / 舒缓 / 治愈 等）、抖音使用人数（如
  260.2万人使用）与 1–3 分钟时长打分，挑出与文章内容相符、热门且节奏适合阅读的
  歌；`--music <关键词>` 先按你的词搜（没有可用候选再回退自动池），`--music none`
  跳过配乐。选中的卡片要先鼠标悬停才会显示 CSS 隐藏的「使用」按钮，点完后回读
  页面「修改音乐」与歌名；配乐失败会直接报错而不是静默无音乐，选中的歌名 / 作者 /
  时长 / 使用量 / 查询词会写进回执、state JSON 与报告。`--execute` 打开文章页填好并
  **停在发布前**；`--confirm-publish`（必须同时给 `--execute`）才点文本精确为
  「发布」的主按钮，随后到内容管理页做现场判定。回执永不宣称 Published：统一
  台账最高只记 `PackageReady`，`published` / `reviewing` / `unverified` /
  `rejected` 都只是页面现场观察。截图与状态文件落
  `<文章目录>/publish-log/douyin-article/`。打开浏览器之前的失败归本地构建失败
  （退出码 65，`--json` 代码 `build_failed`）；进入浏览器会话后的失败为自动化错误。
  `--json` 返回 `douyin-article/v1` 报告。每次预演都重扫标题 / 摘要 / 正文 / 话题里的
  广告法词，把 high-risk 命中写进 `copy_risk_high` 并给出警告；`--execute` 在仍有
  high-risk 命中时会在开浏览器之前硬拒，notice 级只警告。文章 frontmatter
  `ai_generated: true`（AI 写作命令自动写入）时预演照常返回，报告顶层写 `ai_generated=true`
  并多一条警告；`--execute` 在开浏览器之前硬拒（AI 拒绝优先于文案高危词拒绝），请人工在
  抖音创作中心发布并勾选平台 AI 声明。同一组标题 / 摘要 / 正文 / 话题还会按共享
  `src/diversion.rs` 词表（含裸域名）重扫站外导流与联系方式：预演警告并在 `--json` 写
  `plan.diversion_hits`，`--execute` 在文案高危词闸之后、开浏览器之前硬拒（顺序：
  AI 声明 → 文案高危词 → 站外导流）。RISK：抖音平台规则不鼓励用自动化脚本

- 一篇文章到小红书有两条路：拍过的走 `photo-article` → `xhs-package`，写出来的走
  `cards --png` → `xhs-package --cards`。卡片模式有三处口径和照片模式不同，都是为了
  不让程序替人编事实：① 图源顺序以 `manifest.json` 的 `index` 为准，不再按文件名重排
  （01 就是封面）；② 卡片没有快门时间，日期事实源改成 `--article` 指向的文章正文，
  所以 `--cards` 必须同时给 `--article`，否则正文里出现任何日期都会被拒；③ 小标题取自
  文章 H2，标题基底取自 manifest 的 `title`，不再叫「照片」也不写「文件时间」。
- 禁词扫描是子串匹配，分不清「微信官方编辑器」这个产品名和「加微信」这句导流。
  包因此变红时，命令会直接打出命中的词和 `--allow-terms <词>` 的建议，不用再去翻
  `checks.json` 反推。豁免只对当次打包生效，会原样写进 `compliance.json.allowed_terms`
  和每篇 `checks.json`；电话、坐标、GPS、真实地名这类不属于语境判断，给 `--allow-terms`
  也一律拒绝。
- AI 生成内容：打包时加 `--ai` 会写入 `compliance.json.ai_generated` 与每篇
  `checks.json.ai_declaration_required`，并在 README 的人工清单里加一条「发布时已勾选
  小红书『AI 生成内容』声明」；`package-all --ai` 也同步传给小红书包。`xhs-publish` 的预检
  会给出警告，`--execute` 在打开浏览器之前就直接拒绝（平台 2026-03 治理公告禁止 AI 生成
  内容自动发布）——这类内容只能人工在小红书 App 内发布并勾选平台 AI 声明。
  `--article` 文件的 frontmatter 同样会被读取：`ai_generated: true`（AI 写作命令自动写入）
  不传 `--ai` 也写同一份声明，图文 / 卡片 / 视频包都读；`package-all` 会把它带给全部平台的包
  并记进 `manifest.json` 的 `inputs.ai_generated`。
  抖音 / 快手 / B 站包同样写 `checks.json.ai_declaration_required`（`--ai` 或 frontmatter
  `ai_generated: true`）；`douyin-publish --execute`、`kuaishou-publish --execute` 与
  `publish-all --bili-package --execute`（`bili images --execute`）在该标记为真时于开浏览器 /
  传图之前硬拒（预演与 `--probe` 仍可跑并多打印一行警告；AI 拒绝排在文案高危词拒绝之前；
  快手 `--declare` 不豁免；旧包缺字段按 false），请人工发布并勾选平台 AI 声明。
  视频号包（`channels-package` / `channels-image-post`）同样由 `--ai` 写
  `compliance.json.ai_declaration_required=true`；`channels-publish --execute` 在该字段为真时
  于开浏览器之前硬拒（预演计划给出警告并带 `ai_declaration_required`；AI 拒绝排在文案
  高危词拒绝之前；旧包缺字段按 false），请人工在视频号助手发布并勾选平台 AI 声明。
  文章直发 `douyin-article`（含 `publish-all --douyin-article`）读文章 frontmatter
  `ai_generated: true`：预演警告并在报告顶层写 `ai_generated=true`，`--execute` 在开浏览器
  之前硬拒（AI 拒绝优先于文案高危词拒绝），请人工在抖音创作中心发布并勾选平台 AI 声明。
  公众号文章车道直接读文章 frontmatter：`ai_generated: true` 且 `[wechat] auto_publish` 生效
  （开关打开且账号非 personal）时，`push` / `publish --target wechat-draft` / `ship` 在换 token
  或生成封面之前硬拒（AI 拒绝排在文案高危词拒绝之前，所以 `ship --ai` 不能自动群发）；只建草稿、
  cookie 会话推送与 `update-draft` 照常成功并追加 AI 声明提醒。贴图车道没有文章输入，但
  `wechat-image --ai` 声明贴图含 AI 生成成分：默认草稿路径照常成功、打印警告、`--json` 写
  `ai_declaration_required` 并落 `.moonpub/wechat-image/<stem>.draft.meta.json` 侧车；
  `--ai` 与 `--publish` 同用时在换 token 前硬拒（AI 拒绝排在文案高危词拒绝之前），
  `publish-tupian` 对同标题侧车在开浏览器前硬拒（`--force` 不豁免，AI 拒绝排在文案高危词拒绝
  之前），请人工在公众号后台发表并勾选平台「AI 生成」内容声明。
  `youtube upload` 与 `twitter-publish`（含 `publish-all --youtube-video ...` 与
  `publish-all --twitter-text / --twitter-text-file`）从 `--article` 读文章 frontmatter
  （`publish-all` 取命令的 `<article.md>`）：预演在 `warnings:` 里警告（X 报告另写 `ai_generated=true`），
  `--execute` 在读凭据或开浏览器之前硬拒（AI 拒绝排在文案高危词拒绝之前），请人工发布并勾选平台
  AI 声明（X 无勾选框时自行标注 AI 生成内容）。
  `bili article` 读投稿源文件 frontmatter `ai_generated: true`（给了 `--article` 时同时读原文章）：
  预演照常出计划并打印 AI 警告，`--execute`（含 `--draft-only`）在读凭据 / 存草稿之前硬拒（AI 拒绝
  排在文案高危词拒绝之前），请人工在 B 站创作中心发布并勾选平台 AI 声明。
  `bili article` 还会在标题与正文里按共享 `src/diversion.rs` 词表（含裸域名）重扫站外导流与
  联系方式：预演打印导流警告，`--execute`（含 `--draft-only`）在 AI 与文案高危词拒绝之后、
  读凭据 / 存草稿之前硬拒。
- 广告法高危词：`checks.json.copy_risk.hits` 里 `high-risk` 级别的命中（最佳/第一/包过/根治等）
  由 `xhs-publish` 预检收进 `copy_risk_high` 并给警告，`--execute` 在开浏览器之前拒绝
  （`Preflight`）；`notice` 级（最好/最强/最大等语境词）只警告不拒。预检还会独立重扫每篇
  `note.md` 去重合并，旧包没有 `copy_risk` 段或打包后改过正文也逃不掉。打包端与 `preflight`
  仍不因 copy_risk 翻 `passed`（照片笔记里「第一次去」「最好的季节」是常态）；先改文案再重新打包。

- `--style classic|sunset|ocean|midnight` 选卡片配色：`classic`（默认）保留浅色网格底与文章
  `theme` 映射的主色；`sunset`（暖橙/玫红）、`ocean`（冷蓝/青绿）、`midnight`（深紫/青）是
  内置渐变色系，各自带主色与正文墨色。只改颜色，字号、内边距、浏览器溢出实测与卡片编号不变。
  实际使用的风格与主色写进 `card-plan.md`、文本摘要、`--json`（`style` / `accent_color`）与
  `manifest.json`；不认识的风格名在读取文章之前就报错（退出码 2），不静默回退。
- 卡片能不能装下由浏览器说了算：排版模型只用来选字号和写提醒，放行判据是同一次 headless Chrome
  启动回传的 `.card` 溢出像素。386 字的一节模型会选 40px 说「装得下」，Chrome 实测要 1216px——
  以前这种卡静默裁字上手机，现在退出码 65 并说清差多少。失败时残 PNG 与上一轮 `manifest.json`
  一起删，因为 `xhs-package --cards` 只认那个台账、不看 `cards` 的退出码。
- `xhs-publish` 的失败按阶段贴标签：开浏览器之前判出来的（包预检、合规门禁、台账指纹、台账拒绝）
  报本地构建失败（`--json` 的 `code: "build_failed"` / 退出码 65），不再顶着 `browser automation failed`
  把人支去查一个根本没开的浏览器；`cards` / `xhs-package` / `photo-article` 的同类失败同理。
  进入浏览器之后的失败若发生在非微信平台，报 `platform_automation_failed`（退出码 1），
  `next_step` 按命令分派（如 `xhs-publish` → `moonpub xhs-publish <package> --all`），
  不再指向 `moonpub wechat-health`；`douyin-package` / `channels-package` /
  `channels-image-post` / `kuaishou-package` 的本地构建失败同样归 `build_failed`（退出码 65）。

- `new`、`render`、`check`、`preview` 的输出都以 `next:` / `step:` 收尾：
  给出推进这条链的命令，外加一行理由。包还没渲染时建议 `render`；渲染完
  但还没有 `.media_id` 时建议 `push`；之后再是 `preview`；从 `preview` 出来则是
  `update-draft`。最后这一跳很要紧：对已推送的文章再 `push` 不是「更新」——
  它会新建一份草稿、删掉旧的、换掉 `media_id`，用户抄走的那个 id 和微信后台里
  那篇草稿的链接一起失效。所以 `status` 和 `preview` 都读 `<slug>.media_id`，
  一旦推过就不再建议 `push`；`preview` 的文本版与 `--json` 版共用同一份判断，
  `check` 用它自己的 `ArticleBundle::next_step`，几处口径一致、不会漂移。
- `preview` 在打开浏览器之前也会跑 `push` 那道产物新鲜度检查：`style` 里带
  `white-space:pre*` 的旧产物、或 Markdown 比 HTML 新，都直接报 `stale_render`
  并让你先 `moonpub render <article.md>`。预览打开旧产物时，作者会拿上一版的
  排版做判断，然后去改本来正确的代码——和静默推旧内容是同一个失效模式，只是
  伤的是判断而不是读者。
- `update-draft` 也走这道闸，且在换 token 之前就判：它的用途正是把「更新后的 HTML」
  推到已有草稿，跳过检查推上去的就是上一版排版，比 `push` 伤得更直接。它没有
  `--render`，按报错先跑 `moonpub render <article.md>` 再重来即可。
- 代码围栏两种写法都认（反引号与波浪线），语言标记照常生效（`~~~rust`）。
  收尾围栏必须用同一字符、且不短于开头：波浪线围栏里更短的一串波浪线、
  四反引号围栏里的三反引号都算代码内容，不会提前关闭代码块。修之前只认反引号：
  `~~~bash` 那一行会印成一段正文，围栏里的代码被行内语法重新解析（`# 注释` 变标题、
  `**x**` 变粗体），`[标签]: url` 还会被当成链接定义从正文里抽走、代码块少一行。
- `render` 同时认两种标题写法：ATX（`## 标题`）与 setext（正文下一行整行 `===`）。
  setext 标题落到和 `##` 同一级——文章主标题由正文 H1 承担，微信正文只有一套
  小标题层级。`---` 下划线**刻意不收成标题**：真实文章里那根线更常是分隔线或
  frontmatter 示例的边界，收进去会把「一行配置 + 一条线」误升级成小标题。
  下划线必须紧贴正文行（中间隔一个空行就都按正文处理），最多 3 个空格缩进。
  修之前那行 `===` 会掉进行内渲染，被 `==高亮==` 语法吃成两个空 `<mark>` 加半个 `==`。
- 段落是**连续多行**，**空行**才是新段的开始。段内换行用 `<br>` 连接，所以你写的
  换行在成品里保住了，而段落间距只出现一次。修之前每行各印一个 `<p>`：三行的一段
  变成三个独立块、每块之间 1.5em 段距，读起来像三个短句。行内语法可以跨行——
  行内代码、加粗、链接写到一半换行都能正确闭合，因为渲染前先把这些行拼起来，
  不是逐行渲染。
- 列表项认缩进续行：`- 项`（或 `1. 项`）下面紧跟的、缩进两格以上的那一行属于这一项，
  不是新段落。中文写列表就是这样——一项写长了自然换行。真想分段就留一个空行：
  空行结束这一项，它后面的缩进行仍是独立段落。缩进的块级标记（`#`、`>`、`|`、
  分隔线）一律不会被吞进列表项。修之前续行没有归属：列表先被 flush 掉，那一行掉进
  段落分支，本该挂在项目符号下面的说明印成顶格段落、还多一个段间距；跨行的行内代码
  也会被拆成两半、各自看到奇数个反引号，把反引号原样印出来。
- 主题名必须是已注册的名字（`moonpub.toml` 里有完整列表），文章 frontmatter
  `theme:` 与 `[wechat].theme` 一样校验。拼错（如 `blu-print`）在 `render` 和
  `check --json` 上都会报 `invalid_theme_name`，**不会静默降级成 `default`**；
  `check --json` 也不会对无效主题谎报 `publishable: true`。
- `preflight` 不触发微信 API、不打开 Chrome，不加 `--links` 时**一个出站请求都不发**。
  它检查 Markdown / HTML /
  `draft.json` 三件套，HTML 存在时跑排版审计，并拿 HTML 对照 `<slug>.render.json`
  记录（`render` 写出：Markdown 的 blake3、HTML 的 blake3、以及写它的 moonpub
  版本），缺 `.media_id` 只算警告（只代表还没推到微信草稿），最后返回下一步安全命令。
  `artifact_provenance` 这一项是**唯一会 fail 的**：它说明 Markdown 在渲染之后
  又改过，推上去就是旧内容。没有记录、HTML 被手改、记录来自别的版本，都只 warn。
- `preflight` 还会跑 `copy_risk`：扫标题、摘要与正文里的广告法极限词、效果承诺、
  招聘歧视和平台诱导用语，跳过 frontmatter、围栏代码块、行内代码、链接目标和
  HTML 注释。它**只警告不拦**——序数「第一步」和代码注释都不是违规，把文案风险
  做成硬门禁只会让真问题被噪音淹掉。
- `preflight` 还会跑 `tutorial_lint`：只对教程类文章（标题或标签含「教程」/
  「tutorial」/「howto」，或正文有「步骤 N」标题、`:::steps` 块）生效，扫劝退词、
  含糊步骤、含糊验证、指代不明的图注（「如下图」「上图」）、未替换的【占位符】、
  步骤编号不连续、步骤缺预期/兜底、缺排错章节。跳过 frontmatter、围栏代码块、
  行内代码、链接目标与 HTML 注释；普通随笔整篇跳过。它同样**只警告不拦**，
  命中行号按去掉 frontmatter 后的正文计。
- `preflight --links` 会额外探一遍渲染后 HTML 里的 `http(s)` 外链。每条链接先发
  `HEAD`，只在服务器拒绝这个方法（`400 / 405 / 501`）时才回退 `GET`；`404` 是明确
  答复而不是误解，不再重试。结果分成 `ok` / `dead(code)` / `timeout` / `unreachable` /
  `excluded` 五档，而不是塌成一个布尔——「服务器说 404」和「我这边连不上」的处置动作
  完全不同。`x.com`、`twitter.com`、`t.co` 和回环地址直接跳过且不访问：前三家对脚本请求必然返回
  JS 挑战页，探它们等于批量造伪死链。单篇最多探 50 条，被跳过的条数会写进报告，
  否则长文会把 `preflight` 变成一个跑不完的命令。这一格**只警告不拦**——可达性受对端
  限流和本机出口影响，误报率不可能为零，一个喊狼来的门禁会被整体忽略。结论按文档
  顺序输出，报告能直接对上文章。
- `draft-audit` 是只读草稿自检（不加载配置、不写文件、不调 AI、不调微信 API、不开浏览器、
  不发表）：检查 frontmatter 的来源可追溯性（`source` 加上 `external_id` /
  `source_title` / `source_url` / `original_file`），以及 `ai_generated: true` 的草稿是否
  已有人工 `ai_reviewed: true` 标记；再复用 `preflight` 的 `html` / `draft_json` /
  `cover` / `artifact_provenance` / `layout_audit` / `copy_risk` / `ai_flavor` 检查。
  `ai_reviewed: true` 只是作者人工复核声明，不是程序对事实或合规的背书；平台 AI 声明与
  发布前手机预览人工确认仍不可省。建议性报告始终退出 0，状态为 `ready_for_review` 或
  `needs_review`。
- `preflight` 默认**即使 `passed` 为 false 也返回退出码 0**：报告是「建议性」的，
  插件和 Agent 必须自己读 `passed`。加 `--strict` 才变成进程级门禁，供脚本 / CI
  串联（`moonpub preflight a.md --strict && moonpub push a.md`）：任一项 fail 就非零
  退出，并在 stderr 逐条列出失败检查和推荐的下一步命令，此时 stdout 不输出 `checks[]`
  报告（带 `--json` 时改为输出一个 `error/v1` 失败对象）。需要完整 `checks[]`
  结构化结果时，用不带 `--strict` 的 `--json` 形式。
- `layout-audit` 检查禁用标签、禁用属性、整页外壳和高风险 CSS；**根 `<section>`
  （或它的祖先元素）没声明 `text-align` 也会判失败**——公众号正文容器默认两端
  对齐，漏写就会让折行后的短行被撑满整行，而本地预览看不出来。行内标签之间的
  纯空白文本节点（如 `</strong> <code>`）也会判失败——公众号后台会删掉这种节点、
  把相邻词粘成一个（`npx tsx` → `npxtsx`）；`&nbsp;` 是字符引用、不算空白节点。
- `layout-recipes` 覆盖生活随笔、安静开场、口述随记、合集开篇、记忆手记、
  照片故事、日更贴图、读书笔记、技术长文、AI 工程笔记、系统设计评审、
  带来源索引的日报和透明信源简报；同时返回主题分组，方便做主题选择器。
  推荐位**不含被禁用的黄色系主题**（判据在 `src/theme.rs`），封面风格清单后
  会单列一行「⚠ 偏黄（不推荐）: editorial / warm / serif」。
- `cover` 风格解析顺序：`--style` > frontmatter `cover_style` > `theme` >
  `editorial`；`ship` 走同一条链，两处渲染结果一致。若风格是从 `theme` 推导
  或落到默认 `editorial`、且结果属于偏黄色系，两条命令都会在 **stderr** 打一行
  提示（stdout 契约不变）；显式写了 `--style` / `cover_style` 则不提示。
- `preview` 是本地 HTML 预览，不是微信公众号后台预览发送。
- `render` 与 `cover` 的 flag 写在 `<article.md>` 前后都行
  （`cover --style dark a.md` 等价于 `cover a.md --style dark`）；未知 flag、
  多余的位置参数、把 flag 当成另一个 flag 的值，都会非零退出，不再静默忽略。

## 发布与平台后台

```
moonpub login [--temporary-profile]   一次性扫码登录微信后台
moonpub wechat-health [--headed] [--temporary-profile]
                                      检查已保存的浏览器会话是否可复用
moonpub channels-doctor [--headed] [--temporary-profile]
                                      只读检查视频号登录态，绝不上传或发布
moonpub channels-publish --probe [--headed] [--temporary-profile]
                                      视频号发表页只读 DOM 探测，不填不点不发
moonpub channels-publish <package-dir> [--json]
                                      从 channels-package/channels-image-post 合规包派生离线发布计划（不打开浏览器）
moonpub channels-publish <package-dir> --execute [--headed] [--temporary-profile] [--article <article.md>] [--json]
                                      显式 opt-in 自动发布：先探测校准，再上传/填表/安全闸点击；未校准则拒绝
                                      --execute 遇到 ai_declaration_required=true（--ai 包）或 copy_risk high-risk 命中（含重扫 copy.txt/title.txt）会在开浏览器前拒绝（AI 拒绝排在文案高危词拒绝之前）
moonpub push <article.md> [--render] [--temporary-profile]
                                      推送草稿、写 .media_id、移动到 ready/
                                      自动群发 + 广告法高危词在换 token 前拒绝；只建草稿仅警告
                                      自动群发 + frontmatter ai_generated: true 同样在换 token 前拒绝（排在文案高危词之前）；
                                      只建草稿与 cookie 会话推送追加 AI 声明提醒
moonpub publish <article.md> --target wechat-draft [--render] [--temporary-profile]
                                      通用发布入口（当前只有 wechat-draft）
moonpub wechat-image <image>... --title <title> [--text <body>] [--to <wxid>] [--publish] [--ai] [--dry-run]
                                      把本地图片发成公众号贴图消息；默认只建草稿并发手机预览，--publish 才群发
                                      --publish 遇到广告法高危词在换 token 前拒绝；默认草稿路径仅警告并在 --json 写 copy_risk_high
                                      --ai 声明含 AI 生成成分：--publish 在换 token 前拒绝（排在文案高危词之前），草稿路径警告并落 .draft.meta.json 侧车
moonpub update-draft <article.md> [--media-id <id>]
                                      把更新后的 HTML 重推到已有微信草稿
                                      不因文案拒绝；标题/摘要/正文的广告法高危词以警告形式报出
                                      frontmatter ai_generated: true 也追加 AI 声明提醒（本命令不群发）
moonpub ship <article.md> [--style <name>] [--ai]
                                      封面 + 渲染 + 推送 + 配置 + 导出一步到位
                                      自动群发 + 广告法高危词或 frontmatter ai_generated: true 在生成封面和任何网络请求之前拒绝
                                      （AI 拒绝排在文案高危词拒绝之前）
                                      --ai 先润色文章再写回，并在 frontmatter 写入 ai_generated: true
moonpub configure [<step>..] [--headed] [--temporary-profile] [--evidence-dir <dir>]
                                      自动配置原创 / 赞赏 / 留言 / 创作来源并预览发送
moonpub step-test [--headed] [--temporary-profile]
                                      交互式浏览器自动化测试
moonpub test-zanshang [--headed] [--temporary-profile]
                                      只测试赞赏步骤
moonpub test-chuangzuo [--headed] [--temporary-profile]
                                      只测试创作来源步骤
moonpub test-yulan [--tupian] [--to <wxid>] [--title <text>] [--appmsgid <id>] [--collection <name>] [--output <path>] [--headed] [--temporary-profile]
                                      只测试后台预览发送步骤
moonpub publish-tupian --title <text> [--collection <name>] [--force] [--temporary-profile]
                                      从后台「贴图」tab 发表一条贴图草稿
                                      开浏览器前重扫 --title 与本地同标题贴图留档，命中广告法高危词即拒
                                      同标题 .draft.meta.json 侧车声明 ai_declaration_required（wechat-image --ai 写入）时同样硬拒，--force 不豁免，排在文案高危词之前
moonpub inspect-tupian --title <text> [--temporary-profile]
                                      只读检查一条贴图草稿
moonpub list-drafts                   列出所有微信草稿及 media_id 和标题
moonpub delete-draft <media_id>       按 media_id 删除草稿
moonpub mark-ready <article.md>       把文章包移动到 Articles/ready
moonpub mark-published <article.md> [--platform <id>] [--url <url>]
                                      在指定平台把文章标记为已发布（默认 wechat，同时移动文章包到 Articles/published）并写入统一发布台账
moonpub publish-status [article.md] [--platforms wechat,xhs,...]
                                      跨平台发布矩阵：published / package_ready / previewed / not_published（公众号可回退读 Articles/published）；--json 输出 publish-status/v1
moonpub publish-all <article.md> [--platforms wechat,xhs,...] [--execute] [--explain] [--headed] [--temporary-profile] [--material <dir>] [--xhs-package <dir>] [--xhs-longform] [--channels-package <dir>] [--douyin-package <dir>] [--douyin-article] [--douyin-confirm-publish] [--kuaishou-package <dir>] [--kuaishou-confirm-publish] [--bili-package <dir>] [--bili-video <file>] [--bili-image <file>]... [--bili-text <text>] [--bili-title <title>] [--bili-desc <desc>] [--bili-tag <tag>] [--bili-tid <tid>] [--bili-cover <file>] [--youtube-video <file>] [--youtube-title <title>] [--youtube-desc <desc>] [--youtube-privacy <public|unlisted|private>] [--twitter-media <file>]... [--twitter-text <text> | --twitter-text-file <file>]
                                      全平台统一发布：跳过已发布 / 待人工核实的 平台，其余只出计划或 --execute 真发；--material <dir> 从 package-all 的 manifest.json 自动推导离线包；--xhs-longform / --douyin-article 直走文章车道；--explain 只打印计划不执行（--json 输出 publish-plan/v1）；--json 输出 publish-all/v1
moonpub package-all <article.md> --out <目录> [--cards <slug>.cards] [--publish-copy <slug>.publish-copy.md] [--title <标题>] [--douyin-title <标题>] [--copy-file <文件>] [--tags a|b] [--platforms xhs,douyin,kuaishou,channels,bili] [--allow-terms a|b] [--ai] [--max-images N] [--music <关键词>]
                                      一份素材（cards --png 卡片目录 + 可选 publish-copy.md）离线生成五个平台包并写 manifest（文章 frontmatter `ai_generated: true` 不传 `--ai` 也触发 AI 声明）；--json 输出 package-all/v1
moonpub feedback add <article.md> --platform <id> [--views N] [--likes N] [--comments N] [--collects N] [--shares N] [--url <url>] [--note <text>]
                                      追加一条（文章, 平台）发布后指标快照；至少需要一个指标；--json 输出 feedback-add/v1
moonpub feedback list [--platform <id>] [--slug <text>] [--limit N]
                                      每个（文章, 平台）只显示最新一条，按时间倒序；--json 输出 feedback-list/v1
moonpub feedback report [--platform <id>] [--top N] [--window 7d|30d]
                                      平台汇总、文章榜单、待补反馈与下一轮建议；--window 追加窗口内首尾快照增长（需至少 2 条快照）；--json 输出 feedback-report/v1
moonpub feedback brief <article.md> [--platform <id>]
                                      发布前体检：台账状态、本篇历史、平台基准、按目标平台回流的发布经验与标题/封面清单；--json 输出 feedback-brief/v1（lessons 数组，无经验时为空）
moonpub feedback lesson add [<article.md>] [--platform <id>] --changed <text> --why <text> [--why-kind rule|data|judgment] --outcome <text> --next <text>
                                      记录一条发布过程经验（改了什么/为什么/结果/下次规范，四要素必填），不要求附带指标；不给 --platform 为通用规范；append-only 落 <articles>/.moonpub/publish-lessons.jsonl；--json 输出 feedback-lesson-add/v1
moonpub feedback lesson list [--platform <id>] [--slug <text>] [--limit N]
                                      发布经验按新→旧列出；--platform 只看适用于该平台的（本平台+通用）；--json 输出 feedback-lesson-list/v1
moonpub feedback sync-xhs <report.json> [--apply] [--match-title]
                                      读取 xhs-analyze --json 报告并预览将要记录的快照；台账 note id 是强键，--match-title 才启用归一化标题兜底，--apply 才追加 （同一 UTC 日跳过）；不开浏览器、不写平台；--json 输出 feedback-sync-xhs/v1
moonpub export <article.md> [--target zola]
                                      通用导出入口（当前只有 zola）
moonpub youtube status                看 OAuth 三样齐了哪几样；零请求、不印凭据值
moonpub youtube auth                  在本机回调上跑 Google 授权页，存下 refresh token
moonpub youtube upload <video.mp4> [--title <文本>] [--desc <文本>] [--tag a --tag b]
                                    [--privacy private|unlisted|public] [--via auto|api|browser]
                                    [--kids yes|no] [--execute] [--headed]
                                      默认预演；--execute 才真的上传；浏览器车道默认无头，
                                      --headed 才打开可见窗口
                                      `--article` frontmatter `ai_generated: true` 预演警告、`--execute` 在读凭据或开浏览器前拒绝
moonpub twitter-publish [<媒体>...] [--text <文本> | --text-file <文件>] [--execute] [--probe] [--headed] [--article <article.md>]
                                      在独立 Chrome profile 里通过 x.com 发帖框发一条推文；
                                      默认预演，--probe 只读 DOM 快照，--execute 才真发；
                                      默认无头运行，--headed 才打开可见窗口
                                      `--article` frontmatter `ai_generated: true` 预演警告、`--execute` 在过台账或开浏览器前拒绝
```

行为说明：

- `export`（`--target zola`）把文章写进 `[blog].root/content/<日期>-<slug>.md`，frontmatter 三个字段各有回落：
  `title` 取 `title:`，没有就从正文首个标题提取；`description` 取 `digest:`，没有就取正文第一段（跳过标题、
  引用块、图片、代码围栏），最后才回落到标题；`date` 取 `date:`，**没有就取文件的最后修改时间**——
  以前没写 `date` 会回落 `1970-01-01`，文件名也跟着变成 `1970-01-01-xxx.md`，Zola 按 date 排序时整站会一起掉到 1970 年。
  分类只认 `[blog].category`，没配就不写 `categories` 行（以前写死 `["读书"]`）。
  正文里的本地图片会复制到 `[blog].root/static/images/` 并把引用改写成 `/images/<文件名>`——
  Zola 的 content 目录里写 `../assets/x.png` 是断链（那个相对路径相对的是博客仓库，不是写作仓库）。
  同名但内容不同会自动加 `-1` `-2`，同名同内容复用（反复导出不会堆副本）；引用的图不存在时直接报错，
  不静默跳过——破图是「上线后才发现」的那类问题，导出时当场报出来改一行 Markdown 就能修。
- `push` 不带 `--render` 时会先检查磁盘上的 HTML 是否过期：产物的 `style` 里带
  `white-space:pre*`（只有旧二进制会往属性里写这个值；正文提到这个词不算），或
  Markdown 的 mtime 晚于 HTML，
  都会在**任何网络请求之前**报 `stale_render` 并要求重渲。这是为了让「渲染器升级了、
  盘上还是旧产物」不再被静默推上去——旧产物推出去，读者看到的就是上一版的排版。
  按报错加 `--render` 即可：它在**任何情况下都会重渲**（`draft.json` 已存在也重渲），
  不存在「加了 `--render` 却还在推旧产物」这条路径。
- 公众号发布链路共用同一套广告法 `copy_risk` 闸（引擎在 `src/copy_risk.rs`，辅助函数在
  `src/push.rs`）：`push` 与 `ship` 重扫生效标题、非空摘要与正文 Markdown（跳过 frontmatter、
  围栏代码块、行内代码与 HTML 注释）。`[wechat] auto_publish` 开启且账号非 `personal` 时，
  `high-risk` 命中在换 token 前以 `AppError::BuildFailed` 拒绝，`ship` 更早——在生成封面之前
  就拒；只建草稿的 `push` / `ship` 照常成功并追加警告。`update-draft` 不拒绝只警告；cookie
  推送（从不自动群发）只警告；`wechat-image` 重扫 `--title` 与 `--text`（`--publish` 在换
  token 前拒，默认草稿路径继续并警告，`--json` 多一个 `copy_risk_high[]`）；`publish-tupian`
  开浏览器前重扫 `--title` 并合并本地 `.moonpub/wechat-image/*.draft.json` 同标题留档的标题 +
  正文。`notice` 级只警告，`preflight` 的 `copy_risk` 仍只提示不拦。
- `wechat-image --ai` 声明贴图含 AI 生成成分：默认草稿路径照常成功、打印警告、`--json` 写
  `ai_declaration_required` 并落 `.moonpub/wechat-image/<stem>.draft.meta.json` 侧车；
  `--ai` 与 `--publish` 同用时在换 token 前以 `AppError::BuildFailed` 硬拒（AI 拒绝排在文案
  高危词拒绝之前）。`publish-tupian` 在打开浏览器前重扫同标题 `.draft.meta.json` 侧车，声明
  `ai_declaration_required: true` 即硬拒（`--force` 不豁免，AI 拒绝排在文案高危词拒绝之前）；
  改人工在公众号后台发表并勾选平台「AI 生成」内容声明，或确认内容并非 AI 生成后删掉该侧车再重试。
- `push` / `ship` 在上传正文图之前会先预处理一次：微信的正文图接口只收 **jpg/png、单张 ≤ 1 MB**。
  SVG/SVGZ 会用 `resvg` + 系统字体光栅化成 2x PNG（Mermaid、流程图、矢量图标可以直接发），
  gif/webp 取首帧转 PNG，超过 1 MB 的图按「边长 + 质量」逐级降采样重编码直到放得下；
  数据与后缀不一致（PNG 数据叫 `.jpg`）也会按真实格式重写。源文件一律不改，转换结果写在
  临时文件里、上传完即删。`preflight` 会提前列出「这几张会在 push 时被转换」，
  不再出现「preflight 全绿、push 却因为图片失败」。
- 摘要超过微信的 **120 UTF-16 单位**（一个 emoji 算 2）时，`push` 会自动截断并加 `…`，
  写进草稿的是截断后的值、源文件保持不变；`preflight` 对这种情况报 `warn` 而不是 `fail`。
- 第一次后台预览发送需要接收人：`--to <wxid>`、`WECHAT_PREVIEW_TO` 或已保存的
  `<articles>/.moonpub/preview_to`。成功一次后后续自动；没配接收人时该步骤打印一次性提示并跳过，
  其余流程照常完成。
- `moonpub login` 等扫码默认 **120 秒**，超时会把已经载入登录页的浏览器关掉。
  窗口先弹出、人再到手机旁边时经常不够用，用 `MOONPUB_LOGIN_TIMEOUT_SECS=900`
  可以拉到十五分钟（空值、非数字、`0` 都回落 120 秒，不会变成「立刻超时」）。
  超时报错里的秒数就是实际等待时长；`push` / `ship` 会话过期后的自动登录走同一个值。
- `[wechat].auth_method = "cookie"`（或 `WECHAT_AUTH_METHOD=cookie`）时 `push` 和
  `ship` 复用 `moonpub login` 保存的浏览器会话绕开微信 IP 白名单；cookie 模式下两者
  都不需要 `WECHAT_APPID` / `WECHAT_SECRET`。非空的 `WECHAT_AUTH_METHOD` 覆盖配置值，
  且大小写不敏感（`COOKIE` 也算），环境变量永远压过 toml。
- cookie 模式只覆盖 `push`、`ship`、`delete-draft`。`list-drafts` / `update-draft` 没有
  cookie 实现：cookie 模式下缺 AppSecret 凭据时跑这两条命令会报
  `cookie_auth_unsupported`，列出 cookie 覆盖哪些命令，并给出真正能推进的那一步
  （`update-draft` → `moonpub push <article.md> --render`，会重建草稿、`media_id` 随之变；
  `list-drafts` → `moonpub status` 看本地）。
- `wechat-image` 在 Phase 3 之前没有 cookie 实现：解析为 cookie 模式时会在任何
  `/cgi-bin/token` 请求之前报 `cookie_auth_unsupported`（退出码 78）—— 即使 AppSecret
  凭据齐全也一样 —— 且绝不静默回落 appsecret。替代路径：`moonpub test-yulan --tupian --title <title>`
  扫码预览，或 `moonpub publish-tupian --title <title>` 发布已有贴图草稿。
- `delete-draft` 对数字 AppMsgId 先试 cookie 会话（绕开 IP 白名单），只在 AppSecret
  凭据真的齐全时才回退 AppSecret。选了 cookie 模式而登录态缺失时，报的是
  `cookie_session_required`，重试命令写的是 `moonpub delete-draft <media_id>`——
  不会替换成「缺 WECHAT_SECRET」，因为那条提示的出路正是刚刚失败的 cookie 通道。
  回退提示只在你自己选了 cookie 模式时打印，且只取错误第一行。非数字 id 只能走
  AppSecret；AppSecret 凭据也缺时报 `invalid_media_id`（不是 `push_failed`），并说明
  `delete-draft` 要的是 `moonpub push` 或 `moonpub list-drafts` 打印出来的数字 AppMsgId。
- `moonpub doctor` 会打印 `wechat_auth:` 一行：`push` 会走哪条通道；缺 AppSecret 凭据时
  直接写明缺哪个变量，以及两条出路（写 `.env`，或 `moonpub login` 后走 cookie 模式）。
- `moonpub doctor` 还会追加 8 个微信命令的通道矩阵（`wechat_channels[]`：`command`、
  `configured_auth_method`、可选 `env_override`、`resolved_channel`、`cookie_supported`，
  全部来自唯一的 `config::resolve_channel` 事实源）与本地 IP 白名单视图（`whitelist`）。
  两者都只读本地文件：不调微信 API、不打开浏览器，也不改变 `warnings[]`。
- `moonpub wechat-health` 默认只读本地：只读已保存的会话文件元数据（`session_source` 为
  `file` 或 `none`），不打开浏览器；只有显式 `--headed` 才走既有浏览器探测（`session_source`
  为 `browser`）。它同时输出与 `doctor` 同源的 `whitelist` 视图。
- appsecret 通道遇到微信 `40164 invalid ip` 时，以 `wechat_ip_whitelist_blocked` 失败（退出码
  `78`，`retryable=false`），不再混进通用 `push_failed`。只有这个错误会在 `error/v1` 里追加
  可选字段 `errcode`、`current_ip`、`channel`、`configured_auth_method`、`retryable`、
  `drift_detected` 与 `suggested_actions[]`（顺序为 `stabilize_egress` → `add_to_whitelist` →
  `rerun_command` → `switch_channel`，按需出现）；其它错误保持原形状。`current_ip` 只来自
  本次微信错误文本。`40164` 永不自动重试；只有在交互终端且不带 `--json`、失败发生在副作用
  之前（token 阶段）时才提示一次：`y` 对同一操作最多重试一次，`m` 只写「我已加白」时间戳
  不解除阻塞，`n` / 回车 / EOF 视为否。非 TTY 与 `--json` 不提示、不等待、不重试。
- 可选白名单诊断设置：`[wechat] expected_egress_ip`（或 `WECHAT_EXPECTED_EGRESS_IP`，IPv4/IPv6
  字面量，只用于判断出口漂移，绝不当作 `current_ip`）与 `[wechat] whitelist_policy`（或
  `WECHAT_WHITELIST_POLICY`：默认 `guide`，或 `browser_assist`）。非法取值以 `invalid_config`
  （退出码 78）报错并点名 key。
- 白名单状态在 `.moonpub/wechat-whitelist-state.json`，浏览器辅助回执在
  `.moonpub/wechat-whitelist-receipts.jsonl`（最多保留最近 50 条）。Phase 1 不新增
  `wechat-whitelist` 命令；要清空本地诊断，删除 `.moonpub/wechat-whitelist-state.json`、
  保留 `.moonpub/wechat-whitelist-receipts.jsonl` 即可，`moonpub doctor` 会回到无观测状态。
  这两个文件都只影响本地，不触碰远端账号与白名单。
- `moonpub doctor` 还会打印 `ai_status:` 一行：解析后的 provider 与 model，以及 key 来自
  三个来源里的哪一个（`moonpub.toml` 的 `[ai] api_key`、`{PROVIDER}_API_KEY`、再是
  `AI_API_KEY` 兜底）——顺序和真正发请求时一致，所以照这一行改环境确实会改变发出去的
  那一份。key 设了但是空串会明说（它会带着空头 `Bearer` 真的发出去）；provider 名字
  不支持会在你花掉一次请求之前就点名；完全没有 key 时，这一行会说清哪些命令需要它
  （`write` / `expand` / `polish` / `ship --ai`）、而普通的 render + push 不需要。
  它只陈述事实：不新增 `warnings[]` 条目，退出码仍是 0。
- `push` 遇到文章包旁已有 `.media_id` 时，会先建新草稿并更新本地 `.media_id`，
  成功后按旧 `media_id` 尽力删除旧草稿（best-effort）；不会按标题删除，避免误删同名草稿。
- `--temporary-profile` 让推送后的后台自动化使用一次性隔离 Chrome profile，
  通常需要重新扫码。
- `delete-draft` 是立即删除：没有 `--dry-run`，`media_id` 之后的任何参数都会被拒绝而不是被忽略。固定参数个数的命令（`status` / `version` / `workspace` / `layout-recipes` / `list-drafts` / `fetch` / `delete-draft`）同样拒绝多余参数。
- `publish`、`update-draft`、`ship`、`export` 与 `render` / `cover` 遵循同一套参数规则：
  flag 写在路径前后都行；缺值、未知 flag、多余位置参数都会非零退出。这条规则同时保证
  Obsidian 插件发出的 `ship --ai <路径>` 能正常解析。
- `test-yulan --title` / `--to` 后面必须跟值：紧跟另一个 flag 会报缺值，
  不会被当成标题。
- `configure [<step>..]` 只接受这些步骤名：`yuanzhuang`、`zanshang`、`liuyan`、
  `chuangzuo`、`moban`、`yulan`。不传步骤表示执行全部；拼错的步骤名会非零退出，
  不会被静默跳过。
- `configure` 的每一步都是软失败，退出码仍为 0；但被跳过或未能确认的步骤会在收尾
  那一行逐条点名（带原因码和一条可直接粘贴的下一步），这一轮就不会再打 `✓ done`。
  重跑命令只点名上面那六个可选步骤；`baocun` / `fucha` 不可单独重跑，只能重跑整条流水线。
- 最终发布始终由人工在微信后台确认，这是设计边界。
- `mark-published` 写入统一发布台账（`<articles>/.moonpub/publish-ledger.json`，可用
  `MOONPUB_PUBLISH_LEDGER` 覆盖）。默认平台 `wechat` 同时保持历史行为：把 ready 包移动到
  `Articles/published`；其它平台（`xhs`、`wechat-channels`、`bili`、`youtube`、`douyin`、
  `kuaishou`）只记 `--url` 与时间戳。
- 某平台记为 `Published` 后，同文章的后续发布会被拦截：`push`、`ship`、`ship --ai`、
  `xhs-publish --execute`、`channels-publish --execute`、`douyin-publish --execute`、
  `kuaishou-publish --execute`、`bili submit/images --execute`、`youtube upload --execute`、
  `publish-all` 都会在任何副作用之前拒绝；
  设 `MOONPUB_PUBLISH_IGNORE_LEDGER=1` 可显式绕过。`--article <article.md>` 用于把合规包/视频
  关联到文章 slug（`xhs-publish`、`channels-publish`、`douyin-publish`、`kuaishou-publish`、
  `bili submit/images`、`youtube upload`）；没给就不会猜 slug，也不会写台账。
- `publish-status [article.md] [--platforms wechat,xhs,...]` 输出每篇文章的跨平台矩阵
  （`published` / `package_ready` / `previewed` / `not_published`）；台账没有记录时，公众号会回退读
  `Articles/published/<slug>.md` 推断并在 detail 里说明。`--json` 输出 `publish-status/v1`。
- `publish-all <article.md>` 默认只出计划，`--execute` 才真发。除 `Published` 外，
  `PackageReady` 条目（草稿已推 / 表单已填 / 待核实）也会跳过以避免重复副作用；缺少包或视频输入时
  该平台报 `missing_input`（`kuaishou` 需要 `--kuaishou-package <dir>`，给了之后 `--execute` 会
  调用 `kuaishou-publish` 填表并停在人工点发布前，加 `--kuaishou-confirm-publish` 才点发布）。完成的
  `PackageReady` 平台用 `moonpub mark-published <article.md> --platform <id> --url <url>` 收口。
  抖音与快手默认只填表停在发布前，加 `--douyin-confirm-publish` / `--kuaishou-confirm-publish`
  （需配合 `--execute`）才由 `publish-all` 替平台点发布（仍走各平台自己的回执闸 ）。
  B 站接受 `--bili-package <目录>`（`package-all` 的 `bili/` 离线包）、`--bili-video <文件>`
  或 `--bili-image <文件>... --bili-text <正文>`；同时给出时按 video > package > image/text 取第一个。
  带 `--bili-package` 时，`--execute` 读取包内 `text.txt` 与 `assets/` 并调用
  `bili images --text ... --image ... --execute`，回执只记 `PackageReady`，等待
  `moonpub mark-published <article.md> --platform bili --url <链接>` 收口。包内
  `checks.json.copy_risk` 记录与重扫 `text.txt` 发现的 `high-risk` 广告法命中合并进
  `loaded.copy_risk_high`，仍有命中时 `--execute` 在传图之前拒绝（预演仍可看计划，
  `notice` 级只警告）。
  `--json` 输出 `publish-all/v1`。`--explain` 只输出逐平台计划（动作 + 稳定规则码 + 人读原因）
  并直接退出，即使同时带 `--execute` 也不执行也不碰平台（`--json` 输出 `publish-plan/v1`）；
  普通运行消费同一份计划，解释与实际执行不会分叉。
  `--material <目录>` 读取 `<目录>/manifest.json`（`package-all/v1`），把状态为 `built` 且
  `overall_passed=true` 的包填进缺失的 `--xhs-package` / `--channels-package` /
  `--douyin-package` / `--kuaishou-package` / `--bili-package`；显式包参数与
  `--xhs-longform` / `--douyin-article` 车道永远优先，清单 `inputs.slug` 与当前文章不一致时
  在任何副作用前以 `BuildFailed`（step `package-all`）报错；它只读清单并检查目录，
  `--explain` 仍然是零副作用。`--xhs-longform` 直接从小红书「写长文」导入文章正文
  （共用 `xhs-longform` 同一条文案高危词门禁：预演警告并在 `copy_risk_high[]`
  列出，`--execute` 在台账与浏览器之前拒，只有浏览器确认已发布才记 `Published`；
  该车道没有单独的 `--ai` 参数，AI 声明写在文章 frontmatter `ai_generated: true`，
  `--execute` 同样在台账与浏览器之前按 AI 声明门禁硬拒（AI 写作命令 `write` /
  `expand` / `polish` / `draft-from-inbox` / `ship --ai` 会自动写这个标记））；`--douyin-article` 直接把文章填进抖音「文章」
  编辑器（需要封面，默认文章目录或 `ready/` 下的 `<stem>.cover.png`，未带
  `--douyin-confirm-publish` 停在发布前，回执最高 `PackageReady`，核实后 `mark-published`；
  文章 frontmatter `ai_generated: true` 时同样在开浏览器之前按 AI 声明门禁硬拒，AI 拒绝优先于
  文案高危词拒绝）。
  `--twitter-media <文件>...` 配 `--twitter-text <文案>` 或 `--twitter-text-file <文件>`
  （两个文案参数同时给会报错，至少给一个该平台才会排进计划）走 twitter-publish  车道
  （共用其文案高危词门禁：`--execute` 对解析后文案的 `high-risk` 命中在开浏览器 前以
  `BuildFailed` 拒绝）；`--youtube-video <文件>`（配 `--youtube-title` / `--youtube-desc` /
  `--youtube-privacy`）走 youtube upload 车道（共用其文案高危词门禁：`--execute` 对标题 /
  非空描述 / 每个非空标签的 `high-risk` 命中在读凭据或开浏览器之前以 `BuildFailed` 拒绝）；
  `xhs-longform` / `douyin-article` / `twitter-publish` / `youtube` 仍可单独运行。
- `package-all <article.md> --out <目录>` 从同一份素材在 `<目录>` 下生成五个离线包
  （`xhs` / `douyin` / `kuaishou` / `channels-image-post` / `bili`），写 `<目录>/manifest.json`
  （`package-all/v1`），并给出下一步 `moonpub publish-all ... --material <目录>` 预演命令
  （离线包由清单自动推导）；不登录、不上传、
  不发布（`publish_action` 仍是 `none` / `manual`）。显式参数优先于发布文案
  （`--title` > 推荐标题，`--douyin-title` > `--title`，`--tags` > 话题标签，
  `--copy-file` > 正文），每个值的来源记在 `inputs.*.source`，缺失的输入不代写。
  各平台自己的门禁原样执行、不自动豁免（`--allow-terms` 只转发给小红书和视频号）；
  `--max-images`（1..=30，默认 18）按各平台上限钳制（小红书 / 快手 18、抖音 30、B 站 9）；
  `--ai` 转发给小红书、抖音、快手、视频号与 B 站（文章 frontmatter `ai_generated: true` 同源），
  这些包的 `ai_declaration_required=true`（小红书 / 抖音 / 快手 / B 站写 `checks.json`，视频号写
  `compliance.json`）会被各自发布车道消费：`--execute`
  在开浏览器 / 传图之前硬拒，预演照常出计划并打印警告。
  某平台构建报错时仍写出 manifest
  再以 `BuildFailed` 退出；包已生成但 `overall_passed` 为 false 时命令成功退出，并在
  `not_passed_platforms` 列出。`next_step` 用 `--platforms` 选中所有已生成且通过的平台，
  并用 `--material <目录>` 指向本次清单（小红书 / 抖音 / 快手 / 视频号 / B 站）；
  快手在 `--execute` 时经 `kuaishou-publish` 填表，默认停在人工点发布前（加 `--kuaishou-confirm-publish` 才点发布），之后用
  `moonpub mark-published <article.md> --platform kuaishou --url <url>` 记台账。
  B 站包走 `--bili-package`：只收 jpg/jpeg/png/gif（1..=9 张），禁词（含裸域名）命中或正文超过 2000 字
  会让 `checks.json` 的 `passed` 为 false，日期与 AI 声明只标记人工核实；发布文案缺失时
  正文用占位符（`text_is_placeholder`），`publish_action` 保持 `none`；`checks.json` 另写非阻断
  `copy_risk` 段（扫 `text.txt` 的广告法词，不翻 `passed`）；
  `publish-all --bili-package <目录> --execute` 合并记录与重扫 `text.txt` 的 `high-risk` 命中，
  仍有残留就在传图之前拒绝（旧包没有该段或打包后改写文案同样拦得住，`notice` 级只警告）；
  `checks.json.ai_declaration_required=true` 的 AI 声明包同理在传图之前硬拒（AI 拒绝排在
  文案高危词拒绝之前，预演照常出计划并打印警告，旧包无该字段按 false）；
  用 `moonpub publish-all <article.md> --platforms bili --bili-package <pkg>/bili --execute`
  发出的是 B 站图文动态，回执只到 `PackageReady`，核实后用
  `moonpub mark-published <article.md> --platform bili --url <链接>` 记台账。
  `--json` 输出 `package-all/v1`。

youtube 子命令签名：

```
moonpub youtube status
moonpub youtube auth
moonpub youtube upload <video.mp4> [--title <文本>] [--desc <文本>] [--tag a --tag b] [--privacy private|unlisted|public] [--via auto|api|browser] [--kids yes|no] [--article <article.md>] [--execute]
```

youtube 行为说明：

- **两条车道，一份判据。** `YOUTUBE_CLIENT_ID` + `YOUTUBE_CLIENT_SECRET` + 一个
  refresh token（来自 `YOUTUBE_REFRESH_TOKEN` 或 `auth` 写的文件）三样齐了就走官方
  YouTube Data API v3，缺任何一样退到 Studio 上传页。`videos.insert` 只接受 OAuth、
  不接受 API key，所以对一个不愿去 Google Cloud 建项目的写作者来说，自动化是**主路径**，
  不是一句「请先配置 YOUTUBE_CLIENT_ID」。
- 选车道的是一个纯函数，预演与真跑共用，所以 `lane:` 行不会与实际走的那条不一致。
  `--via api` 在凭据不齐时是**拒绝**而不是静默降级（预演讲的是 API、实际却开了浏览器，
  两边报的风险等级就不是同一回事）；`--via browser` 即使有凭据也不碰 API。
  `cdp` 作为 `browser` 的别名接受。
- `status` 全程离线：每个变量只打 `set` / `unset`，令牌文件分三种状态
  （`absent` / `present, refresh token usable` / `present but unreadable or without a
  usable refresh_token`——文件坏了被当成「没文件」，用户就会去重跑 `auth` 覆盖自己
  手改的那一行），再说清 `--via auto` 会选哪条车道与下一步。全空白的值不算凭据。
  缺 client 对时提示指向 Google Cloud Console，**不指向** `moonpub youtube auth`
  ——那条命令正好需要这两个值，指过去就是死循环。
- `auth` 监听 `http://localhost:8765`（Cloud Console 里必须登记同一个 redirect URI），
  最多等 120 秒。回调内容是本机任何进程都能构造的，所以先验 `state` 再转达
  用户自己点的「拒绝」。refresh token 写入 `~/.config/moonpub/youtube-oauth.json`
  （权限 0600），换 token 的凭据只进 POST body，不进 query。
- 校验在选车道之前完成，所以预演讲的错与真跑一模一样：文件必须存在且是非空普通文件；
  标题必填（没给就用文件名去后缀）且按**字符**计数（上限 100，中文一字算一个）；
  描述上限 5000。容器格式看**魔数**（`mp4` / `mov` / `mkv` / `webm` / `avi`），
  认不出按 `application/octet-stream` 上传并提示，不硬拦；扩展名与魔数不一致时以魔数
  为准并提示。重复的 `--tag` 按首次出现顺序合并、忽略大小写去重；标签总长超过 500
  字符只提示不拦——那个平台口径本轮没有真机复核。
- **广告法高危词门禁。** 标题 / 非空描述 / 每个非空标签（与 `xhs-publish` 共用
  `src/copy_risk.rs` 扫描器；`notice` 级只警告）命中 `high-risk` 时，预演在 `warnings:`
  段列出；`--execute` 在读凭据或开浏览器之前以 `BuildFailed`（step `youtube`）拒绝，
  `publish-all --youtube-video ... --execute` 继承同一道闸。
- API 车道：`videos.insert` 走 Google 的 resumable 上传协议（init → 一次整体 PUT 流进返回的
  `Location` → `videos.list` 回读 `status.uploadStatus`），但**客户端不做断点续传**：
  不落盘会话、PUT 失败不接着传，重跑就是新开一次上传（「可断点续传」是这个协议名
  的直译，不是本项目的能力）。文件只读句柄不整体进内存。
  **写请求一个重试都没有**：重发 init 就是开第二次上传，还要再占掉当天那 100 次上传额度里的一次。
  Bearer 令牌只发往与 API 根地址同源的主机：`Location` 指向别的域名直接失败而不追随。
  回读失败**不推翻**「平台已经收到字节」这个事实，结果是 `package_ready` 并说明原因，
  绝不会是 `published`。
- 自动化车道：用**独立**的 Chrome profile（`~/.config/moonpub/youtube-chrome-profile`），
  与微信 / 小红书 / B 站都不共用；文件通过 CDP `DOM.setFileInputFiles` 注入，
  不走原生对话框。默认无头运行（不开可见窗口）；`--headed` 才打开窗口，便于首次
  登录或人工核对；无头模式命中登录页会按登录超时报错并提示加 `--headed`。API 车道
  会写 `--tag` 标签；浏览器车道目前只填标题与描述（标签尚未接入 Studio 自动化）。
  它对 `--privacy public` 即使带了 `--execute` 也不按发布按钮，除非显式设
  `MOONPUB_YOUTUBE_ALLOW_PUBLIC=1` 放行。注入文件前先 `canonicalize` 视频路径；
  向导内的查找与点击都限定在 `ytcp-uploads-dialog` 作用域（背景编辑页有看起来可见的
  同名单选），点击坐标先经 `document.elementFromPoint` 校验命中，单选点击回读
  `aria-checked` / `checked`。记 `published` 必须四证齐全：点了 `#done-button`、
  读到视频 id、标题/描述回读一致、且向导内回读到目标可见性单选选中——缺任何一条
  都停在 `package_ready` 并写明原因（如可见性未确认 / 可能是私享草稿）。带 `--headed` 时只要
  发布无法确认（包括报错时）就保留浏览器窗口——关掉浏览器会打断正在上传的任务，
  重跑就会多出一条重复视频；无头模式则打印该提示并关闭浏览器。
  `MOONPUB_YOUTUBE_WAIT_SECS`（默认 180）拉长等文件输入
  与等发布后视频 id 的时长；`MOONPUB_YOUTUBE_CDP_TIMEOUT_MS`（默认 15000）给单次 CDP
  调用设上限，因为页面崩溃后 CDP 调用**永不返回**。
- 每一次运行都以中立回执收尾（`src/receipt.rs`）：`status:` 那一行的措辞**由
  `execution` 派生**而不是另设判据，再加一行给机器的 `receipt:`，字段是 `platform` /
  `execution`（`previewed`|`package_ready`|`published`）/ `url` / `skipped`
  （`dry_run` | `publish_held`）/ `detail`。错误对外是 `youtube_api` 与
  `youtube_auth`；`MOONPUB_DEBUG_PROXY=1` 同样会打这两条链路的代理选择（共用
  `http_client` 策略），且只打脱敏 URL。
- 影响重试策略的平台事实（2026-12-14 对 `developers.google.com/youtube/v3/determine_quota_cost` 复核）：
  **未验证**（testing 状态）的 OAuth 应用授权 7 天过期；`videos.insert` 有自己的配额桶——
  默认每天 100 次调用、每次 1 点，其余端点共用每天 10,000 单位。所以 `quotaExceeded`
  绝不能循环重试：重试不会把额度变多，只会更快烧完当天那 100 次。
- 验证边界：API 车道已经对着本地 mock 端到端跑过（init / PUT / 回读、中途碰到登录页、
  `invalid_grant`、OAuth token 端点），自动化车道的几个判定函数（候选 file input 怎
  么选、字段回读算不算写进去、发布闸门、能否确认）有单测。但自动化车道的 **CDP 调用
  序列没有任何测试覆盖，也从未在真实 YouTube 账号上跑过**——那些选择器是未验证的猜测，
  口径与 `src/xhs.rs` 模块头写明的相同。

twitter-publish 行为说明：

- **一次只发一条推文，只走浏览器车道**：没有 API 车道——2026 年 2 月起 X API 对新开发者
  按量付费、无免费档（发帖 $0.015/条，带链接 $0.20/条），所以本命令在独立 Chrome profile
  （`~/.config/moonpub/twitter-chrome-profile`，不与微信 / 小红书 / B 站 / YouTube 共用）
  里打开发帖入口 `https://x.com/compose/post`。登录由人首次在打开的窗口里完成（用户名密码
  再加 X 要求的两步验证，程序绝不解验证码）；`MOONPUB_TWITTER_PROXY` 给 Chrome 传
  `--proxy-server`（Chrome 不读 `HTTPS_PROXY`）。
- **默认无头运行**：不传 `--headed` 时不打开可见窗口；`--headed` 用于首次登录或观察
  运行过程。无头模式命中 X 登录页会快速失败并提示加 `--headed`。只有 `--headed` 时
  才保留窗口等人工核对；无头模式打印说明后关闭。
- **开浏览器前先过本地校验**：文字上限 280 加权字符（中文按 2、拉丁字符按 1、链接按 t.co
  23 计）；媒体最多 4 张图（jpg/jpeg/png/webp/gif）或恰好 1 个视频（mp4/mov/m4v/webm）；
  图片与视频混放、超过 4 个媒体、未知扩展名直接拒绝。`--text` 与 `--text-file` 同时给会报
  错，不会静默挑一个。
- **广告法高危词门禁**：解析后的推文文字（`--text` 或 `--text-file`）用与 `xhs-publish`
  相同的 `copy_risk` 扫描器重扫，只收 `high-risk` 命中并写进报告的 `copy_risk_high[]`；
  预演照常返回并打印警告，`--execute` 在过台账与开浏览器之前以本地构建失败（`BuildFailed`，
  step `twitter-publish`）拒绝，`notice` 级只警告。
- **`--probe` 只读**：把 `probe.png`、`candidates.json`、`dom.json`、`body.txt`、
  `summary.txt` 落到 `MOONPUB_TWITTER_PROBE_DIR`（默认 `/tmp/moonpub-twitter-probe`），不填、
  不注入、不点击；`--probe` 与 `--execute` 不能同时用。
- **2026-12 新版发帖页布局**：`https://x.com/compose/post` 现在会先弹出
  `role="dialog"` 发帖弹窗、背后才是内联发帖框（弹窗自带的 Post 按钮长期禁用）。
  `--execute` 先关弹窗——优先点弹窗的 Close 按钮，不行再派发合成 Esc——再操作背后的
  内联发帖框。两轮都关不掉时直接停下、不填写也不点击：回执停在 `PackageReady`，
  未确认项为 `dialog`，最后一条 note 说明原因，`--headed` 时窗口保留给人核对
  （无头模式打印说明后关闭）。`--probe` 仍只读，不关弹窗，同样默认无头。
- **新旧提交按钮并存**：先认旧版 `[data-testid="tweetButton"]` /
  `[data-testid="tweetButtonInline"]`，其后是
  `[role="dialog"] button[data-slot="xds-button"].bg-btn-primary` 与关掉弹窗后的
  `button[data-slot="xds-button"].bg-btn-primary`。
- **附件与进度统计限定作用域**：附件、视频、进度条与提交按钮只在发帖 `form` / `dialog`
  作用域内统计，页面其它区域的 `progressbar` 不会被当成上传进度；附件计数兼容旧版
  `[data-testid="attachments"]` 容器，新版退到 `img[alt^="Preview of "]` 预览。
- **三类就绪判据**：图片看按钮可用且预览数量达标（残留 `progressbar` 不挡图片） ；
  视频要视频预览 ≥1 + 按钮可用 + `progressbar` 归零；纯文本要按钮可用 + `progressbar`
  归零。
- **发帖页改版**：X 随时可能改版或弹登录验证；选择器集中在 `src/twitter_publish.rs`
  常量里，本轮已按 2026-12 的 DOM 快照重新对齐，但尚未完成真机 `--execute` 复测——
  运行提前停下时先跑 `--probe` 落盘核对。
- **截不到响应时按未确认处理（2026-12-19 实测）**：真机曾出现「按钮已点、composer 已清空、但
  `CreateTweet` 响应没被 CDP 捕获」的情况；此时回执停在 `PackageReady` 并提示「 勿盲目重跑」。
  请到 `x.com` 主页核对号上有没有这条；确已发出就用 `mark-published --platform twitter --url <链接>`
  入账，不要重跑发帖。
- **Published 只认服务端证据**：只有真点了发帖按钮、截到 `CreateTweet` GraphQL 响应里的推文
  id、且文字/媒体回读一致才记 `Published`，链接为
  `https://x.com/<screen_name>/status/<id>`（响应缺账号名时退到 `/i/status/<id>`）。
  其它结局一律 `PackageReady`，最后一条 note 说明原因；`--headed` 时浏览器窗口保持
  打开直到回车（stdin EOF 后由 `MOONPUB_TWITTER_HOLD_SECS` 决定留场秒数），避免掐掉
  正在上传的视频，无头模式打印说明后直接关闭。
- **等待旋钮**：`MOONPUB_TWITTER_WAIT_SECS`（默认 180）限等登录/发帖框；
  `MOONPUB_TWITTER_POST_WAIT_SECS`（默认 20）限点发布后等 `CreateTweet` 响应；
  `MOONPUB_TWITTER_MEDIA_WAIT_SECS`（默认 300）限等图片/视频上传与转码；
  `MOONPUB_TWITTER_CDP_TIMEOUT_MS`（默认 15000）限单次 CDP 调用。
- **进度输出**：每个阶段（启动 Chrome、页面加载、发帖框、弹窗关闭、文字/媒体、点发布、
  `CreateTweet` 响应）都把耗时打到 stderr，`--json` 的 stdout 不变。`CreateTweet` 响应体在
  `responseReceived` 后按 `requestId` 轮询获取，不再靠两个事件任务对账，快速响应不会漏掉，
  成功的发布也不用再傻等 180 秒登录超时。
- **台账**：传 `--article` 时，统一发布台账在 `twitter` 已标记发布时拦截、成功后按回执入账。
  `publish-all` 通过 `--twitter-media` 配 `--twitter-text` / `--twitter-text-file` 接受同样输入
  （先用 `--explain` 看计划再 `--execute`）；需要人工核验时用
  `mark-published --platform twitter --url <url>` 记账。
- **验证边界**：单测覆盖判据与解析层（加权字数、计划校验、file input 候选选择、文字归一化
  回读、`CreateTweet` 响应解析、图片/视频/纯文本三类媒体就绪判据矩阵、回执映射，以及
  防止命令名落入 `media` 的 CLI 参数解析回归锁）。CDP 调用序列只靠真实账号冒烟验证；
  选择器集中在 `src/twitter_publish.rs` 常量里，2026-12-18 已按真实发帖框校准，本轮再按
  2026-12 的 DOM 快照适配（弹窗关闭、作用域采集、附件计数、提交点击与 `CreateTweet`
  回执）。该新版适配尚未完成真机 `--execute` 复测，需先用 `--probe` 与人工 `--execute`
  冒烟核对后再视为已真机验证。

feedback 行为说明：

- **只读写本地、append-only**：记录在 `<articles>/.moonpub/feedback.jsonl`
  （`MOONPUB_FEEDBACK_PATH` 可覆盖路径），一行一个 JSON 对象。不访问任何平台接口或
  浏览器，也不自动抓取指标——数值由你看过后台后手工录入。读取时坏行直接报错并指出
  行号；没有任何指标的记录同样拒绝，避免空快照混进汇总。
- **每篇每平台取最新快照**：`list`、`report`、`brief` 都按 `(slug, platform)` 折叠
  到文件里最后一条快照；文件本身保留全部历史，方便以后算增长曲线。
- **缺值不是 0**：每个指标都可选。平均观看与平均互动率只统计真正带该字段的记录，
  只有点赞没有观看的记录会进入互动总量，但不会凭空算出一个 0% 互动率；
  `--views 0` 是真实零观看，不传 `--views` 则显示 `n/a`。
- **互动口径**：互动量 = 点赞 + 收藏 + 评论；分享单列存储与展示，不进入互动率。
  互动率 = 互动量 / 观看数，内部用万分比存储、文本保留两位小数（`src/feedback.rs`
  的 `format_rate_bp`）。
- **与统一台账联动**：省略 `--url` 时，`add` 从
  `.moonpub/publish-ledger.json` 里同 `(slug, platform)` 的条目回填链接。`report`
  列出已标记 `published` 但还没有反馈快照的台账条目，`brief` 对单篇重复这条缺口。
  `brief` 不会自动重发或改写台账；`published` / `package_ready` 只作为警告，提示下一次
  发布需要显式覆盖。
- **`brief` 是本地事实体检，不是流量预测**：标题长度按小红书尺子（20 字）与公众号
  上限（64 字）检查；摘要与封面给出 info/warn；平台基准来自当前所有文章的最新快照。
  「推荐发布平台」取平均互动率最高者（并列看总观看），不预测流量。
- **默认值与报错**：`list` 默认 `--limit 20`，`report` 默认 `--top 5`；`--limit 0` /
  `--top 0` 给出明确的缺值提示。未知开关、重复开关、多余路径、未知平台和非数字指标
  都在写盘之前失败。`--json` 放在命令前后都支持，分别输出 `feedback-add/v1`、
  `feedback-list/v1`、`feedback-report/v1`、`feedback-brief/v1`。

## 归档与知识闭环

```
moonpub archive <plan|apply|verify> [子命令选项]
                                      归档到 Obsidian vault：预演、应用已保存计划与校验（默认只读）
moonpub retention <scan|apply> [子命令选项]
                                      把本地产物归入 git / obsidian / discard / manual 四档（默认只读）
moonpub loop <status|review|advice> [子命令选项]
                                      查看输入→输出→存档→复盘→优化→重构闭环及断点
```

archive 子命令：

- `moonpub archive plan [--scope <路径|glob|类别>]...` —— 只读扫描可追溯条目、
  frontmatter 缺项、断链与目标目录；把封签计划（`seal` 是去掉 `seal` 后规范 JSON 的
  sha256）写到 `<articles>/.moonpub/archive-plan-<unix>.json`，不碰 vault；
  `--json` 输出 `archive-plan/v1`。
- `moonpub archive apply --plan <文件> --yes` —— 重新验签已保存计划，写入带 marker
  与 `lifecycle: 存档` / `archived_from` 的归档副本，并在
  `<vault>/_archive_manifest.json` 记录幂等键；缺 `--yes`、计划被篡改或不可读、
  manifest 损坏时拒绝且零写；已存在目标计入 `conflicts` 且绝不覆盖；
  `--json` 输出 `archive-result/v1`。
- `moonpub archive verify [--scope ...]` —— 只读检查必填字段缺失、断链与归档重复条目；
  `--json` 输出 `archive-verify/v1`。

retention 子命令：

- `moonpub retention scan [--root <目录>]` —— 只读：按一张有序策略表把文件分到
git / obsidian / discard / manual，统计体积，被 markdown 链接、发布台账或
feedback 记录引用的产物受保护，凭据文件只提示不删，被跳过的 dataless 占位文件
计数，并把封签报告写到 `<articles>/.moonpub/retention-report-*.json`；发布台账
不可信（旧格式无审计链 / 链校验失败 / 不可读）时按 fail-closed 降级而不是整轮
报错：已读入的条目仍用于引用保护，报告带 `ledger_warning`，所有丢弃候选改判
`manual` 且 `basis: manual.ledger-untrusted`；`--json` 输出 `retention-report/v1`。
- `moonpub retention apply --report <文件> --yes` —— 重新验签、二次复核引用后，
只删 basis 仍指向丢弃策略规则且已过期的丢弃档条目；台账已变成不可信且报告里
含任何丢弃项时整单拒绝；缺 `--yes` 拒绝且不删任何东西；`--json` 输出
`retention-result/v1`。

loop 子命令：

- `moonpub loop status` —— 从发布台账、feedback、归档清单与 vault 教训目录实时算出六个环节记录，
  并列出断点（`published_without_feedback`、`lesson_without_guard`）；`--json` 输出 `loop/v1`，
  含 `total_breaks`、`truncated` 与可选的 `ledger_warning`。
- `moonpub loop review [--window 7d|30d] [--write]` —— 反馈复盘（默认窗口 `30d`，
  只读预演）；每条观测记录带 `observed_at` 与 `missing`；`--write` 才落盘到 vault 复盘目录；
  `--json` 输出 `loop-review/v1`。
- `moonpub loop advice` —— 只读的优化 / 重构候选：有可独立验证证据的列 `suggested`，
  证据不足的降 `watch` 并标 `missing_evidence: true`；候选只是建议、从不自动执行；
  `--json` 输出 `loop-advice/v1`。

archive / retention / loop 行为说明：

- **默认只读预演**：`archive apply` 与 `retention apply` 缺 `--yes` 就拒绝且不写盘
  （退出码 2、零写），并输出与成功同 schema 的拒绝外信封：
  `action: "refused_needs_confirmation"`、`requires_confirmation: true`、计数全 0，
  且 `next_command` 带 `--yes`；`archive plan` 只在 `<articles>/.moonpub/` 写封签
  计划文件（不碰 vault）；`loop review --write` 是另一条唯一写路径。重复开关、
  多余位置参数、未知开关与非法 `--window` 都在读写之前失败。
- **统一契约外信封**：所有 knowledge `--json` 输出都带 `schema`、`version`、`action`、
  `next_command`、`requires_confirmation` 与 `redacted`（默认 `true`）；
  `requires_confirmation` 只在仍需显式 `--yes` / `--write` 才有 `true`。
- **只读本地事实源**：vault 根目录来自 `MOONPUB_KNOWLEDGE_VAULT`（缺省为 articles
  根），`MOONPUB_KNOWLEDGE_MAP`（`key=dir;key=dir`，key 为类别英文 id）可覆盖单条映射，
  未知 key 直接报错（fail-closed）；不调平台 API、不开浏览器。
  dataless 云占位文件会被跳过并计数，既不读也不删。
- **保留必须挂理由**：每条保留都落在闭集理由（`referenced`、`evidence`、`published`、
  `only-copy`）里；不可读或无法判定的条目归入 `manual`，永不自动删除。
- **M3 归档 / retention / loop 引擎**：`archive plan|apply|verify`、`retention scan|apply`
  与 `loop status|review|advice` 已完整落地（frontmatter 契约、封签计划/报告、
  marker/manifest 幂等写、引用保护、六环节与断点实时复算、带 `observed_at`/`missing`
  的诚实复盘、按证据分级的候选）；`loop review` 仍是只读预演，带 `--write` 才落盘。

## 导入与研究

```
moonpub fetch <url>                   抓取微信文章（Chrome）或公开 http/https 网页（无 Cookie）并提取标题、作者与正文
moonpub intake feishu <file> | --latest | --query <kw> | --minute-token <t>
                                      导入飞书秒记 / 妙记到 Obsidian Inbox
moonpub intake photos <文件或目录>... [--analyze-images] [--draft] [--preview] [--no-open] [--push]
                                      导入一组真实照片到 Inbox/Photos
moonpub intake video <url> [--vault <目录>] [--draft]
                                      复用 vault 里已归档的视频逐字稿
moonpub radar <add|list|import|analyze|suggest|scrape|velocity|lowfans> ...
                                      存储并分析平台热点样本
moonpub extract <url|file|dir> [--out <dir>] [--platform <name>] [--lang <code>] [--media none|cover|audio|video|all] [--ai] [--summary] [--hooks <n>] [--script] [--translate <lang>] [--ocr] [--blueprint] [--check-blueprint] [--strict] [--export-cards] [--export-brief] [--declare-ai] [--title <title>] [--contact-sheet] [--sheet-frames <n>] [--whisper-model <path>] [--whisper-bin <path>]
                                      拆解公开链接或本地素材：元数据、文稿、媒体与可选 AI 摘要 / 钩子 / 脚本 / 翻译 / OCR
moonpub bili <login|search|popular|view|subtitle|whoami|stat|submit|images|article> ...
                                      读取 B 站；只有 --execute 才真的投稿（含专栏长文）
moonpub xhs-skill-upload <skill-dir-or-zip> [--name <name>] [--skill-id <id>] [--intro <text>] [--details <text>|--details-file <file>] [--version <ver>] [--tag <tag> ...] [--execute] [--headed] [--temporary-profile]
moonpub xhs-longform <article.md> [--title <text>] [--desc <text>] [--tags <a,b>] [--ai] [--execute] [--headed] [--temporary-profile]
moonpub douyin-article <article.md> [--title <text>] [--summary <text>] [--tags <a,b>] [--cover <img>] [--head-image <img>] [--music <keywords|auto|none>] [--execute] [--confirm-publish] [--headed]
                                      上传本地 Agent Skill 到小红书 RedSkill；默认预演，--execute 才发布
moonpub xhs-keywords <种子词> [--depth 1|2] [--headless]
                                      读小红书搜索下拉词；只读、不登录
moonpub wiki import [--from <dir>] [--out <dir>] [--dry-run]
                                      把 IDE 的 repowiki 导出导入 docs/wiki
```

xhs-keywords 行为说明：

- `xhs-keywords` 只读且**不登录**：只打开公开的 explore 页、在搜索框里键入种子词、
  读联想面板文本。不点搜索、不回车提交、不打开任何笔记、不发任何互动。它恒定跑在
  一次性 Chrome profile 上，既不读也不写 `~/.config/moonpub/xhs-session.json`——
  登录后的联想词带个性化，词库就不可复现了。
- 默认开真实浏览器窗口。2026-12-13 实测同一出口下 `--headless` 会被风控拦成
  「当前网络存在风险」拦截页（错误码 300012），而有头窗口读到了 10 条真实联想词。
  命令会把这张拦截页直接报出来，而不是报「搜索框找不到」——两种失败要修的地方
  完全不一样。
- 联想词是从 DOM（`.sug-container-wrapper .sug-item`）读的：先等防抖，再连续两次读到
  完全一致才算稳定。裸调联想接口会被拒（2026-12-13 实测：`edith` 返回 `code:-1`，
  `www` 返回网关错误），所以只能让页面自己发请求、我们读 DOM。
- `--depth 1`（默认）只读种子词的一级联想词；`--depth 2` 再对每个一级词读一层。
  每层多少条以页面实际返回为准——2026-12-13 实测是 10 条，但那不是平台承诺，
  实现里不假设这个数。
- 中文走 CDP `Input.insertText`：逐字敲会失败，因为 US 键盘布局里没有 CJK 键位定义。
- 每个词还会按句式打一个**本地意图标签**：找需求（「什么…可以」「哪里有」）、找选项（比较 /
  推荐类）、做决策（确认 / 避坑类），外加一条疑问词线索（「什么」兴趣、「有没有」探索、
  「怎么 / 如何」执行）。分桶只看词面、是本地启发式而不是平台数据；一个标记都没命中的词
  留在 `unknown`，**不会**被硬塞进某个阶段——实测词库里这一类通常是大头。`--json` 在
  `intent` 里给出四个阶段的计数和每个不重复词的标签，`nodes[].suggestions` 仍是字符串数组。

intake 行为说明：

- 两个输入源的保守默认都是 `--draft --preview`；只有显式 `--push` 才继续推进到
  微信草稿。预览分两级：本地 HTML 预览（`moonpub preview`，不需要凭证）和微信
  后台预览发送（`configure` 的一部分，或单独 `test-yulan`）。
- 两个来源的 flag 与位置参数顺序无关：`intake photos --draft photos/day1`、
  `intake photos a.jpg --draft b.jpg`、`intake feishu --draft minutes.txt` 均可解析。
  `--query` / `--minute-token` 必须带一个值：下一个 token 若是 flag 就报「缺值」，
  不会把开关当成关键词或 token 吞掉；同时给出多个来源（文件、`--latest`、
  `--query`、`--minute-token`）会报文档用法，而不是挑第一个后丢掉其余 token。
- 飞书官方妙记路径（`--minute-token` / `--latest` / `--query`）按统一输入元数据的
  `external_id` 幂等：重复执行复用同一 Inbox 文件，重复生成草稿复用同一草稿路径并以
  `action: "created" | "updated"` 区分；`minute_token` 保留为来源专属兼容字段。
- `intake photos` 把真实图片归档到 `Inbox/Photos/`，写统一 Inbox 元数据
  （`source: photos`、`type: photo-note`、`external_id`、`captured_at`），并基于
  文件路径 / 大小 / 时间生成事实型素材稿。`--analyze-images` 是显式 OpenAI 专属
  选项：最多 5 张 jpg/jpeg/png/webp（单张 8 MiB、合计 20 MiB）做谨慎的可见信息
  描述，结果写回 Inbox 并标为「需人工核对」，绝不自动推送微信草稿。
- `intake video` 自己**不解析 vault**：它调用 `vkh check <url> --json`（可用
  `VKH_BIN` 换二进制、`--vault` 指定 vault），把 vkh 的退出码当契约 —— `0` 命中、
  `1` 新来源、`2` 参数错、`3` 命中但缺文件。命中时把已归档逐字稿复制进
  `Inbox/Video/`，写明 `source: video-knowledge-hub`、`type: video-notes`、
  `external_id`、`original_file`，有开发笔记时另记 `vault_notes`；逐字稿自带的
  frontmatter 会被剥掉，Inbox 只保留一份元数据。重复执行按 `external_id` 原地更新。
  新来源**返回非零退出**：此时没有任何素材可交下游，报成功会让下一步拿着空文件继续跑。
  逐字稿超过 6 万字会截断，并在正文里写明截断位置，不静默少内容。

radar 子命令签名：

```
moonpub radar add --platform <name> --keyword <text> --title <text> [--url <url>] [--author <name>] [--likes/--collects/--comments <n>] [--views <n>] [--followers <n>] [--read-base <n>] [--source <text>]
moonpub radar list [--platform <name>] [--keyword <text>]
moonpub radar import <file.csv> [--platform <name>]
moonpub radar analyze <article.md> --platform <name> [--top <n>]
moonpub radar suggest <article.md> --platform <name> [--top <n>]
moonpub radar scrape --platform <name> --keyword <text> [--count <n>] [--url <url>]
moonpub radar velocity [--platform <name>] [--keyword <text>] [--top <n>]
moonpub radar lowfans [--platform <name>] [--keyword <text>] [--top <n>] [--max-followers <n>] [--min-views <n>] [--max-baseline <n>] [--min-ratio <x>]
moonpub radar digest [--platform <name>] [--keyword <text>] [--top <n>]
```

radar 解析与参数顺序无关：带值 flag 可以出现在任意位置，`import` / `analyze` /
`suggest` 的文章或 CSV 路径写在 flag 前、后都有效。带值 flag 后面紧跟另一个开关时，
现在会明确指出缺值的是哪个 flag（`radar list --platform --keyword` →
`missing value for --platform`，rc=1），不再把开关当成值后返回 rc=0 的空结果。
多余路径、未知开关、重复开关一律报错，用户给的 token 不会被静默丢掉。

`radar suggest` 在标题候选、钩子与证据链自检之后给出「历史依据（经验反哺选题）」段：
按当前文章 slug 从 `.moonpub/feedback.jsonl` 取各平台最新反馈（目标平台排最前，逐条标
注录入时间、出处、指标、互动率与链接），并在 `30-INDEX/reviews/` 下找提及该 slug 的
复盘文件（最多列 3 份）。关联不上时明确写「无历史依据」；反馈文件读不出来时明示读取
失败，不把它当作无历史依据。这段只做可追溯引用，不改候选标题或置信度。

每处钩子现在打印 `证据来源：<source> · 定位：<ref_id>`，末尾追加「证据来源与风险提示」
段：只汇总本轮实际读到的数据计数（正文钩子及来源标签、一句话标题候选、
`trends.jsonl` 平台样本、关联的 `.moonpub/feedback.jsonl` 反馈、提及该 slug 的复盘），
绝不编造来源。`风险提示` 只报基于同一批本地数据的确定性条件：平台样本为 0 或少于 5 条、
展示的趋势样本缺 `url` 或互动字段（评分按 0 计，不代表真实零互动）、因无出处被剔除的钩子、
当前标题体检提示数、历史依据缺失或读取失败，并固定提示候选仅抽取正文现成句子、发布前仍
需人工核对事实、合规门禁与手机预览。

`radar import` 的 `likes` / `collects` / `comments` / `views` / `followers` / `account_read_base`
列可以留空，但填了必须是非负整数；`views` 也认 `播放量` / `浏览量` / `阅读量` / `read_num`，
`followers` 也认 `fans` / `粉丝` / `粉丝数`，`account_read_base` 也认 `read_base` / `阅读基线` /
`历史阅读基线` / `账号日常阅读量`。填错会报
`invalid csv: line N: invalid unsigned integer in '<列名>' column: '<原值>'`，且整批不写入
（不会先写入前面的行再报错），互动与低粉对标数据不会被静默丢掉。

`radar scrape` 的 `--platform` 决定抓取入口，当前登记的平台：

| `--platform` | 入口 | 类型 | 备注 |
| --- | --- | --- | --- |
| `wechat` / `微信` | 搜狗微信搜索 | 关键词搜索 | `--keyword` 拼进查询串 |
| `xiaohongshu` / `xhs` / `小红书` | 小红书搜索页 | 关键词搜索 | `--keyword` 拼进查询串 |
| `youtube` / `yt` / `油管` | YouTube 搜索结果页 | 关键词搜索 | 客户端渲染，走页面内嵌 `ytInitialData` 专用解析；播放量进结构化 `views`（只认实测形状），显示原文仍写进 `source`，两者都不进 `likes` |
| `aihot` | `https://aihot.news/` | 榜单 | URL 固定 |
| `github-trending` / `github` | `https://github.com/trending` | 榜单 | 标题形如 `owner / repo` |
| `google-trends` / `gtrends` | 每日热搜 RSS | RSS | 默认 `geo=US`；`geo=CN` 返回 400，换地区用 `--url` |
| `v2ex` | `https://www.v2ex.com/index.xml` | Atom feed | 走现有 feed 解析，零专用代码；标题带 `[节点]` 前缀，源站标题里的空格原样保留 |
| `github-search` / `gh-search` | GitHub 仓库搜索 API | 关键词搜索 | JSON 专用解析；标题是 `owner/repo`，星标与语言进 `source` 不进 `likes`；`per_page=30` 单页上限 |

榜单型平台没有关键词搜索页，URL 固定：`--keyword` 仍是必填参数，但只作为样本标签写进
`trends.jsonl`（`radar analyze` / `suggest` 按它分组）。未登记的平台名会落到搜狗兜底 URL，
所以与其猜平台名，不如直接给 `--url`。

`aihot` / `github-trending` / `google-trends` 三个平台都用真实二进制验过：各抓 8 条，全部是
真实标题（`aihot` 是热点标题、`github-trending` 是 `owner / repo`、`google-trends` 是每日
热搜词）。`youtube` 用真实二进制验过（2026-12-13）：`rust cli` 抓 5 条、`小红书运营` 抓 3 条，
全部是真实搜索结果标题，每条带 `videoId` 链接、频道名与播放量。`v2ex` 与 `github-search` 也在
2026-12-13 用真实二进制验过（curl 后端）：各抓 8 条，全部是真实条目——`v2ex` 是带 `[节点]` 前缀的
帖子标题，`github-search` 是 `owner/repo` 加仓库链接、作者与 `source` 里的星标和语言
（`likes` / `collects` / `comments` 全为 null）。

需要专用解析的已登记平台有两个：`youtube`（搜索结果页是客户端渲染的，通用标签启发式只会抽到
页脚文案，实测抽到「YouTube 的运作方式」）与 `github-search`（响应是 JSON，标签启发式读不了；
解析失败一律回空，**不**回落通用启发式，否则限流错误体里的文案会被当成标题写进
`trends.jsonl`）。`v2ex` 不需要新解析器：Atom 条目在 `<entry>` 里，现有 feed 解析直接可用。

`v2ex` 与 `github-search` 的载荷不是 HTML（Atom / JSON），固定走 curl 拿原始响应体，不走
`playwright-cli`：snapshot 是无障碍树，JSON 解析会直接失败、feed 标记（`<feed` / `<entry>`）
也不会出现在里面，于是静默抽到 0 条，而且 snapshot 没有 HTTP 状态码，用户连「被拦住了」都看不到。
这条判断是按 snapshot 的形状推出来的，本机没有 `playwright-cli`，「装了却不强制 curl」的后果未实测。

`github-search` 未认证限流 10 次/分钟，403 多半是限流（错误体是 JSON，解析失败回空，0 样本消息会
带出 HTTP 状态）；`per_page=30` 是单页上限，`--count` 更大时拿不到更多，需要更多用 `--url`。

`radar velocity` 行为说明：

- 它比的是**增量**不是总量：把 `trends.jsonl` 里同一条热点的最早与最新两次带时间戳的快照
  配成一对，算 `Δviews/h`（没有播放量就退回互动分增量并标 `views n/a`），按增速降序输出，
  每行同时给**总量排名**（`total #N`）做对照——总量第一、增速垫底的那条才是早就停涨的老爆款。
- 配对键优先 `url`，没有链接才退回 `(platform, title)`。搜索结果会漂移：2026-12-13 实测同一
  关键词两次抓取各 8 条，只有 6 条再次出现，剩下 4 行只有一次快照、被如实计入 `skipped`，
  不会当成零增长混进榜里。
- 只用带 `captured_at` 的快照。2026-12 之前写入的旧行没有这个字段，整组归入 `undated`
  （无法计算），绝不当 0 参与计算；两次快照落在同一秒（`same-instant`）同样不计。
- **只做两点比较**：只标 `growing` / `flat` / `falling`，不判「已减速」——那需要至少三次快照。
- `span` 列是两次快照的真实间隔。间隔越短，每小时增量越容易被单次抖动放大，跨小时复扫才稳。
- 真实二进制实测（2026-12-13，`youtube` / `rust cli tutorial`，两次抓取间隔约 5 分钟）：
  16 行里 6 条按 URL 配对成功，Δ 全为 `+0.0 views/h`（5 分钟内播放量确实没动），4 行只有
  一次快照，被报成 `skipped 4: 4 single snapshot`。
- 做不到的一条：「缺发布时间或超 48 小时不进池」这种时效硬红线，在 YouTube 搜索页**做不到**——
  实测 `publishedTimeText` 的粒度只有「1个月前 / 3年前」这种月和年，没有天和小时。
- `views` 不参与 `engagement_score`：它是累计曝光不是单条互动，混进加权会让老爆款永远压过
  正在起势的新内容。`radar analyze` / `suggest` 的排序口径因此不变。

`radar lowfans` 行为说明：

- 它找的是「小号偶然写出的大爆款」：`爆发倍率 = views / account_read_base`（`account_read_base`
  是同一账号平时文章的历史平均阅读量）。排序按倍率降序，同倍率再按 `views` 降序、标题、平台、
  关键词字典序，输出确定可复现；`--top` 默认 10。
- 过滤器全部显式：`--max-followers <n>`（粉丝数上限，只留 `followers <= n`）、
  `--min-views <n>`（阅读量下限）、`--max-baseline <n>`（账号日常阅读量上限）、
  `--min-ratio <x>`（爆发倍率下限，必须是非负有限数）。不给 `--max-followers` 就不按粉丝筛。
- 缺数据不当 0：缺 `views`、缺 `account_read_base`、基线为 0 的样本都不参与排名，分别计入
  `skipped` 的 `missing views` / `missing baseline` / `zero baseline`；只有显式传
  `--max-followers` 时，缺 `followers` 的样本才会计入 `missing followers`。
- 输出逐行给出倍率、阅读量、基线、粉丝数（有则显示）、作者（有则显示）、平台标签与标题；
  头部给出 `N ranked (matched M, filtered out X)`，尾部 `skipped` 与两条口径注记。
- 它只复算本地 `.moonpub/trends.jsonl`（去重后每个 `(platform, title)` 取最新一条），
  不抓取、不搬运外部榜单或文章正文；样本由用户自己 `radar add` / `radar import` 录入，
  对标后的写稿仍走 `extract --blueprint` 等本地链路，不把参考内容当可复制素材。

`radar digest` 行为说明：

- 只读本地候选清单：合并 `.moonpub/trends.jsonl` 与 `Inbox/**/*.md`，支持 `--platform` /
  `--keyword` / `--top`（默认 5）。每条候选列出实际观察到的理由（互动分、浏览、同时有
  `views` 与 `account_read_base` 时才给爆发倍率）、`source` 与定位（`url` / `author` /
  `external_id` / `source_url` / `original_file` 或文件路径）、写法提示、以及与
  `Articles/drafts` / `Articles/ready` 已有标题的重复或相关线索。
- 缺互动字段时明写「不作为推荐依据」，不把缺失当 0；写法类型与重复/相关判断明确标注为
  本地标题词启发式，不是事实结论或平台流量预测。
- 不抓取、不调 AI、不加载配置、不联网、不写文件；候选须由作者人工核对事实、来源与合规后，
  再决定是否进入 `draft-from-inbox` 或手工写稿，绝不自动 push / 发表。

实测抓不到可用标题、因此**没有**登记的站点（括号里是 2026-12-13 实测的 HTTP 状态
与 HTML 结构）：

- 今日热榜 tophub.today：200，3137 个 `<a>`，前几十个全是站点自家产品导航
- NewsNow：200 但只有 1.2 KB、零个 `<h2>` / `<h3>` / `<a>`，纯前端渲染空壳
- 推楼1号 tl1.com：403「访问校验」页
- X榜单 xbangdan.com / xfeed.ai：403 Cloudflare「Just a moment...」挑战页
- BlueV：200，但抽出来是「01 / COLOR」这类 UI 文案，爆文列表不在 HTML 文本里
- SoPilot：200，`script`=65，榜单数据客户端渲染，只抽到榜单标题
- XHunt：200，`script`=224，抽出的是「排名 + 昵称 + handle + 正文 + 分数」拼接串
- TikTok Creative Center：200，抽到的是导航与广告主名
- Reddit（`/r/<sub>/hot.json`）：200 但是「You've been blocked by network security」拦截页，带浏览器 UA 变 403。这是**出口 IP 被拦**，换出口结论可能不同。真实浏览器同样过不去（2026-12-13 实测，Chrome 158 headless + 一次性 profile）：`www.reddit.com` 给的是「Reddit - Prove your humanity」人机验证页，`old.reddit.com` 与 `.json` 端点仍是同一份 `theme-beta` network security 拦截页，三者真实条目都是 0
- X 搜索页：200 但只有约 31.9 KB 的前端渲染空壳，零推文；需要登录态 + 真实浏览器
- V2EX 热门页（`?tab=hot`）：200，页内有 31 个 `item_title` 与 31 个 `topic-link`，但通用 `<a>` 启发式抽 30 条会混进节点名与用户名（实测 `Python` / `iPhone` / `全球工单系统` / `创建一个新节点` / `程沛权 - 养了三只猫`）——要接得先写专用选择器，所以只登记了首页 Atom
- GitHub 搜索页（`github.com/search?q=…&type=repositories`）：200，抽到 `Filter by` / `45.7k results` / `Sponsor open source projects you depend on` / `Languages` / `Advanced` 混 3 个真 repo；搜索改走 API（`github-search`）
- 雪球：首页 200 但抽出的 3 条全是 UI 文案；热帖接口 `stock.xueqiu.com/v5/stock/hot_stock/list.json` 返回 400

注意：`scrape` 遇到 403 或反爬挑战页**不会报错**（curl 退出码仍是 0），但 0 样本时会把 HTTP 状态码
带出来：`scraped 0 samples from <url> (HTTP 403)` + `note: HTTP 403 通常是被反爬或挑战页拦住，不等于
站点没有内容`。「0 条」可能是被反爬拦住，不等于站点没有内容。要接上面这些站得先写专用选择器或改用
真实浏览器（`playwright-cli`），通用 `<h2>` / `<h3>` / `<a>` 启发式抽不出来。

bili 子命令签名：

```
moonpub bili login
moonpub bili search <keyword> [--page <n>]
moonpub bili popular [--page <n>] [--size <n>]
moonpub bili view <bvid>
moonpub bili subtitle <bvid> [--page <n>]
moonpub bili whoami
moonpub bili stat [--what up|trend|source|article]
moonpub bili submit --title <text> --file <video> [--cover <image>] [--tid <n>] [--copyright 1|2] [--tag a,b] [--desc <text>] [--article <article.md>] [--execute]
moonpub bili images --text <text> --image <file> [--image <file> ...] [--article <article.md>] [--execute]
moonpub bili article --title <text> --file <article.md> [--category <name-or-id>] [--draft-only] [--article <article.md>] [--execute]
```

bili 行为说明：

- 走的是 B 站 **Web 接口**，不是官方开放平台：官方投稿 API 需要企业资质，而第三方
  B 站 API 文档项目已在 2026-01 被下架。账号风险由调用方自负。
- `login` 拉起一个**独立**的 Chrome profile（`~/.config/moonpub/bili-chrome-profile`）让人扫码，
  拿到能用的 cookie 就存到 `~/.config/moonpub/bili-session.json`（权限 0600），之后不用再碰 DevTools。
  默认最多等 120 秒，`MOONPUB_BILI_LOGIN_TIMEOUT_SECS` 可调长。它不需要已有登录态，也不改平台上任何内容。
- `search` / `popular` / `view` 是公开只读：**不读** `BILI_COOKIE`，请求用 B 站的
  wbi 方案签名。响应里出现 `v_voucher` 按失败处理，绝不当成空结果。
- `subtitle` 把平台**已有**的字幕轨变成带时间戳的 Markdown 文稿打到 stdout，且**只有文稿**：
  不印 `risk:` 行，所以可以直接重定向成文件。它需要登录态（`bili login`）或 `BILI_COOKIE`
  ——AI 字幕只对已登录的观众生成，不带登录态时多数知识类视频会回一个空字幕轨，报错会分清
  是「没登录」还是「这个视频本来就没有」。它**不下载视频、不转写音频**：转写是 `intake video`
  的活。字幕**文件**本身不带任何 Cookie 下载（它在 B 站 CDN 上、不需要登录态），地址只收
  `https://` 与协议相对的 `//`。端点链路、分段阈值与语言优先级来自
  `qishuai6/bilibili-summarizer`（MIT，第三方 Chrome 扩展）——**不是官方文档**，也
  **没有在真实账号上验证过**。
- `whoami` / `stat` / `subtitle` / `submit --execute` / `images --execute` 才读凭据：先看 `BILI_COOKIE`
  （`SESSDATA`、`bili_jct`、`DedeUserID`），没设才回落到 `login` 存下的登录态。`whoami` 会写明
  凭据来自哪一条，并输出脱敏摘要；两边都没有时零请求。
- `BILI_COOKIE` 设了但解析不了时**不会**静默改用登录态：写命令会把内容发到平台上，
  悄悄换一个账号发出去比直接失败坏得多。报错里会同时说清缺哪个字段、怎么修。
- `submit` 默认预演：只校验并打印将要发生的事，一个请求都不发。只有 `--execute`
  才上传封面、把视频**串行**分片传到 upos 并提交稿件。Cookie 绝不发往 upos CDN
  —— 那几步只带 `X-Upos-Auth`。
- 标题超过 80 字符直接拒绝，不静默截断。提交成功只代表「进审核队列」，不等于已发布。
- `images` 走 B 站 Web 接口发一条图文动态：先把每张图传到
  `x/dynamic/feed/draw/upload_bfs`，再发一次 `x/dynamic/feed/create/dyn`（`scene=2`）。
  和 `submit` 一样默认预演，不带 `--execute` 一个请求都不发。一条动态最多 9 张图，
  只收 `jpg` / `jpeg` / `png` / `gif`——其余格式在本地就拒，不让它变成一句难懂的参数错误。
- `images` 两步都是写请求，**一个重试都没有**：重发一次 `create/dyn` 就是多发一条动态。
  上传失败会直接停，不会带着残缺图片去发动态。
- `images` 成功只代表动态建出来了，不等于已发布。输出里的
  `https://t.bilibili.com/<id>` 是按返回的 id 拼的，**未在真实账号上验证过**。
- 广告法文案风险（`src/copy_risk.rs`）：`submit` / `images` / `article` 每次运行都重扫真正要发出去的
  文案——`submit` 扫标题 + 简介 + 标签，`images` 扫动态正文，`article` 扫标题 + 正文 Markdown。
  预演会多印一行 `warning:` 并照常展示计划；`--execute` 对 `high-risk` 命中（极限词 / 效果承诺）在
  读凭据、碰网络之前硬拒，`notice` 级只警告。`package-all` 的 B 站离线包在 `checks.json` 写非阻断
  `copy_risk` 段；包车道（`publish-all --bili-package <目录> --execute`）会合并记录与重扫
  `text.txt`，旧包没有该段或打包后改过文案一样会在传图前被拒。先改文案再重试/重新打包。

extract 行为说明：

- 输入是 `http(s)` 链接或本地文件/目录。远端走本机已安装的 `yt-dlp` 取平台公开元数据
  （`-J --skip-download`）、字幕（`--write-subs` / `--write-auto-subs`，WebVTT/SRT）、封面、
  视频与音频；本地支持图片（jpg/jpeg/png/webp）、图片目录、视频/音频文件，以及
  `.srt` / `.vtt` / `.md` / `.txt` 文稿。
- 边界：只处理公开或有权使用的内容；不做去水印，不绕过访问控制。平台支持与媒体质量以
  `yt-dlp` 和平台实际提供为准。
- 文稿来源按顺序：所选平台字幕（手选优先于自动字幕；`--lang` 严格匹配，否则中文优先于
  英文）、本地媒体同名 `.srt` / `.vtt` 旁挂字幕、本地 ASR。本地 ASR 只在提供
  `--whisper-model <path>`（或 `WHISPER_MODEL`）且 `whisper-cli` 可用时启动：用 ffmpeg 抽
  16 kHz 单声道 WAV，转写可能有错别字或断句偏差。拿不到文稿时命令仍成功，但会给出警告且
  transcript 为 `null`，不会编造文稿。
- `--media` 默认 `all`；`none` 不下载媒体，`cover` / `audio` / `video` / `all` 选择产物。
  同时要视频与音频时优先用 ffmpeg 从视频抽音，失败才回退 `yt-dlp` 单独下音频。本地视频
  封面默认抽第 1 秒（失败回退第 0 秒）；纯音频输入请求封面/视频时只给警告。
- AI 产物默认关闭。`--ai` 开启摘要 + 脚本 + 5 条钩子；`--summary`、`--hooks <n>`
  （1..=20）、`--script`、`--translate <lang>`、`--ocr` 分别选择单项，需已配置 `[ai]`
  凭据与模型。提示词把模型约束在给定文稿/元数据内（不编造事实、数字与案例，不使用绝对化
  广告法表述）。摘要 / 钩子 / 脚本超过 60,000 字会截断并给出可见警告；翻译按 12,000 字
  分块并保留时间戳。
- OCR 仅支持 OpenAI 视觉（jpg/jpeg/png/webp；单次最多 5 张、单张 8 MiB、合计 20 MiB）。远端
  输入用封面做 OCR，本地输入用提供的图片或抽出的视频封面。
- `--blueprint` 只跑离线规则（不调用 AI、不需要 `[ai]` key）：额外生成 `blueprint.json`
  与 `blueprint.md`（`extract-blueprint/v1`）。一条参考 cue 对应一个节拍槽位（按位置标
  `opening` / `body` / `closing`），含 `start_secs` / `end_secs` / `duration_secs`（结束时间
  优先取字幕/whisper 结束标签，缺失退下一拍起点或视频总时长）、`suggested_max_chars`
  （按未取整秒数 × 5 字/秒四舍五入；无时长退参考句字数）和**恒为空**的 `new_text`（绝不自动
  填参考原文）。同时列出 `not_recovered`（无文稿不等于无人声、缺时间戳/结束标签、未做逐帧
  画面分镜分析）与三段审核清单（结构与节奏 / 原创与事实 / 合规与发布门禁）。表格时间戳按
  整秒显示（与 `transcript.md` 同口径），字数预算按小数秒算。`Cue` 现保留字幕结束时间
  `end_secs`（whisper 的 `to`/`end` 也保留），原有 `transcript.md` 格式不变。
- `--check-blueprint <blueprint.json>` 是独立的离线校验模式（不下载、不调 AI）：读取已填
  好 `new_text` 的蓝图，在蓝图同目录（或 `--out`）写 `blueprint-check.json` /
  `blueprint-check.md`（`blueprint-check/v1`）。阻断错误：`unfilled` 未填槽位、
  `copy_risk` 高危词、站外导流/联系方式词、schema 不匹配或空节拍；提示警告：超
  `suggested_max_chars` 字数上限、语境提示词、与 `ref_text` 最长连续重合 ≥12 字
  （各截断 400 字，按 Unicode 字符计）。加   `--strict` 仅在有阻断错误时以非零退出
  （`extract_failed`），不加 `--strict` 一律退出 0 并返回报告；`--strict` 不可脱离
  `--check-blueprint` 单独使用。
- `--export-cards <blueprint.json>` 是另一条独立离线模式（不下载、不调 AI）：复用
  `check_filled_blueprint` 门禁、先落盘 `blueprint-check.json` / `blueprint-check.md`，
  存在阻断错误时以 `extract_failed` 拒绝；否则导出 `moonpub cards` 可直接消费的
  Markdown（默认 `<blueprint>.cards-source.md`，`--out` 可给 `.md` 文件路径或目录）。
  一拍一卡：首拍进 `:::intro` / 封面，其余拍按 `beat_index` 写成 `## 第 N 拍` 内页；
  单拍文案里独立的 `:::` 行与以 `##` 开头的行会被中和，避免误闭围栏或误拆卡片。`--declare-ai`
  只在 frontmatter 写 `ai_generated: true`（**不调用 AI**）；`--title <title>` 覆盖卡片
  标题（默认取蓝图标题，再退 `做同款卡片稿`）。`--json` 输出 `blueprint-cards-export/v1`
  （含 `schema_version`、`input_path`、`output_path`、`title`、`beats_total`、
  `cards_expected`、`declare_ai`、`warnings[]`）。`--declare-ai` 与 `--title` 不可脱离
  `--export-cards` 单独使用。
- `--export-brief <blueprint.json>` 是另一条独立离线模式（不下载、不调 AI）：复用同一
  `check_filled_blueprint` 门禁、先落盘 `blueprint-check.json` / `blueprint-check.md`，
  存在阻断错误时以 `extract_failed` 拒绝；否则导出 Markdown 写作简报（默认
  `<blueprint>.brief.md`，`--out` 可给 `.md` 文件路径或目录）。简报按顺序列出每拍已填
  `new_text` 与 `suggested_max_chars` 预算及写作提醒，不回显 `ref_text`，避免把参考原句
  直接带进写作步骤。`--title <title>` 覆盖简报标题（默认取蓝图标题，再退
  `做同款写作简报`）。简报可交给 `moonpub draft-from-inbox` 或复制进 `moonpub write`；
  导出本身不调用 AI、不生成文章。`--json` 输出 `blueprint-brief-export/v1`（含
  `schema_version`、`input_path`、`output_path`、`title`、`beats_total`、`beats_filled`、
  `warnings[]`）。`--export-cards` 与 `--export-brief` 互斥；`--declare-ai` 不可与
  `--export-brief` 同用。
- `--contact-sheet` 在本地视频（或远端链接加 `--media video` 下载的视频）上调用本机
  `ffmpeg` 等间隔抽样关键帧，写出 `contact-sheet.png`（tile 拼图，默认 9 帧，
  `--sheet-frames <n>` 取 1..=16）与 `contact-sheet.md`（网格布局与每格约时间点），
  辅助人工补齐 `not_recovered` 里的画面分镜。只做抽样帧，不做镜头/转场识别、不去水印、
  不绕过访问控制。`--sheet-frames` 不可脱离 `--contact-sheet`；`--contact-sheet` 不可与
  `--check-blueprint` / `--export-cards` / `--export-brief` 同用。`ffmpeg` 缺失或读不到视频时长时 extract
  继续执行并给出警告、不生成拼图产物；manifest 增加可选 `contact_sheet` 块
  （`path`、`index_path`、`frames`、`columns`、`rows`、`interval_secs`），同时 `--blueprint`
  把它记进 `blueprint.json` 的 `visual_preview` 并在 `blueprint.md` 增加
  `画面抽样预览` 小节。
- 产物写到 `--out <目录>` 或 `output/extract/<slug>/`：`metadata.json`、`manifest.json`
  （`extract/v1`）、`README.md`、有文稿时的 `transcript.md`、请求的媒体文件和 AI 文件
  （`summary.md`、`hooks.md`、`script.md`、`translation.<lang>.md`、`ocr.md`），以及
  `--blueprint` 时的 `blueprint.json` / `blueprint.md`，`--export-cards` 时的
  `blueprint.cards-source.md`，`--export-brief` 时的 `blueprint.brief.md`，
  `--contact-sheet` 时的 `contact-sheet.png` / `contact-sheet.md`。
  `hooks.md` 先给本地 `radar` 开场钩子规则结果（不依赖 AI），再给 AI 改写钩子。AI 文案会经
  `copy_risk` 扫描以 `copy_risk` 警告呈现，只提示，不改写也不拦截。
- flag 与位置参数顺序无关；重复、未知、缺值的 flag 一律报错，不静默丢弃。`--json` 把紧凑的
  `extract/v1` manifest 打到 stdout。

wiki import 行为说明：

- 读 IDE 仓库 wiki 的 Markdown 那半（`<from>/zh/content`，默认 `.qoder/repowiki`），
  按导出页逐篇写到 `<out>`（默认 `docs/wiki`）。只搬正文：导出里的托管索引和
  `last_commit_id` 恰恰是最容易过期的部分，不导入。
- 命令写下的内容全部夹在 `<!-- wiki:begin -->` 与 `<!-- wiki:end -->` 之间；
  结束标记之后是人写的内容，每次重导入都原样保留。所以重复导入安全且幂等。
- 每篇都记下它引用的每个文件的 blake3 哈希，以及已经不存在了的引用路径
  （`missing_sources`）。过期与否按**内容**判，不按 mtime——新 clone 出来的
  mtime 没有意义。
- `](file://路径)` 会被改写成仓库相对链接，页面离开 IDE 也能用。引用了
  `docs/*.md` 的页面会在报告里列为 `docs overlap`：那几篇最容易和手写文档分叉，
  而手写文档才是真源。
- 必须在仓库根目录跑：引用路径和相对链接都按当前工作目录解析。`--dry-run`
  输出同一份报告但一个文件都不写。

## 集成与发布门禁

```
moonpub capabilities                  列出内置 target 的能力和风险元数据
moonpub mcp-config [--client claude|cursor|generic] [--bin <path>]
                                     打印本机 MCP 客户端配置与 AI 助手接入提示词（只读离线）
moonpub workflow-registry             列出插件 / App / Agent 可发现的工作流契约
moonpub wechat-checklist              本地只读公众号内容复盘清单
moonpub evidence-status [--strict]    检查 release 证据文件是否齐全
moonpub release-check [--strict]      汇总 release gate 状态
```

`evidence-status` 只检查文件是否存在，不打开、不检查内容；`--strict` 在缺失时非零退出。
`release-check --strict` 在任一 gate 未完成时非零退出。
`mcp-config` 只读离线：打印本地 stdio `moonpub-mcp` 的 `mcpServers` JSON、目标客户端配置文件位置提示和一段可粘给 AI 助手的接入提示词；没有云端 endpoint、API key 或 OAuth，也不读不打印凭据。`--client` 只决定路径提示，三种客户端的 JSON 形状相同；`--bin` 显式指定 `moonpub-mcp` 路径。

## JSON 输出契约

`--json` 主要面向自动化。插件和脚本推荐写 `moonpub --json <command>`；下面这些
结构化工作流 / 发现命令也兼容后置 `moonpub <command> --json`，`help` / `version`
同样支持后置形式（`version` 走 `{"output":"..."}` 包装）。不在集合里的命令用前置
`--json` 时仍退回 `{"output":"..."}` 包装。

失败时退出码非零、人类可读错误文本在 stderr。退出码不只是「非零」：它按失败类别取
sysexits 语义——`2` 用法错、`65` 数据错、`66` 缺输入、`69` 环境不可用、`77` 权限 /
登录态、`78` 配置（`wechat_ip_whitelist_blocked`、`invalid_config`、`cookie_auth_unsupported`
也都退 `78`），其余 `1`——纯文本模式与 `--json` 模式给同一个数。纯文本模式 stdout
为空；带 `--json`
时 stdout 输出**一个** `error/v1` 对象：`schema_version`、`ok: false`、`command`、
`error.code`、`error.message`、`error.exit_code`、`error.first_check`、`error.lesson`（可选，无登记则省略）、
`cause_chain[]` 和 `next_step`
（例如 `unknown_command` → `moonpub help`，`push_failed` → `moonpub wechat-health`）。
`next_step` **永远是可执行的 `moonpub` 命令**：上游报告若给的是散文，就回落到该
错误码的 `example_next_step`，原始提示仍留在 `error.message`。
`error.code` 的全量清单可在运行时用 `moonpub --json help errors` 查（人读用
`moonpub help errors`），**不要在代码里硬抄文档里的清单**。完整约定见
[AGENT_PROTOCOL_ZH.md](AGENT_PROTOCOL_ZH.md) 的「失败契约」。
**stdout 能解析出对象不代表成功**，仍要检查退出码。

- `moonpub --json help` → `schema_version: "help/v1"`、`moonpub_version`、`global_options[]`、`groups[]`、`commands[]`（完整命令注册表）、`error_codes[]`（完整 error/v1 错误码表）
- `moonpub help <command> --json` → 同一注册表里的单命令页
- `moonpub --json help errors` → `schema_version: "help/v1"`、`moonpub_version` 、`error_schema_version: "error/v1"`、`error_codes[]`；每项含 `code` / `summary` / `example_next_step` / `exit_code`
- `moonpub doctor --json` → `command`、`schema_version: "doctor/v1"`、`moonpub_version`、`articles_root`、`config_status`、`capabilities_summary[]`、`wechat_auth`、`ai_status`、`warnings[]`、`next_step`、`next_command`、`wechat_channels[]`（`command`、`configured_auth_method`、可选 `env_override`、`resolved_channel`、`cookie_supported`）、`whitelist`（`schema_version`、`state_readable`、`state_path`、`whitelist_blocked`，及可选 `current_ip`、`previous_ip`、`last_errcode`、`last_observed_at`、`last_success_at`、`last_command`、`user_marked_added_at`、`expected_egress_ip`、`drift_detected`、`unreadable_reason`）
- `moonpub workspace --json` → `command`、`schema_version: "workspace/v1"`、`workspace_kind`、`entry_path`、`entry_path_label`、`total_articles`、`stage_counts`、`stages[]`、`capabilities[]`、`next_command`、`next_step`、`skipped_dataless`（跳过的 iCloud dataless 占位符数；每个 stage 也带各自的 `skipped_dataless`）
- `moonpub workflow-registry --json` → `command`、`schema_version: "workflow-registry/v1"`、`source`、`workflows[]`；每条含 `id`、`package`、`status`、`owner`、`safe_start_command`、`next_command`、`user_value`、风险标记、生产边界、证据状态和文档入口
- `moonpub evidence-status --json` → `command`、`schema_version: "evidence-status/v1"`、`base_dir`、`passed`、`required_count`、`present_count`、`missing_count`、`missing_paths[]`、`sections[]`、`next_step`、`next_command`
- `moonpub release-check --json` → `command`、`schema_version: "release-check/v1"`、`release_version`、`repo_root`、`passed`、`checks[]`、`next_step`、`next_command`。其中 `next_command` 是**人工核对提示**（可能是 `review README.md ...` 这类散文，也可能是 `git status --short` 这类 shell 片段），不保证是 `moonpub` 命令，不要直接当命令执行；加 `--strict` 失败时，`error/v1` 里的 `next_step` 仍保证可执行
- `moonpub wechat-checklist --json` → `command`、`schema_version: "wechat-checklist/v1"`、`source`、`boundary`、`sections[]`、`next_command`、`next_step`
- `moonpub mcp-config --json` → `schema_version: "mcp-config/v1"`、`client`、`client_label`、`server_name`、`config_path_hint`、`config`（`mcpServers.moonpub`，含 `command` 与 `env.MOONPUB_BIN` / `env.MOONPUB_ARTICLES`）、`prompt`、`notes[]`
- `moonpub layout-recipes --json` → `command`、`schema_version: "layout-recipes/v1"`、`guide`、`theme_groups[]`、`theme_spotlights[]`、`recipes[]`；配方含 `id`、`title`、`best_for`、`themes[]`、`blocks[]`
- `moonpub --json layout-audit <html>` → `command`、`schema_version: "layout-audit/v1"`、`html_path`、`passed`、`errors[]`、`warnings[]`、`next_step`
- `moonpub wechat-health --json` → `command`、`schema_version: "wechat-health/v1"`、`status`、`profile_mode`、`session_file`、`session_file_exists`、脱敏后的 `current_url`、`next_command`、`next_step`、`session_source`（`file` / `browser` / `none`）、`whitelist`（与 `doctor --json` 同源视图）
- `moonpub channels-doctor --json` → `command`、`schema_version: "channels-doctor/v1"`、`status`（`ready` / `needs_login`）、`profile_mode`、脱敏后的 `current_url`（去掉 query）、`menus_seen[]`、`next_command`、`next_step`。只读：绝不携带 cookie、token 或二维码数据；上传与发布始终留给人工。
- `moonpub channels-publish --probe --json` → `command`、`schema_version: "channels-publish-probe/v1"`、`mode: "probe"`、`status`（`needs_login` / `platform_ready` / `publish_page_ready`）、脱敏 `current_url`、`page_title`、`menus_seen[]`，分组 `video_upload` / `image_upload` / `title_fields` / `description_fields` / `cover_fields` / `publish_buttons` / `draft_buttons`（`selector`、`count`、`sample`）、`file_inputs[]`、`visible_buttons[]`、`notice`、`risk_notice`。只读 DOM 描述，绝不携带输入值、cookie 或 token。
- `moonpub channels-publish <package-dir> --json` → `report`（`command`、`schema_version: "channels-publish-plan/v1"`、`mode: "plan"`、`plan`，含 `kind` `video`/`image`、`short_title`、`description`、`media[]`、`source_fingerprint`、`ai_declaration_required`（来自 `compliance.json.ai_declaration_required`；旧包缺字段按 false）、`copy_risk_high[]`（`word`、`origin`；`compliance.json` 记录与重扫 `copy.txt`/`title.txt` 去重合并），以及 `next_command`、`notice`、`risk_notice`）+ `receipt`（中立回执，`execution: "previewed"`；`published()` 由 `execution` 派生，此处恒不为 `true`）。只从 `channels-package/v1` 或 `channels-image-post/v1` 合规包派生（门禁：`overall_passed: true`、`publish_action: manual`、`target: wechat-channels`），不打开浏览器、不填不点不发。
- `moonpub channels-publish <package-dir> --execute --json` → `command`、`schema_version: "channels-execute/v1"`、`mode: "execute"`、`dry_run: false`、`kind`、`status`（`needs_login` / `not_calibrated` / `publish_blocked` / `published` / `login_expired` / `unconfirmed`）、`calibration`（上传/标题/描述/发表的命中数 + `ready`）、脱敏 `url_before`/`url_after`、`notice`、`risk_notice`、`receipt`。显式 opt-in：同样的合规门禁，且 `ai_declaration_required=true`（`--ai` 打包；AI 拒绝排在文案高危词拒绝之前）或 `copy_risk_high` 非空（`compliance.json` 记录了 high-risk 广告法词或重扫 `copy.txt`/`title.txt` 发现）时在开浏览器之前拒绝；再开隔离浏览器、先探测校准，四组选择器未全部命中或未登录就拒绝填表点击。发表按钮安全闸绝不点草稿/保存；只有明确成功标志才算 `Execution::Published`，仅 URL 变化一律 `unconfirmed`、`published()` 为 false。命中运营规范 4.3，须本人知情同意。
- `moonpub extract <url|file|dir> --json` → `command: "extract"`、`schema_version: "extract/v1"`、`input`、`kind`（`url` / `local-images` / `local-media` / `local-transcript`）、`platform`、`title`、可选 `author` / `source_url` / `duration_secs`、`out_dir`、`metadata_path`（`metadata.json`）、`transcript`（`path`、`source`、`lang`、`lines`、`chars`、`timestamped`；拿不到文稿时为 `null`）、`assets`（`cover`、`video`、`audio`、`images[]`，在 `out_dir` 内时用相对路径）、`ai`（`enabled`、`provider`、`model`、`summary`、`hooks_requested`、`script`、`translate`、`ocr`、`files[]`）、`copy_risk`（`hits[]` 含 `rule_id` / `level` / `word` / `origin`，以及 `summary`）、`warnings[]`、`extracted_at`、`boundaries[]`；可选 `blueprint`（`schema_version` 为 `extract-blueprint/v1`、`json_path`、`markdown_path`、`beats`、`not_recovered_count`，仅 `--blueprint` 时出现）；可选 `contact_sheet`（`path`、`index_path`、`frames`、`columns`、`rows`、`interval_secs`，仅 `--contact-sheet` 成功时出现）；`--check-blueprint` 的 `--json` 改为输出 `blueprint-check/v1`（含 `schema_version`、`blueprint_schema`、`input_path`、`title`、`status` = pass/warn/fail、`strict`、`beats_total`、`beats_filled`、`error_count`、`warning_count`、`issues[]` 含 `severity`/`code`/`beat_index`/`message`、`boundaries[]`）；`--export-cards` 的 `--json` 改为输出 `blueprint-cards-export/v1`（含 `schema_version`、`input_path`、`output_path`、`title`、`beats_total`、`cards_expected`、`declare_ai`、`warnings[]`）；`--export-brief` 的 `--json` 改为输出 `blueprint-brief-export/v1`（含 `schema_version`、`input_path`、`output_path`、`title`、`beats_total`、`beats_filled`、`warnings[]`）
- `moonpub feedback add ... --json` → `schema: "feedback-add/v1"`、`path`、可选 `ledger_warning`、`record`（展开的 `FeedbackRecord` 加上派生字段 `interactions` 与 `engagement_rate_bp`）
- `moonpub feedback list ... --json` → `schema: "feedback-list/v1"`、`path`、`total`、`records[]`（行结构与 `add` 相同）
- `moonpub feedback report ... --json` → `schema: "feedback-report/v1"`、`path`、`records`、`platforms[]`（`platform`、`label`、`articles`、`total_views`、`total_interactions`、`avg_views`、`avg_engagement_rate_bp`）、`top_by_views[]`、`top_by_engagement[]`、`missing_feedback[]`（`slug`、`platform`、`label`）、`suggestions[]`、可选 `ledger_warning`
- `moonpub feedback brief <article.md> ... --json` → `schema: "feedback-brief/v1"`、`path`、`slug`、`title`、`article`、`platform`、`ledger[]`、`history[]`、`benchmarks[]`、`recommended_platform`、`checklist[]`（`key`、`status`、`message`）、`suggestions[]`、可选 `ledger_warning`
- `moonpub archive plan ... --json` → `schema: "archive-plan/v1"`、`version: "1"`、`action: "planned"`、`entries[]`（`path`、`target`、`action`（`archive` / `source_missing`）、`missing_fields[]`、`idempotency_key`、`entry`）、`broken_links[]`、`skipped_dataless`、`plan_path`、`seal`、`next_command`、`requires_confirmation: true`、`redacted: true`
- `moonpub archive apply --plan <文件> --yes --json` → `schema: "archive-result/v1"`、`version`、`action: "applied"`、`confirmed`、`skipped_already_archived`、`skipped_dataless`、`conflicts`、`broken_links[]`、`next_command`、`requires_confirmation: false`、`redacted`；缺 `--yes` 时退出码 2，输出 `action: "refused_needs_confirmation"`、`requires_confirmation: true`、计数全 0，且 `next_command` 带 `--yes`
- `moonpub archive verify ... --json` → `schema: "archive-verify/v1"`、`version`、`action: "reported"`、`checked`、`missing_fields[]`、`broken_links[]`、`duplicates[]`、`next_command`、`requires_confirmation: false`、`redacted`
- `moonpub retention scan ... --json` → `schema: "retention-report/v1"`、`version`、`action: "planned"`、`root`、`totals`（`git`、`obsidian`、`discard`、`manual`）、`reclaimable_bytes`、`skipped_dataless`、`total_items`、`truncated_items`、`credential_hints[]`、`items[]`（`path`、`kind`、`tier`、`reason`、`basis`、`size`、`referenced_by[]`）、可选 `ledger_warning`、`report_path`、`seal`、`next_command`、`requires_confirmation: true`、`redacted: true`
- `moonpub retention apply --report <文件> --yes --json` → `schema: "retention-result/v1"`、`version`、`action: "applied"`、`deleted`、`reclaimed_bytes`、`skipped_dataless`、`skipped_not_due`、`skipped_missing`、`skipped_not_regular`、`next_command`、`requires_confirmation: false`、`redacted`；缺 `--yes` 时退出码 2，输出 `action: "refused_needs_confirmation"`、`requires_confirmation: true`、计数全 0，且 `next_command` 带 `--yes`
- `moonpub loop status --json` → `schema: "loop/v1"`、`version`、`action: "reported"`、`stages[]`、`breaks[]`、`total_breaks`、`truncated`、可选 `ledger_warning`、`next_command`、`requires_confirmation: false`、`redacted`
- `moonpub loop review ... --json` → `schema: "loop-review/v1"`、`version`、`action`（预演 `planned` / 写盘 `written`）、`window`（`7d` / `30d`）、`write`、`path`、`records[]`（每条带 `observed_at` 与可选 `missing[]`）、`next_command`、`requires_confirmation`、`redacted`
- `moonpub loop advice --json` → `schema: "loop-advice/v1"`、`version`、`action`、`candidates[]`（`id`、`summary`、`evidence[]`、`missing_evidence`、`status`: `suggested` / `watch`）、`next_command`、`requires_confirmation: false`、`redacted`
- `moonpub status --json` → `command`、`schema_version: "status/v1"`、`stages[]`、`next_command`、`next_step`、`skipped_dataless`（跳过的 iCloud dataless 占位符数）；每个 stage 含 `stage`、`count`、`files[]`、`skipped_dataless`，文件项含 `file`、`slug`、`latest_status`、`latest_detail`、`media_id`（没推过时为 null）
- `moonpub check <article.md> --json` → `command`、`schema_version: "check/v1"`、`article_path`、`html_path`、`draft_json_path`、`media_id_path`、`has_markdown`、`has_html`、`has_draft_json`、`has_media_id`、`publishable`、`theme`、`effective_theme`、`theme_source`、`next_command`、`next_step`
- `moonpub draft-audit <article.md> --json` → `schema_version: "draft-audit/v1"`、`readonly`、`article`、`status`、`ai_generated`、`ai_reviewed`、`checks[]`、`next`
- `moonpub polish <article.md> --suggest --json` / `moonpub expand <article.md> --suggest --json` → `schema_version: "suggestion/v1"`、`action`、`original`、`suggestion`、`diff`、`added`、`removed`、`ai_generated`、`requires_confirmation`、`next`
- `moonpub apply-suggestion <建议稿.md> [--confirm] --json` → `schema_version: "suggestion-apply/v1"`、`status`、`applied`、`action`、`suggestion`、`target`、`added`、`removed`、`ai_reviewed`、`requires_confirmation`、`note`、`next`
- `moonpub preflight <article.md> --json` → `command`、`schema_version: "preflight/v1"`、`article_path`、`html_path`、`draft_json_path`、`media_id_path`、`passed`、`checks[]`、`next_command`、`next_step`
- `moonpub health [<目录>] --json` → `command`、`root`、`scanned`、`clean`、`failed`、`warned`、`issues[]`（`article`、`severity`、`details[]`）、`waiting[]`（`slug`、`media_id`）、`skipped_dataless`（跳过的 iCloud dataless 文件/目录数）
- `moonpub preview <article.md> --json` → `command`、`schema_version: "preview/v1"`、`article_path`、`html_path`、`opened_browser`、`next_command`
- `moonpub push <article.md> --json` → `command`、`schema_version: "push/v1"`、`article_path`、`media_id`、`stage`、`next_step`
- `moonpub draft-from-inbox <inbox.md> --json` → `command`、`schema_version: "draft-from-inbox/v1"`、`input_path`、`draft_path`、可选 `html_path`、`action`、`next_command`；加 `--push` 时还有 `pushed`、`media_id`、`stage`、`next_step`
- `moonpub intake feishu ... --draft --json` → `command`、`schema_version: "intake-feishu/v1"`、`inbox_path`、`draft_path`、可选 `html_path`、`action`、`next_command`；加 `--push` 时还有 `pushed`、`media_id`、`stage`、`next_step`
- `moonpub intake photos ... --draft --json` → `command: "intake-photos"`、`schema_version: "intake-photos/v1"`、`inbox_path`、`draft_path`、可选 `html_path`、`action`、`next_command`；加 `--push` 时还有 `pushed`、`media_id`、`stage`、`next_step`
- `moonpub capabilities`（始终结构化）→ 顶层 `schema_version` / `moonpub_version` 加每个 target 的风险元数据、前置条件和 argv 风格 `command` 模板。调用方应先检查 schema，展示缺失的 `required_env` / `required_config`，替换 `"{article}"` 占位符后用进程参数数组调用，不要拼 shell 字符串、不要存真实 secret。每条 target 还带 `credential`（一句话说明凭据从哪来——`required_env` 表达不了「二选一」与「扫一次码落盘」这两种形态）与 `content_limits[]`（`name` / `max` / `unit` / `source` / `note`）。`max` 是 JSON 数字，且取自执行侧真正拿来比较的那一个常量；`source` 只有三档：`platform`（平台文档或本仓真机证据）、`platform_unverified`（按已知平台规则实现、未用本账号核对）、`local`（本仓自设的保护阈值，不是平台规则），别把三档并成一档「平台硬限制」。对外广告的模板一律是 dry-run 形态：发布类命令不带 `--execute`，照那个模板跑不会造成外部副作用。当前五条 target：`wechat-draft`、`zola`、`xiaohongshu-package`、`xiaohongshu-publish`、`bilibili-image-post`。

## 排障

- 出站请求网络不通、代理不确定时，临时加 `MOONPUB_DEBUG_PROXY=1` 查看实际选择的代理。
  微信 API、封面 CDN、AI、YouTube 两条车道共用 `src/http_client.rs` 的同一份代理策略；控制台 cookie
  通道走 `http_client::agent_direct` 恒定直连，因此不会打出这行日志。
  调试日志只输出脱敏后的 URL，不打印 `access_token` query。
- `errcode=40164` 里 `current IP` 反复变化时，先关闭旋转代理或固定稳定公网出口，
  再更新微信 IP 白名单；不要把不断变化的历史 IP 全部加进白名单。40164 现在报
  `wechat_ip_whitelist_blocked`（退出码 78），`moonpub doctor` / `moonpub wechat-health`
  给出同一份本地诊断；删除 `.moonpub/wechat-whitelist-state.json`（保留回执）即可重置。

## 已有文档但还不是命令的方向

这些有参考文档和产品边界，但当前没有 CLI 入口：

- 微信公众号归档输入源：安全第一步是「用户显式提供的公开文章 URL →
  `Inbox/WechatArchive/` → 草稿和本地预览」，不默认抓历史、不保存
  cookie / `pass_ticket` / `uin` / token。见
  [WECHAT_ARCHIVE_WORKFLOW_ZH.md](WECHAT_ARCHIVE_WORKFLOW_ZH.md)。
- Khoj 式本地知识助手：只读搜索 `Articles/` / `Inbox/`，返回文件来源，
  不触发微信 API、不打开浏览器。见 [KHOJ_REFERENCE_ZH.md](KHOJ_REFERENCE_ZH.md)。
- Identity Skill 式参考图驱动视觉流程：brief → 参考图 → 素材拆分 → 视觉 QA。
  见 [IDENTITY_SKILL_REFERENCE_ZH.md](IDENTITY_SKILL_REFERENCE_ZH.md)。
- 手绘解释图：先只读配图蓝图、人工确认后再本地生成资产，不作为发布前置。
  见 [IAN_HANDDRAWN_PPT_REFERENCE_ZH.md](IAN_HANDDRAWN_PPT_REFERENCE_ZH.md)。
- AstrBot 式产品上手表达（首屏、支持矩阵、安装路径、路线图），不是产品转向。
  见 [ASTRBOT_README_REFERENCE_ZH.md](ASTRBOT_README_REFERENCE_ZH.md)。
- Horizon 式雷达 / 日报流水线：只做只读候选排序、去重、来源索引和本地日报草稿；
  当前做 AI 早报优先用 `transparent-briefing` 配方。见
  [HORIZON_REFERENCE_ZH.md](HORIZON_REFERENCE_ZH.md)。

Agent / 插件集成协议（分层、状态层与动作层、发现机制）见
[AGENT_PROTOCOL_ZH.md](AGENT_PROTOCOL_ZH.md)。
