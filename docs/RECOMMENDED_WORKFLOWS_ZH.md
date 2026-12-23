# MoonPub 推荐工作流

这份文档只回答一个问题：

**如果我是第一次使用 MoonPub，我现在应该走哪条路径？**

不要先从全部命令开始看。现在更推荐的做法是：如果你在 Obsidian 里工作，先打开 `MoonPub 首页工作台`，再根据你的内容来源，选择下面三条主路径之一。

如果你现在要的不是“完整工作流说明”，而是“第一次到底先点哪里、先跑什么最不容易迷路”，先看 [FIRST_RUN_WALKTHROUGH_ZH.md](FIRST_RUN_WALKTHROUGH_ZH.md)。

MoonPub 的工作流主线可以先理解成一句话：

**素材先进本地 Markdown，草稿先由你确认，微信发布最后再推进。**

这也是为什么飞书和照片默认都停在 `--draft --preview`，而不是直接 push。这样用户能保留原始素材、看见草稿路径、反复修改和补图，最后再显式进入微信草稿。

如果你已经有草稿，但不确定它是否值得推进到公众号，先跑：

```bash
moonpub wechat-checklist
```

它不会读取文章、调用 AI、打开 Chrome 或触达微信，只给你一份发布前内容复盘清单：账号定位、选题稳定、标题入口、完读体验和运营红线。

## 先判断你属于哪类用户

### 路径 A：你已经有一篇 Markdown 文章

适合你，如果你：

- 平时就在 Obsidian / Markdown 里写文章
- 已经有完整草稿
- 主要想把文章排版后发到公众号

### 路径 B：你是从飞书秒记 / 语音记录开始

适合你，如果你：

- 内容还不是文章，而是一段转写
- 想先把素材整理成草稿
- 想先确认内容，再推进到公众号

### 路径 C：你是从生活照片开始

适合你，如果你：

- 手机里已经有一组想保留下来的照片
- 想先把照片整理成草稿，而不是直接丢到相册深处
- 想先确认记录方式，再决定是否继续推进到公众号

### 路径 D：你有一篇写好的文章，想同时到几个平台

适合你，如果你：

- 文章已经写完，不想为每个平台重做一遍图
- 接受「一条命令一个平台」，但要求每条都短、可复制
- 愿意只在最后一步（发布前）做一次人工确认

---

## 路径 A：已有文章 → 本地预览 → 微信草稿

这是当前最基础、最稳定、最容易理解的主路径。

### 第 1 步：创建或准备文章

```bash
moonpub new "我的第一篇文章"
```

或者直接使用你现有的 Markdown 文件。

### 第 2 步：先做本地渲染和预览

```bash
moonpub render Articles/drafts/我的第一篇文章.md
moonpub preview Articles/drafts/我的第一篇文章.md
```

这一步只处理本地文件，不需要微信凭证。

你要确认的是：

- 标题、摘要、段落是否正常
- 排版主题是否合适
- 图片、引用、代码块是否正常

### 第 3 步：如果需要，生成封面

```bash
moonpub cover Articles/drafts/我的第一篇文章.md --style literary --screenshot
```

### 第 4 步：推到微信公众号草稿

```bash
moonpub push Articles/drafts/我的第一篇文章.md --render
```

前提：

- 已配置 `WECHAT_APPID`
- 已配置 `WECHAT_SECRET`
- 当前机器 IP 已加入微信白名单

### 第 5 步：后台辅助配置并预览发送

```bash
moonpub configure
```

它会尝试完成：

- 原创
- 赞赏
- 留言
- 创作来源
- 预览发送到手机

### 第 6 步：微信后台人工确认并发布

MoonPub 的产品边界始终是：

- 帮你把内容推进到“可发布状态”
- 不代替你做最终发表确认

---

## 路径 B：飞书秒记 → 草稿 → 预览 → 微信草稿

这是当前最值得继续主推的第二条主路径。

它不是“直接发”，而是：

**先把素材整理成草稿，再由你确认是否继续。**

### 推荐默认模式：保守路径

```bash
moonpub --articles "<Obsidian 路径>" intake feishu --latest --draft --preview
```

或者：

```bash
moonpub --articles "<Obsidian 路径>" intake feishu --minute-token <token> --draft --preview
```

这条路径会做 4 件事：

