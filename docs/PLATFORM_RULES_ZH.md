# 各平台发布规则、限制与合规台账

> **定位**：这是本项目所有平台内容规格、合规红线、发布闸门与真实发布状态的**唯一索引文件**。
> 规则来源分三档，引用时必须带档位，不能混说：
>
> | 档位 | 含义 | 可信度 |
> |---|---|---|
> | **实测** | 本项目账号真机跑通/被平台明确拒绝过，有日志或截图 | 最高；平台改版后会过期 |
> | **平台** | 平台官方文档/页面明文，或官方 API 行为 | 高 |
> | **待核实** | 第三方资料、社区经验、本仓保护阈值 | 只能当预检，不能当承诺 |
>
> **最后更新**：2026-12-28（北京时间）
> **维护方式**：每次真发踩到新限制/平台改版，**当次就改这份文件 + 对应 gate + 补一条变更记录**；只改文档不改 gate 不算修完。

---

## 一、速查总表（2026-12-17 当前实现）

| 平台 | 形态 / 命令 | 图片 | 标题 | 正文 / 描述 | 真发方式 |
|---|---|---|---|---|---|
| 微信公众号 | 图文草稿 `push` | 正文 HTML 内嵌图 | ≤ 64 字（平台；超了编辑器截断） | 摘要 ≤ 120 UTF-16 单位（平台；emoji 算 2） | API 推草稿，后台人工发表；AI 生成/辅助（`ai_content: generated\|assisted`，旧 `ai_generated: true` 等价 generated）未在 `ai_declared` 声明 `wechat` 时 `push`/`ship` 在渲染 / 换 token / 生成封面前硬拒，已声明只建草稿并警告、`auto_publish`（非 personal）仍拒 AI 内容与广告法 `high-risk` |
| 微信公众号 | 贴图 `wechat-image` → `test-yulan --tupian` → `publish-tupian` | **≤ 20 张**，jpg/jpeg/png，**首图=封面**，**不剥 EXIF**（实测/帮助） | 未查平台上限（标题用于精确匹配草稿） | 描述纯文本；实测 492 字可发，上限未核实 | `publish-tupian`（需扫码预览回执）；`wechat-image --ai` 声明 AI 生成时 `--publish` 在换 token 前硬拒（排在文案高危词之前），`publish-tupian` 遇同标题 `.draft.meta.json` AI 侧车在开浏览器前硬拒（`--force` 不豁免，排在文案高危词之前），只能人工后台发表并勾选 AI 声明 |
| 小红书 | `xhs-package` → `xhs-publish --execute` | **≤ 18 张**（实测），建议 1080×1440 竖图 | ≤ 20 单位（待核实：非 ASCII 2 字节/ASCII 1 字节折算） | ≤ 1000 字（本仓保护阈值，非平台明文）；话题 6 个实测可发 | `--execute`（CDP 自动发布；台账日上限默认 2/24h）；`--ai` 包拒绝自动发布，只能人工 App 内发并勾选 AI 声明；`copy_risk` 有 `high-risk` 命中同样拒绝 `--execute` |
| 抖音 | `douyin-package` → `douyin-publish --execute --confirm-publish` | **≤ 30 张**，单张 ≤ 20MB；转 JPG 并剥 EXIF/GPS | **≤ 20 字**（平台编辑器报错：`title content supports only 20 characters`） | 492 字实测可发；官方上限未查到；话题 5 个实测均成真标签 | `--confirm-publish`（CDP 自动发布）；`copy_risk` 有 `high-risk` 命中同样拒绝 `--execute`（`douyin-article` 同）；文章 frontmatter `ai_generated: true` 时 `douyin-article --execute` 同样拒绝（AI 拒绝排在文案高危词之前）；站外导流 / 联系方式（含裸域名）在预演写 `plan.diversion_hits` 并警告，`douyin-article --execute` 在文案高危词闸之后、开浏览器前硬拒 |
| 快手 | `kuaishou-package` → `kuaishou-publish --execute --confirm-publish` | 本仓上限 18（待核实；第三方有 9 张说法）；转 JPG 并剥 EXIF/GPS | 20 字（待核实）；10 字实测可发 | **≤ 500 字符**（含换行/标点/emoji/话题；实测 526 被拒「描述超过字数限制」，488 通过）；话题**上限 3**（2027-01-01 实测 4 被拒；代码硬门禁，叠加计数） | `--confirm-publish`（CDP 自动发布）；`copy_risk` 有 `high-risk` 命中同样拒绝 `--execute` |
| B 站 | 图文动态 `bili images --execute` | **≤ 9 张**（待核实：取自平台文档未压满测过）；jpg/jpeg/png/gif；剥 EXIF/GPS | 动态无独立标题，正文首句当钩子 | ≤ 2000 字（本仓保护阈值；超出平台回 `4100001`） | API 直发，公开页可验证；`copy_risk` 有 `high-risk` 命中拒绝 `--execute`（`publish-all --bili-package --execute` 同） |
| B 站 | 专栏长文 `bili article --execute` | 正文配图 | ≤ 40 字（平台） | 正文可见字符 **200–20000**（平台）；发表后不可编辑 | 存草稿→提交审核；`copy_risk` 有 `high-risk` 命中拒绝 `--execute`；源文件 frontmatter `ai_generated: true` 时预演警告、`--execute`（含 `--draft-only`）在读凭据 / 存草稿前硬拒（排在文案高危词之前）；标题 / 正文站外导流或联系方式（含裸域名）同样在预演警告、`--execute`（含 `--draft-only`）在文案高危词闸之后、读凭据 / 存草稿前硬拒 |
| 视频号 | `channels-image-post`（图文包） | **≤ 18 张**（PC 助手发表页提示「最多18张图片」；手机端可 20），比例 0.33–3.0，不支持 GIF | **≤ 22 字符**（实测：发表页标题框 placeholder「填写标题, 22个字符内」） | **≤ 1000 字符**（实测：发表页描述框「添加描述, 1000个字符内」） | 默认人工上传；`channels-publish --execute` 为显式 opt-in 自动流程（需校准，图片走图文发表页）；`copy_risk` 有 `high-risk` 命中同样拒绝 `--execute`；`--ai` 包的 `compliance.json.ai_declaration_required=true` 同样拒绝 `--execute`（排在文案高危词之前） |
| 视频号 | `channels-package`（视频包） | 视频 3 秒–8 小时、≤ 2GB、比例 0.33–3.0、无 GIF/HDR；H.265/低分辨率警告 | — | — | 默认人工上传；自动发布同上（`copy_risk` 有 `high-risk` 命中或 `--ai` 包的 `ai_declaration_required=true` 拒绝 `--execute`） |
| X（推特） | 浏览器发帖 `twitter-publish` | **≤ 4 张** jpg/jpeg/png/webp/gif，**或**恰好 1 个视频 mp4/mov/m4v/webm，不可混放 | 单条推文，无独立标题 | **≤ 280  加权字符**（CJK 记 2、拉丁记 1、URL 统一记 23） | 默认预演 / `--probe` 只读 / `--execute` 经 x.com 发帖框提交；`copy_risk` 有 `high-risk` 命中拒绝 `--execute`；`--article` frontmatter `ai_generated: true` 时预演警告并写 `ai_generated=true`，`--execute` 在过台账与开浏览器前硬拒（排在文案高危词之前） |
| YouTube | 视频上传 `youtube upload` | — | ≤ 100 字符（平台 `snippet.title`） | ≤ 5000 字符（平台 `snippet.description`） | 默认预演；`--execute` 走官方 Data API v3（OAuth 三样齐）或独立 profile 的 Studio 上传页；`copy_risk` 有 `high-risk` 命中在 读凭据 / 开浏览器前拒绝 `--execute`；`--article` frontmatter `ai_generated: true` 时预演 `warnings:` 警告，`--execute` 在读凭据 / 开浏览器前硬拒（排在文案高危词之前） |

> 不在本表的平台尚无离线图文包；X（推特）与 YouTube 都没有离线包，不要凭印象补规则。

### 一.1 适配器暂定定级速查（2026-12-28）

按 [PLATFORM_ADAPTER_CONFORMANCE_ZH.md](PLATFORM_ADAPTER_CONFORMANCE_ZH.md) L0-L3 口径、依本表真发证据映射的暂定级，描述符与审核摘要见 [PLATFORM_ADAPTER_REGISTRY_ZH.md](PLATFORM_ADAPTER_REGISTRY_ZH.md) 与 [platform-adapters.json](platform-adapters.json)。暂定级不是审核通过：`SB-*` 真机复测未跑，复测前不得对外宣称；平台改版、探测漂移或超一个发版周期未复测，降一档并在此标注。

| 平台 id | 暂定级 | 范围与边界 |
|---|---|---|
| `wechat` 公众号 | L2 | 贴图发表与图文草稿；无自动回读 |
| `xhs` 小红书 | L2 | 图文笔记；长文/Skill 未真发 |
| `douyin` 抖音 | L2 | 图文包提交，审核终态待核实 |
| `kuaishou` 快手 | L2 | 图文包提交，审核终态待核实 |
| `wechat-channels` 视频号 | L2 | 图文；视频车道未真发 |
| `bili` B 站 | L3 | 仅图文动态（公开页回读闭环）；专栏/视频未真发 |
| `twitter` X | L0 | 未真机发布，缺 probe 真机报告 |
| `youtube` YouTube | L0 | 未真机上传，无 probe 命令 |
| `zola` Zola | L0 | 本地导出声明，不在发布台账内 |

