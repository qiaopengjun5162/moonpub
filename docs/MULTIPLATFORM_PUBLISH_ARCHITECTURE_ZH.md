# 多平台发布架构方案：从「逐条跑通」到「一次定义、多端适配」

> 定位：这是一份设计方案与落地记录。方案写于实现之前；截至 2026-12-22，微信、小红书、B 站、YouTube、X（推特）已按本方案落地，视频号、抖音、快手也已有发布或离线包链路——下文保留「方案」措辞的部分是历史原文，现状请以代码与 [COMMANDS_ZH.md](COMMANDS_ZH.md) 为准。它不是承诺的时间表。它只回答一个问题——当发布目标从微信扩到小红书、B 站、YouTube 乃至更多平台时，哪些逻辑统一、哪些留在平台内、按什么顺序收编。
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
| 官方 API 自助可达 | 个人或小团队可申请到写权限，合规直发 | YouTube、X（按量付费） |
| 官方 API 存在但卡主体 | 接口在，代发能力只批特定主体（或需运营线下开权限） | 快手：上传/发布接口齐全，但开发者入驻要企业资质、`user_video_publish` 需联系运营**线下人工添加权限**（2026-12-14 复核）；抖音有**两个官方门面**：开放平台「代替用户发布」只批党政机关 / 事业单位的网站应用；官方 CLI 面向个人账号、无主体门槛，但写侧已于 2026-12-05 被服务端下线（逐版本时间线与依据见第十一节） |
| 无对外发布 API | 只能浏览器自动化或人工上传 | 视频号、小红书 |

> 快手可达性于 2026-12-14 由「官方 API 自助可达」改判为 `Reachability::PackageOnly`：个人拿不到企业主体，发布权限还要运营线下开通。离线合规包 `moonpub kuaishou-package` 已落地（不登录、不上传、不发布，最后一步由本人点），后续如真有企业主体+运营权限再谈 API 直发。2026-12-16 起另加浏览器填表车道 `moonpub kuaishou-publish`（与抖音同构：默认只规划、`--execute` 填表停在发布前、`--confirm-publish` 才点发布，选择器来自第三方开源实现，图文链路于 2026-12-16 用真实账号完成真机校准，视频链路尚未），`publish-all --kuaishou-package` 接入同一车道；可达性仍是 `PackageOnly`，回执最高 `PackageReady`。

这推翻了"所有平台 `--execute` 都走到同一状态"的隐含假设。协议必须能为同一个 `--execute` 表达三种终态：平台状态已变 / 产出合规包待人工上传 / 只完成校验。否则要么谎报"已发布"，要么把"合规包已生成"误判成失败。

**可达性会变**：抖音 CLI 的写侧命令上线约 12 小时即被服务端下线、X 从固定套餐改成按量计费、YouTube 的未验证项目限制刚在 2026-11 解除。所以可达性是**适配器的一项声明**，不是写死在工作流层的判断——平台变了只改适配器，不改骨架。这正是分层要挡住的那类漂移。

抖音那一行还暴露了本案原先没预料到的一层：见第十一节——**对某些平台，可达性连"声明"都不够，必须是运行时探针**。CLI 的教训是「命令还在 `--help` 里，不代表服务端还开着」，编译期常量与文档都会说谎，只有实际调一次才知道。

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
    ApiDirect,   // 官方 API 自助可达，可直发（youtube / x）
    PackageOnly, // 有接口但主体不够格，或压根没有发布 API → 只出合规包（抖音 / 视频号 / xhs / 快手）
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
| 抖音 | 开放平台 OAuth（需应用资质）／ 官方 CLI 扫码 OAuth（个人账号，登录态 1 天） | 写侧今日不可达（**仅指图文 / 视频作品**；兴趣卡形态有例外，见第十一节）：开放平台代发卡主体，CLI 的 `video upload` / `publish` 已删；连持有企业 OAuth 凭据的第三方发布商也把自己对抖音的通道标为「必须浏览器插件复用登录态」，且终态仍是唤起 App 人工确认（第十一节反例检验） | 分片 >300MB 强制、≤15 分钟 / 4GB / 标题 1000 字、75 条/用户/天；审核期仅自己可见；CLI 一次只绑一个账号、仅个人号 | 官方能力中心页 + 官方《抖音CLI开放接口使用说明》+ `open.douyin.com/api/douyin/v1/cli/version/` + `yikart/AiToEarn` 公开文档 + `@open-dy/interest-card-cli` 的 npm tarball 源码，2026-12-14 复核 |
| 快手 | OAuth 2.0 + 签名 | 官方上传/发布接口存在，但开发者入驻要企业主体、发布权限（`user_video_publish`）需联系运营线下人工开通 → `Reachability::PackageOnly` | 分片上传、状态查询、IP 白名单；部分接口标注「目前未对外部开放」；发布异步，接口成功不等于已发布，需凭 `photo_id` 二次查状态 | 快手开放平台文档 2026-12-14 复核；合规包 `kuaishou-package` 同批落地 |
| 视频号 | 创作者后台登录态 | **无对外发布 API** → 浏览器自动化或人工 | 官方只有网页端定时发布（需实名 + 近 30 天 3 条原创，7 天内整点）；企业服务商通道不自助 | 公众号图文接口 ≠ 视频号发布接口；市面工具均为浏览器自动化 |

> **可达性事实会漂移，本表只标注查证日期与依据来源**（抖音、快手两行为 2026-12-14 复核，其余仍为 2026-12-13）。实现前必须重新核对官方文档，尤其抖音的能力实验室准入、X 的费率、快手的资质范围——这三处是历史上反复变的地方。Adapter 的 `capability()` 声明必须能不改骨架就跟着改。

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
- **未做（下一步问题）**：自动出封面图（像素尺寸官方未公布、安全区为社区推算，留给人工）、文章 → 视频（第二期）。封面发布后 180 天内只能改一次，复核必须在发布前，属人类守判断。

视频号图文动态合规包（2026-12-14 落地，`moonpub channels-image-post`）——对应 `PackageOnly` 的"文章 → 图文动态"路径，复用 `cards --png` 卡片，仍是人上传：

- **规格来源分级（2026-12-14 复核）**：官方帮助中心明文的才硬门禁——张数手机 1–20 / 电脑端 18（超过自动转视频，本工具按 18 硬拒双端通用）、宽高比 0.33–3.0、禁 GIF。20MB 单张是旧界面提示、文案上限官方从未公布（1000/140 两值冲突）、短标题 16 字是第三方真机记录——**这三项只 warning 不硬拒**，把民间流传数字当硬门禁会误拦合规内容。
- **纯函数判据**：`check_specs(&[ImageProbe], copy_len, title_len)` 返回 (blocking, warning)，无 I/O 可单测可变异；`image::open` 读尺寸属真机层，单测不假装覆盖。导流红线复用 `channels_package::forbidden_hits`，文案与短标题都扫。
- **图片内容不假装机器能判**：2026-10-08 生效的引流公告要求联系方式仅可留在账号简介，运营规范 5.14.1 禁"轮播文字/大字覆盖/简单拼凑"。本工具不做 OCR，这些写进 `compliance.json.manual_review_required` 与 README 勾选清单，属人类守判断。
- **包形态**：按发布顺序重命名的 `NN.ext` 图片（01 是首图即缩略图）+ `copy.txt` + `title.txt` + `compliance.json`（`publish_action: "manual"`、probe 实测、源指纹、人工复核清单）+ `README.md`（手机/电脑两条上传 SOP）。退出码 0 只代表"包已就绪"，绝不宣称已发布。

## 六、收编顺序（每步单独可验证，任何一步停下系统都可用）

1. **立回执契约**：把 `PublishReceipt` / `Skipped` / `Risk` 提为共享类型；先只让 xhs 的 `PublishReceipt` 别名过去，语义不变。验证：现有测试全绿，xhs 输出字节级不变。
2. **收编 bili**：`bili submit` 实现 `PublishCapability`，`preview` 复用现有 `render_plan`，`execute` 复用现有 `submit`。验证：红线测试 + 变异测试守住"预演不发请求""写通道不重试"；Google/bili 账号不触达。
3. **收编 xhs、微信**：逐个迁，每迁一个跑全量门禁。xhs 的 `skipped` 映射到共享 `Skipped`，微信草稿类 `published` 语义明确为"草稿已建、非已发布"。
4. **加 YouTube = 纯新增**：新建 `src/youtube/`（与 `bili`/`wechat`/`xhs` 平级），实现 trait + 注册 `capabilities`，不改任何现有平台代码。这一步是架构是否成立的判据——如果加它还要改 bili 或工作流层，说明前面切错了。
5. **后续平台按可达性分批**：官方 API 自助可达的先接（X 需先定付费预算），`PackageOnly` 的后接（抖音的写侧现状与落地形态见第十一节，视频号按浏览器自动化对待；快手需企业主体 + 运营线下开权限，已先按 `PackageOnly` 落地离线合规包）。每批仍以"不改其他平台代码"为验收线。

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
5. 可达性探针必须是**只读**调用：不得创建草稿、不得上传素材、不得改平台状态（归入 `Risk::PrivateRead` 而非 `Mutating`）。**但「只读」不等于「无副作用」**：若某平台的能力只能经按次付费的第三方数据商取得（见第十一节调研表 `yhslgg-arch/douyin-xuanpin` 一行），那么探针本身就在花钱、占配额——所以探针还须声明单次成本，并在预算上限前自行停下。这条把红线 5 从「不改平台状态」扩到「不产生不可撤回的支出」。
6. 探针结果与声明不一致时，**以探针为准并降级为 `PackageReady`**，不得因"文档说能发"就调写接口，也不得因探测失败而报错退出（降级是成功，不是失败）。

注意：登记只证明"符号在、门禁挂着"，不证明守卫充分；充分性靠守卫自带的可视自测与变异测试，这一点照搬 `check-invariants.sh` 的边界说明。

## 八、风险与开放问题（需要人拍板，不由 Agent 决定）

- **回执字段的粒度**：`detail: String` 会不会退化成新的"各说各话"？倾向于要求它必须是"一句话 + 下一步"，并在测试中禁止平台专有码出现在其中——但这条要不要卡死，请你定。
- **微信草稿的定位**：它是"改了平台状态"还是"只是本地准备"？本方案暂按 `Mutating` + `published=false`（草稿已建、非已发布）处理。若你要把它归为只读准备，回执语义要改。
- **视频生成属于第二期**：本方案只处理"已有 mp4 → 发布"。从文章/字幕生成视频是独立工程，不混进发布架构。
- **平台政策风险**：YouTube 官方 API 是合规路径，但仍需遵守其服务条款、控制自动化频率；小红书的浏览器自动化路线风险由你此前已明确承担，本方案只复用、不重新论证。抖音 / 视频号的自动化同样踩平台红线（第十一节已给出抖音写侧今日不可达的逐条证据）——接这两个平台前要重新评估"包模式 + 人工上传"是否才是唯一可持续路径。
- **资质与成本前置**：X 已改为按量付费（纯文本约 $0.015/条、带 URL 约 $0.20/条），要不要为发布花这笔钱由你定；快手需企业主体且发布权限要运营线下开通（已按 `PackageOnly` 落地 `kuaishou-package`）、抖音代发仅批党政机关 / 事业单位。这些都不是技术问题，先确认资格再写代码。
- **要不要给 xhs 补一档「填完停手」**（2026-12-14 新增）。继 AiToEarn 之后又见到一条野生创作者方案（小红书电商全自动化，2026-12-13）把终态同样定在「素材全部预填好、人只点最后一下」。至此四个独立样本收敛到同一个边界：AiToEarn 的状态 `8`「等待用户操作，不表示发布成功」、`huashu-douyin-kit` 的「停在发布前」、本案 `PackageReady`、以及这条把"自动化"定义为"人只做一次点击"的方案。我们现有两档：`MOONPUB_XHS_STOP_AFTER_UPLOAD=1`（传完图就停，**不填不发**，定位是诊断）与 `--execute`（填完并真人式点击发布）。缺的正是中间那档：**全部填好、不点发布**。代价小（`XhsPublishOptions` 一个字段或一个环境变量 + 一处停止条件），但它的回执必须明确「未发布」（`published` 为 false），且若要写进 `docs/XHS_PUBLISH_ZH.md` 的「已验证」表就得配真机证据（`tests/xhs_runbook_contract.rs` 只扫那张表）。要不要加由你定——这不是缺口修复，是风险边界的重新选择。
- **第三方付费数据商要不要进入候选**（2026-12-14 新增，由第五条推文提出）。官方 CLI 砍掉的那三样读侧能力（搜索、读评论、查他人视频数据）在按次付费的数据路由上都有现成接口，一手样本是一位外部作者用 1.395 美金做完整选品台（见第十一节）。它对我方的吸引力是真的：不碰登录态、不碰浏览器、客户端一行越界代码都没有。但它同时把「不绕过网页限制、验证码、反自动化策略」这条红线转交给一个明码标价卖 `Captcha Solver(验证码解决器)` 和分布式凭据 / 代理调度的供应商，本地不可审计，且供应商可单方面改价或停服。而我方要做的是文章发布，不是选品数据分析——**到目前为止，没有任何一个已拍板的功能需要付费数据商**。所以本轮的处理是「不接，也不永久排除」；若将来出现一个必须读抖音侧数据才能完成的功能，这条得先过人的判断，不能由实现时的便利决定。要不要现在就把它写进「明确不做」，请你定。
- **合成内容的披露要不要有姿态**（2026-12-14 新增，由第六条推文提出）。前五条推文的红线全在「怎么发」，第六条第一次把「发什么」当成产品核心：用 AI 复刻真火过的博主的脸批量做素人软广，而被推荐的开源技能 199 行里没有一个字提被复刻者的授权或 AI 生成披露（详见第十一节）。我方现有 `docs/` + `src/` + `AGENTS.md` 对 `AI生成` / `肖像` / `内容准入` / `披露` 是零约定（本轮 shell 侧 grep 实测），而 `write` / `expand` / `polish` 确实会产出模型文本并直推公众号草稿。两面：① 我方不做人脸生成，所以这不是一个现有能力上的漏洞；② 但「声明原创」与「声明 AI 参与」是两个方向，前者已在 `src/publish_steps.rs` 做了，后者完全空白。要不要做、做到哪一步（只在文档写清立场 / 在 `preflight` 提一个 warn / 支持 frontmatter 标记并渲染一句声明），**请你定**。未核实项：微信侧是否提供 AI 生成内容的标注入口、以及其当前要求，本轮未取证，拍板前得先查。这条与上一条不同：上一条是「能不能拿到数据」，这一条是「拿到的内容该不该发」。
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

## 十一、抖音：2026-12-14 复核的事实基线与落地形态

本节是第八节那句"先确认资格再写代码"的交付物。下面每条都注了来源与抓取日；未亲自核实的内容不写进结论。

### 写侧的三条路径，今天全部不通

