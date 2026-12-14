# 多平台发布架构方案：从「逐条跑通」到「一次定义、多端适配」

> 定位：这是一份**待评审的方案**，不是已实现的现状，也不是承诺的时间表。它只回答一个问题——当发布目标从微信扩到小红书、B 站、YouTube 乃至更多平台时，哪些逻辑统一、哪些留在平台内、按什么顺序收编。
>
> 与现有文档的关系：[PLUGIN_ARCHITECTURE_ZH.md](PLUGIN_ARCHITECTURE_ZH.md) 定义的是「一篇文章 → 发布目标」的窄接口（`PublishTarget` / `ExportTarget`，文章路径），并且明确暂缓小红书、B 站；现实是这两个平台已经落地。本方案是它的**上位泛化**：把「发布」从「文章的一个出口」提升为独立的四层模型，文章只是其中一种载荷。本方案不改那份文档的既有约定，只补它没覆盖的部分。
>
> 红线仍以 [ARCHITECTURE_BOUNDARIES_ZH.md](ARCHITECTURE_BOUNDARIES_ZH.md) 为唯一真源；本方案涉及红线的地方只引用编号与条目名，不另抄副本。工作方式遵循 [AI_COLLABORATION_PROTOCOL_ZH.md](AI_COLLABORATION_PROTOCOL_ZH.md)：目标先行、评估可证伪、人类守设计判断。

## 一、问题陈述

### 现状

发布能力是一条一条跑通出来的，每条链路各自完整：

- 微信：`src/wechat.rs` + `src/publish.rs` + `src/push_browser.rs` / `src/cdp.rs`，文章 HTML 走 API 草稿，后台配置走浏览器自动化。
- 小红书：`src/xhs.rs` + `src/xhs_package.rs` + `src/xhs_ledger.rs`，合规包 + CDP 发布 + 台账去重。
- B 站：`src/bili/`（11 个文件），扫码登录 + wbi 签名 + upos 分片上传 + 稿件提交。
- 导出：`src/export/`，Zola 是第一个 `ExportTarget`。

每条链都自己实现了「校验 → 凭据 → 执行 → 回执」这一整段。它们长得像，但**没有共享协议**：`bili` 的 `SubmitPlan`、`xhs` 的 `NotePlan` / `PublishReceipt`、微信的 `PublishOutcome` 各说各话，后者只有一个 `message: String`。

### 为什么要现在改

继续按一条一条加，每加一个平台就复制一遍同样的骨架，同时复制一遍同样的纪律（默认预演、写通道不重试、凭据不进日志、回执可机器读）。缺口会随平台数线性增长，而平台数还会涨。

但直接把三条链合并成一个"大共用 struct"是错的——那是把 `tid`/`copyright`/`note`/`image_count`/原创声明塞进同一个类型，最后到处是 `Option` 和 `match`，比现在更难改。

### 目标 / 指标 / 完成态

按协作协议，先把三件事写死：

| 项 | 内容 |
| --- | --- |
| 目标 | 新增一个发布平台时，只写「平台适配器」，不改工作流骨架、不改其他平台、不改 CLI 编排。 |
| 指标 | ① 统一回执语义被所有 mutating 平台共用；② `tests/module_boundaries.rs` 证明平台之间零依赖；③ 加平台时新增代码集中在 `src/<platform>/`，对其他模块的改动为 0 或仅注册项。 |
| 完成态 | bili / xhs / 微信三条 mutating 链都实现统一协议；YouTube 作为第一个「按协议新增、零现有平台改动」的验证案例跑通；上述三条指标都有门禁守着。 |
| 什么算失败 | 为了统一而让平台类型塞满 `Option`；或为了省事在工作流层写 `if platform == ...`；或回执仍是各平台一套字符串。 |

## 二、核心判断：统一什么，不统一什么

这是整个方案的枢纽。切错了，后面全错。

