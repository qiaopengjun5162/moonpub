# 规格：vkh 发布前查重闸门（vkh-dedup-gate）

- 状态：第 2 阶段已接线 dry-run（`publish-all` 计划模式 / `--explain`、`wechat-image --dry-run`）；真发布硬拒为第 3 阶段，未接线、未宣称生效
- 日期：2026-12-29
- 关联：项目整合地图第 3 条「vkh 接入巡检与发布」；`docs/SDD_STANDARD_ZH.md`；`docs/sdd/README.md`
- 上游契约来源：`qiaopengjun5162/vkh` README 与 `src/main.rs`、`src/collect.rs`、`src/id.rs`（2026-12-29 只读核查）

## 1. 背景与目标

### 1.1 背景

vkh 是视频知识库 CLI（查重 / 定位 / 归档 / 体检），Obsidian vault 是唯一事实源，
`--json` + 退出码是给程序调用的稳定契约，README 明说给 MoonPub / Hermes 当库调。

MoonPub 已经接了 vkh 的一半：`moonpub intake video <url>`（`src/intake_video.rs`）
在写作前查重、复用逐字稿。缺的是另一半：**发布前**没有查重闸门。
同一来源素材被写成第二篇、或同一视频的笔记重复发布时，只能靠人记。

### 1.2 目标

发布前（dry-run 预演阶段）对素材的来源标识跑一次 vkh 查重，
把「是不是已经处理过 / 发过同源内容」变成可验证的闸门结论，
并写进回执。结论必须能失败：命中精确来源时闸门必须真的拦下，
vkh 不可用时必须明确降级警告，不许静默当作「查过且干净」。

### 1.3 用户与场景

- 小乔本人：发图文 / 文章前确认素材不是旧来源的重复加工。
- Agent（Hermes / Muse）：跑 dry-run 时读闸门 JSON 决定停还是继续，
  不解析人话输出。

## 2. 上游接口事实（核查结论，先纠偏再设计）

以下是对 vkh 仓库的只读核查结果，与直觉假设有三处不同，规格按事实写：

1. **输入是查询串，不是文件。** `vkh check <QUERY> [--json] [--vault <DIR>]`，
   QUERY 可以是 BV 号、视频链接、文章链接或标题关键词。
   vkh 不接受本地文件路径，不做图片 / 视频文件哈希查重。
   因此本闸门查的是「来源标识」，不是「素材文件本身」。
2. **没有相似度分数。** vkh 是确定性匹配，命中即命中，不输出 score。
   匹配顺序（越靠前越可信）：平台 ID（bili / yt / gh）→ 规范化 URL
   （去追踪参数）→ 原样 ID → 标题 / 讲者 / 别名子串。
   相似度口径由 MoonPub 侧按「查询种类」派生，见第 6 节。
3. **`check --json` 实际退出码只有 0 / 1 / 2。** 退出码 3
   （命中但缺文件 / iCloud 未落地）只出现在 `check --check`、`locate`、
   `verify` 路径；普通 `check --json` 命中返回 0，未命中返回 1，
   参数错误返回 2。闸门仍必须处理 3 与其它码，不许假设。

### 2.1 命令与参数

```text
vkh [--vault <DIR>] check <QUERY> [--json] [--list] [--check]
vkh [--vault <DIR>] list [--json]
vkh [--vault <DIR>] locate <QUERY> [--path transcript|notes|attachments] [--json]
vkh [--vault <DIR>] verify [--json]
vkh intake <QUERY> [--json] [--no-fetch]
```

- `--vault` 是全局参数，优先级：`--vault` > 环境变量 `OBSIDIAN_VAULT`
  > 从当前目录向上探测 > iCloud 默认路径。
