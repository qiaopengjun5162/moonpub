# MoonPub 参考资料

本文档记录 MoonPub 开发过程中参考的所有项目、工具和文章。

---

## 一、微信公众号排版

### 图文教程制作指南（用户提供离线 HTML）

- **来源**: 用户 2026-12-22 提供的离线指南《图文教程制作指南》（无公开链接）
- **说明**: 如何整理一份更详细的图文教程：一步一事、每步动作/预期/验证/兜底、含糊写法改可执行写法、劝退词、图注编号、占位符、三列排错表、八模块骨架
- **吸收记录**: `docs/TUTORIAL_GUIDE_REFERENCE_ZH.md`

### doocs/md

- **地址**: <https://github.com/doocs/md>
- **Stars**: 12k+
- **说明**: 开源微信 Markdown 编辑器，支持图床、AI 写作、Chrome 扩展
- **对我们启发**: CSS 主题参考、图片处理方案、多图床支持架构
- **在线版**: <https://md.doocs.org/>

### markdown.com.cn/editor

- **地址**: <https://markdown.com.cn/editor/>
- **说明**: 在线 Markdown 编辑器，微信排版工具
- **对我们启发**: 实时预览用户体验参考

### wechat-publish-template

- **地址**: <https://github.com/limin112/wechat-publish-template>
- **Stars**: 214
- **说明**: Claude Code Skill，橙黑赛博朋克风格公众号排版
- **对我们启发**: **Block 模板系统的直接参考**。data-block 属性、`<table>` 布局、cover/intro/callout/steps/summary/cta 模块设计

### wechat-format

- **地址**: <https://github.com/lyricat/wechat-format>
- **Stars**: 4.5k
- **说明**: 经典 Web 编辑器，Markdown → 微信 HTML

### mdnice

- **地址**: <https://mdnice.com>
- **说明**: 在线 Markdown 编辑器，支持微信、知乎、掘金多平台

### wenyan (文颜)

- **地址**: <https://github.com/caol64/wenyan>
- **Stars**: 998
- **说明**: 支持微信/今日头条/知乎多平台排版美化

---

## 二、微信 API 与发布

### md2wechat

- **地址**: <https://github.com/geekjourneyx/md2wechat-skill>
- **Stars**: 2.8k
- **说明**: Go 语言微信公众号 CLI，40+ 主题、AI 配图、草稿推送
- **对我们启发**: WeChat API 调用流程、draft.json schema、主题系统设计
- **官网**: <https://www.md2wechat.cn/>

### md2wechat 模板库

- **地址**: <https://github.com/md2wechat/md2wechat-templates>
- **说明**: 10 组开箱即用的文章骨架（技术教程/观点/周报/产品发布等）
- **对我们启发**: `:::module` 语法设计、结构化排版组件

### awesome-wechat-markdown

- **地址**: <https://github.com/md2wechat/awesome-wechat-markdown>
- **Stars**: 4
- **说明**: 微信公众号 × Markdown 生态工具地图
- **对我们启发**: 生态全貌、竞品分析

### md2wechat org

- **地址**: <https://github.com/md2wechat>
- **说明**: md2wechat 品牌主页和生态入口

### obsidian-md2wechat

- **地址**: <https://github.com/geekjourneyx/obsidian-md2wechat>
- **Stars**: 227
- **说明**: Obsidian 插件，一键从 Obsidian 推送草稿到微信
- **对我们启发**: MoonPub Obsidian 插件的产品形态参考

### wechatsync

- **地址**: <https://github.com/wechatsync/Wechatsync>
- **Stars**: 2.6k
- **说明**: 一键同步文章到多平台（知乎/掘金/公众号等）的浏览器插件

### article-tools

- **地址**: <https://github.com/eternityspring/article-tools>
- **Stars**: 395
- **说明**: 一套封面制作和微信公众号排版工具（纯 HTML，零安装）
- **对我们启发**: draft.md 格式、封面生成器、零安装理念

