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
> **最后更新**：2026-12-22（北京时间）
> **维护方式**：每次真发踩到新限制/平台改版，**当次就改这份文件 + 对应 gate + 补一条变更记录**；只改文档不改 gate 不算修完。

---

## 一、速查总表（2026-12-17 当前实现）

| 平台 | 形态 / 命令 | 图片 | 标题 | 正文 / 描述 | 真发方式 |
|---|---|---|---|---|---|
| 微信公众号 | 图文草稿 `push` | 正文 HTML 内嵌图 | ≤ 64 字（平台；超了编辑器截断） | 摘要 ≤ 120 UTF-16 单位（平台；emoji 算 2） | API 推草稿，后台人工发表 |
| 微信公众号 | 贴图 `wechat-image` → `test-yulan --tupian` → `publish-tupian` | **≤ 20 张**，jpg/jpeg/png，**首图=封面**，**不剥 EXIF**（实测/帮助） | 未查平台上限（标题用于精确匹配草稿） | 描述纯文本；实测 492 字可发，上限未核实 | `publish-tupian`（需扫码预览回执） |
| 小红书 | `xhs-package` → `xhs-publish --execute` | **≤ 18 张**（实测），建议 1080×1440 竖图 | ≤ 20 单位（待核实：非 ASCII 2 字节/ASCII 1 字节折算） | ≤ 1000 字（本仓保护阈值，非平台明文）；话题 6 个实测可发 | `--execute`（CDP 自动发布；台账日上限默认 2/24h） |
| 抖音 | `douyin-package` → `douyin-publish --execute --confirm-publish` | **≤ 30 张**，单张 ≤ 20MB；转 JPG 并剥 EXIF/GPS | **≤ 20 字**（平台编辑器报错：`title content supports only 20 characters`） | 492 字实测可发；官方上限未查到；话题 5 个实测均成真标签 | `--confirm-publish`（CDP 自动发布） |
| 快手 | `kuaishou-package` → `kuaishou-publish --execute --confirm-publish` | 本仓上限 18（待核实；第三方有 9 张说法）；转 JPG 并剥 EXIF/GPS | 20 字（待核实）；10 字实测可发 | **≤ 500 字符**（含换行/标点/emoji/话题；实测 526 被拒「描述超过字数限制」，488 通过）；话题 3 个实测可发（上限 1–4 待核实） | `--confirm-publish`（CDP 自动发布） |
| B 站 | 图文动态 `bili images --execute` | **≤ 9 张**（待核实：取自平台文档未压满测过）；jpg/jpeg/png/gif；剥 EXIF/GPS | 动态无独立标题，正文首句当钩子 | ≤ 2000 字（本仓保护阈值；超出平台回 `4100001`） | API 直发，公开页可验证 |
| B 站 | 专栏长文 `bili article --execute` | 正文配图 | ≤ 40 字（平台） | 正文可见字符 **200–20000**（平台）；发表后不可编辑 | 存草稿→提交审核 |
| 视频号 | `channels-image-post`（图文包） | **≤ 18 张**（PC 助手发表页提示「最多18张图片」；手机端可 20），比例 0.33–3.0，不支持 GIF | **≤ 22 字符**（实测：发表页标题框 placeholder「填写标题, 22个字符内」） | **≤ 1000 字符**（实测：发表页描述框「添加描述, 1000个字符内」） | 默认人工上传；`channels-publish --execute` 为显式 opt-in 自动流程（需校准，图片走图文发表页） |
| 视频号 | `channels-package`（视频包） | 视频 3 秒–8 小时、≤ 2GB、比例 0.33–3.0、无 GIF/HDR；H.265/低分辨率警告 | — | — | 默认人工上传；自动发布同上 |
| X（推特） | 浏览器发帖 `twitter-publish` | **≤ 4 张** jpg/jpeg/png/webp/gif，**或**恰好 1 个视频 mp4/mov/m4v/webm，不可混放 | 单条推文，无独立标题 | **≤ 280 加权字符**（CJK 记 2、拉丁记 1、URL 统一记 23） | 默认预演 / `--probe` 只读 / `--execute` 经 x.com 发帖框提交 |

> 不在本表的平台（如 YouTube）尚无离线图文包；X（推特）只有浏览器车道、没有离线包；不要凭印象补规则。

---

## 二、通用合规红线（所有平台适用）