---

## 二、通用合规红线（所有平台适用）

### 2.1 内容硬门禁（package 阶段，失败即拦）

- **站外导流 / 联系方式**：外链、微信号、公众号名、二维码、手机号、邮箱、地址、经纬度/坐标、反查地址等，打在 `checks.json` 的 `forbidden_hits`。长文直发（`xhs-longform` / `publish-all --xhs-longform`）没有离线包，改在预演与 `--execute` 两道重扫标题 / 非空描述 / 每个话题 / 清洗后正文的同类词（`http://`、`https://`、`www.`、裸域名走共享 `bare_domains` 检测，以及二维码 / 微信 / 私聊 / 私信 / 电话 / 手机号 / `+86`），命中写进 `xhs-longform/v1` 报告的 `diversion_hits[]` 并警告；`--execute` 在过台账与开浏览器之前硬拒（排在 AI 声明与文案高危词拒绝之后）。长文词表刻意不含「公众号」等主题词与地域隐私词，不与 `xhs_package` 的 `forbidden_hits` 共用；2026-12-25 该词表与 `word@origin` 口径抽成共享模块 `src/diversion.rs`，`xhs-skill-upload --execute` 在开浏览器之前也按同一尺重扫 Skill 名称 / 简介 / 详细介绍 / 场景标签（预演警告并写 `diversion_hits[]`，排在文案高危词拒绝之后），无 `--allow-terms` 豁免。同一共享模块也已扩展到抖音文章直发 `douyin-article`（重扫标题 / 摘要 / 正文 / 话题，写 `plan.diversion_hits`）与 B 站专栏长文 `bili article`（重扫标题 / 正文）：预演警告，`--execute`（B 站含 `--draft-only`）均在开浏览器 / 读凭据存草稿之前硬拒（B 站排在 AI 声明与文案高危词拒绝之后，抖音同理），平台理由用统一的「站外导流与联系方式属平台违规风险」，不臆造各平台具体判例。
- **不可豁免项**：隐私/联系方式类词永远不可通过 `--allow-terms` 放行；仅部分平台（如小红书、视频号）对普通外链类词有 `--allow-terms` 通道，最终以各包 `checks.json` 为准。
- **包发布侧重扫硬禁词（防打包后改字绕过快照）**：`xhs-publish`（重扫每篇 `note.md`，写警告并把该篇 `passed` 判为 false，预演即不通过、`--execute` 拒发）、`channels-publish`（重扫 `copy.txt` 与 `title.txt`）、`douyin-publish`（重扫 `caption.txt` 与 `title`）、`kuaishou-publish`（重扫最终拼出的 `description`，含前 3 个话题）在读取包计划时就用各包同一个 `forbidden_hits` 函数重扫当前磁盘上的文案，不再只信打包时写下的 `checks.json.passed` / `compliance.json.overall_passed=true`。前三条车道（channels / douyin / kuaishou）命中即 `plan_from_package` 报错拒绝出计划（含预演），文案改干净后重新打包才放行；有 `allowed_terms` 的包（小红书、视频号）重扫时只采用包内记录的 `allowed_terms`（旧包无字段按空表），并先过滤掉各包的 `NOT_WAIVABLE` 词，防止手改 JSON 里的 `allowed_terms` 把「扫码/加我」豁免掉。同日抖音 / 快手 / 视频号包的 `FORBIDDEN` 表新增「收款码」（小红书包沿用原表未加该词）。
- **AI 声明**：`--ai` 写进各平台包：抖音 / 快手 / B 站写 `checks.json.ai_declaration_required=true` 并在 README 加 AI 声明条目；视频号 `channels-package` / `channels-image-post` 写 `compliance.json.ai_declaration_required=true` 并在 README SOP / 人工复核清单补 AI 声明项；抖音 `douyin-publish --execute`、快手 `kuaishou-publish --execute`、B 站 `publish-all --bili-package --execute`（即 `bili images --execute`）与视频号 `channels-publish --execute` 遇到该标记在开浏览器 / 传图之前硬拒（预演与 `--probe` 照常跑并警告，AI 拒绝排在文案高危词拒绝之前；快手 `--declare 内容为AI生成` 不豁免这道闸；旧包无该字段按 false），请人工发布并勾选平台 AI 声明；小红书 `--ai` 写入 `compliance.json.ai_generated` / `checks.json.ai_declaration_required`，且 `xhs-publish --execute` 在预检阶段硬拒该包（平台治理公告禁止 AI 生成内容自动发布），只能人工 App 内发布并勾选 AI 声明；`--article` 文件的 frontmatter `ai_generated: true`（AI 写作命令自动写入）不传 `--ai` 也写同一份声明（图文 / 卡片 / 视频包都读），`package-all` 将其带给全部平台的包并记进 `manifest.json` 的 `inputs.ai_generated`；`xhs-longform` 的 `--ai` 与文章 frontmatter `ai_generated: true`（`publish-all --xhs-longform` 同样读 frontmatter）也进同一门禁：预演警告并写 `ai_generated=true`，`--execute` 在过台账与开浏览器之前硬拒；`douyin-article`（含 `publish-all --douyin-article`）读文章 frontmatter `ai_generated: true` 进同一门禁：预演警告并写 `ai_generated=true`，`--execute` 在开浏览器之前硬拒（AI 拒绝优先于文案高危词拒绝）。AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）的产物由命令自己往 frontmatter 写 `ai_generated: true`（已有 `false` 也会被改回 `true`，不靠模型自报），所以这些产物不手工声明也会进同一道门禁。公众号文章车道（`push` / `publish --target wechat-draft` / `ship`，含 `publish-all` 的公众号路径与 cookie 会话推送）没有离线包，逐平台 AI 标识闸门（#690）直接接在发布路径上：frontmatter `ai_content: generated|assisted`（旧 `ai_generated: true` 等价 generated，AI 写作命令自动写入）且 `ai_declared` 未包含 `wechat` 时，在生成封面 / 渲染 / 换 token / 开浏览器之前硬拒（`AppError::BuildFailed`，AI 拒绝排在文案高危词拒绝之前，其他平台声明不能替代；`ship --ai` 须预先写 `ai_declared: wechat`）；已声明 `wechat` 只建草稿照常成功并警告人工后台发表时勾选平台 AI 声明，但 `[wechat] auto_publish` 生效（开关打开且账号非 personal）时仍硬拒（草稿 API 写不进这项声明，自动化不能替人勾）；`ai_content: human` 不拦，未标记不拦只提示补标记不误伤存量；`update-draft` 只更新已有草稿、不群发，照常成功并追加警告；贴图车道（`wechat-image` / `publish-tupian`）没有文章输入，但 `wechat-image` 新增 `--ai` 声明贴图含 AI 生成成分：默认草稿路径照常成功、打印警告、`--json` 写 `ai_declaration_required=true` 并落 `.moonpub/wechat-image/<stem>.draft.meta.json` 侧车（`.draft.json` 是 `draft/add` 请求体，不能加自定义字段），`--ai` 与 `--publish` 同用时在换 token 之前硬拒（AI 拒绝排在文案高危词拒绝之前），`publish-tupian` 对同标题 `.draft.meta.json` 侧车在打开浏览器之前硬拒（`--force` 不豁免，AI 拒绝排在文案高危词拒绝之前），请人工在公众号后台发表并勾选平台「AI 生成」内容声明。B 站专栏长文 `bili article` 读投稿源文件 frontmatter `ai_generated: true`（给了 `--article` 时同时读原文章）：预演照常出计划并打印 AI 警告，`--execute`（含 `--draft-only`）在读凭据 / 存草稿之前硬拒（AI 拒绝排在文案高危词拒绝之前），请人工在 B 站创作中心发布并勾选平台 AI 声明。X（推特）`twitter-publish` 与 YouTube `youtube upload`（含 `publish-all --twitter-text / --twitter-text-file` 与 `publish-all --youtube-video` 两条车道）也读 `--article` 的文章 frontmatter `ai_generated: true`（`publish-all` 取命令的 `<article.md>`，YouTube 车道由 `youtube_argv` 透传解析后的 `--article`）：预演在 `warnings:` / 报告里警告（X 报告另写 `ai_generated=true`），`--execute` 在过台账 / 读凭据 / 开浏览器之前硬拒（AI 拒绝排在文案高危词拒绝之前），请人工发布并勾选平台 AI 声明（X 无勾选框时自行标注 AI 生成内容）。
- **广告法文案风险**：`src/copy_risk.rs` 把命中分 `high-risk`（极限词/承诺效果等）与 `notice`（语境词）；打包端与 `preflight` 两级都只提示不翻 `passed`，但小红书发布侧 `xhs-publish --execute` 与 `xhs-longform --execute`（含 `publish-all --xhs-longform --execute`，扫标题 / 非空描述 / 每个话题走 `scan_plain`、清洗后正文走 `scan_markdown`；预演照常返回并警告、命中列表写进报告的 `copy_risk_high[]`）、小红书 Skill 上传（`xhs-skill-upload --execute` 重扫 Skill 名称 / 简介 / 详细介绍，预演写 `copy_risk_high[]` 并警告）、视频号发布侧 `channels-publish --execute` 与抖音/快手发布侧（`douyin-publish --execute`、`kuaishou-publish --execute`、`douyin-article --execute`）、B 站发布侧（`bili submit` / `bili images` / `bili article --execute` 与 `publish-all --bili-package --execute`）、X（推特）发布侧（`twitter-publish --execute` 与 `publish-all --twitter-text / --twitter-text-file --execute` 重扫解析后的推文文字，预演写 `copy_risk_high[]` 并警告）、YouTube 发布侧（`youtube upload --execute` 与 `publish-all --youtube-video ... --execute` 重扫标题 / 非空描述 / 每个非空标签，预演在 `warnings:` 段警告）、公众号发布侧（`push` / `ship` 在 `wechat_auto_publish` 且非 personal 账号时、`wechat-image --publish`、`publish-tupian`）对 `high-risk` 命中在开浏览器/读凭据/传图/换 token/生成封面之前硬拒（小红书预检仍可跑并给出 `copy_risk_high` 与警告，且会独立重扫每篇 `note.md` 与 `checks.json` 记录去重合并，旧包缺 `copy_risk` 段或打包后改过正文同样拦得住；视频号预检读 `compliance.json.copy_risk` 记录并重扫 `copy.txt`/`title.txt` 去重合并，写入 `plan.copy_risk_high`；抖音图文包与快手包同理读 `checks.json.copy_risk` 并重扫将被填进表单的标题/`caption.txt` 或 `description`，`douyin-article` 重扫标题/摘要/正文/话题；B 站三条写命令各自重扫将发出的标题/简介/标签/正文，`bili_package` 的 `checks.json.copy_risk` 与重扫 `text.txt` 合并进 `loaded.copy_risk_high`；公众号 `push`/`ship` 重扫标题/非空摘要/正文，`wechat-image` 重扫 `--title`/`--text`，`publish-tupian` 重扫 `--title` 并合并本地 `.moonpub/wechat-image` 同标题留档正文，草稿路径与 `update-draft` 只警告），`notice` 只警告；先改文案再打包。**诱导分享分层**：`induced-sharing`（「转发到朋友圈」「点击右上角」「集赞」等 6 个语境词）保持 `notice` 只警告不硬拒；新增 `induced-share-unlock` 为 `high-risk`——明确的交换条件词（`转发解锁` / `分享解锁` / `转发后解锁` / `分享后解锁` / `转发后可查看` / `分享后可查看` / `转发后查看答案` / `分享后查看答案` / `助力解锁` / `邀请好友助力`）与「转发 N 个群 / 转发到 N 个群」（`N` 前后空格可选，共 6 条规则），凡消费 `copy_risk` `high-risk` 的发布车道（含各包发布侧对实发文案的重扫）一并硬拒。
- **文案词表（跨平台改写固化）**：五个平台包（`bili_package` / `douyin_package` / `kuaishou_package` / `xhs_package` 图文与视频）在禁词门禁之前先过共享词表 `src/copy_wordlist.rs`（2027-01-01 落地，目前词条 `GPS`→`未标注地点`，来自当天发布实测的人工临场改词）：同源文案在各平台只按词表分叉，不再靠人记得改词；替换命中逐条写 `checks.json.copy_wordlist`（形如 `GPS→未标注地点（1 处）`）留痕。词表只做等义改写、不改语义，改写后的文案照走原禁词/日期/广告法同一套门禁。
- **日期/事实**：构建器不编造日期、地点、故事；遇日期只标 `dates_need_human_review`，人工核。