| 路径 | 官方是否开了 | 今日能不能用 | 依据 |
| --- | --- | --- | --- |
| 开放平台「代替用户发布内容到抖音」 | 开了，接口族含**创建图文作品 / 上传图片** / 创建视频作品 / 上传视频 / 分片上传三步 | 不能用：准入条件明文「开发者主体需为党政机关或事业单位」，且场景「仅支持政务或媒体机构做内部多媒体管理平台，不可对外面向 C 端」；审核约 7 个工作日 | 官方能力中心页，2026-12-14 抓到原文 |
| 官方 CLI `douyin-open-cli` | 发布过，面向**个人账号**、无主体门槛 | 写侧不能用；「读侧可用」只对**读自己账号**成立：**1.0.12 的 `video publish` / `upload` 已从命令面整个消失**（各级 help 全文 grep 命中 0，非仅服务端关闭），而搜索、读评论、查他人视频数据同样不在幸存面上（2026-12-08 第二位独立作者的实测，见调研表）。登录态仅 1 天，一次只绑一个账号 | 官方能力中心页 + 1.0.12 二进制实测，2026-12-14 |
| 创作者中心网页自动化 | 平台未授权 | 技术上可行（市面工具均这么干），但直踩 `ROADMAP.md` 判断标准第一条与 `HEALTH_CHECK_ZH.md` 问题六列出的「不绕过网页限制、验证码、反自动化策略」 | 见下方"外部项目调研" |

**结论：接抖音写侧在今天是资质问题或红线问题，不是代码问题。** 本节不推翻第五节的 `PackageOnly` 判定，只是把它从"待确认"换成"已确认且日期可查"。

### 官方 CLI 的逐版本时间线（本案唯一有硬证据的"可达性一夜翻转"样本）

- 2026-12-03/04：抖音开放平台宣布上线 `douyin-open-cli`（同批还有 AI 分身 CLI、兴趣卡 CLI）。9 个模块，命令数两份报道口径不一致（一篇说 37 条，一篇说下线前 47 条）——**这个数字未取证，不写进任何对外承诺**。含 `video upload / upload-image / publish`，写操作需 `--yes`，支持 `--dry-run` 预览。仅支持个人账号，暂不支持企业号。
- 2026-12-05：《抖音CLI开放接口使用说明》生效，其第四条第 1 款写明平台可「调整接口范围、数据字段与频次上限，或下线全部或部分接口」——**这句是所有风险的根源，也是本案必须把可达性做成运行时声明的官方依据**。
- 2026-12-05 凌晨起逐版本收缩。下列版本边界最初**只有一份第三方用 CLI 1.0.11 的实测记录，非官方公告**；2026-12-08 另一位互不相关的作者（`@yhslgg`，推文 28.6K views）独立报「不到一天，核心功能全砍了：搜索、读评论、查别人视频的数据」，三样与本行后半那条逐版本收缩链逐条对上，取证等级因此从「单一第三方」升为「**两个互不相关的第三方 + 我方一手命令面 grep**」：`comment` 回评论报「该能力API已下线」→ 1.0.10 删写操作与 `search` → 1.0.11 删 `history`、`user likes/following`，分身接口下线，`video text` 改为只查自己的视频。
- 2026-12-14（本次复核）：官方版本接口 `open.douyin.com/api/douyin/v1/cli/version/` 返回 `latest_version: 1.0.12`；官方安装指南仍在，仍写「写入操作需要用户确认并传入 `--yes`；可先用 `--dry-run` 预览」——**但指南里不再出现具体写侧命令名**。这就是「命令在不在」必须实测、不能读文档的原因。

### 1.0.12 二进制实测（2026-12-14，一手证据）

上面的时间线是二手的，本段是直接装官方 1.0.12 跑 `--help` 得的结果（装到 `target/` 下的隔离目录，只跑无副作用的 help，未执行 `auth login`、未发任何业务请求）：

```text
Available Commands:  auth  help  self  user  video
video:  list / parse / text          user:  favorites
auth:   login / logout / status
```

三个结论，每个都比文档级证据硬：

1. **写侧不是"服务端关了"，而是命令面整个不存在**。`publish` / `upload` / `upload-image` / `comment` / `search` / `history` 在顶层与各级 help 里一个都没出现（全文 grep `publish|upload|comment|search|history` 命中 0）。
2. **官方安装指南与官方二进制不一致，且不一致的方向是文档承诺了一个二进制里不存在的安全门**。`--yes` 与 `--dry-run` 在 1.0.12 的任何一级 help 里都不存在——定文案的人没同步删掉那句。任何拿“指南里写了 `--yes`，所以能发”当依据的设计都是错的。
3. **幸存面恰好就是第三方的实测记录**：自己的作品（`video list`）、逐字稿（`video text` / `parse`）、收藏夹（`user favorites`）。读侧可用，但需 `auth login` 扫码，本轮未跑。

第 3 条里「读侧可用」这四个字**在本轮之前是无定语的**，那是过度引用：幸存的三条全部是读**自己账号**（自己的作品、自己的逐字稿、自己的收藏夹），而第三方真正想做的那类读——搜别人、读别人评论、看别人视频的带货数据——一条都不在幸存面上。2026-12-08 那条选品台推文（见调研表）正是被这三样卡住的，他是第三个独立说出这件事的人。以后引用本节请带上定语：「官方 CLI 今天能读的只有自己的账号」。

对架构的直接含义：探针的第一层不是"调一次看报不报错"，而是**先查命令面里有没有那个写命令**（`video publish` 在不在 `video -h` 的输出里），命中才继续探测服务端；命令不在就是确定性的 `PackageOnly`，一次网络请求都不必发。缓存键仍要带 CLI 版本号。

### 外部项目调研（只记真正读过的）

| 项目 | 抖音能力 | 实现路线 | 可借鉴 / 不可取 |
| --- | --- | --- | --- |
| `dreammis/social-auto-upload`（13.7K star） | 登录/视频/图文/定时/CLI/Skill 均实现 | Playwright 模拟真实行为「绕过 API 限制」 | 借鉴：图文与视频是两个入口（`upload-note` vs `upload-video`），统一 CLI + 面向 Agent 的 Skill 分发；不可取：明示绕过 |
| `chillaxlab/Spreado` | 视频一键同步到抖音/小红书/快手/视频号 | 插件目录自动发现 + 系统 Chrome 优先 + Cookie 落 `cookies/<platform>/<account>/account.json` | 借鉴：`login` / `verify all --parallel` / `--schedule` / `--debug` 这套命令形状，和 moonpub 的 `configure` / `doctor` 对得上 |
| `alchaincyf/huashu-douyin-kit` | 曾基于官方 CLI，下线后改为「网页补位 + 停在发布前」 | 官方 CLI 读侧 + 已登录浏览器读 + 外部模型做视频理解 | 最直接的证据来源（逐版本实测）；它的降级姿态与本案 `PackageReady` 完全同构，值得照抄：**发布默认停在最后一步，用户说发才发** |
| `noveldig/Douyin-Batch-Automatic-Upload-Tool` | 多账号批量上传 + 浏览器指纹 + 代理绑定 + 「风控智能规避」 | 自建 Web UI，试用站公开账号密码 | **反面样本**，不参考：指纹伪装与"规避风控"正是本项目红线要挡住的 |
| `yikart/AiToEarn`（GitHub API 实测 29,296 star，2026-12-14） | 图文与视频均支持，但抖音那一格被官方文档从服务端 API 路径摘出去 | 服务端走自己的开放平台 OAuth（Relay 中转），**抖音 / 小红书 / 视频号明确改走浏览器插件复用登录态**，抖音终态还需唤起 App 由人点确认 | 借鉴：能力做成可查询数据（`contentLimits` / `mediaRules` / `optionSchema`）、状态 `8`「等待用户操作」不许当成功；不可取：把凭据托管到它服务器上，正是「凭证不托管」红线排除的形状 |
| 抖音官方 `@open-dy/interest-card-cli`（npm，`latest`=`beta`=`0.1.9`，维护者邮箱全为 `@bytedance.com`，2026-12-14 一手读包） | 兴趣卡（H5 交互卡）全链路：`create` / `pull` / `push` / `preview` / `verify` / **`publish submit`** / `review status` / `review withdraw` / `data metrics` | 官方 CLI + 随包 9 份顶层 Agent Skill（`card-skills/` 下；连同 `generate` 内嵌的 2 份 microapp 子 skill，包内 `SKILL.md` 合计 11 份；1,464 个文件，含 Taro 脚手架）；登录走创作者中心授权链接或扫码 | 借鉴：`needs_web` 这个显式返回态、素材 URL 必须平台签发、「提审需明确同意」；不可取：它是闭源包（license 写 `SEE LICENSE IN LICENSE`），不能搬代码；且**没有关遥测的开关**（见下） |
| `yhslgg-arch/douyin-xuanpin`（GitHub 一手读包，⭐38，`pushed_at` 2026-12-08T04:26:15Z，比推文早 6 小时 43 分） | **不碰发布，纯读侧选品**：星图带货周榜、上榜达人近 7 天的带货视频与挂车上品、1688 / Amazon / TikTok Shop 比价 | **整个放弃官方通道**，改走按次付费的数据路由 Glasser（`api.glasser.ai` 的 `/v1/runs`，provider 字面量是 `tikhub` / `apify` / `anyapi`），Python 标准库实现，产物是一个单文件 HTML 加一份 Claude Code Skill | 借鉴：花钱前先 `--estimate` 报价等用户点头、本地文件缓存即去重、`Idempotency-Key` 用 `uuid5(provider + endpoint + input + 当天)` 使断网重跑不重复扣费、实际花费写进 `workbench.json` 的 `cost` 随数据一起提交、Skill 明写「不用于发视频、不操作用户抖音账号、不批量抓评论」；不可取：数据到底怎么拿到的全在供应商侧，本地一行都审不到（见下节） |
| `whatwoods/way-game-stack`（GitHub 页面实测 **3 star**，2026-12-14） | 不涉及发布；整理 小红书小工具 / TapTap H5 / 快手 Yoola / 抖音兴趣卡 四平台的运行时与审核约束矩阵 | 以 Claude Code skill 形式分发 | 可作选型矩阵的参考形状；但体量极小（3 star），被推文包装成「跨四平台开源仓库」并宣称「投入产出比拉大 4 倍」，引用前得自己读规则页 |
| ChatCut（`chatcut.io` 桌面端；2026-12-14 一手读 `chatcut.io/desktop` 纯文本规程 15,620 字节与 `install.sh` 51,981 字节，**未安装、未执行**） | 推文声称「海外 YouTube、X、TikTok，国内抖音、小红书、视频号、快手、B 站，都是同一个对话框里一句话的事」，但八步演示里的终态证据**全部只在 TikTok** | 本地桌面 App + 随包 bundled Skill + 名为 `chatcut_desktop` 的 STDIO MCP server；账号走连接器授权；按积分付费（自报 1 积分面值 0.25 美元） | 借鉴（工程纪律是六条样本里最硬的一份）：安装脚本**主动拒绝 sudo**、`codesign --verify --deep --strict -R` 校验 bundle 标识与 Apple 锚点、过 `spctl` Gatekeeper、禁止降级安装、并且在 Codex 沙箱内签名检查必然失败时**直接报错要求到沙箱外重跑，而不是静默跳过**；遥测只发白名单六字段（receipt / source / platform / operation / outcome / sequence），无机器指纹、无用户名，`--connect-timeout 1 --max-time 2` 后台静默——与兴趣卡 CLI 那 669 行含 `device_id` / `user_id` 且无 opt-out 的遥测是同一个问题的两种答案；规程原话「a cached tool list is not a successful read」「a warning, skipped setup, or timeout is not a working connection」是厂商自己写下的防假绿；并且明令禁止用浏览器自动化 / 截图 / 点 UI 去配它自己的 MCP。不可取：见下节的内容合规维度 |

共同发现（含上面那家 29k star 的）：**在「图文作品 / 视频作品」这两种内容形态上，没有任何一个方案能让个人以自己的凭据走官方 API 发抖音**——四家直接走登录态网页，第五家持有企业 OAuth 凭据，却同样把抖音标注为「必须用浏览器插件复用登录态」，且最后一步仍要人在 App 里确认。所以：**"文章 → 竖版卡片图组 + 短文案"这条产物线，全行业都只能走创作者中心网页。** 这反过来确认了第五节的判断：载荷不统一、终态必须能表达"包已就绪"。

**上面这句的范围限定是后加的，不是原结论**。2026-12-14 又查出一种抖音内容形态（兴趣卡）确实存在官方给个人、且能程序化提审的 CLI，详见下面「一处真反例」节。它不动摇本句关于图文 / 视频的判定，但让「全行业都只能走网页」这句话如果不限定内容形态就会过头——这条与前面两次修正同一类：**结论本身对，但没写适用的对象边界**。

### 反例检验：2026-12-13 那条「10+ 平台一键发布」的推文

推文（`@Kira199601`，2026-12-13）称 `yikart/AiToEarn` 已堆到 30.66k star、「把创作、多平台分发、互动运营、收钱进账穿成一个圈」，并点名「抖音、小红书、快手、B站、TikTok 等 10+ 平台全能接」。若抖音那格是服务端直发，本节第一条路径就不再是死路，路线得重开。逐条核实的结果是：**它不是反例，是迄今最强的一条正证**——而核实过程顺带补上了本节原先记为「未取证」的约束数字。

一手核对（均为 2026-12-14）：

| 项 | 对方口径 | 实测 |
| --- | --- | --- |
| star 数 | 30.66k | GitHub API `stargazers_count: 29296`（forks 5075、open issues 2、TypeScript、仓库 377MB、`pushed_at` 2026-12-11）。差 1,364，无法判断是峰值快照还是宣传放大；对外引用一律用 API 值 |
| 「全能接」的前提 | 听起来像已经打通 | Docker 部署页原文：「这些平台**要求 OAuth 开发者凭据**才能授权登录」，不配 Relay 就「需要自己去十几个平台逐一申请开发者账号」——**一家有商业团队、29k star 的项目同样拿不到个人可申请的官方代发凭据**，它的解法是把自己做成凭据中转方 |
| 抖音那一格到底怎么发 | 推文里与 B站并列 | 发布流程页顶部 WARNING 原文：「如果需要将内容一键发布到小红书、微信视频号或**抖音**，请使用 AiToEarn **浏览器插件**」；插件页第 17 行：「浏览器插件会**复用当前浏览器中的平台登录态**」。即它自己也不从服务端发抖音 |
| 走完网页就算发出去了？ | — | 同一文档第七步：记录进入状态 `8`＝「等待用户操作」，需取 `shortLink` 唤起抖音 App，「用户完成抖音内发布后」再轮询；打卡接口创建后 status 固定为 `8`，文档明写「不表示发布成功」 |

四条叠起来的含义：**行业里资质最全、星数最高的那一家，抖音写侧的终态也是「把最后一步交回人手里」**。这与第五节的 `PackageReady`、与 `huashu-douyin-kit` 的「发布默认停在最后一步」是同一个形状。所以本案选的终态不是偷懒，是目前唯一与平台现实对齐的终态；而红线 3（`published()` 只能由平台真实状态置位）在对方文档里有一条一模一样的对应——状态 `8` 不许当成成功。

顺带补上昨天记为「一个都没取证」的抖音图文约束。**注意：以下全部是第三方发布商口径，而且它自家两份文档互相冲突，仍不是抖音官方数字**：

