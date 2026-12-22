# 规范驱动（Spec-Driven Development）参考笔记

这份文档记录 MoonPub 对用户提供的九页《规范驱动（Spec-Driven Development）》幻灯片的吸收结论：前两页讲为什么需要规范驱动、五环节流程；第三页《软件开发范式：氛围编程 -> 规范驱动开发》讲 vibe coding 与规范驱动的分工、方法论从 TDD → BDD → SDD 的演进，以及「Spec = 人类与 AI 的协作契约」；第四页《传统开发、提示驱动与规范驱动的区别》按 6 个维度对比三种开发方式，差异在于「源头工作」是什么；第五页《Spec-Drive: 用可执行的规范，统一软件研发全过程》对比传统与 Spec-Driven 研发链路、交付效率 / 风险 / 协作三组差异；第六页《SDD 的三个实施层级》按 Spec-First / Spec-Anchored / Spec-as-Code 给出三个实施层级与竞品对照；第七页《一份高质量 Spec 应包含什么》给出高质量 Spec 的 8 个组成块（背景与目标、范围与非目标、用户角色与场景、功能需求、非功能要求、约束与假设、接口 / 数据 / 契约、验收标准与任务拆解）、四个关键要素（背景 / 范围 / 约束 / 验收）与四条关键原则（描述要具体、边界要清楚、验收要可验证、任务要可拆分）；第八页《适合 AI 编程的 Spec 模板》建议用 Markdown 结构（便于人写、AI 读、版本管理和后续复用），给出 10 节模板、5 条写作要领与 `spec.md` / `design.md` / `tasks.md` 版本化三分文件建议；第九页《什么是高质量 Spec-不好的 Spec》用一份 10 节齐全但每节都是反例的登录规格演示坏味道，并实测这些反例会被 `spec-lint` 放行。
它回答三件事：幻灯片主张什么、MoonPub 哪些已经具备、哪些是真差距且已移植。

- 来源：用户 2026-12-22 提供的九页幻灯片照片（无公开链接；第一页幻灯片自述「公开通用资料整理 · 结合主流 AI 编码实践、规范化开发方法与工程治理经验」与「全天培训：原理讲解 + 现场实践」）
- 调研日期：2026-12-22（第三、四、五、六、七、八、九页为同日追加）
- 对照底座：`origin/main` `803b8cc`；第一、二页对应的门禁已由 PR #555 落 `de90c04`，第三页（PR #557 落 `f7afe4d`）、第四页（PR #558 落 `c52d6bb`）、第五页、第六页、第七页、第八页与第九页只更新本文档与 `docs/REFERENCES.md` 的口径，不新增门禁；随后一轮把 `--strict` 接进 Justfile 的 `specs` recipe 与 CI（只动 Justfile / CI / tests / 文档，不改 `src/`，证据哈希不变）

> 注意：这是 AI 软件工程方法论资料，不涉及具体平台 API。这里只吸收与 MoonPub 现有规格 / 门禁治理机制能对上号的部分，不把 MoonPub 改造成通用 AI 编程平台。

## 幻灯片在讲什么

第一页《为什么AI编程需要规范驱动：从“快”到“稳”，从“能生成”到“可交付”》：

1. **AI 编码的典型痛点**：需求表达模糊，AI 容易误解目标；上下文不完整，跨文件修改容易失真；代码能运行，但结构、命名和边界不一致；测试、异常处理和安全要求经常被遗漏；多人协作时，难以保证统一标准与可追踪性。
2. **如果没有规格，会发生什么**：返工增加（反复修改，迭代成本上升）→ 质量波动（一致性差，缺陷难发现）→ 协作混乱（理解不一致，沟通与对齐成本高）→ 治理困难（缺少标准与追踪，难以审计和复用）→ 交付不可预测（进度与质量不确定，影响业务节奏）。
3. **规范驱动的核心价值**：先把目标、边界、约束和验收标准说清楚，再让 AI 大规模生成。对比：直接提示是「模糊输入 → 结果波动」；规范驱动是「清晰规格 → 稳定交付（目标清晰，约束明确，结果可控可复用）」。

第二页《AI编程中的规范驱动模式 (Spec-Driven Development)》：

- 一句话：从提示驱动走向工程化、可验证、可信用的 AI 软件开发。
- 五环节流程：
  - 业务需求：对齐价值与范围，明确目标与约束
  - 规格（Spec）：可验证、可追踪，结构化描述需求
  - 设计（Design）：接口与数据契约，模块化架构设计
  - 实现（Code）：可读、可维护，按规格实现功能
  - 测试（Test）：保证质量与交付，自动化验证规格

第三页《软件开发范式：氛围编程 -> 规范驱动开发》：

1. **氛围编程（Vibe Coding）**：前 OpenAI 研究主管 Andrej Karpathy 在 2025 年 2 月首次提出；让普通用户也能创造、自动化、实现想法，适合个人 / 初创 / 原型等简单场景。它带来一系列质量、安全问题：不求甚解的代码堆积、「开发五分钟，debug 两小时」、甚至出现「氛围编程清理专家」这种新职业（「Days before OpenAI」编码 2 小时 / debug 6 小时 → 「Days after OpenAI」生成 5 分钟 / debug 24 小时）。
2. **光谱而非二选一**：从 VIBE CODING 到 SPEC-DRIVEN DEVELOPMENT 是一条连续光谱，「大多数工作落在两者之间」（MOST OF OUR WORK FALLS SOMEWHERE IN BETWEEN）。
3. **规范驱动开发**：以明确、详细的规格说明作为整个开发流程的核心驱动力，面向企业 / 大型 / 复杂项目。核心理念是「先写规格，再写代码」：人类负责定义「做什么」（功能意图），AI 负责实现「怎么做」（代码生成），通过结构化的 Spec 文档在人类与 AI 之间建立「协作契约」，减少 AI 编码的不确定性。
4. **开发方法论的演进**：TDD（关注点：单元正确性；驱动力：单元测试）→ BDD（关注点：功能行为；驱动力：行为场景）→ SDD（关注点：系统设计与约束；驱动力：详尽规范）；方向是从「验证」走向「指导」、从「代码正确」走向「系统正确」。

第四页《传统开发、提示驱动与规范驱动的区别》：

副标题：三种方式的核心差异，不在是否使用 AI，而在于「源头工作」是什么。