### 2.2 图片与媒体

- 除**微信公众号贴图**（`wechat-image` 明确不剥 EXIF）外，其余平台包/发布链路均会**剥 EXIF/GPS** 并记录 sha256。
- **方向烘焙进像素（2027-01-01，#769）**：凡重编码路径（`image_frame::transcode` 画框转码、上传前预压）先把 EXIF Orientation 按 JEITA CP-3451 八档烘进像素再落盘——竖拍照片不再横躺（当天发布实测 0002.jpg 水杉林横躺即此因）。无标签（orientation=1）的输入输出与旧版逐字节一致（金哈希测试钉住）；无损剥段路径只剥标签不转像素，因此**不重编码就无法纠方向**，见下条预压的触发条件。
- **上传前预压（2027-01-01，#771）**：长边 >2000px、字节 >4MB、或带 EXIF 方向标签，任一成立即重编码 jpg（产物天然无 EXIF/GPS）；三者都不满足则一个字节不动，继续走无损剥段。GIF 永不预压（转码丢动画，留给平台去拒）。接进三条路径：`bili-package` 打包落盘（产物恒 `NN.jpg`，逐张记 `checks.json.prepped_images`）、`bili images --execute` 上传前（2027-01-01 实测 6192×4128 原图直传 B 站被 413 拒，人手压到 2000px 后成功，判据由此固化）、`channels-image-post` 打包落盘（`compliance.prepped_images`）。阈值是本地保护阈值（`image_frame::UPLOAD_MAX_EDGE` / `UPLOAD_MAX_BYTES`），不是平台明文规格。
- 图片上限按平台分别检查（见总表）；GIF 在视频号图文/视频均不支持；B 站动态支持 gif。
- 封面默认第一张；**抖音改封面会跳页卸载已填表单**（2026-12-17 实测），所以封面固定用首图。

### 2.3 发布安全闸

- 默认全是 **DRY RUN / 离线包 / 只读预检**：不带 `--execute` 不发请求、不上传。
- 写操作需显式授权：`--execute`；抖音/快手需再加 `--confirm-publish`；微信公众号贴图需扫码预览回执 + `publish-tupian`。
- **回执永不宣称 Published**：命令只报「已提交/待核验」；必须用平台公开页或人工确认，再 `moonpub mark-published <article.md> --platform <id> --url <url>`。
- **先手机预览，再真发**（2026-12-18 用户明确要求）：任何平台正式提交/发表前，必须先让用户在**手机端预览**成品（图片顺序、标题、描述排版、封面），用户确认后才执行 `--execute` 或点发表；不允许跳过手机预览直接真发。
- **统一发布台账**：`.moonpub/publish-ledger.json`（相对文章工作区）记录每篇每平台状态（`package_ready` / `published`）。`publish-all` 会跳过已发布/已就绪平台，防重复。`MOONPUB_PUBLISH_IGNORE_LEDGER=1` 只在明确要重试失败提交时用（如本次快手 526 被拒后重发），不可日常跳过。
- **登录 profile 隔离**：WeChat `~/.config/moonpub/chrome-profile`、小红书 `xhs-chrome-profile`、抖音 `douyin-chrome-profile`、快手 `kuaishou-chrome-profile`、X（推特） `twitter-chrome-profile`、B 站 `bili-session.json`。账号风险由操作者承担；不导出 cookie、不走第三方中转。
- `--temporary-profile`：退出即删、不存 cookie、**不恢复登录态 → 每次重扫码**；日常固定发布用持久独立 profile。

---

## 三、分平台详细规则

### 3.1 微信公众号（图文草稿）

- **标题**：≤ 64 字（`capabilities` 标 `platform`，preflight 按 `chars()` 校验；微信本身会截断而非拒收）。
- **摘要**：≤ 120 UTF-16 单位（emoji 占 2）。
- **API 门槛**：`WECHAT_APPID` / `WECHAT_SECRET` + 后台 **IP 白名单**；未加白名单报 `40164`，错误信息带真实出口 IP，以微信返回为准（本机 curl 判断不可靠）。
- **登录态**：`wechat-health --json` 看 `status: ready`；cookie 过期时 `moonpub login`（headed 扫码）；残留 `SingletonLock` 指向已死进程可清锁后重试。
- **广告法高危词**：`push` / `ship` 扫标题、非空摘要与正文（`src/copy_risk.rs`，跳过 frontmatter、围栏代码块、行内代码与 HTML 注释）。`[wechat] auto_publish` 开启且账号非 `personal` 时，`push` 在换 token 前、`ship` 在生成封面和任何网络请求前以 `AppError::BuildFailed` 硬拒 `high-risk`；只建草稿时照常推送并打印 warning。`update-draft` 不拒但警告；cookie 推送只建草稿并警告，不静默群发；`notice` 级只警告。
- **AI 标识硬闸**：公众号无离线包，#690 逐平台闸门接在发布路径上（`push::wechat_ai_label_gate`，与 `package-all` 回执共用 `src/ai_label.rs` 判据）。`ai_content: generated|assisted`（旧 `ai_generated: true` 等价 generated，AI 写作命令自动写入、`ship --ai` 也写回）且 `ai_declared` 未包含 `wechat` 时，`push` / `publish --target wechat-draft` 在换 token / 开浏览器前（缺 draft.json 仍先报 NoDraftJson）、`ship` 在生成封面和任何网络请求前、cookie 会话推送（`push_browser`）在开浏览器前硬拒（`AppError::BuildFailed` 走既有错误契约/JSON，AI 拒绝排在广告法高危词拒绝之前，其他平台声明不能替代，错误里给出补 `ai_declared: wechat` 的下一步）；已声明 `wechat` 只建草稿照常成功并警告后台发表时勾选平台 AI 声明，但 `[wechat] auto_publish` 开启且账号非 `personal` 时仍硬拒（草稿 API 写不进声明，只能人工后台勾选，所以 `ship --ai` 不能自动群发）；`ai_content: human` 不拦，未标记不拦只提示补标记；`update-draft` 只更新已有草稿照常成功并警告。贴图车道（`wechat-image` / `publish-tupian`）的 `--ai` 声明门禁见 §3.2。
- **真发状态（2026-12-17）**：图文版未发（排版在微信里被剥离样式，已弃用）；改用贴图，见下。

