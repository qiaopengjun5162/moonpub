# SDD：回执字段词表（吸收 open-telemetry/weaver+semantic-conventions 形状）

来源：关注清单借鉴项 open-telemetry/weaver + semantic-conventions
「YAML 定义语义 → 生成文档 + 校验演进，防字段改名打挂」（2026-12-30 清单）。
上游未逐行核验，只借形状，不引依赖、不复制上游代码；不引入 YAML 生成链，
先把词表与演进校验落成纯校验模块，字段以 MoonPub 现状为准。

## 问题

回执字段散在三处：`src/receipt.rs` 的 `PublishReceipt`
（platform/execution/url/skipped{code,reason}/detail）、封签
（seal{algo,sha256}，规范化编码含 skipped_code/skipped_reason）、诚实三栏
（proven/assumed/not_covered），以及 `agent_cli_contract` 的
moonpub-receipt/v1（item_id/status/exit_code）。字段一旦改名或改类型，
台账读回、封签复算、Agent 分支会静默打挂——旧回执读不回、封签对不上
还分不清是篡改还是改名。weaver 的解法是词表先行：字段定义是正本，
改名走弃用流程并机核演进兼容性。

## 分工（不重复造）

- `src/receipt.rs`：回执类型、封签、解析正本，本规格不改其字段。
- `src/agent_cli_contract.rs`：status/exit_code 一致性校验。
- 本模块 `src/receipt_field_vocabulary.rs`：字段词表（名/类型/稳定性/
  弃用替代）+ 演进兼容校验 + 回执字段集对照，纯校验不接读写路径。

## 规则

- AC-1 词表条目：name 非空且只允许小写字母/数字/下划线（snake_case），
  重复名拒绝；type 只允许 string/enum/url/object/array；
  stability 只允许 stable/experimental/deprecated。
- AC-2 deprecated 条目必须带 replaced_by 且指向词表内存在的非 deprecated
  字段；非 deprecated 条目不得带 replaced_by（防半弃用状态）。
- AC-3 演进校验（旧词表 → 新词表）：stable 字段不得删除、不得改 type、
  不得改名（改名表现为删除+新增，删除 stable 即拒绝）；
  stable 只能降为 deprecated 且带 replaced_by，不得降为 experimental；
  新增字段允许；experimental 字段删除/改 type 允许（未承诺稳定）。
- AC-4 回执字段集对照：给定实际字段名集合，未知字段拒绝（防拼写漂移
  静默落盘）；缺失 stable 必填字段（platform/execution/detail）拒绝；
  使用 deprecated 字段拒绝并指出替代名。
- AC-5 内置词表 `RECEIPT_VOCABULARY` 覆盖 receipt.rs 现有字段：
  platform/execution/url/skipped/detail/seal/proven/assumed/not_covered，
  全部 stable；词表自身必须过 AC-1/AC-2 自校验。
- AC-6 绕过声明（skip_vocabulary/force_rename）恒拒绝；本校验不替代
  封签复核与台账对账。

## 边界

纯校验，不生成文档、不读回执文件。接线时：回执落盘前过 AC-4，
词表变更 PR 过 AC-3（旧词表取 main 版本），文档由词表生成是后续项。
本地无 rustc，靠 CI 五项验证，如实标注。
