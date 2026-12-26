# 2026-12-26 Popost 参考核对与 `extract --blueprint` 落地操作记录

## 意图

用户分享五一同学（@wuyi_ai）关于开源项目 Popost「复制爆款链接做同款视频/图文」的 X 帖并随后说「继续」。在不侵犯第三方许可证、不违背 MoonPub 合规与人工确认红线的前提下：① 核实帖子与仓库真实信息（热度、模板构成、收费口径、许可证）；② 把可吸收的「参考结构 → 槽位 → 换自己内容」工作流落到 MoonPub 刚合入的 `moonpub extract`（#665）上；③ 收尾上一轮因 429 中断的 PR #666（抖音小站参考与包发布硬禁词重扫）。

## 输入

- 推文 `https://x.com/wuyi_ai/status/2136281019330572697`（fxtwitter API 提取全文；含 1 个 2864×1266 演示视频，未下载播放）。
- `PopostAI/popost` 仓库（`gh api` + raw 原文）：`LICENSE`、`NOTICE`、`plugin.json`、`README.zh-CN.md`、`skills/popost/SKILL.md`、`references/{quality-review.md,video-step-1-read.md,video-step-2-structure.md,platform-adaptation.md}`。
- 本仓 `src/extract/{mod,cli,pack,transcript,media,ai}.rs` 与 #665 落地记录。

## 输出

- PR #666（`feat/publish-forbidden-rescan`）rebase 到 `dfd3329` 后重录证据（3511 passed / 行覆盖 83.05%），并修复 `copy_risk.rs` 变动导致的 `mask_html_comment` mutants 排除坐标漂移（第八次漂移，`476:47 → 532:47`），CI `CLEAN ok=5/5` 后 squash 合入 `main`（`20ae21e`），清理 worktree 与分支。
- 参考核对文档 `docs/POPOST_REFERENCE_ZH.md` 并登记 `docs/REFERENCES.md`。
- `moonpub extract --blueprint` 离线功能：
  - 新增 `src/extract/blueprint.rs`（`extract-blueprint/v1`），落盘 `blueprint.json` + `blueprint.md`，`manifest.json` 仅在开启时新增可选 `blueprint` 摘要字段。
  - `ExtractCommand` / `cli.rs` 支持 `--blueprint` 布尔 flag；`src/help.rs` 英文 note 同步。
  - `Cue` 新增 `end_secs` 保留字幕结束标签与 whisper `to`/`end`。
- 同步 `README.md` / `README_zh.md` / `docs/COMMANDS.md` / `docs/COMMANDS_ZH.md` / 双语 `ENGINEERING_LESSONS*` / `PROGRESS.md`。

## 解释（为什么这么取舍）

1. **许可证先行**：Popost 标 `NOASSERTION` 是因为其 `LICENSE` 是修改版 Apache-2.0（`LicenseRef-Popost`），禁止未经授权对外提供托管/SaaS 或商业收益分发衍生软件，§3 强制保留界面品牌，§5 还允许维护者单方改贡献许可条款；`NOTICE` 还指出 GSAP 非开源许可、模板引用第三方 TikTok 图片不授权复用。因此只吸收通用工作流思想，Rust 代码、字段命名、清单与提示文字全部独立编写。
2. **不与 `extract` 重复造轮子**：链接下载/字幕/媒体/AI 脚本拆解已有 `moonpub extract`；缺的是「按参考节奏槽位填新文案 + 知道自己哪里没读懂」的中间产物。做成 `--blueprint` 参数而非新顶层命令，既复用产物目录与 `--json` 契约，也避免抬高命令数与总览行数门禁。
3. **`new_text` 恒留空 + `not_recovered` 显式化**：防止工具默认把原博主文案复制成「改写稿」造成洗稿；无字幕时不假装「原片无人声」，无结束标签时区分「估算」与「未恢复」。
4. **审核清单三段分离**：参考 Popost `quality-review.md`「工程运行 / 画面内容 / 编辑后正确性分开判断」的思想，结合 MoonPub 自身门禁改写成「结构与节奏 / 原创与事实 / 合规与发布门禁」。

