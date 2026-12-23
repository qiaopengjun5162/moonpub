# 输入侧情报流水线方案：从「刷手机找选题」到「数据进料 → 蒸馏 → 人守判断」

> 定位：这是一份**待评审的方案**，不是已实现的现状，也不是承诺的时间表。它与 [MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md](MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md) 平级——后者处理「成品 → 多平台发布」（输出侧），本方案处理「素材 → 选题 → 成品」（输入与处理侧）。两份合起来才是「输入 → 处理 → 输出 → 反馈 → 输入」的完整闭环。
>
> 缘起：2026-12-13 用户连发八条 X 链接，要求「吸收、移植、借鉴、优化完善」。本方案先对每条做**事实核查与吸收定级**（第二节），再落到 moonpub 的分层、契约与收编顺序。工作方式遵循 [AI_COLLABORATION_PROTOCOL_ZH.md](AI_COLLABORATION_PROTOCOL_ZH.md)：目标先行、评估可证伪、人类守设计判断。红线仍以 [ARCHITECTURE_BOUNDARIES_ZH.md](ARCHITECTURE_BOUNDARIES_ZH.md) 为唯一真源。

## 一、问题陈述

### 现状

输入侧已有能力，但都停在「样本与文字」层，没有形成闭环：

- `radar` 六个子命令：`add` / `list` / `import` / `analyze` / `suggest` / `scrape`。`scrape` 走 playwright-cli、失败回退 curl，把跨平台搜索页的标题样本存进 `trends.jsonl`；`analyze` 按文章词与样本的重叠度 + 互动分排序；`suggest` 从正文抽四类钩子生成标题，并且**每个钩子都标出处**。
- `intake` / `photo_article` / `bili subtitle` 产出素材与文稿。
- 缺口在 `radar` 之后：`suggest` 产出的是「标题建议」，不是「选题决策」；没有字幕/评论的内容级提取，没有按体裁分组的统计，没有成本护栏，没有发布后的数据回流。

项目已有纪律值得保留：`suggest.rs` 明确写「钩子必须由正文里的真东西撑着，不能是空壳句式」——这正是下面「证据链」原则的本地先例。

### 为什么要现在做

发布侧方案落地后，系统会 stable 地产出内容，但「发什么」仍靠人拍脑袋。输入侧不补，发布流水线越高效，无效内容的产量越高。Oil（下面第六节详述）用真数据给出了同样的结论：**框架能保证视频不出低级错误，火不火全看选题**。

### 目标 / 指标 / 完成态

| 项 | 内容 |
| --- | --- |
| 目标 | 新增一个情报源时，只写「源适配器」，不改流水线骨架、不改其他源；选题建议每条都带可核对的证据；发布后的真实数据能回流影响下一轮选题。 |
| 指标 | ① 每条选题建议都有证据出处，无出处的建议被守卫拦下；② 新源新增代码集中在 `src/radar/` 内，对其他模块改动为 0 或仅注册项；③ 一次情报任务的实际花费可预估、可核对。 |
| 完成态 | 证据链契约、成本护栏、反馈记录三项落为共享类型并有守卫；至少一个源按新契约接入；发布回执能转成反馈记录。 |
| 什么算失败 | 用「AI 直接出爆款选题」这类无约束提示词产出选题；让模型自己决定花费；把抓取失败包装成「选题已生成」。 |

## 二、外部参考的吸收定级（事实核查，2026-12-13）

用户连发的八条链接，逐条核实后**不全部照收**。定级规则沿用项目里「借鉴外部项目」的成熟纪律（见 `PROGRESS.md` 的 Y2A-Auto / OpenCLI / Agent-Reach 三条）：先核实许可与时效，再逐项排除不适用项，只取站得住的思路，Rust 独立实现，不搬运代码。

