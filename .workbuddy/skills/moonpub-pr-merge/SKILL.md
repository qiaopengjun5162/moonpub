---
name: moonpub-pr-merge
display_name: PR 冲突收口助手
description: Resolve merge conflicts and deliver a moonpub PR from an isolated worktree without tripping the ratchets or racing concurrent sessions. Use when the user says "解决冲突" with a PR link, asks to rebase/merge origin/main into a feature branch, or when a PR shows CONFLICTING. Encodes the reusable disciplines absorbed from LayerFS's develop-in-layerfs skill (freshness, one-writer-per-branch, guard every write, never force) plus moonpub's local gate list and the four ratchet numbers that must be re-measured on the merge tree.
description_zh: 在隔离 worktree 中把 origin/main 合进 moonpub PR 分支、解冲突、在合并树上实测四类账面并跑全部门禁，推送前复核远端 head 不被并发覆盖；用户明确要求时按 Conventional Commits 提交、等 CI 全绿 squash 合并并清理 worktree。
version: 1.0.0
agent_created: true
---

# moonpub PR 冲突收口

把 `origin/main` 合并进 PR 分支、解冲突、跑门禁、推送。目标只有一句：**推送出去的 head 在最新 main 上 `MERGEABLE` + `CLEAN`，且不覆盖任何并发会话的提交。**

## 为什么需要这份 skill

`just check` 现已通过 `clean` 依赖跑 `check-clean.sh`（含 `--selftest`），CI 的 `test` job 同样跑；#401 和 #408 两次本地全绿、CI 打回，就是当年漏了这一项。本 skill 的门禁清单仍由 `scripts/merge-gates.sh` 固化，不要凭记忆挑着跑。

## 吸收自 LayerFS 的纪律（只取可迁移的通用部分）

来源：`develop-in-layerfs/SKILL.md`（Ephemeral-AI-Lab/layerfs，2026-12-13）。LayerFS 本身是一套 agent 文件系统，代码不可移植；可移植的是它对**并行 agent + 反复构建**的纪律。逐条映射到 moonpub：

| LayerFS 纪律 | moonpub 落点 |
| --- | --- |
| One writer per Branch，工作只通过 merge 汇合 | 每个 PR 一个隔离 worktree，主工作区那批 WIP 一律不碰 |
| 挂载/沙箱是一次性的，未提交的工作会随它消失 | 隔离 worktree 里的编辑尽快提交；会话中断后 worktree 被清理就全丢 |
| 复用构建产物前先做 freshness；变更后 touch 再构建 | 合并后所有门禁**在合并树上重跑**，不沿用合并前的测试结果；evidence 同理（见下） |
| 每次 write 都要 guard，write 后要确认落地 | 每次 `git push` 前后都 `gh pr view <n> --json headRefOid` 复核远端 head 未变 |
| Exit 3 = 结果未知，先读状态再重试 | 门禁失败先读完整输出判断根因，不要盲目重试或 `--bless` 换绿 |
| Deliver onto latest main，never `--force` | 用 `git push origin HEAD:<branch>` 快进；被拒绝说明远端已变，重查而非强推 |
| 每份报告点名所用构建 | 提交信息/汇报里写清合并基点、实测数字、测试数 |

**明确不吸收**：LayerFS 的 Store/Branch/Workspace 模型、`--caller` 调用协议、Sandbox/overlay 机制——它们是该工具特有的耦合，moonpub 用的是 git worktree。

### 两条对 Rust 特别有价值的细节（来自 `examples/rust-layerfs.md`）

- **freshness（新鲜度）**：合并/切换分支后，被改动文件的 mtime 可能看起来比构建产物旧，cargo 按文件时间判断就会拿陈旧产物当新的。解法是把变更文件 `touch` 一遍再构建。moonpub 的对应场景：合并树里所有门禁必须重跑，且不同构建配置不能混用同一 target（LayerFS 实测 `cargo build --tests` 与 `cargo test --no-run` 在同一挂载上差 5 秒 vs 435 秒）。
- **test tiers（分层测试）**：别缩小构建，只缩小运行——构建始终按 main 那套命令做（`cargo nextest run --all-features --no-run`），改动后先跑单个测试可执行文件，只在 main 前进后跑全量。moonpub 的合并场景特殊：冲突改变了账本/索引，门禁本来就跑全套 nextest，这条主要用于日常开发而非合并收口。

## 标准流程

### 0. 侦察（先做，别急着动手）

```bash
cd <主工作区>
git fetch origin --quiet
git rev-parse --short origin/main                       # 合并基点
gh pr view <n> --json number,title,state,mergeable,mergeStateStatus,headRefName,headRefOid,baseRefName,baseRefOid
gh pr checks <n> 2>&1 | head -8
git status --short                                     # 记住主工作区 WIP 数量，收尾要对齐
```

