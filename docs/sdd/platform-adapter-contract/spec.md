# SDD：平台适配器契约（吸收 rust-embedded/embedded-hal 形状）

来源：关注清单借鉴项 rust-embedded/embedded-hal「trait 抽象 + 平台无关驱动；
gd32-hal 教训：trait 外 API 也要收敛」（2026-12-30 清单）。上游未逐行核验，
只借形状，不引依赖、不复制上游代码；下述规则以 MoonPub 现状为准。

## 问题

MoonPub 已有适配器描述符 `docs/platform-adapters.json`
（schema platform-adapter-descriptors/v1，9 个平台：wechat/xhs/douyin/
kuaishou/wechat-channels/bili/twitter/youtube/zola，每平台含 lanes、
capabilities{draft_only,dry_run,execute,metrics_sync,probe,
verify_published}、gates、human_confirm_point）与中立回执 `src/receipt.rs`，
但描述符形状只靠文档自觉：capability 声称 supported 却 evidence=unknown、
execute 无人工确认点、平台专有方法（cookie/selector/sign 之类）从 trait
外面漏成公共 API，都会让上层编排重新长出 `if platform == ...` 分支——
正是 embedded-hal 用 trait 收敛、gd32-hal 因 trait 外 API 发散付代价的同型问题。

## 分工（不重复造）

- `docs/platform-adapters.json`：描述符数据正本，本规格不改其字段。
- `src/agent_cli_contract.rs`：北向 platform-resource-action 语法与平台 id 口径。
- `src/receipt.rs`：执行终态回执；适配器跨边界只回回执，不回平台专有载荷。
- 本模块 `src/platform_adapter_contract.rs`：纯校验描述符形状与公共表面收敛，
  不接执行路径、不新增平台能力。

## 规则

- AC-1 平台 id 必须取既有描述符口径（9 个），未知 id 拒绝，不另造第三套 id。
- AC-2 lane 只允许 api/cdp/offline-package/local-export；至少一条 lane；
  重复 lane 拒绝。
- AC-3 capability 名只允许六项既有词表；重复 capability 拒绝；
  supported=true 必须有非 unknown 的 evidence（real_device/code_only/
  platform/measured）且 via 非空；supported=false 时 via 必须为空，
  unknown 不冒充 supported、也不冒充已证伪。
- AC-4 execute supported 时 human_confirm_point 必须非空，且 gates 含
  ai_label（local-export 的 zola 例外：无平台发布面，不要求 ai_label，
  但仍要求人工确认点写明）；gates 只允许既有词表
  （ai_label/copy_risk/ledger_dedup/diversion/forbidden_hits/ledger_daily_cap）。
- AC-5 trait 外公共表面收敛：public_surface 只允许统一动词
  （probe/preflight/draft/publish/verify/metrics）；含平台 id、cookie、
  selector、sign、session 字样的专有方法名拒绝——平台差异只能藏在
  trait 实现内，不得漏成上层要分支的公共 API。
- AC-6 平台无关驱动依赖收敛：driver_deps 不得含平台专有依赖
  （cdp_selector/cookie_jar/platform_signing/session_store）；
  驱动只依赖 trait 表面与中立回执。
- AC-7 绕过声明（skip_contract/force_adapter）恒拒绝；本校验不替代
  人工确认、AI 标识闸门与真人发布边界。

## 边界

纯校验，不读描述符文件、不接发布执行路径。接线时：描述符加载后逐平台过
本校验，新增平台先加描述符与本词表条目再写实现；public_surface 由适配器
声明、评审对照。本地无 rustc，靠 CI 五项验证，如实标注。