### 3.2 微信公众号（贴图 `newspic`）

- **规格**：最多 20 张 jpg/jpeg/png，首图=封面；**EXIF 不剥离**（上传时保留，发布前需自行保证隐私）。标题/文字纯文本。
- **广告法高危词**：`wechat-image` 在换 token 前重扫 `--title` 与 `--text`（截断到 20_000 字符）：`--publish` 遇到 `high-risk` 硬拒，默认草稿路径继续、打印 warning 并在 `--json` 输出 `copy_risk_high[]`。`publish-tupian` 在打开浏览器前重扫 `--title` 并合并本地 `.moonpub/wechat-image/*.draft.json` 同标题留档的标题+正文（去重）；`notice` 级只警告。
- **AI 声明**：`wechat-image --ai` 声明贴图含 AI 生成成分：默认草稿路径照常建草稿并打印警告，`--json` 追加 `ai_declaration_required: true`，同时在 `.moonpub/wechat-image/<stem>.draft.meta.json` 落侧车（`<stem>.draft.json` 是 `draft/add` API 请求体，不能加自定义字段）；`--ai` 与 `--publish` 同用时在换 token 之前硬拒（AI 拒绝排在广告法高危词拒绝之前）。`publish-tupian` 在打开浏览器前重扫 `.moonpub/wechat-image/*.draft.meta.json`，同标题声明 `ai_declaration_required: true` 即硬拒（`--force` 不豁免，AI 拒绝排在广告法高危词拒绝之前）；改人工在公众号后台发表并勾选平台「AI 生成」内容声明，或确认内容并非 AI 生成后删掉该侧车再重试。
- **真发链路**（2026-12-17 实测两篇）：
  1. `wechat-image <图...> --title <标题> --text <描述> --to <wxid>` 建草稿（默认只建草稿+尝试手机预览）。
  2. 账号无手机预览接口权限时返回 `48001`（**草稿已在预览前落库**，不用重发）。
  3. `test-yulan --tupian --title <标题> --to <wxid>` 生成二维码 PNG（默认 `tupian-preview-qrcode.png`）和回执 `.moonpub/newspic-preview.json`；**需本人手机扫码**。
  4. `publish-tupian --title <标题>`：校验回执与当前草稿快照一致后才点发表。
- **坑（已踩）**：
  - `publish-tupian` 若自己保存了设置（赞赏/合集等），草稿快照会变，旧回执立即作废 → 重跑 `test-yulan --tupian` 生成新回执，**不要 `--force`**。
  - 同名草稿可能多份；用不同标题区分（本次旧版带逗号、新版无逗号）。
  - `publish-tupian` 24 小时内默认拒绝重复发表同草稿（除非 `--force`）。
  - 贴图不占公众号每日群发次数（客服/实测：22:37、23:31 同日两篇均发出）。
  - 后台「近期发表」刚发出显示「审核中」，随后转「已发表」。
- **真发状态（2026-12-17）**：两篇均已发表——22:37 深色 5 图版、23:31 Notion 6 图版。

### 3.3 小红书

- **Skill 上传**：`xhs-skill-upload --execute` 在打开浏览器之前重扫 Skill 名称 / 简介 / 详细介绍，命中 `copy_risk` `high-risk` 即拒（本地构建失败，step `xhs-skill-upload`）；预演照常返回、打印警告并在 `--json` 写 `copy_risk_high[]`，`notice` 只警告。名称 / 简介 / 详细介绍 / 场景标签还按与 `xhs-longform` 共用的 `src/diversion.rs` 词表（含裸域名）重扫站外导流与联系方式：预演警告并写 `diversion_hits[]`，`--execute` 在文案高危词闸之后、打开浏览器之前硬拒，无 `--allow-terms` 豁免。场景标签只能从页面 8 个固定值里选。
- **长文直发**：`xhs-longform <article.md> [--execute]`（以及 `publish-all --xhs-longform --execute`）共用 `copy_risk` 门禁：预演重扫标题 / 非空描述 / 每个话题 / 清洗后正文并只报 `high-risk`（照常返回 `passed=true`，多一条警告与 `copy_risk_high[]`）；`--execute` 在过台账与打开浏览器之前硬拒，`notice` 只警告。另支持 AI 声明门禁：`--ai` 或 frontmatter `ai_generated: true` 时预演警告并写 `ai_generated=true`，`--execute` 在过台账与开浏览器之前硬拒（AI 拒绝优先于文案高危词拒绝），请人工在 App 内发布并勾选「AI 生成内容」声明；AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）的产物自动带这个声明，无需手工加 `--ai`。站外导流 / 联系方式门禁：标题 / 非空描述 / 每个话题 / 清洗后正文里的 `http(s)://`、`www.`、裸域名（`bare_domains`）与二维码 / 微信 / 私聊 / 私信 / 电话 / 手机号 / `+86` 等词，预演照常 `passed=true`，多一条警告并写 `diversion_hits[]`，`--execute` 在过台账与开浏览器之前硬拒（排在 AI 声明拒绝与文案高危词拒绝之后）；无 `--allow-terms` 豁免。
- **图文包**：`xhs_package.py`（本地脚本）或 `xhs-package`。单篇 ≤ 18 图（实测 18 张全上传成功），建议 1080×1440 竖图（`--fit keep` 不裁不补）；转 JPG、剥 EXIF/GPS、`publish_action: none`；`--ai` 标记 AI 生成内容（`--article` 文章 frontmatter `ai_generated: true` 同一份声明，无需 `--ai`），发布侧拒绝 `--execute`；`checks.json.copy_risk.hits` 含 `high-risk` 命中时发布侧也拒绝 `--execute`（打包端只提示不翻 `passed`）。
- **标题**：≤ 20 单位（非 ASCII 记 2、ASCII 记 1 后折半；**平台是否真按此截断未核对**）。
- **正文**：≤ 1000 字（**本仓保护阈值**，不是平台明文）；话题 6 个实测可发。
- **日上限**：滚动 24 小时默认 **2 篇**（防高频风控）；`MOONPUB_XHS_DAILY_CAP=N` 可调高（本次发到 4）。下限硬卡 1。
- **登录/发布**：`xhs-publish <pkg> --note note-01 [--execute] [--headed]`；cookie 存 `~/.config/moonpub/xhs-session.json`；登录恢复超时用 `MOONPUB_XHS_RESTORE_WAIT_SECS=60 MOONPUB_LOGIN_TIMEOUT_SECS=90 --headed` 扫码，**别删 cookie**。
- **音乐**：**网页版图文发布页没有音乐控件**（2026-12-17 用真实 DOM dump 确认：中文「音乐/配乐/添加音乐」0 命中，英文仅 base64 CSS 噪声；内容设置 12 项 + 工具栏 3 项均无音乐）。发布链路未加音乐。手机 App 端是否支持需本人确认。
- **真发状态（2026-12-17）**：两篇已发——22:51 深色 5 图版、23:21 Notion 6 图版（`xhs-publish-ledger.json` 11→13 条，截图各自包内 `publish-log/note-01.png`「发布成功」）。

### 3.4 抖音

