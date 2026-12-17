# 门禁二进制自己的尺没人量：check-actions 变异轮闭合

**上下文**：#475 / #479 两笔落地时都自己写下「本轮未跑 scoped 变异测试」。check-actions 是 `just check` 与 CI 都挂着的门禁，先把它这一半兑付掉；release-smoke 那 138 个变异体另开一笔。

## 意图

让 `src/bin/check-actions.rs` 的每一行改错都有测试会红，而不只是「有场景打印 OK」。可证伪的目标状态：把 `main` 换成空操作、把 `--selftest` 的识别取反、把自测的失败计数换成减法——这三件事里的任何一件都必须让 `cargo nextest` 变红。

## 输入

涉及文件：`src/bin/check-actions.rs`、`tests/actions_selftest_contract.rs`（新建）、`.cargo/mutants.toml`、`invariants.toml`、`gates.toml`、`docs/TEST_COVERAGE_ZH.md`、`docs/ENGINEERING_LESSONS_ZH.md`、`PROGRESS.md`。

前提：基线 main `88dc5a6`（#479 落地后），提交前 rebase 到 `463df63`（v0.4.57，上游进来了 #480 / #481 / #482）；`cargo-mutants` 27.1.0 由 `scripts/mutants.sh` 钉死；本机 12 核，跑变异期间无其他 cargo。

```bash
# 第一轮（改动前）
./scripts/mutants.sh --module bin/check-actions --jobs 2 --timeout-multiplier 10
# 排除登记后复核条数与坐标
./scripts/mutants.sh --module bin/check-actions --list
./scripts/mutants.sh --audit-exclusions
# 第二轮（改动后）
./scripts/mutants.sh --module bin/check-actions --jobs 2 --timeout-multiplier 10
```

## 输出

第一轮：

```text
108 mutants tested in 48m: 21 missed, 81 caught, 5 unviable, 1 timeouts
TIMEOUT  src/bin/check-actions.rs:195:31: replace + with - in expression_problems in 1s build + 304s test
```

21 条存活按函数归类（取自 `target/mutants.out.ca/missed.txt`，逐行核对）：

```text
判据本体  5  69:64(workflow_files ==)  78:5(rel_path -> String)×2  116:54(scan +)  161:59(expression_problems >)
等价变异  1  195:39 (replace + with -)          ← 另加 timeout 的 195:31，共 2 条排除
报告段落  2  243:8 / 255:8 (delete ! in check)
selftest  8  403:5  422:17  431:32  431:45  442:20×2  445:15  450:22
main      5  454:5(replace main with ())  455:30  461:51  462:28×2
```

第二轮：

```text
变异体 118 个，预计 197 分钟左右（首次跑要额外几分钟构建依赖；要中途停：Ctrl-C）
Found 118 mutants to test
ok       Unmutated baseline in 58s build + 27s test
 INFO Auto-set test timeout to 277s
118 mutants tested in 48m: 113 caught, 5 unviable

抓住 113 / 存活 0 / 超时 0 / 无法变异 5
全部被抓住。
```

rebase 后复跑（`463df63` + 本笔）：

```text
  OK  fmt / taplo（--option reorder_keys=true --check）/ 严格 clippy
  OK  nextest 2677 passed / 2 skipped（--bin check-actions 21 + actions_selftest_contract 9）
  OK  check-clean 2411 个生产函数 / 31 笔在册债
  OK  check-invariants 78 条（auto 77 / manual 1）
  OK  check-gates 12 道
  OK  check-actions --selftest 10 个场景全过 + 真实仓库全绿
  OK  coverage TOTAL lines 81.71%（bin/check-actions.rs lines 98.79%）
  OK  lint-docs --changed 0 issues / typos rc=0
  OK  mutants --list 仍是 118 条；--audit-exclusions 46 条 / 基线 11520 / 死条目 0 / 在途 1
```

## 解释

存活并不集中在判据本体（只占 7 条），而是集中在**量尺的那几层**：`selftest` 内部 8 条、`main` 的 flag 路由 5 条、报告段落开关 2 条。原因有两个不同的形状——

`selftest()` 原本是 100 行的过程，场景比对、计数、退码换算全在函数体里，没有任何调用者把它们当「输出可能出错」的函数；而 `main` 的 flag 路由只有真起进程才量得到，仓库里没有一条测试 spawn 过这个二进制。这与 2026-12-16 的 `check-gates` 完全同形，是同一个教训在第二个门禁上再长一遍。

`195:31` 那条 Timeout 不是「测试太慢」：`inner_from + width` 改成 `-` 之后，深缩进 + 短正文时游标会退回同一个 `${{`，循环永不结束，304 秒被 SIGTERM。它既不是等价变异也不是单测不可达，是第三类「变异后永不返回」。

## 问题

> **现象**：给 `195:31` 写前提测试时，第一次举的例子是「40 个空格 + `${{ a }}` + 长正文」，断言 `inner_from < width`。跑起来直接 panic（usize underflow），不是死循环。

## 怎么解决的