| # | 来源 | 事实核查 | 吸收定级 |
| --- | --- | --- | --- |
| 1 | PrismChemAI 视频号变现 | 长文属实；点名的 `konlu/story-studio` 1451★、Python、**CC BY-NC-SA 4.0**（与 moonpub MIT 不兼容），终点是剪映草稿、不是 mp4、不发布 | **不移植**：许可不兼容且无发布能力。吸收其「AI 标注 + 人工终审」纪律作为输入侧红线 |
| 2 | Stanley 爆款数据蒸馏 | 方法论长文属实；**未给任何具体数据 API 厂商或价格依据**；跨 X / 小红书 / 抖音抓评论有条款风险 | **只取方法论**：四步流水线（宏扫描 / 中位数 / 评论矿脉 / 证据链选题）进入第四节；「三分钟几毛钱」不采信 |
| 3 | agency-agents 角色库 | 推文称 173 万星，**实测 174,660（约 17.5 万）**，差一个数量级；仓库真实、MIT、140+ 角色提示词 | **只作语义层参考**：角色=视角启发，不承载任何确定性约束；数据夸大作为「营销贴需核实」的反例记入 |
| 4 | 七个开源仓库清单 | 七个仓库真实、星数属实；多为 awesome 文档清单或需自配 Playwright 的脚本 | **不吸收**：与输入侧架构无关 |
| 5 | 闲鱼自动化三件套 | 累计 35.4k★属实；`xianyu-auto-reply-fix` 为 **AGPL-3.0** 且 README 自写「仅供学习研究、勿用于违法违规」 | **不吸收**：许可以及合规双重不适配 |
| 6 | Oil 纯 AI 视频工作流 | 博客原文属实（见第六节）；每天 4 条、一周 20–30 条、有 12.8 万播放爆款；**V4 把模型从「从零写」降级成「照规范填空」**，自动化测试 12→216 项 | **核心借鉴**：三层分工 + 守卫回填 + 模板填空，进入第三、四节 |
| 7 | video-autopilot-kit | 推文推荐的项目 **2026-11-19 已退休**，v0.29.0 删除全部可执行代码，只剩文档；接替者 Editkin 为 GPL-3.0 | **不吸收**：空壳且许可证不兼容；作为「营销贴滞后」反例 |
| 8 | 贴图选题工具 | 付费 SaaS 营销贴，无开源实现、无技术细节 | **只作需求旁证**：印证「低粉爆款 / 藏赞比 / 全网实时搜」是选题侧的付费抓手，进入第五节对照 |

**结论**：真正可移植的代码一份都没有——要么许可不兼容（1/5/7）、要么无代码（2/8）、要么与架构无关（4）、要么只是提示词/方法论（3/6）。本方案的「移植」是**把站得住的思路翻译成 moonpub 的 Rust 契约与分层**，不是复制任何外部代码。这一点必须写死，避免后续有人以「借鉴」为名搬进 GPL/NC 代码。

## 三、核心判断：三层分工

这是整个方案的枢纽，直接来自 Oil 的实战与用户反复强调的原则。

| 归谁 | 做什么 | 在本方案的落点 |
| --- | --- | --- |
| **程序（确定性）** | 抓取、去重、分组统计、成本计算、证据出处核对、字段校验、质量控制 | 契约类型 + 守卫测试；「无出处的选题」「超预算的任务」在结构上不成立 |
| **模型（语义）** | 在程序给的证据范围内写选题、写钩子、改文案 | 模型只在边界内填空，不能自造事实、不能自定花费 |
| **人（判断）** | 定赛道与对标账号、终审选题、注入观点与真实细节 | 人守在「选题确认」与「成片抽检」两处，程序不替代 |

Oil 的三条实证，逐条对应：

1. **AI 味检查是程序守卫**：「不是……而是……」超过 1 次、长句过多就打回重写——规则写成代码，不靠模型自觉。对应本方案的 `QualityGate`。
2. **V4 把模型从「从零写」降级成「照规范填空」**：15 种镜头模板 + 速查卡，模型只交一份分镜文件。省 token、质量稳。对应本方案的 `Evidence` 结构——模型的产出必须是带出处的结构化填空，不是自由发挥。
3. **人看片发现的问题一条条写成代码检查**：满屏小字、画面停留过久、音画不同步、闪烁，自动化测试 12→216 项。对应本方案「守卫回填」红线：每次人工发现的问题，都要落一条守卫测试，而不是只在聊天里说。

> 诚实边界：Oil 的框架升级后播放量**没有**跟着涨，作者自己说「火不火看选题、非常依赖选题、偶尔需要人介入」。所以本方案不承诺「用了就爆」，只承诺「流程可复现、证据可核对、成本可预估」——这些才是程序能保证的。

## 四、四层模型在输入侧的映射

与发布侧同构，依赖严格向下，源之间零横向依赖：

