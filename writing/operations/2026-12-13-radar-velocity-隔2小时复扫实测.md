# 2026-12-13 radar velocity 隔 2 小时复扫实测

**上下文**：`writing/operations/2026-12-13-radar-velocity-落地与冲突-PR-不触发-CI.md` 的「收口」里写着「跳小时实测：仍没做，这一轮也做不了（要真实网络加两小时墙钟）」。这一轮用两个后台定时任务把它做了：每组抓两次、中间隔 2 小时，再跑 `radar velocity` 算增速。本篇关闭那条遗留。

## 意图

验证 `radar velocity` 的两点比较在真实跨小时数据上是否自洽：span 是不是真的 2.0h、增量符号是否合理、哪些条目会被跳过、跳过理由是否说得通。

## 输入

- 两个探针目录，都在 gitignore 的 `target/` 下，不进仓库：
  - A 组 `target/wt-velocity-probe/target/probe-2h/Articles`，关键词 `rust cli tutorial`
  - B 组 `target/wt-velocity-probe/target/probe-2h-b/Articles`，关键词 `AI news today`
- 每组第一次 scrape 后等待约 7187s / 7189s 到 T1，再 scrape 第二次，然后跑 `radar velocity`。
- 前提：真实网络；本机时区 `Asia/Shanghai`，**日志里是 UTC**（+8 才是北京时间）。
- 探针目录 `target/wt-velocity-probe/` 不能删——复算依赖它。

复算命令：

```bash
cat target/wt-velocity-probe/target/probe-2h/run2.log
cat target/wt-velocity-probe/target/probe-2h-b/run2.log
```

## 输出

A 组（`probe-2h/run2.log`，原样）：

```text
[2026-12-13T10:04:14Z] pid=69884 等待 7187s，目标 T1=2026-12-13T12:04:01Z
[2026-12-13T12:04:01Z] 第二次 scrape 开始
scraped 8 samples → target/probe-2h/Articles/.moonpub/trends.jsonl
  · Rust | Build a CLI | Tutorial
  · Code Your Own CLI With Rust
  · Writing a CLI App in Rust! - Part 1
  · Rust Command Line Argument Parsing (A Better Way With Clap)
  · Learn Rust: Build a Word-Frequency Counter CLI Tool
  · Intermediate Rust Programming: Weather CLI Application
  · Building an Awesome CLI Tool with Rust
  · Unreasonably Easy Console Apps in Rust
[2026-12-13T12:04:02Z] scrape 退出码=0
[2026-12-13T12:04:02Z] velocity 开始
velocity · 7 entries compared
  1. +3.0 views/h | views 31561 | total #4 | growing | span 2.0h | Code Your Own CLI With Rust
  2. +2.5 views/h | views 170967 | total #1 | growing | span 2.0h | Unreasonably Easy Console Apps in Rust
  3. +2.0 views/h | views 106779 | total #2 | growing | span 2.0h | Writing a CLI App in Rust! - Part 1
  4. +1.0 views/h | views 1141 | total #7 | growing | span 2.0h | Rust | Build a CLI | Tutorial
  5. +0.0 views/h | views 39680 | total #3 | flat | span 2.0h | Rust Command Line Argument Parsing (A Better Way With Clap)
  6. +0.0 views/h | views 16569 | total #5 | flat | span 2.0h | Learn Rust: Build a Word-Frequency Counter CLI Tool
  7. +0.0 views/h | views 12852 | total #6 | flat | span 2.0h | Intermediate Rust Programming: Weather CLI Application
skipped 2: 2 single snapshot, 0 undated, 0 same-instant
note: 只比较每条热点的最早与最新两次带时间戳的快照；「减速」需要至少三次快照，本轮不判
note: 间隔越短，每小时增量越容易被单次抖动放大——span 那列就是实际间隔，跨小时复扫才稳
[2026-12-13T12:04:02Z] velocity 退出码=0
[2026-12-13T12:04:02Z] trends.jsonl 行数=      16
```

B 组（`probe-2h-b/run2.log`，原样）：