---

## 三、微信 AI 生态

### Clawbot / iLink Bot API

- **说明**: 2026 年腾讯官方开放的个人微信 Bot API
- **协议**: HTTP/JSON，长轮询，无需公网地址
- **接入域名**: ilinkai.weixin.qq.com
- **相关文章**:
  - Clawbot 工作流占座 (36kr): <https://36kr.com/p/3739641264177155>
  - iLink Bot API 深度解析: <https://zeeklog.com/wei-xin-zhong-yu-kai-fang-guan-fang-bot-api-clawbot-cha-jian-shen-du-jie-xi-ai-kai-fa-zhe-de-xin-ji-yu-10>
  - cc-weixin (200 行桥接器): <https://blog.csdn.net/kilohester/article/details/161430731>

### 微信 AI 生态开放 (2026.06)

- **说明**: 微信公开课官宣面向开发者提供接入微信 AI 生态能力
- **来源**: 澎湃新闻 2026-06-08

---

## 四、AI 写作与文字处理

### Humanizer-zh

- **地址**: <https://github.com/op7418/Humanizer-zh>
- **说明**: 中文去 AI 味 Codex Skill
- **对我们启发**: **moonpub humanize 命令的直接参考**。20+ 规则：填充语、AI 词汇、排比打破、破折号、过度修饰、通用结论
- **来源**: 翻译自 blader/humanizer，参考 hardikpandya/stop-slop

### stop-slop

- **地址**: <https://github.com/hardikpandya/stop-slop>
- **Stars**: 9.8k
- **说明**: AI 文本痕迹去除 Skill 文件（Humanizer-zh 的原始参考源）

### dbskill

- **地址**: <https://github.com/dontbesilent2025/dbskill>
- **说明**: 中文内容诊断工具 — 选题、商业表达、hook、标题、爆款拆解

### content-research-writer

- **地址**: <https://github.com/ComposioHQ/awesome-codex-skills/tree/master/content-research-writer>
- **说明**: 完整写作流程 Skill — 选题→资料→提纲→引用→初稿

### NotebookLM Claude Code Skill

- **地址**: <https://github.com/PleasePrompto/notebooklm-skill>
- **说明**: 基于已有资料库写作的 Skill，适合行业研究和深度文章

### khazix-skills

- **地址**: <https://github.com/KKKKhazix/khazix-skills>
- **说明**: 公众号长文和万字研究报告 Skill

---

## 五、配图与视觉生成

### ian-xiaohei-illustrations

- **地址**: <https://github.com/helloianneo/ian-xiaohei-illustrations>
- **说明**: 中文文章配图 Skill，"小黑"风格插画
- **对我们启发**: MoonPub 配图系统参考 — 从文章观点/情绪/隐喻生成插画

### guizang-social-card-skill

- **地址**: <https://github.com/op7418/guizang-social-card-skill>
- **说明**: 小红书图文 + 公众号封面生成 Skill
- **对我们启发**: 文章→多张卡片分发，封面模板参考

### guizang-ppt-skill

- **地址**: <https://github.com/op7418/guizang-ppt-skill>
- **Stars**: 16k
- **说明**: AI 生成 HTML 幻灯片，编辑杂志和瑞士风格布局
- **对我们启发**: HTML 模板渲染 → 配图/封面生成的可行路径

### baoyu-skills

- **地址**: <https://github.com/JimLiu/baoyu-skills>
- **说明**: 中文创作者的视觉工具箱 — 封面图/信息图/结构图/图解

### html-anything

- **地址**: <https://github.com/nexu-io/html-anything>
- **说明**: Markdown/文案 → HTML 页面/海报/卡片/PNG

---

## 六、浏览器自动化

### Playwright MCP

- **地址**: <https://github.com/microsoft/playwright-mcp>
- **Stars**: 7.3k
- **说明**: 微软官方 Playwright MCP Server
- **相关文章**: 2026 年 AI Agent 浏览器操控实践