```text
应用层      moonpub radar <cmd> / 未来 topic 命令 / Agent
            只做参数解析、能力展示、人类可读输出
              │ 依赖
              ▼
工作流层    进料 ─ 蒸馏 ─ 校验 ─ 回执 ─ 反馈
            平台无关的编排骨架；证据链与成本护栏在这里成为结构
              │ 调用（trait）
              ▼
能力层      radar 源适配器 │ 字幕源 │ 评论源 │ (future)
            每个源一个适配器：搜索页解析、内容提取、平台特色
              │ 依赖
              ▼
基础层      http_client │ media_meta │ error │ ledger │ config
            业务无关；不 import 任何业务模块
```

发布侧的四层骨架可以直接复用：`Risk` 分级（这里主要是 `PublicRead` / `PrivateRead`，抓取评论可能需要登录态）、`skipped` 语义（源不可用、额度不足、被去重）、`PackageReady` 类似物（产出待人工确认的选题包而非自动发布）。

## 五、统一契约草案

契约用 **Rust 类型**表达，不用 Markdown 约定——确定性归程序。以下为草案，字段在评审时可增删，但「证据必带出处」「成本必可预估」「反馈必关联发布」三条不变。

```rust
/// 一条证据：任何选题建议都必须挂至少一条。出处可核对是硬约束。
pub struct Evidence {
    pub source: &'static str,   // "trends.jsonl" | "subtitle" | "comments"
    pub ref_id: String,         // 样本 id / 字幕时间戳 / 评论 id
    pub quote: String,          // 原文片段，不改写
}

/// 一条选题建议：模型在证据范围内填空的产物。
pub struct TopicCandidate {
    pub angle: String,          // 切入角度
    pub hook: String,           // 开头钩子
    pub evidence: Vec<Evidence>, // 非空；守卫拦截空证据
    pub confidence: f32,        // 统计置信度（如分组中位数相对值），不是模型自评
}

/// 成本护栏：执行前先算，超预算在结构上不能开跑。
pub struct CostGuard {
    pub estimated_calls: usize,
    pub estimated_units: f64,   // 预估花费（接口计费单位或 token 折算）
    pub budget: f64,            // 用户设定的上限
}
impl CostGuard {
    pub fn within_budget(&self) -> bool { /* estimated_units <= budget */ }
}

/// 一次蒸馏的回执：与发布侧 PublishReceipt 同一套语义。
pub struct TopicReceipt {
    pub candidates: Vec<TopicCandidate>, // 每条都有证据
    pub cost: CostGuard,                 // 实际花费可核对
    pub skipped: Option<Skipped>,        // 源不可用 / 超预算 / 去重
    pub detail: String,                  // 人读的一句话 + 下一步
}
```

发布侧能力对照（Stanley 四步 + 老王功能清单，映射成 moonpub 的能力项）：

| 外部形态 | moonpub 对应能力 | 来源 |
| --- | --- | --- |
| 赛道宏扫描、前 3 秒钩子 | `radar scrape` 已有标题样本；新增字幕/钩子提取 | Stanley + 老王 |
| 按体裁算播放中位数 | 新增分组统计守卫（按体裁/时长分组，不用单个爆款当依据） | Stanley |
| 高赞评论挖痛点 | 新增评论源适配器；抓取有条款风险，默认不启用 | Stanley |
| 低粉爆款、藏赞比、全网实时搜 | `radar` 现有 `engagement_score` 扩展；不接付费 SaaS | 老王 |
| 成本护栏 | `CostGuard` 类型 + 守卫 | Stanley 的「先算花费再开跑」 |

## 六、反馈闭环：接上发布侧

这是两份方案的接缝，也是当时完全缺失的一环（反馈层与 `radar suggest` 的历史依据已在 2026-12 落地，见下方落地进度）。Oil 的做法是「发布 → 隔天回收数据 → 复盘选题 → 决定下一条角度」，对应到 moonpub：

```rust
/// 一次发布后的真实数据回流，关联回产生它的选题。
pub struct FeedbackRecord {
    pub receipt_url: String,      // 关联 PublishReceipt::url
    pub topic_ref: String,        // 关联 TopicCandidate 的来源
    pub views: Option<u64>,
    pub engagement: Option<u64>,
    pub recorded_at: String,
}
```

闭环路径：`TopicCandidate`（输入侧）→ 人确认 → 成品 → `PublishReceipt`（发布侧）→ `FeedbackRecord`（数据回收）→ 反哺下一轮 `TopicCandidate` 的 `confidence` 与赛道权重。

**诚实边界**：数据回收涉及各平台的数据接口或页面抓取，可达性与发布侧一样会漂；先做「人工录入反馈」的最小形态，能证明闭环成立即可，不承诺自动回收——自动抓评论/数据同样踩平台条款（见第八节）。