### 1. 隔离 worktree

```bash
git worktree add -q target/wt-<n> -b pr<n>-fix <PR-head-sha>
cd target/wt-<n>
git merge --no-commit --no-ff origin/main
git diff --name-only --diff-filter=U                    # 冲突文件清单
```

主工作区绝不动。worktree 建在项目 `target/` 下（已被 gitignore）。

### 2. 解冲突：判断性质再动手

- **同一段的两个版本**：取上游（main）版本，保留 PR 独有增量。典型：`src/cli.rs` 的 `parse_*` 重构、平台限制常量、具名常量。
- **各自新增的两段内容**：取并集，按上下文顺序拼接，段间恰好一个空行。典型：`PROGRESS.md`、架构文档补记。
- **纯账面数字**：不取任何一侧，在合并树上实测重算（见下节）。

解完立刻 `grep -rn '^<<<<<<<\|^>>>>>>>\|^=======$' <改动文件>` 确认无残留标记。

### 3. 跑门禁（一条命令）

```bash
./scripts/merge-gates.sh        # 在当前 worktree 跑全套，输出 PASS/FAIL 表
```

它覆盖：unmerged 文件、冲突标记、fmt、clippy、nextest、check-invariants、check-gates、**check-clean**、check-actions、`git diff --check`、lint-docs（环境缺 markdownlint 时只 WARN）。任何一项 FAIL 都不要推送。

### 4. 追平 main（并发会话可能在合流期间又推进了）

```bash
git fetch origin --quiet
git rev-parse --short origin/main
```

- 若 main 已前进：看新提交改了什么。若触及你刚解的文件 → 再合并一次、重跑门禁；若只改 `evidence.json` 等不冲突的文件 → 直接 `git merge --no-commit --no-ff <new-main>` 收进来。
- 反复追平是正常的（#402/#405 各追了三轮），不要因为"怎么又冲突"而烦躁。

### 5. 推送（只做快进）

```bash
# 推送前复核：远端 head 必须仍等于你开始时的 PR head
gh pr view <n> --json headRefOid
git push origin HEAD:<branch>
```

远端 head 变了 → 说明并发会话抢先推了。先查它改了什么、是否与你的改动等价（#401 就撞过，对方已等价修复），等价就丢弃你的重复提交；不等价就基于新 head 重做。**绝不 `--force`。**

### 6. 收尾

```bash
gh pr view <n> --json mergeable,mergeStateStatus        # 应 MERGEABLE
gh pr checks <n>                                        # 应全绿 → CLEAN
git worktree remove --force target/wt-<n>
git branch -D pr<n>-fix
git worktree prune
git status --short                                      # 与主工作区 WIP 数量对齐
```

**默认不点合并按钮**——留在 CLEAN 状态作为判断节点，留给用户。若用户明确说了「提交 / 合并」（或任务本身就要求合并），则用 Conventional Commits 提交、推送、等 `gh pr checks <n>` 全绿后 `gh pr merge <n> --squash --delete-branch`；分支被 worktree 检出的时候 git 不会自动删本地分支，需要先 `git worktree remove --force target/wt-<n>` 再 `git branch -D pr<n>-fix`（合并后本地 worktree 分支以 `git diff --stat` 核对与会话提交一致）。

## 四类账面：必须在合并树上实测，绝不手抄任何一侧

合并 tree 同时含两侧命令/守卫，任何一侧的数字都不对。原则是**直接跑对应检查 → 读它报出的实测值 → 写回真实值 + 写清 why**。绝大多数门禁（check-clean、help overview 测试、红线索引测试）都直接报实测值，不用「临时设 0 → 跑 → 改回」那一套；只有极个别断言不报实测值时才临时设小。不要用 `--bless`（它的正当用途是拆完降账面，不是抬高账）。

### A. `src/help.rs::overview_fits_on_one_screen`

```bash
# 临时把 assert!(lines <= N) 改成 assert!(lines <= 0)
cargo nextest run --all-features --lib overview_fits_on_one_screen 2>&1 | grep 'overview grew'
# 读出 "overview grew to N lines"，写回断言 N，并更新注释点名新增的命令
```

### B. `clean.toml`（最易漏，CI test job 直接卡）

**直接跑门禁读它的报错，不要临时设 0。** `check-clean.rs::audit_one` 本来就打印「`账面 X、实测 Y（涨了/降了）`」和「`未登记 clean.toml`」——实测值白送，绕一圈设 0 反而会踩 why 长度下限被拒（#405 就踩过）：

```bash
./scripts/check-clean.sh 2>&1 | tee target/clean.out
# 报错形如：
#   src/app.rs::run 的 lines 账面 1036、实测 1068（涨了）：涨了必须继续拆…   ← 写回 1068
#   src/cli.rs::parse_command 的 lines = 398 超过上限 100，且未登记 clean.toml  ← 新债，加 [[debt]] + why
#   [[debt]] 登记的 X 在源码里不存在                                        ← 销账
```

