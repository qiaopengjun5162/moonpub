# 小红书发布运行手册（xhs-publish）

> 一句话：这条通道会**真的把笔记发出去**。`--execute` 之外的一切调用都只做本地预检，不碰浏览器。
>
> 本文件只记录**有证据的**结论。没有真机证据的条目一律写在「未验证」一节，禁止把未验证项当成「已跑通」引用。

---

## 1. 已验证（真机跑通，有截图证据）

1.1–1.3 验证日期 2026-12-11 19:28–19:45，环境：macOS + 持久 profile `~/.config/moonpub/xhs-chrome-profile`，登录态为扫码后的真实账号（截图上为「寻月隐君」）。
证据目录：合规包下的 `publish-log/`，共 3 张截图；每张对应哪一行见下面三块。**这批证据对应的是旧实现；2026-12-12 在当前实现上的真机结果单独写在 §1.4。**

**先把两个不同的问题分开**（2026-12-12 的事故根因就是把它们当一个）：

| 问题 | 判据命令 | 依赖 git | 结果 |
| --- | --- | --- | --- |
| **哪几篇发过**（历史事实） | `xhs-evidence published --package "<合规包目录>"` | 否，可对 Obsidian 归档直接跑 | 输出 `PUBLISHED: note-01, note-02` 或 `PUBLISHED: 无`；exit 0=有 / 4=无 |
| **证据是否覆盖当前代码**（实现有效性） | `xhs-evidence check --package "<合规包目录>"` | 是，须在仓库内跑 | FRESH / STALE / MISSING |

发布是已完成的历史事实，不会因为后来改了代码就变成「没发过」。`compliance.json` 的
`publish_action: none` 只是"包自身不自动发布"的声明，不是"未发布"状态——曾因此误判。
Obsidian 的 `30-INDEX/照片发布记录.md` 也已于 12-12 据此更正。

**证据新鲜度分两个包看，别混。** 1.1–1.3 来自 2026-12-11 的旧合规包（Obsidian 归档，note-01 18 张 / note-02 5 张）：最新截图 19:45:57，而 `src/xhs*.rs` 在那之后还有改动（`ff63e1d`、`5ed6ffa`、`af00640`），所以**那三块对当前实现是 STALE**。2026-12-12 换了另一个包在当前实现上重跑，结果写在 §1.4；2026-12-15 复跑 `check` → 那个包已是 **STALE**（早 2 天 3 小时，见 §1.4 末段）。这条判定是机械的，不靠谁记得去看：

```bash
./scripts/xhs-evidence.sh check --package "<合规包目录>"
# exit 0 FRESH / exit 1 STALE（并列出「证据之后有这些 xhs 代码改动」）
# exit 3 某篇没有自己的发布截图（或没有 publish-log 目录）
```

判据落在**每一篇**上，不落在「publish-log 里最新那张」上：合规包每个 `note-*` 目录都要有
`publish-log/<note>.png`，且这张图的 mtime 不早于最后一次改动 `src/xhs*.rs` 的提交。
`note-01.diag.png` 这类过程截图**不算**发布证据（名字不是 `<note>.<ext>` 就不算），因为它证明的是「当时页面长什么样」，不是「这次发成功了」。

> 上一版只看「有没有一张新截图」：note-01 重跑出新鲜截图后，note-02 的旧截图会跟着被判有效——
> 而 note-02 可能一次都没在改后的实现上跑过。这个漏洞已用 `--selftest` 钉死（在 `just check` 里，
> 用临时合规包造出「某篇无截图 / 只有 diag / 截图比代码老」等场景，全部必须被拒）。

所以下面**拆成三块读，不要合并成一句「全部跑通」**。

### 1.1 平台事实（截图仍然有效）

这些描述的是小红书发布页自身的行为，我们的代码怎么改都改不掉它，所以 19:45 的截图对它们依然是证据。

| 事实 | 证据 | 图上看得到什么 |
| --- | --- | --- |
| 「暂存离开」和「发布」是两个按钮，同在一个空壳自定义元素宿主里 | `publish-log/note-01.diag.png` | 底部并排：灰底「暂存离开」在左、红色「发布」在右 |
| 标题框 `div.d-input input` 可写入，写完立刻显示在页面上 | `publish-log/note-01.diag.png` | 顶部标题「9月6日夜 · 回忆记录（1/2）」（当时的旧标题） |
| 正文框 `div.tiptap.ProseMirror` 可写入，中文正常 | `publish-log/note-01.diag.png` | 正文整段可见，无乱码 |
| 编辑器会拒绝连续空行 | `publish-log/note-01.diag.png` | 三个「不支持连续空行输入」浮层同时出现 |
| 从「上传视频」tab 切到「上传图文」后，标题框与正文框才出现 | 真机观察，**无截图** | 不切时两个框都不存在；`select_image_tab()` 轮询点「上传图文」后才出现 |
| 「图片可以编辑啦 → 我知道了」引导弹窗会**遮挡发布按钮** | 真机观察，**无截图** | 不关时点击被拦截，发布根本没发生 |
| 18 张是单篇可用上限 | 非截图：`note-01/images/` 恰好 18 个文件且全部上传成功，`publish-log/note-01.png` 证明当次发布为「发布成功」 | `ls note-01/images \| wc -l` = 18，成功页无报错 |