## 七、收编顺序（每步单独可验证，任何一步停下系统都可用）

1. **立证据链契约**：把 `Evidence` / `TopicCandidate` / `TopicReceipt` 提为共享类型；先让 `radar suggest` 产出的标题建议带上已有出处，语义不变。验证：现有 `radar` 测试全绿，输出字节级变化可解释。
2. **加质量守卫**：把「无出处的建议」「钩子无正文支撑」写成守卫测试；`suggest.rs` 已有的出处标注是蓝本。验证：变异测试抓得到「删掉出处校验」。
3. **加中位数统计**：在 `analyze` 里按体裁/时长分组算中位数，替代「单条爆款」的判断。验证：合成样本下中位数与均值结论不同时，输出采用中位数。
4. **加成本护栏**：`CostGuard` 落地，`radar scrape` 执行前先算调用量并核对预算。验证：超预算时零网络请求。
5. **接字幕/评论源**：先做字幕源（平台字幕可能已存在、无需转写，参考 `bili subtitle` 的成熟做法）；评论源默认关、明确条款风险。验证：新源只改 `src/radar/` 内代码。
6. **接反馈闭环**：先做人工录入 `FeedbackRecord`，验证它能影响下一轮 `confidence`；自动回收另立评估。

### 落地进度（2026-12-13）

- **合并状态**：四批代码已固化为单个 Conventional Commit，经 PR #361（squash，commit `d60fe8d`）**合并进 `main`**。CI 五道必绿门禁（test / coverage / msrv / secret-scan / windows-smoke）全绿后由分支保护放行。此前"在隔离 worktree、未合并"的状态已结束。
- **发版状态（v0.4.53 已发布）**：因四批全程在隔离 worktree 开发，遗漏了重录验证证据，发版门禁 `release-pr-check.sh` 报 STALE 拦住。在基于 main 的干净 worktree 重录 evidence（1830 passed / 82.74%，hash `78145309...`），经 PR #362（`chore(evidence)`，hidden 不顶版本）合进 main。release PR #359 的 bot CI 经 `--approve` 放行、5 项全绿后 squash 合并（commit `a63f891`）；本地打 tag `v0.4.53` 推送触发单一 release run（49128495218）全绿、11 资产齐全、`draft=false`/`pre=false`。合并后回溯空 PR #363（release 0.4.54，src 零改动 + CHANGELOG +213）按判据关闭。开放 PR 清零。
- ⚠️ **本次踩坑**：`release-pr-check.sh` 在共享工作区跑会读被并发会话污染的 src（hash 在两次调用间从 `edc6970f` 变到 `2d35ef7a`）和旧 evidence，误报 STALE；必须在基于最新 main 的干净 worktree 里跑。共享工作区全程未碰（49 项并发改动原样）。
- **第 1、2、4 步的代码已落地**（随 PR #361 进 main）：新增 `src/radar/topic.rs` 落地 `Evidence` / `TopicCandidate` / `CostGuard` / `TopicReceipt` / `Confidence`，并接进 `suggest.rs`——四类钩子经 `grounded_hook` → 回执守卫才进输出。契约字段按实现收紧：第五节草案的 `source/ref_id/quote` 保留，`confidence` 从裸 `f32` 收紧为私有的 `Confidence` newtype（只能由程序计数构造）；`TopicReceipt` 增加 `is_ok()`。偏差属实现细化，不改变「证据必带出处 / 成本必可预估 / 置信度必来自统计」三条不变约束。
- **守卫接在构造函数**：`TopicReceipt::from_candidates` 就地执行超预算（→零候选）与无出处（→剔除）两道守卫，避免「忘记在调用点检查」。变异验证：两道守卫分别改坏，对应测试都变红。
- **验证**：fmt/clippy 无警告，全量 1812 passed / 1 skipped（新增 16 条契约测试 + suggest 接线，`FeedbackRecord` 未提前实现以免造死代码）。复盘见 `ENGINEERING_LESSONS_ZH.md` 同日条目。
- **第 3 步（中位数统计）也已落地**：`src/radar/analyze.rs` 新增 `median_u64` + `track_baselines`，按 keyword（体裁/赛道）分组取互动中位数，接进 `analyze_article` 输出的「赛道水位」段——推荐赛道由中位数决定，单条爆款不改变结论。可证伪测试先断言「按均值会得出相反结论」（A=[10,10,10,1000] 均值 257、B=[100,100,100,100] 均值 100），再断言输出采用中位数（A=10、B=100）；变异验证把中位数换成均值，两条测试当场红。全量升至 1819 passed / 1 skipped（本批 +7 条）。
- **第 5 步（字幕源）也已落地**：新增 `src/radar/transcript.rs`，做 `bili subtitle` 产物的**下游**（并发会话在主工作区新加了那个上游文件，未提交，本分支不含、也不搬它）。解析 `[mm:ss] 文本` 文稿，只用开场 3 秒窗口的行、按程序规则（数字/疑问/反差/长度）打分选钩子，每行挂 `Evidence("subtitle", 时间戳, 原文)` 经 `TopicReceipt` 守卫；置信度只由 `from_counts` 从命中数构造。接进 `analyze_article`：仅当正文含 `[mm:ss]` 行才追加钩子段，普通文章输出字节不变。可证伪测试断言 45 秒金句被窗口排除；两次变异（去窗口 / 排序忽略打分）各自让对应测试红。**评论源按方案默认关**——抓 X / 小红书评论踩平台条款，不借字幕名义绕过。全量升至 1830 passed / 1 skipped（本批 +11 条）。
- **仍待评审**：第 6 步（反馈闭环）未动。第 6 步的 `FeedbackRecord` 依赖发布侧 `PublishReceipt` 落地，故本批未造该类型。
- **第 6 步（反馈闭环）部分落地（2026-12-23）**：`FeedbackRecord` 与 `feedback.jsonl` 及 `feedback add/list/report/brief/sync` 已在 `src/feedback/` 落地；`radar suggest` 新增「历史依据（经验反哺选题）」段，按文章 slug 引用 `.moonpub/feedback.jsonl` 的最新反馈（目标平台排最前，逐条带录入时间、出处、指标、互动率与链接）与 `30-INDEX/reviews/` 下提及该 slug 的复盘（最多 3 份），关联不上时明确写「无历史依据」，反馈文件损坏时明示读取失败而不冒充无依据。**诚实边界**：该段只做可追溯引用，尚未按反馈调整候选标题的 `confidence` 或赛道权重。