| 维度 | 传统手工开发 | 提示驱动 AI 编码 | 规范驱动 AI 编码 |
|---|---|---|---|
| 起点 | 需求文档 + 人工设计 | 一句提示或临时需求 | 结构化 Spec |
| 执行主体 | 开发者手工实现 | AI 主导生成 | 人机协同，AI 按规格执行 |
| 变更控制 | 通过文档和流程控制 | 依赖多轮对话 | 围绕规格进行版本化管理 |
| 可追踪性 | 中等，依赖团队纪律 | 较弱 | 强，需求到代码可映射 |
| 质量保障 | 主要靠经验与测试流程 | 主要靠事后修补 | 通过验收标准和测试前置 |
| 适用场景 | 高确定性、低自动化团队 | 快速试验、原型探索 | 团队协作、正式交付、复杂项目 |

底部结论：规范驱动模式兼顾 AI 效率与工程治理，适合从「个人提效」走向「组织级交付」。

第五页《Spec-Drive: 用可执行的规范，统一软件研发全过程，让交付更快、更稳、更省成本》：

- 适用场景：复杂软件项目 / 增量开发项目 / 软件重构 / 外包或离岸开发项目。
- 左右对照：传统开发模式（产品经理需求分解 → PRD 文档；架构师架构设计 → 设计文档；开发人员编写代码 → 手工编写软件代码；代码检查；单元测试用例编写 → 手工编写单元用例；测试人员集成测试 → 手工编写测试用例）对比 Spec-Driven 开发模式（自动生成规范文档 → 需求设计 → 架构设计 → 任务规划（自动规划任务）→ 代码生成（自动生成代码）→ 代码检查与自主修复 → 单测生成与自主修复（自动生成单测）→ 集成测试（自动生成用例）；人工角色落在规范评审、边聊边开发、用例评审）；交付周期「周/月级 → 小时/天级」。
- 三组对比：
  - 提高交付效率：主要依赖人工（人工写文档 / 人工写代码 / 人工写用例 / 人工调试）对比全流程自动化（自动规划任务 / 自动生成代码 / 自动单元测试 / 自主修复问题）。
  - 控制交付风险：项目延期风险（不同角色对需求理解偏差；问题在开发后期集中爆发）对比从源头控制交付风险（编码前先明确规范；所有角色评审确认；从需求到实现精准映射、精准落地）。
  - 加强团队协作：存在沟通壁垒（产品、开发、测试等多角色沟通壁垒；重复沟通；需求扯皮）对比大幅减少沟通成本（所有角色以 Spec 为唯一参考依据，避免各说各话与理解偏差；沉淀技术资产，新手上手更快）。

第六页《SDD 的三个实施层级》：

- 三个层级（标题栏：Spec 级别分层 → 特性产出 → 特性产出&维护 → 目前竞品）：
  - **规范优先（Spec-First，Level1）**：人工编写规范，AI 辅助生成代码；单次任务先写规格，用完即弃。
  - **规范锚定（Spec-Anchored，Level2）**：规范与代码双向同步，修改代码需反向更新规范；规格是活文档，随需求迭代而更新。
  - **规范即源码（Spec-as-Code / 图中 Level3 亦标 Spec-as-source）**：规范本身就是可执行的配置文件，直接驱动系统运行（最高级形态）；代码只是「编译产物」，人类只维护规格。
- 演进细节：Level1 的 `spec.md` 产出 `code` 后单个任务规格被丢弃（图上画了垃圾桶），下一次变更另写一份 `new-spec-describing-a-change.md`，竞品列了 OpenSpec、Spec Kit（Claude Code / Cursor / Rovo Dev / 通义灵码 / Codex / Windsurf / Gemini / Copilot 等）；Level2 的 `spec.md` 与 `code` 是双向箭头，产出与维护都保留可编辑的规格，竞品列了 Kiro；Level3 只维护 `spec.md`，`code` 由规格驱动生成（图上人类不直接改 code），竞品列了 CodeAgent、Tessl。

第七页《一份高质量 Spec 应包含什么》：

- 副标题：规格不是一段长提示，而是一组可沟通、可验证、可执行的结构化信息。
- 中心「高质量 Spec」辐射 8 个组成块：背景与目标；范围与非目标；用户角色与场景；功能需求；非功能要求；约束与假设；接口 / 数据 / 契约；验收标准与任务拆解。
- 右侧四个关键要素：背景（为什么要做，解决什么问题）；范围（做什么、不做什么）；约束（技术栈、合规、安全、时限）；验收（如何判断已经完成）。
- 底部四条关键原则：描述要具体；边界要清楚；验收要可验证；任务要可拆分。

第八页《适合 AI 编程的 Spec 模板》：

- 副标题：建议采用 Markdown 结构，便于人写、AI 读、版本管理和后续复用。
- 模板 10 节：`# 背景与目标`、`# 业务范围 / 非目标`、`# 用户角色与核心场景`、`# 功能需求`、`# 非功能要求`、`# 约束与假设`、`# 接口与数据契约`、`# 验收标准`、`# 任务拆解`、`# 风险与待确认问题`。
- 写作要领 5 条：用明确语言表达「必须 / 应当 / 不允许」；把范围内与范围外分别写清楚；每条需求尽量对应一个可验证结果；把输入、输出、异常和边界条件写出来；先写验收标准，再让 AI 展开实现任务。
- 落盘建议：把 Spec 作为版本化文件保存，例如 `spec.md` / `design.md` / `tasks.md`。

第九页《什么是高质量 Spec-不好的 Spec》：

- 用一份「登录功能」反例规格演示每节的典型坏味道（红字是反例批注）：
  - 背景与目标：语言模糊，没有「必须 / 应当」（「做一个登录功能，让用户能登录系统，比以前好用一些」）。
  - 业务范围 / 非目标：范围不清，没有明确写出「不允许」（「可能加上忘记密码。暂时不做太多限制，以后可能会扩展」）。
  - 用户角色与核心场景：「所有能上网的人」「管理员：偶尔看看日志」。
  - 功能需求：不可验证，缺少边界条件（「连续错几次要锁定」「应当记录日志」）。
  - 非功能要求：量化缺失，使用「尽量」（「尽量快一点，安全一点，最好用 HTTPS」）。
  - 约束与假设：过于笼统（「用数据库，框架随便。假设用户表是现成的」）。
  - 接口与数据契约：输入输出不完整，无异常定义（只有 `/login`、`POST`、`email, password`、成功 `{ token: "xxxx" }`、「失败返回错误信息」）。
  - 验收标准：主观、不可验证（「性能还行」「锁定功能有效」）。
  - 任务拆解：与验收标准无映射、粒度随意（写接口 / 查数据库 / 比对密码 / 生成 token / 加个锁表 / 测试一下）。
  - 风险与待确认问题：空白或敷衍（「暂无问题，先开发吧」）。

## 对照结论

