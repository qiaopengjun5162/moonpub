# MoonPub Agent / App 入口协议

这份文档只回答一个问题：

**如果你不是直接给人用 CLI，而是要给 Obsidian 插件、本地 App、Agent 或自动化脚本接 MoonPub，应该先读哪些命令，按什么层次接？**

目标不是把所有命令重新列一遍，而是把当前已经稳定的高层入口收口成一套更清晰的协议。

## 一句话原则

如果只是要「知道有哪些命令可用」，先读第 0 层的 `help --json`。它不是运行时状态，只是能力清单。

优先级从高到低是：

1. `doctor --json`
2. `workflow-registry --json`
3. `evidence-status --json`
4. `release-check --json`
5. `workspace --json`
6. `layout-recipes --json`
7. `wechat-checklist --json`
8. `status --json`
9. `check <article.md> --json`
10. `preflight <article.md> --json`
11. 具体动作命令：`preview` / `push` / `draft-from-inbox` / `intake feishu ... --draft`
12. `capabilities --json`

也就是说：

- 先检查本地是否能开始，尤其是插件首页或首次打开
- 再读取 MoonPub 内置的正式工作流契约，避免从 README 或终端文本里猜路径
- 再读取 release / 首次体验证据缺口，避免把“代码已实现”误写成“用户已验证”
- 再判断整个工作区该走哪条入口
- 再读取排版配方和主题分组，避免让上层入口自己维护主题表
- 再读取公众号内容复盘清单，避免只检查文件齐不齐、却不提醒文章是否值得推
- 再判断当前池子里有什么
- 再判断某一篇文章当前缺什么
- 再做发布前本地只读质量门
- 最后再执行具体动作

## 成功载荷（`schema_version`）

每个命令的结构化 JSON 输出都带一个顶层 `schema_version` 字符串，调用方可以先按它
分支，再决定怎么读其余字段：

- `check/v1`、`preflight/v1`、`preview/v1`、`push/v1`、`draft-from-inbox/v1`
- `intake-feishu/v1`、`intake-photos/v1`、`intake-video/v1`
- `evidence-status/v1`、`release-check/v1`、`workflow-registry/v1`
- `wechat-checklist/v1`、`layout-recipes/v1`、`layout-audit/v1`
- `doctor/v1`、`wechat-health/v1`、`workspace/v1`、`status/v1`
- `help/v1`（注册表页面）与 `capabilities/v1`（target 元数据）

版本号变化意味着载荷形状可能已变；遇到不认识的 `schema_version`，按遇到不认识的
`error.code` 同样处理。

## 失败契约（`error/v1`）

任何命令失败时都有两条不变式：**退出码非零**、**stderr 是人类可读错误文本**。
退出码不只是「非零」：它按失败类别取 sysexits 语义（见下方 `error.exit_code`），
纯文本模式与 `--json` 模式给同一个数。
stdout 有没有内容，取决于调用方式：

- 不带 `--json`：stdout 保持为空（纯文本模式行为不变）。
- 带 `--json`（前置或后置）：stdout 输出**一个** `error/v1` 对象，让 Agent 按稳定
  的 code 分支，而不是去解析 stderr 的散文。

```json
{"schema_version":"error/v1","ok":false,"command":"preflight","error":{"code":"preflight_gate_failed","message":"preflight gate failed: 1 check(s) failed","exit_code":1,"first_check":"先读门禁报告里失败的具体项，按 next_step 补证据/产物，不要跳过门禁。","lesson":{"doc":"docs/ENGINEERING_LESSONS_ZH.md","heading":"微信摘要 120 字上限被当成 120 字节：preflight 报 pass，draft.json 只剩 40 字"}},"cause_chain":[],"next_step":"moonpub render a.md"}
```

- `error.code` 是稳定机读标识（`unknown_command`、`missing_value`、
  `preflight_gate_failed`、`push_failed`、`io_error`、`internal_error` 等），
  重命名必须升 schema 版本。**不要在代码里硬抄一份清单**：完整词表在运行时由
  `moonpub --json help errors` 发布（第 0 层 `help --json` 里也有 `error_codes[]`），
  新增错误码不需要猜、也不需要重读文档。当前共 42 码，含 40164 专属的
  `wechat_ip_whitelist_blocked` 与配置校验用的 `invalid_config`（两者退出码均为 78）。