### 1.2 那两次确实发出去了（只证明那一次）

| 篇目 | 证据 | 图上看得到什么 |
| --- | --- | --- |
| `note-01`（18 张） | `publish-log/note-01.png` | 居中「发布成功」+ 绿色对勾，「4 秒后将返回发布页」 |
| `note-02`（5 张） | `publish-log/note-02.png` | 居中「发布成功」，「3 秒后将返回发布页」 |

> **更正（2026-12-12）**：本文原先写「note-02 没有任何截图或日志证据」，**那是错的** —— `publish-log/note-02.png` 一直存在（19:45:57）。错因是当时只在仓库内找证据，而合规包放在 Obsidian 归档里。

这两张只证明「当时那次执行成功了」，证明不了当前实现也会成功：19:47 之后填正文、点发布、发布判据都换过。

### 1.3 缺陷现场（是问题证据，不是修复证据）

| 证据 | 时间 | 为什么不能当修复证据 |
| --- | --- | --- |
| `publish-log/note-01.diag.png` | 19:28:01 | 拍的是**修复前**：三个「不支持连续空行输入」浮层正是把 `\n` 塞进 `insertText` 的后果。修复提交 `4308d53`（真回车）在 19:47:18，比它晚 19 分钟。用这张图说「已修好」，就是 2026-12-11 犯过的那个错 |

**一句话结论：`note-01` / `note-02` 各成功发布过一次，这是真的；那两次跑的都是旧实现。** 当前实现（真回车、命中检测、判据收紧、台账、上传暂存）已在 2026-12-12 的另一个包上真机跑通一次，见 §1.4 —— 但只覆盖那个包的 note-01，不覆盖上面三块。

### 1.4 2026-12-12 真机重跑：当前实现在新包上跑通（当时 FRESH，2026-12-15 复跑 → STALE）

包：`writing/photos-2026-select/20250807/xhs`，单篇 note-01「云隙银河」，1 张 `01.jpg`（89,661 字节）；`compliance.json` 的 `overall_passed=true`、`all_exif_gps_stripped=true`、`image_fit="keep"`、`time_source="文件时间（非拍摄时间）"`。
实现：HEAD `af00640`（只改 `src/xhs.rs`）。当时的判据：`./scripts/xhs-evidence.sh check --package <该包>` → **FRESH**（`publish-log/note-01.png` 2026-12-12T20:55:43 ≥ 代码改动 2026-12-12T20:54:52）；`published` → `PUBLISHED: note-01`。

**2026-12-15 重跑该判据 → STALE**（早 2 天 3 小时）。把这一节刷过期的第一个提交是 `cd9d30b`（2026-12-13 00:37，`copy_risk` 接进打包器），其后累计 10 个碰 `src/xhs*.rs` 的提交；原标题一直写着「（FRESH）」没人发现 —— 原文与逐次输出见 `writing/assets/2026-12-14-card-fit/evidence/17-rebase-stale.txt`。所以下面这张表证明的是「那一次真的跑通了」，不是「当前实现还会跑通」；要恢复成对当前实现的证据，只能重跑一次真机发布。

| 验证项 | 结果 | 证据 |
| --- | --- | --- |
| trusted 坐标点击切「上传图文」 | 通过 | `publish-log/note-01.immediate.json` 的 `tabs`：`上传图文` 有 3 个同名 span，其中一个被 translate 到 @(-9710,-9910) 视口外；`image_tab_click_js` 按「坐标为正 + 面积最大」挑中 @(385,84) 那个 |
| 图片 input 按 accept 标记（不误塞视频 input） | 通过 | `publish-log/note-01.immediate.json` 的 `file_inputs`：`accept=".jpg,.jpeg,.png,.webp"`、`marked=true`、`file_count=1`、`file_names=["00-01.jpg"]`、`in_shadow=false` |
| 上传后进图文编辑态 | 通过 | `publish-log/note-01.watch.json`：`editor_hit=true` @655ms、`lost_at_ms=null`、`cdp_events=[]`；现场截图 `publish-log/note-01.uploaded.png` |
| 上传路径不再引发渲染进程崩溃 | 通过 | `publish-log/note-01.watch.json` 的 `cdp_events=[]`（崩溃那轮同名字段里是 `ERR_BLOB_REFERENCED_FILE_UNAVAILABLE` + `targetCrashed`）；根因与对照实验见 §4 |
| 填标题 / 正文 / 点发布 | 通过 | `publish-log/note-01.png` |
| 发布判据（正向证据） | 通过 | `publish-log/note-01.png`：居中「发布成功」+ 绿色对勾 +「4 秒后将返回发布页」，URL 落在 `/publish/success` |
| 台账写入 + 第二次执行被拒 | 通过 | `~/.config/moonpub/xhs-publish-ledger.json` 里有 note-01 的指纹条目；再跑一次同一条命令：被台账拦下、返回非零、**未打开发布页** |