| 统一（工作流层 / 基础层） | 留在平台内（能力层） |
| --- | --- |
| 流程形状：预演 → 取凭据 → 执行 → 回执 | 认证方式：扫码 Cookie / OAuth / API key |
| 预演与执行是**两个函数**，不是一个带开关的函数 | 上传协议：upos 分片 / 可续传上传 / multipart / API 草稿 |
| 风险分级：公开读 / 私有读 / 换取登录态 / 会改状态 | 平台专有字段：`tid`、`copyright`、`note`、`image_count`、原创声明 |
| 写通道不重试（重发可能多投一条） | 字段校验规则：标题字符上限、图片数量上限、标签格式 |
| 回执语义：成功了吗 / 链接 / 跳过原因（稳定码 + 人读原因） | 平台响应解析、URL 拼接、错误码翻译 |
| 凭据存储与脱敏契约 | `Referer` / 指纹 / 签名等平台特有加固 |

一句话：**统一"流程与结果的语言"，不统一"内容载荷的形状"**。各平台的 Plan 类型保持自己的强类型，通过协议边界翻译成中立回执，而不是削成一个大共用结构。

### 贯穿全局的分工原则：程序守边界，模型做语义，人守判断

这条原则不只适用于发布，而是本案与输入侧方案共同的基座（2026-12-13 从 Oil 的纯 AI 视频流水线吸收，见 [INPUT_PIPELINE_ARCHITECTURE_ZH.md](INPUT_PIPELINE_ARCHITECTURE_ZH.md) 第三节）：

| 归谁 | 在发布侧的落点 |
| --- | --- |
| 程序（确定性） | `preview`/`execute` 分离、写通道不重试、回执由真实状态置位、凭据脱敏——全部写成类型与守卫，不靠调用点自觉 |
| 模型（语义） | 只在需要理解与创造的环节介入（如看图起名、文案润色），产出必须落在程序给出的结构边界内 |
| 人（判断） | 平台资质与付费决策、默认预演下的 `--execute` 确认、关键节点终审 |

判据：一个约束如果「能被清晰定义」，就必须是代码/守卫，不能留在提示词里。Oil 的实证佐证——它把「AI 味检查」写成程序守卫、把「人看片发现的问题」一条条回填成 216 项测试，框架稳住了低级错误；但播放量没跟着涨，火不火仍看选题。这说明程序能保证边界，保证不了语义判断，后者必须留给模型和人。本方案因此不承诺「自动发布 = 效果」，只承诺「流程可复现、回执可核对、凭据不外泄」。

### 第三个维度：可达性决定执行终态

前两维之外，后续平台清单暴露了一个此前没进方案的事实：**平台对"程序代发"的开放程度差异极大**，而且跟认证方式、内容形态都不相关：

| 可达性 | 含义 | 清单里的平台 |
| --- | --- | --- |
| 官方 API 自助可达 | 个人或小团队可申请到写权限，合规直发 | YouTube、X（按量付费）、快手（企业主体资质） |
| 官方 API 存在但卡主体 | 接口在，代发能力只批特定主体 | 抖音：`video.create.bind` 的"代替用户发布"能力只接受党政机关 / 事业单位的网站应用 |
| 无对外发布 API | 只能浏览器自动化或人工上传 | 视频号、小红书 |

这推翻了"所有平台 `--execute` 都走到同一状态"的隐含假设。协议必须能为同一个 `--execute` 表达三种终态：平台状态已变 / 产出合规包待人工上传 / 只完成校验。否则要么谎报"已发布"，要么把"合规包已生成"误判成失败。

**可达性会变**：抖音 CLI 的代发命令 2026 年被服务端下线、X 从固定套餐改成按量计费、YouTube 的未验证项目限制刚在 2026-11 解除。所以可达性是**适配器的一项声明**，不是写死在工作流层的判断——平台变了只改适配器，不改骨架。这正是分层要挡住的那类漂移。

## 三、四层模型

```text
应用层      moonpub <platform> <cmd> / Obsidian 插件 / 未来 Agent
            只做参数解析、能力展示、人类可读输出
              │ 依赖
              ▼
工作流层    预演 ─ 凭据 ─ 执行 ─ 回执
            平台无关的编排骨架；"预演/执行分离"在这里成为结构
              │ 调用（trait）
              ▼
能力层      wechat │ xhs │ bili │ youtube │ (future)
            每个平台一个适配器：认证、上传、元数据翻译、平台特色
              │ 依赖
              ▼
基础层      http_client │ media_meta │ error │ ledger │ config
            业务无关；不 import 任何业务模块
```