- `error.message` 与 stderr 的人类文本一致。
- `error.exit_code` 是进程实际退出的那个数，与 `$?` 同源（`ErrorCode::exit_code()`），
  语义借 sysexits：`2` 用法错（改命令行 / 换参数值）、`65` 数据错（改文件内容）、
  `66` 缺输入（先跑一步把产物生成出来）、`69` 环境不可用（本机缺 Chrome 等）、
  `77` 权限 / 登录态（重新登录）、`78` 配置（改 `.env` / `moonpub.toml`）、`cookie_auth_unsupported` 与 40164 专属的 `wechat_ip_whitelist_blocked`（`retryable=false`，不自动重试），其余 `1`。
  **只在分类无歧义时给专属码**：`io_error` / `push_failed` / `bili_api` 下面压着多种成因
  （文件不存在 vs 权限不足、限流 vs 签名被拒），留在 `1`——给专属码等于
  骗调用方去重试或改配置。新增字段不升 schema 版本，重命名或删除才升。
- `error.first_check` 是**必填**的诊断首查：拿到失败后先核什么，顺序固定为
  「评估方法 → 环境/配置 → 系统本身」。它和 `next_step` 分工不同——`next_step`
  说"下一步跑哪条命令"，`first_check` 说"在改代码之前先排除什么"。少了后者，
  调用方容易直接从失败跳到改实现，这正是反复踩同类坑的起点。
- `error.lesson` 是可选指针：有历史踩坑记录的码给出 `doc` + `heading`（精确到
  `docs/ENGINEERING_LESSONS_ZH.md` 的章节标题），没登记过的码**整个字段省略**，
  不会输出 `null`——`null` 会被误读成"查过了，没有教训"。
- `cause_chain[]` 放底层原因（例如 `io_error` 背后的 OS 错误），没有则为空数组。
- `next_step` 永远是**可执行的 `moonpub` 命令**，不是说明文字；质量门失败时，
  只有报告建议的下一步确实是 `moonpub` 命令才复用，否则回落到该错误码在
  `error_codes[]` 里的 `example_next_step`。原始人工提示仍保留在 `error.message`。
- 40164（微信 `invalid ip`）在 appsecret 通道上独立成 `wechat_ip_whitelist_blocked`，
  **只有该错误**会在 `error` 对象里追加 7 个可选字段：`errcode`（40164）、
  `current_ip`（只来自本次微信错误文本，不来自本机探测或配置）、`channel`（当前
  `"appsecret"`）、`configured_auth_method`（toml/默认解析出的通道，不含环境变量覆盖）、
  `retryable`（恒 `false`）、`drift_detected`、`suggested_actions[]`。其它错误保持原字段集，
  不输出这些字段，也不升 `error/v1` 版本号。`suggested_actions[].kind` 顺序固定：
  `stabilize_egress`（仅 `drift_detected=true` 时第 1）→ `add_to_whitelist`（第 2）→
  `rerun_command`（仅原命令可安全重建时第 3）→ `switch_channel`（第 4），每项含
  `description` 与可选 `command`。此时 `next_step` 优先用安全重建后的原命令，否则回落
  `moonpub doctor`，绝不只指向 `moonpub wechat-health`。Phase 1 不新增 `wechat-whitelist`
  命令（交互终端按 `m` 只记录「我已加白」时间戳，不解除阻塞；清空本地状态见 README）；
  `wechat-image` 在 Phase 3 之前没有 cookie 实现：解析为 cookie 时在 `/cgi-bin/token` 前以
  `cookie_auth_unsupported`（退出码 78）失败，不静默回落 appsecret。
- `command` 是尽力推断：第一个非 flag 参数；如果没有解析出命令（例如
  `moonpub --json` 后面什么都没有）就是 `null`。

