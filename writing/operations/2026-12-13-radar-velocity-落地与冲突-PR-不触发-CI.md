# 2026-12-13 radar velocity 落地与冲突 PR 不触发 CI

**上下文**：用户发来 huangserva @servasyy_ai 的「0 元爆款选题雷达」推文，在 AskUserQuestion 里选了「增速机制 + 互动数落地」。上一轮已写完实现（`velocity.rs` / `store.rs` / `scrape.rs` / `import.rs` / `analyze.rs` / `cli.rs` / `radar.rs`）并提交 `6b60f36`。本轮是收尾：跑完变异测试门禁、补齐存活变异体、rebase、推分支开 PR——然后卡在「CI 完全不触发」上。

## 意图

把 `feat/radar-velocity` 推到可合并：变异测试 0 存活、rebase 到最新 `origin/main`、开 PR、5 道 checks 全绿。

## 输入

worktree `target/wt-velocity`，分支 `feat/radar-velocity`，基于 `origin/main` `833bf7c`，领先 3 个提交。

前提条件（事后补验，写记录时才发现）：

```bash
env | grep -c '^WECHAT_'   # → 2
env | grep '^WECHAT_' | sed 's/=.*/=<redacted>/'
# WECHAT_APPID=<redacted>
# WECHAT_SECRET=<redacted>
```

本机 shell **确实导出了真实凭据**，但本轮两次全量 nextest 都没出现联网 panic。查了一下原因：相关集成测试现在自带 `.env_remove("WECHAT_APPID")` / `.env_remove("WECHAT_SECRET")`（`tests/json_error_contract.rs`、`tests/status_contract.rs`、`tests/escape_contract.rs`、`tests/directive_body_contract.rs`、`tests/workspace_path_contract.rs`、`tests/render_syntax_contract.rs` 都有）。`docs/ENGINEERING_LESSONS_ZH.md` 第 33-41 行那条记的是**修复前**父提交 `ad41538` 红、修复后 1549 passed，所以与本轮不矛盾——不是过时结论，是我一开始误读了。

## 输出

**① 变异测试首轮（`./scripts/mutants.sh`，相对 `origin/main` 的改动行）**

```text
抓住 84 / 存活 13 / 超时 0 / 无法变异 12
mutants_exit=1
```

**② 逐条补测试后重跑**

```text
抓住 97 / 存活 0 / 超时 0 / 无法变异 12
mutants_exit=0
```

**③ 全量测试（rebase 后复跑，与 rebase 前一致）**

```text
Summary [  37.203s] 1773 tests run: 1773 passed, 1 skipped
```

**④ PR #351 零 run**

```text
$ gh pr checks 351
no checks reported on the 'feat/radar-velocity' branch
$ gh api "repos/qiaopengjun5162/moonpub/actions/runs?branch=feat/radar-velocity" --jq '.total_count'
0
```

**⑤ 六项排查，全部「正常」**

```text
$ git diff origin/main -- .github/workflows/          # 空（与 main 逐字节一致）
$ gh api repos/qiaopengjun5162/moonpub/actions/permissions
{"enabled":true,"allowed_actions":"all","sha_pinning_required":false}
$ gh api repos/.../actions/workflows --jq '.workflows[] | "\(.name)\t\(.state)"'
audit  active / build  active / daily-health  active / mutants  active / release-please  active / release  active
$ git ls-remote origin refs/heads/feat/radar-velocity
7518cf64bd2ea262ab071fcddf6d368483fb7a8a  refs/heads/feat/radar-velocity   # 与 PR headRefOid 一致
$ gh pr diff 351 --name-only                          # 12 个文件，无 .github/workflows/
$ gh pr view 351 --json isCrossRepository             # false，作者是仓库 owner
```

**⑥ 定位用的对照（唯一有效的判据）**

```text
$ git ls-remote origin 'refs/pull/351/*'
7518cf64bd2ea262ab071fcddf6d368483fb7a8a  refs/pull/351/head     # 只有 head，没有 merge

$ git ls-remote origin 'refs/pull/353/*'
db4d47ecd27c6f44aa5acdf98127ce6a5d4cc2ec  refs/pull/353/head
822d6709ff46b094b0a063ad0dbc6eed100c7a73  refs/pull/353/merge    # 有 merge
# #353 创建 08:36:03 → run 08:36:07（4 秒）
```

**⑦ rebase 消冲突后，预测被证实**