- **图文包**：`douyin-package <assets-dir> --out <dir> --title ... --caption-file ... --tags ... [--music 关键词]`。≤ 30 张、单张 ≤ 20MB；转 JPG 剥 EXIF/GPS；`publish_action: none`。`checks.json` 另写非阻断 `copy_risk` 段（扫 `caption.txt`，打包端只提示不翻 `passed`）。
- **标题**：≤ 20 字（平台编辑器提示；超限在打包阶段就拒）。
- **话题**：正文里的 `#tag` 通过输入法逐个重打并由页面建议确认成真标签（本次 5 个全部成功）。
- **音乐**：取 `MOONPUB_DOUYIN_MUSIC` 或包 `manifest.music`；搜不到时退到默认/热门列表第一首；都没有才留空。本次传 `--music 轻音乐`，选中「轻音乐」。
- **热点**：不再写死搜索词；`MOONPUB_DOUYIN_HOT_TOPIC` 可指定单个词，否则从标题/话题/正文派生最多 3 个候选词，优先匹配当前可见的平台热榜（话题 / ASCII 词 / 4 字以上公共子串），全不匹配时清空输入并收起，打印试过的候选。2026-12-16 真机热点库无匹配留空是旧记录；改为自动匹配后尚未真机复测。
- **合集**：自动选单个；账号无合集保持默认。**声明**：`个人观点或见解` 已选。**封面**：保持默认首图（改封面页会卸载表单）。
- **正式发布**：`douyin-publish <pkg> --execute --confirm-publish --article <md>`；`--probe` 只读诊断。登录 profile `~/.config/moonpub/douyin-chrome-profile`；浏览器默认无头运行，首次扫码或观察加 `--headed`，无头缺登录态会快速失败并提示加 `--headed`。`copy_risk` 的 `high-risk` 命中在开浏览器之前硬拒（预检读 `checks.json.copy_risk` 并重扫标题与 `caption.txt` 去重合并写入 `plan.copy_risk_high`，旧包无该段或打包后改写文案同样拦得住，`notice` 只警告）。`checks.json.ai_declaration_required=true` 时同理在开浏览器之前硬拒（AI 拒绝优先于文案高危词拒绝；预演与 `--probe` 仍可跑，文本多打印一行警告；请人工在抖音创作者中心发布并勾选平台 AI 声明，或确认素材并非 AI 生成后重新打包，不要带 `--ai`）。
- **文章直发**：`douyin-article <article.md> --execute [--confirm-publish]`（含 `publish-all --douyin-article`）；预演重扫标题/摘要/正文/话题，`copy_risk_high` 非空时 `--execute` 同样在开浏览器之前硬拒并给出警告。同一组字段还按共享 `src/diversion.rs` 词表（含裸域名）重扫站外导流与联系方式：预演警告并在 `--json` 写 `plan.diversion_hits`，`--execute` 在文案高危词闸之后、开浏览器之前硬拒（无 `--allow-terms` 豁免）。文章 frontmatter `ai_generated: true`（AI 写作命令自动写入，`publish-all --douyin-article` 同样读 frontmatter）时预演警告并写 `ai_generated=true`，`--execute` 在开浏览器之前硬拒（AI 拒绝排在文案高危词拒绝之前；`--json` 顶层带 `ai_generated`），请人工在抖音创作中心发布并勾选平台 AI 声明。
- **证据**：官方 C 端无发布 API；走网页创作中心自动化，账号风险自担。
- **抖音小站（Doubridge，互动作品容器，与图文/文章车道分开）**：2026-12 开放的新容器，官方提供 `douyin-interact-bridge-cli` 与官方技术 Skill `douyin-interact-bridge-skill`（安装文档 `https://creator.douyin.com/doubridge/interact_bridge_cli/install.md`）。**MoonPub 目前没有抖音小站工程打包 / 投稿车道**（也不把 `douyin-package` 混作小站包）；已核实的官方事实与第三方「6 套首屏纯单击母版 / 防返工红线 / 变现地图」口径整理见 [DOUYIN_XIAOZHAN_REFERENCE_ZH.md](DOUYIN_XIAOZHAN_REFERENCE_ZH.md)。小站同样严禁微信号、收款码、外链与「转发 N 个群解锁」类诱导分享，这类文案红线已由 MoonPub 包 `FORBIDDEN`（含新增「收款码」）、共享 `src/diversion.rs` 与 `copy_risk` 新 `induced-share-unlock` 高危规则覆盖。
- **真发状态（2026-12-17 23:37）**：已提交，内容管理页可见「零基础真能学会编程吗」**审核中**（截图 `douyin-package/publish-log/05_verify_content.png`）；台账 `package_ready`，待过审后复核再 `mark-published`。

### 3.5 快手

- **图文包**：`kuaishou-package <assets-dir> --out <dir> --title ... --caption-file ... --tags ...`；本仓上限 18 图（待核实；第三方有 9 张说法）；转 JPG 剥 EXIF/GPS；`publish_action: none`。`checks.json` 另写非阻断 `copy_risk` 段（扫 `caption.txt`，打包端只提示不翻 `passed`）。
- **描述上限**：**≤ 500 字符（含换行、标点、emoji、话题）**。2026-12-17 实测 526 字符点发布被弹「操作提示：描述超过字数限制」；删掉重复话题行后 488 字符提交成功。
  - **重要坑**：`kuaishou-package` 会把「标题行 + caption + `--tags` 追加话题」拼进 `caption.txt`。若 `--caption-file` 源文本自带 `#话题` 行，会和 `--tags` 重复追加导致超 500。**源 caption 不要自带话题行**。
  - 代码门禁已同步：`kuaishou-publish` 描述上限常量 1000 → 500，`kuaishou-package` 文案检查阈值 2000 → 500，帮助文案与单测一并更新（2026-12-17，2464 lib tests 全绿）。
- **话题**：**上限 3 个（2027-01-01 真机校准：4 个话题打包提交被平台拒绝，3 个成功）**。已是代码硬门禁：`kuaishou-package` 与 `kuaishou-publish` 对最终拼出的全文（正文自带话题 + `--tags` 叠加后）数话题，超 3 个直接拒绝（共享判据 `src/tag_budget.rs`）；源 caption 不要自带话题行。**标题**：20 字（待核实；本次 10 字通过）。
- **设置（实测 2026-12-17；2026-12-20 起不传时默认启用）**：音乐按 `auto` 处理（不传 `--music` 也会按内容取词），第 1 个词「AI编程」搜到并添加；热点按 `auto` 处理（不传 `--hotspot` 也会按内容最多试 3 个词并优先匹配当前热榜），搜「AI编程」命中「老铁最AI」关联；`none` / `off` 显式关闭对应设置；声明 `--declare "个人观点"` → 页面选中「个人观点，仅供参考」。
- **正式发布**：`kuaishou-publish <pkg> --execute --confirm-publish --article <md>`；登录 profile `~/.config/moonpub/kuaishou-chrome-profile`；浏览器默认无头运行，首次扫码或观察加 `--headed`，无头缺登录态会快速失败并提示加 `--headed`。`copy_risk` 的 `high-risk` 命中在开浏览器之前硬拒（预检读 `checks.json.copy_risk` 并重扫将要填进表单的 `description` 去重合并写入 `plan.copy_risk_high`，旧包无该段或打包后改写文案同样拦得住，`notice` 只警告）。`checks.json.ai_declaration_required=true` 时同理在开浏览器之前硬拒（AI 拒绝优先于文案高危词拒绝；预演与 `--probe` 仍可跑并多打印一行警告；`--declare 内容为AI生成` 不豁免这道闸，请人工在快手创作者中心发布并勾选平台 AI 声明，或确认素材并非 AI 生成后重新打包，不要带 `--ai`）。
- **真发状态（2026-12-17 23:45）**：作品管理共 1 个作品「零基础真能学会编程吗」**审核中**（截图 `kuaishou-package/publish-log/05_verify_content.png`）；台账 `package_ready`，待过审后复核再 `mark-published`。

### 3.6 B 站

- **图文动态**：`bili images --text <文案> --image <图>... [--article <md>] [--execute]`。最多 **9 张**（平台文档口径，未压满实测）；jpg/jpeg/png/gif；上传前剥 EXIF/GPS，超限（长边 >2000px 或 >4MB）或带 EXIF 方向的图先预压重编码（见 §2.2；2027-01-01 实测 6192×4128 原图直传被 413 拒；`bili-package` 打包落盘走同一判据，产物恒 `NN.jpg` 并记 `checks.json.prepped_images`）；正文本仓保护 ≤ 2000 字（超出平台回 `4100001`）。默认 DRY RUN，媒体/文案列表会先打印。`copy_risk` 的 `high-risk` 命中在 `--execute` 时于读凭据/传图之前硬拒（`notice` 只警告；预演会先印 `warning:` 仍展示计划）。
- **专栏长文**：`bili article --title ... --file <md> [--draft-only] [--execute]`。标题 ≤ 40 字、正文可见字符 200–20000；先存草稿再提交审核；**发表后不可编辑**，先看 DRY RUN。标题/正文 `high-risk` 命中同样拒绝 `--execute`。源文件 frontmatter `ai_generated: true`（AI 写作命令自动写入；给了 `--article` 时同时读原文章）预演照常出计划并打印 AI 警告，`--execute`（含 `--draft-only`）在读凭据 / 存草稿之前硬拒（AI 拒绝排在文案高危词拒绝之前），请人工在 B 站创作中心发布并勾选平台 AI 声明。标题与正文还按共享 `src/diversion.rs` 词表（含裸域名）重扫站外导流与联系方式：预演打印导流警告，`--execute`（含 `--draft-only`）在 AI 与文案高危词拒绝之后、读凭据 / 存草稿之前硬拒（无 `--allow-terms` 豁免）。
- **视频投稿**：`bili submit --title ... --file <video> [--execute]` 重扫标题/简介/标签，`high-risk` 命中拒绝 `--execute`（预演仍可看计划，`notice` 只警告）。
- **离线包**：`bili_package` 的 `checks.json` 另写非阻断 `copy_risk` 段（扫 `text.txt`，不翻 `passed`）；`publish-all --bili-package <pkg> --execute` 合并记录与重扫 `text.txt` 的 `high-risk` 命中，仍有残留就在传图之前拒绝（旧包无该段或打包后改文案同样拦得住）。`--ai` 或文章 frontmatter `ai_generated: true` 打出的包带 `checks.json.ai_declaration_required=true`：预演照常出计划，`--execute` 在传图之前硬拒（AI 拒绝排在文案高危词拒绝之前；旧包无该字段按 false），请人工在 B 站发布并勾选平台 AI 声明，或确认素材并非 AI 生成后重新打包（不要带 `--ai`）。
- **凭据**：`BILI_COOKIE` 或 `~/.config/moonpub/bili-session.json`（`bili login` 扫码，mode 600）。公开读不读 cookie；`whoami` 脱敏显示 mid。
- **证据**：官方开放平台提交接口要企业资质；本项目走网页端点，账号风险自担。
- **真发状态（2026-12-17 23:33）**：动态已发并公开可见 `https://t.bilibili.com/1282834623158550528`（公开页 `https://www.bilibili.com/opus/1282834623158550528` 核实文案+6 图+标签），台账 `published`。