## 问题 + 怎么解决的

1. **PR #666 与并行会话冲突 + CI 变异排除死条目**：
   - 开 PR 时并行会话已合入 #664（贴图 AI 声明）与 #665（`extract`），PR 显示 `CONFLICTING`；文档冲突按「两边条目都保留」手工合并，`PLATFORM_RULES_ZH.md` 取上游最新 AI 贴图段并拼入本轮诱导分享后缀。
   - Rebase 后因上游新增 `src/` 代码，`evidence.json` 必须在 rebase 后的提交上重跑 `evidence.sh record`（3511 passed / 83.05%），不能用 rebase 前的 3463 旧记录。
   - CI `test` job 的 `--audit-exclusions` 报 `死条目 1`：我们在 `copy_risk.rs` 加数字规则使 `mask_html_comment` 从 476 下移到 524，`replace + with *` 从 `476:47` 漂到 `532:47`。按 `--list --no-config` 重钉并同步 `docs/TEST_COVERAGE_ZH.md` 第八次漂移记录后全绿。
2. **`Option::is_some_and` 漏报末拍结束未知**：末拍 cue `secs=None` 时 `is_some_and` 返回 false，被单测抓红；改为检查计算后 `beats.last().end_secs.is_none()`。
3. **`Cue` 丢字幕结束时间导致本地 `.srt` 末拍 `end_secs=None`**：不硬改测试去迎合信息损失，而是给 `Cue` 补 `end_secs`（字幕/whisper 解析与渐进合并一并刷新），使末拍精确用上文件自带结束标签，且只在无结束标签时才写「按下一拍起点估算」提示。首轮起点-only 单测因新增该提示从预期 1 条变 2 条未过，核对后确认代码行为正确、更新断言为 2 条。

## 证据

- `gh api repos/PopostAI/popost`：stars=11256、forks=684、license=`NOASSERTION`、language=TypeScript；`LICENSE` §2/§3/§4/§5、`NOTICE`、`README.zh-CN.md` 第 114/321/329/396 行原文。
- 本地测试与 CLI 实跑输出见 `docs/ENGINEERING_LESSONS_ZH.md` 2026-12-26 条目；最终全量测试、行覆盖与 CI 数字以 `PROGRESS.md` 和 `evidence.json` 为准。
- 分支：`feat/extract-blueprint`（独立 worktree `target/wt-extract-blueprint`，未碰主工作区与并行 worktree）；实现提交 `18ea40d`，`evidence.sh record` 一次通过：**3518 passed / 2 skipped**、行覆盖 **83.11%**、`recorded_at=2026-12-26T05:20:20Z`（全量门禁 fmt/clippy/check-clean 3934/28、invariants 89、gates 14、mutants 排除审计 0 死条目均通过）。

## 能写成什么

- 「11k 星爆款复刻神器 Popost 不是标准 Apache：把开源工具搬进 MIT 项目前先读这五段许可证」，讲清「产物归你商用 vs 软件衍生品不能卖/SaaS 化」的区别（不贴未授权代码）。
- 「为什么我们的爆款复刻工具故意把 new_text 留空：拆解爆款最容易滑向洗稿的一步」，讲节拍槽位、`not_recovered` 与内容合规门禁。

## 还有没解决的

- Popost 演示视频未下载观看，其真实复刻质量未实测。
- `--blueprint` 不做逐帧镜头切分与视觉理解，画面层完全依赖人工按 `not_recovered` 核对。
- 蓝图填词后的回填校验（超字数检查、与 `ref_text` 重复度、`copy_risk`/导流扫描）与接入 `cards`/`write` 尚未实现，已列为 `docs/POPOST_REFERENCE_ZH.md` §5 候选切片。
