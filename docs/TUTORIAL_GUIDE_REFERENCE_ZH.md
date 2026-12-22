# 《图文教程制作指南》吸收记录

本文件记录 moonpub 从用户 2026-12-22 提供的离线指南《图文教程制作指南》里吸收了哪些
方法、落在哪、以及哪些没有移植。只取方法，未搬原文代码；原始 HTML 不进仓库。

## 已吸收并落地的部分

| 指南里的方法 | 落地位置 | 行为 |
| --- | --- | --- |
| 劝退词：「显然」「很简单」「直接操作即可」「自行研究」 | `src/tutorial_lint.rs` | `preflight` 的 `tutorial_lint` 检查命中即 warn |
| 含糊写法改成可照做的句子 | `src/tutorial_lint.rs` | 扫「等待安装完成」「修改配置文件」「运行一下」「看看有没有报错」「如果连不上」「根据实际情况」「按实际情况」 |
| 验证写成看得见的结果 | `src/tutorial_lint.rs` | 扫「确认配置成功」「确认成功」「确认无误」「验证成功」 |
| 图注连续编号，避免会随排版漂移的指代 | `src/tutorial_lint.rs` | 扫「如下图」「上图」「下图」「见上图」等；「见图 1」放行 |
| 占位符发布前替换 | `src/tutorial_lint.rs` | 扫正文里成对的【…】占位符；不闭合的括号不报 |
| 一步一事、步骤从 1 连续编号 | `src/tutorial_lint.rs` | 步骤标题编号跳号时报 `step-numbering`，并指出「应为 N」 |
| 每步写清「预期结果 / 没看到怎么办」 | `src/tutorial_lint.rs` | 步骤段内没有预期或兜底标记时报 `step-missing-expectation` |
| 有步骤就要有「常见问题与排错」 | `src/tutorial_lint.rs` | 有步骤却缺排错/常见问题/FAQ/故障类标题时报 `missing-troubleshooting` |
| AI 写教程的提示规则 | `src/ai_brief.rs::PRE_WRITE_BRIEF` 第 7 条 | 追加到 `write` / `draft-from-inbox` 的 user prompt |
| 可复制的 Markdown 教程骨架 | `src/draft.rs::tutorial_article_template`、`moonpub new <title> --template tutorial` | 定位公式 + 预计耗时/难度/更新时间/适用版本 + 完成后你会得到什么 + 适用对象与前置条件 + 带图与预期/兜底的分步 + 三列排错表 + FAQ + 附录 |

## 落地边界

- `tutorial_lint` 只在 `preflight` 里跑，且**只警告不拦**：命中不会让 `passed` 变
  `false`，也不会让 `--strict` 退出非零。判据是启发式关键词，正常行文里也可能合法，
  把文案建议做成硬门禁只会让真问题被噪音淹掉。
- 只对教程类文章生效：标题或标签含「教程 / tutorial / howto」，或正文有「步骤 N」
  标题、`:::steps` 块；普通随笔/观点文整篇记为 `skip`，不制造噪音。
- 扫描跳过 frontmatter、围栏代码块、行内代码、链接目标与 HTML 注释；命中位置写成
  `body:L<行号>`，行号按去掉 frontmatter 后的正文计。
- `new --template` 只有 `default` 与 `tutorial` 两个值；拼错的名字与重复的
  `--template` 都会报错，不静默退回默认模板。

## 未移植的部分与理由

- 截图框选、箭头与序号标注工具：指南给的是人工标注建议，moonpub 不内置图像编辑器；
  封面/卡片/图片链路已有自己的通道与判据，再加一套截图标注会越出「发布工作台」边界。
- 离线 HTML 交互勾选清单：属于独立的教学页面形态，不是 moonpub 产出的文章/发布包。
- 挤眼测试、手机端人工校对：无法可靠机检，仍需作者自己完成；`tutorial_lint` 只管
  能说清楚规则的文本信号。
- 八模块骨架中的全部字段不是硬性要求：`tutorial_lint` 只检查有步骤时的预期/排错，
  不强制每篇教程都写 FAQ 与附录——那两个小节在 `--template tutorial` 骨架里给出
  位置，作者可按需删改。

## 验证入口

```bash
cargo nextest run --all-features -E 'test(tutorial_lint) or test(preflight) or test(draft) or test(cli) or test(help) or test(ai_brief) or test(module_boundaries)'
moonpub new "示例教程" --template tutorial
moonpub preflight Articles/drafts/示例教程.md
```

## 相关文档

- `docs/COMMANDS_ZH.md` / `docs/COMMANDS.md`：`new --template` 与 `preflight` 的
  `tutorial_lint` 说明
- `docs/REFERENCES.md`：参考来源登记