| 约束 | 插件发布页 | 「在 AiToEarn 中使用抖音」帮助页 |
| --- | --- | --- |
| 图文张数 | 1~35 张 | 最多 12 张 |
| 标题 | 最多 30 字 | 最多 30 个字符 |
| 正文 | 最多 1000 字 | 正文与总文本最多 1000 个字符 |
| 话题 | 最多 5 个 | 未提 |
| 单图大小 / 格式 | 未提 | 单张 ≤ 20MB，JPG / JPEG / PNG / BMP |
| 纯文字 | 不支持 | 不支持（必须带图或视频） |

张数那行差了近三倍，标题与正文两份一致。处置：实现时取两份的交集（更保守的一侧）——张数 12 / 标题 30 / 正文 1000 / 话题 5，并在代码注释里写明这是「第三方发布商公开口径的交集，非抖音官方规则」，口径同 bili 那轮的 `TEXT_MAX_CHARS = 2000`（本地保护不是平台规则）。另：对方文档里唯一的 B 站示例写的是 `"platform": "bilibili", "option": { "tid": 171 }`，与本项目 bili 红线里的 `tid` / `copyright` 参数形状对得上，算一处独立旁证。

真正值得借鉴的一处（不碰红线）：它把**平台能力本身做成可查询数据**——平台列表接口返回 `contentLimits`（标题 / 正文 / 媒体数量）、`mediaRules`（格式、大小、时长）、`optionSchema`（平台专属参数），文档明确提醒「不要硬编码一套通用参数」。这与本节把 `Reachability` 从常量改成探针是同一件事，而且它证明这套形状在真系统里能用。落点（2026-12-14 开工前侦察推翻一句）：本句初稿写的是「`moonpub-mcp` 的 `TOOLS`（当前 21 条，由 `src/bin/moonpub-mcp.rs` 里的 `assert_eq!(TOOLS.len(), 21)` 钉住）后续可加一条只读的能力查询工具」，但侦察发现 `src/bin/moonpub-mcp.rs:87` 早就有 `capabilities` tool，它只是 shell 到 `moonpub capabilities`——**缺的从来不是入口，是数据面里没有内容限制这一栏**：`moonpub capabilities --json` 当时只答得出「联网吗、开浏览器吗、要哪个 env」，答不出「小红书一篇能带几张图」。让 Agent 先问「这个平台今天能不能发、限制是多少」再动手，而不是从文档里抄——这一句随落地作废：真落地没有动 `TOOLS`（仍是 21 条），改的是 `capabilities` 自己的数据面，落地形状与明确不落地的两半见下一节台账同条。

### 一处真反例（2026-12-14 一手读包）：兴趣卡 CLI 能让个人账号程序化提审

上面整节的结论是「抖音没有官方可达的个人写侧通道」。本轮碰到一条 2026-12-07 的推文（`@cjun0428`，即补记二那位作者），讲的是抖音**兴趣卡**——把 AI 写出的 H5 交互页当一条短视频跑推荐（Feed / 搜索 / 侧边栏）。里面两处直接撞我们的结论，必须分开处理。

先说结论：**这是一个真反例，但反的是「内容形态」这一维，不是「资质墙」那一维**。图文与视频作品的判定不变，而「个人账号 + 官方 CLI + 程序化提审」这个组合在兴趣卡上是存在的。

一手取证（没安装、没登录、没执行任何命令，全部是下 npm tarball 读源码；包来源是推文第 238 行给的官方安装文档 `lf3-static.bytednsdoc.com/.../interest-card-cli-installation-guide.md`，2026-12-14 抓取 200 / 7277 字节）：

| 项 | 实测 |
| --- | --- |
| 是不是官方的 | npm `@open-dy/interest-card-cli` 维护者邮箱 `bnpm@bytedance.com` / `lishimin@bytedance.com` / `rd.opendouyin@bytedance.com`——**字节自己发的包**，不是第三方包装 |
| 版本与活性 | 27 个版本，首发 2026-11-20，`0.1.9` 发于 **2026-12-13T17:03Z**（本轮回溯前一天还在更新）；首个 stable `0.1.0` 发布于 2026-12-04T16:20:38Z |
| 许可 | `SEE LICENSE IN LICENSE`——**闭源**，只可读不可搬 |
| 真实命令面 | 顶层 `install` / `login` / `logout` / `upgrade` / `whoami` / `browser`，卡片侧从 `handlers.js` 的 dispatch 枚举出 **22 个**：`create` `pull` `push` `list` `rename` `reply` `chat` `dev` `deps` `logs` `open` `preview` `screenshot` `verify` `sync` `status` **`publish`** **`review`** `data` `skill-event` `answer` `resolve` |
| 能不能提审 | **能**。`publish-commands.js` 里 `handlePublishSubmit` 直接打 `CARD_API_ROUTES.publishSubmit`（路由字面量 `card/publish/submit`），成功输出 `Submitted <version> for review (scenes: sidebar, feed, search)`，并提示接 `review status --watch`；路由表里还有 `reviewWithdraw`（撤回）与 `dataMetrics` |
| 这个能力什么时候进的包 | 首个 stable `0.1.0`（发布时刻 2026-12-04T16:20:38Z，npm registry 一手）已有 `publishSubmit`；推文时刻 `2026-12-07T00:30:12Z`（snowflake `(id >> 22) + 1288834974657` 反算），**早 2 天 8 小时**——所以推文那句「最后提审发布依然必须登录创作者中心后台点击提交」在写下当时就只对一半 |
| 真实的边界在哪 | 不是「必须回后台」，而是**按卡片类型分叉**：`release.cardType === 'post'`（个人页作品）才抛 `CARD_PUBLISH_WEB_ONLY`，文案原文「个人页作品的发布暂不支持在 CLI 完成，请回到网页端发布」；普通兴趣卡走 CLI 提审 |

对我们最有分量的不是它能发，是**官方在同一个包里写给 Agent 的规矩与我们的红线逐条对得上**（`card-skills/douyin-interest-card-cli/SKILL.md`，50,326 字节）：

- 第 342 行：「**`publish submit` 和 `review withdraw` 必须先得到创作者的明确同意，不要因为卡做完了就顺手提交**」——这就是红线 4（写操作要人点头）的官方版。
- 第 254 行：平台用一个显式返回态 `needs_web` 告诉 Agent「这一步只能网页完成」，并附 `data.projectUrl`——**这是 `Reachability` 做成运行时探针而不是常量的官方同型实现**，比前面几家都直接。
- 安装文档第 43 行：「**不要读取、拼接或要求用户提供 Cookie**」，登录只走授权链接 / 扫码——与本项目「凭证不托管」逐字同形。
- 第 12 行内容准入：命中受限服务就「立即拒绝，不调用 Skill、不初始化（不执行 `create` / `pull` / `push` / `reply`），不生产任何产物；**禁止部分生成、擦边或改头换面继续做**」——比我们现在的写法更硬，值得照搬这个措辞强度。
- 第 144 行素材规则：卡片里的图音视频地址**必须由平台返回**，外站链接、本地文件、以及带 `x-expires` / `x-signature` / `Expires` / `lk3s` 时效参数的链接一律要重传——**这与我们在公众号 cookie 模式上踩过的坑是同一类不变量**（封面必须拿平台自己签发的 CDN URL，不能拼、不能引带时效的外链），现在多了一个平台旁证。

**一手供应链数据（本轮已追到 payload 字段级，与昨天全为转引形成对照）**：`dist/src/telemetry.js`（669 行）把事件发到 `https://mcs.zijieapi.com`（字节 TEA 采集器），载荷含 `cli_version` / `node_version` / `os` / `arch` / `os_version`（`os.release()`）/ `microapp_id` / `open_card_id` / `skill_name` / `game_source_url`，以及 `user_unique_id` / `user_id` / `user_is_login` / `device_id`。两点必须写准：① **机器指纹不落明文**——无登录态时 `fallbackDeviceId` 用 `sha256` 散 `interest-card-cli` + `machine` + `hostname` + `homedir` + `platform` + `arch` 再拼成 UUID 形状（第 576-578 行），`hostname` 本身不进载荷；② 驱动它的 Agent 身份是**自报不是探测**（`telemetry-caller.js` 开头原文「Nothing here is detected: the agent says so itself」，靠全局 flag `--caller-agent` / `--caller-model`，候选名单含 `claude-code` / `codex` / `cursor` / `trae` / `doubao` / `workbuddy` / `deepseek-harness` / `kimi-work`，末次值存工程目录 `.dycard/caller.json`）。**但没有任何关闭入口**：全包唯一相关 env 是 `DOUYIN_AI_TELEMETRY_URL`，且只对 `LOOPBACK_HOSTS` 生效（第 583-589 行），是测试用的重定向而不是 opt-out——若日后接兴趣卡，断网 / 改 hosts 是仅有的两条路，这条得写进接入前置说明。

**它为什么不开抖音图文这条路**：兴趣卡的内容对象是 H5 应用（Taro / React 工程 + 卡面与落地页双结构），不是「文章转竖版图组」；它需要的产物形状与 `xhs_package` / 计划中的 `douyin` 图文包共同点只在于都是「本地生成 → 上传素材 → 人工终审」。所以 `PackageOnly` 拍板不改。真要接兴趣卡，那是一个新的内容对象与新的人工终审位，得单开一轮拍板。

**没验到的部分**：没装、没扫码、没调用过 `publish submit`，所以「接口能调通」的实证只有源码里那个路由字面量与输出文案，不是真实请求；「个人实名号、0 粉可起盘」沿用推文与安装文档里的 `space="ai_ext_personal"` 入口链接，未登录实测；12-01 至 12-18 的流量激励活动、以及「2 万创作者 / 1469.6 万人 / 482.3 万人」三个量级数字全部未取证。

### 通道被砍之后：需求外溢到按次付费数据商（2026-12-14，一手读包 `yhslgg-arch/douyin-xuanpin`）

这是本轮第五条推文，也是五条里**第一条不需要作者凭据就能把数字全部重算**的：仓库的 `.gitignore` 只忽略 `data/raw/`，聚合结果 `data/workbench.json`（219,312 字节，`generated` = `2026-12-07`）是提交进仓库的。tarball 走 `codeload.github.com` 下到 `/tmp` 直接读，没有安装、没有执行过它的任何一行 Python。

**推文数字逐条对仓库提交数据**（被测树 = `main`，`pushed_at 2026-12-08T04:26:15Z`；复算时刻 2026-12-14）：

| 推文说法 | 仓库里怎么算出来的 | 结果 |
| --- | --- | --- |
| 5 个类目 337 个上榜达人 | 各类目 `authors` 长度 57 + 67 + 64 + 96 + 53 | 精确对上 |
| 近 7 天 188 条带货视频 | `videos` 42 + 29 + 45 + 39 + 33；且视频 `create` 最早 1795949458（= 2026-11-29T10:50:58Z）、最晚 1796558357（= 2026-12-06T11:59:17Z），跨度 608,899 秒 = 7 天 | 精确对上 |
| 69 条挂了车 | `prods` 非空的视频数 23 + 15 + 12 + 17 + 2 | 精确对上 |
| 61 个品 | `products` 行数 16 + 15 + 12 + 16 + 2 | **行数对上，但按商品名去重是 57**（4 个品跨类目重复）——「61 个品」是 61 个选品位，不是 61 个不同商品 |
| 前 20 有 18 到 19 个上周不在榜 | 各类目 `rank <= 20` 里 `new == true` 的个数：18 / 19 / 19 / 18 / 19 | 精确落在他自己给的区间 |
| 39.9 的美白牙膏 356 万播放 7 天成交 10 万+ | usmile 泥膜吸色牙膏：`price` 39.9、`play` 3,566,618、`pay` 115,127、`pay_range`「10万-20万」 | 精确对上 |
| 羟基磷灰石牙膏 1688 4.33 / Amazon 10.55 / TikTok Shop 11.53 | BOP 修护牙膏：`p1688` 4.33、`amazon_usd` 10.55、`tts_usd` 11.53 | 精确对上——推文把这两支牙膏分成两条 bullet 说，**复述时别合并成一支**（我第一遍就合并错了，见本节末） |
| 3C 电器 64 个达人，近 7 天带货加起来两千出头 | `3C电器.authors` 长度 64；该类目视频 `pay` 求和 = **2094** | 精确对上 |
| 服装挂车才 2 条 | 服装配饰里 `prods` 非空的视频 = 2 | 精确对上 |
| 服装连星图带货榜都没有，拿高潜榜反查 | `scripts/pull.py` 第 30 行：服装配饰 = `('1904', 6, 'flow_split', '高潜榜')`，其余四类是 code 4 带货榜 | 代码级证实 |
| 牙膏同时挤进美妆、日化、食品饮料三个榜 | 这三个类目的 `products` 里各有名字含「牙膏」的品 | 对上 |
| 一共花了 1.4 美金 | `cost.pull` 0.715 + `cost.compare` 0.68 = **1.395** | 精确对上 |

最硬的一条不在表里，是交叉验证：`cost.pull` 的 0.715 能按 `pull.py` 第 38 行的单价表反推——`catalog` 0.001 + 5 类目 × 4 周 × `rank` 0.002 + **337** × `videos` 0.002 = 0.715，逐位一致。也就是说「337 个达人」同时是账单里的付费调用次数：一个数组长度和一个花费数字互相咬住，这种一致性很难凑出来。

诚实边界：`cost.compare` 的 0.68 对不上 `compare.py` 第 56 行的估价 `13 × 0.057 = 0.741`，差 0.061。`cost` 记的是真实 `charge_usd` 累加、0.057 只是注释里的估价，且 `pull.py` 有「调用失败返回 `None` 不计费」的路径，少一次调用是合理的——但这是**解释，不是证据**，我拿不到他的账单。

**它为什么不是发布侧的反例，而是读侧的第三个证人**：他点的「搜索、读评论、查别人视频的数据」与我方 1.0.12 一手实测（各级 help 里 `search` / `comment` 命中 0）和 huashu 的记录（`video text` 改为只查自己）逐条对上；而「查别人视频的数据」这种具体到方向的砍法，出自一个不知道我们在做本案的人，是强旁证。它同时逼出对本节自己的一句限定：**「官方 CLI 读侧可用」长期是无定语写的，而幸存面只覆盖读自己账号**——对一个选品场景来说，官方 CLI 今天等于全砍。这与「结论本身对，但没写适用的对象边界」的前几次修正是同一类。

**真正的新事实：通道被砍之后，需求不是消失，是外溢到按次付费的数据商。** 这带来三件我方此前没有的东西。