1. 把飞书秒记导入 `Inbox/Feishu/`
2. 生成可继续编辑的文章草稿
3. 渲染本地 HTML
4. 停下来等你确认

### 你接下来怎么做

草稿生成成功后，优先看这 3 个后续动作：

- `edit_path`：继续改稿、补图、去 AI 味
- `preview_command`：继续检查本地排版
- `push_command`：确认后再推微信草稿

推荐顺序是：

1. 先改稿
2. 再看本地预览
3. 最后推微信草稿

### 快速模式：你明确知道自己要直接推进

```bash
moonpub --articles "<Obsidian 路径>" intake feishu --latest --draft --push
```

只有在这几种情况下才建议用：

- 你已经很熟悉这条链路
- 你确认这次内容不需要多轮修改
- 你愿意直接进入微信草稿后再检查

### 飞书路径进入微信草稿后

后半段就和普通文章完全一样：

```bash
moonpub configure
```

然后：

- 手机预览
- 后台人工确认
- 发布

---

## 路径 C：照片素材 → 草稿 → 预览 → 微信草稿

这条路径和飞书一样，也属于：

**先把素材整理成草稿，再由你确认是否继续。**

### 推荐默认模式：保守路径

```bash
moonpub --articles "<Obsidian 路径>" intake photos photos/day1 --draft --preview
```

或者：

```bash
moonpub --articles "<Obsidian 路径>" intake photos photos/day1 photos/day2 --draft --preview
```

如果你确实需要从照片本身提取可见信息，而不只是整理文件元数据，可在明确确认外发范围后使用：

```bash
moonpub --articles "<Obsidian 路径>" intake photos photos/day1 --analyze-images --draft --preview
```

`--analyze-images` 只支持 OpenAI，最多上传 5 张 jpg/jpeg/png/webp 图片，单张 8 MiB、合计 20 MiB。结果只作为“需人工核对”的 Inbox 辅助信息，不会自动推进微信草稿。

这条路径会做 4 件事：

1. 把一组真实照片归档到 `Inbox/Photos/`
2. 生成可继续编辑的文章草稿
3. 渲染本地 HTML
4. 停下来等你确认

### 你接下来怎么做

照片草稿生成成功后，推荐顺序和飞书类似：

1. 先看草稿是不是忠实记录了这组照片
2. 再看本地预览
3. 最后再决定是否推微信草稿

### 什么时候适合走这条路径

典型场景：

- 跑步、散步或旅行后拍的一组照片
- 想把“这一天发生了什么”先留成草稿
- 不想让照片最后只停在相册里

---

## 什么时候用哪条路径

### 用路径 A，如果你已经有完整文章

典型场景：

- 你在 Obsidian 里写好了文章
- 你在本地已经整理好了结构
- 你主要关心排版和发布

### 用路径 B，如果你现在只有素材

典型场景：

- 跑步后的语音感想
- 飞书妙记转写
- 临时记录的思考
- 会议/散步/读书碎片

### 用路径 C，如果你现在主要想整理照片

典型场景：

- 手机里一组同一天的生活照片
- 想先按真实信息把照片沉淀成草稿
- 后续再慢慢补充当时的感受和上下文

---

## 路径 D：一篇文章 → 公众号 / 小红书 / B 站

这条路径的目标只有一个：**输入是同一篇文章，每个平台各一条命令，中间不出现手工排版**。
它和 A/B/C 的区别不在渲染，而在「图从哪来」——路径 D 的图是文章自己的文字排出来的，
不需要拍照、不需要设计工具、不需要调 API 生图。

```bash
# 0）先把文章本身准备好（和路径 A 一样）
moonpub render article.md

# 1）公众号：一条命令到手机预览
moonpub ship article.md --style literary

# 2）竖版卡片：文章 -> <slug>.cards/NN.png（1080×1440，01 是封面）
moonpub cards article.md --png

# 3）小红书：卡片目录当图源，产出合规包（本地，不登录不上传）
moonpub xhs-package <dir> --cards <slug>.cards --out <pkg> --article article.md --tags '写作|工具'

# 4）小红书：真发（默认只预检，加 --execute 才发）
moonpub xhs-publish <pkg> --note note-01 --execute --headed

# 5）B 站图文动态：复用同一批卡片（默认 dry-run，--execute 才真发）
moonpub bili images --text "<正文>" --image <slug>.cards/01.png --image <slug>.cards/02.png --execute
```