### 3.7 视频号

- **图文包**：`channels-image-post`；≤ 18 张（PC 助手发表页提示「最多18张图片」，手机端可 20），比例 0.33–3.0，不支持 GIF；单张 ≤ 20MB。发表页实测：标题框 `填写标题, 22个字符内`（≤ 22 字符）、描述框 `添加描述, 1000个字符内`（≤ 1000 字符）。`publish_action: manual`。`compliance.json` 另写非阻断 `copy_risk` 段（文案 + 短标题，打包端只提示不翻 `overall_passed`）与 `ai_declaration_required`（`--ai` 为 true，并在 `manual_review_required` 补「已勾选平台 AI 声明」项）。图片落盘走 §2.2 预压判据：超限/带方向的重编码、产物恒 `NN.jpg` 并记 `compliance.prepped_images`，其余原样复制。
- **视频包**：`channels-package`；ffprobe 真检：3 秒–8 小时、≤ 2GB、比例 0.33–3.0、无 GIF/HDR；H.265/低分辨率 warning。`compliance.json` 另写非阻断 `copy_risk` 段（文案）与 `ai_declaration_required`（`--ai` 为 true，并在 README 的 SOP 补 AI 声明步骤）。
- **发布能力**：`channels-doctor` 只读诊断；`channels-package`/`channels-image-post` 离线包；`channels-publish --probe` 只读 DOM 探测；`channels-publish <pkg> --execute` 为显式 opt-in 自动流程（先校准，选择器未校准或未登录拒绝；发表按钮安全闸拒绝草稿/保存类文案；`ai_declaration_required=true` 时在开浏览器之前硬拒且排在文案高危词之前，预演计划给出警告并带该字段，旧包缺字段按 false；`copy_risk` 的 `high-risk` 命中在开浏览器之前硬拒——预检读 `compliance.json.copy_risk` 并重扫 `copy.txt`/`title.txt` 去重合并写入 `copy_risk_high`，`notice` 只警告）。官方无写 API，走网页自动化风险涉及整个微信号。
- **图文真发链路（2026-12-18 实测）**：
  1. 图文与视频是两套路由：图文入口是 `https://channels.weixin.qq.com/platform/post/finderNewLifeCreate`（也可从「图文管理 → 发表图文」进入）；默认 `/platform/post/create` 是视频表单，图片上传框为 0。
  2. 登录：视频号助手扫码后，必须用与 MoonPub 相同的 Chrome 启动参数（`--password-store=basic --use-mock-keychain`）落盘 cookie，否则 chromiumoxide 起浏览器时解不开 Keychain 加密的 cookie、会话丢失。
  3. 页面是 Wujie 微前端 + open shadow root：表单/按钮在 shadow DOM 里，`document.evaluate` 对 shadow root 会抛 `NotSupportedError`，按钮/文案命中要走穿透 shadow root 的遍历；页面壳菜单与表单异步渲染，探测前要等 7 秒左右，不能只看 2.5 秒。
  4. 图片素材必须是**绝对路径**（`DOM.setFileInputFiles` 由浏览器进程解析，相对路径会静默忽略）；上传 6 张后等约 4 秒缩略图落位再填标题/描述，最后点 `button` 文案精确等于「发表」（不要误点页头标题「发表动态」）。
  5. 成功标志：页面出现 toast「已发表」；图文列表「图文 (4)」出现新帖即视为已发布。`--article` 会写统一台账 `published`。
- **真发状态**：**已发布**（2026-12-18 00:19，Notion 风 6 图 + 493 字描述 + 短标题「零基础，真能学会编程吗？」，账号「寻月隐」；图文列表确认，台账 `published`）。

### 3.8 X（推特）

- **发帖车道**：`twitter-publish <article.md> [--probe | --execute] [--headed] [--article <md>]`；只有浏览器车道，没有 API 车道，也没有离线包。
- **内容规格（待核实：未真机 `--execute` 复测）**：1 条推文 ≤ 280 加权字符（CJK 记 2、拉丁记 1、URL 统一记 23）；最多 4 张图（jpg/jpeg/png/webp/gif）**或**恰好 1 个视频（mp4/mov/m4v/webm），两者不可混放。
- **登录与 profile**：独立 Chrome profile `~/.config/moonpub/twitter-chrome-profile`；浏览器默认无头，首次登录或观察加 `--headed`（程序不代解验证码 / 2FA）。
- **安全闸**：默认预演；`--probe` 只读探测并输出到 `MOONPUB_TWITTER_PROBE_DIR`（默认 `/tmp/moonpub-twitter-probe`）；`--execute` 才真正提交；只有服务端 `CreateTweet` 响应带回 tweet id 且回读一致才记 `Published`，否则记 `package_ready`。
- **广告法高危词**：`twitter-publish` 与 `publish-all` 的 X 车道共用 `copy_risk` 门禁：重扫解析后的推文文字（`--text` / `--text-file`），只收 `high-risk`；预演写 `copy_risk_high[]` 并警告，`--execute` 在过台账与开浏览器之前以 `BuildFailed`（step `twitter-publish`）拒绝，`notice` 只警告。
- **AI 声明**：`twitter-publish --article <article.md>` 与 `publish-all --twitter-text / --twitter-text-file` 读文章 frontmatter `ai_generated: true`（AI 写作命令自动写入）：预演警告并写 `ai_generated=true`，`--execute` 在过台账与开浏览器之前硬拒（AI 拒绝排在文案高危词拒绝之前；`--probe` 只读探测不拒），请人工在 x.com 发布并自行标注 AI 生成内容。
- **选择器状态**：按 2026-12 的 x.com DOM 快照对齐，尚未真机 `--execute` 复测——首次运行先跑 `--probe`；x.com 改版后可能失效。
- **台账与总控**：`--article <md>` 写入统一发布台账（平台 id `twitter`）；`publish-all` 通过 `--twitter-media` 配 `--twitter-text` / `--twitter-text-file` 接入同一浏览器车道（`package-all` 仍不产出 X 离线包）。
- **真发状态**：尚未真机发布；首次运行前先手机端确认文案/媒体，再 `--probe`、再 `--execute`。

### 3.9 YouTube

- **上传车道**：`youtube upload <video.mp4> [--title <text>] [--desc <text>] [--tag a --tag b] [--privacy private|unlisted|public] [--via auto|api|browser] [--kids yes|no] [--headed] [--article <article.md>]`；OAuth 三样齐走官方 Data API v3，缺任何一样退到独立 profile `~/.config/moonpub/youtube-chrome-profile` 的 Studio 上传页；默认 `--privacy private`、默认预演。
- **安全闸**：默认预演；`--execute` 才真的上传；`--privacy public` 时自动化车道即使带了 `--execute` 也停在发布按钮之前；带 `--article` 走统一发布台账（平台 id `youtube`）。
- **广告法高危词**：`youtube upload` 与 `publish-all --youtube-video ... --execute` 共用 `copy_risk` 门禁：重扫标题 / 非空描述 / 每个非空标签，只收 `high-risk`；预演在 `warnings:` 段警告，`--execute` 在读凭据或开浏览器之前以 `BuildFailed`（step `youtube`）拒绝，`notice` 只警告。
- **AI 声明**：`youtube upload --article <article.md>` 与 `publish-all --youtube-video ...`（`youtube_argv` 透传解析后的 `--article`）读文章 frontmatter `ai_generated: true`（AI 写作命令自动写入）：预演在 `warnings:` 段警告，`--execute` 在读凭据或开浏览器之前以 `BuildFailed`（step `youtube`）硬拒（AI 拒绝排在文案高危词拒绝之前），请人工在 YouTube Studio 上传并按平台要求勾选「修改或合成内容（altered or synthetic content）」声明。
- **真发状态**：自动化车道 CDP 选择器按 2026-12 源码快照、未真机复测；首次运行先预演并手机确认文案与视频。

---

## 四、发布台账与状态口径（备查）

- **台账路径**：`.moonpub/publish-ledger.json`（文章工作区根）；小红书另有 `~/.config/moonpub/xhs-publish-ledger.json`（条数计数，本次 13 条）。
- **状态**：`package_ready`（已提交/填好/待审核）→ 人工确认平台可见 → `moonpub mark-published <article.md> --platform <id> --url <url>` → `published`。
- **禁止**：把「点击了发布」「跳到 success 页」「回执无报错」直接写成「已发布」；必须有公开 URL 或人工后台核实。
- **重试**：失败尝试可能留下 `package_ready` 挡下一次；确认上次没提交成功后才可用 `MOONPUB_PUBLISH_IGNORE_LEDGER=1` 重试，并记录原因。

### 2026-12-17 本内容发布状态

