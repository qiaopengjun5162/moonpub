# 2026-12-16 账本表头合并后过期：#449 落地取证与一条新守卫

**上下文**：把 PR #449（给 `landed-check --json` 补形状契约）推到合并，合并后回查 main 的真实状态，结果发现自己刚落地的那次合并留下了一处会说谎的账本，于是当场补一条守卫。

## 意图

把 #449 收尾进 main，并按内容判据（不是 PR 页面自述）确认它真的落地；随后修掉「`clean.toml` 表头笔数与在册行数不符」这个在合并后静默通过的问题。

## 输入

涉及文件：`src/bin/landed-check.rs`（守卫本体，本轮未再改）、`PROGRESS.md`、`clean.toml`、`docs/ENGINEERING_LESSONS_ZH.md`；新增 `src/bin/check-clean.rs` 的表头对账。

```bash
# 冲突解决与门禁复跑（wt-ai 树）
./target/fixconf-auto                      # PROGRESS.md 第六轮冲突，守恒律自证
CI_LOG=target/ci-steps-5.log bash target/ci-steps.sh   # 13 个 run 步骤逐条复跑
# 表头守卫（wt-ledger 树，基线 374baa2）
./scripts/check-clean.sh                   # 修前必须红
./scripts/check-clean.sh --bless
./scripts/check-clean.sh --selftest
./target/inject_header                     # 注入回验
```

前提条件：

- 本机 `origin/main` 在被并行会话高速推进（仅本窗口就合了四轮：`447c6af` → `4f3cc36` → `7aeecc0` → `3dfe0e5`，每轮都碰 `clean.toml` 与 `PROGRESS.md`）
- 门禁清单从 `.github/workflows/build.yml` 现取（`sed -n '/^  test:/,/^  [a-z][a-z-]*:/p' | grep -E '^\s+run:'`），不凭记忆
- 本机 `cargo-audit` 已安装（上一窗口那句「未安装」是 `grep -c` 零命中 exit 1 的假信号）

## 输出

真实仓库上复现红（修前 main 尖 `374baa2`）：

```text
$ ./scripts/check-clean.sh
代码形态预算超支（1 处）：
  - clean.toml 表头写 38 笔、在册 [[debt]] 37 行：两份各自 --bless 的账本合并后 表头会过期，跑 `./scripts/check-clean.sh --bless` 同步
rc=1
```

`--bless` 后：

```text
已按实测重写 clean.toml：37 笔在册超标，2186 个生产函数
$ git diff --stat clean.toml
 clean.toml | 12 ++++++------
$ diff <(grep -v 历史债清单 target/clean.toml.pre-bless | sort) <(grep -v 历史债清单 clean.toml | sort)
sortdiff rc=0            # 只是顺序变了，账面内容一字未改
```

注入回验：

```text
  OK  基线：表头笔数等于在册行数，门禁放行
  OK  表头多写 1 笔（模拟两份账本合并后过期）: rc=1，命中「表头写 38 笔」
  OK  表头少写 1 笔（少报同样要红）: rc=1，命中「表头写 36 笔」
  OK  表头括号里换成非数字: rc=1，命中「括号里不是数字」
  OK  整行删掉表头：rc=0，不强制必须带表头
  OK  clean.toml 已还原（逐字节相同）
```

自测：

```text
自测通过：17 个对账场景 + 2 个计数器反向场景全部按预期反应
```

## 解释

表头那句 `# 历史债清单（N 笔）` 是 TOML **注释**，`load_table` / `reconcile` 只比 `[[debt]]` 条目与实测，对它完全看不见。两侧各自 `--bless` 再合并时，`[[debt]]` 块各删各的、合并结果里同一块只留一份（行数一起减），而两侧相同的表头行 git 判零冲突也只留一份——那一行于是指向合并前的笔数。上游合得越频繁越容易撞：#449 分支上反复合入过多轮 `origin/main`（仅本窗口就四轮）。

## 问题

> 现象：`clean.toml` 表头写 38 笔、`grep -c '^\[\[debt\]\]'` 是 37，而 `./scripts/check-clean.sh` 在这份账本上 rc=0。这张表里唯一号称「不是手抄、由 `--bless` 写入」的数字，恰恰是合并后没人对账的那个。