### playwright-cli

- **地址**: npm `@playwright/cli`
- **说明**: Playwright 的 CLI 封装，Bash 通道操作，比 MCP 省约 4 倍 Token
- **MoonPub 用途**: 微信后台浏览器自动化的临时方案
- **相关文章**: "用 playwright-cli 实现前后端全链路联调" (费曼的技术工坊)

### Agent-Reach

- **地址**: <https://github.com/Panniantong/Agent-Reach>
- **Stars**: 119,897（2026-12-13 用 `gh api repos/Panniantong/Agent-Reach` 实测；旧值 26.2k 已过期）
- **语言**: Python
- **说明**: AI Agent 跨平台互联网读写脚手架。封装 twitter-cli、yt-dlp、rdt-cli、gh CLI、Jina Reader 等工具，让 Agent 免费搜索和阅读 Twitter/Reddit/YouTube/GitHub/B站/小红书/LinkedIn/RSS
- **对我们启发**: `moonpub fetch` 和 `radar scrape` 的数据源接入方案 — 用成熟 CLI 工具替代 API 付费，零配置可插拔架构

### Obscura

- **地址**: <https://github.com/h4ckf0r0day/obscura>
- **Stars**: 15k
- **语言**: Rust
- **说明**: AI Agent 和网页抓取的 headless 反检测浏览器
- **MoonPub 用途**: 替代 playwright-cli，实现 `moonpub backend` 纯 headless 微信后台自动化

### CloakBrowser

- **地址**: (Python Package)
- **说明**: 58 个 C++ Chromium 源码补丁的反检测浏览器
- **相关文章**: Playwright/CloakBrowser/BrowserAct 三工具横评

### BrowserAct

- **地址**: <https://github.com> (相关仓库)
- **Stars**: 2.2k
- **说明**: 面向 AI Agent 的浏览器自动化平台（索引化交互 + 反检测 + CAPTCHA）

---

## 七、Rust 与 AI 开发

### rust-template

- **地址**: <https://github.com/qiaopengjun5162/rust-template>
- **说明**: 项目开发模板参考（Rust 全栈 + WASM 模式）

### AI Coding 实践

- **相关文章**: PingCAP/Data & AI Meetup 分享实录 — "从古法编程手艺人进化到 AI 软件工厂厂长"
- **核心观点**: Rust 编译器是 AI 最强的 oracle（判定者），形成短反馈回路

### lakehq/sail（RustChinaConf 2026 演讲：用 Rust 重建 Spark）

- **地址**: <https://github.com/lakehq/sail>
- **许可证**: Apache-2.0
- **视频**: <https://www.bilibili.com/video/BV1tSk6zJEme>（Heran Lin，Rust语言中文社区）
- **对我们启发**: 「计划与执行分离、计划可解释」→ `publish-all` 抽纯计划层 `src/publish_plan.rs` 并新增 `--explain`（`publish-plan/v1`）；对照结论见 `docs/SAIL_REFERENCE_ZH.md`
- **调研日期**: 2026-12-16（B 站音频本地转写 + 仓库文档核对；只借思想独立实现）

### 规范驱动（Spec-Driven Development）