| 平台 | 版本 | 状态 | 证据 |
|---|---|---|---|
| 公众号贴图 | 深色 5 图（22:37）/ Notion 6 图（23:31） | 已发表（审核中→已发表） | 后台「近期发表」截图/操作记录 |
| 小红书 | 深色 5 图（22:51）/ Notion 6 图（23:21） | 已发布两篇 | 各自 `publish-log/note-01.png`「发布成功」，台账 13 条 |
| B 站动态 | Notion 6 图（23:33） | 已发布 | 公开页 `bilibili.com/opus/1282834623158550528`，台账 `published` |
| 抖音 | Notion 6 图（23:37） | 已提交待审核 | `douyin-package/publish-log/05_verify_content.png`，台账 `package_ready` |
| 快手 | Notion 6 图（23:45，488 字描述） | 已提交待审核 | `kuaishou-package/publish-log/05_verify_content.png`，台账 `package_ready` |
| 视频号 | Notion 6 图图文（00:19，493 字描述） | 已发布 | 图文管理列表「图文 (4)」新帖确认 + 发表成功 toast「已发表」，台账 `published` |

---

## 五、更新与维护流程

1. **遇到平台新报错/限制**（例如「描述超过字数限制」「标题超长」）：立刻记下**原始提示 + 截图/日志 + 时间**，先修当次发布，再回来更新本文件对应行与「坑」。
2. **改三处才算改完**：
   - 本文件（规则、档位、变更记录）；
   - 对应 gate（`kuaishou-package` 描述上限、`xhs-package`、`douyin-package` 等）及测试；
   - 若影响命令行为，更新 `moonpub help <cmd>` / `docs/COMMANDS*.md`（按文档门禁要求）。
3. **证据时效**：标「实测」的条目若平台改版后超过一段时间未复测，下次发布前重跑 `--probe`/DRY RUN 确认；过期就降级为「待核实」。
4. **分平台细则**：小红书详见 [XHS_PUBLISH_ZH.md](XHS_PUBLISH_ZH.md)；命令用法以 `moonpub help <command>` 为准；内置能力元数据可跑 `moonpub --json capabilities`（目前仅覆盖部分目标，未覆盖的以本表为准并补代码）。
5. **本文件的边界**：只记录规则与合规，不替代各平台官方条款；平台规则变动时以平台最新公告为准。

---

## 六、变更记录