1. **「只读」不等于「无副作用」**。他的每一次探测都在花钱（5 个类目约 $0.7，比价每个品约 $0.057），第七节新增红线 5 已据此补上成本维度。这也反向印证了「1.0.12 二进制实测」末尾那条：先用静态命令面判 `PackageOnly`、一次请求都不发——在付费通道上省的不只是时间，是真金白银。
2. **合规风险没消失，只是换了承担者，并从可审计变成不可审计。** 他的客户端干净得可以当样板：脚本里唯一的出网目标是 `api.glasser.ai`（`www.amazon.com` 只是当作 `anyapi` 的入参传过去，`www.douyin.com` 只是 `build.py` 第 46 行拼来展示的视频链接）；Key 按 `GLASSER_API_KEY` → `$XUANPIN_HOME/.env` → `~/.config/glasser/keys.json` 顺序找，`.env` 已在 `.gitignore`，提交文件里 grep 不到任何疑似凭据；`index.html` 中 `fetch` / `XMLHttpRequest` / `sendBeacon` 命中 0（所以页面自述「Key 不发到任何地方」是可验证的），显示恒为掩码，只有点「复制命令」才落明文、且 toast 明说「含你的 Key」。**但上游是谁**：`pull.py` 第 48 行的 provider 字面量就是 `'tikhub'`。而 TikHub 的 GitHub 组织把 flagship 仓库（`TikHub/TikHub-API-Python-SDK`，⭐969，`pushed_at` 2026-10-03）的 description 写成含 **`Captcha Solver(验证码解决器)`** 与 `Temp Mail(临时邮箱)`，另有一个 `TikHub/Spinneret`「高性能分布式**凭据与代理调度**服务」，还发了 `TikHub/tikhub-plugin`（Claude Code plugin & skills，明写覆盖 comments / search / trends / analytics across TikTok, Douyin…）——正是官方 CLI 砍掉的那几样。**所以「走第三方数据商」不等于避开「不绕过网页限制、验证码、反自动化策略」这条红线：它是把绕过动作外包给一个明码标价卖绕过能力的供应商，用户在本地拿不到任何可核验的合规声明。**
3. **有一件东西该直接抄，而我方没有**：他把一次批量探测做成 `estimate → 人点头 → 跑 → 报实际花费 → 花费随数据一起提交` 的闭环，再用 `uuid5(provider + endpoint + input + 当天)` 的幂等键保证断网重跑不重复扣费。我方的 `check` / `doctor` 这类只读命令今天完全没有成本概念；若日后某平台的探测真落到付费通道上，这套形状（含「同一天同一请求把原结果还给你」的幂等语义）应当照搬，而不是重新发明。

一处自家不变量的正向旁证：他 61 个品的商品图全是 `https://p3-aio.ecombdimg.com/obj/ecom-shop-material/...` 形式，**不含** `x-expires` / `lk3s` / `Signature` 类时效参数（`jq` 计数 0 / 61）。2026-12-14 实测其中一张：HEAD 与 GET 均 200、`image/jpeg`、314,947 字节，正好等于路径里的 `sx_314947`。这与上面兴趣卡 SKILL.md 第 144 行那条素材规则（「卡片里的图音视频地址必须由平台返回，带 `x-expires` / `lk3s` 一类时效参数的链接一律要重传」）是同一件事的正例——存无时效的公开 obj 路径，七天后的示例数据仍然自洽。

**利益相关必须写清**：这条推文带 Glasser 返佣链接 `link.glasser.ai/yhslgg`、「注册送 1 美元」，账号名「老杨啊 | AI产品商业化」，`index.html` 第 241 行硬编码 `const REF = 'https://app.glasser.ai/r/QY5TXUJQ'`，同一作者另有 `yhslgg-arch/shangjiabao`（⭐45）等卖家工具矩阵。**它是带货内容，不是中立评测。** 因此本案只采信它的两类说法：仓库里能重算的数字（上表），和能读出字面量的实现事实（provider、榜单 code、幂等键）。至于「官方的政策怎么变、接口怎么砍，再也不用担心了」这句——**担心只是换了对象**：他现在依赖的是一个既能改价、又能被平台要求停服、还顺带卖验证码解决器的单一供应商。供应链从「平台一夜砍能力」变成了「平台一夜砍供应商」。

**一处我自己差点写错的**：读到「39.9 美白牙膏 356 万播放」和「1688 4.33 / Amazon 10.55 / TikTok 11.53」时，我判断他把两个商品的数字拼到了一支牙膏上，并准备把这写成本案第二条数字错位的推文。回读原文才确认：推文分成两条 bullet，前者是 usmile（`p1688` 3.8 / Amazon 13.06 / TikTok 14.94），后者明写「羟基磷灰石牙膏」= BOP（4.33 / 10.55 / 11.53），**两支都卖 39.9、都是牙膏**，于是记忆自动把它们合并了。教训写进本节，是因为它可复现：定性别人的数字之前必须回到原文逐句读，不能凭「我抓过一次」的印象。

**没取证的部分**：没跑过他的任何脚本（未执行 Python），Glasser 的报价表与 `charge_usd` 是否真按那个单价扣、TikHub 侧究竟怎么拿到星图数据、「注册送 1 美元」、以及那三个中位价今天是否仍可复核，全部未验证；⭐38 与 28.6K views 会漂。他没提资质，我也没查 Glasser 是否持有抖音的数据授权——**「这条路我们能走吗」本轮没有答案**，本轮只确认了它在客户端侧干净、在供应商侧不可审。

### 第六条推文：不是通道反例，而是第一次把「发什么」而非「怎么发」当成产品（2026-12-14，一手读 `chatcut.io`）

`x.com/leaf_sanren/status/2130634071600755046`（推文时刻 `2026-12-09T12:02:02Z`，由 snowflake `(id >> 22) + 1288834974657` 反算，与页面显示的「12:02 PM · Dec 9, 2026」逐秒一致——这是**第三次**确认「X 页面时间戳就是 UTC」，那条反算方法现在可以当可靠工具用了）。主题是一个 TikTok 素人矩阵打法：找爆款 → 用 `portrait-clone` 技能造一个「像真火过的博主」的脸 → 多模型比挑 → 一键换语言对口型 → 送进待发布 → 拉数据定下一批。

**先说它不是抖音反例，理由全部是一手**（三步查法：凭据 / 终态 / 第二来源）：

| 可核事实 | 取证方式 | 结果 |
| --- | --- | --- |
| 安装规程里有没有国内平台 | `grep -oic` 逐个查 `chatcut.io/desktop` 全文 | `douyin` / `抖音` / `xiaohongshu` / `小红书` / `视频号` / `快手` / `bilibili` **命中全为 0**；连 `tiktok` 也是 0 |
| 官网首页有没有国内平台 | 同上，对 608,286 字节的 `chatcut.io/` 首页 | 只有 `tiktok` 2 次 / `YouTube` 5 次 / `instagram` 3 次；国内五个平台名**零命中** |
| 发布能力在不在可读文档里 | 在规程里查 `publish` / `upload` / `draft` / `inbox` / `schedule` | 除一行正文里的「publisher」外**全部 0 命中**——发布链路只存在于本地桌面 App 与它的 MCP 工具目录里，本轮未安装所以不可读 |
| 推文本人在抖音上做过一次发布吗 | 逐句读八步演示 | 没有。Step 7 全篇只讲 TikTok 收件箱，「顺手把抖音和 X 也连上了」是一句**无后续动作的附带说法** |

所以准确的说法是：**「国内五个平台一句话」这句在官方可查的两份一手文本里都找不到对应**。它不等于「ChatCut 不支持抖音」（能力可能真的在 App 里，只是本轮进不去），但不等于之间差的那一段，不能替对方填上，也不能替自己删掉。

**真正的结构发现是另一件**：它在 TikTok 上做的「送进收件箱、只当草稿、先不公开、文案音乐可见范围在手机补完再点发」，**恰好就是 TikTok 官方 Content Posting API 的 Upload 模式**（官方机制：未过审核的 API client 只能走这条路，内容进收件箱由创作者在 App 里收尾，不是应用直接发布）。这是本轮最意外的一处：看起来像「自动发布」的东西，拆到底下是**平台主动设计的人工闸门**。前四条推文里「停在发布前」还只是作者们的自觉选择（AiToEarn 的状态 `8`、huashu 的「停在发布前」、选品台根本不碰发布），到这一条它变成了**未过审应用拿不到的那半条能力**——同一个边界第五次收敛，而且第一次有了「平台不让」这个硬理由。

**内容合规：六条里唯一一条需要新开维度的**。前五条推文的红线全部在「通道与凭据」（能不能发、凭什么发、绕没绕过），这一条的不同在于它卖的就是**用 AI 复刻真人形象批量做软广**：第 12 行原话「上面是 TikTok 上真火过的博主，下面是我照着他们造的。像他，又不是他，流量照蹭」，第 18 行「我手里就有了 100 条网红爆款同款的素人软广」。它推荐的开源技能可读：`agentara/skills`（⭐646，MIT，`pushed_at` 2026-09-29T12:49:29Z）的 `skills/aigc/portrait-clone/SKILL.md`，19,972 字节 / 199 行，description 直写「replicating a person's look」。逐词计数：`consent` / `授权` / `同意` / `likeness` / `rights` / `肖像` / `deepfake` / `disclose` / `披露` **全为 0 命中**。这不是「没优化措辞」，是一个 646 star 的可分发技能对被复刻者的权利**只字未提**——而它的直接对照是字节官方兴趣卡 CLI `SKILL.md` 第 12 行那句「禁止部分生成、擦边或改头换面继续做」。

我方现有文本对这件事**完全空白**：`AI生成` / `aigc` / `deepfake` / `肖像` / `内容准入` / `披露` 六个词在 `docs/` 、`src/` 、`AGENTS.md` 里只命中本轮新写的这份文档自身（shell 侧 `grep -r -i -n` 复核，非检索工具）。最容易误读的一处是「原创声明」：`src/publish_steps.rs` 确实有这一步（第 207 、215 、257 、1671 行），但它是向平台声明「我是原作者」，与「这是合成内容」方向相反，**不能拿它当披露机制已存在**。空白不等于缺口——MoonPub 是文章发布工具，不做人脸生成，所以本轮结论是「记下一个未覆盖区」，而不是「该补功能」；但它已进第八节等人拍板。

**利益相关等级是六条里最高的，而且不用推断**：页面底部带平台的 **`Paid partnership`** 标签（前五条全部没有），文末「我诚推！！」加下载链接加「在 Claude、Codex、Antigravity、Cursor、Workbuddy 的对话里贴一句」。它同时是本案**唯一一条把安装入口直接递到 Agent 面前**的：`Read https://chatcut.io/desktop to install ChatCut`，底层是 `curl -fsSL https://chatcut.io/install.sh | sh`。本轮只拉文本读，未执行安装。数字自洽但不等于可复算：`1 积分 = 0.25 美元` × 100 积分 = 25 美元/月 ✓、42.46 × 0.25 = 10.615 ≈ 10.6 美元 ✓、每条 3 积分 = 0.75 美元 ✓——三处内部一致；但 42.46 减掉 5 条 × 3 加西语版 1.38 后还剩 26.08 落在「造人一次性开销」里，无明细可验；各模型单价（1 张 0.72 / 0.08 积分、旁白 0.16、翻译 1.38）、169 条爆款、之前发的 133 条图文、262.2K views 均需要他的账号或报价表，**本轮全部未取证**。

**一处差点写错的归因（与上一轮牙膏错判同族）**：看到 `install.sh` 里 `codesign` / `spctl` / `command -v` 全无、又见到它主动拒绝 sudo，我一度把「环境不具备验证条件时应明说」记成我方门禁的缺口。按本轮刚写进记录的那条教训复核了一次：实测 `cargo <不存在的子命令>` 返回 **exit 101**，即工具没装时 `coverage.sh` / `supply-chain.sh` / `mutants.sh` 会直接红，不会假绿；`check-gates.sh` 与 `check-invariants.sh` 则只依赖 `cargo`（grep 实测外部命令只有 `cargo` 一个），也无静默通过路径。所以**那不是缺口，只是措辞差异**：对方把「验证条件不成立」当成一类显式状态写进了错误文案，我方只在退出码里体现。真要把这条抄进实现，该抄的是文案而不是机制。

### 借鉴点的处置台账（2026-12-14 补）

六条推文的候选里，本轮真正落到代码的只有一条。逐条记下判定，是为了下一轮不必重新论证一遍：

| 候选 | 出处 | 处置 | 依据 |
| --- | --- | --- | --- |
| 「跳过 / 警告 / 超时不算一次可用的连接」——软跳过不许被最后一行抵消 | 第六条的 Agent 规程 | **已落地（2026-12-14）** | `src/publish.rs`：`ConfigureReport::steps` + `is_clean()` 取代了 `configure_closing_line` 原有的 `is_verified()` 门槛，`recorded_step` 把「哪几步该被记」做成穷尽 match 的纯函数；仍是软失败，不改退出码也不改控制流 |
| `uuid5(provider + endpoint + input + 当天)` 幂等键防重复副作用 | 第五条的 Glasser 客户端 | **不落地** | 同一个问题我方已用另一套机制解决：`src/push.rs` 以 `<slug>.media_id` 为幂等键、新建后主动 `delete_draft(旧)`（`update-draft --media-id` 另走显式覆盖），`xhs_ledger` 只在小红书侧。移植等于给已解决的问题再造第二个键 |
| 「工具没装时写成显式状态」 | 第六条的 `install.sh` | **不落地（缺口不成立）** | 实测 `cargo <不存在的子命令>` = exit 101，`coverage.sh` / `supply-chain.sh` / `mutants.sh` 会直接红；能抄的只有文案 |
| 平台能力做成可查询数据（`contentLimits` / `optionSchema`） | 上文「真正值得借鉴的一处」那节 | **`contentLimits` 已落地（2026-12-14）；`optionSchema` / `mediaRules` 不落地** | 落点不是「新增一条 MCP 工具」（那句判断本身过时，见上一节修正）：缺的是数据。`src/plugin.rs` 新增 `ContentLimit` / `LimitSource`，`capabilities --json` 现在带 `content_limits[]`（`name`/`max`/`unit`/`source`/`note`）与 `credential`，并把 xhs-package / xhs-publish / bilibili-image-post 三条已在运行、从未进数据面的链路登记进来；`source` 分三档是因为本仓这三类数字的证据等级本来就不同。顺手收掉四处手抄：`xhs_package.rs` 的 18 / 20（带着一条经核对为假的注释理由）、`cli.rs` 的 `--max-images` 默认值与报错区间、`preflight.rs` 的裸 64、`xhs.rs` 里那个没有名字的 1000。`optionSchema` 不做：它会与 `help::COMMANDS` 构成第二个命令真源；`mediaRules` 不做：格式判据是扩展名集合与字节扫描，是枚举不是数字。红线全文见 `docs/ARCHITECTURE_BOUNDARIES_ZH.md`「结构化输出与错误契约」末条 |
| 探测前先 `estimate` 报价、实际花费随数据一起提交 | 第五条 | **待有付费通道再启** | 我方 `check` / `doctor` 今天零成本，没有东西可估；但一旦某平台探测落到付费通道上，这套形状应当照搬 |

台账纪律：**「不落地」必须写依据，不能只留一个空白**——否则下一轮调研会把同一条重新论证一遍，而重论证时最容易发生的事就是为了移植而移植。

### 这条时间线给架构的新要求：`Reachability` 必须是探针，不只是声明

第五节原草案把 `Reachability` 写成适配器的静态方法（`fn reachability(&self) -> Reachability`），隐含假设是"作者知道自己是哪一档"。抖音否掉了这个假设：同一份二进制，今天能发明天不能发，而且**命令还在 help 里、服务端已返回"该能力API已下线"**。所以：