**这一节只覆盖这个包的 note-01。** 不覆盖旧包（1.1–1.3）、`--all` 多篇与篇间冷却、话题是否真话题、段落形态、图片观感、长文通道、标题真实计长 —— 仍在 §2。

### 1.5 2026-12-14 卡片图源真机重跑：`cards --png` 的产物端到端发出去（当时 FRESH，本树复跑 → STALE）

§1.4 发的是**照片**包。这一节发的是**卡片**包：图源是 `moonpub cards <article.md> --png` 渲染出的 1080×1440 PNG，经 `moonpub xhs-package --cards` 打进合规包，再 `moonpub xhs-publish … --note note-01 --execute` 真发。包：`target/cards-run/pkg-renxing`（脚本产物、未跟踪，clone 后不在仓库里）；**发布当晚**两条判据都 exit 0：

```bash
./scripts/xhs-evidence.sh published --package target/cards-run/pkg-renxing   # → PUBLISHED: note-01（仍然 exit 0，发布事实不会过期）
./scripts/xhs-evidence.sh check    --package target/cards-run/pkg-renxing   # 当晚 → FRESH；rebase 到 #400 后 → STALE
```

原始 stdout、`compliance.json` 关键字段、台账末条 JSON 与截图 `ls` 一起抄在 `writing/assets/2026-12-14-card-fit/evidence/16-xhs-cards-publish.txt`；截图本体在 `target/` 下未跟踪，所以这一节**不能照脚本复算**，只能照那份抄件复核口径。

| 验证项 | 结果 | 证据 |
| --- | --- | --- |
| 图源确实是卡片产物而非照片 | 通过 | `compliance.json` 的 `source_kind` = `cards`、`source_cards` 指向 `…/renxing-cards.cards`、`source_input_formats` 只有 PNG 一项 |
| 卡片进包被转成 JPEG 且张数对得上 | 通过 | `compliance.json` 的 `transcoded_to_jpeg` 记下了这次转换；`note-01/images/` 恰好 7 个文件，与 `note-01/upload-order.txt` 逐行对应 |
| 合规门禁在卡片图上照常跑 | 通过 | `note-01/checks.json`：`overall_passed=true`、`all_exif_gps_stripped=true`、`copy_risk.hits=[]`；`time_source` 变成「文章正文（卡片无拍摄时间）」 |
| 填标题 / 正文 / 点发布 / 落到成功页 | 通过 | `publish-log/note-01.png`（居中「发布成功」，URL 落在 `/publish/success`），标题「读《人性的弱点》三个处世密码」 |
| 台账落库且与截图同一时刻 | 通过 | `~/.config/moonpub/xhs-publish-ledger.json` 末条同标题、`at=1797245529`（本地 2026-12-14 18:52:09，与该截图 mtime 同一秒） |

**三条边界，一条都比「跑通了」更重要**：

- 这条 FRESH 只对 `a285338` 成立。本轮又改了 `src/xhs.rs`（把开浏览器之前的失败从 `browser automation failed` 里拆出来），按 §7 的提交绑定，那个提交一落地本节和 §1.4 同时变 STALE —— 2026-12-15 在本树重跑 `check` 实测：**卡片包早 5 小时 21 分**（翻转它的第一个提交就是本分支），刷新的唯一途径是再真发一次，改文档不算。两条输出都落 `writing/assets/2026-12-14-card-fit/evidence/17-rebase-stale.txt`。
- 成功页只证明「这一次提交成功了」。笔记事后是否公开可见、卡片在手机上是否好看，仍要自己打开小红书看 —— 见 §2「图片/封面观感」。
- 只覆盖单篇 `note-01`、7 张图。`--all` 多篇、篇间冷却、卡片包超 18 张的拆分路径都没在卡片图源上跑过（§2）。

## 2. 未验证（禁止当成已确认）