| 日期 | 变更 | 证据/触发 |
|---|---|---|
| 2026-12-17 | 初版建立：汇总公众号（图文/贴图）、小红书、抖音、快手、B 站、视频号的规格、合规红线、发布闸门与真实状态 | 本日全平台发布实战；快手 526→500 字被拒、抖音 20 字标题、小红书无音乐控件、公众号贴图快照闸等 |
| 2026-12-17 | 记录快手描述实际上限 500 字符（帮助文中 1000 为旧口径），源 caption 不可自带话题行 | 快手发布现场「描述超过字数限制」+ WebSearch 规则核对 |
| 2026-12-17 | 快手描述上限代码落地 500：`kuaishou-publish` 门禁 1000→500、`kuaishou-package` 文案阈值 2000→500、帮助与单测同步 | 用户确认修改；`cargo test --lib` 2464 passed + 关键契约测试全绿 |
| 2026-12-18 | 视频号图文真发打通并记录：标题 ≤22 字、描述 ≤1000 字；图文入口 `finderNewLifeCreate`；修复 `channels-publish` 图文路由、shadow DOM 按钮命中、相对素材路径、登录 cookie 兼容与渲染等待 | 视频号图文 00:19 真发成功（图文列表第 4 条 + 「已发表」toast），`cargo test --lib channels_publish` 34 passed |
| 2026-12-18 | 新增发布前置硬规则：正式发表前必须先在手机端预览并由用户确认，禁止跳过预览直接真发 | 用户要求「下次要先手机预览」 |
| 2026-12-22 | 补记 X（推特）浏览器车道：≤ 280 加权字符、≤ 4 图或恰好 1 视频不可混放、独立 profile `twitter-chrome-profile`、默认无头 / `--headed`、无离线包、`publish-all` 暂未接入；选择器为 2026-12 快照待真机 `--execute` 复测 | `moonpub help twitter-publish` 与 PR #513/#520/#535 源码口径对齐 |
| 2026-12-23 | 修正 X（推特）总控状态：`publish-all` 已通过 `--twitter-media` 配 `--twitter-text` / `--twitter-text-file` 接入同一 `twitter-publish` 浏览器车道（`package-all` 仍不含 X），取代 2026-12-22 行里「`publish-all` 暂未接入」的当前状态判断 | `moonpub help publish-all`、`src/publish_plan.rs`、`src/app_syndicate.rs` 与 README 口径对齐 |
| 2026-12-24 | 补记 YouTube 发布侧合规：`youtube upload --execute` 与 `publish-all --youtube-video ... --execute` 在读凭据 / 开浏览器之前重扫标题 / 非空描述 / 每个非空标签，命中 `copy_risk` `high-risk` 即拒（预演在 `warnings:` 段警告，`notice` 只警告）；补 §3.9 与总表 YouTube 行 | `src/youtube/plan.rs`、`src/youtube/cli.rs`、`src/app_syndicate.rs` 与新增测试 |
| 2026-12-25 | 补记小红书 Skill 上传合规：`xhs-skill-upload --execute` 在开 浏览器之前重扫 Skill 名称 / 简介 / 详细介绍，命中 `copy_risk` `high-risk` 即拒（预演警告并在 `--json` 写 `copy_risk_high[]`，`notice` 只警告）；补 §2.1 与 §3.3 | `src/xhs_skill.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记小红书写长文 AI 声明门禁：`xhs-longform --ai` 与 frontmatter `ai_generated: true`（`publish-all --xhs-longform` 同样读 frontmatter）在预演警告并写 `ai_generated=true`，`--execute` 在过台账与开浏览器之前硬拒（AI 拒绝优先于文案高危词拒绝），请人工 App 内发布并勾选 AI 声明；补 §2.1 与 §3.3 | `src/xhs_longform.rs`、`src/article.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记 AI 写作管线自动声明：`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai` 落盘前由命令强制写 frontmatter `ai_generated: true`（`article::mark_ai_generated`，已有 `false` 改回 `true`，无 frontmatter 就补一段），产物直接进 `xhs-longform` / `publish-all --xhs-longform` 的 AI 门禁；补 §2.1 与 §3.3 | `src/ai_workflow.rs`、`src/article.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记图文包 AI 声明继承：`xhs-package` 读 `--article` 的 frontmatter `ai_generated: true`（图文 / 卡片 / 视频包同一入口），不传 `--ai` 也写 `compliance.json.ai_generated=true` 与每篇 `checks.json.ai_declaration_required=true`；`package-all` 同一份继承并传给全平台包与 `manifest.json` 的 `inputs.ai_generated`；补 §2.1 与 §3.3 | `src/xhs_package.rs`、`src/package_all.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记抖音 / 快手 / B 站发布侧消费 AI 声明标记：`douyin-publish --execute`、`kuaishou-publish --execute` 与 `publish-all --bili-package --execute`（`bili images --execute`）读 `checks.json.ai_declaration_required=true` 后，在开浏览器 / 传图之前硬拒（预演与 `--probe` 仍可跑并多打印一行警告，AI 拒绝优先于文案高危词拒绝；快手 `--declare` 不豁免；旧包缺字段按 false），请人工发布并勾选平台 AI 声明；视频号包仍无该字段；补 §2.1 / §3.4 / §3.5 / §3.6 | `src/douyin_publish.rs`、`src/kuaishou_publish.rs`、`src/bili_package.rs`、`src/app_syndicate.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记小红书写长文站外导流守卫：`xhs-longform` 与 `publish-all --xhs-longform` 在标题 / 非空描述 / 每个话题 / 清洗后正文里重扫 `http(s)://`、`www.`、裸域名（共享 `bare_domains` 检测，识别 `站外域名（github.com）`）与二维码 / 微信 / 私聊 / 私信 / 电话 / 手机号 / `+86` 等词，预演照常 `passed=true` 并写 `diversion_hits[]`，`--execute` 在过台账与开浏览器之前硬拒（排在 AI 声明与文案高危词拒绝之后）；词表不含「公众号」主题词与地域隐私词，无 `--allow-terms` 豁免；补 §2.1 与 §3.3 | `src/xhs_longform.rs`、`src/help.rs`、`src/app_syndicate.rs` 与新增测试 |
| 2026-12-25 | 补记视频号包 AI 声明门禁：`channels-package` / `channels-image-post` 新增 `--ai`，写 `compliance.json.ai_declaration_required=true` 并在 README SOP / 人工复核清单补 AI 声明项；`package-all --ai` 与文章 frontmatter `ai_generated: true` 同源传给视频号包；`channels-publish` 计划带 `ai_declaration_required` 并对 AI 声明包在预演警告，`--execute` 在开浏览器之前硬拒（AI 拒绝排在文案高危词拒绝之前；旧包缺字段按 false）；补 §2.1 / §3.7 与总表视频号行 | `src/channels_package.rs`、`src/channels_image_post.rs`、`src/channels_publish.rs`、`src/package_all.rs`、`src/cli.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记抖音文章直发 AI 声明门禁：`douyin-article --execute` 与 `publish-all --douyin-article --execute` 读文章 frontmatter `ai_generated: true`，预演照常返回并警告、报告写 `ai_generated=true`，`--execute` 在开浏览器之前硬拒（AI 拒绝排在文案高危词拒绝之前），请人工在抖音创作中心发布并勾选平台 AI 声明；补 §2.1 / §3.4 与总表抖音行 | `src/douyin_article.rs`、`src/help.rs`、`src/app_syndicate.rs` 与新增测试 |
| 2026-12-25 | 补记公众号文章车道 AI 声明门禁：`push` / `publish --target wechat-draft` / `ship`（含 `publish-all` 公众号路径）直接读 frontmatter `ai_generated: true`，`[wechat] auto_publish` 生效（开关打开且账号非 personal）时在换 token / 生成封面之前硬拒（AI 拒绝排在文案高危词拒绝之前，`ship --ai` 不能自动群发）；只建草稿、cookie 会话推送与 `update-draft` 照常成功并追加提醒，提醒人工在公众号后台发表时勾选平台「AI 生成」内容声明；贴图车道（`wechat-image` / `publish-tupian`）没有文章输入、仍无 `--ai`；补 §2.1 / §3.1 与总表公众号行 | `src/push.rs`、`src/push_browser.rs`、`src/ship.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记 X（推特）与 YouTube 文章 AI 声明门禁：`twitter-publish` / `youtube upload`（含 `publish-all` 两条车道）从 `--article` 读 frontmatter `ai_generated: true`，预演在 `warnings:` / 报告里警告（X 报告另写 `ai_generated=true`），`--execute` 在过台账 / 读凭据 / 开浏览器之前硬拒（排在文案高危词拒绝之前）；`publish-all` 的 YouTube 车道由 `youtube_argv` 透传解析后的 `--article`；补 §2.1 / §3.8 / §3.9 与总表 X / YouTube 行 | `src/article.rs`、`src/twitter_publish.rs`、`src/youtube/plan.rs`、`src/youtube/cli.rs`、`src/app_syndicate.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记 B 站专栏长文消费 frontmatter AI 声明：`bili article` 读投稿源文件 frontmatter `ai_generated: true`（给了 `--article` 时同时读原文章），预演照常出计划并打印 AI 警告，`--execute`（含 `--draft-only`）在读凭据 / 存草稿之前硬拒（AI 拒绝排在文案高危词拒绝之前），请人工在 B 站创作中心发布并勾选平台 AI 声明；补 §2.1 / §3.6 与总表 B 站专栏行 | `src/bili/article.rs`、`src/bili/cli.rs`、`src/help.rs`、`tests/module_boundaries.rs` 与新增测试 |
| 2026-12-25 | 补记小红书 Skill 上传站外导流守卫：把 `xhs-longform` 的导流词表与 `word@origin` 口径抽成共享 `src/diversion.rs`；`xhs-skill-upload` 在名称 / 简介 / 详细介绍 / 场景标签里重扫导流词与裸域名，预演警告并写 `diversion_hits[]`，`--execute` 在开浏览器之前硬拒（排在文案高危词拒绝之后，无 `--allow-terms` 豁免）；补 §2.1 / §3.3 | `src/diversion.rs`、`src/xhs_longform.rs`、`src/xhs_skill.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 扩展站外导流守卫到抖音与 B 站文章直发：`douyin-article`（含 `publish-all --douyin-article`）重扫标题 / 摘要 / 正文 / 话题并写 `plan.diversion_hits`，`bili article` 重扫标题 / 正文；两者预演警告，`--execute`（B 站含 `--draft-only`）均在文案高危词闸之后、开浏览器 / 读凭据存草稿之前硬拒，顺序统一为 AI 声明 → 文案高危词 → 站外导流；补 §2.1 / §3.4 / §3.6 与总表抖音 / B 站专栏行 | `src/diversion.rs`、`src/douyin_article.rs`、`src/bili/article.rs`、`src/bili/cli.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 补记公众号贴图车道 AI 声明门禁：`wechat-image` 新增 `--ai`，草稿路径照常成功并警告、`--json` 写 `ai_declaration_required` 并落 `.draft.meta.json` 侧车，`--ai` + `--publish` 在换 token 前硬拒（AI 拒绝排在文案高危词之前）；`publish-tupian` 对同标题 AI 侧车在开浏览器前硬拒（`--force` 不豁免，AI 拒绝排在文案高危词之前）；补 §2.1 / §3.1 / §3.2 与总表公众号贴图行 | `src/wechat_image.rs`、`src/publish.rs`、`src/cli.rs`、`src/app.rs`、`src/help.rs` 与新增测试 |
| 2026-12-25 | 包发布侧补硬禁词实时重扫（小红书/视频号/抖音/快手不再只信打包时 `passed`/`overall_passed` 快照，防打包后改字加微信/外链；`allowed_terms` 从包内读取且过滤 `NOT_WAIVABLE`），抖音/快手/视频号包 `FORBIDDEN` 补「收款码」；`copy_risk` 新增 `induced-share-unlock` `high-risk` 规则（10 个交换条件词 + 6 个「转发[到][ ]N个群」数字规则，原 `induced-sharing` 保持 `notice`）；补抖音小站（Doubridge）参考与官方安装文档核实说明（§2.1 / §3.4） | `src/xhs.rs`、`src/channels_publish.rs`、`src/douyin_publish.rs`、`src/kuaishou_publish.rs`、`src/xhs_package.rs`、`src/channels_package.rs`、`src/douyin_package.rs`、`src/kuaishou_package.rs`、`src/copy_risk.rs` 与新增测试 |
| 2026-12-28 | 公众号发布路径接 AI 标识硬拦截：#690 逐平台闸门此前只在 `package-all` 回执呈现（公众号无离线包），现 `push` / `publish --target wechat-draft` / `ship`（含 `publish-all` 公众号路径与 cookie 推送）在生成封面 / 渲染 / 换 token / 开浏览器前硬拒 AI 生成/辅助未声明 `wechat`（旧 `ai_generated: true` 等价 generated，其他平台声明不替代，AI 拒绝排在文案高危词之前）；已声明只建草稿并警告、`auto_publish` 仍拒，纯人工不拦、未标记只提示；补 §2.1 / §3.1 与总表公众号行 | `src/push.rs`、`src/push_browser.rs`、`src/ship.rs`、`src/help.rs` 与新增测试 |
| 2026-12-28 | 存量适配器描述符与暂定定级：九个适配器（台账八平台加 Zola）补机器可读描述符 `docs/platform-adapters.json`（车道/形态/能力证据/限额档位/闸门顺序/认证方式/人工确认点，未核实写 unknown），按南向规范 L0-L3 依本表真发证据暂定定级（B 站动态 L3、公众号/小红书/抖音/快手/视频号 L2、X/YouTube/Zola L0），补 §一.1 速查；`SB-DESC` 离线校验进 CI，暂定级待真机复测、不得对外宣称 | `docs/PLATFORM_ADAPTER_REGISTRY_ZH.md`、`docs/platform-adapters.json`、`tests/platform_adapter_descriptor_contract.rs` |
| 2027-01-01 | 补记方向烘焙：重编码路径（`image_frame::transcode` 画框转码、上传前预压）先把 EXIF Orientation 按 JEITA CP-3451 八档烘进像素再落盘，竖拍图不再横躺（当天发布实测 0002.jpg 水杉林横躺即此因）；无标签输入输出与旧版逐字节一致（金哈希钉住）；补 §2.2 | `src/image_frame.rs` 与新增测试（八档角落像素断言）；PR #769 |
| 2027-01-01 | 补记文案词表：五平台包（bili / douyin / kuaishou / xhs 图文与视频）在禁词门禁前先过共享 `src/copy_wordlist.rs`（`GPS`→`未标注地点`，来自当天发布实测的人工临场改词），同源文案各平台只按词表分叉，替换命中记 `checks.json.copy_wordlist`；补 §2.1 | `src/copy_wordlist.rs`、`src/{bili,douyin,kuaishou,xhs}_package.rs` 与新增测试；PR #770 |
| 2027-01-01 | 补记上传前预压：长边 >2000px、字节 >4MB、或带 EXIF 方向标签任一触发即重编码 jpg（GIF 不预压），接进 `bili-package`（产物恒 `NN.jpg`、`checks.json.prepped_images`）、`bili images` 上传前（当天实测 6192×4128 原图直传被 413 拒，人手压到 2000px 后成功）、`channels-image-post`（`compliance.prepped_images`）；补 §2.2 / §3.6 / §3.7 | `src/image_frame.rs`、`src/bili_package.rs`、`src/bili/image_post.rs`、`src/channels_image_post.rs` 与新增测试；PR #771 |
| 2027-01-02 | 话题上限改硬门禁（2027-01-01 快手 4 话题被打回教训入代码）：新增共享判据 `src/tag_budget.rs`（`#tag` 与 `#tag#` 统一提取、去重、超限点名报错）；`kuaishou-package` / `kuaishou-publish`（上限 3，真机校准）、`douyin-package` / `douyin-publish`（上限 5）、`bili-package` / `bili images`（上限 10）均对「正文自带话题 + `--tags` 叠加」后的最终全文数话题，超限直接拒绝打包/出计划；补 §3.4 / §3.5 / §3.6 与总表快手行 | `src/tag_budget.rs`、`src/{kuaishou,douyin,bili}_package.rs`、`src/{kuaishou,douyin}_publish.rs`、`src/bili/image_post.rs`、`src/package_all.rs` 与新增测试 |
