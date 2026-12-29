# 发布决策结构化输入规格（publish-decision/v1）

状态：规格先行，校验脚本已落地，决策引擎未接线。

来源与边界：结构借鉴公众号 LumioGames《Vibe Games: All You Need
— 全球20平台游戏发行开放知识库》（2026-12-11）。原文中的平台
数字、周期与规则为作者自述，含推广内容与 AI 生成标注，
不得写成合规结论；逐项使用前必须官方核验并标注时效日期。
本规格只吸收决策结构，不吸收任何未经核验的具体数字。

## 1. 意图

发布前把「发哪里、先发哪个、要等多久、风险在哪」从口头判断
变成结构化输入与可校验输出，与 dry-run 预演、合规闸门、
回执台账衔接。结论必须能被验证，验证必须能失败。

## 2. 输入（publish-decision-input/v1）

必填字段：

- `region`：目标地区（字符串，如 CN、global）。
- `form`：内容形态（article、image-post、video、game 等）。
- `entity`：发布主体类型（individual、company、studio）。
- `qualifications`：已持有资质清单（字符串数组，可为空）。

可选字段：`deadline_days`（期望周期上限）、`notes`。

## 3. 输出（publish-decision-output/v1）

- `channels`：渠道组合，每项含 `name`、`tier`、`order`、
  `cycle_days_estimate`、`risks`（字符串数组）。
- `sequence`：按 order 排序的渠道名清单。
- `total_cycle_days_estimate`：关键路径周期估计。
- `verification_required`：须官方核验的条目清单，每项含
  `item`、`source`、`checked_at`（未核验时为 null）。

## 4. 梯队规则

- 按审核速度分梯队：tier 1 快通道、tier 2 常规、tier 3 慢合规。
- 先快通道验证内容与受众，再补慢合规渠道；不得为了等慢渠道
  阻塞快通道，除非存在不可逆选择（见第 6 节）。
- 周期估计必须标注来源与时效，未核验的估计在
  `verification_required` 中登记，不得当作承诺。

## 5. 打回证据库

每次被平台打回，原文与解法成对入证据库，条目字段：

- `platform`、`platform_version`：平台与当时版本/规则版本。
- `rejected_at`、`source`：日期与来源（回执、截图、原文链接）。
- `rejection_text`：打回原文，不得改写。
- `resolution`：解法与验证结果（重提通过/放弃/申诉）。
- `sample_ref`：失败样本引用（草稿或回执路径）。

证据库只增不改；规则变化时新增条目，旧条目标注失效日期。

## 6. 不可逆选择前置清单

以下选择一旦做出难以撤回，决策输出必须前置提示并等人工确认：

- 主体资质绑定（个人/公司主体不可互换的渠道）。
- 独占或首发承诺、地区独家授权。
- 付费资质与版号类长周期申请的启动。
- 账号实名与收款主体绑定。

清单命中时输出 `irreversible_flags`，dry-run 必须硬提示，
真发布必须有人工确认记录（与 agent-inbox 规则一致）。

## 7. 验收标准

- AC-1：校验脚本对合法输入/输出样例通过。
- AC-2：缺必填字段、tier 越界、order 重复、未核验条目
  缺登记时校验失败（验证能失败）。
- AC-3：文档中不出现未经核验的具体平台数字结论。
- AC-4：不可逆清单命中时输出含 `irreversible_flags`。

## 8. 非目标

- 不做游戏发行本身，不内置任何平台规则数据库。
- 不替代官方核验，不给合规结论。