依赖方向严格向下：应用层 → 工作流层 → 能力层 → 基础层。**没有反向依赖，也没有同层横向依赖**。能力层里各平台之间零 import——这与现有红线「`src/bili/` 与 `wechat` / `xhs` 平级、互不相认」完全一致，本方案不修改它，只是给它一个结构化的理由：共性靠"都向下依赖同一个协议"实现，不靠"平台互相认识"实现。

注意模型**不覆盖输入侧**。`intake` / `photo_article` / `radar` / `bili subtitle` 属于「输入与处理」，它们产出的是素材与文稿，不是发布载荷。本方案处理的是「成品 → 多平台」这一段。把输入侧也塞进来会让边界失焦——输入侧另有平级方案 [INPUT_PIPELINE_ARCHITECTURE_ZH.md](INPUT_PIPELINE_ARCHITECTURE_ZH.md)（素材 → 选题 → 成品）。两份方案互不修改对方结论，只通过第六节末尾的反馈闭环接缝相连。

### 三个现成的种子

这套分层不需要推倒重来，项目里已有三处可直接长出来的接缝：

1. **`src/plugin.rs::PublishTarget`**：已经是"统一出口 + 能力元数据"的雏形，但只服务文章路径，且 `PublishOutcome { message: String }` 太薄，没有 `published` / `url` / `skipped`。
2. **`src/publish_steps.rs::StepIo` 与 `src/init.rs::WizardIo`**：证明项目接受"trait 接缝 + FakeIo 单测"这套写法，新模式照抄即可，不用重新说服谁。
3. **`src/media_meta.rs`**：架构红线明确它是 LEAVES 底座、自己不许依赖任何业务模块——基础层的现成样板。`http_client`（代理策略）、`error`（脱敏）同层。

## 四、统一契约草案

契约用 **Rust 类型**表达，不用 Markdown 约定。这是项目既定原则的延伸：确定性归程序，语义判断才归人或模型。

> **落地状态（2026-12-14）**：本节的 `Execution` / `PublishReceipt` / `Skipped` 已进 `src/receipt.rs`（基础层叶子，登记在 `tests/module_boundaries.rs` 的 `LEAVES`）。两样东西**故意没抬**：`Risk` 仍住 `src/bili/mod.rs`（`invariants.toml` id=48 把三条守卫符号钉在那条路径上，搬它属于第六节步骤 2），`Reachability` 等 `PublishCapability` trait 落地才有读者。xhs 那边也不是「别名」而是**转换**，理由见步骤 1。

### 中立回执：以 xhs 为蓝本

`src/xhs.rs` 已经有项目里最完整的回执模型：`PublishReceipt { note, url_after, screenshot, published }`、`SkippedNote { note, code, reason }`（`code` 是稳定原因码供脚本分支，`reason` 是人读出路）。以它为蓝本提升为平台无关类型：

```rust
/// 一次执行走到哪一步。不是所有平台都允许程序代发，终态必须能区分。
pub enum Execution {
    Previewed,      // 只校验、只打印，什么都没产出
    PackageReady,   // 产出合规包/待上传物，等人去平台人工上传
    Published,      // 平台状态真的变了
}

/// 平台无关的一次发布结果。字段少而固定，平台专有细节不进这里。
pub struct PublishReceipt {
    pub platform: &'static str,   // "wechat" | "xhs" | "bili" | "youtube" | ...
    pub execution: Execution,     // 终态；由它派生 published，不另设 bool
    pub url: Option<String>,      // 平台链接；草稿 / 包模式可为 None
    pub skipped: Option<Skipped>, // 被台账/额度/去重拦下时
    pub detail: String,           // 人读的一句话，含下一步
}
impl PublishReceipt {
    /// 只有真正改了平台状态才算 published，接口回 0 不算。
    pub fn published(&self) -> bool { matches!(self.execution, Execution::Published) }
}

/// code 给机器分支，reason 给人看。两者不共用一种格式。
pub struct Skipped {
    pub code: &'static str, // already_published / daily_cap / ...
    pub reason: String,
}
```