- ID 归一：BV 号 → `bili:<BV>`，YouTube → `yt:<id>`，
  GitHub → `gh:<owner>/<repo>`，其它链接 → `web:<host/path>`（截断 80 字符）；
  URL 规范化去掉 `utm_*`、`spm_id_from`、`vd_source`、`trackid` 等追踪参数，
  保留有效 query（如 B 站分 P 的 `p=2`）。

### 2.2 `--json` 输出字段

命中时：单条输出一个对象，多条输出数组。字段如下：

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `id` | string | 来源 ID（裸 BV 或 `bili:` / `yt:` / `gh:` / `web:` 前缀） |
| `title` | string | 主标题 |
| `url` | string | 原始来源链接 |
| `url_norm` | string | 规范化链接（去追踪参数） |
| `source_kind` | string | `bili` / `yt` / `gh` / `web` 等 |
| `speaker` | string | 讲者 |
| `date` | string | 归档日期 |
| `kinds` | string[] | 已有成果类型（结构化笔记 / 逐字稿 / 网页剪藏等） |
| `files` | object[] | 成果文件：`kind` / `rel` / `abs` / `exists` / `dataless` |

未命中时（退出码 1）stdout 仍是可解析 JSON：

```json
{"found": false, "query": "<QUERY>", "dataless": ["<相对路径>"], "hint": "..."}
```

`dataless` 非空表示有归档被 iCloud 收走、未纳入扫描，
此时「未命中」不可信，不能当作新来源放行而不提示。

### 2.3 退出码契约

| 码 | 含义 | 闸门处理 |
| --- | --- | --- |
| 0 | 命中 | 按查询种类派生置信度，见第 6 节 |
| 1 | 未命中 / 新来源 | 放行；`dataless` 非空时降为警告 |
| 2 | 参数错误 | 降级警告（调用拼错，不重试、不硬拦发布） |
| 3 | 命中但缺文件 / 未落地 | 警告（来源存在但成果不全，人工确认） |
| 其它 / 无码 | 异常 | 降级警告 |
| 二进制不存在 | 未安装 / PATH 精简 | 降级警告，不硬拦 |

## 3. 范围与非目标

### 3.1 范围（本规格）

- MoonPub 侧查重闸门模块：调用 vkh、解析 JSON、派生置信度、
  给出 `pass` / `warn` / `blocked` / `degraded` 四档结论与回执 JSON。
- 配置：二进制路径、vault 路径、拦截 / 警告阈值、开关。
- dry-run 行为定义与回执字段定义（接线分阶段，见第 9 节）。

### 3.2 非目标

- 不做文件级查重：图片 / 视频哈希、感知哈希不在 vkh 能力内，
  MoonPub 已有 `image_dedup`，不在本规格重复造。
- 不改 vkh 本身：不要求 vkh 新增相似度分数或文件输入。
- 不自动删除 / 合并重复内容：闸门只报告与拦截，处置由人决定。
- 不绕过既有闸门：AI 标识、高危词、平台规则、人工最后确认顺序不变。
- 本阶段不真发布、不改任何平台发布路径的默认行为。

## 4. 功能要求

| 编号 | 需求 | 优先级 |
| --- | --- | --- |
| REQ-1 | 闸门必须以子进程调用 `vkh check <QUERY> --json`，不解析 vault 文件、不刮人话输出 | 必须 |
| REQ-2 | 二进制路径必须可配置：配置项 > 环境变量 `VKH_BIN` > 默认 `vkh`（与 `intake_video` 一致） | 必须 |
| REQ-3 | vault 路径可配置，配置后以 `--vault <DIR>` 透传；未配置不传，沿用 vkh 自己的探测顺序 | 必须 |
| REQ-4 | 查询必须区分种类：来源标识（URL / BV 号等精确标识）与标题关键词，置信度口径不同 | 必须 |
| REQ-5 | 精确标识命中必须拦截（`blocked`），标题子串命中默认只警告（`warn`） | 必须 |
| REQ-6 | vkh 不存在、退出码 2 / 3 / 其它、JSON 解析失败时必须降级为警告结论（`degraded` / `warn`），不硬拦、不静默放行 | 必须 |
| REQ-7 | 未命中但 `dataless` 非空时必须警告：结论不可信，先同步 vault 再查 | 必须 |
| REQ-8 | 闸门结论必须能序列化为回执 JSON，字段见第 7 节；回执不含凭证、不含逐字稿正文 | 必须 |
| REQ-9 | dry-run 必须跑查重并展示结论；`blocked` 在 dry-run 只报告、不产生任何发布副作用 | 必须 |
| REQ-10 | 阈值必须可配置且有默认值与理由（第 6 节）；调阈值不改代码 | 应该 |
| REQ-11 | 闸门可整体关闭；关闭时结论为 `degraded` 并写明原因，不许伪装成 `pass` | 应该 |