```text
$ gh api repos/qiaopengjun5162/moonpub/pulls/351 --jq '{mergeable,mergeable_state}'
{"mergeable":true,"mergeable_state":"blocked","number":351}
$ git ls-remote origin 'refs/pull/351/*'
97ea7051a47b7a20deb482a7db8e59a70a986ee0  refs/pull/351/head
4044edeb9b540cc234f11e706b88009105012486  refs/pull/351/merge   # 出现了
$ gh api "repos/.../actions/runs?branch=feat/radar-velocity" --jq '.total_count'
1                                                              # 0 → 1
```

## 解释

**13 条存活变异体全部是真实覆盖缺口，没有一条是等价变异。** 逐条对应的缺口：

- `run_radar` 整函数替换成 `Ok("xyzzy")` 存活——各子命令实现都单独测过，却没有一个测试跑过那层 match。
- `now_epoch_secs` 换 `Some(0)` / `Some(1)` 存活——原测试只断言 `is_some()`，恒定值会让所有样本落进同一秒、被 velocity 整批归到 `same-instant`，增速榜永远为空。
- `t1 - t0` 改 `t1 + t0`、`/ hours` 改 `* hours` 存活——其余用例起点都是 epoch 0、间隔恰好 1 小时，差与和、除与乘同值。
- `pairing_key` 的空白 url guard 存活——空串被当成一个真实链接，同标题的两条配不上、不同标题的两条被错配成一条假的增速。
- `total_key` 整函数换常量的 6 条存活——原测试只断言输出里同时存在 `#1` 与 `#2`，名次退化成「按增速榜顺序 1、2、3」照样绿。
- `youtube_views` 的 `||` 改 `&&` 存活。

**最后这条我一开始判错了**，准备当等价变异写进 `exclude_re`。用 `rustc` 单独编译探针实测：

```text
"+12".parse::<u64>()  == Ok(12)      // u64::from_str 接受前导 +
"-12".parse::<u64>()  == Err(InvalidDigit)
"12 ".parse::<u64>()  == Err(InvalidDigit)
```

所以它**不是**等价变异：放宽那道前置判断会让带符号的文本被当成精确播放量写进 `views`。补了 `+12次观看` / `+1,136次观看` 两条拒绝用例。

**CI 不触发的根因**：`build.yml` 是裸 `on: pull_request`，GitHub 为该事件准备的是 PR 的 **merge ref**（`refs/pull/N/merge`）。#351 自 08:13:05Z 创建起就是 `mergeable: false / dirty`，生成不出 merge commit，于是没有 merge ref，workflow 无从调度。

**中途还有一次坐标漂移**：本分支在 `src/radar/scrape.rs` 插入 `youtube_views`（约 +35 行），打漂了 main 上 #348 刚重钉的 9 条 `exclude_re` 里的 6 条。cargo-mutants 对失配**不报任何错**，只是让本该排除的变异体重新出现、被报成「存活」。

## 问题

> **现象 1**：PR #351 创建后一个 run 都没有，`gh pr checks` 报 `no checks reported`；而同一时段 `fix/release-pr-content-gate`（08:23:55）、`release-please`（08:27:19 / 08:36:07）的 `pull_request` run 都正常跑完。
>
> **现象 2**：变异测试 13 条存活，其中一条我差点当成等价变异排除。
>
> **现象 3**：`exclude_re` 坐标被自己的插入静默打漂，6 条失配，cargo-mutants 不报错。
>
> **现象 4（自查）**：我用 `wc -l` 数 `mutants.sh --list` 输出得 555，脚本自己用 `grep -c '^src/'` 得 552——差 3 是脚本的 3 行头部。

## 怎么解决的

**现象 1（走死的路也要写下来）：**

1. 查 `.github/workflows/` 与 main 的差异 → 空。**没定位**。
2. 查 `actions/permissions` → `enabled: true`、`allowed_actions: all`。**没定位**。
3. 查 6 个 workflow 的 state → 全部 `active`。**没定位**。
4. 查远端分支 SHA 与 PR `headRefOid` → 一致。**没定位**。
5. 查 PR 改动文件是否含 workflow → 不含。**没定位**。
6. 查是否 fork / 作者 → 同仓库、owner 本人。**没定位**。
7. 换成 `refs/pull/N/merge` 的存在性对照（#351 vs #353）→ **定位**。缺 merge ref 的那个零 run，有 merge ref 的 4 秒出 run。
8. 按这个根因做预测并验证：rebase 消冲突 → merge ref 出现 → run 数 0 → 1。**预测成立**。

前六步都是排除法——它们只能证明「不是它」，证明不了「是它」。真正管用的只有第 7 步那个行为不同的对照样本。

**现象 2**：不写 `exclude_re`，逐条补测试；对我误判的那条先用 `rustc` 探针实测 `u64::from_str` 的行为，再决定补测试而不是排除。