1. 先按「短前缀 + 长正文」构造，`inner_from = 9`、`width = 40`，`inner_from - width` 在 debug 下 panic —— 那种变异体会被记成 **caught**，用它当排除依据是错的。
2. 换成「深缩进 + 短正文」：40 个空格 + `${{ a }}` 得 `inner = 43`、`width = 3`，`inner - width` 回到行内、仍能重新命中同一个 `${{` → 才是真实的死循环形状。测试同时断言 `inner > width` 与 `deep[inner - width..]` 含 `${{`。
3. `format!` 里写 `${{` 要写成 `${{{{`：`{{` / `}}` 本身是转义。第一次漏写让 `.expect("有插值")` 直接 panic——这正是上一轮 `the_scenario_matrix_carries_every_group` 存在的原因，本窗口又踩了一次。
4. 新单测 `scenario_passes_rejects_each_way_of_being_wrong` 原本断言 `scenario_passes(&red, 2, …)` 为真（即保留「退码 2 免掉点名」的豁免），但那条红场景 `want == 1` 使 `got == s.want` 恒假。查下来发现豁免本身在真实矩阵上永不触发：唯一 `want: 2` 的场景 `action: None`，`is_none_or` 直接短路。于是删掉豁免、把断言反转，它接住的正是首轮 `422:17`。
5. `.cargo/mutants.toml` 被编辑工具整体从 2 空格重排成 4 空格（410 insertions / 377 deletions），`taplo check` 一字不说。`git checkout` 回滚后按 2 空格重贴，`git diff --numstat` 收成 `34 0`，`taplo fmt --option reorder_keys=true --check` rc=0。**这是同一个坑第二次触发**，上轮已在 PROGRESS 写下判据还是重犯了。（落地后回查 `git show --numstat 37b2983 -- .cargo/mutants.toml` 是 34 insertions / 0 deletions；本轮记录原先写的 `33 0` 是当时按数组条目心算的，见下面「证据」里的纠正条。）

## 证据

- 提交链：`88dc5a6`（#479 落地，变异轮基线）→ 本地首笔 → rebase 到 `463df63`（v0.4.57）并把重跑后的数字写回 → `0e772fb`（PR #484 头）→ squash 落地 main 为 **`37b2983`**（`mergedAt=2026-12-17T03:28:11Z`）。落地判据不是提交数而是内容：`git diff --stat 0e772fb origin/main` **为空**，被测树与 main 逐字节一致。
- 变异归档：`target/mutants.out.ca/`（首轮）、`target/mutants.out.ca2/`（第二轮，0 存活）
- 日志：`target/mut-ca.log`、`target/mut-ca2.log`、`target/list-post-rebase.txt`、`target/audit-rebase.log`
- CI run：PR #484 五个 job 全 SUCCESS，同一个 run `49967471734`（test `154017337427` / coverage `154017337576` / msrv `154017337040` / secret-scan `154017337799` / windows-smoke `154017337672`）。判据是「这五个 job 出现在 `gh api …/commits/0e772fb/check-runs`」，不是「PR 上没有红叉」。
- 远端证据（从 `test` / `coverage` job 自己的日志逐条摘出，`target/ci-484-test.log`、`target/ci-484-cov.log`，不是看脚本总结句）：`Summary [60.023s] 2677 tests run: 2677 passed, 2 skipped`；9 条契约测试是该次 run 的第 2459 / 2461–2468 个测试且全 PASS，binary `moonpub::actions_selftest_contract`；`moonpub::bin/check-actions tests::` 去重正好 21 条；同一次 run 打出「不变量守卫对齐：78 条（auto 77 / manual 1，上限 2）」（即 id=78 追加的那批 `also` 在远端解析正常）、「[check-actions] selftest OK：10 个场景全过」、「[check-actions] OK：53 处 uses: 全部登记…38 处插值表达式全部可解析」、「代码形态在预算内：2411 个生产函数…在册历史债 31 笔」、「[check-gates] OK：12 道门禁」。`coverage` job 的报表行 `bin/check-actions.rs … 98.79%` 与 `TOTAL … 81.71%`、尾句 `Coverage floor OK (lines >= 78%)` 与本地逐字相同。
- **落地后回查纠正两处写错的数字**：① `invariants.toml` id=78 的 `also` 是 **8 → 15 条**（原文误作 9 → 16），判据是对两棵树各数一遍（`git show 463df63:invariants.toml` / `git show 37b2983:invariants.toml` 里该段的带引号条目）；② `.cargo/mutants.toml` 的最小 diff 是 **34 insertions / 0 deletions**（原文误作 `33 0`）。两处错是同一个形状：数字来自「我记得改了多少」而不是「从落地的树上数出来的」——回查必须回到 git 对象，不能回到记忆。
- 复算命令：

  ```bash
  ./scripts/mutants.sh --module bin/check-actions --list | grep -c '^src/bin/check-actions.rs:'   # 118
  grep 'check-actions.rs:195:' target/list-post-rebase.txt        # 只剩两条 `with *`
  ./scripts/mutants.sh --audit-exclusions
  cargo nextest run --all-features --bin check-actions --test actions_selftest_contract   # 30 passed
  # 落地后回查那两处纠正的数字（invariants.toml 里 also 按字母序排在 id 前面，所以只能按名字前缀数）
  git show 463df63:invariants.toml | grep -cE '^  "(src/bin/check-actions\.rs|tests/actions_selftest_contract\.rs)::'   # 8
  git show 37b2983:invariants.toml | grep -cE '^  "(src/bin/check-actions\.rs|tests/actions_selftest_contract\.rs)::'   # 15
  git show --numstat --format='' 37b2983 -- .cargo/mutants.toml   # 34  0
  ```

## 能写成什么

支撑「谁来测测者」这条主线（`check-gates` → `check-actions` → `release-smoke`）：门禁的自测在 stdout 上与有效自测无法区分，只有变异测试能让它开口；以及「排除分三类」的判读表（等价变异 / 单测不可达 / 变异后永不返回）。

## 还有没解决的

- `src/bin/release-smoke.rs` 的约 138 个变异体整轮仍未跑。
- `--audit-exclusions` 仍不在 `just check` 与 CI（CI 没装 cargo-mutants，要先定成本），所以「排除表在 main 上坏掉」还是靠下一次跑的人发现。
- 第二轮跑在追加前提测试之前，只能靠「cargo-mutants 不测 `#[cfg(test)]` + `--list` 条数不变」论证等价，不是同一棵树上的一次连续 run。