要点：`published()` 是事实陈述，不是接口回 0 就算成功；`skipped` 把"没发"和"发了"分开，避免退出码 0 被误读成已发布（B 站红线里明确禁止"把接口回 0 写成已发布"）。`PackageReady` 这一档让"抖音/视频号只能生成合规包、由人上传"成为**成功执行**，而不是失败或谎报。

### 风险分级：以 bili 为蓝本

`src/bili/mod.rs::Risk` 四级（`PublicRead` / `PrivateRead` / `Session` / `Mutating`）已经把"要不要读凭据""是不是默认 dry-run"写成了结构，而不是靠每个调用点自觉。提升为共享类型：

```rust
pub enum Risk {
    PublicRead,   // 不登录、不改状态
    PrivateRead,  // 需登录、只读
    Session,      // 换取登录态本身（会开浏览器，但不改平台状态）
    Mutating,     // 会改平台状态，默认 dry-run
}
impl Risk {
    pub fn requires_login(self) -> bool { /* PrivateRead | Mutating */ }
    pub fn mutates(self) -> bool { /* Mutating */ }
}
```

统一后，"默认预演"不再依赖调用者记得加判断——`Mutating` 的 `mutates()` 为真，工作流层据此强制走预演路径。

### 可达性：与风险正交的第二个分级

```rust
/// 平台允许程序代发到哪一步。与 Risk 正交，不要合并成一个枚举。
pub enum Reachability {
    ApiDirect,   // 官方 API 自助可达，可直发（youtube / x / 快手企业号）
    PackageOnly, // 有接口但主体不够格，或压根没有发布 API → 只出合规包（抖音 / 视频号 / xhs）
    PreviewOnly, // 只读平台，不提供任何发布动作
}
```

它决定 `--execute` 的**实际含义**：`ApiDirect` 才调写接口并回 `Execution::Published`；`PackageOnly` 时 `--execute` 只生成待上传物并回 `Execution::PackageReady`，退出码 0 表示"包已就绪"，绝不宣称已发布。这样"平台不给发"变成一种**可声明的能力状态**，而不是需要工作流层写 `if platform == ...` 的特例。

### 载荷不统一

**不**定义 `CommonPost { title, desc, cover, tags, ... }`。平台适配器各自持有强类型 Plan（bili 的 `SubmitPlan` 含 `tid`/`copyright`，xhs 的 `NotePlan` 含 `images`/`passed`，YouTube 的 `VideoPlan` 含 OAuth token 与隐私状态）。跨过协议边界时只传中立回执，不传载荷——载荷从 CLI 参数直接进平台适配器，不经过工作流层。

## 五、能力层 trait 草案

`PublishTarget` 保留给文章路径（微信草稿 / 后续 WordPress、Ghost），不动它，以免破坏 `capabilities` 输出和 Obsidian 插件契约。新增一条面向"平台发布"的 trait，先只覆盖 mutating 能力：

```rust
/// 一个平台适配器。只约定行为，不约定载荷形状。
pub trait PublishCapability {
    /// 平台标识，进回执与日志，不用显示名。
    fn id(&self) -> &'static str;
    /// 风险分级；决定是否默认 dry-run、要不要读凭据。
    fn risk(&self) -> Risk;

    /// 可达性声明：本平台允许程序走到哪一步（直发 / 只出包 / 仅预演）。
    /// 由适配器声明而非工作流层写死——平台收紧权限时只改这里。
    fn reachability(&self) -> Reachability;

    /// 阶段一：校验 + 生成平台特有计划 + 渲染人可读预演。
    /// 纯函数，一个请求都不发。预演必须报出与执行相同的校验错误。
    fn preview(&self, args: &ArgView) -> Result<String, AppError>;

    /// 阶段二：唯一会改平台状态的方法。
    /// 由工作流层在显式 --execute 且 risk.mutates() 时才调用。
    fn execute(&self, args: &ArgView) -> Result<PublishReceipt, AppError>;
}
```

`preview` 与 `execute` 是**两个方法**，照搬 `bili/publish.rs` 的做法（该文件注释写得很清楚：把预演和执行写成两个函数，是为了让"忘记加开关"在结构上不成立）。`ArgView` 是只读的参数视图，不是可变全局配置。