**现象 3**：按 `--list` 的真实输出重钉 6 条（`800:15`→`835:15`、`784:55`→`819:55`、`585:18`→`620:18`、`605:48`→`640:48`、`619:60`→`654:60`、`623:28`→`658:28`），注释里引用的 `784:55` / `784:31` 同步改成 `819:55` / `819:31`。**两个方向都验**：

- 6 条**完整排除项**（含变异描述，不只是坐标）在 `--list` 里各出现 0 次 → 排除生效。
- 同坐标的 **9 条兄弟变体仍在**（`835:15` 的 `==` / `>`、`819:55` 的 `-`、`620:18` 的 `==` / `>`、`640:48` 的 `-`、`654:60` 的 `/`、`658:28` 的 `==` / `<`）→ 没排宽。

只看坐标会误判：重钉后这 6 个坐标在 `--list` 里仍出现 9 次，若当成「没排上」就会去改一份本来正确的配置。

**现象 4**：改用脚本同口径 `grep -c '^src/'`。差值 6 仍然成立（头部队数相同），所以「正好 6 条失配」的结论不受影响，但绝对值写进文档就是错的。

**rebase 的冲突解法**：两个提交都在 `PROGRESS.md` 末尾撞车。第二个冲突用两 stage 逐字节比对判定——末行相同（2657 字符），差异只在 ours 多出的 2 行正是 main 新条目，所以取 `ours`。

## 证据

- 提交（#351）：`fc670ea` feat / `251f679` test / `97ea705` chore(mutants)；merge `3de37c7`
- 提交（#355）：`b75eca3` docs(lessons)；merge `55904c4`
- CI run：#351 `49089780849`（coverage 1m11s / test 1m17s / windows-smoke 2m11s / msrv 22s / secret-scan 9s，全绿）；#355 `49091452201`（全绿）
- 数字绑定的是哪棵树：**1773 passed / 1 skipped 是在 `97ea705` 那棵树上测的**（已合入 `3de37c7`）。写记录时复核 `git diff --stat 97ea705 ffea9c7 -- src/` 为空，即当前 main 的 `src/` 与之逐字节相同。
- 复算命令：

```bash
# 变异体条数（脚本同口径，不是 wc -l）
./scripts/mutants.sh --list --module radar 2>/dev/null | grep -c '^src/'    # → 552

# 6 条完整排除项应为 0、同坐标兄弟变体应仍在
./scripts/mutants.sh --list --module radar 2>/dev/null > /tmp/mlist.txt
grep -c 'scrape.rs:835:15: replace < with <= in find_open_tag' /tmp/mlist.txt   # → 0
grep 'scrape.rs:835:15' /tmp/mlist.txt                                          # 兄弟变体仍在

# 冲突 PR 有没有 merge ref
git ls-remote origin 'refs/pull/<N>/*'
```

## 能写成什么

接 `writing/articles/08-九次发版零个job.md`（已发布：「MoonPub 自动发稿，检查却从没跑过」）那条线——那篇讲的是**发版 PR 的 `jobs=0`（被扣住）**，本轮是**冲突 PR 根本没有 merge ref、workflow 从未被调度**。同一个「检查没跑」主题下的两种不同根因，读者最想抄的就是「先看 merge ref，别先查 CI 配置」这一步。

另一条线是变异测试：`total_key` 那 6 条常量变异体说明「断言输出里同时存在 #1 和 #2」这种测试等于没断言——可以并进覆盖率/变异测试那篇（06）。

## 还有没解决的

- **跨小时复扫的增速数值至今没实测。** 上一轮真实二进制只连抓两次、间隔约 5 分钟，16 行里 6 条按 URL 配对成功、Δ 全为 `+0.0 views/h`。推文承诺的是「隔 2 小时复扫」，那个尺度的数值还没人验过。
- **「已减速」做不了**：需要至少三次快照，本轮只做两点比较，不声称能判减速。
- **推文的「缺发布时间或超 48 小时不进池」在 YouTube 搜索页做不到**：实测 `publishedTimeText` 只有月/年粒度（1 个月前 ~ 5 年前）。
- **#355 的 lessons 条目有个小缺口**：它写了「按 `cargo mutants --list --module radar` 的真实输出重钉」，但没写清本轮用的是 `./scripts/mutants.sh --list --module radar`（脚本转发成文件范围，合法），而 `docs/ENGINEERING_LESSONS_ZH.md` 第 332 行早已警告**裸 `cargo mutants --list --module <path>` 不是合法组合、只打 Usage 并以 0 退出**（这句现已补正：实测自身 exit=1）。两种写法都能被读成「用了非法组合」，下一个人可能照着裸命令去验而得到无效结论。
- **`refs/pull/N/merge` 缺失是否必然导致 `on: pull_request` 不调度**，只在本仓库 #351 / #353 这组对照上验过，没做跨仓库验证。