### 2.1 内容硬门禁（package 阶段，失败即拦）

- **站外导流 / 联系方式**：外链、微信号、公众号名、二维码、手机号、邮箱、地址、经纬度/坐标、反查地址等，打在 `checks.json` 的 `forbidden_hits`。
- **不可豁免项**：隐私/联系方式类词永远不可通过 `--allow-terms` 放行；仅部分平台（如小红书、视频号）对普通外链类词有 `--allow-terms` 通道，最终以各包 `checks.json` 为准。
- **AI 声明**：`--ai` 会在清单中强制提醒声明（抖音/快手/视频号等按平台要求核对）。
- **日期/事实**：构建器不编造日期、地点、故事；遇日期只标 `dates_need_human_review`，人工核。

### 2.2 图片与媒体

- 除**微信公众号贴图**（`wechat-image` 明确不剥 EXIF）外，其余平台包/发布链路均会**剥 EXIF/GPS** 并记录 sha256。
- 图片上限按平台分别检查（见总表）；GIF 在视频号图文/视频均不支持；B 站动态支持 gif。
- 封面默认第一张；**抖音改封面会跳页卸载已填表单**（2026-12-17 实测），所以封面固定用首图。

### 2.3 发布安全闸

- 默认全是 **DRY RUN / 离线包 / 只读预检**：不带 `--execute` 不发请求、不上传。
- 写操作需显式授权：`--execute`；抖音/快手需再加 `--confirm-publish`；微信公众号贴图需扫码预览回执 + `publish-tupian`。
- **回执永不宣称 Published**：命令只报「已提交/待核验」；必须用平台公开页或人工确认，再 `moonpub mark-published <article.md> --platform <id> --url <url>`。
- **先手机预览，再真发**（2026-12-18 用户明确要求）：任何平台正式提交/发表前，必须先让用户在**手机端预览**成品（图片顺序、标题、描述排版、封面），用户确认后才执行 `--execute` 或点发表；不允许跳过手机预览直接真发。
- **统一发布台账**：`.moonpub/publish-ledger.json`（相对文章工作区）记录每篇每平台状态（`package_ready` / `published`）。`publish-all` 会跳过已发布/已就绪平台，防重复。`MOONPUB_PUBLISH_IGNORE_LEDGER=1` 只在明确要重试失败提交时用（如本次快手 526 被拒后重发），不可日常跳过。
- **登录 profile 隔离**：WeChat `~/.config/moonpub/chrome-profile`、小红书 `xhs-chrome-profile`、抖音 `douyin-chrome-profile`、快手 `kuaishou-chrome-profile`、X（推特） `twitter-chrome-profile`、B 站 `bili-session.json`。抖音要切第二个账号时用 `MOONPUB_DOUYIN_PROFILE_DIR` 指向独立目录（支持 `~/` 前缀），两个号登录态互不覆盖。账号风险由操作者承担；不导出 cookie、不走第三方中转。
- `--temporary-profile`：退出即删、不存 cookie、**不恢复登录态 → 每次重扫码**；日常固定发布用持久独立 profile。

---

## 三、分平台详细规则

### 3.1 微信公众号（图文草稿）

- **标题**：≤ 64 字（`capabilities` 标 `platform`，preflight 按 `chars()` 校验；微信本身会截断而非拒收）。
- **摘要**：≤ 120 UTF-16 单位（emoji 占 2）。
- **API 门槛**：`WECHAT_APPID` / `WECHAT_SECRET` + 后台 **IP 白名单**；未加白名单报 `40164`，错误信息带真实出口 IP，以微信返回为准（本机 curl 判断不可靠）。
- **登录态**：`wechat-health --json` 看 `status: ready`；cookie 过期时 `moonpub login`（headed 扫码）；残留 `SingletonLock` 指向已死进程可清锁后重试。
- **多账号登录态**：每个公众号/贴图号首次跑一次 `moonpub login --account <账号名>` 扫码，Chrome profile 与 session 分别落在 `~/.config/moonpub/accounts/<账号名>/chrome-profile` 与 `session.json`；之后该账号的 `test-yulan --tupian` / `publish-tupian` / `inspect-tupian` / `configure` / `wechat-health` / `step-test` 等命令都带同一个 `--account <账号名>` 即可切换，互不覆盖、不用重复扫码。不传 `--account` 沿用默认持久登录态；`--account` 与 `--temporary-profile` 互斥，账号名限字母数字中文 `-` `_`、≤64 字符。不知道账号名时用 `moonpub login --new-account`：在临时账号目录扫码，登录后从后台读取公众号名称并按名称落盘，输出里会给出后续要用的 `--account <名称>`（不能与 `--account` / `--temporary-profile` 同用）。`push` / `publish` 的 cookie 模式暂未接 `--account`，仍走默认登录态。
- **真发状态（2026-12-17）**：图文版未发（排版在微信里被剥离样式，已弃用）；改用贴图，见下。