调用方仍然必须检查退出码 / `ok`：**stdout 能解析出对象不等于命令成功**。
`preflight --strict` 失败走的也是这条路径，输出的是 `error/v1`，**不是** `checks[]`
报告；要读完整报告请用不带 `--strict` 的 `--json` 形式。

## 第 0 层：命令目录（自描述）

### `moonpub --json help`

上层入口如果需要「这个 CLI 到底有哪些命令、各自的参数是什么」，不要解析 `moonpub help` 的文本，直接读这份 JSON。

它回答的是：

- 有哪些命令，按任务分组
- 每条命令的用法行、一句话说明、备注
- 全局参数（`--articles` / `--config` / `--json`）的语义与默认值
- 全部 `error/v1` 错误码，含说明与示例下一步命令

当前关键字段：

- `schema_version`：`help/v1`
- `moonpub_version`
- `global_options[]`：`flag` / `value` / `summary`
- `groups[]`：`id` / `title`（`id` 稳定，`title` 可能改写）
- `commands[]`：`name` / `group` / `usage` / `summary` / `notes`
- `error_codes[]`：`code` / `summary` / `example_next_step` / `exit_code` / `first_check` / `lesson`（可选）

### `moonpub --json help <command>`

只返回一条命令：

```json
{"schema_version":"help/v1","moonpub_version":"<version>","command":{"name":"render","group":"render","usage":"render <article.md> [--author <name>] [--thumb <media_id>]","summary":"Generate <slug>.html and <slug>.draft.json from Markdown","notes":["--thumb sets the cover image media_id for the draft.","Flags may come before or after <article.md>; unknown flags and extra arguments are errors."]}}
```

约束：

- 未知命令仍以非零码退出；带 `--json` 时返回统一的 `error/v1` 失败对象（见「失败契约」），不带 `--json` 的纯文本模式 stdout 仍为空
- 这是**能力清单**，不是运行时状态；想知道「现在能不能用」请看第 1 层 `doctor --json`

### `moonpub --json help errors`

`errors` 是 help 主题，不是命令。它返回与总览相同的 `error_codes[]`，但不重复
40 多条命令：

```json
{"schema_version":"help/v1","moonpub_version":"<version>","error_schema_version":"error/v1","error_codes":[{"code":"unknown_command","summary":"The command name is not in the registry.","example_next_step":"moonpub help"}]}
```

每项含 `code`（稳定的 `error/v1` 标识）、一句话 `summary` 和
`example_next_step`。真实失败里的 `next_step` 是运行时算出来的：报告给了具体的
`moonpub` 命令就复用，给的是散文（例如 `release-check`）就回落到
`example_next_step`，所以它既是说明，也是「至少能执行」的兜底。
`moonpub help errors` 会把同一份清单打印成文本。测试会穷举所有失败路径，
保证「没有未注册的码被发出」「没有注册但永远发不出的码」「每个 next_step 都可执行」。

## 第 1 层：本地诊断入口

### `moonpub doctor --json`

这是首次使用和插件首页的本地诊断入口。

它回答的是：

- 当前 MoonPub CLI 版本是什么
- 当前 Articles 根目录是什么
- 是否能找到本地配置
- `push` 实际会走哪条微信凭据通道
- AI 写作链路现在能不能用：哪个 provider / model、key 来自哪一处
- 本地首次使用还有哪些 warning
- 下一步应该先初始化、创建文章，还是进入工作区首页

适合用途：

- Obsidian 插件首页顶部的“当前是否可开始”
- 本地 App 首次启动检查
- Agent 在执行动作前确认本地环境

当前关键字段：

- `moonpub_version`
- `articles_root`
- `config_status`
- `capabilities_summary`
- `wechat_auth`
- `ai_status`
- `warnings`
- `next_command`
- `next_step`

约束：

- 不触发微信 API
- 不打开或控制 Chrome
- 不读取、打印或返回真实 secret
- `ai_status` 只说 key 的**出处**（配置文件还是哪个变量名），绝不带出值

## 第 2 层：工作区入口

### `moonpub workspace --json`

这是工作区级入口。

它回答的是：