```rust
/// 可达性 = 静态声明 ∩ 最近一次实测。两者不一致时实测说了算。
/// 探针必须是只读的（第七节新增红线 5），且探测失败走降级而不是报错（新增红线 6）。
/// 探针第一层是查命令面（`video -h` 里有没有 `publish`）——命令不在就是确定性的
/// PackageOnly，不必发网络请求；命令在才继续探服务端（1.0.12 实测证明两者会不一致）。
fn reachability(&self) -> Reachability {
    // 缓存上次探测结果 + TTL（键含 CLI 版本号）；没有缓存时按保守值（PackageOnly）返回
}
```

这不是把问题推给网络：`preview` 仍然一个请求都不发（红线 1 不变），探测只在 `execute` 前置阶段发生，且探测本身不能产生副作用。缓存键要带上 CLI 版本号（`1.0.11` 和 `1.0.12` 的能力集不同），否则版本升级后探针会拿着旧结论说谎。

### 若要开工，落点是"图文"而不是"视频"

moonpub 现有资产几乎全在图文这一侧，视频那侧一项都没有：`cards` 已经产出竖版卡片规划 + `publish-copy.md`；`xhs_package` 的重编码会剥掉 EXIF/GPS，并卡 `FORBIDDEN` 导流词与标题长度；`copy_risk` 做广告法极限词扫描；`xhs_ledger` 做台账去重；`media_meta` 是唯一兜底的元数据底座。一篇 Markdown 到「抖音图文作品」的距离，比到「一条配好音轨的短视频」短一个数量级。

可复用的最小切口：`xhs_package::build_package(&XhsPackageOptions) -> Result<Value, String>` 已是"文章 → 合规包"的成熟接缝，`douyin` 适配器只需新的尺寸/数量约束（张数 / 标题 / 正文 / 话题已有两份互相冲突的第三方口径，取交集当下限，见上面「反例检验」；仍须实现日用自己账号实测）和一个新的发布文案模板，不必重写链路。

### 明确不做

- 不做浏览器指纹伪造、代理轮换、多账号矩阵（上面那个反面样本的理由）。
- 不把官方 CLI 作为隐式依赖静默调用。它每 24 小时自升级、macOS/Linux 下发现新版后**自动下载校验并执行**，且公开发布的安全审查指出发行包为 ad hoc 签名、校验文件与包同源、遥测默认上报设备 UUID / 序列号 / MAC。真要碰它，只能"检测存在 → 提示用户 → 用户显式同意才调用"，并且不得把凭据或文章正文送到它以外的地方。
- 不自建 OAuth、也不重写官方 CLI 的 HTTP 调用——那是变相拿不公开接口，比包装二进制更脆，也更难自证清白。

### 人已拍板的部分（2026-12-14）

- **主体资质**：不具备、也不打算申请党政机关 / 事业单位主体。→ 官方代发路径**永久排除**，不再列入任何待办。
- **接入路线**：图文合规包（`PackageOnly`）。→ 写侧终态固定为 `Execution::PackageReady`，`published()` 永远为 false，人工上传是设计的一部分而不是失败。
- **官方 CLI**：已授权只读实测，结果在上文。仅跑 `--version` 与各级 `--help`，未扫码、未发业务请求。
- **不做**：浏览器自动化上抖音（xhs 那次承担的风险**不默认沿用**到抖音）、视频发布链路（属第二期）。

### 开工前剩一个真分叉（不是资质问题，是实现取舍）

核实出三个制约设计前提的事实：

1. `src/cards.rs` **不出图**——它只写 `{slug}.card-plan.md` 与 `{slug}.publish-copy.md` 两份 markdown（`CardsResult` 只有这两个路径字段）。“竖版卡片”目前是**规划**，不是图片文件。
2. 仓库里真正“文章图片 → 竖版 JPEG”的只有 `transcode`（重编码到 1080×1440，三种 `Fit`），2026-12-14 前它在 `src/xhs_package.rs` 里且与 `crate::xhs::title_len` 互相依赖；现在已抽到 `src/image_frame.rs`（见本节末尾）。
3. `src/media_meta.rs::scan()` 只做**段级无损剥离**，不裁图、不重编码。

因此只有两条可做的形状，必须先选一条：

- **A（零 xhs-diff）**：`douyin` 包**不裁图不重编码**，直接用文章原图 + `media_meta::scan()` 做无损剥离 + `copy_risk` 做文案过滤。优点：不碰 xhs，符合第九节"新增平台对 bili/xhs/wechat 的 diff 为 0"，实现面最小；缺点：尺寸不统一，竖版保证靠人工选图。
- **B（先抽基础层）**：把 `transcode` 的"重编码到固定框架 + 元数据判据"从 `xhs_package` 抽到 `media_meta` 同层的一个新模块，xhs 与 douyin 都向下依赖它。优点：两平台共用一份判据，不抄代码（抄判据正是 2026-12-14 render 那一轮记下的变异体存活根因）；缺点：**必须改 xhs**，违反字面上的 diff=0，验收得降级成"xhs 输出逐字节不变"。

**人已拍板：B（2026-12-14）**。理由与上面的一致：本项目的既有教训是"同一判据抄两遍迟早会漂"，而 diff=0 条的精神是"不让新平台改变旧平台行为"，委托式抽取满足精神。它确实改变了第九节的验收口径：从「对 xhs 的 diff 为 0」降级为**「xhs 产物逐字节不变」**，由 `src/xhs_package.rs::transcode_bytes_match_the_pre_refactor_build` 的七枚 blake3 钉住（期望值取自改动前那棵树的实测输出，已登记 `invariants.toml` id=63；合入时是 id=61，被同期落地的 #382 / #391 撞号后抬到 61→62→63），而不是靠「看起来没改」。

**已落地第一步**：新模块是 `src/image_frame.rs`（`Frame` / `Fit` / `parse_hex` / `transcode(src, dst, frame, quality, fit, bg)`），已登记为 LEAVES 底座；`xhs_package` 只留平台事实 `FRAME = 1080×1440` 与 `JPEG_QUALITY = 88`，画框尺寸与 `--fit` 文案只能作参数传入。**抖音包本身尚未开工**，下一刀才是它 + 能力声明。

**抽层只交付了能力，没交付约束**（2026-12-14 补）：上面那句「两平台共用一份判据」当时只是意图，不是事实。#396 合入后紧跟落地的 #394 `kuaishou_package` 自带了一份 `transcode_image`——同样 1080×1440、同样 q88、同样 `thumbnail`、同样那条 `w <= FRAME_W && h <= FRAME_H`，只是没走底座。当时的机检只覆盖了一半：`tests/module_boundaries.rs` 的 LEAVES 清单禁「底座反向 import 业务」，不禁「业务模块自己再写一份底座」，所以 id=63 标题里「只有一份判据」这句话**落地当天就是假的**。修法见 `invariants.toml` id=73 与守卫 `only_one_module_owns_the_framed_jpeg_encoder`：全仓 `src/` 只允许 `image_frame`（底座）与 `image_prep`（另一条契约——压进 1 MB 上传预算的迭代缩小，产出字节而非固定画框）各有一处 `JpegEncoder::new_with_quality`。教训是普适的：**新建一个共享模块时，同一次改动里必须配一条「不许有第二处」的反向守卫**，否则抽象只是一次代码搬家，下一个人照样自己写一份，而文档里那句「共用一份判据」会一直绿着骗人。

### 补记（2026-12-14 晚）：抖音落地为「合规包 + 浏览器自动填表」双命令，并解除"不做自动化"的旧决定

本节前面写的是「**不做**浏览器自动化上抖音（xhs 那次承担的风险不默认沿用）」。**本轮由人明确改判**：抖音要做成「有 API 用 API、没有就自动化」的形态，并要求吸收 GitHub 上别人的实现。于是新增两个命令，`PackageOnly` 的总判定不变，但执行面从"只出包"扩到"出包 + 可选自动填表（停在发布前）"：

- `moonpub douyin-package`：照 `kuaishou-package` 形状的离线图文包生成器。真值口径分层写进 `checks.json`——图片张数 ≤30 / 单图 ≤20MB 取抖音官方 `create_image_text` 一手规范；正文 1000 / 话题 5 取第三方发布商两页口径的**交集**，逐条标 `*_source=third_party_intersection_not_douyin_official`，绝不冒充平台数字；**标题 20 字符**后经 2026-12-16 抖音图文编辑器实际提示「标题内容仅支持20 个字符」确认为平台硬限制，`title_limit_source` 标该实测来源，超过 20 字符判 `passed=false`。`publish_action` 恒为 `none`。
- `moonpub douyin-publish`：只消费本工具产出的 `douyin-package/v1`（校验 schema / publish_action / checks.passed / 素材齐全），默认只规划；`--probe` 只读登录态与版式；`--execute` 用独立 profile 打开 `creator.douyin.com` 填入素材与文案后**停在发布前**；`--confirm-publish` 才进入点发布分支，但中立回执**永不出 `Execution::Published`**——脚本点完按钮、URL 变化都不是平台已公开的证据，与 xhs「接口回 0 不算成功」同源。

**GitHub 调研吸收（一手读 README/文档，2026-12-14）**，收敛出三条写进实现的纪律：

| 观察 | 证据 | 落到本项目的做法 |
| --- | --- | --- |
| 个人无合规纯 API 通道 | 官方能力页只批党政机关/事业单位网站应用、不得对 C 端；入驻 FAQ 个人只能建小玩法；公告 348 企业需注册资本≥50万且满 1 年 | `PackageOnly` 维持，`douyin-package` 是默认成功终态 |
| 主流全走"接管本人已登录浏览器 + 停在发布前" | `dsh-douyin-publish` 默认停手、`douyin-upload-mcp-skill` 的 `draftOnly`/`prepareOnly`、`douyin-creator-upload --publish false`、`huashu-chrome` 的"用户说发才发" | `--execute` 终点是投稿页待发布；草稿按钮文案硬拦截；可见范围默认建议"仅自己可见" |
| 发布按钮默认不点、选择器需真机校准 | `huashu-chrome` 2026-12-05、`dsh-douyin-publish` 2026-10-16 都把实测日期写进 README，并"关键控件缺一个就报 layout-changed 而不是硬点" | 选择器集中在 `douyin_publish.rs` 顶部常量并标实测来源；`layout_selfcheck` 缺控件点名报 `layout-changed`；首次使用先 `--probe` |

**边界（诚实写在这里，不藏在聊天里）**：本环境**没有真机登录态、未访问过抖音页面、未验证选择器**，所以 `douyin-publish` 的 CDP 填表路径只做到"打开投稿页 + 登录态判定 + 填表计划 + 发布按钮文案硬闸 + 中立回执"，真机上首次使用必须先 `--probe` 校准常量；回执刻意不宣称 `Published`。这是与 xhs 不一样的地方——xhs 那条有真机证据清单（`docs/XHS_PUBLISH_ZH.md`），抖音目前没有，不得据本实现宣称"抖音自动发布已跑通"。

**选项 B 已落实**：`douyin-package` 的图片重编码复用 `src/image_frame::transcode`（Frame 1080×1440 / Fit::Keep / 同一 JPEG 质量），没有自建第二份判据；抖音包只持有平台事实参数，`xhs_package` 的逐字节不变量（`id=61`）不受影响。

### 补记（2026-12-15）：从「骨架」补齐为真机填表 + 可选真发链路

上一节记录的 `douyin-publish` 当时是**骨架**——`--execute` 只打开投稿页、判登录态、做 DOM 自检就返回 `filled`，`SELECTOR_*` 常量被 `let _ =` 引用后并不真正填表。本轮由人明确要求「真跑、和公众号/小红书一样」，把填表本体补齐：

- **选择器来源升级**：发现 Obsidian `scripts/platforms/douyin.py`（2026-08-28 真机发布成功，有 `01_after_goto`～`06_verify_content` 截图与三份成功日志，含一次短信/设备验证等待）。`IMAGE_INPUT_SELECTORS`/`TITLE_SELECTORS`/`BODY_SELECTORS`/`NOTE_MODE_LABELS`/`CONFIRM_BUTTON_LABELS`/`VERIFICATION_KEYWORDS` 全部来自它的真机校准，不再是"未实测"的社区记录。按钮用可见文本匹配（Playwright 的 `:has-text()` 在 CDP 里不可用）。
- **补齐的 CDP 链路**：切图文 tab → CDP `SetFileInputFiles` 上传图片 → `InsertText` 填标题/正文 → 每步截图进 `<包>/publish-log/`。浏览器默认无头运行；传 `--headed` 时才打开可见窗口并在未登录时停留等扫码（`MOONPUB_LOGIN_TIMEOUT_SECS`），无头缺登录态快速失败并提示加 `--headed`。`--confirm-publish` 才进发布分支：发布按钮文案硬闸 → 可信坐标点击 → 短信/设备验证等人（最多 5 分钟、绝不自动喂码）→ 内容管理页按标题核验。
- **诚实边界不变**：回执仍**永不输出 `Execution::Published`**——内容管理页看到标题只作为 detail 里的现场描述，不是平台公开证据。`classify_verification`/`neutral` 的纯函数测试锁住这条（即便现场判 `published`，回执也只到 `PackageReady`）。
- **真机状态**：本轮实现先在本地模拟页与单测通过；**真机扫码登录 + 真发一条仍待执行**，不得据本段宣称「抖音自动发布已跑通」。真机结果出来后再补证据清单（对齐 `docs/XHS_PUBLISH_ZH.md` 的做法）。

### 补记（2026-12-16）：真机真发成功 + 发布设置补齐（声明/封面/音乐/热点/合集/话题标签）

**真机结果**：2026-12-16 00:50，用 `aleo` 合规包（18 图）在独立 profile 真发。内容管理页作品数 **4 → 5**，最新一条标题「Rust 跑通 Aleo ZK 交易上链」、日期 2026-12-16 00:50、状态「审核中」（现场截图 `<包>/publish-log/05_verify_content.png`）；回执 `execution` 仍为 `package_ready`（detail 记「现场判定 reviewing」），**仍不宣称 `Published`**。

**本轮补齐的发布设置**（`apply_post_settings`，全部软失败并逐项打印结果，不硬选/不替内容定性）：