| 项目 | 状态 | 说明 |
| --- | --- | --- |
| 段落用真回车换行 | 当前实现已真机发布成功（§1.4），**段落形态仍未肉眼确认** | 2026-12-12 那次终端未出现「不支持连续空行输入」，但没有正文编辑态截图。旧版把 `\n` 塞进 `insertText` 会被 ProseMirror 留成字面换行，叠加自身段落分隔后弹「不支持连续空行输入」 |
| 段落间补一个空行 | 未实现 | 参照 `xiaohongshu-mcp` 的 `<p>…</p><p><br></p>`：**单空行允许，连续空行才被拒**。当前是零空行，手机上段落贴死 |
| 话题是否为「真话题」 | 未核实 | 新包 note-01 正文最后一行是 `#夜拍 #星空 #银河`。主流开源项目（17.7k★ / 2.1k★）全都只写纯文本，推测平台会自动识别；**没有任何证据**证明能点进话题页 |
| 图片/封面观感 | 已发布（照片 §1.4、卡片 §1.5），**观感未确认** | 两次的成功截图都只证明「发出去了」，不证明图好看；卡片还没在真机上肉眼看过裁切与字号，需自己打开小红书看 |
| 长文通道 | 已实现 `xhs-longform`，**未真机验证到发布成功** | 「写长文」是同一发布页的第三个 tab；2026-12-22 起 `xhs-longform` / `publish-all --xhs-longform` 走「从文件导入」编辑器的 CDP 流程，只到设置页的探针验证过，没有真机发布成功的 §1 证据 |
| 标题真实计长 | **已按平台规则实现**，平台侧未核对 | 平台按「非 ASCII 记 2 字节、ASCII 记 1 字节，折半向上取整」计，等价中文 1 字 / ASCII 0.5 字，上限 20。`src/xhs.rs::title_len` 与 `xhs_package.py::title_len` 同一把尺子（含 emoji 走 UTF-16 代理对），单测钉死 20/21、40/41、混排 20、emoji 边界。**未做**：真机确认平台是否真按此截断 |
| 点选改为命中检测 | 正例已真机（§1.4 点中「发布」并落到 `/publish/success`），**反例仍未真机** | 「被引导弹窗遮挡」「点中暂存离开」两条只有单测 + 受控变异双向验证（去掉文案过滤、忽略遮挡标志，守卫各红一次），没有真机点中它们的截图 |
| 发布判据收紧 | 正例已真机（§1.4），**反例仍未真机** | 正例 `/publish/success` 有真机截图；反例（`/publish/draft`、`/new/note-manage/draft`）只有单测，没有真机点中「暂存离开」的截图 |
| `--all` 多篇 + 篇间冷却 | 未真机 | 2026-12-12 只发了单篇；90 秒冷却（`MOONPUB_XHS_INTERVAL_SECS`，下限 30）与逐篇台账在真机上没跑过 |
| 旧合规包（Obsidian 归档，note-01 18 张 / note-02 5 张）在当前实现下重跑 | 未做 | 2026-12-12 只跑了新包的单篇；18 张多图与旧包文案在当前实现下没有真机证据 |
| `copy_risk` 文案风险提示 | 已接入打包器，**未真机** | 2026-12-13 把 `src/copy_risk.rs` 的广告法极限词扫描接进 `xhs_package` 的 `checks.json`（新增 `copy_risk` 块，`blocking: false`）。只提示不拦：照片笔记里「第一次去」「最好的季节」是常态，硬拦会让打包器变成噪音（与 preflight 同一取舍）；站外导流仍由 `FORBIDDEN` 硬拦；2026-12-23 起补上裸域名识别（共享 `src/bare_domains.rs`，`incompetech.com` / `github.com/...` 没有协议头也会命中「站外域名」，且与带协议头 URL 同属不可 `--allow-terms` 豁免）。**注意**：改 `src/xhs*.rs` 会让现有 FRESH 证据变 STALE，提交后需重跑真机发布才恢复；2026-12-24 起发布侧升级：`xhs-publish` 预检读每篇 `checks.json.copy_risk.hits`，把 `high-risk` 收进 `copy_risk_high` 并给警告，`--execute` 在开浏览器之前硬拒（`notice` 级只警告），打包端 `checks.json.passed` / `overall_passed` 仍不因 `copy_risk` 翻转；2026-12-24 再加固：预检除 `checks.json` 外还会独立重扫实际要发的每篇 `note.md`，按 `word@origin` 去重合并（旧包缺 `copy_risk` 段、或打包后改过正文都逃不掉），且 `checks.json` 里的旧记录在重新打包前仍保守保留 |
| AI 生成内容（`--ai`） | 打包标记与发布硬拒已实现，**未真机** | 2026-12-24 起 `xhs-package --ai`（及 `package-all --ai`）写 `compliance.json.ai_generated=true` 与每篇 `checks.json.ai_declaration_required=true`，README 强制提示「发布时已勾选小红书『AI 生成内容』声明」；`xhs-publish` 预检返回 `ai_generated=true` 并加警告，`--execute` 在开浏览器之前硬拒（`Preflight`），需人工在小红书 App 内发布并勾选 AI 声明。2026-12-25 起 `xhs-package` 也读 `--article` 的 frontmatter `ai_generated: true`（图文 / 卡片 / 视频包同入口，AI 写作命令自动写入），不传 `--ai` 也写同一份声明；`package-all` 把同一声明带给全平台包并记进 `manifest.json` 的 `inputs.ai_generated`。未真机验证 AI 声明入口/流程，也**不**代表自动发布对非 AI 内容合规 |
| 长文 AI 声明（`xhs-longform --ai` / frontmatter `ai_generated: true`） | 预演警告与执行硬拒已实现，**未真机** | 2026-12-25 起 `xhs-longform --ai`（以及 `publish-all --xhs-longform` 读 frontmatter `ai_generated: true`）在预演警告并写 `ai_generated=true`，`--execute` 在过台账与开浏览器之前硬拒（本地构建失败，step `xhs-longform`）；AI 拒绝优先于文案高危词拒绝。同日起 AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）落盘前由命令强制写 frontmatter `ai_generated: true`（已有 `false` 改回 `true`、无 frontmatter 补一段），产物直接命中此门禁、无需手工 `--ai`。未真机验证，也**不**代表自动发布对非 AI 内容合规 |
| 长文站外导流 / 联系方式守卫 | 预演警告与执行硬拒已实现，**未真机** | 2026-12-25 起 `xhs-longform`（以及 `publish-all --xhs-longform`）在标题 / 非空描述 / 每个话题 / 清洗后正文里重扫 `http(s)://`、`www.`、裸域名（共享 `src/bare_domains.rs`，报 `站外域名（github.com）`）与二维码 / 微信 / 私聊 / 私信 / 电话 / 手机号 / `+86` 等词；预演照常 `passed=true`，多一条警告并写 `xhs-longform/v1` 报告的 `diversion_hits[]`；`--execute` 在过台账与开浏览器之前硬拒（本地构建失败，step `xhs-longform`），排在 AI 声明拒绝与文案高危词拒绝之后；无 `--allow-terms` 豁免，词表不含「公众号」等主题词与地域隐私词；不代替平台侧审核 |