- 当前工作区是什么类型
- 当前更适合走哪条入口
- 当前文章池里有多少 drafts / ready / published
- 内置 target 有哪些风险边界
- 现在最推荐先执行哪条命令

适合用途：

- Obsidian 插件首页
- 本地 App dashboard
- Agent 第一次接手一个 vault
- 自动化脚本的“先看全局再决定”

当前关键字段：

- `workspace_kind`
- `entry_path`
- `entry_path_label`
- `total_articles`
- `stage_counts`
- `stages`
- `capabilities`
- `next_command`
- `next_step`
- `skipped_dataless`（跳过的 iCloud dataless 占位符数；每个 stage 也带各自的数量）

推荐做法：

- 把 `entry_path_label` 展示给用户看
- 把 `next_command` 作为最小下一步动作
- 把 `capabilities` 里的 `requires_network` / `requires_browser` 作为风险提示

## 第 3 层：正式工作流目录

### `moonpub workflow-registry --json`

这是 MoonPub 内置工作流契约目录。

它回答的是：

- 当前正式支持哪些主路径
- 每条路径属于哪个 package / owner
- 哪条命令适合作为安全起点
- 哪条命令会进入下一阶段
- 这条路径是否需要网络或浏览器
- 当前证据状态和应阅读的文档入口是什么

适合用途：

- Obsidian 插件首页的路径选择区
- 本地 App 的 workflow picker
- Agent 接手任务前的能力发现
- 避免从 README 文本反解析命令

当前关键字段：

- `id`
- `package`
- `status`
- `owner`
- `entry_command`
- `safe_start_command`
- `next_command`
- `requires_network`
- `requires_browser`
- `production_boundary`
- `evidence_status`
- `docs`

约束：

- 不触发微信 API
- 不打开或控制 Chrome
- 不读取、打印或返回真实 secret
- 当前是内置静态契约，不从外部 registry 下载内容

## 第 4 层：证据状态

### `moonpub evidence-status --json`

这是 release gate 和首次体验证据的本地只读状态接口。

它回答的是：

- v0.4.2 所需证据文件是否已经落到固定目录
- 当前需要多少个文件
- 已归档多少个文件
- 还缺多少个文件和哪些路径
- 下一步应该补证据，还是进入人工脱敏复查

适合用途：

- Obsidian 插件首页的 release 证据提示区
- 本地 App 的 release gate 面板
- Agent closeout 时确认“代码完成”和“真实用户证据”没有混在一起

如果是 release 脚本或 CI 门禁，使用 `moonpub evidence-status --strict`；默认模式只报告状态，`--strict` 在缺少必需证据文件时非零退出。两种模式都不会打开图片、读取图片内容或替代人工脱敏审查。

当前关键字段：

- `base_dir`
- `passed`
- `required_count`
- `present_count`
- `missing_count`
- `missing_paths`

## 第 5 层：Release Gate 状态

### `moonpub release-check --json`

这是 v0.4.2 发布前的本地只读总门禁接口。

它回答的是：

- release gate 文档是否存在
- 本地 release smoke 和 CI / Windows smoke 是否已经在文档中记录为完成
- 真实微信回归、证据文件、文档一致性和隐私审查是否仍未完成
- 下一步应该先补哪一个 gate

适合用途：

- release 脚本或 CI gate
- Agent closeout 时判断“代码已完成”和“v0.4.2 可发布”之间还差什么
- 插件 / App 的发布前状态面板

`release-check` 默认只报告状态；`release-check --strict` 在任一 gate 未完成时非零退出。它不触发微信 API、不打开浏览器、不扫描图片内容，也不替代人工脱敏审查。

当前关键字段：

- `release_version`
- `repo_root`
- `passed`
- `checks`
- `next_command`
- `next_step`

约束：

- 不打开图片
- 不读取图片内容
- 不触发微信 API
- 不替代人工脱敏审查

## 第 6 层：排版与主题发现

### `moonpub layout-recipes --json`

这是文章排版和主题选择的只读发现接口。

它回答的是：

- 当前有哪些主题分组，适合做一个紧凑主题 picker
- 哪些主题值得优先突出，例如 `geek-black` / `blueprint` / `ai-lab`
- 每类文章推荐哪些主题和 Block 组合
- 用户应该去读哪份完整排版配方文档

