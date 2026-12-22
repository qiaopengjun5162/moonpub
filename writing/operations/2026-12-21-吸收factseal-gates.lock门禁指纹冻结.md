# 2026-12-21 吸收 factseal 第 1/27 条：`gates.lock` 门禁登记表语义指纹冻结

**上下文**：用户要求吸收 / 借鉴 / 移植 / 优化 `qiaopengjun5162/factseal`（MIT，鉴真·合规闸门），并先核对两边项目的实际进度、里程碑和节点。factseal 参考 clone 落在 `target/factseal`（HEAD `9481bec`），本地规格 `.codeartsdoer/specs/factseal_absorption/spec.md` 列了 27 条 EARS 需求，本轮挑其中 2.8 第 25 条先落地：门禁登记表语义指纹冻结。

## 意图

让「门禁登记表被谁悄悄改弱」这件事必须经过一次显式审查动作：把 `gates.toml` 解析后的语义视图（`name/coverage/script/tier/why`）哈希后冻结进根文件 `gates.lock`，`check-gates` 在原有的登记表/调用点对账之外再做一次 fail-closed 指纹校验；注释、空白、条目顺序不改变指纹，任何字段改一个字都必须重新运行 `--freeze` 才放行。只做这一条，其余 26 条另排。

## 输入

涉及 `src/bin/check-gates.rs`、`tests/gates_selftest_contract.rs`、`gates.toml`、`invariants.toml`、`scripts/check-gates.sh`、`AGENTS.md`、`docs/ENGINEERING_LESSONS_ZH.md`、`PROGRESS.md`，新增 `gates.lock` 与本文件。独立 worktree `target/wt-factseal-adopt`，分支 `feat/factseal-adopt`，基点是 `origin/main` `18ede96`（Cargo.toml 0.4.64）；主工作区停在旧分支 `feat/wechat-ip-whitelist` 且有并行会话脏改动，未触碰。

factseal 侧实证用到的只读命令（在 `target/factseal` 里）：

```bash
git log --oneline | wc -l                       # 94
git log -1 --format='%h %ci'                    # 9481bec ...
rg -c '^\s*- \[x\]' .codeartsdoer/specs         # 216/216 勾选
cargo run -p factseal-xtask -- proof-check      # 28 承诺 / 59 证据 / 20 Kani / 18 Lean
cargo run -p factseal-xtask -- gates ci --list  # 22 道门禁
cargo run -p factseal-xtask -- release-assess --offline --scope production --json
cargo run -p factseal-xtask -- experience-index --check
```

本机前提：macOS bash 3.2 + Homebrew 工具链；`cargo nextest`、`taplo`、`sha2` 已是依赖。

## 输出

factseal 实际状态（HEAD `9481bec`，2026-12-19 16:24 首提交 → 2026-12-21，PR #37→#73）：

```text
tasks：compliance_gate 156 + product_experience 33 + release_readiness 27 = 216/216 勾选
proof-check：28 承诺（13 kernel PROVED / 13 system TESTED / 1 rule HEURISTIC / 1 spec TESTED）
             59 证据（8 gate + 20 kani + 12 lean + 1 parity + 18 test），7 个 selftest 变异体全拦住
CI：22 道门禁，分支保护 required check "gates"，strict=true，enforce_admins=true
release-assess --offline --scope production：rc=1「未就绪」
  pass：release-checklist 18/18、candidate-worktree、version-changelog、product-experience-tasks、snapshot-consistency
  stale：local-demo-reproduction、local-evidence、artifact-binding（绑定候选 050d1af）
  fail：deployer-signoff、third-party-assessment、production-runtime-readiness
  unknown：limited-trial-closure；8 条风险含 4 条 P0（BIND / LOCAL-DEMO / TRIAL-CLOSURE / CI）
experience-index --check：干净克隆 rc=1（.codeartsdoer/.gitignore 是 `*`，29/30 条经验被忽略）
docs/ROADMAP 仍写 ~60%，MILESTONES 的 27-57-17 滞后于实测 28-59-20-18
```

moonpub 侧本轮门禁输出（worktree `target/wt-factseal-adopt`）：

```text
$ ./scripts/check-gates.sh --freeze
[check-gates] 已冻结 gates.lock：12 道门禁，sha256=a700346fc995e4a811d88216095356ec54f584f5560223294701fd5700b45d63
$ ./scripts/check-gates.sh
[check-gates] OK：12 道门禁与 check 链一致、均有覆盖方式、gates.lock 指纹一致
$ ./scripts/check-gates.sh --selftest
[check-gates] SELFTEST OK：25 场景全通过
```

`gates.lock` 内容：

```json
{
  "schema": 1,
  "sha256": "a700346fc995e4a811d88216095356ec54f584f5560223294701fd5700b45d63"
}
```

## 解释

factseal 的 `gates.lock` 之所以值得移植，不是因为 moonpub 缺校验（`check-gates` 已经把登记表和 Justfile/CI 调用点对到一一对应），而是它堵住了另一条缝：登记表与链保持同步的同时，`why` 被改成更弱的描述、`tier` 被从 `full` 挪到 `fast`、`coverage` 从 `selftest` 改成 `runner`，现有校验都可能不红。语义指纹让「改防线」变成「先审查再改锁」的显式动作。

moonpub 的五字段里 `why` 必须纳入指纹：`flag_claim_problems` 是从 `why` 里抽 flag 再要求 recipe 实跑的，若只冻 `name/coverage/script/tier`，改 `why` 就能放宽声称内容而指纹不变。规范化用 tab 连接 + `BTreeSet` 排序 + `\n` 拼接再 SHA-256，所以字段内不能含 tab/换行（现有门禁数据均不含），注释、条目顺序、空白变化都不影响指纹。