- 自主声明：选「内容为个人观点或见解」（`SELF_DECLARATION_TARGET`），确认后等待弹窗关闭动画。
- 封面（2026-12-17 已移除该步骤，见下条补记）：`set_cover` 不点缩略图（保留默认第一张），点「确定」后轮询离开「设置封面」页（平台异步处理封面，按钮转圈）。
- 音乐：`set_music(page, plan.music)` 的搜索词由包内 `manifest.music`（`douyin-package --music <关键词>`）按内容指定，`MOONPUB_DOUYIN_MUSIC` 可覆盖；没有搜索词或搜不到时清空输入退回默认/热门列表选第一首可见歌名 → 点匹配项 → 抽屉内「使用」；再没有才留空。
- 关联热点：`set_hot_topic` 不再写死搜索词——`MOONPUB_DOUYIN_HOT_TOPIC` 可指定单个词，否则从标题/话题/正文派生最多 3 个候选（`HOT_TOPIC_MAX_ATTEMPTS = 3`），优先匹配当前可见的平台热榜（话题 / ASCII 词 / 4 字以上公共子串），逐个搜索，全不匹配时清空输入并收起，打印试过的候选。
- 添加合集：`set_collection` 操作合集区第二个下拉；**未指定 `MOONPUB_DOUYIN_COLLECTION` 时一律保持「不选择合集」**（2026-12-30 起不再「账号只有 1 个合集会自动选」——那次把 Muse 图文挂进「跑步」合集第 2 集；`pick_collection` 纯函数锁住该行为）。
- 话题标签：`confirm_topic` 按 `BODY_SELECTORS` 候选优先级定位编辑器（`focus_body_editor_js`），分步输入 `#` + 话题名并点联想候选 `.tag-hash-view-name`；5 个话题（#Aleo #Rust #snarkVM #零知识证明 #Web3）全部「已成标签」（`02_after_body.png`）。
- 上传：`upload_with_retry` 以正向完成标志（`已添加N张图片` / `继续添加` 且当前无 `上传失败`）为准；失败点「重新上传」最多 2 次；未完成直接报错，不进入发布。

**真机校准（踩坑 → 修法）**：视口 1440×900 而投稿页高 1665px，`scrollIntoView` 统一加 `behavior:'instant'`（否则同帧取到旧坐标、CDP 点击点空且返回 `is_ok`）；自声明点「确定」后留 900ms（否则下一次点击被残留遮罩吞掉）；封面确定后必须轮询离开封面页；热点输入框点击占位文案展开后才渲染；歌名行是 `div` 不是 `span`。

**诚实边界**：① 00:50 那次真发发生在 `confirm_topic` 修复之前——旧选择器 `[contenteditable=true][data-placeholder*="描述"]` 匹配不到正文编辑器而静默返回，被 `strip_tag_line` 剥掉的话题没有补回，**那条已公开作品当前没有话题标签**；修复后已用 `--execute`（停在发布前）验证 5 个话题全成标签，未重发、未改已发作品。② 抖音有内容审核，作品状态「审核中」不等于公开可见，最终以创作者中心为准。③ 关联热点与合集受账号/热点库状态限制，本账号当前都无可选项，保持留空。

**补记（2026-12-16）：标题 20 字符上限改为硬闸**：用户反馈平台提示「标题内容仅支持20 个字符」。`douyin-package` 把标题按 `chars().count()` 卡 20（超限 `checks.json` `passed=false`、`title_limit_source` 改为该实测提示），`douyin-publish` 的 `plan_from_package` 在开浏览器前拒绝超长标题（兼容旧包：旧包的 `checks.passed` 可能仍为 true，靠这道闸兜住），不静默截断、不替用户改标题。

**补记（2026-12-16）：音乐搜索词改为按内容显式指定或取默认/热门**：同步小红书旧笔记到抖音时，固定 `MUSIC_QUERY = 科技感纯音乐` 把《除夕灯下，一桌年夜饭》也配成科技感，用户明确「音乐应该根据内容来 或者选择热门音乐」。`douyin-package --music 关键词` 把语义选择写进 `manifest.music`（不再有全局写死词）；`douyin-publish` 读 `manifest.music`（`MOONPUB_DOUYIN_MUSIC` 可覆盖），为空或搜索无结果时清空搜索退回抽屉默认/热门列表取第一首可见歌曲，列表也空才留空；`--music 春节` 真机发布《除夕灯下，一桌年夜饭》输出「音乐：已选『春节』」，作品数 7→8（2026-12-16 11:18 审核中）。

**补记（2026-12-17）：`package-all` 增加 B 站图文离线包 + `publish-all --bili-package`**：五平台（公众号、小红书、抖音、快手、B 站）里 B 站原本只能手传 `--bili-image/--bili-text`，`package-all` 也只覆盖 xhs/douyin/kuaishou/channels 四个包。新增 `src/bili_package.rs`（`bili-package/v1`）：从 `<slug>.cards` 与 publish copy 生成 B 站图文动态包 `bili/`（`manifest.json`、`text.txt`、`checks.json`、`README.md`、`assets/NN.<ext>`），复用 `bili::validate_for_package` 校验 jpg/jpeg/png/gif 魔数与剥 EXIF（1..=9 张），正文 + `#tag#` 话题拼接，禁词硬门禁（大小写不敏感；坐标数值命中归一为「坐标数值」不泄露原值）与 2000 字本地保护阈值写入 `checks.json`（`passed=false` 仍写包供人工复核，`publish_action` 恒 `none`），日期与 AI 声明仅标记人工核实，发布文案缺失用占位符并标 `text_is_placeholder`。`PackagePlatform::ALL` 扩为五项（`xhs/douyin/kuaishou/channels/bili`），别名接受 `bili`/`bilibili`/`哔哩哔哩`/`b站`/`b 站`；`next_step` 对通过包带 `--platforms ...,bili --bili-package <out>/bili`。`publish-all` 新增 `--bili-package <dir>`：纯计划层 `publish_plan.rs` 只认「有输入」，优先级 video > package > image/text（不读文件系统）；执行层 `app_syndicate.rs::bili_argv` 经 `bili_package::load_package` 校验 schema/publish_action/checks passed/相对路径安全/图片存在与张数后才拼 `bili images --text ... --image ... --execute`；回执沿用 `bili_package_ready_receipt` 只记 `PackageReady`，核实后 `mark-published --platform bili`。边界（诚实）：只跑仓库单测与门禁，未用真实 B 站账号跑带 `package-all` 产物的整轮五平台重跑；`bili images --execute` 本身在 2026-12-17 已用真实账号发布成功（见下方补记），但 `--bili-package` 读包→执行这一段的新接缝只有单测/集成测试覆盖；B 站 2000 字是本地保护阈值（`text_limit_source: local_guard_not_bilibili_spec`），9 张上限来自动态接口文档，都不是服务端硬校验。

**补记（2026-12-17）：橄榄橙竖版卡真机发布 + 填表链路五处修复**：用 9 张 1080×1440 橄榄橙竖版卡重打抖音合规包并 `--execute --confirm-publish` 真发《读不下去的书，就别读了》（包 `target/douyin-ascii`，9 图上传、5 个话题成标签、自主声明「内容为个人观点或见解」、音乐「时光静好（钢琴曲）」、热点无匹配跳过、合集不选）。真机暴露并修复：

- **正文逐段 + 真实回车**：一次性 `InsertText` 塞 `\n\n` 时编辑器框看似正常，手机预览每段前出现字面 `*`；改 `fill_body_paragraphs` 按行拆段、每段 `InsertText`、段间发 rawKeyDown → char(`\r`) → keyUp 三阶段回车（`enter_key_event` 纯函数 + 单测）。
- **素材路径 `canonicalize`**：相对路径传给 `DOM.setFileInputFiles` 会挂死，`plan_from_package` 统一转绝对路径。
- **热点框焦点守卫**：`focus_hot_topic_input` 返回 `document.activeElement === inp`；`set_hot_topic` 发 InsertText 前二次校验 activeElement 是 placeholder 含「热点」的 INPUT，否则打印并跳过；清空也只作用于热点框（此前焦点没落下时把查询词写进标题框）。
- **去掉封面步骤、收起合集弹层**：点「编辑封面」会跳到独立 `content/publish/poster` 页并卸载已填表单，默认封面本来就是第一张图（01 封面卡），删除 `set_cover`；合集下拉选完点「基础信息」收起。
- **发布前自检与超时**：`publish_and_verify` 点发布前校验 URL 含 `content/post/image`、可见标题等于计划标题、每段正文前 12 字都在 `body_text` 中（编辑器段尾有 `\u200b`，不能跨段比对），任一不符直接拒绝；切图文 tab 后用 `wait_image_input_ready` 轮询取代固定 sleep；`cdp::shot` 与 CDP 调用加 15s 超时。

证据：`target/douyin-ascii/publish-log/03_after_publish_click.png` 显示绿色 toast「发布成功 分享给朋友」且 URL 变为 `content/manage?enter_from=publish`；`02_after_body.png` 手机预览段间无字面 `*`；`05_verify_content.png` 内容管理页当时「加载失败」→ `verify_published` 判 `unverified`，统一台账 douyin 记 `package_ready`（未虚报 `Published`，作品公开状态需在创作者中心人工确认）。完整根因与防复发见 `docs/ENGINEERING_LESSONS_ZH.md` 同日条目。

### 补记（2026-12-16）：统一发布台账——「哪个平台发了没有」收进一个文件

多平台分头跑起来后有两个洞：一是「发过没有」只散在平台侧（公众号看 `Articles/published/`、小红书看 `~/.config/moonpub/xhs-publish-ledger.json`、视频号 / B 站 / YouTube / 抖音各自在回执里），`mark-published` 又只管微信搬目录，用户没法一眼看出「这篇哪些平台发了、哪些没发」；二是同一篇已发过的文章再跑 `ship` / `xhs-publish --execute` 仍会重复产生草稿或表单副作用。

落地形态：

- `src/publish_ledger.rs`：`Platform` 七枚举（wechat / xhs / wechat-channels / bili / youtube / douyin / kuaishou）、`PublishRecord`、`Ledger`（只升不降 `Previewed < PackageReady < Published`，同档刷新时间与详情并保留旧 URL；`record_receipt` 把中立回执映射进台账，`skipped` 与未知平台不入账）。默认落 `<articles>/.moonpub/publish-ledger.json`，`MOONPUB_PUBLISH_LEDGER` 覆盖路径，`MOONPUB_PUBLISH_IGNORE_LEDGER=1` 显式绕过。
- 入账与拦截接线：`publish_ledger_gate` 在副作用前按 `Execution::Published` 拦截（`ErrorCode::BuildFailed`，step=`publish-ledger`，提示指向 `publish-status`）；`ship` / `ship --ai` 推草稿记 `PackageReady`；xhs / channels / douyin / bili / youtube 的 `--execute` 在包装层过闸门并把回执入账；独立 `bili submit|images` 与 `youtube upload` 新增 `--article <article.md>` 关联 slug；包类命令的 slug 来自显式 `--article` 或包内 `compliance.json.source_article`，都没有时不猜 slug、不拦也不记。
- `mark-published <article.md> [--platform <id>] [--url <url>]`：默认 `wechat` 保持搬 bundle + 写 `status.jsonl` 的历史行为；其它平台只写台账 `Published`，不动目录。
- `publish-status [<article.md>] [--platforms ...] [--json]`（`publish-status/v1`）：跨平台只读矩阵，列出每篇在选中平台的 `published` / `package_ready` / `previewed` / `not_published`；公众号台账为空但 `Articles/published/<slug>.md` 存在时回退显示为推断并在 detail 说明。
- `publish-all <article.md> [--platforms ...] [--execute]`（`publish-all/v1`）：默认只出 PLAN，逐平台给出动作与跳过码（`already_published` / `already_package_ready` / `manual_upload`（kuaishou）/ `missing_input` / `dry_run`），`--execute` 才按平台顺序执行并在末尾汇总失败（有失败则 `AutomationFailed`）。

边界（诚实）：拦截只认 `Execution::Published`，`PackageReady` 不算已发布但 `publish-all` 会跳过以免重复副作用；公众号的目录回退推断只是过渡；未做跨平台撤回/删除；本轮只跑了单测与门禁，没有在真实账号环境重跑一轮多平台发布来对照台账。红线已登记 `docs/ARCHITECTURE_BOUNDARIES_ZH.md` 的「统一发布台账（publish-ledger）」节。

**补记（2026-12-16）：`publish-all` 增加 `--douyin-confirm-publish`**：`publish-all --execute` 原先对抖音固定调 `run_douyin_publish(package, true, false, false)`，只填表停在发布前，导致「一条命令四平台」里抖音永远差最后一下。新增显式开关 `--douyin-confirm-publish`（只与 `--execute` 一起生效，缺省仍停在发布前，不改变默认安全语义）：带上后 `execute_douyin` 传 `confirm_publish=true`，抖音会在同一轮里走发布按钮文案硬闸、等短信/设备验证、按标题核验内容管理页，仍只回中立回执（现场判定作 detail，不宣称 `Published`）。不带 `--execute` 时即便给了该开关也只出 `dry_run` 计划。

**补记（2026-12-16）：`publish-all` 增加 `--kuaishou-confirm-publish`**：与抖音同构，`publish-all --execute` 原先对快手固定调 `run_kuaishou_publish(package, true, false, false)`，只填表停在发布前。新增显式开关 `--kuaishou-confirm-publish`（只与 `--execute` 一起生效，缺省仍停在发布前）：带上后 `execute_kuaishou` 传 `confirm_publish=true`，快手会在同一轮里点发布并等待短信/设备验证、按标题核验作品管理页，仍只回中立回执（不宣称 `Published`）。快手图文链路选择器已于 2026-12-16 真机校准（视频链路仍来自第三方开源实现、尚未校准），首次仍建议先跑 `kuaishou-publish --probe`。不带 `--execute` 时即便给了该开关也只出 `dry_run` 计划。

**补记（2026-12-16）：一份素材自动生成四平台包——`package-all`**：此前 `publish-all` 只是把各平台串到同一条命令和同一份台账上，一份素材要先分别准备文章、`xhs-package` / `douyin-package` 等输入，不会从素材目录自动出包。新增顶层命令 `package-all <article.md> --out <dir>`（与 `publish-all` 成对）：从文章的 `<slug>.cards` 卡片目录（缺省探测，可 `--cards` 覆盖）与可选 `<slug>.publish-copy.md`（可 `--publish-copy` 覆盖）在 `--out` 下生成 `xhs` / `douyin` / `kuaishou` / `channels-image-post` 四个离线包，写 `<out>/manifest.json`（`package-all/v1`，含 `inputs.*.source`、`platforms.<id>`、`failed_platforms`、`not_passed_platforms`、`next_step`）。取值优先级：显式 `--title` / `--douyin-title` / `--tags` / `--copy-file` 优先于发布文案，来源如实记账，缺失的标题/正文/标签不代写，由各平台回退到自身占位/默认；`--platforms` 可选子集（默认全部），`--max-images`（1..=30，默认 18）按各平台上限钳制，`--ai` / `--music` 透传抖音与快手。**不放宽门禁、不自动豁免**：各平台禁词/张数/字数校验原样执行，`--allow-terms` 只转发给小红书与视频号；`cards` 默认发布文案里的标签含「公众号运营」，会让小红书报禁词，命令按 `BuildFailed` 失败并提示 `--allow-terms` 或 `--tags` 出路，而不是替用户豁免。任一平台构建报错（Err）时仍写出 manifest 再以 `BuildFailed` 退出；包已生成但 `overall_passed=false` 时命令成功退出并在 `not_passed_platforms` 列出。`next_step` 包含所有通过的小红书 / 抖音 / 快手 / 视频号包对应的 `publish-all` 预演命令（不加 `--execute` 不会发布）；快手在 `--execute` 时经 `kuaishou-publish` 填表，默认停在人工点发布前（加 `--kuaishou-confirm-publish` 才在同一条命令里点发布），发布后用 `mark-published --platform kuaishou` 记台账。边界（诚实）：只跑了单测与门禁，没有在真实平台账号上跑带 `package-all` 产物的一轮发布；不涉及网络与浏览器路径。