- **来源**: 用户 2026-12-22 提供的十二页幻灯片：《为什么AI编程需要规范驱动：从“快”到“稳”》《AI编程中的规范驱动模式》《软件开发范式：氛围编程 -> 规范驱动开发》《传统开发、提示驱动与规范驱动的区别》《Spec-Drive: 用可执行的规范，统一软件研发全过程》《SDD 的三个实施层级》《一份高质量 Spec 应包含什么》《适合 AI 编程的 Spec 模板》《什么是高质量 Spec-不好的 Spec》《什么是高质量 Spec-好的 Spec》《SDD 挑战与展望》《规范驱动模式（Spec-Driven）：软件研发过程遵循可执行的规范，保障代码生成质量》（前十一页为公开通用资料整理，无公开链接；第十二页带 hw 水印，属华为内部培训口径）
- **核心观点**: 先把目标、边界、约束和验收标准说清楚，再让 AI 大规模生成；流程是「业务需求 → 规格（可验证、可追踪、结构化描述需求）→ 设计（接口与数据契约）→ 实现 → 测试（自动化验证规格）」；氛围编程（Karpathy 2025-02 提出）适合个人 / 初创 / 原型，规范驱动面向企业 / 大型 / 复杂项目，方法论从 TDD（单元正确性）→ BDD（功能行为）→ SDD（系统设计与约束）从「验证」走向「指导」；核心理念是人类定义「做什么」、AI 实现「怎么做」，Spec 是人机「协作契约」；与传统手工开发 / 提示驱动相比，差异在「源头工作」是什么（结构化 Spec、人机协同按规格执行、围绕规格版本化、可追踪性强 / 需求到代码可映射、验收标准和测试前置）；第五页「用可执行的规范」对比传统与 Spec-Driven 研发链路：自动生成规范文档 → 需求设计 → 架构设计 → 任务规划 → 代码生成 → 代码检查与自主修复 → 单测生成 → 集成测试，交付周期「周/月级 → 小时/天级」，三组差异在提高交付效率（人工 vs 全流程自动化）、控制交付风险（项目延期 vs 从源头控制）、加强团队协作（沟通壁垒 vs 以 Spec 为唯一参考依据）；第六页给出三个实施层级：Spec-First（人工写规范、AI 辅助生成代码，单次任务先写规格用完即弃，竞品 OpenSpec / Spec Kit）、Spec-Anchored（规范与代码双向同步、修改代码需反向更新规范，规格是活文档，竞品 Kiro）、Spec-as-Code（规范本身就是可执行的配置文件、直接驱动系统运行，代码只是编译产物，竞品 CodeAgent / Tessl）；第七页给出高质量 Spec 的形状：规格不是一段长提示，而是一组可沟通、可验证、可执行的结构化信息，8 个组成块（背景与目标、范围与非目标、用户角色与场景、功能需求、非功能要求、约束与假设、接口 / 数据 / 契约、验收标准与任务拆解）、四个关键要素（背景为什么做 / 范围做什么不做什么 / 约束技术栈合规安全时限 / 验收如何判断已完成）、四条关键原则（描述要具体、边界要清楚、验收要可验证、任务要可拆分）；第八页给出「适合 AI 编程的 Spec 模板」：建议用 Markdown 结构（便于人写、AI 读、版本管理和后续复用），10 节模板（背景与目标、业务范围 / 非目标、用户角色与核心场景、功能需求、非功能要求、约束与假设、接口与数据契约、验收标准、任务拆解、风险与待确认问题）、5 条写作要领（用明确语言表达必须 / 应当 / 不允许；范围内与范围外分别写清楚；每条需求尽量对应一个可验证结果；把输入、输出、异常和边界条件写出来；先写验收标准再让 AI 展开实现任务）与把 Spec 作为版本化文件保存的落盘建议（spec.md / design.md / tasks.md）；第九页用一份「登录功能」反例规格逐节演示坏味道（背景与目标语言模糊、没有必须 / 应当；业务范围 / 非目标范围不清、没写不允许；功能需求不可验证、缺边界条件；非功能要求量化缺失、用「尽量」；约束与假设过于笼统；接口与数据契约输入输出不完整、无异常定义；验收标准主观不可验证；任务拆解与验收标准无映射、粒度随意；风险与待确认问题空白或敷衍）；第十页给出与反例配套的「好的 Spec」：同一「登录功能」规格 10 节齐全，每节写出可验证细节（必须 / 应当 / 不允许情态词、FR-01~FR-06 与 AC-01~AC-06 编号、量化阈值 95% ≤ 200ms / 1000 并发失败率 < 0.1%、`POST /api/v1/login` 请求 / 200 / 400 / 401 / 403 / 500 响应与边界条件、任务 ↔ 验收映射、风险缓解与待确认问题）；第十一页《SDD 挑战与展望》列出四条现实挑战（工作流适配性不足：固定工作流难适配不同规模问题，小 bug 被过度拆分、中等需求生成冗余文档；文档审查负担过重：「审查代码」变为「审查规格」，冗长文档的审查效率反而低于直接审查代码；AI 执行偏差风险：忽略部分指令或过度执行规则，更大上下文窗口未完全解决理解不精准问题；功能与技术规格分离难：「做什么」与「怎么做」边界模糊、行业缺乏成熟分离标准），未来展望给出核心价值（建立人机「协作契约」，减少 AI 编码不确定性，让开发聚焦功能意图而非语法细节）与四条成熟关键（更灵活的工作流、优化 Spec 简洁性与审查体验、建立功能 / 技术规格行业分离标准、明确目标用户与角色协作模式），底部以成功关键收束三组平衡（规格结构化与灵活性、AI 自动化与人类控制、前期投入与长期收益）；第十二页给出流程总览：用户意图 → 需求分析 → spec.md → 架构设计 → design.md → 任务设计 → tasks.md → 任务执行 → 代码 → 测试覆盖 → 测试，三项承诺「全流程自动化 / 代码生成高质量 / 过程可控可追溯」，六个实践格（需求分析：华为 IPD / 敏捷需求最佳实践；任务规划：结合 DevSecOps 经验分解任务；架构设计：融合华为优秀架构实践；代码规范：华为 Clean Code 规范质量标准；测试设计：沉淀华为测试优秀方法论及实践；用例生成：结合华为测试自动化工厂、用例全面覆盖）
- **对我们启发**: 跟踪库里的 `docs/superpowers/specs/*.md` 此前没有任何机器检查 → 新增 `spec-lint` 最低结构门禁（缺目标 / 范围 / 可验证验收标准即红）并接进 `just check` 与 CI，随后把门禁切到 `--strict`（边界与仓库路径引用也计入失败，接线由 `tests/gates_selftest_contract.rs` 钉住）；第三页的「验证 → 指导」补充确认门禁 / 测试属验证层、`spec-lint` 补指导层最低形状，不照搬企业级 SDD 全套；第四页的「规格到代码强映射」未实现（仅承诺层核对与字符串启发式路径引用），不宣称全仓 spec-first；第五页的自动规划 / 自动编码 / 自主修复流水线与「Spec 唯一参考依据」不移植；第六页的层级对照：规格文档层停在 Level1 Spec-First（设计留档、无反向更新机制），台账层（promises/evidence/invariants/gates/clean）只有 Level2 的局部对账形状（登记 ↔ 测试/门禁核对，不是 spec.md 与代码双向同步），Level3 Spec-as-Code 不采用（可执行配置只驱动门禁判定，不生成代码）；OpenSpec / Spec Kit / Kiro / CodeAgent / Tessl 只登记参考不引入；第七页的形状对照：`spec-lint --strict` 只对应其中三块的最低标题形状（背景与目标 → `goal`，范围与非目标 → `scope` + `boundary`，验收标准 → `acceptance` + `acceptance_items`）与 `traceability` 的路径引用启发式；用户角色与场景 / 功能需求 / 非功能要求 / 约束与假设 / 接口·数据·契约 / 任务拆解无规则，存量 6 份规格也没有「用户角色与场景」「非功能要求」命名节，本轮不新增规则（强加会逼出空壳标题、存量全红）；「描述要具体」「任务要可拆分」无机械检查，不把 `spec-lint` 改成质量评分器；第八页的模板对照：`spec-lint --strict` 只覆盖 10 节里的 3 节最低形状（背景与目标 → `goal`，业务范围与非目标 → `scope` + `boundary`，验收标准 → `acceptance` + `acceptance_items`）加 `traceability` 路径引用启发式，其余 7 节无规则（本地未跟踪的 `.codeartsdoer/specs/<topic>/{spec,design,tasks}.md` 更接近模板，但不在门禁里）；5 条写作要领只有「范围内与范围外分别写清楚」有对应规则、「每条需求对应可验证结果」只在承诺台账层成立；不往 `docs/superpowers/specs/` 放模板文件，不把模板做成新命令；第九页的反例规格实测：默认档 `[OK] spec.md：建议补 [traceability]` 退出 0，`--strict` 仅因未提仓库路径 / 命令退出 1，9 个反例全部漏过（`title` 由第一个 H1 满足、`boundary` 因标题带「非目标」放行）——正好印证「只查结构，不查质量」；不新增质量检查 / 评分器，不改写存量规格去贴合模板，反例只放临时目录、不入库；第十页好规格实测：默认档 `[OK] spec.md：建议补 [traceability]` 退出 0、`--strict` 仅因未提仓库路径 / 命令退出 1，与坏规格判定逐字相同——`spec-lint` 分不出好与坏，正例的编号 / 量化阈值 / 异常码 / 边界 / 任务映射都不被检查；不因正例加严规则、不把正例入库；对照结论见 `docs/SPEC_DRIVEN_REFERENCE_ZH.md`；第十一页逐项对照：`just fast` / `just check` 分档、`./scripts/mutants.sh` 差量档、`./scripts/lint-docs.sh --changed` 与不进 check 链的审计者只部分缓解工作流适配，`spec-lint --strict` 输出短但 `docs/superpowers/specs/*.md` 6 份仍需人工评审且无审查效率度量，门禁链 + `tests/module_boundaries.rs` + 人工确认最后一下发表只部分缓解 AI 执行偏差，跟踪规格仍偏设计留档且不引入行业分离标准，`docs/AI_COLLABORATION_PROTOCOL_ZH.md` 与 `AGENTS.md` 部分对「协作契约」与角色模式；四条现实挑战是行业级难题不宣称已解决，不把未来展望写成产品路线图，不新增门禁或 `invariants.toml` 编号，本页无新样例不重跑 `spec-lint` 实测；第十二页逐项对照：三分文件只在本地未跟踪 `.codeartsdoer/specs/<topic>/` 里、跟踪规格是单文件，无端到端流程追踪；不引入华为 IPD / DevSecOps / Clean Code / 测试自动化工厂等内部方法论；不宣称全流程自动化、一次生成正确率提升与用例全面覆盖；不新建流水线或模板；随后按资料做了一轮实际优化：`spec-lint` 新增仓库路径存在性核验（`--root` 默认当前目录，`--strict` 下反引号里以 `src/` 等仓库前缀开头的路径不存在即失败）与不阻断质量提示（`--advice` 只报验收条目里的模糊词 / 缺可核对线索，不改退出码），`--selftest` 扩到 14 个场景、`tests/spec_lint.rs` 增路径与提示契约测试；第二轮再扩 `--advice`：验收标题强键优先（不再把 `## Testing Strategy` 编进验收序号）、占位符残留（跳过代码块与行内代码）、只写「暂无」的空壳风险节，`--selftest` 18 个场景，仍只提示不阻断；第三轮收紧结构判定：必需项与边界标题只认 level ≥ 2 的节标题（H1 文档标题不能冒充 `goal` / `scope` / `acceptance` / `boundary`）、验收条目与 `--advice` 验收扫描跳过围栏代码块，`--selftest` 21 个场景；第四轮收紧 setext 标题与边界正文口径：`collect_headings` 识别 `===` / `---` 下划线式标题（跳过围栏与开头 frontmatter；空行后的 `---` 只是水平线），`has_boundary` 只看围栏与行内代码之外的正文行，`--selftest` 23 个场景；仍不做评分器、不加门禁
- **调研日期**: 2026-12-22