### 3.2 微信公众号（贴图 `newspic`）

- **规格**：最多 20 张 jpg/jpeg/png，首图=封面；**EXIF 不剥离**（上传时保留，发布前需自行保证隐私）。标题/文字纯文本。
- **真发链路**（2026-12-17 实测两篇）：
  1. `wechat-image <图...> --title <标题> --text <描述> --to <wxid>` 建草稿（默认只建草稿+尝试手机预览）。
  2. 账号无手机预览接口权限时返回 `48001`（**草稿已在预览前落库**，不用重发）。
  3. `test-yulan --tupian --title <标题> --to <wxid> [--account <账号名>]` 生成二维码 PNG（默认 `tupian-preview-qrcode.png`）和回执 `.moonpub/newspic-preview.json`（带 `--account` 时为 `.moonpub/accounts/<账号名>/newspic-preview.json`）；**需本人手机扫码**。
  4. `publish-tupian --title <标题> [--account <账号名>]`：只做校验与发表——校验回执与当前草稿快照一致后直接点发表，不重跑设置（赞赏/留言/合集/创作来源/广告已在第 3 步保存）；`--force` 才先补齐设置再发。**默认无头（headless）运行**，不弹浏览器窗口；没有可复用登录态时快速失败并提示 `moonpub login`，要观察过程或现场扫码才加 `--headed`（`inspect-tupian` 同样默认无头 + `--headed` 逃生门）。第 3 步 `test-yulan --tupian` 仍必须有头：编辑器在 headless 下不弹预览二维码（实测）。
- **坑（已踩）**：
  - 预览后若在后台手动改了草稿（包括赞赏/合集等设置），草稿快照会变，旧回执立即作废 → 重跑 `test-yulan --tupian` 生成新回执，**不要 `--force`**。`publish-tupian` 默认不再重设/保存设置（`--force` 除外），不会自己作废回执。
  - 同名草稿可能多份；用不同标题区分（本次旧版带逗号、新版无逗号）。
  - `publish-tupian` 24 小时内默认拒绝重复发表同草稿（除非 `--force`）；贴图预览回执与 24h 重复发表回执按账号隔离在 `<articles>/.moonpub/accounts/<账号名>/newspic-preview.json` 与 `newspic-published.json`，同一篇草稿发多个账号时各自预览、各自发表，互不覆盖也不误拦；默认账号（不传 `--account`）仍在 `<articles>/.moonpub/` 旧路径。
  - 贴图不占公众号每日群发次数（客服/实测：22:37、23:31 同日两篇均发出）。
  - 后台「近期发表」刚发出显示「审核中」，随后转「已发表」。
- **真发状态（2026-12-17）**：两篇均已发表——22:37 深色 5 图版、23:31 Notion 6 图版。
- **真发状态（2026-12-22）**：「AI 写代码太快之后，数学证明突然值钱了」9 图贴图（合集「隐于流光」）11:46 提交发表，后台显示审核中。

### 3.3 小红书

