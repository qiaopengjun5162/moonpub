# 2026-12-25 自媒体 Skill 参考与 humanize 标点修复

**上下文**：用户发来陈发财（@Chenfacai0）的 X 帖链接 `https://x.com/Chenfacai0/status/2136227928425861453` 并说「继续」。帖子实测 18 个自媒体 Skill 挑出 6 个。需要先核实帖子内容、星标与许可证，对照 MoonPub 能力决定吸收什么，并在实测相关工具时修掉发现的真实 bug。

## 意图

- 提取陈发财原帖正文与配图，用 `gh api` 核对 6 个仓库的真实 star 数与许可证，标清「实测 / 作者自述 / 待核实经验」。
- 评估许可证与平台合规边界，写一份不照抄外部代码的对照参考文档并登记到 `docs/REFERENCES.md`。
- 实跑对照 MoonPub `humanize`（对应帖子第 5 个 Skill `Humanizer-zh`），修掉实测发现的标点残留与套话换皮问题。

## 输入

涉及文件与命令：

- 新增 `docs/MEDIA_SKILLS_REFERENCE_ZH.md`，修改 `docs/REFERENCES.md`
- 修改 `src/humanize.rs`、`src/help.rs`、`README.md`、`README_zh.md`、`docs/COMMANDS.md`、`docs/COMMANDS_ZH.md`
- 修改 `docs/ENGINEERING_LESSONS.md` / `docs/ENGINEERING_LESSONS_ZH.md`、`PROGRESS.md`、本操作记录

```bash
# 提取推文正文与图片（本机 HTTP_PROXY 指向 127.0.0.1:64190，wsrv.nl 报 1034，直连 pbs.twimg.com 正常）
curl -s "https://api.fxtwitter.com/Chenfacai0/status/2136227928425861453"
curl -sL --noproxy '*' -o /tmp/moonpub-x-chen/HaSWngja4AACFX9.jpg https://pbs.twimg.com/media/HaSWngja4AACFX9.jpg
# 仓库元数据核对
for r in trustfuture/simon-skills sakuraoxo-clio/weiyu-vibevideo-skills comeonzhj/Auto-Redbook-Skills \
         Xiangyu-CAS/xiaohongshu-ops-skill op7418/Humanizer-zh charlie947/social-media-skills; do
  gh api "repos/$r" --jq '"\(.full_name) | stars=\(.stargazers_count) | license=\(.license.spdx_id // "NONE")"'
done
# humanize 样文实测（注意 humanize 会原地改写文件）
cargo run --quiet --bin moonpub -- humanize /tmp/moonpub-x-chen/humanize_sample.md
cargo nextest run --all-features humanize
```

前提条件：

- 分支 `fix/humanize-punctuation-residue` 从 `main` = `06ada88` 拉出。
- 本地存在代理环境变量 `HTTP_PROXY`/`HTTPS_PROXY`，下载 X 图片需 `--noproxy '*'`。
- 根目录有并行会话留下的未跟踪目录 `.moonpub/`、`.workbuddy-ai/`，以及并行分支 `feat/wechat-image-ai-declaration`（不碰）。

## 输出

`gh api` 实测（2026-12-25）：`trustfuture/simon-skills` 618 stars / MIT；`sakuraoxo-clio/weiyu-vibevideo-skills` 623 stars / `NOASSERTION`（README 写明 CC BY-NC-SA 4.0 禁止商用）；`comeonzhj/Auto-Redbook-Skills` 2555 stars / 无 license；`Xiangyu-CAS/xiaohongshu-ops-skill` 2733 stars / 无 license；`op7418/Humanizer-zh` 25591 stars / MIT；`charlie947/social-media-skills` 5023 stars / MIT（实测其 `hook-generator` 是 LinkedIn 两行 ≤40 字符钩子，不是小红书通用模板）。

`humanize` 样文修复前输出：

```text
在这个时代，我们不难发现，AI 工具无疑是一把双刃剑。它不仅能够提升效率，更重要的是帮助创作者。总的来说，！
```