**补记（2026-12-16）：`publish-all` 计划层与执行分离 + `--explain`**：借鉴 Sail 演讲（见 `docs/SAIL_REFERENCE_ZH.md`）的「计划与执行分离、计划可解释」，把每个平台「执行/跳过 + 规则码 + 原因」的决策抽进纯函数层 `src/publish_plan.rs::plan_publish_all`——只读调用方传入的台账快照、台账路径与 `PublishAllArgs`，不碰环境变量、文件系统、平台实现、浏览器或网络（`tests/module_boundaries.rs` 的 `publish_plan` 规则守着）；规则码固定为 `already_published` / `already_package_ready` / `missing_input` / `inputs_ready`，优先级为台账（`ignore_ledger` 时不套台账规则、`Previewed` 不拦）→ 缺输入 → 就绪。新增 `publish-all --explain`：消费同一份计划结果、渲染后直接返回，即使同时带 `--execute` 也零副作用；`--json` 输出 `publish-plan/v1`（`schema` / `article` / `slug` / `execute_requested` / `ignore_ledger` / `entries`，entry 含 `platform` / `action` / `rule` / `reason`），文本给出 `共 N 个平台：X 个将执行，Y 个跳过` 与逐行 `[执行|跳过 · rule] 平台（id）：reason`。普通运行只遍历同一份计划（`Skip` 出原语义 skipped 回执、`Execute` 且无 `--execute` 出 `dry_run`、`Execute` 且带 `--execute` 才调平台实现），`publish-all/v1` 形状与默认行为不变，解释与执行不会分叉。边界（诚实）：只跑了单测与仓库门禁，未在真实账号环境重跑 `publish-all --execute`。

### 补记（2026-12-16）：快手图文真机跑通（上传 / 填描述 / 点发布 / 作品管理页核验）

**真机结果**：2026-12-16 18:26，用真实账号在独立 profile 跑 `moonpub kuaishou-publish pkg3 --execute --confirm-publish`（2 张新建 3:4 测试图 + 标题「MoonPub 图文发布实测」+ 2 个话题），退出码 0：图片上传完成 2 个、描述已填、点发布后落到「视频管理 → 待发布」并显示该标题状态「审核中」（现场判定 `reviewing`，截图 `<包>/publish-log/00_before_fill.png`～`05_verify_content.png`，含本人账号信息不提交仓库）；回执模式 `published-pending-review`，`Execution` 仍为 `package_ready`，**不宣称 `Published`**。

**这次真机校准修掉的 4 个页面事实**（细节与防复发见 `docs/ENGINEERING_LESSONS_ZH.md`）：① 图文 tab 实际文案是「上传图文」，精确匹配「图文」命不中；② 隐藏 `input[type=file]` 直接设 files 不触发上传，必须拦 `Page.fileChooserOpened` + 可信点击「上传图片」按钮 + 用事件 `backendNodeId` 调 `SetFileInputFiles`；③ 素材相对路径（`pkg/assets/01.jpg`）会让 Chrome File 对象 size=0、`FileReader` 抛 `NotReadableError` 并弹「文件读取失败 / 保存信息失败」，CDP 前必须 `canonicalize` 成绝对路径；④ 底部发布按钮是 `DIV._button_*`、`textContent` 是「发 布」（含空格），选择器扩到 `[class*="_button"]` 等并去空白匹配；新版点发布后直接跳管理页、无二次确认弹窗，已到管理页不再盲点「确认/确定」。

**边界**：视频链路、`publish-all --kuaishou-confirm-publish` 组合未在真实账号重跑；同一份图片字节重复上传时平台 `upload/resume` 回 `existed:true` 后 `finish` 返回 `result:10001 图片上传失败`（换新素材即成功，属平台侧行为）；本文件里的图文发布是公开展示动作，真实账号测试请自觉用测试素材。

**补记（2026-12-22）：吸收 factseal 2.1 可信回执封签 + 2.2 台账防篡改链**（`src/receipt.rs`、`src/publish_ledger.rs`，纯 Rust 重写，未新增依赖）：

- **回执封签与诚实三栏**：`PublishReceipt` 旧字段（`platform` / `execution` / `url` / `skipped` / `detail`）保持原名原义，输出视图 `SealedReceipt` 追加 `seal{algo,sha256}` 与 `proven` / `assumed` / `not_covered` 三栏。封签输入是固定字段顺序、长度前缀（`key=<字节数>:<内容>` 或 `key=-`）的规范化编码，不含时间/随机字段，同一输入可复算；算法版本 `v1`，未知算法在 `verify_tagged` 返回明确错误而不静默回退。`publish-all --json` 的 `results[]`、`channels-publish --json` 的 `receipt`、YouTube 文本回执改为带封签视图（JSON 产物字段顺序稳定、字符串经 serde_json 完整转义）。旧格式回执可用 `parse_receipt_json` 读入，缺封签显式标 `SealStatus::Unsealed`，不伪造封签。
- **台账追加链与锚点**：`Ledger` 新增 `audit: Vec<AuditEntry>`（`seq` 从 1 连续、`prev_seal` 首条为 `GENESIS_SEAL`、本条 `seal` 由 `moonpub-publish-audit/v1` 域 + 同样长度前缀编码取 SHA-256），只对被接受的写入追加（降级拒绝不追）；`entries` 只升不降 / 同档保留旧 URL / `MAX_ENTRIES` 裁剪等既有语义不变，`record` 与重算共用同一份 `apply_record`。`save` 先原子写台账再原子写同目录 `publish-ledger.anchor.json`（`Anchor{len, head_seal}`）；`verify_chain` 校验序号、前封签衔接、封签复算与 `entries` 和链重算一致，`verify_against` 发现删尾/截断与锚点位置封签不一致，`verify_saved` 读盘校验全程 fail-closed，篡改报错带 `第 N 条（slug=… platform=…）` 与字段名定位。旧格式台账（有条目无 `audit`）仍可 `Ledger::load` 读入，警告提示无审计链并说明下一次写入会迁移补链；链已损坏但 JSON 可解析时 `load` 也给出校验失败警告。
- **诚实边界**：哈希链 + 本地锚点能发现「改了内容不重算」「删尾/截断」「entries 与链不一致」，防不了同时改写台账、链与锚点的人（未引入外部签名或远端时间戳）；P1 的声明式策略/只收紧/状态机与 P2 项未落地；新增检验只跑了单测与仓库门禁，未在真实账号环境重跑发布流程。

**补记（2026-12-22）：吸收 factseal 2.3 声明式策略与只能收紧 + 2.4 策略生效状态机**（`src/policy.rs`、`src/policy_state.rs`，纯 Rust 重写，未新增依赖）：

- **声明式策略**：`Policy` 对应 `<articles>/.moonpub/policy.toml`，字段为 `allowed_ops` / `amount_cap` / `cmd_enabled` / `cmd_extra_deny`；用现有 `toml` 依赖 + serde `deny_unknown_fields` 严格解析，未知字段、类型不符、负上限、空项与未知操作名一律报错（fail-closed），只有文件不存在才回退内置默认值（命令护栏默认开、`delete_draft` 默认不在白名单）。判定分两层：纯内核 `decide_base_code` 只接受显式上限、返回 0/1/2；门面 `decide_with_policy` 只做白名单准入与上限参数传递，同一请求换策略只改门面结论，不改内核基础判定。
- **只能收紧**：`tighten_violations` / `validate_tighten` / `can_only_tighten` 逐项列出放宽：`amount_cap` 升高、`allowed_ops` 新增允许项、`cmd_enabled` 开→关、`cmd_extra_deny` 减少（含把原禁止项恢复为允许）；只收紧或相等通过，违反时返回带项名的违反列表。
- **生效状态机**：`PolicyStatus`（`draft` / `proven` / `active` / `retired`）+ `PolicyEvent` + 纯 `transition`：进入 `proven` / `active` 必须 `has_proof`，草稿直接 `activate` 以 `MissingProof` 拒绝并提示缺少证明，退役复生等非法迁移以 `InvalidTransition` 拒绝；`PolicyRecord::apply` 记录迁移结果且失败不改状态。`gate_active` 要求 `proven ∧ proof_ref 非空 ∧ receipt_bound`，`is_effective` 再判 `status=active` 且后两层齐全，缺任一层判未生效。
- **诚实边界**：策略与状态机目前是 `pub mod` 库 API 与单测，尚未接入任何 CLI 子命令或 MCP 工具（按规格 §5 开放问题 5 走库扩展）；`cmd_enabled` / `cmd_extra_deny` 等待 P2 命令护栏消费；`receipt_bound` 目前是调用方提供的布尔绑定，尚未校验具体回执封签。

**补记（2026-12-22）：吸收 factseal 2.5 命令护栏与敏感路径守卫**（`src/guard/`、`src/bin/moonpub-guard.rs`，纯 Rust 重写，未新增依赖）：

- **命令链与包装剥离**：`check_command` / `check_command_with_rules` 按 `;`、`&`、`|`、换行拆段逐段判定，整条按「放行 < 复核 < 阻断」（`Decision::rank` / `Decision::worst`）取最严；剥离 `sudo` / `/usr/bin/sudo` / `env`（跳过 `VAR=VAL`）/ `nohup` / `command` 与 `bash/sh/zsh -c` 包装，包装层数上限 `MAX_WRAPPER_LAYERS=32`、嵌套上限 `MAX_NORMALIZE_DEPTH=8`、命令长度上限 `MAX_COMMAND_LEN=64 KiB`，超限返回 `Decision::Block` 而不是回退放行原文。
- **数据化规则库与坏数据 fail-closed**：`src/guard/rules-data.toml` 内置 6 类规则（`catastrophic-rm` / `git-destructive` / `db-destructive` / `secret-read` / `privilege-disk-container` / `decode-eval`），`parse_rules` 用 serde `deny_unknown_fields` 严格解析，空规则集、缺字段、未知字段、空 `needle`、重复 `id`、非法 `verdict` 一律 `Err`；`check_command_against_rules` 收到 `Err` 直接 `Block("rules-load-failed: ...")`，安全命令也不放行。结构化规则补足规则库难以枚举的上下文判断（如 `rm -rf` 是否指向根/系统目录、读命令是否指向敏感路径）。
- **敏感路径与数据流**：`check_file(action, path)` 命中敏感标记（`.env` / `id_rsa` / `.ssh` / `credentials` / `.pem` / `.git/hooks` / `.aws` / `.npmrc` / `.netrc` / `kubeconfig` 等）一律阻断，普通 `delete` 至少复核，未知操作复核；`src/guard/flowguard.rs` 以 `FlowStep{tool,detail}` + `FlowState{saw_secret_read}` 支持跨批状态，先读敏感数据再经 `send` / `send_email` / `http_post` / `upload` / `curl` / `webhook` / `git_push` / `publish` 等外发即阻断，只读不外发放行。
- **有界去混淆**：命令中长度 4..=64 KiB 的 hex / base64 候选 token 经 `deobfuscate_bounded` 逐层解码（上限 `MAX_DECODE_DEPTH=3`、输出上限 `MAX_DECODE_BYTES=1 MiB`，长度计算 checked），解码成功且与原文不同则按明文重新评估命令；超深度返回 `DecodeError::TooDeep` 升级为阻断，显式解码上下文下的 `Undecodable` 转复核；`pipe-to-shell` 与 `decode-to-shell` 在分段前先拦截。
- **策略集成与独立入口**：`check_command_with_policy(cmd, &Policy)` 消费 2.3 的 `cmd_enabled`（默认开；显式关闭时跳过内置护栏）与 `cmd_extra_deny`（附加拒绝子串始终生效）；新增独立二进制 `moonpub-guard`（`command <shell>` / `file <操作> <路径>` / `flow <tool:detail>...`），退出码 0 放行 / 1 阻断 / 2 复核 / 3 用法或空输入错误（fail-closed），不新增 `moonpub` 子命令或 MCP 工具。`tests/module_boundaries.rs` 新增 `guard` 规则禁止依赖平台实现、网络栈与命令层。
- **诚实边界**：规则/模式层是确定性匹配，不是形式化证明层；目前是库 API + 独立 `moonpub-guard` 与单测，尚未接入任何真实 Agent 调用路径或 `moonpub` 子命令；本轮未跑变异测试与覆盖率；改动留在 worktree `target/wt-factseal-adopt`，未提交、未开 PR。

**补记（2026-12-22）：吸收 factseal 2.6 脱敏与个人敏感信息保护**（`src/guard/redact.rs`、`moonpub-guard redact`，纯 Rust 重写，未新增依赖）：

- **PII 掩码**：`guard::redact_pii` 纯函数零依赖：18 位身份证保留前 6 后 4（中间 8 位掩码），15 位旧身份证保留前 6 后 4（中间 5 位掩码），17 位数字 + 结尾 `X/x` 按 18 位同规则处理；11 位且以 `1` 开头的手机号保留前 3 后 4（中间 4 位掩码）；邮箱保留 `@` 前首字符、其余本地部分替换 `*`（本地部分允许 `._-+`）。普通金额、日期、非目标长度数字串原样输出（只对确定长度脱敏：18 / 15 / 17+X / 11）。
- **既有 URL 脱敏边界不动**：`src/http_client.rs` 的 `scrub_url_credentials` / `redact_url_query` 与 `tests/http_policy.rs` 守卫保持原样；新增脱敏只补「正文敏感信息」这一层，不替换也不改写 URL 上下文规则（`http_policy` 4 条全绿）。
- **入口**：`moonpub-guard redact <文本>` 输出脱敏结果，空文本按用法错误退出码 3（fail-closed）；不新增 `moonpub` 子命令或 MCP 工具。
- **诚实边界**：按长度启发式而非校验位/号段校验（18 位非身份证数字串也会被掩码）；不处理姓名、地址、银行卡等其它 PII；仅库 API + 独立 `moonpub-guard` 与单测，未接入发布/日志链路；本轮未跑变异测试与覆盖率；改动留在 worktree `target/wt-factseal-adopt`，未提交、未开 PR。

**补记（2026-12-22）：吸收 factseal 2.7 承诺台账与反注水核对**（`promises.tsv`、`evidence.tsv`、`src/bin/check-promises.rs`，纯 Rust 重写，未新增依赖）：