## 3. 命令速查

```bash
# 1) 只预检（纯本地，无副作用）：读合规包、跑门禁、列出将发的篇目
moonpub xhs-publish <合规包目录> --all

# 2) 只读诊断：登录并打开发布页，打印四组选择器命中数、登录态、结论
#    不填、不点、不发。选择器失效时先跑这个。
moonpub xhs-publish <合规包目录> --probe --headed

# 3) 真发（会真的发出去）
moonpub xhs-publish <合规包目录> --note note-01 --execute          # 单篇
moonpub xhs-publish <合规包目录> --all --execute                    # 全部篇目，篇间冷却
moonpub xhs-publish <合规包目录> --all --execute --headed           # 首次登录/需肉眼盯时
```

`--probe` 与 `--execute` / `--note` / `--all` **互斥**，走独立入口 `run_xhs_probe()`。

`--all` 逐篇发布，篇间强制冷却：默认 90 秒、下限 30 秒（`publish_interval_secs()`，`MOONPUB_XHS_INTERVAL_SECS` 可调但被 `max(30)` 夹住）。这是代码事实，由单测保证，不是真机观察。

台账（防「跑两遍重复发」）在 `--execute` 前生效，环境变量可调：

台账记两层指纹：**内容指纹**（标题 + 正文 + 每张图名与字节数）拦「同一篇」；**源指纹**（`compliance.json` 的 `source_fingerprint`）拦「同一份源素材重新分批 / 改标题正文」——同一源只要发过一次，换个标题再打一个包也会报 `already_published_from_source`。同一个合规包里的多篇共享同一个源指纹，它们在开浏览器之前一次性预检，不会互相拦；旧台账条目与旧版合规包没有源指纹时只走内容级去重。

```bash
MOONPUB_XHS_DAILY_CAP=3        # 滚动 24 小时上限，默认 2，下限硬卡 1
MOONPUB_XHS_IGNORE_LEDGER=1    # 绕过台账（明确要重发同一条时才用，会打印警告）
MOONPUB_XHS_LEDGER=/path.json  # 台账位置（多账号分台账时用）
```

被台账拦下时命令**返回非零错误**并逐条列出原因，一篇都不会发；这不是失败，是保护。

诊断开关（**不发笔记**，做对照实验时用）：

```bash
MOONPUB_XHS_STOP_AFTER_UPLOAD=1 moonpub xhs-publish <合规包目录> --note note-01 --execute
# 进到图文编辑态就停，不填、不发。用来验证「上传路径 / 选择器」而不承担发布副作用。
```

注意台账在**开浏览器之前**生效：已发过的篇目会先被台账拦下，根本到不了上传步骤。要真跑到上传那一步得同时加 `MOONPUB_XHS_IGNORE_LEDGER=1` —— 那也只是停在编辑态，不会发。

## 4. 失败模式 → 判据 → 动作

