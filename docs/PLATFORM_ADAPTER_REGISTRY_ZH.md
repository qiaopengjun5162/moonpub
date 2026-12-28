# 平台适配器注册表与存量定级

> **定位**：[PLATFORM_ADAPTER_CONFORMANCE_ZH.md](PLATFORM_ADAPTER_CONFORMANCE_ZH.md)（南向规范）第二节描述符与第五节分级的存量落地。机器可读描述符在 [platform-adapters.json](platform-adapters.json)，本文是它的人读注册表与审核报告摘要；规格、闸门与真发状态的唯一索引仍是 [PLATFORM_RULES_ZH.md](PLATFORM_RULES_ZH.md)，本文不复制那份台账的细节，只引用结论。
>
> **定级口径（诚实边界）**：下表级别是 2026-12-28 按仓内既有证据（真发记录、闸门接入、台账状态）映射的**暂定级**。`SB-*` 用例集统一 runner 与逐平台真机复测尚未落地，暂定级不是审核通过：复测通过前不得对外宣称「已支持某平台（Lx）」，超过一个发版周期未复测按规范自动降一档。验证不了的字段在描述符里写 `unknown` / `max: null`，不用乐观默认值冒充。

## 一、定级总表（暂定级，2026-12-28）

| id | 平台 | 车道 | 暂定级 | 定级范围 | 主要证据 |
|---|---|---|---|---|---|
| `wechat` | 微信公众号 | api / cdp | L2 | 贴图发表与图文草稿 | 2026-12-17 贴图两篇发表；AI 闸 #690/#700 |
| `xhs` | 小红书 | offline-package / cdp | L2 | 图文笔记 | 2026-12-17 两篇已发，台账 13 条 |
| `douyin` | 抖音 | offline-package / cdp | L2 | 图文包提交（终态待核实） | 2026-12-17 提交后内容管理页审核中 |
| `kuaishou` | 快手 | offline-package / cdp | L2 | 图文包提交（终态待核实） | 2026-12-17 提交后作品管理审核中 |
| `wechat-channels` | 视频号 | offline-package / cdp | L2 | 图文 | 2026-12-18 图文已发布，列表确认 |
| `bili` | B 站 | api / offline-package | L3 | 图文动态 | 2026-12-17 动态公开页核实，台账 published |
| `twitter` | X（推特） | cdp | L0 | 声明与预演 | 选择器为 2026-12 DOM 快照，未真机发布 |
| `youtube` | YouTube | api / cdp | L0 | 声明与预演 | 未真机上传，无 probe 命令 |
| `zola` | Zola 博客 | local-export | L0 | 本地导出声明 | 能力注册表登记，无发布核实记录 |

读表注意：

- L2 的抖音 / 快手只证明「提交路径真机跑通」，审核终态未核实、台账停在 `package_ready`，不是已发布；终态核实并补 `SB-VERIFY` 证据前不升 L3。
- L3 的 B 站只覆盖图文动态一条形态；专栏长文与视频投稿只有实现与闸门、无真发记录，不在定级范围内，描述符 `conformance.scope` 已写明。
- L0 不等于不能用：X 与 YouTube 的预演、闸门、台账都已接，缺的是真机 `probe` 分类报告与真机执行证据，按规范先补 L1 再谈执行定级。
- 没有 L1 的存量适配器：各平台 `--probe` 分散存在但从未按 `SB-PROBE` 形状留真机分类报告，所以要么证据已到 L2/L3，要么停在 L0；补 probe 真机报告是 X / YouTube 升 L1 的唯一缺口。

## 二、描述符落点与校验