`Reachability` 与此前的 `Risk` 是两个正交维度，别合并：`Risk` 回答"这一步会不会改平台状态、要不要登录"，`Reachability` 回答"平台会不会让程序走到那一步"。抖音是"能登录、有接口，但代发主体不够格"，视频号是"能登录，但没有发布接口"——两者风险都高，可达性却不同，合并成一个枚举就会丢信息。工作流层据此决定 `--execute` 的实际含义：可达性为 `ApiDirect` 才调写接口，为 `PackageOnly` 时 `--execute` 只生成合规包并回 `Execution::PackageReady`。

### 各平台特色对照（为什么它们不能被塞进同一个 struct）

| 平台 | 认证 | 写通道 / 可达性 | 特色字段 / 纪律 | 接口依据 |
| --- | --- | --- | --- | --- |
| wechat | AppSecret → API token | API 草稿 + CDP 后台配置 | 原创/赞赏/留言/创作来源；保存后必须 reload 复核 | 微信官方 API |
| xhs | 独立 Chrome profile + session | 无对外发布 API → CDP 自动化 | 单篇 ≤18 图、3:4、EXIF/GPS 剥离、文案过滤、台账去重 | 开放平台只覆盖电商/品牌；个人发布无接口 |
| bili | 扫码 → session Cookie | wbi 签名 + upos 分片 + `add/v3`（网页私有） | 标题 ≤80 字、`tid`/`copyright`、写通道零重试、Cookie 只发创作中心 | 逐条对过 biliup；官方投稿 API 需企业资质 |
| youtube | OAuth 2.0（API key 不能上传） | 官方 `videos.insert` 自助可达 | `snippet`/`status` 元数据、独立上传配额桶 | 官方 YouTube Data API v3 |
| x / twitter | OAuth 2.0 user token + `media.write` | 官方 `POST /2/tweets`，按量付费 | 发推即时无定时；带 URL 的推计费远高于纯文本 | 官方 X API v2，2026 起 pay-per-use |
| 抖音 | OAuth 2.0（`access-token` + `open_id`） | `upload_video` → `create_video`，**代发能力卡主体** | 分片 >300MB 强制、≤15 分钟 / 4GB / 标题 1000 字、75 条/用户/天；审核期仅自己可见 | 官方文档在，但"代替用户发布"仅党政机关/事业单位网站应用；抖音 CLI 代发命令 2026 被服务端下线 |
| 快手 | OAuth 2.0 + 签名 | 官方上传/发布接口，需企业主体审核 | 分片上传、状态查询、IP 白名单；部分能力按行业单独申请 | 快手开放平台；接口齐但入驻走企业资质 |
| 视频号 | 创作者后台登录态 | **无对外发布 API** → 浏览器自动化或人工 | 官方只有网页端定时发布（需实名 + 近 30 天 3 条原创，7 天内整点）；企业服务商通道不自助 | 公众号图文接口 ≠ 视频号发布接口；市面工具均为浏览器自动化 |

> **可达性事实会漂移，本表只标注查证日期（2026-12-13）与依据来源**。实现前必须重新核对官方文档，尤其抖音的能力实验室准入、X 的费率、快手的资质范围——这三处是历史上反复变的地方。Adapter 的 `capability()` 声明必须能不改骨架就跟着改。

YouTube 的接口事实（2026-12-13 查官方文档，写进实现时仍需逐条复核）：

- `videos.insert` 上传视频 + 元数据，文件上限 256 GiB，MIME `video/*` / `application/octet-stream`（<https://developers.google.com/youtube/v3/docs/videos/insert>）。
- 配额：上传有**独立桶**，默认每天 100 次、每分钟 100 次，每次 1 单位；其他端点共享每天 10000 单位（<https://developers.google.com/youtube/v3/determine_quota_cost>）。
- 2026-11-02 起，未验证 API 项目上传的视频不再强制 private；配额成本此前已从约 1600 单位降到约 100（<https://developers.google.com/youtube/data/revision_history>）。
- 用户侧前置：Google Cloud 建项目、启用 API v3、配 OAuth 同意屏幕、拿 client id/secret——这一步 Agent 不能代劳，属于人类守判断的环节。