一份素材一次出五个平台的离线包（小红书 / 抖音 / 快手 / 视频号图文 / B 站图文动态），不用分别准备输入：

```bash
moonpub package-all article.md --out <pkg> --tags '写作|工具'   # 默认读 <slug>.cards 与 <slug>.publish-copy.md；显式参数优先、不代写
moonpub publish-all article.md --platforms xhs,douyin,kuaishou,wechat-channels,bili \
  --material <pkg>   # package-all 的 next_step 就是这条预演命令：离线包由 manifest 自动推导（不加 --execute 不发布）
```

- `package-all` 只出离线包（不登录/不上传/不发布），写 `<pkg>/manifest.json`（`package-all/v1`）；
  默认发布文案的标签含「公众号运营」时小红书会按禁词报错，加 `--allow-terms 公众号` 或 `--tags` 改标签重跑。
- B 站包只收 jpg/jpeg/png/gif（1..=9 张），正文超过 2000 字或命中禁词会让该包 `checks.json` 的 `passed` 为 false 并列进 `not_passed_platforms`；发布文案缺失时正文是占位符（`text_is_placeholder`），日期与 AI 声明只标记人工核实。
- 快手默认停在人工点发布前：`publish-all --execute` 会调用 `kuaishou-publish` 填表，加 `--kuaishou-confirm-publish` 才在同一条命令里点发布（选择器来自第三方开源实现，首次先 `kuaishou-publish --probe`），发布后用 `moonpub mark-published article.md --platform kuaishou --url <链接>` 记台账。
- B 站图文动态由 `--bili-package <pkg>/bili` 发出（内部读 `text.txt` 与 `assets/` 后调 `bili images --text ... --image ... --execute`），回执只到 `PackageReady`；核实后用 `moonpub mark-published article.md --platform bili --url <链接>` 记台账。也可以直接复用同一批卡片（见上面第 5 步）。
- X（推特）没有离线包、未纳入 `package-all`；`publish-all` 可通过 `--twitter-media <文件>...` 配 `--twitter-text` / `--twitter-text-file` 接入同一 `twitter-publish` 浏览器车道，也可直接用 `moonpub twitter-publish <图片或视频...> --text "<文案>" --article article.md`（默认预演；`--probe` 只读探测；`--execute` 真发，首次登录加 `--headed`；成功核实后用 `moonpub mark-published article.md --platform twitter --url <链接>` 记台账）。

同一篇文章跨平台跑多了，「哪个平台发过没有」交给统一台账，不用再靠记忆：

```bash
moonpub publish-status article.md            # 只读矩阵：每平台 published / package_ready / not_published
moonpub publish-all article.md --explain     # 只打印计划：逐平台动作 + 稳定规则码 + 原因（publish-plan/v1），零副作用
moonpub publish-all article.md               # 默认只出计划（跳过已发布与待人工 核实）
moonpub publish-all article.md --execute     # 按计划真跑；已发布的平台直接拦下
```

- `publish-all --execute` 里抖音和快手默认 只填表停在发布前；分别加 `--douyin-confirm-publish` / `--kuaishou-confirm-publish` 才会在同一条命令里点发布（快手图文链路已于 2026-12-16 真机校准；视频链路选择器仍来自第三方开源实现，首次先 `kuaishou-publish --probe`）。
- 已发布（`Execution::Published`）的平台再跑对应命令会被拦下，提示里带台账路径；确需重发设 `MOONPUB_PUBLISH_IGNORE_LEDGER=1`。
- 跨平台发布要同步：同一条内容的各目标平台一起推进到同一终态，不能只发一部分平台就收工；收工前用 `moonpub publish-status article.md` 对账，未发布的平台补齐（视频号扫码登录、YouTube 上传、公众号后台发表等）或明确写出卡点与下一步；已发布但未入统一台账的（公众号贴图、小红书图文等）用 `moonpub mark-published` 补记，避免状态矩阵失真。
- 公众号发表后、B 站提交核实后，用 `moonpub mark-published article.md --platform wechat --url <链接>` 补记（其它平台只写台账，不搬目录）。
- 台账文件在 `<articles>/.moonpub/publish-ledger.json`，`publish-status --json` 输出 `publish-status/v1`，`publish-all --json` 输出 `publish-all/v1`，`publish-all --explain --json` 输出 `publish-plan/v1`。