- **落点**：`docs/platform-adapters.json`（`schema: platform-adapter-descriptors/v1`，`descriptor_version: 1`），每适配器一条：`id` / `display_name` / `registry_ids` / `lanes` / `content_kinds` / `capabilities`（每项 `supported` + `via` + `evidence`）/ `limits`（每条带 `evidence_tier`）/ `gates`（按执行侧拒绝顺序）/ `auth`（只声明方式）/ `human_confirm_point` / `descriptor_version` / `conformance`（暂定级、范围、证据、已知限制）。
- **id 口径**：以统一发布台账 `src/publish_ledger.rs` 的平台 id 为准（`wechat` / `xhs` / `wechat-channels` / `bili` / `youtube` / `douyin` / `kuaishou` / `twitter`），Zola 不在台账内用导出目标 id。能力注册表 `src/plugin.rs` 的命令族 id（`wechat-draft` / `xiaohongshu-package` / `xiaohongshu-publish` / `bilibili-image-post` / `zola`）写在 `registry_ids` 对应，不另造第三套 id；`ai_declared` 目前只覆盖 `wechat` / `douyin` / `kuaishou` / `xhs` 四个平台，其余平台的 AI 闸走包内标记或 frontmatter，描述符 `gates` 已按实际接入列。
- **不分叉**：`limits` 数字与 PLATFORM_RULES_ZH 总表同源；已被能力注册表 `content_limits` 覆盖的七条（公众号标题/摘要、小红书三项、B 站动态两项）由契约测试与注册表真值对账，改数字只改执行侧常量，再同步两处文档。
- **离线校验（SB-DESC）**：`tests/platform_adapter_descriptor_contract.rs` 在 CI 里校验字段完整、id 唯一且与台账集合一致、车道/证据档位/级别枚举合法、`ai_label` 闸排在 `copy_risk` 之前、L2/L3 必须有真机执行证据、L3 必须有真机回读证据、描述符与本文定级表一致，并带反向自测证明校验本身能红。
- **尚未落地**：北向运行时还不消费这份描述符（`capabilities` 命令仍只覆盖注册表五条），统一 runner、报告生成命令与漂移自动降级仍在规范第七节登记内；描述符先作为可校验的声明存在，不冒充运行时契约。

## 三、逐适配器审核摘要

报告形状按规范第五节压缩：`adapter / verdict（暂定）/ cases 证据映射 / gates_verified / known_limits`。`SB-*` 编号在此只作证据归类，不表示用例已按统一 runner 跑过。

### wechat（微信公众号）— L2 暂定

- cases：`SB-PLAN` 预演与草稿路径真机；`SB-EXEC` 贴图发表两篇（2026-12-17）；`SB-PROBE` 只有 `wechat-health` 实现、无分类报告；`SB-VERIFY` 无自动回读，靠后台人工确认。
- gates_verified：`ai_label`（#690 逐平台闸 + #700 发布路径硬拦截）→ `copy_risk` → 台账去重。
- known_limits：图文版已弃用；贴图不剥 EXIF；摘要/标题为平台档，贴图正文上限 unknown。

### xhs（小红书）— L2 暂定

- cases：`SB-EXEC` 图文两篇已发（发布成功截图）；`SB-PROBE` 有 `--probe` 实现、无分类报告；`SB-VERIFY` 靠截图与台账，无公开页自动回读；`metrics_sync` 有 `xhs-analyze` + `feedback sync-xhs`，未按用例复测。
- gates_verified：`ai_label` → `copy_risk` → `diversion`（长文/Skill）→ 包内硬禁词重扫 → 台账日上限 2/24h。
- known_limits：网页图文无音乐控件；标题上限待核实、正文 1000 为本仓保护阈值；长文与 Skill 车道未真发。

### douyin（抖音）— L2 暂定（终态待核实）

- cases：`SB-EXEC` 图文包提交真机跑通、内容管理页审核中；`SB-VERIFY` 未闭环，台账 `package_ready`。
- gates_verified：`ai_label` → `copy_risk` → `diversion`（文章车道）→ 包内硬禁词重扫 → 台账去重。
- known_limits：文章直发未真发；热点自动匹配改后未复测；正文上限 unknown；封面固定首图。

### kuaishou（快手）— L2 暂定（终态待核实）