## 5. 非功能要求

- 性能：vkh 启动约 2ms、现场扫描 vault；闸门单次调用应当在秒级内返回。
  第 2 阶段接线时必须加超时（建议 10 秒），超时按降级警告处理，
  不许让发布命令无限挂起。
- 安全：查询串只作为单个 argv 参数传递，不拼 shell；
  回执只记录来源 ID / 标题 / 链接与结论，不记录文件绝对路径清单全文
  （`files[].abs` 含本机目录结构，只保留 `rel` 计数或相对路径）。
- 合规：查重结论不替代 AI 标识声明；命中不等于侵权结论，
  只表示「同源素材已处理过」，是否继续发布由人确认。
- 可验证：置信度派生与结论判定必须是纯函数，单测可离线覆盖全部退出码分支，
  不依赖真实 vault 与真实 vkh 二进制。

## 6. 接口与数据

### 6.1 置信度口径与阈值（建议值 + 理由）

vkh 不给分数，MoonPub 按匹配确定性派生：

| 情形 | 置信度 | 默认结论 | 理由 |
| --- | --- | --- | --- |
| 精确标识（URL / BV）命中，退出码 0 | 1.0 | `blocked` | 平台 ID / 规范化 URL 是确定性等价，同一来源无歧义 |
| 标题关键词命中，退出码 0 | 0.6 | `warn` | 子串匹配误报率高：同名不同源、系列视频标题相近都常见 |
| 未命中，退出码 1，`dataless` 为空 | 0.0 | `pass` | vault 已完整扫描，确为新来源 |
| 未命中，退出码 1，`dataless` 非空 | 不可信 | `warn` | 有归档未落地，扫描不完整，未命中结论不可靠 |
| 退出码 3 | 不可信 | `warn` | 来源存在但成果缺失 / 未落地，需人工确认 |
| 退出码 2 / 其它 / 解析失败 / 无二进制 | 未知 | `degraded` | 闸门没查成；降级警告不硬拦，避免工具缺失堵死发布 |

- 拦截阈值默认 `0.9`：只有确定性命中（1.0）能越过，
  标题子串（0.6）永远只警告，除非使用者显式调低阈值。
- 警告阈值默认 `0.5`：标题命中（0.6）越过警告线；
  未命中（0.0）不警告。
- 阈值可配置（`block_threshold` / `warn_threshold`），
  配置后判定仍是纯函数：`confidence >= block` 为 `blocked`，
  `>= warn` 为 `warn`，否则 `pass`；不可信 / 未知情形不走阈值，
  直接 `warn` / `degraded`，调阈值不能把「没查成」调成「查过」。

### 6.2 输入素材（查询从哪来）

第 2 阶段接线时，查询按以下顺序从待发布素材提取，取到即停：

1. frontmatter `source_url`（`intake video` 写入的来源链接）→ 精确标识。
2. frontmatter `external_id`（vkh 来源 ID）→ 精确标识。
3. 正文中的第一个视频 / 文章链接 → 精确标识。
4. 文章标题 → 标题关键词（只警告，不拦截）。

四者皆无时结论为 `degraded`（无可查标识），不许报 `pass`。