---

## 八、相关工具清单（awesome 精选）

| 类型 | 工具 | 说明 |
|------|------|------|
| Web 编辑器 | doocs/md, mdnice, wechat-format | 浏览器端排版 |
| CLI | md2wechat, wechatsync | 命令行发布/同步 |
| Agent Skill | Humanizer-zh, dbskill, content-research-writer | Codex/Claude Code 写作 |
| 视觉 | guizang-ppt, ian-xiaohei, baoyu-skills | 配图/封面/PPT |
| 浏览器 | playwright-cli, Obscura, CloakBrowser | 自动化 |
| MCP | wenyan-mcp, md2wechat-mcp-server | AI 直连发布 |

---

## 九、排版工具与编辑器

### 135编辑器

- **地址**: <https://www.135editor.com/>
- **说明**: 微信公众号排版编辑器，提供大量模板
- **对我们启发**: 读书笔记模板结构、封面图规范（900x383px 2.35:1）

### 壹伴

- **地址**: <https://yiban.io/>
- **说明**: 公众号运营工具，文章开头结尾方法论
- **对我们启发**: SCQA 开头法、结尾 CTA 设计

### 小墨鹰编辑器

- **地址**: <https://www.xmyeditor.com/>
- **说明**: 2026 最新微信公众号排版指南
- **对我们启发**: 配色方案、字体大小规范