## 怎么解决的

1. 先做 #449 的落地内容取证（不看 PR 页面）：main 尖上 `json_report` / `selftest_json_contract` / `backlog_count` 各 1 处、`\btyp\b` 仍是 2、`clean.toml` 里 `landed-check.rs::run` 那笔债已销、selftest 账面 325 行 —— 判据全中，PR 确实落地。
2. 回查账本时发现 37/38 不符，跨版本核对确认是本轮合并造成的（`3dfe0e5` 还是 38/38）。
3. 加守卫而不是手改那一行：手改等于再抄一次数。规则写成「带了表头就必须等于行数」，三态读法（缺 / 数字 / 非数字），并让 `--selftest` 三条场景分别覆盖。
4. 加完三条场景后 `cases()` 自己涨到 104 行，被同一条棘轮当场抓住——顺手把它拆成 `header_cases()`，同时证明这道门禁也在管门禁自己。
5. 走死的路：第一版注入 harness 想在 Rust 里用 `[tuple, ..., closure]` 数组，不同闭包类型不统一编译不过，改成「显式数据 + 就地 replace」；另一次 `gh pr edit --body-file` 加了 `>/dev/null 2>&1` 静默失败，靠 grep 正文才发现没更新——错误不能吞。
6. `gh pr merge --auto` 在本仓库被 GraphQL 拒（未开 auto merge），只能轮询 checks 后手动 squash。

## 证据

- PR #449：`state=MERGED`，`mergeCommit=374baa27efa885b779cf0af3532e73c9a2398a09`，`mergedAt=2026-12-16T10:19:20Z`，base `main`
- 落地后的 checks（`gh api repos/<owner>/<repo>/commits/374baa2/check-runs`）：`test` success（check-run id `153338180641`）、`coverage` `153338181410`、`msrv` `153338181088`、`windows-smoke` `153338181125`、`secret-scan` `153338181204`、`build` `153338185273`、`release-please` `153338181893`
- 修前红 / 修后绿 / 注入 4 场景：上面的原样输出，日志在 worktree 的 `target/`（不进仓库）
- 分支上最后一次全量复跑（树 `2c87064` / `04d3730`）：CI `test` job 的 13 个 run 步骤全 rc=0，nextest 2523 passed / 2 skipped
- 本轮代码树 `9fbf027`：同 13 步全 rc=0，nextest 2531 passed / 2 skipped，`check-clean` 2186 个生产函数 / 37 笔
- 合并上游后的最终树 `fc6f29a`（第二父 `12ba12b`）：13 步仍全 rc=0，nextest 2557 passed / 2 skipped、`check-clean` 2233 个生产函数 / 35 笔（表头 35 == 行数 35）、invariants 74、gates 11、`lint-docs --changed` 4 files / 0 issues；scoped 变异（base `12ba12b`）18 个 = 抓住 14 / 存活 0 / 超时 0 / 无法变异 4，`mutants.out/missed.txt` 与 `timeout.txt` 均 0 字节
- 复算命令：`git show 374baa2:clean.toml | grep -c '^\[\[debt\]\]'` → 37；`git show 374baa2:clean.toml | grep 历史债清单` → 38 笔

## 能写成什么

「一张自称不是手抄的表，为什么还是会在合并后说谎」——可以撑起复盘里讲门禁设计的那一节：判据必须覆盖自己写下的自述，不然注释里的数字比代码更容易过期。

## 还有没解决的

- 表头规则是可绕的：删掉整行就闭嘴。要不要让「缺表头」也红，本轮没决定（`--bless` 写的表才有这一行，手写表没它不该红）。
- `AGENTS.md` 里那句「16 个场景」已同步改成「以 `--selftest` 输出为准」，但仓库里同类手抄数字没有总账，靠逐条发现。
- `--selftest` 本身仍不在 `just check` / CI 里跑：本轮只把 `check-clean` 自己的 `run_selftest()` 接进了 nextest，`check-invariants` / `check-gates` / `check-actions` 的同类缺口未动——那是下一个独立问题。
- 上一轮遗留的 AI 通道 operations 记录（补记九）仍未写，本轮没碰。