| 现象 | 真实原因 | 动作 |
| --- | --- | --- |
| 标题框、正文框都找不到 | 页面停在「上传视频」tab | 不要改选择器；先确认 `select_image_tab()` 是否点中「上传图文」 |
| 上传后一直等不到编辑态 | 图片格式/尺寸不被接受，或上传控件换了选择器 | 检查 `note-*/images/` 是否为 jpg/png/webp、尺寸是否 1080×1440 |
| 报「登录完成」但随后 401 | 登录判据只看 URL 含域名，`/login` 页也含域名 | 必须用 `xhs_logged_in()`（域名匹配**且**路径不含 `/login`）；见 `invariants.toml` id=9 |
| 点了发布但页面没跳走 | ①引导弹窗遮挡 ②点到左上角「发布笔记」入口 ③点中宿主中心 50% 空隙 | 现在这三条都会在**点击前**被命中检测判出：被遮挡 → 打印「被「我知道了」遮挡，未点击」；空隙 → 不在候选计划里。仍没跳走时 `classify_publish()` 判 `Unconfirmed`，如实报未发布，不要重试刷屏 |
| 点了发布、跳走了，但小红书里是草稿 | 点中同一宿主里的「暂存离开」按钮 | 判据要求正向证据（成功文案或 `/success`），跳到 draft / note-manage 一律 `Unconfirmed`；选点阶段已按文案排除「暂存/草稿/保存」 |
| 报告写「已发布」但小红书里没有 | 旧版把「点了按钮」当成功，或把「离开发布页」当成功 | `receipt.published` 只由 `classify_publish()==Succeeded` 置真；见 `invariants.toml` id=10 / 11 / 12 |
| 命令跑了两遍，同一篇在账号里出现两次 | 发布是不可幂等的外部副作用，而「发过没有」只存在于账号侧，代码里没有任何地方记得 | 台账 `~/.config/moonpub/xhs-publish-ledger.json`：同一指纹（标题+正文+每张图名与字节数）拒绝重发，滚动 24 小时配额默认 2 篇；真要重发设 `MOONPUB_XHS_IGNORE_LEDGER=1`（见 `invariants.toml` id=15） |
| 同一批素材改了标题、重新分批又发了一遍 | 旧台账只比「标题+正文+图名+字节数」，重新打包后内容指纹全新，源却还是同一份 | 台账条目新增 `source_fingerprint`（来自 `compliance.json`）；同一源指纹已发过报 `already_published_from_source`，提示里仍带 `MOONPUB_XHS_IGNORE_LEDGER=1` 出路；旧条目无此字段只参与内容级去重 |
| 编辑器弹「不支持连续空行输入」 | ①把 `\n` 当文本塞进 `insertText` ②正文里本来就有空行（含只由 `*` 组成的行 trim 后变空） | 输入用真回车；**解析侧**必须断掉空行：`parse_note_md` 丢空行/纯 `*` 行，性质测试 `xhs_body_never_has_consecutive_blank_lines` 锁死（`invariants.toml` id=13） |
| 上传图片后约 1 秒页面崩溃，命令报「上传图片后未进入图文编辑态」，`note-*.diag.json` 是 `null`、截图没生成 | CDP 把 workspace 里的原路径（`~/Code/...`）直接喂给 `setFileInputFiles`，页面建 `blob:` URL 后渲染进程回读不到该文件：`log.entryAdded net::ERR_BLOB_REFERENCED_FILE_UNAVAILABLE` → `targetCrashed` | 已内建 `UploadStaging`：上传前复制到系统临时目录、**活到整篇发布结束**才删。排查时看 `note-*.watch.json` 的 `cdp_events`；对照实验＝同一张图分别放 workspace / `~/Downloads` / `/tmp` 各跑一次，配 `MOONPUB_XHS_STOP_AFTER_UPLOAD=1`（§3）避免把笔记发出去 |
| 页面崩溃后整条流程挂死、什么都不落盘 | 崩溃后 `url()` / `evaluate()` / `find_element()` 可能**永不返回**，没有超时就是永远等，事件日志也没机会写 | 所有 CDP 调用套 `cdp_with_timeout`（`CDP_CALL_TIMEOUT_MS = 5_000`）；`wait_editor_ready` 失联或超时时**先 `write_watch` 落盘再 dump** |
| 崩溃现场被下一轮覆盖，事后无法复核 | `note-*.watch.json` / `immediate.json` 是固定文件名，成功那轮会把崩溃那轮重写掉 | 复核失败现场必须**当场**另存副本或抄进记录。2026-12-12 就吃过这个亏：崩溃时的 `watch.json` 被成功那轮覆盖成 `lost_at_ms: null`，`cdp_events` 原文只剩会话记录 |

## 5. 发布前检查清单