> 前提：文章路径按 **Articles 根目录**解析（`resolve_config` 从当前目录向上找 `moonpub.toml`）。
> 在仓库的其他目录里跑，就把根目录显式指出来：`moonpub --articles . cards article.md --png`，
> 否则报错里的绝对路径会指向另一个工作区，看着像「文件不存在」，其实是「找错了根」。

### 这条路上仍然要人做的三件事

不是流程没自动化好，是这三件本来就不该交给程序：

- **选与改文案**：`cards` 出的 `publish-copy.md` 是候选标题、正文和标签，需要你挑一个或改掉。
- **看图**：装不下会被硬拦（浏览器实测溢出像素，见下面「已实测」），但贴边、断行别扭、观感仍是像素问题，
  程序只能启发式判断（`cover-safe-zone` 同理）。
- **禁词判断**：包变红时命令会打出命中的词。如果那是文章主题里的产品名（比如讲公众号工具必然出现「微信」），
  加 `--allow-terms <词>` 重打包；如果是「扫码」「加我」这类导流话术，就改掉文案，不要豁免。

### 已验证与未验证（别把前者当后者）

- 已实测（macOS，2026-12-14）：第 2 步真出 1080×1440 PNG 与 `manifest.json`（摘要里的 `cards: N` 是**内页数**，文件总数是 `N+1`，`01` 恒为封面）；
  第 3 步从卡片目录打包，禁词命中会打印原因，加 `--allow-terms` 后 `overall_passed: true` 且豁免写进包内留痕。
- 已实测（macOS，2026-12-14 当晚）：卡片装不下时 `cards --png` **硬停**（退出码 65，逐张报溢出多少像素，并删掉残图与上一轮的 `manifest.json`），
  不再静默裁字——放行判据是浏览器实测，不是排版模型的估算。
- 已实测（更早，见 `docs/XHS_PUBLISH_ZH.md`）：**照片**合规包真发到小红书并落库。
- 已实测（macOS，2026-12-14 当晚）：**卡片**合规包端到端真发到小红书。判据三处对齐：`xhs-evidence published` 报 `note-01 已发布`、
  `xhs-evidence check` 判 FRESH、台账条目与成功页截图同一时刻；`compliance.json` 的 `source_kind` 是 `cards`、`source_input_formats` 只有 `.png`，
  图源确实是那 7 张卡片图。日志见 `writing/assets/2026-12-14-card-fit/evidence/16-xhs-cards-publish.txt`。
  **不判的部分**：成功页只证明提交成功，笔记事后是否公开可见仍需去「笔记管理」人工确认（与照片包那次同口径）。
- 未实测：B 站图文动态吃 `cards` 产出的 PNG。`bili images` 本身真发过（照片输入），输入换成卡片图没跑过完整一轮。

---

## 当前最推荐的第一次体验顺序

如果你是第一次接触 MoonPub，建议按这个顺序：

1. 先跑路径 A 的本地体验，确认你喜欢它生成出来的文章和排版
2. 如果你装了插件，先打开 `MoonPub 首页工作台`
3. 再试一次飞书路径，确认你接受“素材 → 草稿 → 预览 → 推送”这个节奏
4. 如果你有生活照片素材，再试一次照片路径
5. 最后再进入真实公众号发布
6. 同一条文章想再铺一个平台时走路径 D，别重做图

原因很简单：

- 路径 A 最容易理解
- 路径 B 最能体现后续产品潜力
- 路径 C 说明 MoonPub 已经开始具备多输入源形态
- 插件首页已经开始承担统一入口角色
- 三条都走通后，你就能更完整理解 MoonPub 的产品形态

---

## 记住这条产品原则

MoonPub 当前不是“自动发文机器人”。

它当前最合理的理解方式是：

**一个本地优先的多平台发布工作台：写一次，发到每个你自己的渠道。**

它擅长的是：

- 帮你整理内容
- 帮你生成草稿
- 帮你完成排版
- 帮你推进到微信草稿
- 帮你减少后台重复点击

但最终内容是否合适、是否发布，仍由你自己确认。