```text
[2026-12-13T10:06:17Z] pid=87364 等待 7189s，目标 T1=2026-12-13T12:06:06Z
[2026-12-13T12:06:06Z] 第二次 scrape 开始
scraped 8 samples → target/probe-2h-b/Articles/.moonpub/trends.jsonl
  · We are close to the point of no return: AI expert
  · Microsoft Issues URGENT Warning About AI
  · Water, food, or electrical cyber disruption possible in next 60 days: Microsoft
  · AI News: 5 Things That Blew My Mind This Week
  · ai cyber war has begun, it's going to get worse before it gets better
  · GPT-6.3 Astra TODAY!?, Gemini 4 Gallium, DeepSeek V5 Incoming, & Claude Sonnet 5.6! AI NEWS
  · The full Bill Gates interview: the AI risks no government is ready for | The Economist
  · Google BLOWS UP the Entire AI Industry With Latest Announcement!
[2026-12-13T12:06:07Z] scrape 退出码=0
[2026-12-13T12:06:07Z] velocity 开始
velocity · 5 entries compared
  1. +10917.5 views/h | views 3266330 | total #1 | growing | span 2.0h | Water, food, or electrical cyber disruption possible in next 60 days: Microsoft
  2. +7709.4 views/h | views 730519 | total #2 | growing | span 2.0h | ai cyber war has begun, it's going to get worse before it gets better
  3. +3177.6 views/h | views 649378 | total #3 | growing | span 2.0h | We are close to the point of no return: AI expert
  4. +1097.3 views/h | views 43960 | total #5 | growing | span 2.0h | Microsoft Issues URGENT Warning About AI
  5. +1048.9 views/h | views 111803 | total #4 | growing | span 2.0h | AI News: 5 Things That Blew My Mind This Week
skipped 6: 6 single snapshot, 0 undated, 0 same-instant
[2026-12-13T12:06:07Z] velocity 退出码=0
[2026-12-13T12:06:07Z] trends.jsonl 行数=      16
```

## 解释

- **span 全是 2.0h**：两次 scrape 的时间戳确实隔了两小时，没有被同秒快照污染（两组都是 `0 same-instant`、`0 undated`）。
- **两组量级差三个数量级**（`+10917.5` vs `+3.0`）：`views/h` 的绝对值依赖平台与话题，**不能跨组比较**，只能组内排序。A 组是 YouTube 教学视频的长尾流量，B 组是 AI 新闻的爆发流量。
- **A 组 3 条 `+0.0 / flat`**：可能是两小时内播放量真的没动，也可能是取整到 0.1 views/h 的结果。span 只有 2 小时时单次抖动会被放大——工具自己的 note 就是这么写的。
- **`skipped 2` / `skipped 6` 全是 single snapshot**：两次抓取之间条目换了一批，这些条目只有一次快照，按设计不参与比较。8 samples 进去只有 7 / 5 条可比，这个比例本身要写进文章，否则读者会以为「8 条都算了增速」。
- **「减速」本轮不判**：`src/radar/velocity.rs` 的模块文档与中英 `COMMANDS` 都写明只做两点比较。

## 问题

> 现象：先 `tail -6 run2.log` 只看到 `skipped` 行，我一度误判「全部只有一次快照、实验没成」；`cat` 全文才看到 `velocity · 7 entries compared` 和非零增量。

## 怎么解决的

1. 判读这类日志只看 `tail` 会漏掉主体，改为 `cat` 全文再下结论；`skipped` 行在文件末尾，不代表前面没有 `compared`。
2. 确认「减速」是已记录的设计边界而不是遗漏（`src/radar/velocity.rs` 模块文档 + 中英 `COMMANDS` 的 `radar velocity` 行为说明）。

## 证据

- 日志：`target/wt-velocity-probe/target/probe-2h/run2.log`（A 组）、`target/wt-velocity-probe/target/probe-2h-b/run2.log`（B 组）。两者在 gitignore 的 `target/` 下，不进仓库。
- 复算命令：见「输入」。
- 关联记录：`writing/operations/2026-12-13-radar-velocity-落地与冲突-PR-不触发-CI.md`（那篇「收口」里的「跳小时实测：仍没做」由本篇关闭）。
- 本篇不改 `src/**`，不涉及门禁与 `evidence.json`。

## 能写成什么

「0 元爆款选题雷达」那篇里「增速怎么算、为什么不能跨平台比」的实测段落：两组真实数字 + span 2.0h + 8 samples 只有 7/5 条可比（8 条 single snapshot 被跳过）。

## 还有没解决的

- 「减速」仍需第三次快照才能判，本轮只有两次。
- 2 小时 span 下 `+0.0 / flat` 与真实停滞无法区分（取整到 0.1 views/h）；要区分得拉长 span 或提高精度。
- 没有截图：两组输出都是纯文本，证据以日志为准。