fail-closed 是照 factseal 的形状但理由不同：缺锁、锁不是合法 JSON、`schema != 1`、`sha256` 不是 64 位 hex、指纹不符五种情况分别给各自的人话原因，统一走退出码 1（门禁问题），不出现「锁读不出来就跳过检查」的分支。

## 问题

> **现象**：factseal 在 HEAD `9481bec` 上 `release-assess --offline --scope production` 返回 rc=1「未就绪」，且 `docs/ROADMAP.md` 的 ~60% 与 `docs/MILESTONES.md` 的 27-57-17 与 `proof-check` 实测 28-59-20-18 不一致——文档自述进度与可复算证据分叉。moonpub 侧对应的问题是：`gates.toml` 被改弱时没有任何机械判据会红，只有人工 review。

## 怎么解决的

1. 先实证两边现状再动手：factseal 的 216/216 tasks、22 道 CI 门禁与分支保护是真实存在且通过的，但发布就绪评估并不因为任务全勾而变绿（外部签字、第三方测评、limited-trial 证据都还是 fail/unknown）；因此吸收时只取可本地复算的机制，不把它的文档自述当事实。
2. 在 `src/bin/check-gates.rs` 加 `gates_fingerprint`（解析后五字段 tab 行 → `BTreeSet` 排序 → join → SHA-256）、`lock_problems`（五种失败各有原因句）、`freeze`（写 `gates.lock`，尊重 `--root`）；`check()` 末尾接 `lock_problems`；`main()` 增加 `--freeze` 显式入口（输入错误仍走退出码 2）。
3. 自测矩阵新增 `lock_cases` 五条（缺锁、改 `why` 未重冻、坏 JSON、schema 错、重冻后恢复绿），`scenario_cases` 由四组变五组，总数从 20 变 25；矩阵完备性测试同步改为五组断言。
4. `tests/gates_selftest_contract.rs` 的 `synth_repo` 改走真实二进制 `--freeze` 生成夹具锁；新增两条二进制契约测试 `editing_a_gate_without_refreezing_is_red_through_the_binary` 与 `gates_lock_fingerprint_is_semantic_not_bytewise`，钉住退出码与「注释不改语义」。
5. 生成真实根 `gates.lock`；`invariants.toml` 登记 id=86（guard 两条契约测试，`kind = "auto"`）；`gates.toml` 只加注释说明（不影响解析指纹）；同步 `scripts/check-gates.sh` 用法、`AGENTS.md`、`docs/ENGINEERING_LESSONS_ZH.md`、`PROGRESS.md`。
6. 不搬的部分明确写下：factseal 的服务端（axum / PostgreSQL / WASM / Ed25519）、Lean/Kani 形式化工具链、19 字段门禁模型、照片 EXIF 剥离都不移植；moonpub 保持 12 道门禁五字段模型，新增一枚 `gates.lock` 只做语义冻结。

## 证据

- 分支：`feat/factseal-adopt`（worktree `target/wt-factseal-adopt`，基点 `18ede96`），改动未提交、未开 PR。
- 本机门禁（同一棵树）：
  - `cargo fmt --all -- --check` rc=0
  - 严格 clippy `--all-targets --all-features --tests --benches -- -D warnings` rc=0
  - `cargo nextest run --all-features` **2971 passed / 2 skipped**
  - `cargo test --bin check-gates` **28 passed**
  - `cargo nextest run --all-features --test gates_selftest_contract` **13 passed**
  - `./scripts/check-gates.sh --selftest` **25 场景**；`./scripts/check-gates.sh` 12 道 + 锁指纹一致
  - `./scripts/check-invariants.sh` **86 条（auto 85 / manual 1，上限 2）** + `--selftest` 11 场景
  - `./scripts/check-clean.sh` 2896 个生产函数 / 29 笔在册债
  - `taplo fmt --option reorder_keys=true --check invariants.toml` rc=0
- 复算命令：

```bash
cd target/wt-factseal-adopt
./scripts/check-gates.sh --selftest && ./scripts/check-gates.sh
cargo test --bin check-gates
cargo nextest run --all-features --test gates_selftest_contract
git diff --stat
```

## 能写成什么

「文档说 60%，实测 28/59/20/18，发布评估 rc=1」——任务全勾不等于发布就绪，文档自述进度与可复算证据会分叉；配套「把门禁登记表语义冻结成指纹，让改弱防线成为显式动作」的机制迁移记录。

## 还有没解决的

1. factseal 规格 2.8 其余 26 条需求（回执封签、台账哈希链、策略只能收紧、状态机三层门禁、命令护栏、脱敏、承诺台账、never fail open、CLI/MCP 一致性等）尚未移植，规格 §5 的 10 条开放问题待用户拍板优先序。
2. 本轮未跑 `./scripts/mutants.sh`（改动集中在 `src/bin/check-gates.rs` 与契约测试，selftest 25 场景 + 13 条二进制契约覆盖了主要分支），也未跑 `./scripts/coverage.sh`；开 PR 前按需补。
3. factseal 参考 clone `target/factseal` 仍留有两个分析临时 JSON（`web/_tmp_assess.json`、`web/_tmp_assess_online.json`），属未跟踪临时文件，未提交到任何仓库。
4. moonpub 自身的 `PROGRESS.md` 自报 89% 是手写口径，不是门禁产出；若要像 factseal 那样「进度可复算」，需要单独设计进度证据格式，本轮未做。