## 收口（2026-12-13 后续）

上面五条逐条核过，现状如下：

- **跳小时实测**：仍没做，这一轮也做不了（要真实网络加两小时墙钟）。已把复现命令与判据写进 `docs/TEST_COVERAGE_ZH.md` 的「无法自动验证的部分」，从「只在聊天记录里」变成「文档里有入口」。**（2026-12-13 后续已做，两组各跨 2 小时，见 `writing/operations/2026-12-13-radar-velocity-隔2小时复扫实测.md`；那条记录也写明「减速」仍需第三次快照。）**
- **「已减速」不做**：确认是**已记录的设计边界**而不是遗漏——`src/radar/velocity.rs` 的模块文档、`docs/COMMANDS_ZH.md` 与 `docs/COMMANDS.md` 的 `radar velocity` 行为说明都写了「只做两点比较、不判减速」。
- **48 小时时效做不到**：同样是已记录边界，中英两份 `COMMANDS` 都写了 `publishedTimeText` 只有月/年粒度。
- **#355 的 lessons 缺口**：已补正——`docs/ENGINEERING_LESSONS_ZH.md` 那条改成脚本版命令并写明脚本把 `--module` 展开成 `--file`；顺带纠正了旧条目「以 0 退出」的错误（实测自身 exit=1，危险的是接管道后 `wc -l` 拿到 0 且管道退出码为 0）。
- **merge ref 跳仓库验证**：仍是边界，已在 lessons 那条里补一句「只在本仓库 #351 / #353 对照验过」，不再只留在这篇记录里。

另外补一个本轮自查出来的口径问题：`--list` 列的是**当前工作树的源码**，同一条命令在干净树（`a426ef6`）上是 552，在主工作区那棵树上只有 418——那棵在 `codex/bili-image-post-metadata` 分支上，`src/radar` 相对 origin/main 落后很多（`velocity.rs` 整个不存在、`scrape.rs` 差 981 行），`.cargo/mutants.toml` 与 `src/radar/scrape.rs` 还带着别的会话的未提交改动。计数类证据必须写清绑定哪棵树、哪个分支、工作区是否干净。

---

<details>
<summary>当天提交（自动抓取，供参考，可删）</summary>

当前分支：`docs/journal-radar-velocity`　未提交改动：0 个文件

- `ffea9c7` docs(release): record v0.4.51 release, asset smoke and the first real interception (#354)
- `55904c4` Merge pull request #355 from qiaopengjun5162/docs/lessons-conflict-pr-no-ci
- `b75eca3` docs(lessons): 记录冲突 PR 不触发 pull_request 与 exclude_re 坐标静默漂移
- `3de37c7` Merge pull request #351 from qiaopengjun5162/feat/radar-velocity
- `97ea705` chore(mutants): 重钉本分支插入 youtube_views 后漂移的 6 条 exclude_re 坐标
- `251f679` test(radar): 补齐变异测试抓到的 13 个存活变异体
- `fc670ea` feat(radar): 新增 radar velocity 增速榜并把 YouTube 播放量落成结构化 views
- `de9c35c` chore(main): release 0.4.51 (#349)
- `015e8be` fix(gates): refuse release PRs that publish nothing new (#352)
- `833bf7c` docs(progress): record v0.4.50 release, behavior-level smoke and the phantom 0.4.51 PR (#350)
- `2d0f068` chore(main): release 0.4.50 (#346)
- `21db721` chore(mutants): re-pin 9 drifted exclude_re coordinates, re-record evidence (#348)
- `9da62d7` docs(release): record four tag-route runs and correct the false-release-PR verdict (#347)
- `340c9e3` Merge pull request #345 from qiaopengjun5162/feat/radar-platforms
- `1f749b6` feat(radar): 新增 v2ex 与 github-search 两个读取入口
- `39384c1` chore(main): release 0.4.49 (#342)
- `d4ea407` chore(evidence): re-record for main after #340 so the 0.4.49 gate can pass (#344)
- `8aad46a` Merge pull request #343 from qiaopengjun5162/feat/ai-style-brief
- `1629505` feat(ai): 草稿提示先判断再动笔，未决问题落 frontmatter
- `008725c` Merge pull request #340 from qiaopengjun5162/feat/xhs-keywords-intent

</details>
