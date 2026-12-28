# SB-PROBE 真机分类报告规范（X / YouTube 升 L1）

> **定位**：[PLATFORM_ADAPTER_CONFORMANCE_ZH.md](PLATFORM_ADAPTER_CONFORMANCE_ZH.md) 第四节 `SB-PROBE` 与第五节 L1 的落地细则，承接 #701（南向规范）与 #702（存量描述符与暂定定级）。#702 定级后无 L1 存量适配器：X（`twitter`）有 `twitter-publish --probe` 实现但无真机分类报告，YouTube（`youtube`）无 probe 命令、只有本地 `youtube status`，两者同为 L0。本文只定义**报告长什么样、什么算通过、真机怎么跑**，不产生任何真机证据：本文合并后 X / YouTube 仍是 L0，直到有人按本文真机跑出报告并同步注册表。
>
> **机器可读形状**：[platform-probe-report.schema.json](platform-probe-report.schema.json)（`platform-probe-report/v1`）；脱敏示例 [platform-probe-report.example.json](platform-probe-report.example.json) 的 `evidence_kind` 是 `example`、结论是「仍 L0」，**示例不是证据**，不得引用它升任何级别。离线校验由 `tests/platform_probe_report_contract.rs` 进 CI：分类枚举、L1 判据、脱敏禁键在文档 / schema / 示例三处对账，并带反向自测证明校验能红。

## 一、probe 回答什么，不回答什么

`probe` 是只读探测：不填内容、不注入媒体、不点击发布、不上传、不改账号状态。它只回答三件事——登录态（或凭据）是否有效、选择器 / API 是否仍对齐当前平台版本、账号权限是否够——并把答案压成**一个结构化分类**（第二节），禁止用自然语言长句、退出码或回执形状代替分类。两个现存形状都不能直接当分类读：

- X 的 `--probe` 即使等不到发帖框也抓现场落盘并返回 `mode: probe`、回执 `Previewed`（`src/twitter_publish.rs` 的 `dump_debug` / `probe_receipt`）。回执绿只证明「诊断跑完了」，不证明登录有效或选择器对齐；分类必须按第二节判据从现场证据（`summary.txt` / `dom.json` / `candidates.json` / `body.txt` / `probe.png`）里得出。
- YouTube 的 `youtube status` 不发任何请求，只报三项 OAuth 凭据 set/unset、令牌文件状态与 `--via auto` 车道选择（`src/youtube/cli.rs` 的 `status_report`）。它最多支撑 `credential_missing` 的本地判断，证明不了 token 还能换、频道权限够或 Studio 选择器对齐，**单独跑 status 不构成 SB-PROBE 通过**。

## 二、分类枚举与判据

分类是封闭枚举，新增取值先改本文与 schema 并同步契约测试，不许在报告里发明近义词（如 `logged_out`、`drifted`）。

| 分类 | 含义 | 典型判据（满足其一且无更高优先级分类） |
|---|---|---|
| `ok` | 登录 / 凭据有效、界面或 API 对齐、权限够 | X：发帖框、媒体 file input、Post 按钮三者都在可见 DOM；YouTube api：只读调用（如频道自查）成功返回目标频道；YouTube browser：Studio 上传入口与频道身份可确认 |
| `login_required` | 未登录或登录过期 | 跳登录墙 / 登录页 URL、出现登录表单、会话失效提示；用全新 profile 受控复现时同判 |
| `challenge_required` | 平台要求人工验证 | 验证码、二次验证、异常登录确认、账号受限提示；探测到此为止，不尝试绕过 |
| `credential_missing` | 本地凭据不齐（api 车道） | YouTube 三项 OAuth 凭据任一 unset 或令牌文件无可用 refresh token；`youtube status` 的 missing 行即此判据 |
| `permission_denied` | 已登录但权限 / scope 不够 | API 返回权限类拒绝（scope 不足、频道无上传权限）；浏览器车道当前账号无目标频道权限 |
| `selector_drift` | 已登录、权限无碍，但界面 / API 形状对不上 | 发帖框或上传入口的选择器在已登录页面找不到；API 返回形状与代码预期不符。登录墙造成的「找不到」不算漂移，归 `login_required` |
| `rate_limited` | 被平台限流 | API 配额耗尽（如 quota 类拒绝）或明确的频率限制提示；与 `permission_denied` 分开，因为处置是等而不是改权限 |
| `network_unreachable` | 触达不了平台 | DNS / 连接 / 超时且无任何平台侧响应；本地网络问题与平台宕机在此不细分，`subreason` 写明观察到的现象 |
| `unknown` | 证据不足以归入以上任一类 | 现场证据缺失、互相矛盾或判据未覆盖；`unknown` 是失败结论，不是中性结论 |