| 幻灯片的做法 | MoonPub 现状（`803b8cc`） | 判断 |
|---|---|---|
| 先写清目标、边界、约束，再大规模生成 | `.codeartsdoer/specs/<topic>/{spec,design,tasks}.md` 是本地工作规格（未跟踪）；跟踪库里的 `docs/superpowers/specs/*.md` 6 份设计文档各自写了 Goal / Scope / 验收 | 有实践，但格式是自由文本，没有机器检查 |
| 规格 = 可验证、可追踪、结构化描述需求 | 6 份存量规格（2026-06）都有 H1、目标/背景节、范围节与验收/测试节；5 份有显式 `Out of Scope` / `不包含` 子节 | **真差距，本轮已移植**：`spec-lint` 最低结构门禁 |
| 测试 = 自动化验证规格 | `evidence.json` + `scripts/evidence.sh` 绑定源码哈希、测试数单调与覆盖下限 | **已具备**，本轮不改 |
| 约束与边界成文 | `docs/ARCHITECTURE_BOUNDARIES_ZH.md` + `tests/module_boundaries.rs`；`clean.toml` 代码形态预算 | 已具备 |
| 可追踪、防注水 | `promises.tsv` / `evidence.tsv` + `check-promises` 承诺↔证据↔测试/门禁三方核对 | **已具备**，本轮新增一条 P11 承诺 |
| 门禁负向覆盖与语义冻结 | `gates.toml` + `check-gates.sh --selftest` + `gates.lock` | 已具备；本轮登记第 14 道门禁 |
| 无规格会层层放大后果 | `ENGINEERING_LESSONS_ZH.md` 记根因/修复/防复发；`writing/operations/` 记过程；`PROGRESS.md` 记落地 | 已具备（流程性） |
| 「全天培训：原理讲解 + 现场实践」 | MoonPub 是命令行工作台，不做培训课程 | 不移植 |
| 通用 AI 提示模板与角色设定 | MoonPub 是本地优先的发布 CLI，不是通用 AI IDE；写作侧约束已在 `src/ai_brief.rs::PRE_WRITE_BRIEF` | 不移植 |
| 方法论从「验证」走向「指导」（TDD → BDD → SDD，第三页） | nextest / 契约测试 / `tests/module_boundaries.rs` / `clean.toml` / `evidence.json` 属「验证」层；规格文档此前只有自由文本 | **真差距已补**：`spec-lint` 把「指导」层的最低结构变成门禁；验证层不动 |
| 人类定义「做什么」、AI 实现「怎么做」的协作契约（第三页） | `AGENTS.md` + `docs/ARCHITECTURE_BOUNDARIES_ZH.md` + `promises.tsv` / `evidence.tsv` 是人与 Agent 的协作契约；`docs/superpowers/specs/*.md` 是设计前的规格契约 | 已具备（流程性）；只补规格形状检查，不新增契约平台 |
| 氛围编程的质量 / 安全风险（代码堆积、「开发五分钟，debug 两小时」，第三页） | `docs/ENGINEERING_LESSONS_ZH.md` 记根因与防复发；`writing/operations/` 记过程；门禁链 + 人工确认最后一下发表 | 只能缓解、不能宣称消灭；MoonPub 不把 vibe coding 当生产方式 |
| 「大多数工作落在氛围编程与规范驱动之间」（第三页） | MoonPub 是个人 / 小型开源项目，按需取用两种范式的工具，不照搬企业级 SDD 全套流程 | 部分吸收，不移植全套 |
| 三种方式的差异在「源头工作」是什么（第四页） | MoonPub 的源头既有规格（`docs/superpowers/specs/*.md`，6 份）也有会话内直接提示改码；`writing/operations/` 记过程 | 部分具备：规格受 `spec-lint` 检查，但并未强制所有改动先写规格 |
| 起点：结构化 Spec vs 一句提示（第四页） | `spec-lint` 检查 6 份跟踪规格的目标 / 范围 / 可验收条目；本地 `.codeartsdoer/specs/` 未跟踪 | 已具备（仅覆盖跟踪规格的最低结构） |
| 变更控制：围绕规格做版本化管理（第四页） | 规格文档随 Git 版本化、改动走 PR；`gates.lock` 冻结门禁语义指纹 | 已具备 |
| 可追踪性：强，需求到代码可映射（第四页） | `promises.tsv` / `evidence.tsv` 做承诺↔证据↔测试/门禁核对；规格里的路径追踪是 `spec-lint --strict` 的硬要求（只是字符串启发式） | **部分具备、诚实标注弱**：规格条目到代码的强映射没有实现 |
| 质量保障：验收标准和测试前置（第四页） | 验收标准由 `evidence.json`、单测、契约测试、`tests/module_boundaries.rs` 承担；「先写测试再写实现」没有机械检查 | 验证层具备；「测试前置」是惯例而非门禁（同第三页边界） |
| 适用场景：团队协作、正式交付、复杂项目；从「个人提效」到「组织级交付」（第四页） | MoonPub 是个人 / 小型开源项目，但用 `AGENTS.md` + PR + 门禁 + operations 支撑跨会话协作 | 部分吸收；不宣称已到「组织级交付」 |
| 「用可执行的规范」统一研发全过程（第五页） | `spec-lint` 把规格当可执行的检查（必需节 / 验收条目）；规格本身仍是 Markdown，不是可执行 DSL 或代码生成输入 | **部分具备**：可执行的检查有了，「可执行的规范生成代码」没有 |
| 全流程自动化：自动规划任务 / 自动生成代码 / 自动单元测试 / 自主修复（第五页） | MoonPub 没有自动编码流水线；AI 只用于写作侧（`write` / `expand` / `polish`），代码修改靠 Agent 会话 + 门禁 | 不移植（不做自动编码平台） |
| 从源头控制交付风险：编码前先明确规范、所有角色评审确认（第五页） | 规格受 `spec-lint` 检查；改动走 PR + 门禁 + `invariants.toml`；人工确认最后一下发表 | 部分具备：评审是 PR 评审，不是多角色规范评审 |
| 所有角色以 Spec 为唯一参考依据，减少沟通成本（第五页） | 契约分散在 `AGENTS.md`、`docs/ARCHITECTURE_BOUNDARIES_ZH.md`、`docs/superpowers/specs/*.md`、`promises.tsv` / `evidence.tsv`、`writing/operations/` | 部分具备：多真源，Spec 不是唯一参考依据 |
| 交付周期从「周/月级」到「小时/天级」（第五页） | 个人 / 小型开源项目，没有交付周期度量 | 不宣称 |
| 沉淀技术资产，新手上手更快（第五页） | `PROGRESS.md` + `writing/operations/` + `docs/ENGINEERING_LESSONS_ZH.md` + `docs/REFERENCES.md` + 本文档 | 已具备（流程性） |
| 三个实施层级：Spec-First / Spec-Anchored / Spec-as-Code（第六页） | 规格文档层（`docs/superpowers/specs/*.md` 6 份）是先写规格再改代码，但完成后作为设计留档，没有「改代码反向更新规格」的机制；门禁 / 台账层（`promises.tsv` / `evidence.tsv` / `invariants.toml` / `gates.toml`）是登记 ↔ 测试/门禁的机器核对 | 规格文档层在 Level1 附近；台账层只有 Level2 的局部对账形状；Level3 未采用 |
| Level1：单次任务先写规格，用完即弃（第六页） | `docs/superpowers/specs/*.md` 是设计阶段留档，不要求每次改码前先写规格、也不在任务后删除；`spec-lint --strict` 只守存量规格的最低结构 | **已在 Level1 附近**：有「先写规格」的设计文档与门禁，但不是全仓强制 |
| Level2：规格是活文档，修改代码需反向更新规范（第六页） | `promises.tsv` / `evidence.tsv` 承诺↔证据三方核对、`invariants.toml` 守卫对齐、`gates.toml` + `gates.lock` 语义冻结、`clean.toml` 代码形态预算——改代码删/改名实现会使台账核对红 | **局部具备**（登记 ↔ 实现对账），但不是「`spec.md` 与代码双向同步」：没有检查会要求改码后更新 `docs/superpowers/specs/*.md` |
| Level3：规范即源码，直接驱动系统运行、代码只是编译产物（第六页） | 产品是手写 Rust；没有从规范生成代码 / 单测的流水线。`gates.toml` / `invariants.toml` / `clean.toml` 是声明式校验配置，由 `check-gates` / `check-invariants` / `check-clean` 读取并驱动门禁判定 | 不采用；只承认「可执行配置驱动门禁」这一最小映射，不等于规范即源码 |
| 竞品：OpenSpec / Spec Kit / Kiro / CodeAgent / Tessl（第六页） | MoonPub 是本地优先的发布 CLI 工作台，不是通用 AI 编程 IDE / 规格平台 | 只登记参考，不引入依赖或集成 |
| 规格是一组可沟通、可验证、可执行的结构化信息，不是一段长提示（第七页） | `spec-lint --strict` 把跟踪的 6 份规格的最低结构变成门禁（必需项 `title` / `goal` / `scope` / `acceptance` / `acceptance_items` + `--strict` 下的 `boundary` / `traceability`） | **部分具备**：只查标题形状、验收列表项与关键词，不判断内容质量，也不解析语义 |
| 背景与目标：为什么要做、解决什么问题（第七页） | `goal` 规则匹配 Goal / Why / 目标 / 背景 / 结论（任一节标题即可）；存量 6 份规格都有 Goal / Why / 背景 / 结论类节 | 已有对应规则（最弱形状：任一节标题即可，不检查是否真写清「解决什么问题」） |
| 范围与非目标：做什么、不做什么（第七页） | `scope` 规则匹配 Scope / 范围类节；`boundary` 规则要求 Out of Scope / 不包含 / 非目标类标题，或范围节正文里的否定边界句，`--strict` 下计入失败；存量 5 份有显式 Out of Scope / 不包含类子节 | 已有对应规则（`boundary` 仍是字符串启发式） |
| 用户角色与场景（第七页） | `spec-lint` 没有对应规则；存量 6 份规格没有以用户角色 / 场景命名的节（`wechat-temporary-profile` 的 `User-Facing Behavior` 只是行为描述） | **缺口，本轮不新增门禁**：强制会逼出空壳标题，且存量 6 份会全红 |
| 功能需求（第七页） | 无规则，正文自由文本（存量规格用 `Design Decisions` / `Behavior Invariants` / `方案` / `新行为` 等节表达） | 不检查；规格内容质量靠评审与验证层 |
| 非功能要求（第七页） | 无规则；性能 / 安全 / 合规 / 依赖风险由仓库级门禁（`supply-chain.sh`、`check-clean`、`tests/module_boundaries.rs`、`evidence.json`）兜着，不在规格文档里按节检查 | 不检查 |
| 约束与假设（第七页） | 无规则；存量规格的 `Risks And Mitigations` / `Design Principles` / `设计原则` / `错误与边界` 近似但不是同名约束节；项目级约束在 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 与 `clean.toml` | 部分对应，无规则 |
| 接口 / 数据 / 契约（第七页） | 无规则；接口与依赖边界由 `tests/module_boundaries.rs`、契约测试、`evidence.json` 承担；规格里的 `traceability` 规则只要求提到仓库路径或命令 | 部分对应（验证层承担，规格侧只有路径引用启发式） |
| 验收标准与任务拆解（第七页） | `acceptance` + `acceptance_items` 规则要求验收节至少 1 条列表或编号项；任务拆解无规则：本地未跟踪的 `.codeartsdoer/specs/<topic>/tasks.md` 是工作规格的任务拆解层，`promises.tsv` / `evidence.tsv` 是承诺级拆分 | 验收标准有最低形状规则；任务拆解在跟踪规格之外 |
| 四个关键要素：背景 / 范围 / 约束 / 验收（第七页） | 背景（`goal`）、范围（`scope` + `boundary`）、验收（`acceptance` + `acceptance_items`）有规则；约束没有规则 | 3/4 有规则；「约束」缺口如实记录 |
| 关键原则：描述要具体 / 边界要清楚 / 验收要可验证 / 任务要可拆分（第七页） | 「边界要清楚」由 `boundary` 字符串启发式守；「验收要可验证」由 `acceptance_items` + 验证层（`evidence.json` / nextest / 契约测试）守；「描述要具体」与「任务要可拆分」没有机械检查 | 部分具备（2/4 只有弱检查），不宣称已能判定「高质量」 |
| 适合 AI 编程的 Spec 模板：用 Markdown 结构，便于人写、AI 读、版本管理和后续复用（第八页） | 跟踪的 `docs/superpowers/specs/*.md` 6 份与本地工作规格 `.codeartsdoer/specs/<topic>/{spec,design,tasks}.md` 都是 Markdown、随 Git 或本地工作区保存；`spec-lint --strict` 只守最低结构 | **部分具备**：Markdown 结构与版本化已具备；10 节模板没有作为强制标题集进规则 |
| 模板 10 节：背景与目标 / 业务范围与非目标 / 用户角色与核心场景 / 功能需求 / 非功能要求 / 约束与假设 / 接口与数据契约 / 验收标准 / 任务拆解 / 风险与待确认问题（第八页） | `spec-lint --strict` 只覆盖其中 3 节的最低形状（背景与目标 → `goal`；业务范围与非目标 → `scope` + `boundary`；验收标准 → `acceptance` + `acceptance_items`），`traceability` 只要求提到仓库路径或命令；其余 7 节无规则：本地工作规格的 `spec.md` 里能看到「角色与边界」「DFX 约束」「功能需求」「非功能与边界需求」「验收标准与验证方式」等更接近模板的节，但 `.codeartsdoer/specs/` 未跟踪、不在门禁里；存量跟踪规格只零星有 `Risks And Mitigations` / `Error Handling` / `错误与边界`，风险与待确认问题没有统一节 | 3/10 有最低形状规则；其余 7 节靠自由文本、评审与验证层 |
| 写作要领：用明确语言表达「必须 / 应当 / 不允许」（第八页） | 无规则；规格正文不做情态词（必须 / 应当 / 不允许）检查；仓库级强约束写在 `AGENTS.md` 与 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` | 不检查 |
| 写作要领：把范围内与范围外分别写清楚（第八页） | `scope` + `boundary`（`--strict` 下 `boundary` 计入失败）；存量 5 份有显式 Out of Scope / 不包含类子节 | 已有对应规则（`boundary` 只是标题/否定句关键词启发式，不保证真的「分别写清楚」） |
| 写作要领：每条需求尽量对应一个可验证结果（第八页） | 规格内无规则（只有验收节的 `acceptance_items` 列表项）；「需求 → 验证」的映射在承诺台账层由 `promises.tsv` / `evidence.tsv` + `check-promises` 做 | 部分具备：台账层有，规格正文不检查 |
| 写作要领：把输入、输出、异常和边界条件写出来（第八页） | 无「输入 / 输出 / 异常」规则；边界条件只有 `boundary` 覆盖范围否定句；存量规格有 `错误与边界` / `Error Handling` / `Behavior Invariants` 等节，但非统一要求 | 部分对应，无规则 |
| 写作要领：先写验收标准，再让 AI 展开实现任务（第八页） | `acceptance` + `acceptance_items` 只检查验收节存在且至少 1 条列表或编号项；「先写验收再实现」的顺序没有机械检查（同第四页「测试前置」边界） | 验证层具备，顺序是惯例而非门禁 |
| 落盘建议：把 Spec 作为版本化文件保存，如 `spec.md` / `design.md` / `tasks.md`（第八页） | 跟踪的 `docs/superpowers/specs/*.md` 是单文件设计规格、随 Git 版本化；三分文件结构只存在于本地未跟踪的 `.codeartsdoer/specs/<topic>/`（9 个 topic 都有 `spec.md`，7 个有 `design.md`，6 个有 `tasks.md`） | **部分对应**：跟踪规格是一文件，`spec/design/tasks` 三分法只在本地工作规格里 |
| 不好的 Spec 示例：一份 10 节齐全但每节都是反例的登录规格（第九页） | 把去掉红字批注的反例规格放进临时目录用真实 `spec-lint` 实测：默认档 `[OK] spec.md：建议补 [traceability]` 退出 0；`--strict` 仅因全文未提仓库路径 / 命令退出 1（`FAIL：1/1 份不满足最低结构`），幻灯片点名的 9 个反例一个都没被识别 | **诚实边界，本轮不新增门禁**：`spec-lint` 只查节标题形状与验收列表项，不评价质量；幻灯片反例正好是「结构齐全但内容不合格」 |
| 反例细节：`title` 由第一个 `# 背景与目标` 满足，`boundary` 因标题带「非目标」直接放行（第九页实测） | `title` 规则只要「至少一个非空 H1」；`boundary` 规则只要任一标题含 Out of Scope、不包含、非目标等关键词，或范围节正文含否定句关键词（如「不做」），不看正文是否真写清 | 规则的最弱形状，如实记录 |
| 反例批注：语言模糊（没有必须 / 应当）、范围不清（没写不允许）、量化缺失（用尽量）、过于笼统（第九页） | 无对应规则：`spec-lint` 不做情态词、否定词、量词、笼统度检查 | 不检查（质量靠评审） |
| 反例批注：不可验证 / 缺边界条件（功能需求）、主观不可验证（验收标准）、输入输出不完整且无异常定义（接口与数据契约）（第九页） | `acceptance_items` 只要求验收节有 1 条列表或编号项（「性能还行」这样的条目照样算）；功能需求 / 接口与数据契约 / 异常定义没有规则 | 不检查 |
| 反例批注：任务拆解与验收标准无映射、粒度随意、风险与待确认问题空白或敷衍（第九页） | 无对应规则；本地工作规格 `.codeartsdoer/specs/<topic>/tasks.md` 有任务清单，但未跟踪、不在门禁里；跟踪规格没有 tasks 文件 | 不检查 |

## 已移植（PR #555，落 `de90c04`）

### 1. 规格最低结构门禁 `spec-lint`（`src/bin/spec-lint.rs` + `scripts/spec-lint.sh`）

幻灯片把「规格」定义为「可验证、可追踪、结构化描述需求」，而 MoonPub 跟踪的 6 份规格文档此前没有任何机器检查。新增的工具只守最低结构，不评价内容质量：

- 必需项（缺一即退出 1 并点名规则）：
  - `title`：至少一个非空 H1；
  - `goal`：Goal / Why / 目标 / 背景 / 结论类一节；
  - `scope`：Scope / 范围类一节；
  - `acceptance`：Acceptance / 验收标准 / 成功标准 / 测试类一节；
  - `acceptance_items`：验收节里至少 1 条列表或编号项（能逐条核对）。
- 建议项（本地默认档只 warn；门禁以 `--strict` 运行，已计入失败）：
  - `boundary`：Out of Scope / 不包含 / 非目标类标题，或范围节正文里的否定边界句（不包含 / 不修改 / 只覆盖等）；
  - `traceability`：提到仓库内路径或命令（`src/`、`scripts/`、`docs/`、`Cargo.toml` 等）。
- 判定容错：标题先去掉所有空白再匹配（`## 成 功标 准` 与 `### 不 包 含` 仍能识别——存量 `2026-06-29-feishu-intake-idempotency-design.md` 里真有一处 `### 不 包含`）；跳过 fenced code block 里的 `#` 行；不存在的目录与空目录按输入错退出 2（空清单上的「全部通过」是假绿）。
- `--selftest`：10 个合成场景双向证明判定既会红也会绿（合规样本放行、缺各必需节分别红、验收空壳红、空格注入标题仍放行、否定句边界放行、只缺建议项默认放行而 `--strict` 红、坏目录与空目录退出 2）。

存量 6 份规格结果：`[spec-lint] OK：6 份全部满足最低结构（0 条建议）`，`--strict` 同样通过（门禁实际以 `--strict` 运行）。

### 2. 接进现有门禁与台账（不是「登记了但没人跑」）

- `Justfile` 新增 `specs` recipe（两行：`--selftest` + `--strict` 本体），并加入 `fast` 与 `check` 依赖链；
- `gates.toml` 登记 `specs`（`coverage = "selftest"`，`script = "scripts/spec-lint.sh"`），重新冻结 `gates.lock`（13 → 14 道门禁）；
- `.github/workflows/build.yml` 的 `test` job 新增 `Spec-driven design docs structured` 步骤（两行），满足 check-gates 的「脚本名 + selftest token 在 Justfile 与 workflow 都有真实调用点」对账；
- `invariants.toml` 新增 id=89（`gate = "specs"`，`guard = "tests/spec_lint.rs::tracked_specs_satisfy_minimum_structure"`）；
- `promises.tsv` 新增 P11（`TESTED`），`evidence.tsv` 新增 E28（test → 契约测试）与 E29（gate → `specs`）；后续严格档那一轮再补 E30（test → `--strict` 接线守卫）
- `tests/spec_lint.rs` 5 条真实二进制契约测试：仓库 6 份存量规格全过（默认档与 `--strict` 都验）、`--selftest` 全过、缺验收合成规格退出 1 并点名 `acceptance`、`--strict` 把建议项变红、坏目录与空目录及未知参数退出 2；
- `tests/gates_selftest_contract.rs` 新增 `the_specs_gate_runs_in_strict_mode_in_justfile_and_ci`：Justfile 的 `specs` recipe 与 CI 同名步骤任一处去掉 `--strict` 即红（判据复用 `calls_with_flag`，行内注释不算调用点）。

### 3. 第三页只补口径，不新增门禁

第三页强调「验证 → 指导」与「Spec 是协作契约」，对应的最低结构门禁就是上面已落地的 `spec-lint`：它检查规格文档有没有把目标 / 范围 / 可验收条目写清，不重复造验证层（单测、契约测试、`evidence.json` 已在）。因此第三页只更新本笔记与 `docs/REFERENCES.md`，不改代码、不加门禁、不新增 `invariants.toml` 编号。

### 4. 第四页只补对照，不新增门禁

第四页的 6 维对照（起点 / 执行主体 / 变更控制 / 可追踪性 / 质量保障 / 适用场景）逐项对上后，没有新缺口需要再写检查：`spec-lint` 已守「起点 = 结构化 Spec」的最低形状，PR + `gates.lock` 管变更控制，`promises.tsv` / `evidence.tsv` 管可追踪性，验收与测试由验证层承担。可追踪性里「需求到代码的强映射」仍是建议项而非硬约束，如实记在边界里。因此第四页只更新本笔记与 `docs/REFERENCES.md`，不改代码、不加门禁、不新增 `invariants.toml` 编号。

### 5. 第五页只补口径，不新增门禁

第五页把 Spec-Driven 描述成企业级「可执行的规范 + 全流程自动化」：自动生成规范文档、自动规划任务、自动生成代码、自动生成单测与自主修复。MoonPub 只对应到其中「规范可被机器检查」这一小块（`spec-lint` + 门禁链 + PR 评审），自动规划 / 自动编码 / 自主修复流水线不在本仓职责内；「Spec 为唯一参考依据」也不成立（本项目契约有多个真源）。因此第五页只更新本笔记与 `docs/REFERENCES.md`，不改代码、不加门禁、不新增 `invariants.toml` 编号。

### 6. 后续一轮：把 `--strict` 接进门禁（回补上一轮的待办，不新增门禁）

第一轮落 `spec-lint` 时建议项（边界 / 仓库路径引用）默认只 warn，待办里写明「`--strict` 没有进 `just check`，未来若要升级需要单独一轮证明存量仍全过」。这一轮把门禁切到严格档：

- `Justfile` 的 `specs` recipe 与 `.github/workflows/build.yml` 的 `Spec-driven design docs structured` 步骤，量仓库那条从 `./scripts/spec-lint.sh` 改为 `./scripts/spec-lint.sh --strict`（`--selftest` 那行不变）；
- `tests/spec_lint.rs::tracked_specs_satisfy_minimum_structure` 增跑一次 `--strict`，断言仓库 6 份规格退出 0 且「0 条建议」；
- `tests/gates_selftest_contract.rs::the_specs_gate_runs_in_strict_mode_in_justfile_and_ci` 钉住 Justfile 与 CI 两处都带 `--strict`，去掉任一处即红；
- `gates.toml` 的 `specs` 条目 `why` 与 `invariants.toml` id=89 的 `why` 同步说明门禁跑严格档，`gates.lock` 重新冻结；`promises.tsv` P11 与 `evidence.tsv` E28 / E29 / E30 同步；
- 边界不变：`--strict` 只是把字符串启发式（是否写边界、是否提到仓库路径）从建议变硬要求，仍不判断规格内容对错，也不是需求到代码的强映射。

### 7. 第六页只补层级口径，不新增门禁

第六页把 SDD 分成 Spec-First / Spec-Anchored / Spec-as-Code 三个实施层级，逐层对上 MoonPub 后没有新缺口需要再写检查：规格文档层已有 `spec-lint --strict` 的最低结构门禁，但 `docs/superpowers/specs/*.md` 仍是设计留档（Level1 附近），没有「改代码反向更新规格」的活文档机制；台账层（`promises.tsv` / `evidence.tsv` / `invariants.toml` / `gates.toml`）有 Level2 的局部对账形状（登记 ↔ 测试/门禁三方核对），但不是规格文档与代码的双向同步；Level3 Spec-as-Code 不采用（代码不是规格的编译产物）。竞品（OpenSpec / Spec Kit / Kiro / CodeAgent / Tessl）只登记参考。因此第六页只更新本笔记与 `docs/REFERENCES.md`，不改代码、不加门禁、不新增 `invariants.toml` 编号。

### 8. 第七页只补质量维度口径，不新增门禁

第七页列出一份高质量 Spec 的 8 个组成块、四个关键要素与四条关键原则。逐项对上 `spec-lint --strict` 后，规则只覆盖其中三块的最低形状：背景与目标（`goal`）、范围与非目标（`scope` + `boundary`）、验收标准（`acceptance` + `acceptance_items`），加上 `traceability` 的路径引用启发式；用户角色与场景、功能需求、非功能要求、约束与假设、接口 / 数据 / 契约、任务拆解都没有规则，存量 6 份规格也没有「用户角色与场景」「非功能要求」这类命名节，此时扩规则只会逼出空壳标题。因此第七页只更新本笔记与 `docs/REFERENCES.md`，不改代码、不加门禁、不新增 `invariants.toml` 编号；四条关键原则里的「描述要具体」与「任务要可拆分」没有机械检查，其余两条也只有字符串启发式 + 验证层兜底。

### 9. 第八页只补模板口径，不新增门禁

第八页给出适合 AI 编程的 Spec 模板：10 节 Markdown 结构、5 条写作要领与 `spec.md` / `design.md` / `tasks.md` 版本化三分文件建议。逐项对上后，结论与第七页一致：`spec-lint --strict` 只覆盖 10 节里的 3 节最低形状（背景与目标 → `goal`；业务范围与非目标 → `scope` + `boundary`；验收标准 → `acceptance` + `acceptance_items`）加 `traceability` 路径引用启发式，其余 7 节无规则；本地工作规格 `.codeartsdoer/specs/<topic>/` 的节标题更接近模板（「角色与边界」「DFX 约束」「功能需求」「非功能与边界需求」「验收标准与验证方式」），但它未跟踪、不在门禁里；存量 6 份跟踪规格没有「用户角色与核心场景」「非功能要求」这类命名节，此时扩规则只会逼出空壳标题。5 条写作要领里只有「把范围内与范围外分别写清楚」有 `scope` + `boundary` 对应，「每条需求尽量对应一个可验证结果」只在承诺台账层（`promises.tsv` / `evidence.tsv`）成立，「用明确语言表达必须 / 应当 / 不允许」「把输入、输出、异常和边界条件写出来」「先写验收标准再让 AI 展开实现任务」都没有机械检查。因此第八页只更新本笔记与 `docs/REFERENCES.md`，不改代码、不加门禁、不新增 `invariants.toml` 编号，也不新增模板文件到 `docs/superpowers/specs/`（会让「6 份存量规格」的口径与门禁扫描范围变化）。

### 10. 第九页只补反例口径，不新增门禁，也不做质量检查

第九页用一份 10 节齐全的反例登录规格演示每节的坏味道。它正好测在 `spec-lint --strict` 的边界上：把去掉红字批注的反例规格放进临时目录用真实二进制跑，默认档输出 `[OK] spec.md：建议补 [traceability]` 并退出 0；`--strict` 仅因全文没提仓库路径 / 命令退出 1（`FAIL：1/1 份不满足最低结构`），幻灯片点名的 9 个反例（语言模糊、范围不清、不可验证 / 缺边界条件、量化缺失、过于笼统、接口输入输出不完整且无异常定义、验收主观不可验证、任务拆解无映射 / 粒度随意、风险空白或敷衍）一个都没被识别。其中 `title` 由第一个 `# 背景与目标` 满足，`boundary` 因标题里写着「非目标」直接放行——正文「暂时不做太多限制，以后可能会扩展」并没有写清楚。这说明 `spec-lint` 的定位「只查结构，不查质量」是准确的：它不判反例批注里的任何质量问题，也不打算做质量评分器。因此第九页只更新本笔记与 `docs/REFERENCES.md`，不改代码、不加门禁、不新增 `invariants.toml` 编号。

## 边界与未移植

- **只查结构，不查质量**：`spec-lint` 不判断规格写得对不对、验收标准是否真的可验证，也不解析 Markdown AST（跳过 fenced code block 后按行匹配标题与列表）；把判定写成「有某个标题」很容易被空壳应付，真正的质量仍靠评审与测试。
- **只覆盖跟踪的 `docs/superpowers/specs/*.md`**：`.codeartsdoer/specs/` 是本地未跟踪工作规格，不在仓库里，默认不扫；要扫别的目录用 `--dir`，但门禁只量默认目录。
- **`--strict` 已进门禁，但仍只是字符串启发式**：门禁以 `--strict` 运行后，新增规格必须显式写出边界并提到仓库路径 / 命令，否则红；判定只看「有没有说」而不看「说得对不对」，边界靠正文否定句里出现关键词也算（如「不包含」），不能当成需求到代码的强映射。
- **不做培训课程与通用 AI 提示模板**：幻灯片里的「全天培训」与「直接提示 vs 规范驱动」教学部分不是 MoonPub 的职责。
- **五环节里的 Design / Code / Test 没有新增检查**：接口与数据契约由 `tests/module_boundaries.rs`、实现由 clippy / clean、测试由 nextest / coverage / mutants 各自兜着，本轮没有重复造轮子。
- **不做企业级 SDD 全套平台**：第三页的规范驱动面向企业 / 大型 / 复杂项目；MoonPub 只取「先写规格、再写代码」与规格最低结构门禁，不搭需求管理 / 任务拆解 / 规格生成平台。
- **不把氛围编程当生产方式，也不宣称已消灭其风险**：原型与简单场景可以 vibe coding，但本仓的改动走完整门禁链与人工确认的最后一下发表；「不求甚解的代码堆积」靠 lessons / operations / 门禁持续缓解，不是已经解决的问题。
- **不新增 TDD / BDD 顺序门禁**：TDD / BDD 的精神已由单测、契约测试、nextest、`tests/module_boundaries.rs`、`evidence.json` 承担；本轮不强制「先写测试再写实现」的顺序（那更像流程约束，不是仓库能核对的形状）。
- **不宣称全仓 spec-first**：不是每个改动都要求先写 `docs/superpowers/specs/` 规格；`spec-lint` 只量跟踪的 6 份设计规格，会话内直接提示改码仍是常态。
- **规格到代码的强映射没有实现**：第四页说规范驱动「可追踪性强，需求到代码可映射」；MoonPub 只有 `promises.tsv` / `evidence.tsv` 在承诺层做核对，规格文档里的路径追踪是 `spec-lint --strict` 的硬要求但只是「提到路径 / 命令」的字符串检查（见上），不是强映射。
- **不宣称已从「个人提效」走到「组织级交付」**：跨会话协作靠 `AGENTS.md` + PR + 门禁 + `writing/operations/` 兜着，仍是个人 / 小型开源项目的工作方式。
- **不做「可执行规范 → 自动编码」流水线**：第五页的自动规划任务 / 自动生成代码 / 自动单测 / 自主修复是企业级 SDD 平台能力；MoonPub 只把规范做成可机器检查的最低结构，代码改动仍由人和 Agent 会话 + 门禁 + 人工确认兜着。
- **不宣称「Spec 为唯一参考依据」与交付周期提速**：本仓契约分散在 `AGENTS.md`、`docs/ARCHITECTURE_BOUNDARIES_ZH.md`、`docs/superpowers/specs/*.md`、`promises.tsv` / `evidence.tsv`、`writing/operations/`；也没有「周/月级 → 小时/天级」的度量，不做这类宣称。
- **不做多角色规范评审**：第五页的「所有角色评审确认」对应到本仓只有 PR 评审 + 门禁 + 人工确认最后一下发表，不额外造评审角色流程。
- **规格文档层停在 Level1 Spec-First，不是活文档**：`docs/superpowers/specs/*.md` 先写规格再改代码，但写完后作为设计留档，没有「修改代码必须反向更新规格」的机制；没有检查会因「代码变了而规格没跟着改」变红。
- **台账层只有 Level2 的局部对账形状，不等于规格 ↔ 代码双向同步**：`promises.tsv` / `evidence.tsv`、`invariants.toml`、`gates.toml` / `gates.lock`、`clean.toml` 做的是「登记 ↔ 测试/门禁/源码符号」的机器核对；它们不是 `spec.md`，也不从代码变更自动反向更新规格文档。
- **不采用 Level3 Spec-as-Code（规范即源码）**：MoonPub 是手写 Rust，没有「代码是规格的编译产物」的流水线；`gates.toml` / `invariants.toml` / `clean.toml` 只是可执行配置驱动门禁判定（`check-gates` / `check-invariants` / `check-clean`），不生成产品代码与测试。
- **不引入竞品工具**：OpenSpec / Spec Kit / Kiro / CodeAgent / Tessl 只作为第六页竞品对照登记，不新增外部依赖、不做集成（不把 MoonPub 改造成通用 AI 编程 / 规格平台）。
- **高质量 Spec 的 8 个组成块没有全部进 `spec-lint`**：规则只覆盖背景与目标 / 范围与非目标 / 验收标准三块的最低标题形状（+ 验收列表项、边界、仓库路径引用）；用户角色与场景、功能需求、非功能要求、约束与假设、接口 / 数据 / 契约、任务拆解无规则，本轮不新增（强制会逼出空壳标题，且存量 6 份规格都没有这些标题）。
- **`spec-lint` 不判定「高质量」**：第七页说「规格是一组可沟通、可验证、可执行的结构化信息」，四条原则里「描述要具体」「任务要可拆分」没有机械检查；「边界要清楚」「验收要可验证」也只是 `boundary` 关键词与 `acceptance_items` 列表项启发式 + 验证层（`evidence.json` / nextest / 契约测试）兜底，质量仍靠评审。
- **任务拆解不在跟踪规格里**：`.codeartsdoer/specs/<topic>/tasks.md` 是本地未跟踪的工作规格；跟踪的 `docs/superpowers/specs/*.md` 没有 tasks 文件，`promises.tsv` / `evidence.tsv` 只是承诺级拆分，不检查「任务要可拆分」。
- **不因第七页把门禁加严到 8 个组成块**：`--strict` 已是门禁档（必需 5 项 + 建议 2 项计入失败），本轮不加新规则，也不把 `spec-lint` 改成质量评分器。
- **模板的 10 节没有全部进 `spec-lint`**：规则只覆盖背景与目标 / 业务范围与非目标 / 验收标准三节的最低标题形状（+ 验收列表项、边界、仓库路径引用）；用户角色与核心场景、功能需求、非功能要求、约束与假设、接口与数据契约、任务拆解、风险与待确认问题无规则，本轮不新增；本地工作规格 `.codeartsdoer/specs/<topic>/{spec,design,tasks}.md` 的节更接近模板，但未跟踪、不在门禁里。
- **不提供强制 Spec 模板文件**：不往 `docs/superpowers/specs/` 放模板（会让「6 份存量规格」口径与门禁扫描范围跟着变），也不把模板做成新命令或脚手架；模板只作为本笔记里的对照口径。
- **写作要领只部分有机械检查**：「把范围内与范围外分别写清楚」由 `scope` + `boundary` 守；「每条需求尽量对应一个可验证结果」只在台账层（`promises.tsv` / `evidence.tsv`）成立；「必须 / 应当 / 不允许」情态词、「输入 / 输出 / 异常 / 边界条件」、「先写验收标准再实现」的顺序都没有检查。
- **`spec.md` / `design.md` / `tasks.md` 三分文件只在本地工作规格里**：跟踪的 `docs/superpowers/specs/*.md` 是单文件设计规格，没有配套的 `design.md` / `tasks.md`；三分法只在未跟踪的 `.codeartsdoer/specs/<topic>/` 里。
- **幻灯片里的「不好的 Spec」会被 `spec-lint` 放行**：用真实二进制实测（临时目录，去掉红字批注），默认档 `[OK] spec.md：建议补 [traceability]` 退出 0；`--strict` 仅因没提仓库路径 / 命令退出 1，9 个反例（语言模糊、范围不清、不可验证 / 缺边界条件、量化缺失、过于笼统、接口输入输出不完整且无异常定义、验收主观不可验证、任务拆解无映射 / 粒度随意、风险空白或敷衍）全部漏过；`title` 由第一个 H1 满足，`boundary` 因标题带「非目标」放行。规则只查形状，不评价质量。
- **不新增质量检查 / 评分器**：不做情态词（必须 / 应当 / 不允许）、量化词（尽量）、可验证性、异常定义、任务↔验收映射、风险是否敷衍的机器判断，也不把 `spec-lint` 改成质量评分器；质量仍靠评审与验证层。
- **不改写存量规格去贴合模板**：存量 6 份 `docs/superpowers/specs/*.md` 不按第八 / 九页的 10 节模板重排，也不新增模板文件；`spec-lint` 仍只守最低结构。
- **反例规格只放在临时目录实测，不入库**：只在验证 `spec-lint` 行为时临时写入、用完即删，不放进 `docs/superpowers/specs/`（否则会改变「6 份存量规格」口径与门禁扫描范围）。

## 验证入口

```bash
./scripts/spec-lint.sh            # 检查 docs/superpowers/specs（退出 0/1/2；默认档只 warn）
./scripts/spec-lint.sh --strict   # 门禁实际运行的档位（建议项也计入失败）
./scripts/spec-lint.sh --selftest # 10 个合成场景双向证明
./scripts/check-gates.sh          # 14 道门禁 + gates.lock 指纹一致
./scripts/check-invariants.sh     # 89 条（auto 88 / manual 1）
./scripts/check-promises.sh       # 11 条承诺 / 30 条证据
cargo nextest run --all-features --test spec_lint --test gates_selftest_contract
```

## 相关文档

- `docs/REFERENCES.md`（七、Rust 与 AI 开发）
- `src/bin/spec-lint.rs`（判定与 `--selftest`）
- `tests/spec_lint.rs`（真实二进制契约测试）
- `tests/gates_selftest_contract.rs`（`--strict` 接线守卫）
- `docs/ARCHITECTURE_BOUNDARIES_ZH.md`、`invariants.toml`、`gates.toml`、`promises.tsv`
