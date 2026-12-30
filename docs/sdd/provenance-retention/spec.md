# SDD：溯源保留硬拒（移植加州溯源保留）

来源：加州大型在线平台溯源保留义务，2027-01-01 起，
动态转述，法条原文未逐项核验，只借形状，台账已登记。

## 1 与 RenderCheck 的区分

- RenderCheck：转码后对照原图与副本，分类
  survived/changed/lost/nothing_to_preserve，事后 diff。
- 本规格：dry-run 前判定导出/转码是否会剥 C2PA
  或数字签名，会剥且保留可行则硬拒，事前门。
- 两者互补，不互相替代；事后 lost 不能替代事前硬拒。

## 2 规则

- 每资产声明溯源状态：present/absent/unknown。
  unknown 不得宣称已保留，dry-run 阻断先检测。
- 计划声明是否剥 C2PA、是否剥签名、保留是否可行、
  原文件是否保留、是否披露。
- present 且会剥且保留可行：硬拒，先保原文件，
  不提供绕过开关。
- present 且会剥但保留不可行：须保留原文件并披露，
  否则硬拒；不得静默剥，不得宣称已保留。
- absent：无可保留，通过，报告写 nothing_to_preserve，
  不得宣称已保留溯源。
- present 且不剥：通过，报告写 preserved。
- 声明绕过硬闸口恒拒绝；不替代 AI 标识、人工确认
  与合规拦截。

## 3 验收

- 可行剥离硬拒、不可行无原文件/无披露硬拒、
  unknown 阻断、absent 不冒充 preserved、绕过拒绝，
  逐条单测。
- 缺口：接 dry-run 导出/转码计划、真实 C2PA 检测
  与签名校验、平台侧展示核对。