- **图文包**：`xhs_package.py`（本地脚本）或 `xhs-package`。单篇 ≤ 18 图（实测 18 张全上传成功），建议 1080×1440 竖图（`--fit keep` 不裁不补）；转 JPG、剥 EXIF/GPS、`publish_action: none`。
- **标题**：≤ 20 单位（非 ASCII 记 2、ASCII 记 1 后折半；**平台是否真按此截断未核对**）。
- **正文**：≤ 1000 字（**本仓保护阈值**，不是平台明文）；话题 6 个实测可发。
- **日上限**：滚动 24 小时默认 **2 篇**（防高频风控）；`MOONPUB_XHS_DAILY_CAP=N` 可调高（本次发到 4）。下限硬卡 1。
- **登录/发布**：`xhs-publish <pkg> --note note-01 [--execute] [--headed]`；cookie 存 `~/.config/moonpub/xhs-session.json`；登录恢复超时用 `MOONPUB_XHS_RESTORE_WAIT_SECS=60 MOONPUB_LOGIN_TIMEOUT_SECS=90 --headed` 扫码，**别删 cookie**。
- **音乐**：**网页版图文发布页没有音乐控件**（2026-12-17 用真实 DOM dump 确认：中文「音乐/配乐/添加音乐」0 命中，英文仅 base64 CSS 噪声；内容设置 12 项 + 工具栏 3 项均无音乐）。发布链路未加音乐。手机 App 端是否支持需本人确认。
- **真发状态（2026-12-17）**：两篇已发——22:51 深色 5 图版、23:21 Notion 6 图版（`xhs-publish-ledger.json` 11→13 条，截图各自包内 `publish-log/note-01.png`「发布成功」）。

### 3.4 抖音

- **图文包**：`douyin-package <assets-dir> --out <dir> --title ... --caption-file ... --tags ... [--music 关键词]`。≤ 30 张、单张 ≤ 20MB；转 JPG 剥 EXIF/GPS；`publish_action: none`。
- **标题**：≤ 20 字（平台编辑器提示；超限在打包阶段就拒）。
- **话题**：正文里的 `#tag` 通过输入法逐个重打并由页面建议确认成真标签（本次 5 个全部成功）。
- **音乐**：取 `MOONPUB_DOUYIN_MUSIC` 或包 `manifest.music`；搜不到时退到默认/热门列表第一首；都没有才留空。本次传 `--music 轻音乐`，选中「轻音乐」。
- **热点**：不再写死搜索词；`MOONPUB_DOUYIN_HOT_TOPIC` 可指定单个词，否则从标题/话题/正文派生最多 3 个候选词，优先匹配当前可见的平台热榜（话题 / ASCII 词 / 4 字以上公共子串），全不匹配时清空输入并收起，打印试过的候选。2026-12-16 真机热点库无匹配留空是旧记录；改为自动匹配后尚未真机复测。
- **合集**：自动选单个；账号无合集保持默认。**声明**：`个人观点或见解` 已选。**封面**：保持默认首图（改封面页会卸载表单）。
- **正式发布**：`douyin-publish <pkg> --execute --confirm-publish --article <md>`；`--probe` 只读诊断。登录 profile `~/.config/moonpub/douyin-chrome-profile`（第二个抖音号用 `MOONPUB_DOUYIN_PROFILE_DIR` 指向独立目录，支持 `~/` 前缀，如 `~/.config/moonpub/douyin-chrome-profile-2`）；浏览器默认无头运行，首次扫码或观察加 `--headed`，无头缺登录态会快速失败并提示加 `--headed`。
- **证据**：官方 C 端无发布 API；走网页创作中心自动化，账号风险自担。
- **真发状态（2026-12-17 23:37）**：已提交，内容管理页可见「零基础真能学会编程吗」**审核中**（截图 `douyin-package/publish-log/05_verify_content.png`）；台账 `package_ready`，待过审后复核再 `mark-published`。
- **真发状态（2026-12-22）**：第二个抖音账号（作品数 2347 的账号）补发《AI 写代码太快之后，数学证明突然值钱了》：`douyin-article` 长图文审核中（配乐《安静思考 钢琴曲》），9 图图文 `douyin-publish` 审核中（`MOONPUB_DOUYIN_MUSIC="专注 思考 钢琴曲"` 选中「安静思考 钢琴曲」，作品数 2347→2348，截图 `<pkg>/publish-log/05_verify_content.png`）。切号做法：把 `~/.config/moonpub/douyin-chrome-profile` 改名备份为 `douyin-chrome-profile.account1`（保留第一个号登录态），再 `--headed` 重新扫码登录第二个号。环境变量 `MOONPUB_DOUYIN_PROFILE_DIR`（支持 `~/` 前缀）可用两个独立目录并存两个账号，不必再改名切换。

### 3.5 快手