适合用途：

- Obsidian 插件的主题选择区
- 本地 App 的文章排版向导
- Agent 给用户生成草稿前选择视觉气质
- 避免插件 / App 复制一份会过期的主题表

当前关键字段：

- `guide`
- `theme_groups`
- `theme_spotlights`
- `recipes`

约束：

- 不触发微信 API
- 不打开或控制 Chrome
- 不读取文章内容
- 只返回内置静态排版元数据

## 第 7 层：公众号内容复盘

### `moonpub wechat-checklist --json`

这是触达微信前的本地只读内容复盘入口。

它回答的是：

- 账号定位是否清楚
- 选题和关键词是否稳定
- 标题是否像入口，而不是摘要
- 正文是否有完读体验
- 是否碰到刷量、伪原创、版权和画像污染这类运营红线

适合用途：

- Obsidian 插件在 `preview` / `push` 前展示一个轻量复盘卡片
- 本地 App 的发布前内容检查区
- Agent 给用户改稿前先建立检查框架
- 避免把 MoonPub 用成“只会推送的工具”

当前关键字段：

- `boundary`
- `sections`
- `next_command`
- `next_step`

约束：

- 不读取文章正文
- 不调用 AI
- 不触发微信 API
- 不打开或控制 Chrome

## 第 8 层：文章池状态

### `moonpub status --json`

这是“文章池层”的状态接口。

它回答的是：

- drafts / ready / published 三个阶段分别有哪些文章
- 每篇文章最近一次状态记录是什么
- 如果只看当前池子，推荐先处理哪一篇

适合用途：

- 列表页
- 阶段筛选页
- 文章池统计视图

如果你已经先调用了 `workspace --json`，通常只有在需要展示更细的文件列表时，才继续调用 `status --json`。

## 第 9 层：单篇文章状态

### `moonpub check <article.md> --json`

这是“单篇文章层”的状态接口。

它回答的是：

- 当前文章有没有 markdown
- 有没有 html
- 有没有 draft.json
- 有没有 media_id
- 当前文章是否显式配置正文 `theme`
- 当前最终实际使用哪套 `effective_theme`，以及来源是 `article_frontmatter` / `wechat_config` / `default`
- 当前是否已经可进入下一步
- 下一步最推荐执行什么命令

上层入口如果已经读取过 `layout-recipes --json`，可以用 `effective_theme` 去匹配
`theme_spotlights`，再给用户展示当前主题适用场景、推荐配方和匹配封面命令；匹配不到
重点主题时，也应只做提示或复制命令，不要在详情面板里自动触发 render / push。

适合用途：

- 当前文件详情面板
- 单篇文章状态检查按钮
- 文章主题状态提示
- 发布前自检

### `moonpub preflight <article.md> --json`

这是“发布前本地质量门”。

它回答的是：

- 当前文章包 Markdown / HTML / draft.json 是否齐全
- 渲染后的 HTML 是否通过公众号排版审计
- `.media_id` 是否已经存在
- 当前是否可以继续触达微信 API
- 下一步应该 render、修 HTML、push，还是先检查浏览器登录态

适合用途：

- 当前文章工作台的“发布前检查”
- Agent 在 `push` 前的强制只读检查
- CI 或脚本里的本地产物质量门

退出码契约（自动化必须注意）：

- 不带 `--strict` 时，**即使 `passed` 为 false 也返回退出码 0**。Agent 必须自己读
  `passed` 和 `checks[]`，把「退出码 0」当成「质量门通过」是错的；这样设计是为了让
  插件调用方把报告当作建议性结果读取。
- `moonpub preflight <article.md> --strict` 在任一检查 fail 时非零退出，适合脚本 / CI
  串联。失败时逐条失败检查和推荐命令写到 stderr，stdout 不输出 `checks[]` 报告
  （带 `--json` 时改为输出 `error/v1` 对象，纯文本模式仍为空），所以 `--strict` 用于
  「卡门禁」，不用于读取报告。

约束：