## 八、红线登记与开放问题

需要**新增登记**的红线（实现时逐条落 `invariants.toml`，写好守卫与变异验证）：

1. `TopicCandidate::evidence` 不得为空；无出处的建议不得进入输出。
2. `CostGuard::within_budget()` 为假时不得发起任何网络请求。
3. 模型产出的 `confidence` 不得来自模型自评，必须来自程序统计。
4. 任何外部参考代码（尤其 GPL / AGPL / CC BY-NC-SA）不得进入仓库；借鉴只取思路，Rust 独立实现。

需要人拍板的开放问题：

- **合规边界**：抓 X / 小红书 / 抖音的评论与字幕踩平台条款；评论源是否只做「用户自己提供数据」的离线分析，默认不自动抓取？
- **成本口径**：`estimated_units` 用接口计费单位还是 token 折算？没有真实 API 时怎么估？
- **反馈自动化的尺度**：先人工录入，还是直接评估自动回收？后者要重新核对每个平台的数据接口可达性。
- **角色库用不用**：agency-agents 的 140+ 角色是 MIT 提示词，可作选题评审的视角启发，但要不要引入、怎么防止它变成「万能提示词」替掉确定性守卫？

## 九、成功标准（可证伪）

- 每条选题建议都有可核对的证据出处；删掉出处校验的变异体被抓到。
- 超预算时零网络请求，由守卫证明而非靠调用点自觉。
- 新增一个情报源时，对现有模块的 diff 为 0（注册项除外）。
- `FeedbackRecord` 能关联到一条 `PublishReceipt`，并真实改变下一轮 `confidence`。
- 现有 `radar` / `intake` / `bili subtitle` 命令行为保持兼容。

## 十、与发布侧方案的关系

本方案与 [MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md](MULTIPLATFORM_PUBLISH_ARCHITECTURE_ZH.md) 是两个平级的待评审方案，互不修改对方的结论：

- 发布侧处理「成品 → 多平台」，本方案处理「素材 → 选题 → 成品」。
- 两处的 `skipped` / 回执语义 / `Risk` 分级共用同一套约定，不各写一套。
- 反馈闭环是唯一接缝：`PublishReceipt` → `FeedbackRecord` → 下一轮 `TopicCandidate`。
- 任何一侧的实现若要求另一侧改动核心契约，说明边界切错了——这正是分层要挡住的情况。