---

## 十、内容创作 Agent Skills

### baoyu-skills

- **地址**: <https://github.com/jimliu/baoyu-skills>
- **说明**: 公众号/文章自动配图、信息图、知识漫画生成 + 一键发布到微信/X
- **对我们启发**: 自动配图 pipeline、多平台一键发布

### claude-blog

- **地址**: <https://github.com/AgriciDaniel/claude-blog>
- **说明**: 全流程博客/长文写作套件（30+ 子 Skills + 5 Agent），5-gate 质检，SEO + AI 引用双优化，10 分钟出稿

### awesome-agent-skills

- **地址**: <https://github.com/VoltAgent/awesome-agent-skills>
- **说明**: 1000+ 精选 Agent Skills 合集，内容创作类超多，一站式安装

### awesome-claude-skills (ComposioHQ)

- **地址**: <https://github.com/ComposioHQ/awesome-claude-skills>
- **说明**: content-research-writer 等，研究+大纲+写作+引用+迭代反馈

### social-media-skills

- **地址**: <https://github.com/blacktwist/social-media-skills>
- **说明**: 社交媒体内容全套（帖子、线程、钩子、复用、分析），教 AI 懂你的声音和平台算法

### alirezarezvani/claude-skills

- **地址**: <https://github.com/alirezarezvani/claude-skills>
- **说明**: content-creator 等营销写作 Skills，博客、SEO、Landing Page 高效生成

