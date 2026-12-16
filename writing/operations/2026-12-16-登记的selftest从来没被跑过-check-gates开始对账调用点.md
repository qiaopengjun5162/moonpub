# 2026-12-16 登记的 selftest 从来没被跑过：check-gates 开始对账调用点

**上下文**：接着 #460（把 `clean.toml` 表头笔数变对账项）往下走。上一轮那条 bullet 的诚实边界里已经写下「`--selftest` 仍不在 `just check` / CI 里跑，本轮只把 `check-clean` 自己的自测接进 nextest」，这一轮就把这句话变成事实。

## 意图

让「这道门禁自带 `--selftest`」这条登记，从**能力声明**变成**执行事实**：脚本支持该标志 ≠ 有人调用过它。补完之后，删掉任何一处 selftest 调用点必须变红。

## 输入

涉及文件：`Justfile`、`.github/workflows/build.yml`、`src/bin/check-gates.rs`、`gates.toml`、`AGENTS.md`、`docs/ENGINEERING_LESSONS_ZH.md`、`PROGRESS.md`。

前提：基线 main `da2e149`（#460 落地后）。

```bash
# 改动前的事实核查：谁支持 --selftest
for f in scripts/*.sh; do grep -q -- "--selftest\|selftest)" "$f" && echo "SUPPORT: $f"; done
# 改动前的调用点（只列 selftest 相关）
grep -rn "selftest" .github/workflows/*.yml Justfile
```

## 输出

改动前：8 个脚本支持 `--selftest`，`gates.toml` 里 5 道登记 `coverage = "selftest"`，但 Justfile 与 CI 里只有 `xhs-evidence` / `mutants` 两道真跑；`check-clean` / `check-invariants` / `check-actions` 跑的全是不带标志的那条，`check-gates.sh --selftest` 在 CI 里也只跑不带标志的那条。

改动后逐条复跑（树见「证据」）：

```text
  OK  Justfile 删掉 selftest 调用行: 红
  OK  CI workflow 删掉 selftest 调用行: 红
  SELFTEST OK：16 场景全通过
[check-gates] OK：11 道门禁与 check 链一致、均有覆盖方式
不变量守卫对齐：74 条（auto 73 / manual 1，上限 2）
代码形态在预算内：2240 个生产函数，阈值 lines<=100 nesting<=4 params<=6，在册历史债 34 笔
     Summary [  25.010s] 2570 tests run: 2570 passed, 2 skipped
```

最后 6 条来自新建的 `tests/gates_selftest_contract.rs`（真进程），另 2 条来自矩阵完备性测试：

```text
        PASS moonpub::bin/check-gates tests::scenario_matrix_carries_every_group
        PASS moonpub::bin/check-gates tests::selftest_notices_a_flipped_expectation
        PASS moonpub::gates_selftest_contract selftest_flag_reaches_the_matrix_and_reports_ok
        PASS moonpub::gates_selftest_contract missing_justfile_call_site_is_red_through_the_binary
        PASS moonpub::gates_selftest_contract missing_ci_call_site_is_a_separate_problem
        PASS moonpub::gates_selftest_contract root_without_value_exits_two
        PASS moonpub::gates_selftest_contract unreadable_repository_exits_two
        PASS moonpub::gates_selftest_contract the_real_repository_passes_its_own_gate
```

注入回验（在真仓库形状的拷贝上跑 `check-gates --root target/inject`，不是合成夹具）：

```text
### S1 Justfile 删掉 check-clean.sh --selftest 行
rc=1
  - gate `clean` 声明 coverage=selftest，但 Justfile 里没有任何非注释行同时调用 scripts/check-clean.sh 与 selftest：登记等于没跑
### S2 workflow 删掉 check-clean.sh --selftest 行（Justfile 保留）
rc=1
  - gate `clean` 的 scripts/check-clean.sh selftest 调用只存在于本地链，.github/workflows 里没有——CI 不会跑到它
### S3 Justfile 把 invariants --selftest 行注释掉（注释不算调用点）
rc=1
  - gate `invariants` 声明 coverage=selftest，但 Justfile 里没有任何非注释行同时调用 …
### S4 还原两处 -> 必须重新绿
rc=0
### S5 整体退回改动前的 Justfile + workflow（历史 bug 形状）
rc=1  发现 6 处门禁对账问题（invariants / clean / ci-actions × Justfile 半边 + CI 半边）
```