视频号只读诊断（2026-12-14 落地，`moonpub channels-doctor`）：

- **2026-12-14 复核**：视频号仍无面向普通开发者的对外发布 API。开放能力目录只有直播 / 橱窗 / 留资 / 罗盘等运营能力，没有"发布视频/动态"的写接口；网页端定时发布需实名 + 近 30 天 3 条原创，企业服务商通道不自助。上表视频号行的可达性判断不变，仍为 `Reachability::PackageOnly`。
- **只读不豁免**：《微信视频号运营规范》4.3 禁止使用外挂 / 插件等受限方式接入；市面"批量发视频号"工具均走浏览器自动化，**"只读"不自动豁免**——是否构成受限接入需微信书面许可。因此 `channels-doctor` 只诊断"平台今天还让不让发、登录态是否可用"，不上传、不发布、不重放任何私有接口。
- **登录态是短生命周期的人工资源**：官方口径 4 小时需有操作、最多 24 小时（第三方实测约 12 小时）。诊断停在登录页就提示本人扫码，不自动登录 / 刷新 / 重试续期；不把 cookie / 二维码 / storage state 写进报告、日志或截图。
- **判定判据（纯函数 `src/channels.rs::classify_login_state`）**：URL 路径进入 `/platform/` 且只读看到平台壳菜单（内容管理 / 数据中心 等）才算 `ready`；否则一律 `needs_login`。误报 needs_login 只是多扫一次码，误报 ready 会让人以为能发却发不出去，代价不对称。报告里的 URL 先去掉 query（防 code / token 泄漏），判据函数再归一一次 path，双保险。
- **本期边界**：只读诊断止于"能不能发"；上传与发布始终留给人工。

视频号离线合规包（2026-12-14 落地，`moonpub channels-package`）——对应收编顺序第 5 步里 `PackageOnly` 的"已有 mp4 → 发布"前半段：

- **规格来源（2026-12-14 复核，不引用 2020–2022 旧数字）**：时长手机端 3s–60min / 电脑端 3s–8h、单文件 ≤2GB、宽高比 0.33–3.0（建议 16:9 / 9:16）、建议 1080p 以上；不支持 GIF 与 HDR；H.265 在 Chrome 发不出去（用 H.264 或 Safari / iPhone）。这些数字来自官方帮助中心 + 微信开放社区"社区技术运营专员-channels"2023-05-18 回复，集中为 `src/channels_package.rs` 常量；**平台规则会漂，每季度复核**。
- **纯函数判据**：`check_specs(&VideoProbe)` 对照规格返回 (blocking, warning)，无 I/O、可单测可变异；`probe_video` 调 ffprobe 读真实规格属真机层，单测不假装覆盖。 Warning 与 blocking 分开：H.265 / 低分辨率只是提醒（换设备或转码即可），GIF / HDR / 超时长 / 超大小才是硬拒。
- **文案导流红线**：同 `xhs_package` 规则家族的子串扫描，命中联系方式 / 二维码 / 外链 / 其他平台名 / 私信诱导即 hard block；隐私与动作类词永不豁免，语境类词可 `--allow-terms` 仅对本包豁免并留痕。依据《微信视频号运营规范》4.3 /《视频号常见违规内容概览》13.2、13.3。
- **包形态**：`compliance.json`（`publish_action: "manual"`、`overall_passed`、probe 实测值、blocking / warning、源指纹）+ `README.md`（人工上传 SOP + 规格依据日期）+ 原样视频副本 + `copy.txt`。退出码 0 只代表"包已就绪"，绝不宣称已发布，与 `Execution::PackageReady`（`published()` 恒 false）语义一致。
- **未做（下一步问题）**：自动出封面图（像素尺寸官方未公布、安全区为社区推算，留给人工）、图文动态、文章 → 视频（第二期）。封面发布后 180 天内只能改一次，复核必须在发布前，属人类守判断。

## 六、收编顺序（每步单独可验证，任何一步停下系统都可用）

