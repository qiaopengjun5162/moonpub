# Popost「爆款复刻」Skill 核对与 MoonPub 取舍

> 来源：五一同学（[@wuyi_ai](https://x.com/wuyi_ai)）于 2026-12-25 发布的 X 帖：[原帖](https://x.com/wuyi_ai/status/2136281019330572697)
> 项目仓库：[PopostAI/popost](https://github.com/PopostAI/popost) · 官网：[popost.ai](https://popost.ai/zh) · 中文 README：`README.zh-CN.md` · Skill 清单：`skills/popost/SKILL.md`
> 核对日期：2026-12-26（星标/许可证/文件内容均用 `gh api` 与 raw 原文实测，未下载安装 `popost` npm 包，也未执行其自动更新脚本）

## 1. 帖子说了什么，实测核对结果

帖子原话要点：以后做自媒体最重要的能力可能是「会刷手机」——刷到百万播放视频复制链接丢给 AI 就能做同款；开源神器 Popost 支持视频和图文复刻，支持小红书/抖音/X/TikTok/YouTube 等 10 多个平台，自动拆解爆款换成自己的选题/文案/素材，生成后还能继续改文字/图层/时间轴，内置 200+ 模板、支持 Codex / Claude Code 等 20+ Agent，「本地运行免费」。

| 核对项 | 帖子说法 | 仓库实测（2026-12-26） |
| --- | --- | --- |
| 仓库热度 | 「开源神器」 | 创建 2026-11-19（一个多月新仓库），**11,256 stars / 684 forks**，TypeScript，版本 `4.6.34`（`plugin.json`） |
| 支持平台 | 小红书、抖音、X、TikTok、YouTube 等 10+ | README 与 SKILL.md 列出 TikTok、Instagram、YouTube、X、Threads、LinkedIn、Reddit、Lemon8、小红书、抖音、微信、微博、B 站、快手等（**输入链接来源**支持；不等于都有发布车道） |
| 200+ 模板 | 「内置 200+ 爆款模板」（语境偏视频） | `README.zh-CN.md` 第 321 行写得更具体：**199 套社媒图文创作配方 + 通用排版模板，合计 200+ 套**；模板预览图引用 `static.popost.ai` 外链 |
| 本地免费 | 「本地运行免费」 | 软件本身本地跑免费（`README` 第 114/329 行），但 **Agent 与模型服务各自计费**：图片、视频、TTS 可选 Popost 官方托管付费模型（积分/wallet）或自带 API Key；`video-step-1-read.md` 中云端转写/声音分析也按积分扣费（可用 `--no-speech` / `--no-sound-analysis` 关闭） |
| 可继续编辑 | 改文字、图层、时间轴 | 独立编写项目文件 + canvas-editor（React/CodeMirror/ag-psd 等前端包），可导出 MP4 或剪映（CapCut）草稿 |
| 演示效果 | 附对比视频（2864×1266） | 本轮**未下载逐帧播放演示视频**，复刻画质与相似度不做背书；README 中「百万爆款 / 涨粉」属宣传口径，未核实 |

## 2. 许可证与合规审计（为什么不能直接搬代码）

1. **`LICENSE` 是修改版 Apache-2.0（`plugin.json` 标 `LicenseRef-Popost`），不是标准 Apache-2.0 / MIT**：
   - 著作权人 **CLIPCAT AI LTD**。额外条款 §2 规定：未经书面商业授权，**不得向组织外部提供托管/SaaS/多租户服务，也不得出售、收费许可或以其他商业收益方式分发 Popost 或其衍生软件**（企业自用、内部工具与给自己客户做交付不受此限）。
   - §3 要求用户可见界面保留 Popost 名称/logo/版权信息不得移除或修改。
   - §4 明确「**用 Popost 做出的成品归用户所有、可商用**」，许可证限制的是**软件及其衍生软件的分发**，不是产物内容（第三方模型条款与参考素材权利另算）。
   - §5 规定贡献者同意维护者「可酌情把许可证条款改严或放宽」——对下游二次集成是额外的不确定性来源。
   - **结论**：MoonPub 是 MIT 许可的 Rust CLI，**不能复制 Popost 的 Rust/TS/JS 代码、模板 JSON/HTML、提示词文本或 `skills/popost` 资产进本仓**。本轮只吸收高层工作流思想并独立用 Rust 重写。
2. **`NOTICE` 里的第三方许可与素材坑**：
   - 字体（41 个字体族）为 SIL OFL 1.1；但动画库 **GSAP 及其插件是 GSAP Standard License（作者注明 free to use, not open-source software）**。
   - 部分代码改编自 `JuneYaooo/rea-video`（Apache-2.0）与 HeyGen `hyperframes`（Apache-2.0，其中示例场景还嵌了 CC BY 4.0 地图数据等第三方素材）。
   - 社区模板预览图直接链接原 TikTok 作者页面图片：`NOTICE` 明说软件许可证**不授予第三方照片、商标与广告文案权利**，只是风格参考。
3. **内容合规边界**：参考爆款「复刻做同款」极易滑向整段洗稿/搬运版权画面或音乐。MoonPub 侧只借结构骨架，新文案、画面、音乐、字体必须换成自己有权使用的素材；AI 生成内容仍走 MoonPub 既有 `--ai` / frontmatter `ai_generated` 声明与人工确认门禁，不引入「一键自动发布爆款」。

## 3. 与 MoonPub 现状对照

| 能力层 | Popost 做法 | MoonPub 现状 | 本轮取舍 |
| --- | --- | --- | --- |
| 链接拆解 / 素材获取 | `popost link parse` 解析多平台链接与视频文件 | 已有 `moonpub extract`（#665，本机 `yt-dlp` 取公开元数据/字幕/封面/视频/音频，本地 ASR 可选） | 不重复造链接解析，直接在 `extract` 上增量补复刻前结构蓝图 |
| 参考阅读与结构抽取 | Step 1 逐帧测量镜头/转场/动效并抽帧出图，Step 2 导出槽位模板（含字数上限）；`Not recovered` 写明没读到的信息 | `extract` 只有文稿（cue 只有起始秒，原实现丢弃了 `-->` 结束标签）与可选 AI 摘要/钩子/脚本 | 吸收「槽位 + 未恢复信息显式列出」，**纯离线规则**实现，不做逐帧视觉分析也不假装分析了画面 |
| 换内容 | Agent 按槽位填新文案/画面生成工程 | `write` / `--script` / `cards` 各自为战，没有从参考字幕直接导出「按时间槽字数预算填词」的中间件 | 新增 `--blueprint` 产出 `extract-blueprint/v1`（`blueprint.json` + `blueprint.md`），`new_text` 恒留空 |
| 质量审核 | `quality-review.md` 把「工程能跑 / 画面好不好 / 编辑保存后仍正确」分开，PNG 哈希校验防拿旧图审新 HTML | `cards --png` 有超框像素硬拒、发布侧有 `copy_risk` / 导流 / AI 声明硬门禁 | 吸收「分层审核 + 传播承诺兑现」思想写进蓝图三段清单；不引入其审核哈希协议 |

## 4. 本轮落地：`moonpub extract --blueprint`

纯离线、零 AI 成本（不需要 `[ai]` key，也不触发 `--ai` 系列调用）：

```bash
moonpub extract ref.srt --media none --blueprint --out out/ref
```

新增产物（不传 `--blueprint` 时完全不会生成，`manifest.json` 也不出现 `blueprint` 字段，保持 `extract/v1` 向后兼容）：

- `blueprint.json`（`extract-blueprint/v1`）：
  - `beats[]`：一拍对应一条参考 cue，字段含 `index`、`role`（首拍 `opening` / 中间 `body` / 末拍 `closing`）、`start_secs` / `end_secs` / `duration_secs`、`ref_text`、`ref_chars`、`suggested_max_chars`（结束时间优先取字幕/whisper 自带结束标签，缺失时退下一拍起点、末拍退参考总时长；预算 = 未取整秒数 × 5 字/秒四舍五入，无时长时退化为参考句字数）、以及恒为空的 `new_text`。
  - `not_recovered[]`：明确写出「无文稿 ≠ 无人声」「部分缺时间戳」「只有起始秒按下一拍起点估算」「末拍结束未恢复」「画面分镜/转场/动效未做逐帧恢复」。
  - `review_checklist[]`：三组独立核对项（结构与节奏 / 原创与事实 / 合规与发布门禁）。
  - `reference_rights_note`：结构参考不等于照抄版权表达。
- `blueprint.md`：给人或 Agent 直接填写的表格与 `- [ ]` 审核清单（`|` 转义防破表，`[h:mm:ss]` 与 `bili` / `transcript.md` 同格式，表格整秒显示、预算按小数秒算）。

底层顺带修正：`src/extract/transcript.rs` 的 `Cue` 原来只存 `secs`（起始秒），把 SRT/VTT 的 `-->` 结束时间与 whisper JSON 的 `to`/`end` 丢掉，导致本地 `.srt` 没有视频容器时末拍只能标「未知」。现保留 `end_secs`（渐进式字幕延长与同秒合并同步刷新），原有 `transcript.md` / AI 提示词格式不变。

## 5. 未搬与后续候选（需另行确认）

- **不搬**：TS/React canvas 编辑器、托管模型钱包/积分、GSAP 动画场景、200+ 第三方模板、任何「自动发布到小红书/抖音」链路。
- **候选小切片（本轮未做）**：
  1. ~~蓝图填完 `new_text` 后的回填校验（字数是否超 `suggested_max_chars`、与 `ref_text` 的连续重合、文案 `copy_risk` / 导流扫描）~~ **已于 2026-12-26 落地：`moonpub extract <blueprint.json> --check-blueprint [--strict]`**，输出 `blueprint-check/v1`（`blueprint-check.json` / `blueprint-check.md`）；
  2. ~~把填好的槽位一键转成 `cards` 文案输入或 `write` brief~~ **已于 2026-12-26 全部落地**：`moonpub extract <blueprint.json> --export-cards [--declare-ai] [--title <title>]` 复用 `--check-blueprint` 门禁，一拍一卡导出 `blueprint.cards-source.md` 喂给 `moonpub cards`（`blueprint-cards-export/v1`）；`moonpub extract <blueprint.json> --export-brief [--title <title>]` 同样复用门禁导出 `blueprint.brief.md` 写作简报（`blueprint-brief-export/v1`，按拍列已填文案与字数预算、不回显 `ref_text`，可交给 `moonpub draft-from-inbox` 或 `moonpub write`）；
  3. ~~本地视频关键帧抽样拼图（`ffmpeg` tile 预览图）辅助人工填 `not_recovered` 里的画面分镜~~ **已于 2026-12-26 落地：`moonpub extract <本地视频> --contact-sheet [--sheet-frames <n>]`**，写出 `contact-sheet.png` / `contact-sheet.md`（默认 9 帧 3×3，1..=16 可调），manifest 增加可选 `contact_sheet`，`--blueprint` 记入 `visual_preview` 并在 `blueprint.md` 增 `画面抽样预览` 小节；只抽帧，不做镜头/转场识别，不去水印、不绕访问控制。