## 解释

旧规则只校两件事：`script` 字段指向的文件存在、文件文本里出现 `--selftest`。这两条都是**能力**证明。登记表、脚本能力、runner 调用是三件事，规则只数到第二件，于是「登记了但没人跑」在表里和「登记了且真在跑」长得一模一样。CI 步骤名（`Code shape ratchet respected`）与 recipe 名（`clean`）不同名，人扫 workflow 也看不出少了什么。

## 问题

> 现象：把 `src/bin/check-gates.rs::check()` 换成返回空 `Vec`，`just check` 与 CI 依然全绿；三道门禁的 `--selftest` 在任何 runner 里都没执行过，自测场景数量涨没涨、会不会红，没有一处被验证。
>
> 补完调用点对账之后，变异测试又往下一层挖出两个同类洞：`wired_cases -> vec![]` 与 `selftest -> 0` 存活（矩阵可以少一整组、自测可以恒返回 0，没人把它们当输出可能出错的函数调用），以及 `replace main with ()` 与 `replace == with != in main` 存活（没有任何测试 spawn 过这个二进制，flag 认不出来也一样绿）。

## 怎么解决的

1. `Justfile` 的 `invariants` / `ci-actions` / `clean` 三个 recipe 各加一行 `--selftest`（自测在前、量仓库在后）；`.github/workflows/build.yml` 对应四步（含 `check-gates` 自己）改成 `run: |` 两行。
2. `src/bin/check-gates.rs` 新增 `mentions_selftest` / `workflow_text` / `wiring_problems`，挂在已有 `coverage=selftest` 分支之后：该脚本必须在 Justfile 与 `.github/workflows/*.yml|yaml` 各有一条**非注释**行同时出现脚本名与 `selftest` 这个 token（`--selftest` 与裸子命令 `xhs-evidence.sh selftest` 都算，因为仓库里两种写法都在用）。
3. 新判定自带 2 条 `--selftest` 场景 + 5 条 nextest 精确消息测试（含「注释掉的调用点不算」「别的脚本行上的 selftest token 不算」）——上一轮 #460 的教训是：没有测试调用的守卫，变异体全存活。
4. 两处判读自纠：注入脚本的 S5 原本写「退回 `HEAD`」——修好后 HEAD 已含新调用点，该场景静默变绿，改成 `git show da2e149:…` 钉基线才拿到 6 条红；第一轮变异用 `--lib` 跑出 34 个全 MISSED，实为范围假象（`--lib` 只跑库 target 单测，`src/bin/check-gates.rs` 的测试不在其中），去掉 `--lib` 重跑并把这条写进 `scripts/mutants.sh` 注释。
5. 让矩阵本身可证伪（第二轮变异逼出来的）：把 176 行的 `selftest()` 拆成 `registry_cases` / `tier_cases` / `wired_cases` 三组场景表 + 组装点 `scenario_cases()` + 纯 runner `selftest(&[Case]) -> i32`，`main` 改调 `selftest(&scenario_cases())`；补 `scenario_matrix_carries_every_group`（三组各自非空、每条名字都在矩阵里、条数等于三组之和）与 `selftest_notices_a_flipped_expectation`（翻转一条期望值必须让 runner 返回 1）。拆完 `check-clean --bless` 的债表是 35 → **34 笔**（`selftest` 那条 176 行条目整块消失），不是换个名字继续挂着。
6. 让二进制入口可证伪（第三轮变异逼出来的）：新建 `tests/gates_selftest_contract.rs`，6 条全走真进程 —— `--selftest` 必须打印 `SELFTEST OK` 且退 0、Justfile 半边红与 CI 半边红各报自己的原因且互不误伤、两处都接线必须绿、`--root` 缺值退 2、空仓库退 2、真实仓库过自己的门禁。配套的 6 条注入（main 空操作、flag 判据取反、两个退出码改值、`--root` 查找失效）全部 rc=100 且 `compile_error=false`。
7. 变异测到第四轮才收口：第三轮的 4 条 Timeout 逐条开 `log_path` 看是 `--jobs 4` 撑不进 120 秒下限（套件跑到 ~985/2564 被 SIGTERM，日志里零 `FAILED`），用 `--jobs 2 --timeout-multiplier 6` 复跑 16 分钟：**34 = 抓住 28 / 存活 0 / 超时 0 / 无法变异 6**，四个 `-> Vec<Case> with vec![]` 全部转 Caught，两个 `main` 存活也在 Caught 名单里。注入 harness 本身按项目口径写成单文件 Rust（`target/inject.rs` / `target/inject-matrix.rs`）；本轮先落了 python 版，它在跑出任何结论之前自身报错，改 Rust 重跑才拿到上面的数字。
8. 文档：`gates.toml` 的 legend 与三道 `why` 写清新判据；`AGENTS.md` 那段去掉手抄的场景数（14）改为「以 `--selftest` 输出为准」并补「登记不等于被跑」。