- 不触发微信 API
- 不打开或控制 Chrome
- 缺 `.media_id` 只算 warning，因为它表示还没推到微信草稿，不代表本地产物失败

## 第 10 层：动作命令

这些命令不是用来“先判断”，而是用来“实际推进流程”的。

### `moonpub preview <article.md> --json`

适合：

- 本地 HTML 预览
- 打开或输出本地预览路径

### `moonpub push <article.md> --json`

适合：

- 把文章推进到微信草稿
- 返回 `media_id`、`stage` 和下一步建议

### `moonpub draft-from-inbox <inbox.md> --json`

适合：

- 从已有 Inbox 文本生成可编辑草稿

### `moonpub intake feishu ... --draft --json`

适合：

- 从飞书秒记导入并继续生成草稿

这两个“生成草稿”命令都支持：

- `action: created | updated`
- 可选 `html_path`
- `next_command`

显式加 `--push` 时，还会继续返回：

- `pushed`
- `media_id`
- `stage`
- `next_step`

## 第 11 层：能力元数据

### `moonpub capabilities --json`

这个命令不告诉你“当前工作区怎么样”，而是告诉你：

- 内置 target 有哪些
- 每个 target 是否联网
- 是否可能打开浏览器
- 依赖哪些 env / config
- 凭据到底从哪里来（`credential`，一句话；env 只是其中一种形态——有的 target 是「两条任选其一」，有的是「扫一次码落盘」）
- 平台的内容限制是什么（`content_limits[]`：`name` / `max` / `unit` / `source` / `note`）
- 风险和后续人工步骤是什么

`content_limits` 存在的理由是让你**在生成内容之前**先问「今天能不能发、标题能多长」，而不是凭印象硬编一套通用参数。读它时有两条规矩：

- `max` 是 JSON 数字，且取自执行侧真正拿来比较的那一个常量，所以它是真会拦下来的那个数——但它不回答「这个数是谁定的」，那是 `source` 的职责：`platform`（平台文档或本仓真机证据）、`platform_unverified`（按已知规则实现、未用本账号核对）、`local`（本仓自设的保护阈值）。把 `local` 当平台规则，你会向用户解释一次平台根本没做过的拦截；把 `platform` 当 `local`，你会建议改小我方常量去绕过平台。
- `command` 模板一律是 dry-run 形态（发布类命令不带 `--execute`）。照模板跑不会造成外部副作用；真发要你自己显式加那个 flag。

适合用途：

- 发布前提示
- App 按钮权限说明
- 执行动作前的风险弹窗

## 当前推荐接入顺序

如果你在做一个新的用户入口，推荐按这个顺序接：

1. 先接 `doctor --json`
2. 再接 `workflow-registry --json`
3. 再接 `evidence-status --json`
4. 再接 `workspace --json`
5. 再接 `wechat-checklist --json`
6. 再接 `check --json`
7. 再接 `preflight --json`
8. 再接 `preview --json`
9. 最后接 `push --json`

如果你在做飞书链路：

1. 先接 `doctor --json`
2. 再接 `workflow-registry --json`
3. 再接 `evidence-status --json`
4. 再接 `workspace --json`
5. 再接 `intake feishu ... --draft --json`
6. 然后回到 `wechat-checklist --json`
7. 再接 `check --json`
8. 确认后再接 `preflight --json`
9. 最后接 `push --json`

## 不推荐的接法

当前不推荐：

- 直接从纯文本输出里反解析状态
- 插件自己拼装“当前工作区入口语义”
- 跳过 `workspace` 直接假设用户要发文
- 用 `capabilities --json` 代替工作区状态判断

因为这几种方式都会让“入口层”重新分裂，最后又回到“功能有了，但用户不知道怎么用”。

## 现在这套协议意味着什么

这套协议说明 MoonPub 现在已经不只是“命令集合”了。

它已经开始具备：

- 本地优先的多平台发布工作台
- 输入工作流
- 用户入口协议

接下来无论是继续做 Obsidian 插件、飞书路线，还是未来的本地 App / Agent，最重要的都不是再造一套逻辑，而是继续复用并稳定这层入口协议。