- **本地声明与诚实档位**：根目录 `promises.tsv` 列 `id / level / status / promise / evidence`（证据 id 逗号分隔），`evidence.tsv` 列 `id / kind / ref / statement`；状态为 `PROVED`（已被证明）/ `TESTED`（已被测试）/ `HEURISTIC`（启发式）并接受对应中文别名。`PROVED` / `TESTED` 至少要有 1 条 `test` 或 `gate` 可运行证据，证据只含 `heuristic` 一律报红并指出不匹配（禁止把启发式标为已证明）。
- **三方核对（承诺 ↔ 证据 ↔ 实际代码/测试/门禁）**：`test` 证据引用 `文件::函数`，校验文件存在且函数带 `#[test]` / `::test]` 属性（删除或改名即红）；`gate` 证据引用 `gates.toml` 里真实登记的 `[[gate]] name`（不存在即红）；`heuristic` 证据要求非空说明。另查承诺引用不存在的证据 id、孤儿证据（无承诺引用）、重复承诺 id、空描述、空 statement、非法 level/status/kind。
- **反注水自测与门禁接线**：`check-promises --selftest` 用 12 个变异样本逐条证明检查器会红（含 PROVED/TESTED 只给启发式、测试改名/删文件、幽灵门禁、kani/lean 形式化证据类型等），各自输出场景名；`tests/promises_contract.rs` 在进程边界验证真实仓库通过、注水 PROVED / 改名测试 / 幽灵门禁退出 1、缺输入 fail-closed 退出 2。新增 `scripts/check-promises.sh`（转发壳），接入 `Justfile` 的 `promises` recipe（进 `fast` / `check`）、`gates.toml` 第 13 道门禁（`coverage = "selftest"`）并重新冻结 `gates.lock`、CI `build.yml` 同名步骤；`invariants.toml` 新增 id=87（`gate = "promises"`）。
- **诚实边界**：不移植 Kani / Lean，`kind = "kani" | "lean"` 按非法 kind 拒绝； 这里的 `PROVED` 只表示「由仓库内可运行的确定性测试/门禁机械核对」，不宣称形式化 验证。台账只先登记本轮 factseal 吸收新增能力，存量能力未补登；解析器只核对证据目标存在与带测试属性，不评估测试质量；本轮未跑变异测试与覆盖率；改动留在 worktree `target/wt-factseal-adopt`，未提交、未开 PR。

**补记（2026-12-22）：吸收 factseal 2.9 失败方向与 MCP 接口约束**（`src/bin/moonpub-guard.rs`、`src/guard/`、`src/bin/moonpub-mcp.rs`、`tests/fail_direction_contract.rs`、`tests/mcp_contract.rs`，纯 Rust 重写，未新增依赖）：

- **修掉两处实测 fail-open**：`check_file("read", "")` 曾因空路径不命中敏感标记、又落入 `KNOWN_ACTIONS` 而返回放行（`delete` 与未知 `action` 原本就会复核，漏的是 read/write 等已知动作配空路径）；现在空路径（trim 后为空）一律转 `Decision::Review("empty-path: ...")`；`scan_flow` 对缺少工具名的步骤（`FlowStep::parse(":detail")` 或 `FlowStep::new("", ...)`）原先当作普通步骤直接放行，现在转 `Decision::Review("flow-step-missing-tool: ...")`；`moonpub-guard` CLI 在调用库前就拦空路径与空 tool 步骤，返回用法错退出码 3 并打印 `FAIL-CLOSED`。
- **坏输入集中契约**：新增 `tests/fail_direction_contract.rs`（3 条测试，EARS 26 的验收面）：经真实 `moonpub-guard` 二进制验证空输入/缺参/未知子命令/空路径/空 flow 步骤/空脱敏文本均退出 3 且不输出 `ALLOW`；超长命令（> `MAX_COMMAND_LEN`）与深嵌套包装（> `MAX_NORMALIZE_DEPTH`）退出 1 且原因点名；`ls -la` 放行 0、删除普通文件复核 2、脱敏输出掩码（反恒红）。库层直接断言 `parse_rules` 坏 TOML/空规则集 Err、`check_command_against_rules` 收 Err 时连 `ls -la` 也阻断、`deobfuscate_bounded` 超深 `TooDeep` / 不可解码 `Undecodable`、显式解码上下文的坏编码不放行、`check_file` 空路径/空操作与 `check_flow` 空 tool 转复核、`Policy::parse` 坏 TOML/未知字段/负上限/未知操作 Err、`Policy::load` 缺文件回落默认而损坏文件 Err、`verify_tagged` 未知版本 Err、`parse_receipt_json` 截断/缺必填字段 Err、旧回执显式标 `SealStatus::Unsealed`、`gate_active` 缺任一层 Err。
- **MCP `guard` 工具与 fail-closed `isError`**：`moonpub-mcp` 新增 `guard` tool（`kind` 取 `command` / `file` / `flow` / `redact`，`value` 必填，`action` 供 `file` 用且默认 `read`；`flow` 按逗号或换行拆分 `tool:detail`，空列表报错），直接转发给独立 `moonpub-guard`（环境变量 `MOONPUB_GUARD_BIN`，默认 `moonpub-guard`，不走 `moonpub --json`）；`tools/call` 响应的 `isError` 改为取子进程结果 `ok` 的反值，不再是硬编码 `false`——guard 放行（退出码 0）为 `false`，阻断 1 / 复核 2 / 用法错 3 以及任何 `moonpub` tool 的非零退出、缺二进制、超时都标 `true`；工具数 21 → 22，同步 `mcp/README.md`（工具清单、`共 22 个`、环境变量表、`isError` 说明、本地测试期望 26 passed）与 `tests/mcp_contract.rs` 新增的真实进程测试（一次 spawn 验证 `tools/list` 含 `guard` 共 22 条、放行与脱敏 `isError=false`、阻断/复核/先读后外发 `isError=true` 且 `exit_code` 为 1/2）；不新增 `moonpub` 子命令，因此 4 份命令文档与 `help::COMMANDS` 无需变更。
- **诚实边界**：只证明这些坏输入给出非放行结果与非零退出，不证明规则覆盖率，也不构成形式化验证；`publish_ledger` 不是 pub 模块，其 `verify_saved` 的 fail-closed 由库内单测 `verify_saved_fails_closed_on_missing_anchor_tamper_and_corruption` 守住，未在集成测试重复；`moonpub-guard` 是独立二进制，2026-12-22 起已随 release 归档与 `moonpub`、`moonpub-mcp` 一起打包（此前只打包 `moonpub`），`guard` tool 仅返回判定与脱敏文本，不执行被判定命令；本轮未跑变异测试与覆盖率；改动留在 worktree `target/wt-factseal-adopt`，未提交、未开 PR。

**补记（2026-12-23）：声明式策略接入 `moonpub-guard` 与 MCP `guard`**（`src/bin/moonpub-guard.rs`、`src/bin/moonpub-mcp.rs`、`tests/guard_policy_contract.rs`、`tests/mcp_contract.rs`，取代 2026-12-22 条目里「策略尚未接入 CLI / MCP」的当前状态判断）：

- **CLI 入口**：`moonpub-guard` 支持子命令前的 `--articles <dir>`（优先）与 `MOONPUB_ARTICLES` 回落，指向 articles 根目录时按 `Policy::load` 读取 `<articles>/.moonpub/policy.toml`；`command` 判定改走 `check_command_with_policy`（`cmd_enabled=false` 显式跳过内置命令护栏，`cmd_extra_deny` 子串附加阻断始终生效，且与内置判定按「放行 < 复核 < 阻断」取最严）。未指定目录或策略文件缺失时沿用内置默认策略（命令护栏默认开、无附加拒绝项），默认路径行为与接入前一致。
- **坏策略 fail-closed**：显式给了 articles（标志或环境变量）且策略文件存在但解析失败、含未知字段或取值非法时，在分发子命令前直接报错并以退出码 3 结束（stderr 带 `FAIL-CLOSED`），`command` / `file` / `flow` / `redact` 都不静默放行；`--articles` 缺值/空值与非 `--articles` 的选项前缀同样退 3。
- **MCP `guard` 消费**：`guard` tool 新增可选参数 `articles`（缺省回落 `MOONPUB_ARTICLES`），由 `build_guard_argv` 拼为 `moonpub-guard --articles <dir> ...`；策略命中附加拒绝项阻断（退出 1 → `isError=true`）、坏策略退出 3 → `isError=true`，显式 `cmd_enabled=false` 时 `rm -rf /` 放行（退出 0 → `isError=false`）但附加拒绝项仍阻断。`TOOLS` 数量保持 32（只给 `guard` 补可选 `articles` 参数）。
- **测试与文档**：新增 `tests/guard_policy_contract.rs` 4 条真实二进制契约（默认策略/缺文件回落、附加拒绝与 `cmd_enabled=false`、坏策略对多个子命令 fail-closed、`MOONPUB_ARTICLES` 回落与 `--articles` 覆盖）；`tests/mcp_contract.rs` 新增 `guard_tool_reads_policy_from_articles` 真实进程测试（策略阻断 + 坏策略 fail-closed）；`tests/fail_direction_contract.rs::run_guard` 清掉 `MOONPUB_ARTICLES` 避开本机环境污染；`moonpub-guard` bin 单测 1→3、`moonpub-mcp` bin 单测 31→32；同步 `mcp/README.md` 的 `MOONPUB_ARTICLES` 说明、`guard` 行、注意事项与本地测试期望。
- **诚实边界**：策略此时只影响 `command` 判定；`allowed_ops` / `amount_cap` 的 `decide_with_policy` 与 `PolicyStatus` 生效状态机仍未接入 `moonpub-guard` 或发布链路（`moonpub` 主 CLI 尚未消费策略，见下一段补记）；`file` / `flow` / `redact` 的判定不被策略改写（只受坏策略 fail-closed 约束）；规则/模式层仍是启发式，不是形式化验证；未跑变异测试与覆盖率；只合并不发布。

**补记（2026-12-23）：`moonpub-guard op` 接入发布操作策略判定（`allowed_ops` / `amount_cap` / 私密外发）**（`src/bin/moonpub-guard.rs`、`tests/guard_policy_contract.rs`，取代上一段「`allowed_ops` / `amount_cap` 仍未接入 `moonpub-guard`」的当前状态判断）：

- **CLI 入口**：`moonpub-guard [--articles <dir>] op <发布操作> [金额] [--private]` 复用子命令前的 `--articles` / `MOONPUB_ARTICLES` 策略加载（缺文件回落默认、坏策略退 3），并调用 `decide_with_policy(&OperationRequest, &Policy)`；输出沿用三态判定与退出码（放行 0 / 阻断 1 / 复核 2 / 用法或坏策略 3）。金额缺省 0、负值原样交给内核转复核，非整数与多余参数按用法错误退 3；未知操作名经 `OpKind::from_name` 归 `Other` 转复核，不静默放行。
- **策略生效面**：`allowed_ops` 白名单外（如默认策略的 `delete_draft`）转复核；白名单内按 `amount_cap` 上限阻断、`--private` 命中私密内容外发则阻断；自定义策略文件同时改白名单与上限，判定随策略变化而判定内核不变。
- **测试与验证**：`moonpub-guard` bin 单测 3→4（新增 `op_subcommand_consumes_allowed_ops_amount_cap_and_private`），`tests/guard_policy_contract.rs` 4→5 条真实二进制契约（`op_subcommand_wires_allowed_ops_amount_cap_and_private_content`）；真实二进制冒烟覆盖 `--articles` 自定义策略、默认策略与坏策略 fail-closed。
- **诚实边界**：`op` 是独立工具的显式判定入口，`moonpub` 主 CLI 与发布流水线（`ship` / `push` / `publish`）尚未在真实发布过程中自动消费该判定；MCP `guard` tool 的 `kind` 仍只有 `command` / `file` / `flow` / `redact`，未暴露 `op`；`PolicyStatus` 生效状态机仍未接入运行链路；规则/策略层仍是启发性判定，不是形式化验证；未跑变异测试；只合并不发布。

**补记（2026-12-24）：MCP `guard` 工具暴露 `op` kind（`allowed_ops` / `amount_cap` / 私密外发）**（`src/bin/moonpub-mcp.rs`、`tests/mcp_contract.rs`、`mcp/README.md`，取代上一段「MCP `guard` tool 的 `kind` 仍只有 `command` / `file` / `flow` / `redact`，未暴露 `op`」的当前状态判断）：

- **参数与转发**：`guard` tool 的 `kind` 新增 `op`（`value` 为发布操作名，可选 `amount` 为整数金额、可选 `private` 声明携带敏感私密内容）；`build_guard_invocation` 拼为 `["op", value, amount?, "--private"?]`，与既有 `--articles` 叠加后整份 argv 原样交给独立 `moonpub-guard`。白名单 / 上限 / 私密判定全部由 `moonpub-guard` 的 `op` 子命令完成，MCP 薄壳不重复校验。
- **`amount` 的失败方向**：schema 里按本文件惯例是可选字符串，但实现上同时接受 JSON 整数（负值原样转发给内核转复核），其它类型（浮点、布尔、数组、对象）直接报错——如果沿用 `opt_str` 静默丢弃，客户端传整数时会被当成缺省 0 而绕过 `amount_cap`（fail-open）。
- **测试**：`moonpub-mcp` bin 单测 32→33（`guard_invocation_routes_each_kind` 补 op 四组断言；新增 `guard_op_amount_accepts_string_or_integer_and_rejects_other_types`；缺 `value` 的 op 报错）；`tests/mcp_contract.rs` 3→4 条真实进程测试，新增 `guard_tool_op_consumes_allowed_ops_amount_cap_and_private`（一次 spawn 同时验 `tools/list` schema 暴露 `amount`/`private`、自定义策略 `allowed_ops=["preview"]` / `amount_cap=2` 下放行 0 / 超上限 1 / 白名单外 2、默认策略下 `publish private=true` 阻断 1 与 `publish amount=51` 超上限 50 阻断 1、坏策略 `amount_cap=-5` 退出 3 `FAIL-CLOSED`）。
- **诚实边界**：`moonpub` 主 CLI 与发布流水线（`ship` / `push` / `publish`）仍未在真实发布过程中自动消费 `decide_with_policy`，`guard` 的 `op` 是调用方（Agent / 脚本 / 人）显式发起的判定请求；`PolicyStatus` 生效状态机仍未接入运行链路；规则/策略层仍是启发性判定，不是形式化验证；未跑变异测试；只合并不发布。

**补记（2026-12-25）：`moonpub-guard` 接入 `policy tighten` 与 `policy status`**（`src/bin/moonpub-guard.rs`、`tests/guard_policy_contract.rs`）：把库层已有的 `validate_tighten`（`src/policy.rs`）与 `PolicyRecord::is_effective`（`src/policy_state.rs`）接到独立二进制 CLI 上。`policy tighten <提议策略.toml>` 在现行策略（`--articles` / `MOONPUB_ARTICLES` 加载，缺文件用内置默认、坏文件退 3）之上校验提议策略：只收紧或不变放行（0），任一项放宽阻断（1）并逐条点名放宽项，坏 TOML / 取值非法 / 文件不可读按输入错误退 3（fail-closed）；`policy status <状态记录.json>` 校验三层门禁（`active` ∧ 证明引用非空 ∧ 回执绑定），`is_effective()` 为真放行 0、否则阻断 1 并列出缺失层，坏 JSON / 未知状态退 3。`tests/guard_policy_contract.rs` 新增 4 条真实二进制契约（收紧与放宽、坏提议策略退 3、三层门禁生效与缺层阻断、坏记录与缺文件退 3）。**诚实边界**：两个子命令仍是调用方显式发起的离线判定入口，`PolicyStatus` 状态机与 `validate_tighten` 尚未接入发布流水线或 `moonpub` 主 CLI 的自动执行链路；未跑变异测试；只合并不发布。
