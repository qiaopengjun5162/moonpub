# 规格：发布踩坑纯预检（pitfall-precheck）

状态：云端试点第 1 项（2026-12-30 启用受控分工试点两周；2026-12-31 已本地接线）。
来源：2026-12-30 真实发布踩坑，台账 `workspace/integration/moonpub-publish-pitfalls.md`，
总规格草案 `workspace/integration/moonpub-pitfall-gates/spec-draft.md` AC-1 / AC-2。

## 做什么

纯函数模块 `src/pitfall_precheck.rs`，不读配置、不碰网络、不执行发布：

- AC-1 小红书话题校验：`--tags` 必须 `|` 分隔；含中英文逗号硬拦并
  点名、提示正确格式；逐话题校验空白、自带 `#`、特殊符号、重复；
  成功返回解析后的话题列表供 dry-run 回执逐个打印。
- AC-2 拉新诱导措辞预检：邀请码、邀请链接、双方各得等措辞逐平台
  处置——小红书默认要求改版或显式确认承担拦截风险；抖音明示站外
  引流风险由用户决定（政策有风险但实测未必判违规，不提前拦截）；
  公众号只记录进确认包。警告必须进确认包与回执，不许静默吞掉。

## 不做什么

- 不接真实发布路径（本地 Hermes 接线，见下）。
- 不做 AC-3 通道/IP 白名单、AC-4 确认包字段、AC-5 本地桥自检，
  那些碰真实环境，归本地。
- 不宣称平台一定放行：预检过只代表已知坑没踩，平台审核尺度以
  真实回执为准。

## 验收标准

- 植入负例必须被拦：`--tags "AI,个人助理"`、中文逗号、`#话题`、
  含空白/特殊符号/重复话题；含「邀请码 / 双方各得」的小红书文案
  无确认时不通过。
- 正例必须过：`--tags "AI|个人助理"` 返回两话题；干净文案无警告；
  小红书诱导文案显式确认后通过且警告保留；抖音诱导只警告不拦。
- 单测 10 个全绿；`rustfmt --check` 过；本文 markdown lint 过。
- 报错不重复计数（2026-12-31 云端复查补）：诱导词重叠条目只报最长者
  （「双方各得」不再叠加「各得」）；话题错误逐问题只点名一次
  （`#`/逗号不叠加「特殊符号」，同一符号多次只报一次）。均有负例单测。
- 注意：本模块未注册进 `src/lib.rs` 前，PR 的 CI 全绿不代表本模块被
  编译或其单测被 CI 跑过；云端以 `rustc --test` 独立跑通为准，接线后
  以本地 `cargo test pitfall_precheck` 为准。

## 接线点（本地 Hermes 整合时做，云端不碰热文件）

1. `src/lib.rs` 加一行 `pub mod pitfall_precheck;`（热文件单写者：本地）。
2. `src/xhs_package.rs` 的 `normalize_tags` 改走
   `pitfall_precheck::validate_xhs_tags`（保留默认标签与禁词豁免逻辑，
   空列表时回落默认标签），或在其前加一道校验并把话题列表写进
   dry-run 回执。
3. 打包/预演阶段对标题+正文跑 `precheck`，`warnings` 进确认包与
   回执，`errors` 非空 dry-run 不通过；小红书显式确认的记录字段
   与回执词表对齐（词表是热文件，本地定名）。
4. 本地跑 `cargo test pitfall_precheck` 与 merge-gates，真实草稿
   验收一次（不真发），接线日期回写试点台账；一周内接线是试点
   通过标准之一。

接线记录：2026-12-31 本地接线完成（PR #754 内补交接线提交）：
`src/lib.rs` 注册模块；`xhs-package` 的话题校验改走
`validate_xhs_tags`（逗号分隔直接拒绝并提示 `|` 格式），照片包与
视频包都对标题+正文跑 `precheck`，`errors` 非空时 `overall_passed`
为 false 且进 `blocking_reasons`/`failure_hint`，`warnings` 与
`inducement_confirmed` 写进 `compliance.json` 与每篇 `checks.json`；
新增 `--confirm-inducement-risk` 显式确认；`xhs-publish` 预演重跑
预检（`pitfall_errors` 非空 dry-run `passed=false`），`--execute`
在碰浏览器前硬拒并提示确认标志。真实草稿
`output/20261230-muse/xhs-src-v2` 验收：干净文案过；含「邀请码/
邀请链接/双方各得」未确认被拦（包 `overall_passed=false`，
`xhs-publish` 预演拒绝并给出逐条原因）；加确认后通过且三条警告
保留在预演报告里。本地测试：`pitfall_precheck` 10/10、
`xhs_package` 44/44、`xhs::tests` 55/55。

## 审查预留

低风险档（纯校验、不接执行路径）：预留 0.25 小时。云端 PR 占
审查产能额度，队列触顶时不开 PR、先备好待投（见试点台账）。