0. **先跑 `./scripts/xhs-evidence.sh check --package "<合规包目录>"`**。exit 3 说明没有截图，exit 1 说明截图比代码老——两种情况都意味着第 1 节的结论不覆盖当前实现，发布后要按「未验证」重记。
1. `compliance.json` 的 `overall_passed=true` 且 `publish_action="none"`（否则脚本直接拒绝）；若 `ai_generated=true`（来自 `--ai` 或 `--article` frontmatter `ai_generated: true`），`--execute` 会被直接拒（见 §6），只能人工在 App 内发布并勾选 AI 声明；若任一篇 `checks.json.copy_risk.hits` 或发布前重扫 `note.md` 的结果有 `high-risk` 命中（广告法极限词/承诺效果等），`--execute` 同样会被直接拒（见 §6），先改文案再重新打包。长文直发（`xhs-longform`）同样：`--ai` 或 frontmatter `ai_generated: true` 时 `--execute` 直接被拒（见 §6）；AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）的产物自动带 `ai_generated: true`，同样被拒。长文直发（`xhs-longform`）的站外导流 / 联系方式检查（`http(s)://`、`www.`、裸域名、二维码 / 微信 / 私聊 / 私信 / 电话 / 手机号 / `+86`）也一样：`--execute` 在过台账与开浏览器之前硬拒（排在 AI 声明与 `copy_risk` 拒绝之后），先删外链与联系方式再重试。
2. 每篇 ≤18 张；超过自动拆 `note-01/02/…`，且**场景名按篇偏移**（note-02 从 `names[18]` 起，不是从 0 起）。
3. 标题 ≤20 字，正文 ≤1000 字（前者按平台规则实现但平台侧未核对，后者是本仓的保护阈值，
   平台文档未写；超了是发布预检判不过，不是平台拒收。两个数在 `moonpub capabilities --json`
   的 `content_limits` 里可查，并由 `tests/platform_limits_contract.rs` 与本行对账）；
   正文不含二维码 / 微信号 / 外链 / 电话 / 精确坐标 / 反查地址。
4. 图片 EXIF/GPS 已剥离（脚本强制）。
5. 首次或换号后：`--probe --headed` 看一眼选择器命中，再 `--execute --headed` 扫码。
6. 发布后**自己打开小红书确认**，不要只信终端输出。

## 6. 风险与边界（不是免责套话）

- 平台 2026-03 薯管家治理公告禁止「AI 生成内容自动发布」与脚本托管运营。这条通道属于**用户知情后自担风险**的选择，不是合规推荐。
- **AI 生成内容不走自动发布**：内容含 AI 生成成分的，打包时加 `--ai`（`xhs-package --ai` / `package-all --ai`），它写 `compliance.json.ai_generated=true` 与每篇 `checks.json.ai_declaration_required=true`、README 补「发布时已勾选小红书『AI 生成内容』声明」清单；`xhs-package` 也读 `--article` 的 frontmatter `ai_generated: true`、`package-all` 读文章 frontmatter `ai_generated: true`，不传 `--ai` 也写同一份声明；`xhs-publish` 预检给警告，`--execute` 在开浏览器之前硬拒（归 `Preflight`）。长文直发（`xhs-longform`）用 `--ai` 或 frontmatter `ai_generated: true`（`publish-all --xhs-longform` 读 frontmatter）声明，预演警告并写 `ai_generated=true`，`--execute` 在过台账与开浏览器之前硬拒。请人工在小红书 App 内发布并勾选平台 AI 声明。AI 写作命令（`write` / `expand` / `polish` / `draft-from-inbox` / `ship --ai`）落盘前由命令强制写 frontmatter `ai_generated: true`（已有 `false` 改回 `true`、无 frontmatter 补一段），这些产物不必也不能靠手工改声明绕过门禁。如果内容其实是 AI 生成却故意不加 `--ai` 绕过，那是掩耳盗铃：账号风险与合规责任自负。
- **广告法高危词不走自动发布**：`xhs-package` 的 `copy_risk` 块（`src/copy_risk.rs` 扫标题/正文）把命中分 `high-risk`（最佳/第一/包过/根治等绝对化与承诺效果词）与 `notice`（最好/最强/最大等语境词）两级；打包端两级都只提示、不翻 `passed`（照片笔记里「第一次去」「最好的季节」是常态），但 `xhs-publish` 预检会把每篇的 `high-risk` 收进 `copy_risk_high`（`checks.json` 记录与发布前独立重扫 `note.md` 去重合并，旧包缺 `copy_risk` 段或打包后改过正文也逃不掉）并给警告，`--execute` 在开浏览器之前硬拒（归 `Preflight`）；`notice` 级只警告不拒。先改文案再重新打包；确实要发仍可人工在小红书 App 内发布，责任自负。
- 因此本工具的最小化设计：**只发图文、不回评论/不点赞/不私信、篇间强制冷却、只接受 `overall_passed` 的合规包、无定时任务**。任何「加互动」「加定时」「加多账号矩阵」的改动都超出当前边界，需要重新评估。
- **站外导流 / 联系方式不走长文自动发布**：`xhs-longform`（含 `publish-all --xhs-longform`）在标题 / 非空描述 / 每个话题 / 清洗后正文里重扫 `http(s)://`、`www.`、裸域名（共享 `src/bare_domains.rs` 检测）与二维码 / 微信 / 私聊 / 私信 / 电话 / 手机号 / `+86` 等词；预演照常 `passed=true`，多一条警告并写 `diversion_hits[]`；`--execute` 在过台账与开浏览器之前硬拒（本地构建失败，step `xhs-longform`），排在 AI 声明拒绝与文案高危词拒绝之后；无 `--allow-terms` 豁免，词表刻意不含「公众号」等主题词与地域隐私词。先删外链与联系方式，或人工在小红书 App 内发布。
- 选择器随时可能失效。失效时按 `--probe` 输出重抓，改 `src/xhs.rs` 的常量表，**不要**在调用侧打补丁。