优先级（同一现场命中多个判据时只报最高的一个，其余写进 `checks` 明细）：`credential_missing`（本地先判，不发请求）→ `network_unreachable` → `challenge_required` → `login_required` → `permission_denied` / `rate_limited` → `selector_drift` → `ok`；`unknown` 只在证据不足时兜底。顺序的理由是因果：没登录时选择器必然找不到，把它报成漂移会误导修复方向；被挑战时先停，不继续探测权限与选择器。

`subreason` 是自由文本，只补充现象（如「登录过期」「quota 耗尽」），不承载分类语义；审核只认 `classification`。

## 三、用例编号

| 编号 | 场景 | 期望分类 | 证据档位要求 |
|---|---|---|---|
| `SB-PROBE-01` | 正常登录态真机探测 | `ok` | 真机，升 L1 必备 |
| `SB-PROBE-02` | 未登录 / 登录过期（全新 profile 受控复现，不登出主账号） | `login_required` | 真机，升 L1 必备其一 |
| `SB-PROBE-03` | 凭据不齐（api 车道，空环境受控复现） | `credential_missing` | 真机（本地），YouTube api 车道可用它替代 02 |
| `SB-PROBE-04` | 选择器 / API 形状漂移 | `selector_drift` | 离线 fixture（改坏的 DOM 快照）即可，标 `fixture` 不冒充真机 |
| `SB-PROBE-05` | 权限 / scope 不足 | `permission_denied` | 真机遇到才记，不为凑用例去改账号权限 |
| `SB-PROBE-06` | 人工验证挑战 | `challenge_required` | 真机遇到才记；出现即停，不重试绕过 |
| `SB-PROBE-07` | 限流 / 配额耗尽 | `rate_limited` | 真机遇到才记 |
| `SB-PROBE-08` | 网络不可达 | `network_unreachable` | 真机遇到才记 |
| `SB-PROBE-09` | 证据不足兜底 | `unknown`，且结论为不通过 | 离线构造即可；证明兜底不会被读成通过 |

每条用例在报告 `checks` 里记 `pass` / `fail` / `skip` 与期望、实际分类；没跑的写 `skip` 并给理由，不许省略——省略与通过在审核时不可区分。

## 四、L1 判据（级别是证据的函数）

一个适配器（按车道计）升 L1，当且仅当同一份报告同时满足：

1. `SB-PROBE-01` 真机 `pass`（`classification: ok`，`evidence_kind: real_device`）；
2. 至少一条负向分类真机 `pass`：`SB-PROBE-02` 或 `SB-PROBE-03`，证明分类器能把「坏状态」与 `ok` 分开，而不是恒报 `ok`；
3. `SB-PROBE-04` 至少 fixture 档 `pass`，证明漂移与登录墙分得开；
4. 报告字段齐全（第五节）、脱敏合格（第六节）、在有效期内（第七节）。

车道分别定级：YouTube 的 api 车道 `ok` 不覆盖 browser 车道选择器，反之亦然；报告 `lane` 写哪条，L1 就只对哪条成立，注册表与描述符 `conformance.scope` 必须写明车道。X 目前只有 cdp 车道。只满足部分判据的，`verdict` 写 `remains_L0` 并在 `next_action` 写缺哪条——「差一点 L1」不是级别。

非 `ok` 分类的处置（与规范 `SB-DRIFT` 一致）：`selector_drift` / `login_required` / `challenge_required` / `permission_denied` / `credential_missing` 期间 `execute` 必须拒绝，只允许 `probe` / `plan`；`rate_limited` / `network_unreachable` 是瞬态，不立即降级，但恢复前同样不执行，且须复测到 `ok` 才解除；`unknown` 按失败处理，阻断升 L1 与 `execute`。

## 五、报告字段

一份报告对应一次真机（或 fixture / 示例）探测运行，JSON 形状以 schema 为准，字段语义如下：

| 字段 | 语义 |
|---|---|
| `schema` | 固定 `platform-probe-report/v1` |
| `adapter` / `lane` | 描述符 id（`twitter` / `youtube`）与车道（`cdp` / `api`）；与 [platform-adapters.json](platform-adapters.json) 同口径 |
| `classification` / `subreason` | 第二节枚举与现象补充 |
| `evidence_kind` | `real_device` / `fixture` / `example`；只有 `real_device` 能支撑升 L1 |
| `verdict` | `L1_candidate`（四条判据全满足，待审核同步注册表）或 `remains_L0`；报告本身不改级别，审核合并后才改 |
| `tested_at` / `valid_until` | 带时区的探测时间与有效期截止（第七节） |
| `tester` | 谁跑的（维护者标识即可，不写真实姓名以外的个人信息） |
| `moonpub_version` / `commit` | 被测二进制版本与源码提交，报告只对这个组合成立 |
| `command` | 实际执行的命令，凭据与个人路径脱敏后记录 |
| `platform_surface` | 平台侧版本特征：`host`、页面路径模式或 API 版本、DOM 指纹哈希（对 `dom.json` 等现场文件算 SHA-256）；不写完整带参数 URL |
| `account_ref` | 账号的脱敏引用：哈希或掩码 handle；可为 `null`（未登录场景） |
| `checks` | 第三节用例逐条结果：编号、期望分类、实际分类、`pass` / `fail` / `skip`、理由 |
| `artifacts` | 现场证据指针：种类、文件名、SHA-256、是否已脱敏；只记哈希与指针，原始截图 / DOM / 正文默认不入仓（第六节） |
| `known_limits` | 与 [PLATFORM_RULES_ZH.md](PLATFORM_RULES_ZH.md) 对齐的已知限制 |
| `next_action` | 下一步：缺哪条判据、修什么、或何时复测 |