### 6.3 调用方式

```text
<VKH_BIN 或配置路径> check <QUERY> --json [--vault <DIR>]
```

- 不使用 shell，argv 直传；stdout 只读 JSON，stderr 只进诊断原因。
- 与 `src/intake_video.rs` 共用 `VKH_BIN` 环境变量口径，
  避免同一台机器两套配置。

### 6.4 dry-run 行为

- dry-run 必须执行查重（只读，无副作用），结论进 dry-run 输出与回执。
- `blocked`：dry-run 明确标红并指名命中的来源 ID / 标题 / 已有成果类型，
  提示复用或换素材；dry-run 本身不发布、不写台账终态。
- `warn` / `degraded`：dry-run 展示警告原文，人工确认点仍在发布前，
  不因警告自动取消。
- 真发布路径（第 3 阶段，未接线）：`blocked` 必须在开浏览器 / 调平台接口之前硬拒，
  与 AI 标识硬拒同级；`warn` / `degraded` 不硬拦，但回执必须留痕。
  第 3 阶段需真机验证（真实发布走通查重 → 发布 → 回执）且须人工确认，
  在此之前停在 dry-run：`publish-all --execute` 不跑查重、回执
  `vkh_dedup` 为 `null`，不宣称闸门已在真发布生效。

## 7. 回执字段

闸门回执 JSON（`schema: vkh-dedup-gate/v1`）：

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `schema` | string | 固定 `vkh-dedup-gate/v1` |
| `status` | string | `pass` / `warn` / `blocked` / `degraded` |
| `query` | string | 实际查询串 |
| `query_kind` | string | `source`（精确标识）/ `title`（标题关键词） |
| `confidence` | number 或 null | 派生置信度；不可信 / 未知时为 null |
| `block_threshold` | number | 本次生效的拦截阈值 |
| `warn_threshold` | number | 本次生效的警告阈值 |
| `vkh_exit_code` | number 或 null | vkh 退出码；未跑成时为 null |
| `matches` | object[] | 命中条目：`id` / `title` / `url` / `url_norm` / `source_kind` / `kinds` |
| `dataless_count` | number | 未落地归档数 |
| `reason` | string | 人可读结论理由 |

回执不含：凭证、逐字稿正文、`files[].abs` 绝对路径。

## 8. 验收标准（可执行）

| 编号 | 对应 REQ | 验收检查 | 证据形式 |
| --- | --- | --- | --- |
| AC-1 | REQ-5 | 精确标识 + 退出码 0 + 单对象 JSON → `blocked`，置信度 1.0 | 单测 |
| AC-2 | REQ-5 | 标题关键词 + 退出码 0 → `warn`，置信度 0.6，不拦截 | 单测 |
| AC-3 | REQ-6 | 未命中 + `dataless` 为空 → `pass`；`dataless` 非空 → `warn` | 单测 |
| AC-4 | REQ-6 | 二进制不存在 → `degraded`，理由指名二进制路径，不硬拦 | 单测 |
| AC-5 | REQ-6 | 退出码 2 / 3 / 其它、JSON 损坏 → `degraded` 或 `warn`，永不 `pass` | 单测 |
| AC-6 | REQ-1 | 多条命中（数组 JSON）全部进 `matches`，结论按同一口径 | 单测 |
| AC-7 | REQ-10 | 调低拦截阈值到 0.5 后标题命中变 `blocked`；阈值进回执 | 单测 |
| AC-8 | REQ-8 | 回执 JSON 含第 7 节全部字段且不含绝对路径 | 单测 |
| AC-9 | REQ-9 | dry-run 输出含闸门结论且无发布副作用 | 单测：`wechat_image` 假 vkh blocked / 无 vkh degraded 回执；`app_syndicate` explain 回执含 `vkh_dedup` |
| AC-10 | REQ-5 | 真发布路径 `blocked` 在平台调用前硬拒 | 第 2 阶段集成测试 |

