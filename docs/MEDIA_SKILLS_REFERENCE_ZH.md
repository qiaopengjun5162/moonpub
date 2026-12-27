# 自媒体 Skill 外部参考与许可证审计（陈发财「18 个里能打的 6 个」）

> **来源**：陈发财（@Chenfacai0）X 长帖《实测了 18 个自媒体 Skill，真正能打的就这 6 个》
> **链接**：<https://x.com/Chenfacai0/status/2136227928425861453>（整理日期：2026-12-25）
> **口径说明**：本文件把三类信息分开标注——**实测**（`gh api` 查得的 star 数、license 字段、README/SKILL.md 原文、本机实跑输出）、**作者自述**（帖子里的涨粉、播放、点赞量，未经第三方核实）、**待核实经验**（写作/运营方法论）。外部 Skill 不是平台官方规则，不能替代 [PLATFORM_RULES_ZH.md](PLATFORM_RULES_ZH.md) 的红线。

## 1. 六个「能打的」Skill：帖子说法 vs 实测核对

帖子配了三张信息卡（不露脸视频、抖音切片、卡片渲染与运营对比图）和一张列表截图，推文在介绍第 5、6 个 Skill 时把 GitHub 链接截断成了 `http://github.com/op7418/Humaniz…` 与 `http://github.com/charlie947/social-m…`，完整仓库地址经核对如下。