---

## 十一、用户分享的参考链接

### Medeo（medeo.app）

- 产品：对话式 AI 视频 Agent → Creative OS，把「趋势发现 → 生成 → 发布 → 复盘」做成一条可回看的闭环；Recipe 模板库把爆款格式复用到下次创作。
- 吸收点：moonpub 已有 `radar`（发现）、`publish-all`（分发）与 `feedback`（复盘），但 `xhs-analyze` 抓到的指标此前靠人肉抄进 `feedback add`。本轮补 `feedback sync-xhs` 把这一段自动化，并给 `feedback report` 补 `--window 7d|30d` 的首尾快照增长；对齐以台账 note id 为强键、标题兜底显式开启、默认预览。
- 不移植：时间轴编辑、多模型视频生成、云端协作 —— moonpub 是本地优先的发布 CLI，不做视频生成。
- 注意：`feedback` 模块来自 2026-12-20 主工作区未提交 WIP，2026-12-21 由 P2 分支接管并一起提交。

### B 站视频

- 张汉东《Rust 与黑灯软件工厂》: <https://www.bilibili.com/video/BV1tSk6zJE2t>
  - 吸收记录: `docs/BLACK_FACTORY_REFERENCE_ZH.md`

### Twitter/X 参考推文

- wsl8297 教程: <https://x.com/wsl8297/status/2063516310798250395>
  - 内容: Claude Code + Obsidian 构建推特内容素材库完整教程
  - 已保存到: `docs/TWITTER-CONTENT-SYSTEM.md`