修复后输出：

```text
humanized /tmp/moonpub-x-chen/humanize_sample.md
AI 工具无疑是一把双刃剑。它不仅能够提升效率，更重要的是帮助创作者。
```

`cargo nextest run --all-features humanize` 首轮 13 tests run: 12 passed, 1 failed（新测试里断言 2 空格列表缩进保留失败），修好后 13/13 PASS。

## 解释

`总的来说，！` 不是偶发字符编码问题，而是确定性规则顺序与边界缺失：`未来可期` 被 `out.replace(p, "")` 删掉了，但它前面的逗号和末尾的感叹号不在删除范围内；而阶段 2 又把 `总而言之` 换成了 `总的来说`，最终 `collapse_punctuation` 不认识 `，！` 组合，就拼出了 `，！`。另外 `humanize` 没有在最后跑一遍清理，所以阶段 6 破折号换成逗号产生的 `，，` 也不会被合并。

许可证层面，MoonPub 以 MIT 开源且可商用分发，因此 CC BY-NC-SA 4.0（含 NC/SA）与无 license 文件（默认保留所有权利）的仓库只能吸收高层思路、独立实现，不能复制代码/CSS/提示词正文进仓。平台层面，「自动发布小红书」「评论/私信托管」与 MoonPub 的人工确认和合规红线冲突，不引入。

## 问题

> 现象：首轮新增回归测试 `final_cleanup_runs_after_dash_reduction_and_per_line` 失败：期望保留两空格列表缩进的列表项（行首两个 ASCII 空格），实际输出只剩一个前导空格。

## 怎么解决的

1. 试把期望改成单空格？否——行首两个空格在 CommonMark 里是缩进，吃掉一个空格是旧 `collapse_punctuation` 全局替换双空格为空格的副作用，不该顺着 bug 改断言。
2. 把空格折叠移到提取 `indent`（行首空白前缀）之后，只对去掉缩进后的正文 `core` 做 `  ` → ` ` 折叠；再跑 `cargo nextest run --all-features humanize`，13/13 全绿。
3. 参考文档写作前先查许可证与 SKILL.md 原文，没把帖子宣传照单全收：识别出第 6 个 Skill 实为 LinkedIn 向、第 3 个「自动发布」宣传与小红书合规冲突、第 2 个涨粉数字属作者自述未核实。

## 证据

- 实现提交：`950c616`（分支 `fix/humanize-punctuation-residue`，PR 号与 CI run 结果见合并后的 PR 记录）
- `evidence.sh record`：3456 passed / 2 skipped，行覆盖 83.25%，源码哈希 `718ca923…`，录制于 `2026-12-25T15:16:24Z`
- 实测命令：`gh api repos/<owner>/<repo>`（星标与 license）、`cargo run --quiet --bin moonpub -- humanize ...`（原地改写样文）
- 参考文档：`docs/MEDIA_SKILLS_REFERENCE_ZH.md`
- 复算命令：`cargo nextest run --all-features humanize`、`./scripts/lint-docs.sh --changed`

## 能写成什么

- 《实测了 18 个自媒体 Skill，真正能打的 6 个》类文章的「核实派」续篇：星标、许可证逐个查一遍，发现两个无 license、一个禁止商用、一个其实是 LinkedIn 工具。
- 去 AI 味工具的边界文章：为什么字符串替换删词会把「未来可期！」变成「，！」，以及为什么不能把「总而言之」换成「总的来说」就算去 AI 味。

## 还有没解决的

- MoonPub `humanize` 仍是纯离线字符串规则，不做句式节奏重排，不等于 Humanizer-zh 30 条语义规则的完整能力。
- `card_html` 自研渐变色系、选题建议展示「证据来源 / 风险提示」字段、写作提示词补充 6 个钩子角度这三项仅列为候选小切片，未在本 PR 实现。
- 帖子中的涨粉 / 播放量数字未核实；未在真机上验证任何外部 Skill 的效果。