## 证据

- 提交：`3eae63d`（`fix(gates): reconcile selftest call sites instead of trusting the registration`）→ `24b87ad`（`docs(mutants)` 的 `--lib` 范围警告）→ `0a0ed0d`（`test(gates)` 矩阵可证伪化）→ `8f00b74`（`test(gates)` 二进制退出码契约，数字绑这棵树）；文档补充另起一笔（`02dcf71`），再合一次 `origin/main`（`ff46e00`），文档补数再一笔（`655e55f`）；PR #463 squash 落到 main 为 `4606466`。
- 门禁（数字绑最终被测树，逐条复跑 workflow `test` job 的 run 步骤全 rc=0）：fmt / taplo / 严格 clippy / `nextest --all-features` **2570 passed / 2 skipped**、invariants 74（auto 73 / manual 1）、clean 2240 函数 / 34 笔债、gates 11 道、actions 50 处 `uses:`、`check-actions --selftest` 4 场景、`check-invariants --selftest` 11 场景、`check-clean --selftest` 17+2 场景、`check-gates --selftest` 16 场景、`xhs-evidence --selftest` / `mutants --selftest` rc=0、`lint-docs --changed` 0 issues、`typos` rc=0。
- 变异测试四轮（差量 base `da2e149`，同一串 14 个改动块）：R1 带 `--lib` → 34 全 MISSED（范围假象）；R2 32 = 24 抓住 / **2 存活** / 6 无法变异；R3 34 = 22 抓住 / **2 存活** / 4 超时 / 6 无法变异；R4（`--jobs 2 --timeout-multiplier 6`）34 = **28 抓住 / 0 存活 / 0 超时** / 6 无法变异，16 分钟跑完，`missed.txt` 与 `timeout.txt` 均为 0 字节。结论逐条从 `mutants.out/outcomes.json` 取，不看脚本总结句。
- 合并上游后在同一串里复跑（树 `ff46e00`，第二父 `eaa76cd`，即 #461 + #462）：16 步仍全 rc=0，口径换成 `nextest` **2595 passed / 2 skipped**、`check-clean` **2287 个生产函数 / 34 笔债**（上游新增代码抬函数数，债表没涨，不需 `--bless`）、`check-invariants` **75 条**（auto 74 / manual 1）。冲突只在 `PROGRESS.md` 与 `docs/ENGINEERING_LESSONS_ZH.md`（两侧各新增同日条目），取「都保留」，用 `grep -Fxv -f <解决后> <git show :2:/:3: 的两个 stage>` 逐行证明两侧各 0 行丢失。上面那套 2570 / 2240 / 74 仍是 `8f00b74` 的事实，两套数字并存。
- CI run：PR #463 的五个 job（`test` / `coverage` / `msrv` / `secret-scan` / `windows-smoke`）全 SUCCESS，`test` 的 check-run id `153574614492`；从它自己的日志里提的远端证据见下一条。
- 远端证据（`gh run view --job 153574614492 --log`，不是本地复述）：`Invariant guards aligned` 步骤跑了 `./scripts/check-invariants.sh --selftest` → 「自测通过：11 个场景全部按预期反应」；`Code shape ratchet respected` → 「17 个对账场景 + 2 个计数器反向场景」；`Gate negative coverage aligned` → 「SELFTEST OK：16 场景全通过」+「[check-gates] OK：11 道门禁与 check 链一致」；`GitHub Actions runtime pinned to Node 24` → 「[check-actions] selftest OK：4 个场景全过」；另有 `xhs-evidence --selftest` 12 场景与 `mutants --selftest`。同一次 run 的 `Test` 步骤 `Summary 2595 tests run: 2595 passed, 2 skipped`，与本地合并树 `ff46e00` 的数字一致 —— 本轮接线要的不是「本地能跑」，而是「远端也在跑」。
- 复算命令：