## 六、脱敏与证据留存

- 报告、PR 描述、台账里**永不**出现 token、cookie、密码、Authorization 头、refresh token、完整账号标识；契约测试对禁键（`token` / `cookie` / `password` / `authorization` / `refresh_token` / `secret` 等作为键名）直接判红。
- X 的 `probe.png` / `body.txt` / `dom.json` 可能含私信、通知与账号信息，默认只留本机，报告里只记文件名与 SHA-256；确需附图时先人工打码并在 `artifacts` 标 `redacted: true`。
- 受控负向复现不许登出或改动主账号：未登录场景用全新浏览器 profile，凭据缺失场景用空环境变量 / 临时令牌路径；探测全程只读，出现 `challenge_required` 立即停，不重试、不绕过扫码与验证码。
- 证据指针要能复算：审核者拿到本机现场文件后，哈希对得上才算证据存在；哈希对不上或文件已删，报告降为自述，不支撑升 L1。

## 七、有效期与复测

- `ok` 报告有效期至多一个发版周期（与规范第五节降级规则同口径），`valid_until` 必须显式写；过期未复测，L1 自动回落 L0 并同步注册表。
- 平台改版、探测报 `selector_drift`、或适配器 probe 相关代码变更后，旧报告立即失效，不等到期。
- 复测只补增量：同一车道重跑 `SB-PROBE-01` 加任一负向分类即可续期；分类口径或 schema 变更时全量重跑。

## 八、X / YouTube 真机跑法（待执行清单）

以下为维护者真机执行的顺序，本节是清单不是记录；跑完把报告附在升 L1 的 PR 里，并同步描述符 `conformance.evidence`、注册表总表与 PLATFORM_RULES_ZH 三处（注册表第四节第 4 条）。

X（cdp 车道，probe 已实现、缺分类报告）：

1. 正常 profile 跑 `twitter-publish --probe`，按第二节判据从落盘现场得出分类，填 `SB-PROBE-01`；三件套（发帖框 / file input / Post 按钮）缺一且非登录墙，报 `selector_drift` 不报 `ok`。
2. 全新 profile 重跑同一命令，期望 `login_required`，填 `SB-PROBE-02`。
3. 用改坏的 DOM 快照离线验证漂移判据，填 `SB-PROBE-04`（`fixture`）。
4. 四条判据齐了才写 `verdict: L1_candidate`；在此之前 X 保持 L0，`--execute` 真发仍是 L2 的事，不与 probe 混谈。

YouTube（api / cdp 双车道，probe 命令未实现）：

1. 先补只读诊断入口（实现不在本文范围，形状须满足本文）：api 车道在 `youtube status` 的本地凭据判断之上加一次只读 API 自查，区分 `credential_missing` / `permission_denied` / `rate_limited` / `ok`；browser 车道打开 Studio 上传页只读确认登录、频道与上传入口，不选文件、不填表单。入口落地前，`youtube status` 的输出只能填 `SB-PROBE-03` 的本地半段，不构成 L1 证据。
2. api 与 browser 分别跑 `SB-PROBE-01`，各自一份报告、各自定级；只跑通一条车道时 scope 写明另一条仍 L0。
3. 负向分类：空环境跑 api 车道期望 `credential_missing`（`SB-PROBE-03`），或全新 profile 跑 browser 车道期望 `login_required`（`SB-PROBE-02`）。
4. 默认 `private`、AI 闸与文案闸是执行侧的事，不进 probe 报告；probe 只证明「能探测」，不证明「能上传」，L2 仍需真机执行证据。

## 九、未实现登记（诚实边界）

- X / YouTube 的真机分类报告：**尚未产生**，两平台维持 #702 的 L0 暂定级；本文与示例、schema、契约测试都不构成真机证据。
- YouTube 只读 probe 入口：未实现，第八节是其形状要求；实现 PR 须带本文分类的离线判据测试。
- X probe 的结构化分类输出：现实现只落盘现场与自然语言摘要，分类靠人按本文判读；机器输出 `classification` 字段是后续项，未落地前报告 `command` 段须注明人工判读。
- 统一 runner 与报告生成命令：仍按规范第七节登记，本文只统一形状，不宣称已自动化。