写回时：账面填报错里的「实测」值，why 末尾追加本次来源与「合并树实测值，非任一侧账面」。**不要 `--bless`**——它会自己改账本，正当用途只有「刚拆完把账面降下来」。

常见目标：`src/app.rs::run`（每加一条命令分发 arm 就涨）、`src/cli.rs::parse_command`（每条 dispatch arm）。#402 还暴露过分叉自 clean.toml 引入前的老分支从没登记过债。

### C. `AGENTS.md` 红线索引 vs `docs/ARCHITECTURE_BOUNDARIES_ZH.md`

条数按 `tests/doc_version_contract.rs` 的算法算（每个 `##` 标题节下、顶层 `-` 列表行计数），字节数 `wc -c`：

```bash
awk '
  /^## / { title = $0; sub(/^## /, "", title); sections[++n] = title; count[n] = 0; next }
  /^- / { if (n) count[n]++ }
  END {
    total = 0
    for (i = 1; i <= n; i++) { printf "%s: %d\n", sections[i], count[i]; total += count[i] }
    printf "总条数: %d\n", total
  }
' docs/ARCHITECTURE_BOUNDARIES_ZH.md
wc -c < docs/ARCHITECTURE_BOUNDARIES_ZH.md   # 字节数（写回 AGENTS.md 的 M 字节）
# 同时核对每个分节数是否与 AGENTS.md 每节 "（K 条）" 一致
```

写回 AGENTS.md 的 `共 N 条、M 字节（`wc -c`）` 一行。两侧数字通常都不对。

### D. `invariants.toml` id 撞号

```bash
grep -n '^id = ' invariants.toml             # 看是否有重复/缺口
./scripts/check-invariants.sh                # 报不连续即红
```

撞号时**后合入者抬号**（#403 画框守卫撞 #405 YouTube 的 66 → 画框抬为当前最大 +1）。抬号前先查条目 why/title 里有没有硬编码自身 id，以及**全仓文档对该 id 的叙述性引用**（`grep -rn 'id=66' --include='*.md'`）——抬号后同步这些引用，否则文档与账本脱节。

⚠️ 教训：#405 第一次把末尾三条全抬号，结果缺 64/65，被 check-invariants 当场抓住。真正的问题只是单个 66 重复。改完一定复跑检查。

## 中文写作校验（手改中文后必做）

形近字坑真实发生过（"手抄"被写成形近字，typos 钩子没拦住）。自查时用码点构造那个字，别在文档里写出它本身，否则自查会命中文档自己：

```bash
grep -c $'\xef\xbf\xbd' '<file>' || true                     # U+FFFD 替换字符，应为 0
LC_ALL=C grep -n "$(printf '\346\213\261')" '<file>' || true  # 形近字 U+62F1，应无输出
```

## Done when

- PR `mergeable=MERGEABLE` 且 `mergeStateStatus=CLEAN`，5 个 CI job 全 pass
- 本地 `./scripts/merge-gates.sh` 全绿
- 四类账面都在合并树上实测过，注释/why 写明来源
- 主工作区 WIP 数量与开始时一致，隔离 worktree 已清理
- 默认未点合并按钮；用户明确要求合并时，PR 已 squash 合并、worktree 与本地分支均已清理

## 门禁脚本自身的验证（`merge-gates.sh` 不是恒真）

脚本本身也要证明「有问题会红、没问题不误报」，否则它只是个假绿灯。首次落地时已在基于 `origin/main` 的干净 worktree 做过一次，换 main 后可按同法复验：

```bash
# 正向：干净树上应全绿（看末尾 passed / failed 汇总）
./scripts/merge-gates.sh            # full：应全绿
./scripts/merge-gates.sh --fast     # fast：应 0 failed（被 --fast 跳过的项标 SKIP）

# 负向 1：注入冲突标记，应在 "conflict markers" 处 FAIL、exit 1
printf '\n<<<<<<< fake\n' >> src/lib.rs
./scripts/merge-gates.sh --fast; echo "exit=$?"   # 期望 1
git checkout -- src/lib.rs

# 负向 2：把 clean.toml 某条 lines +1，check-clean 应 FAIL、exit 1
#   报错直接给「账面 X、实测 Y（涨了/降了）」——这就是写回用的实测值
git checkout -- clean.toml
```

`--fast` 是借鉴 LayerFS「不缩构建、只缩运行范围」的思路：解冲突迭代时先跑便宜的高信号检查（冲突标记 / invariants / gates / check-clean / diff-check），把 fmt/clippy/nextest/check-actions 留到推送前那一次 full。**任何一次 `--fast` 都不能替代推送前的 full run。**