```bash
./scripts/check-gates.sh --selftest          # 16 场景
cargo nextest run --all-features -E 'binary(gates_selftest_contract)'   # 6 条真进程契约
./scripts/check-gates.sh                     # 真实仓库 11 道全绿
# 注入回验脚本是一次性的（target/ 下，不入库）：每轮把 src/bin/check-gates.rs 的
# 一个函数换成值替换形态，跑 `cargo nextest run -E 'binary(gates_selftest_contract) | binary(check-gates)'`
# 看 rc 与非 0 的测试名是否落在预期的那条上。形状见上文「怎么解决的」5/6 两条。
```

## 能写成什么

「一张登记表 + 一个校验器」最容易骗人的地方：登记项写的是**能力**（这个脚本能自测），实际需要的是**位置**（谁在什么时候跑它）。可以写成一条通用工程经验：凡是负向覆盖登记表，登记字段里必须出现执行位置，否则它会随重构静默腐烂。

## 还有没解决的

- 审计者自己的那条 `./scripts/check-gates.sh --selftest` 调用点没人对账——它不在 `gates.toml` 里（挂进表就要给自己登记「怎么证明会红」，无限递归）。把它从 CI 删掉目前只有人工评审会发现。
- `scripts/landed-check.sh` 与 `scripts/release-pr-check.sh` 同样支持 `--selftest`，但既不在 `gates.toml`、也不被任何 workflow / Justfile 调用（它们是人工工具），新规则不覆盖。
- 「有调用点」≠「调用有效」：新规则证明有一行非注释调用，不证明那次调用真的会红；后者靠各门禁自测场景本身。
- AI 通道那轮的 operations 补记九已完成（见 `2026-12-14-抖音CLI…` 第 672 行起）。
- `target/` 下本轮新增的一次性文件（`inject/`、`sweep.sh`、`split-selftest.py`、`inject-*.py`、备份与日志）待清理；注入脚本不入库，意味着这三层可证伪性目前只由「文档描述 + 仓库里的断言」承载，下一轮若再动这几处，需要重新做一次注入。

---

<details>
<summary>当天提交（自动抓取，供参考，可删）</summary>

当前分支：`fix/selftest-actually-runs`　未提交改动：4 个文件

- `da2e149` fix(tools): make clean.toml's header count a reconciled figure, not a stale comment (#460)
- `12ba12b` chore(scripts): add fixed pr-poll helper for PR CI polling (#459)
- `688c8c0` refactor(dotenv): split load_dotenv into parse/apply behind a recorded golden test (#458)
- `c36e45e` feat(package-all): build four offline platform packages from one article (#457)
- `27f6af9` refactor(radar): extract extract_real_numbers helpers behind a recorded golden table (#456)
- `374baa2` test(tools): pin the landed-check --json shape with a selftest scenario (#449)
- `3dfe0e5` refactor(xhs): extract collect_hashtags behind a recorded golden table (#454)
- `7aeecc0` feat(publish-all): add --kuaishou-confirm-publish to publish on Kuaishou (#455)
- `4f3cc36` test(youtube): cover browser pure criteria and declare CDP driver mutants unreachable (#453)
- `447c6af` feat(kuaishou): add browser fill lane and publish-all package gate (#452)

</details>