- **图文包**：`kuaishou-package <assets-dir> --out <dir> --title ... --caption-file ... --tags ...`；本仓上限 18 图（待核实；第三方有 9 张说法）；转 JPG 剥 EXIF/GPS；`publish_action: none`。
- **描述上限**：**≤ 500 字符（含换行、标点、emoji、话题）**。2026-12-17 实测 526 字符点发布被弹「操作提示：描述超过字数限制」；删掉重复话题行后 488 字符提交成功。
  - **重要坑**：`kuaishou-package` 会把「标题行 + caption + `--tags` 追加话题」拼进 `caption.txt`。若 `--caption-file` 源文本自带 `#话题` 行，会和 `--tags` 重复追加导致超 500。**源 caption 不要自带话题行**。
  - 代码门禁已同步：`kuaishou-publish` 描述上限常量 1000 → 500，`kuaishou-package` 文案检查阈值 2000 → 500，帮助文案与单测一并更新（2026-12-17，2464 lib tests 全绿）。
- **话题**：最多 4 个（本次 3 个）。**标题**：20 字（待核实；本次 10 字通过）。
- **设置（实测 2026-12-17；2026-12-20 起不传时默认启用）**：音乐按 `auto` 处理（不传 `--music` 也会按内容取词），第 1 个词「AI编程」搜到并添加；热点按 `auto` 处理（不传 `--hotspot` 也会按内容最多试 3 个词并优先匹配当前热榜），搜「AI编程」命中「老铁最AI」关联；`none` / `off` 显式关闭对应设置；声明 `--declare "个人观点"` → 页面选中「个人观点，仅供参考」。
- **正式发布**：`kuaishou-publish <pkg> --execute --confirm-publish --article <md>`；登录 profile `~/.config/moonpub/kuaishou-chrome-profile`；浏览器默认无头运行，首次扫码或观察加 `--headed`，无头缺登录态会快速失败并提示加 `--headed`。
- **真发状态（2026-12-17 23:45）**：作品管理共 1 个作品「零基础真能学会编程吗」**审核中**（截图 `kuaishou-package/publish-log/05_verify_content.png`）；台账 `package_ready`，待过审后复核再 `mark-published`。
- **真发状态（2026-12-22）**：《AI 写代码太快之后，数学证明突然值钱了》9 图图文审核中（`--music "治愈 钢琴曲"` 选中「治愈钢琴曲（纯音乐）」00:39，与抖音《安静思考 钢琴曲》不同；热点「老铁最AI」；作者声明「个人观点，仅供参考」；作品管理「待发布」共 1 个作品，截图 `<pkg>/publish-log/05_verify_content.png`）；登录态过期后 `--headed --execute` 重新扫码即可。

### 3.6 B 站