1. **立回执契约**（已完成 2026-12-14，形状与草案有两处出入）：`Execution` / `PublishReceipt` / `Skipped` 进 `src/receipt.rs`。⚠ **`Risk` 不在这一步搬**——它已在 `src/bili/mod.rs` 用着，而 `invariants.toml` id=48 的三条守卫符号钉在 `src/bili/mod.rs::` 路径上；抬它得连 `PublishCapability` 一起做，即本节步骤 2。⚠ 草案说「先只让 xhs 的 `PublishReceipt` 别名过去」也做不到：xhs 那张是「一篇笔记」粒度（`note` / `screenshot` / `url_after: String`），中立类型是「一次平台发布动作」粒度，做类型别名必然改 xhs 的 JSON。实际做法是 `xhs::PublishReceipt::neutral()` 做**转换**，并把原本散在三处的裸 `published` 判断（台账入账、`report.passed`/`mode`、终端状态行）改成只认 `Execution::Published`。验证：全量 nextest 绿；「字节级不变」不再靠人眼看，由 `src/xhs.rs::xhs_receipt_wire_shape_is_never_renamed_by_the_contract` 钉住完整 JSON 字面量（登记于 `invariants.toml` id=57）。
2. **收编 bili**：`bili submit` 实现 `PublishCapability`，`preview` 复用现有 `render_plan`，`execute` 复用现有 `submit`。验证：红线测试 + 变异测试守住"预演不发请求""写通道不重试"；Google/bili 账号不触达。
3. **收编 xhs、微信**：逐个迁，每迁一个跑全量门禁。xhs 的 `skipped` 映射到共享 `Skipped`，微信草稿类 `published` 语义明确为"草稿已建、非已发布"。
4. **加 YouTube = 纯新增**：新建 `src/youtube/`（与 `bili`/`wechat`/`xhs` 平级），实现 trait + 注册 `capabilities`，不改任何现有平台代码。这一步是架构是否成立的判据——如果加它还要改 bili 或工作流层，说明前面切错了。
5. **后续平台按可达性分批**：官方 API 自助可达的先接（X 需先定付费预算、快手需企业主体），`PackageOnly` 的后接（抖音需先确认主体能否申请代发能力，视频号按浏览器自动化对待）。每批仍以"不改其他平台代码"为验收线。

**第二步的变现方式**：`bili` 的"预演与执行分离""写通道不重试"目前靠注释与 review 守；提升为 trait 后，这两个约束变成类型签名 + 工作流层控制流，并登记进 `invariants.toml` 用守卫测试卡住。这正是项目一贯的做法——红线不写在提示词里，写进能被变异测试打到的代码。

## 七、红线对照与新增登记

现有红线继续有效，尤其这几条直接约束本方案：

- `src/bili/` 与 `wechat` / `xhs` 平级、互不相认（模块职责与分层节）：本方案不改，新增 `youtube` 同样平级、零横向 import。
- `bili submit` 默认预演、`--execute` 才真发：提升为 `PublishCapability::preview/execute` 两方法，不变弱。
- 写通道一个重试都不许：`execute` 不得内含重试，靠测试守。
- `media_meta` 是 LEAVES，自己不许依赖业务模块：基础层保持。
- 对外规模数字必须是门禁（`capabilities` 的 command 数、docs 的 N+ commands）：新增命令时同步 `src/help.rs`、`docs/AGENT_PROTOCOL.md` 与四份 README/COMMANDS，`documented_command_count_lower_bound_matches_registry` 会卡。

需要**新增登记**的红线（实现时逐条落 `invariants.toml`，写好守卫与变异验证）：

1. `PublishCapability::preview` 不得发起网络请求。
2. `execute` 只能在 `risk.mutates()` 且显式 `--execute` 下被工作流层调用；`reachability == PackageOnly` 时即便有 `--execute` 也不许调平台写接口。
3. `PublishReceipt::published()` 只能由平台返回的真实状态置位，不得由"接口没报错"推断；`PackageReady` 恒返回 false。
4. `youtube` 适配器不得读取 bili / xhs / 微信的凭据文件（平级隔离的延伸）。

