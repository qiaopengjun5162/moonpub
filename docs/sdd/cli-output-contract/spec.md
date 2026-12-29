# SDD：CLI 输出契约增量（吸收 quicknode cli/qn 形状）

来源：关注清单借鉴项 quicknode cli（qn）「退出码 5=需确认、非 TTY 自动
JSON、stdout/stderr 分流」（2026-12-30 清单）。上游未逐行核验，只借形状，
不引依赖、不复制上游代码。

## 现状核查（先查后借，不重复造）

- 真实退出码正本 `src/protocol/error.rs::ErrorCode::exit_code`：
  0 成功、1 通用/外部失败、2 用法、65 数据/合规、66 无输入、
  69 不可用、77 无权限、78 配置。**5 当前未占用**。
- `src/agent_cli_contract.rs` 的 `STABLE_EXIT_CODES=[0,2,3,4,5,65]`
  把 5 写成「外部」，与真实口径不一致（3/4 亦未在 protocol 落地），
  属未接线的简化契约；本规格裁决：**5 预留为「需人工确认」**，
  外部失败继续用 1。接线时必须同步修正 agent_cli_contract 的 5 含义，
  不得两处各说一套。
- 需确认拒绝已有形状：`AppError::RefusedNeedsConfirmation` +
  `refusal_json` 外信封（action=refused_needs_confirmation），但退出码
  借道 missing_value=2，与用法错误不可区分——Agent 无法只看 `$?`
  判断「补确认重试」还是「改参数」。这是 qn 退出码 5 要补的增量。
- JSON 输出已有：显式 `--json` 时 stdout 单 JSON 对象、错误走
  error/v1 信封、人类错误走 stderr（`src/main.rs`）；非 TTY 不自动
  JSON，管道/脚本忘加 `--json` 就拿到人类文本。这是第二处增量。
- stdout/stderr 分流已有：`agent_cli_contract::validate_stdout`
  （单 JSON）、进度 NDJSON 走 stderr。本规格只补确认提示的分流规则，
  不重造已有校验。

## 分工

- `src/protocol/error.rs`：退出码与 error/v1 正本（接线时在此加 5）。
- `src/agent_cli_contract.rs`：北向语法、stdout 单 JSON、status 一致性。
- 本模块 `src/cli_output_contract.rs`：输出模式判定（TTY×--json）、
  需确认退出码 5 的映射校验、确认提示分流校验。纯校验，不改 main。

## 规则

- AC-1 输出模式判定：`--json` 显式指定恒 JSON；未指定且 stdout 非 TTY
  自动 JSON；未指定且 TTY 人类文本。显式人类格式 + 非 TTY 允许但必须
  向 stderr 发警告（脚本可能在解析人类文本）。
- AC-2 需确认退出码：confirmation_required 结果退出码必须为 5，
  不得为 2（用法）或 0；非确认类结果不得占用 5（防 5 含义漂移）。
- AC-3 已占用退出码集合 {0,1,2,5,65,66,69,77,78} 之外的码拒绝；
  3/4 在 protocol 落地前不得声称为稳定码。
- AC-4 确认提示分流：提示文本只能走 stderr；JSON 模式 stdout 必须是
  单 JSON 对象且含 action=refused_needs_confirmation（与既有
  refusal_json 信封对齐）；非 TTY 不得交互式提问（无人可答），
  只能退出 5 等调用方补确认。
- AC-5 人类模式下 stdout 不得混入 JSON 信封、stderr 不得冒充结果通道：
  结果只走 stdout，日志/提示只走 stderr（与既有 validate_stdout 互补，
  本条管人类模式与提示通道）。
- AC-6 绕过声明（skip_confirmation/force_json_off_in_pipe）恒拒绝；
  本契约不替代人工确认本身，退出 5 不是已确认。

## 边界

纯校验，不改 `main.rs`/`protocol` 接线。接线步骤（后续 PR）：
protocol 加 ConfirmationRequired→5、main 非 TTY 自动 JSON、
agent_cli_contract 修正 5 含义与稳定码集合，三处同 PR 落地防口径漂移。
本地无 rustc，靠 CI 五项验证，如实标注。