- **图文动态**：`bili images --text <文案> --image <图>... [--article <md>] [--execute]`。最多 **9 张**（平台文档口径，未压满实测）；jpg/jpeg/png/gif；上传前剥 EXIF/GPS；正文本仓保护 ≤ 2000 字（超出平台回 `4100001`）。默认 DRY RUN，媒体/文案列表会先打印。
- **专栏长文**：`bili article --title ... --file <md> [--category <name-or-id>] [--cover <image>] [--draft-only] [--execute]`。标题 ≤ 40 字、正文可见字符 200–20000；先存草稿再提交审核；**发表后不可编辑**，先看 DRY RUN。正文渲染支持 `##`/`###` 标题、`>` 引用、`:::intro`/`:::callout`/`:::pull-quote` → blockquote、`:::key-points` → 「划重点」+ 列表、`:::compact-links` 与以 `-` 开头的无序列表、围栏代码块、行内代码、`**加粗**`、`<url>` 自动链接与 `---` 分隔线；`:::` 围栏行不进入正文，本地图片行整行跳过（本命令不上传图片），预演打印 `images skipped: N`。封面用 `--cover <image>`：先 `POST /x/dynamic/feed/draw/upload_bfs`（`biz=article`）取 `data.image_url`，再同时写进 `banner_url`（头图）与 `image_urls` / `origin_image_urls`（单图卡封面），并把 `tid` 置为 `4`（自定义单图卡）；支持 jpg/jpeg/png/gif、≥640×360、≤8MB；不传时发 `tid=5` 由平台生成默认 banner，**不是真正封面**。字段口径以创作中心编辑器 JS `getDraftPostData` 为准：`tid` 是卡片模板（3=三图卡、4=自定义单图卡、5=默认单图）**不是分类**，分类走独立的 `category` 字段；只有 `banner_url` 而缺 `image_urls` / `origin_image_urls` 时，线上卡片（`opus.article.cover`）仍显示默认 banner（2026-12-22 实测 cvid 54504234 过审后 `template_id:5`、`image_urls` 为默认占位图）。已发表专栏不可在线编辑：删稿用 `POST https://member.bilibili.com/x/web/article/delete`（表单 `aid=<cvid>` + `csrf`，破坏性操作需用户确认）后再重投；B 站每日发文上限 5 篇。
- **凭据**：`BILI_COOKIE` 或 `~/.config/moonpub/bili-session.json`（`bili login` 扫码，mode 600）。公开读不读 cookie；`whoami` 脱敏显示 mid。
- **证据**：官方开放平台提交接口要企业资质；本项目走网页端点，账号风险自担。图文动态接口 `POST /x/dynamic/feed/create/dyn`（`src/bili/image_post.rs`）无音乐字段，本仓 B 站图文链路不添加音乐（音乐只用于视频投稿）。
- **真发状态（2026-12-17 23:33）**：动态已发并公开可见 `https://t.bilibili.com/1282834623158550528`（公开页 `https://www.bilibili.com/opus/1282834623158550528` 核实文案+6 图+标签），台账 `published`。
- **真发状态（2026-12-22）**：「AI 写代码太快之后，数学证明突然值钱了」首版专栏（`cvid 54503595`，草稿 aid 383340）已过审上线但未带 `--cover`，`viewinfo.banner_url` 为空、`image_urls` 只有平台默认 banner（1071×315），线上**没有真正封面**；经用户确认后删稿重投：`POST https://member.bilibili.com/x/web/article/delete` 返回 `{"code":0}`，旧 cvid 在 `article/list` 消失、`viewinfo` 变 `-404`；带 `--cover` 重投得 `cvid 54504234`（草稿 aid 383342）并过审（`state 0`），但用户反馈仍看不到封面——读回 `template_id:5`、`image_urls` 与 `opus.article.cover` 仍是平台默认 banner（旧代码把 `tid` 写成分类 26 且缺 `image_urls` / `origin_image_urls`，只写 `banner_url` 仅更新头图）；修复 `src/bili/article.rs`（有封面发 `tid=4` + `image_urls`/`origin_image_urls`/`banner_url`，无封面发 `tid=5`）并在真实测试草稿 aid 383347 的 `draft/view` 读回 `template_id:4`、`image_urls` 为封面 URL 后，再次删除 `cvid 54504234`（delete 返回 `{"code":0}`、`viewinfo` `-404`）并重投成功：新 `cvid 54504823`、草稿 aid 383348、分类科技 26、可见字数 4384、6 张本地图片跳过，提交时 `state -2` 审核中，随后过审 `state 0` 上线：`https://www.bilibili.com/read/cv54504823`（公开页重定向 `https://www.bilibili.com/opus/1284565297411391506`，无头浏览器截图复核首屏已显示自定义封面），`article/list` 读回 `template_id:4`，`viewinfo` 的 `banner_url` / `image_urls` / `origin_image_urls` 均为 `https://i0.hdslb.com/bfs/new_dyn/2c16ac483e15ba84de21677da66cf404408226866.png`（CDN 200、`image/png`、50759 字节与本地封面一致，900×500），台账已改 `published`；B 站每日发文上限 5 篇，今日已提交 3 篇（草稿 383340/383342/383348）；此前 9 图动态 `https://t.bilibili.com/1284348281290227747`。

### 3.7 视频号