- cases：`SB-EXEC` 图文包提交真机跑通、作品管理审核中；`SB-VERIFY` 未闭环，台账 `package_ready`。
- gates_verified：`ai_label` → `copy_risk` → 包内硬禁词重扫 → 台账去重。
- known_limits：描述 500 为实测档，图片 18 与标题 20 待核实；视频流程未真机校准。

### wechat-channels（视频号）— L2 暂定

- cases：`SB-EXEC` 图文自动发表真机跑通（2026-12-18，已发表 toast + 列表确认）；`SB-PROBE` 有 `--probe` / `channels-doctor`、无分类报告；`SB-VERIFY` 靠列表人工确认，无自动回读。
- gates_verified：`ai_label` → `copy_risk` → 包内硬禁词重扫 → 台账去重。
- known_limits：视频车道未真发；默认人工上传，自动发布需校准；官方无写 API。

### bili（B 站）— L3 暂定（仅图文动态）

- cases：`SB-EXEC` 动态 API 直发；`SB-VERIFY` 公开页核实文案与图片、台账 `published`，是存量里唯一回读闭环；`SB-PROBE` 只有 `bili whoami` 会话状态、无分类报告。
- gates_verified：`ai_label`（专栏/离线包）→ `copy_risk` → `diversion`（专栏）→ 台账去重。
- known_limits：专栏与视频投稿未真发不在定级范围；动态图片 9 张待核实、正文 2000 为本仓保护阈值。

### twitter（X）— L0 暂定

- cases：`SB-DESC` / `SB-PLAN` 声明与预演；`SB-PROBE` 有实现但无真机分类报告；`SB-EXEC` 未真机发布。
- gates_verified：`ai_label` → `copy_risk` → 台账去重（均为代码与单测证据）。
- known_limits：规格待核实；无离线包；回读逻辑（tweet id 一致才记 Published）未真机验证。

### youtube（YouTube）— L0 暂定

- cases：`SB-DESC` / `SB-PLAN` 声明与预演；无 `probe` 命令，`SB-PROBE` 缺口明确；`SB-EXEC` 未真机上传。
- gates_verified：`ai_label` → `copy_risk` → 台账去重（均为代码与单测证据）。
- known_limits：CDP 选择器未真机复测；无离线包；默认 private 是草稿等价物、不是平台草稿。

### zola（Zola 博客）— L0 暂定

- cases：`SB-DESC` 声明；本地导出无真机概念，仓内无导出后发布核实记录。
- gates_verified：无（未接合规闸门，描述符 `gates` 为空如实登记）。
- known_limits：内容限额 unknown；不在统一发布台账内；人工 review 后发布博客是唯一确认点。

## 四、升降级与复测清单

按规范第五节降级规则与第六节接入清单，存量适配器下一步只做证据补齐，不改北向：

1. X / YouTube 按 [PLATFORM_PROBE_REPORT_ZH.md](PLATFORM_PROBE_REPORT_ZH.md) 跑真机分类报告（X 已有 `--probe` 缺分类报告；YouTube 需先补只读诊断入口，`youtube status` 单独不构成证据），四条 L1 判据齐了才升 L1 且按车道计；再真机执行一条低风险内容并回读，谈 L2/L3。
2. 抖音 / 快手核实审核终态、补公开页或作品列表回读证据，`SB-VERIFY` 闭环后才谈 L3；终态若被拒或长期无结果，按降级规则回落并在 PLATFORM_RULES_ZH 标注。
3. L2 平台补 `SB-PROBE` 真机分类报告与回读自动化评估；没有回读路径的，级别封顶 L2 并在描述符写明。
4. 每次真机复测更新描述符 `conformance.evidence` 与本文总表、PLATFORM_RULES_ZH 真发状态三处，`assessed_at` 同步；只改一处视为未完成。
5. 平台改版或探测报漂移时先降级再修适配器，级别是证据的函数，不是作者的自评。