## 7. 维护约定

- 本文件「已验证」一节的每一行都必须能指到证据（截图文件名 / 日志路径 / 测试名），没有证据的写「无截图」。这条由 `tests/xhs_runbook_contract.rs::runbook_rows_point_at_evidence` 守着（`invariants.toml` id=16）：表头含「证据」的表格逐行扫，扫不到行会直接报错（防恒真），并自带 `the_evidence_scan_rejects_rows_that_point_at_nothing` 自检证明它会红。
  - **历史**：2026-12-12 之前这一行写的是「由 `runbook_rows_point_at_evidence` 测试守着」，但仓库里没有这个名字的测试。实际存在的是 `src/xhs.rs::verified_rows_point_at_evidence_and_state_freshness`（id=17），它守的是另一组东西：§1 必须点名 `scripts/xhs-evidence.sh`、必须给出 STALE/FRESH 结论、表格列数一致、提到截图的行必须写 `publish-log/`。**它不守「每行都指得到证据」** —— 名字像，但证据单元格空着只要列数对就过。所以那句话把一个不存在的守卫当成了已实现；现在补上的才是它真正承诺的东西。
  - 边界：两者都只管「写得对不对」，管不了「指的东西新不新」—— 后者看 `xhs-evidence check`（见下一条）。
- `publish-log/` 产物约定：`<note>.png` 是**唯一**算发布证据的截图（`xhs-evidence check` 只认这个名字）；`<note>.uploaded.png` 是进编辑态现场；`<note>.immediate.json` 是上传后立刻抓的 file input / 选择器命中快照；`<note>.watch.json` 是等编辑态期间的采样 + CDP 事件；`<note>.diag.json` 为 `null` 说明 dump 根本没跑到（崩溃或超时）。
- **证据 FRESH 期间不要动 `src/xhs*.rs`**：`check` 比的是每篇截图 mtime 与最后一次改动 `src/xhs*.rs` 的提交，任何改动都会立刻让它变 STALE，而刷新只能靠再真发一次。
- **证据是否过期不靠人看时间戳**：跑 `./scripts/xhs-evidence.sh check --package <目录>`。它比较截图 mtime 与 `src/xhs.rs` 最后一次提交，截图更老就 exit 1 并列出之后的改动。2026-12-11 那个「拿修复前截图当修复后证据」的错，就是因为这条判定当时只存在于人脑里。
- **标题里那个 FRESH 是易腐标签，不是一个结论**：§1.4 / §1.5 这种小节标题写着「（FRESH）」，而契约测试只查这一节里出现了 FRESH 还是 STALE 这个词、不查这个词对不对得上当前树。所以每次 `src/xhs*.rs` 有改动合入，都要重跑 `xhs-evidence check` 并把标题措辞改掉（要么重写真机发布刷新成 FRESH，要么改成 STALE + 写明是哪个提交翻的）。2026-12-15 实测：§1.4 的 FRESH 在 main 上已经假了两天、跨了 10 个提交，没被任何闸门拦住。
- 真机复验后，把结论从「未验证」搬到「已验证」，并写明日期与证据文件名；**截图必须晚于被验证的那次提交**，否则搬了也不算（脚本会拦）。
- 引用外部项目只借**思路**：`op7418/guizang-social-card-skill` 是 AGPL-3.0，本项目 MIT，**不得复制其代码**；`xpzouying/xiaohongshu-mcp`、`BetaStreetOmnis/xhs_ai_publisher` 为 Apache-2.0，复用需保留声明。
- `browser-use/browser-use`（MIT）只借了两条判据思路：**点之前先做命中检测**（`_point()` 的 `covered`）和**动作后比对页面前后状态**（`_change()`）。我们的 JS 与 Rust 实现都是自己写的，没有引入它的 Python 运行时，也不装它为依赖（见 `AGENTS.md` 红线）。