注意：登记只证明"符号在、门禁挂着"，不证明守卫充分；充分性靠守卫自带的可视自测与变异测试，这一点照搬 `check-invariants.sh` 的边界说明。

## 八、风险与开放问题（需要人拍板，不由 Agent 决定）

- **回执字段的粒度**：`detail: String` 会不会退化成新的"各说各话"？倾向于要求它必须是"一句话 + 下一步"，并在测试中禁止平台专有码出现在其中——但这条要不要卡死，请你定。
- **微信草稿的定位**：它是"改了平台状态"还是"只是本地准备"？本方案暂按 `Mutating` + `published=false`（草稿已建、非已发布）处理。若你要把它归为只读准备，回执语义要改。
- **视频生成属于第二期**：本方案只处理"已有 mp4 → 发布"。从文章/字幕生成视频是独立工程，不混进发布架构。
- **平台政策风险**：YouTube 官方 API 是合规路径，但仍需遵守其服务条款、控制自动化频率；小红书的浏览器自动化路线风险由你此前已明确承担，本方案只复用、不重新论证。抖音 / 视频号的自动化同样踩平台红线，且抖音 CLI 代发命令已被服务端下线——接这两个平台前要重新评估"包模式 + 人工上传"是否才是唯一可持续路径。
- **资质与成本前置**：X 已改为按量付费（纯文本约 $0.015/条、带 URL 约 $0.20/条），要不要为发布花这笔钱由你定；快手需企业主体、抖音代发仅批党政机关 / 事业单位。这些都不是技术问题，先确认资格再写代码。
- **可达性的真相来源**：本方案的可达性表标注了查证日期，但它会漂。要不要给 `Reachability` 加一条"定期复核"的提醒机制（比如文档里的复核清单），还是只在接平台时现查，请你定。
- **契约泛化到输入侧**：本次刻意不做。若未来确实要"输入 → 处理 → 输出"全链路统一，应另起一份方案，避免这份文档变成万能设计。

## 九、成功标准（可证伪）

方案落地后应满足，每条都能用现有门禁或新增测试验证：

- 新增平台时，对 `src/bili` / `src/xhs` / `src/wechat.rs` 的 diff 为 0（注册项除外）。
- 所有 mutating 平台返回同一个 `PublishReceipt` 类型，`skipped` 的 `code` 可脚本分支。
- `preview` 不发请求、`execute` 不重试这两条被变异测试抓到过（不是只见过绿）。
- `tests/module_boundaries.rs` 覆盖 `youtube` 且证明它与现有平台零依赖。
- 现有 `render` / `push` / `ship` / `export` / `bili` / `xhs` 命令行为保持兼容。

## 十、与输入侧方案的接缝：反馈闭环

本案的输出 `PublishReceipt` 不是终点，而是输入侧方案 [INPUT_PIPELINE_ARCHITECTURE_ZH.md](INPUT_PIPELINE_ARCHITECTURE_ZH.md) 的输入。完整链路是「素材 → 选题 → 成品 → 发布 → 数据回收 → 反哺选题」，本案覆盖中间三段，输入侧方案覆盖首尾两段。

接缝只约定一个结构与一条不变量：

```rust
/// 发布后回收的真实数据，关联回产生它的那条回执与选题。
/// 定义在输入侧方案，本案只要求 PublishReceipt 能提供它需要的关联键。
pub struct FeedbackRecord {
    pub receipt_url: String,   // = PublishReceipt::url
    pub topic_ref: String,     // 关联输入侧的 TopicCandidate
    pub views: Option<u64>,
    pub engagement: Option<u64>,
    pub recorded_at: String,
}
```

不变量：`PublishReceipt::url` 一旦有值，就必须能作为 `FeedbackRecord::receipt_url` 的关联键——即回执里的链接是稳定的、可回指的，不是每次随机生成的短链。这样「发出去的这条」才能和「当初为什么选它」对上账。

边界：数据回收本身（抓平台数据、算热度）属于输入侧方案，且同样受平台条款约束；本案不实现抓取，只保证回执可被关联。若某天要把回执语义或链接生成规则改掉，必须回过头确认输入侧的 `topic_ref` 关联不被打断——这是两份方案间唯一允许跨界的检查点。