| # | 仓库（完整链接） | 帖子定位 | 帖子标星 | 实测 stars（2026-12-25） | 实测许可证 | 关键核对结论 |
|---|---|---|---|---|---|---|
| 1 | [trustfuture/simon-skills](https://github.com/trustfuture/simon-skills) | 不露脸视频 | ⭐609 | 618 | MIT | 两类片型：**调查长片**（深色实拍底 + 黄绿大字）与**白板讲解**（米白纸面 + 手绘线条），一句选题出配音、字幕、封面与各平台文案 |
| 2 | [sakuraoxo-clio/weiyu-vibevideo-skills](https://github.com/sakuraoxo-clio/weiyu-vibevideo-skills) | 抖音切片 | ⭐606 | 623 | **CC BY-NC-SA 4.0（禁止商用）**（API 显示 `NOASSERTION`，README 写明禁止商用） | 「人后大字 + 圆窗关系图」视觉构图；帖子里的「单月涨粉 6w」「播放 XX 万」属**作者自述，未核实** |
| 3 | [comeonzhj/Auto-Redbook-Skills](https://github.com/comeonzhj/Auto-Redbook-Skills) | 小红书卡片渲染 | ⭐2600 | 2555 | **无 license 文件**（默认保留所有权利） | `STYLES.md` 定义 7 种渐变色系（`purple`/`xiaohongshu`/`mint`/`sunset`/`ocean`/`elegant`/`dark`）；宣传语「自动撰写、自动生成图片、自动发布」与 MoonPub 的小红书合规门禁**直接冲突** |
| 4 | [Xiangyu-CAS/xiaohongshu-ops-skill](https://github.com/Xiangyu-CAS/xiaohongshu-ops-skill) | 小红书运营闭环 | ⭐2700 | 2733 | **无 license 文件** | 闭环「分析 → 选题 → 创作 → 复盘 → 复刻」；选题卡 5 字段（≤20 字标题、观点标签、互动钩子、证据来源、风险提示）；同时含评论回复话术、托管等高风险描述（其 SKILL.md §5 自己又要求点发布前停下） |
| 5 | [op7418/Humanizer-zh](https://github.com/op7418/Humanizer-zh) | 中文去 AI 味 | ⭐21.1k | 25591 | MIT | 30 条去 AI 味规则；MoonPub `src/humanize.rs` 本就注明受它启发。本轮拿 AI 套话样文实测 MoonPub `humanize`，发现并修复了标点残留 bug（见 §3） |
| 6 | [charlie947/social-media-skills](https://github.com/charlie947/social-media-skills) | 自媒体钩子/社媒写作 | ⭐4.4k | 5023 | MIT | **实际是 LinkedIn 导向**，不是小红书通用 Skill：`hook-generator` 生成 LinkedIn 两行钩子（开场句 ≤40 字符 + 反差句 ≤40 字符），读取 `about-me.md` / `voice.md` |

> 星标漂移说明：帖子发布到整理之间 star 数自然增长（如 Humanizer-zh 从 21.1k 涨到 25,591），第 3、4 个帖子为取整宣传口径。这里统一以 `gh api repos/<owner>/<repo>` 返回值为准。

## 2. 许可证与合规审计：哪些能搬，哪些只能看思路

MoonPub 本身以 MIT 开源并可商用分发，因此外部代码/模板能不能进仓，先看许可证，再看平台红线：

| 仓库 | 许可证结论 | MoonPub 处理原则 |
|---|---|---|
| `trustfuture/simon-skills`（MIT） | 可合法借鉴，若复制实质代码需保留原版权声明与 MIT 许可文本 | 优先**独立实现思路**；若未来引入其视觉参数，注明出处并核对版权头 |
| `weiyu-vibevideo-skills`（CC BY-NC-SA 4.0） | **禁止复制代码、模板或提示词正文进本仓**（NC 非商业 + SA 相同方式共享均与 MIT 可商用分发冲突） | 只吸收高层次视觉构图概念（「人物/主视觉之后压大字标题」「圆窗承载关系图」），由 MoonPub 独立设计与实现 |
| `Auto-Redbook-Skills`（无 license） | **法律上默认保留所有权利，不能复制代码/CSS/文案模板** | 只参考「多套渐变色系」这一公开设计思路，自行写 CSS 主题 |
| `xiaohongshu-ops-skill`（无 license） | 同上，**不能复制代码与提示词** | 只对照工作流结构；不引入自动评论回复、私信托管等高风险自动化 |
| `Humanizer-zh`（MIT） | 可参考规则与思路，注明来源 | `src/humanize.rs` 头部已注明参考链接；继续走纯本地确定性规则路线 |
| `social-media-skills`（MIT） | 可参考 hooks 角度与「只用真实经历」原则 | 不照搬 LinkedIn 两行 ≤40 字符的硬格式到小红书（小红书标题上限 20 字，正文前 3 行逻辑不同） |

### 平台红线层面的取舍（不能移植的功能）

1. **「自动生成图片 + 自动发布」宣传不等于平台允许**：MoonPub 的小红书车道坚持「本地预演 → 人工手机预览确认 → 最后一下发表由用户确认」，且对 AI 生成内容要求勾选平台 AI 声明（见 `AGENTS.md` 与 [PLATFORM_RULES_ZH.md](PLATFORM_RULES_ZH.md)）。任何主打「全自动托管发小红书、自动回评论/私信」的流程都不作为 MoonPub 自动执行路径引入。
2. **「复刻爆款 / Viral Copy」有抄袭与事实编造风险**：MoonPub 的事实封签与台账原则要求内容基于真实素材与真实经历，不能为了套钩子编造数字、案例或效果。

## 3. 本轮直接落地的改进：`moonpub humanize` 标点残留修复

参考第 5 个 Skill（Humanizer-zh）实测 MoonPub 自带的离线版 `humanize`，输入典型 AI 套话样文：

```text
在这个时代，我们不难发现，AI 工具无疑是一把双刃剑。它不仅能够提升效率，更重要的是赋能创作者。总而言之，未来可期！
```

**修复前输出（实测）**：

```text
在这个时代，我们不难发现，AI 工具无疑是一把双刃剑。它不仅能够提升效率，更重要的是帮助创作者。总的来说，！
```

问题暴露得很典型：

- `未来可期` 被删掉了，句末感叹号 `！` 却被留在前一句后面，变成 `总的来说，！`；
- `总而言之` 被换成 `总的来说`、`综上所述` 被换成 `总结一下`——只是把套话换成了另一个套话；
- `collapse_punctuation` 只在阶段 1、5 跑，阶段 6 破折号转逗号之后没有收尾，且只处理全文开头的逗号、不处理每一行。

**修复后输出（同一文件实跑）**：

```text
AI 工具无疑是一把双刃剑。它不仅能够提升效率，更重要的是帮助创作者。
```

具体改动（`src/humanize.rs`）：

- 开场填充补 `在这个时代，` / `我们不难发现，`；`总而言之` / `综上所述` 连同紧随逗号直接删除，不再换皮；
- 通用结论（`未来可期` 等 6 条）连同前面的 `，…！/。/？` 或自带的句末标点一起删除，避免孤儿感叹号；
- 新增阶段 7（所有阶段之后）统一跑按行清理：合并 `，，`/`。。`、修 `，！`/`，？`/`。，`、去行首/行尾悬空逗号（保留缩进、列表与 `---` 分隔线），整行只剩残留标点时清成空行，并修正破折号替换后相邻逗号未合并的问题。

**仍未覆盖的边界（诚实说明）**：MoonPub `humanize` 是纯离线字符串规则（8 个回归测试锁住），不会重写句子结构、不做句式长短节奏重排，也不调 LLM；它适合在 `render --humanize` 前快速去掉显眼的套话与口头禅，不等于 Humanizer-zh 30 条规则的完整语义改写能力。

## 4. 6 个 Skill 与 MoonPub 现有能力的对照

| Skill 方向 | MoonPub 现有对应能力（源码注册表 `src/help.rs`） | 差距 / 不引入项 |
|---|---|---|
| 不露脸视频 / 白板讲解 | 视频侧只有摄入（`intake_video`）与多平台发布车道（`channels-publish`/`douyin-publish`/`bili`/`youtube`），**无内置 TTS 配音、白版手绘动画或一键出片生成器** | 属于生成侧新赛道，不在本轮直接引入；若后续做，优先 MIT 许可参考 + 独立实现，不碰非商用许可代码 |
| 抖音切片视觉（人后大字、圆窗关系图） | 公众号排版主题（31 套）、封面（`cover` 22 套风格 + `cover-safe-zone`）、卡片（`cards --png` 1080×1440，超框像素级硬拒） | 视频关键帧叠加字幕/关系图是不同渲染管线，只记录构图概念，不复制其模板 |
| 小红书卡片渲染（渐变色系） | `cards`（出卡片计划与 PNG，编号唯一、溢出一律 rc=65 拒绝并清残图；`--style classic/sunset/ocean/midnight` 内置三套自研渐变色系）+ `xhs-package` 离线合规包 | 已独立写 CSS 落地三套渐变色系（未抄无 license 源码）；「自动发布」保持人工确认 |
| 小红书运营闭环 | `radar`（选题样本与涨速）、`xhs-analyze`（只读抓自己笔记后台指标，纯确定性算术）、`feedback`（发布后指标记录与复盘建议）、`loop`（输入→输出→归档→复盘→优化闭环检查） | 闭环骨架 MoonPub 已具备，且更强调只读与确定性；值得借鉴的是选题卡显式列 **「证据来源」与「风险提示」** 两栏——与 MoonPub `Evidence` 出处约束一致；不引入评论/私信托管 |
| 去 AI 味 | `humanize`（本轮已修）+ AI 稿件 `ai_generated: true` frontmatter 自动标记与发布门禁 | 保持离线确定性定位；AI 声明门禁不因去 AI 味而关闭 |
| 钩子生成（LinkedIn 风） | [CONTENT_QUALITY_REFERENCE_ZH.md](CONTENT_QUALITY_REFERENCE_ZH.md) §6 已收录小红书向钩子生成器提示词；`src/ai_brief.rs::PRE_WRITE_BRIEF` 第 8 条已补 6 个带事实约束的备选角度 | 已落地 6 个备选角度（数字开场 / 反常识 / 个人转变 / 权威引用 / 承认失误 / 未来冲击），不是必填配额；落笔必须遵守「只写真实经历、不编数字与事实」与 `copy_risk`/`diversion` 门禁 |

## 5. 结论：吸收什么，不搬什么

- **已吸收（本轮落地）**：`humanize` 去套话不换皮、通用结论连句末标点一起删、最终按行标点清理；沉淀本参考文档并登记到 `docs/REFERENCES.md`。
- **后续可独立评估的小切片**（需单独 PR 与用户确认）：① ~~`card_html` 自研 2–3 套渐变色系卡片样式~~ **已于 2026-12-26 落地：`moonpub cards --style classic|sunset|ocean|midnight`**（`classic` 默认保持原浅色网格 + `theme` 主色；`sunset` / `ocean` / `midnight` 是自研渐变底色与墨色，只改配色，不动字号、内边距与浏览器溢出实测；未知风格名在读取文章前报错，实际风格写进计划/摘要/JSON/manifest）；② ~~选题建议输出补充「证据来源 / 风险提示」字段展示（基于已有数据，不编来源）~~ **已于 2026-12-27 落地：`radar suggest` 每处钩子打印 `证据来源：<source> · 定位：<ref_id>`，末尾追加「证据来源与风险提示」段**（只汇总本轮实际读到的正文钩子/标题候选/`trends.jsonl` 样本/反馈/复盘计数，稀疏样本、缺 `url` 或互动字段、无出处钩子剔除、标题体检与历史读取失败均按真实数据提示，不编来源、不预测平台）；③ ~~写作提示词里补充 6 个钩子切入角度（带事实约束）~~ **已于 2026-12-27 落地：`src/ai_brief.rs::PRE_WRITE_BRIEF` 第 8 条**（`write` / `draft-from-inbox` 共用；数字开场 / 反常识 / 个人转变 / 权威引用 / 承认失误 / 未来冲击只作 1–2 类备选，非必填；数字须来自素材或可核对本地数据、引用须有素材内真实出处、不虚构经历或黑历史、不编时间表/百分比/算法结论，发布前仍走 `copy_risk` / `diversion` 门禁）。
- **明确不引入**：非商用（CC BY-NC-SA）或无 license 仓库的代码/模板复制；小红书自动发布托管、自动评论回复/私信话术自动化；LinkedIn ≤40 字符两行格式生搬到小红书。