- Smartpigai 工具推荐: <https://x.com/Smartpigai/status/2063095358075597009>
  - 内容: 高效获取热点的 13 个工具推荐（NewsNow、今日热榜等）
- Stanley 10 个自媒体与内容爆款法则: <https://x.com/Stanleysobest/status/2135727372863508648>
  - 吸收记录: `docs/CONTENT_QUALITY_REFERENCE_ZH.md`（选题与标题、一鱼多吃）
- 小墨同学转 Cuvii 中文交互式排版笔记: <https://x.com/xiaomovps/status/2136442527364665383> · <https://cuvii.dev/notes/zh/typography/>
  - 吸收记录: `docs/CONTENT_QUALITY_REFERENCE_ZH.md`（排版数值清单）
- Serena 木瓜转 Yooee 小红书起号完全指南: <https://x.com/369Serena/status/2136285455784227300>
  - 吸收记录: `docs/CONTENT_QUALITY_REFERENCE_ZH.md`（7 层钩子漏斗、爆款钩子生成器提示词）
- 陈发财「实测 18 个自媒体 Skill，能打的 6 个」: <https://x.com/Chenfacai0/status/2136227928425861453>
  - 吸收记录: `docs/MEDIA_SKILLS_REFERENCE_ZH.md`（6 个仓库星标与许可证实测核对、合规取舍、humanize 标点残留修复）
- AllenZhan「0 代码做抖音小站：6 套高停留玩法开源成 Skill（附可玩 Demo）」: <https://x.com/AllenZhanai/status/2136282221959098506> · [X Article](https://x.com/i/article/2136145472243040256) · [上游策划 Skill 仓库](https://github.com/AllenZhan0707/douyin-xiaozhan-planner-skill) · [官方 CLI 安装文档](https://creator.douyin.com/doubridge/interact_bridge_cli/install.md)
  - 吸收记录: `docs/DOUYIN_XIAOZHAN_REFERENCE_ZH.md`（抖音小站官方文档核实项与作者口径区分、6 套纯单击母版、防洗歪标签、诱导分享解锁高危规则与包发布硬禁词重扫）
- 五一同学「刷到爆款链接丢给 Popost 做同款」: <https://x.com/wuyi_ai/status/2136281019330572697> · [PopostAI/popost](https://github.com/PopostAI/popost)
  - 吸收记录: `docs/POPOST_REFERENCE_ZH.md`（修改版 Apache `LicenseRef-Popost` 商用/衍生分发限制、模板与模型计费核实、`extract --blueprint` 离线节拍槽位蓝图与 `Cue.end_secs` 保留）
- Huahuazo「PostBot 开源多平台内容同步助手」: <https://x.com/Huahuazo/status/2137025929318727760> · [gitcoffee-os/postbot](https://github.com/gitcoffee-os/postbot)
  - 吸收记录: `docs/POSTBOT_REFERENCE_ZH.md`（`LicenseRef` 实为修改版 Apache-2.0「GitCoffee Open Source License」多租户/前端标识限制、浏览器扩展薄壳 + `@gitcoffee-os/*` 包与 Readability 阅读器核对、`fetch <url>` 独立实现普通公开网页正文提取）

### 用户实际文章

- 寻月阁 加群引导文章: <https://mp.weixin.qq.com/s/L7pQNQyWQwHwXmmuzRlXrA>
  - 结尾模板参考：社群介绍 + 规矩 + 加群方式 + 结尾金句

### 微信后台模板

- 模板管理: <https://mp.weixin.qq.com/cgi-bin/appmsgtemplate>
  - 模板类型：封面模板、书本模板、分隔栏模板、结尾模板
  - 需手动在后台应用，MoonPub 目标自动化

---

> 最后更新: 2026-12-27