验收不过不算完成；AC-9 已在第 2 阶段完成（见第 11 节证据），
AC-10 属第 3 阶段，未完成前不得宣称闸门已在真发布生效。

## 9. 任务拆分

| 阶段 | 任务 | 依赖 | 风险 |
| --- | --- | --- | --- |
| 1（已合并 #708） | 本规格 + `src/vkh_dedup.rs` 闸门模块 + 单测 + `lib.rs` 注册 | 无 | 低：纯新增，不改既有行为 |
| 2（本 PR） | dry-run 接线：素材查询提取（6.2）、dry-run 输出与回执（文本 + JSON）、调用超时 10 秒；入口为 `publish-all` 计划模式 / `--explain` 与 `wechat-image --dry-run` | 阶段 1 合并 | 中：碰发布预演路径，需逐平台核对 |
| 3 | 真发布硬拒 + 台账留痕 + 一次真实发布走通查重 → 发布 → 回执 | 阶段 2 + 人工确认 | 高：不可逆动作前闸门，须真机验证 |
| 4 | 巡检侧复用同一闸门结论（整合地图第 3 条后半） | 阶段 2 | 低 |

阶段确认：每阶段合并后向小乔汇报结论与证据，再进入下一阶段；
第 3 阶段涉及真实发布，必须人工确认后执行。

## 10. 风险、回滚、迁移

- 误拦风险：精确标识命中但确需二次发布（如系列续集引用同源）。
  缓解：`blocked` 理由指名命中条目；人工可显式关闭闸门或调阈值，
  关闭动作进回执留痕，不许静默绕过。
- 漏查风险：素材无 `source_url` / `external_id`、标题又改过，
  闸门只能降级或警告。缓解：`intake video` 已写来源字段，
  新素材默认带标识；无标识报 `degraded` 而非 `pass`。
- 上游契约漂移：vkh JSON 字段或退出码变化。
  缓解：解析容忍单对象 / 数组两种形态、未知字段忽略；
  解析失败降级警告并指名，不静默放行。
- 并行任务冲突：moonpub 有并行 PR 与发版 PR #697。
  本 PR 只新增文件 + `lib.rs` 一行注册，不碰发版文件，
  冲突面最小；合并前以最新 main 为准复核。
- 回滚：阶段 1 为纯新增，删除模块与注册行即回滚，无数据迁移。
  阶段 2 / 3 回滚为关闭闸门开关，保留回执历史不删。

## 11. 证据与沉淀

- 规格证据：vkh README 与源码只读核查记录（第 2 节），
  含三处纠偏（输入非文件、无相似度分数、退出码 3 不在普通 check 路径）。
- 代码证据：`src/vkh_dedup.rs` 单测覆盖 AC-1 至 AC-8，CI 结果回填 PR。
- 经验沉淀：整合完成后把「来源查重 ≠ 文件查重、置信度由查询种类派生」
  写回整合地图与发布经验文档，避免下次再按文件哈希假设设计。
- 第 2 阶段证据：`extract_query` 顺序单测、慢 vkh 超时降级单测、
  `wechat-image --dry-run` 假 vkh blocked（`ok=false`、不写草稿）与
  无 vkh degraded 单测、`publish-all --explain` 回执含 `vkh_dedup`
  单测；配置走环境变量 `VKH_BIN` / `VKH_VAULT` /
  `MOONPUB_VKH_DEDUP=off` / `MOONPUB_VKH_BLOCK_THRESHOLD` /
  `MOONPUB_VKH_WARN_THRESHOLD` / `MOONPUB_VKH_TIMEOUT_SECS`。
- 未验证项诚实标注：真发布路径未接线、未做真实发布验证，
  AC-10 未完成，不对外宣称闸门已生效于真发布；第 3 阶段须真机
  验证并经人工确认后才接 `--execute` 硬拒。