- **图文包**：`channels-image-post`；≤ 18 张（PC 助手发表页提示「最多18张图片」，手机端可 20），比例 0.33–3.0，不支持 GIF；单张 ≤ 20MB。发表页实测：标题框 `填写标题, 22个字符内`（≤ 22 字符）、描述框 `添加描述, 1000个字符内`（≤ 1000 字符）。`publish_action: manual`。
- **视频包**：`channels-package`；ffprobe 真检：3 秒–8 小时、≤ 2GB、比例 0.33–3.0、无 GIF/HDR；H.265/低分辨率 warning。
- **发布能力**：`channels-doctor` 只读诊断；`channels-package`/`channels-image-post` 离线包；`channels-publish --probe` 只读 DOM 探测；`channels-publish <pkg> --execute` 为显式 opt-in 自动流程（先校准，选择器未校准或未登录拒绝；发表按钮安全闸拒绝草稿/保存类文案）。官方无写 API，走网页自动化风险涉及整个微信号。
- **图文真发链路（2026-12-18 实测）**：
  1. 图文与视频是两套路由：图文入口是 `https://channels.weixin.qq.com/platform/post/finderNewLifeCreate`（也可从「图文管理 → 发表图文」进入）；默认 `/platform/post/create` 是视频表单，图片上传框为 0。
  2. 登录：视频号助手扫码后，必须用与 MoonPub 相同的 Chrome 启动参数（`--password-store=basic --use-mock-keychain`）落盘 cookie，否则 chromiumoxide 起浏览器时解不开 Keychain 加密的 cookie、会话丢失。
  3. 页面是 Wujie 微前端 + open shadow root：表单/按钮在 shadow DOM 里，`document.evaluate` 对 shadow root 会抛 `NotSupportedError`，按钮/文案命中要走穿透 shadow root 的遍历；页面壳菜单与表单异步渲染，探测前要等 7 秒左右，不能只看 2.5 秒。
  4. 图片素材必须是**绝对路径**（`DOM.setFileInputFiles` 由浏览器进程解析，相对路径会静默忽略）；上传 6 张后等约 4 秒缩略图落位再填标题/描述，最后点 `button` 文案精确等于「发表」（不要误点页头标题「发表动态」）。
  5. 成功标志：页面出现 toast「已发表」；图文列表「图文 (4)」出现新帖即视为已发布。`--article` 会写统一台账 `published`。
- **音乐**：网页图文发表页有「选择背景音乐」设置行（2026-12-21 由内容微前端 JS 取证：`finderNewLifeCreate` 的 `PostFinderNewLife` 传 `uiController.bgm.visible=true`，`PostWithBgm` 提供搜索框「搜索歌名/歌手/歌词/情绪」与推荐列表；普通视频表单 `bgm.visible=false`），接口 `/post/get_bgm_list`、`/post/get_bgm_category_list`。本仓：`channels-image-post --music <关键词|auto|none>` 写入 `compliance.json.music`，`channels-publish <pkg> --execute --music ...`（优先级 CLI > `MOONPUB_CHANNELS_MUSIC` > 包内）穿透 shadow DOM 打开该行、搜索并 CDP 可信点击第一个结果，`auto` 取推荐第一首；任何一步失败只写 `report.music` 软失败说明，不阻断填表与发表。当前真机登录态 `needs_login`，此音乐步骤尚未登录复测，首次实发前先用 `channels-doctor --headed` 扫码并留意 `report.music`。小红书网页图文无音乐控件、B 站图文动态 API 无音乐字段（音乐仅在视频投稿）、X 图文无音乐；已发内容无法补加。
- **真发状态**：**已发布**（2026-12-18 00:19，Notion 风 6 图 + 493 字描述 + 短标题「零基础，真能学会编程吗？」，账号「寻月隐」；图文列表确认，台账 `published`）。

### 3.8 X（推特）

- **发帖车道**：`twitter-publish <article.md> [--probe | --execute] [--headed] [--article <md>]`；只有浏览器车道，没有 API 车道，也没有离线包。
- **内容规格（待核实：未真机 `--execute` 复测）**：1 条推文 ≤ 280 加权字符（CJK 记 2、拉丁记 1、URL 统一记 23）；最多 4 张图（jpg/jpeg/png/webp/gif）**或**恰好 1 个视频（mp4/mov/m4v/webm），两者不可混放。
- **登录与 profile**：独立 Chrome profile `~/.config/moonpub/twitter-chrome-profile`；浏览器默认无头，首次登录或观察加 `--headed`（程序不代解验证码 / 2FA）。
- **安全闸**：默认预演；`--probe` 只读探测并输出到 `MOONPUB_TWITTER_PROBE_DIR`（默认 `/tmp/moonpub-twitter-probe`）；`--execute` 才真正提交；只有服务端 `CreateTweet` 响应带回 tweet id 且回读一致才记 `Published`，否则记 `package_ready`。
- **选择器状态**：按 2026-12 的 x.com DOM 快照对齐，尚未真机 `--execute` 复测——首次运行先跑 `--probe`；x.com 改版后可能失效。
- **台账与总控**：`--article <md>` 写入统一发布台账（平台 id `twitter`）；`publish-all` 暂未接入 twitter 输入。
- **真发状态**：尚未真机发布；首次运行前先手机端确认文案/媒体，再 `--probe`、再 `--execute`。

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
