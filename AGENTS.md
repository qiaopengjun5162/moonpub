# AGENTS.md

MoonPub 是纯 Rust 命令行工作台（本地优先的多平台发布工作台）：把 Obsidian/Markdown 文章、飞书秒记、照片和视频做成可发布的成品，覆盖微信公众号、小红书、视频号、抖音、快手、B 站、YouTube、X（推特）与 Zola 博客——本地渲染、封面、卡片、各平台离线合规包、API 推送与 CDP 浏览器辅助；所有写操作默认预演，最后一下发表由用户确认。

## 编程 Agent 协作护栏

本文件聚焦 MoonPub 项目-specific 的架构边界、命令职责、发布约束和排障规则。通用分支、提交、文档先行、PR、生产边界等元规则见 [docs/ENGINEERING_AGENT_GUARDAILS_ZH.md](docs/ENGINEERING_AGENT_GUARDAILS_ZH.md)。

新增/改动文件前，Agent 应先阅读：

- 本文件（AGENTS.md）
- [docs/AI_COLLABORATION_PROTOCOL_ZH.md](docs/AI_COLLABORATION_PROTOCOL_ZH.md)（人与 Agent 的协作纪律：目标先行、评估可证伪、人类守判断）
- [docs/PRODUCT_WRAP_ZH.md](docs/PRODUCT_WRAP_ZH.md)
- [docs/EXECUTION_PLAN_ZH.md](docs/EXECUTION_PLAN_ZH.md)
- 目标模块对应文档或 README

相关工程文件：

- `.pr_agent.toml`：PR-Agent 中文审查指令
- `.markdownlint-cli2.yaml`：Markdown 文档 lint 规则
- `.taplo.toml`：TOML 格式检查范围；排除 `target/`、`moonpub.toml` 与各类缓存目录，避免本地参考克隆/generated TOML 污染 `just taplo-check`
- `.github/PULL_REQUEST_TEMPLATE.md`：PR 模板
- `.github/CODEOWNERS`：代码 owner 规则
- `.release-please-config.json` / `.release-please-manifest.json`：Release Please 配置
- `.github/workflows/release-please.yml`：release PR 自动化
- `.githooks/commit-msg` + `scripts/install-git-hooks.sh`：本地 Conventional Commits 提交检查
- `scripts/check-commits.sh`：CI 中检查 PR 提交信息
- `scripts/journal.sh` + `writing/`：过程素材库（编年史 / 操作记录 / 文章）。写文章、复盘或记录本轮操作前先读 `writing/README.md` 和 `writing/PROTOCOL.md`

## 沟通与协作

- 默认用中文回复。
- 先验证真实状态，再更新进度或下结论；不要只依赖文档自述。
- 改动后同步更新与本次变更直接相关的 README / README_zh / PROGRESS / CLAUDE / docs。
- **合并与发布解耦**（2026-12-23）：常规代码/文档 PR 验证通过后可以合并到 `main`，但**发版必须等用户明确要求**。不要自动合并 release-please 的「`chore(main): release X.Y.Z`」PR，不要执行 `gh release edit vX.Y.Z --draft=false`、手推 `v*` tag 或 `gh workflow run release.yml`；用户没开口时让 release PR 保持 open 当作待发批次。只有用户明确说「发版 / 发布 / 上线」时才按 `docs/RELEASE_CHECKLIST.md` 走发版链。
- **内容发布跨平台同步**（2026-12-23）：同一条内容的各平台发布要同步——目标平台集合（公众号 / 小红书 / 视频号 / YouTube / 抖音 / 快手 / B 站 / X）一起推进到同一终态，不能只发一部分平台就收工。发布后用 `moonpub publish-status <article>` 对账，未发布的平台要么补齐，要么在交付说明里明确写出卡点和下一步（视频号扫码登录、公众号后台发表、YouTube 上传与最终发布确认、平台审核待核实等）；已发生但未入统一台账的发布要补记，避免状态矩阵失真。
- 不要读取、打印或提交真实凭据；`.env`、`moonpub.toml` 可能包含本地账号配置。
- 根目录 `moonpub.toml` 视为本地配置，默认由 `.gitignore` 忽略；需要公开示例时使用脱敏的 example 配置或文档片段。
- 排障前先检索 `docs/ENGINEERING_LESSONS_ZH.md` / `docs/ENGINEERING_LESSONS.md`；修复真实用户路径、隐私、发布或跨平台问题后，必须按该文档模板补“现象 / 根因 / 修复 / 防复发 / 证据”，不能只留在聊天记录、提交信息或临时日志里。
- **犯错必固化铁律**（2027-01-02 用户训示）：每次出错（用户指出、报错、返工、误判）必须当场总结经验并固化成**能拦住下次的形态**——规则条目 / 发布前检查项 / 命令硬参数 / 门禁 / 回归测试，不能只在对话里认错。同一类错误不允许第二次出现；发现重复犯错时先查「已有规则为什么没拦住」，把规则改成可执行检查项而不是再记一遍。发布类教训入 `publish-ledger` 同目录的 `publish-lessons.jsonl`，工程类入 `docs/ENGINEERING_LESSONS_ZH.md`，一次操作的完整错误清单入 `writing/operations/`（见 `2027-01-02-发布错误清单与防复发规则.md`）。任何状态（发布/删除/成功）必须自己实查取证再记账，用户口述只作线索不作证据；对外文案禁用工程术语；账号沟通一律用名字不用编号。固化的终点是代码门禁：每条教训落三问——写文档了吗？进代码门禁了吗？有回归测试吗？三问不全 yes 不算固化完成。
- **发布经验复用铁律**（2027-01-02 用户训示）：每次发布从素材到成品反复打磨出的最优做法（排版、文案结构、话题策略、流程），必须沉淀进 `writing/operations/2027-01-02-发布经验复用手册.md`；**下次发布前先读手册直接套用**，不从零摸索。发布后把新打磨结论回写手册第一节、更新第三节问题状态；已解决问题的对应素材按发布后即清规则删除，不留残堆。
- 文档版本口径铁律：活文档（README、`GETTING_STARTED`、`USER_GUIDE`、`USER_ONBOARDING*`、`index.html` / `slides.html` 等）里的安装链接一律写 `releases/latest/download/<asset>`，禁止写 `releases/download/vX.Y.Z`——每次发版都会过期，新人照装必拿到旧二进制（2026-11-06 修过一次仍漏了三份，见 ENGINEERING_LESSONS 2026-11-18）。只有历史快照才保留当时版本号（`RELEASE_NOTES_v*.md`、`RELEASE_GATE_v*.md`、`docs/LAUNCH_ARTICLE_ZH.md`）。`ROADMAP.md` 的「当前源码版本」必须等于 `Cargo.toml` 的 `version`。`docs/PROGRESS.md` 是给旧链接用的重定向存根，禁止再抄任何版本号或完成度摘要（统一看根目录 `PROGRESS.md`）。三条都由 `tests/doc_version_contract.rs` 锁住；新增快照文档要同步该测试白名单并写明理由。
- 对外规模数字必须是门禁而非手抄：`docs/index.html` 的主题/封面套数由 `landing_page_catalog_numbers_match_source_registries` 对源码数组，`AGENT_PROTOCOL.md` 与 `src/help.rs` 的「N+ commands」由 `documented_command_count_lower_bound_matches_registry` 对 `help::COMMANDS`（「40+」表示 40–49，删到 39 或涨到 50 都红，数字从文档解析、真值从注册表取，不硬编码）。新增对外数字一律照此登记，别只写进文档。

## 实现语言铁律

- 仓库维护的脚本/工具一律用 Rust 实现（`src/bin/*.rs`；`scripts/*.sh` 只做转发壳）。
- 禁止新增 Python 脚本（`*.py`）：包括巡检/判定工具、对账脚本、一次性验证脚本、构建/发布辅助脚本，以及留在 `writing/` 里的临时生成脚本。
- 仅「万不得已或特殊情况」可以例外；例外必须在 PR 描述与 `writing/operations/` 操作记录里写明理由与不可替代原因，并标注「需用户确认 / 登记豁免」，完成用户确认并登记到 `tests/python_free_repo.rs` 的 `EXEMPT_PYTHON_PATHS` 前不得合入。
- 守卫：`tests/python_free_repo.rs` 检查跟踪与工作区零 `.py`（排除 `.agents/` 外部技能包），登记在 `invariants.toml` id=85。
- 守卫：`tests/rust_first_scripts.rs` 递归扫描全仓维护用 shell 脚本与 `.githooks/*` hook（只跳过历史取证快照 `writing/assets/`、外部技能包与构建缓存），出现判定逻辑或转发到不存在的 `src/bin/<name>.rs` 即红，登记在 `invariants.toml` id=90。
- 维护型 `src/bin/*.rs` 共用 `src/bin_support.rs` 的 `git_repo_root` / `project_root` / `exit_code` / `find_in_path` / `is_executable` / `run_inherit`，不要在二进制里再复制同一套路径与进程辅助。

## 常用验证

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run --all-features
./scripts/coverage.sh
./scripts/supply-chain.sh
./scripts/mutants.sh          # 改了核心逻辑后跑一次；只测相对 origin/main 的改动行
./scripts/check-invariants.sh # 红线→守卫对齐；改 AGENTS.md 红线/守卫测试名/check 依赖链后必跑
./scripts/check-gates.sh     # 门禁负向覆盖对账；改 Justfile 的 check 依赖后必跑（也在 CI test job 里）
./scripts/check-clean.sh     # 代码形态棘轮；拆短了用 --bless 同步降账
./scripts/pr-poll.sh <PR>    # 等 PR CI；CLEAN 且检查数 > 0 才退出 0，0 检查不算通过
./scripts/merge-gates.sh     # worktree 合并 origin/main 后一次跑完门禁；--fast 只跑便宜档
```

项目约定使用 `cargo nextest`，不是 `cargo test`。
等 PR 检查用 `./scripts/pr-poll.sh <PR>`，不要为每个任务在本地另写一份 `*-poll.sh`；一次性验证脚本也不要长期留在工作区，用完即删或合并进固定脚本。
`./scripts/supply-chain.sh` 跑依赖巡检（`cargo deny check`），并把 cargo-deny 版本钉死在脚本里。**不要直接跑裸 `cargo deny check` 当结论**：2026-11-29 实测同一份 `Cargo.lock`，cargo-deny 0.22.2 报 `advisories ok`、0.19.0 报两条 unmaintained error —— 0.22.0 把 `advisories.unmaintained` 的默认 scope 从 `all` 改成了 `workspace`，只查直接依赖。`deny.toml` 现已显式写 `unmaintained = "all"`，脚本负责让工具版本也一致。同理 `~/.cargo/advisory-db`（单数，cargo-audit 用）与 `~/.cargo/advisory-dbs`（复数，cargo-deny 用）是两条路径，别混。
`./scripts/coverage.sh` 跑覆盖率并卡**行覆盖**下限（默认 78%，实测 macOS 85.33%，以脚本输出为准；脚本默认先清旧插桩产物），CI `coverage` job 跑同一个脚本。注意 `cargo llvm-cov report` 的 `Regions` / `Functions` / `Lines` 是三列不同百分比，门禁卡的是 `Lines`，引用数字时说明是哪一列。
覆盖率现状、可自动验证与必须人工验证的边界见 [docs/TEST_COVERAGE_ZH.md](docs/TEST_COVERAGE_ZH.md)：
不变量（摘要截断上限、日期换算互逆、转义无裸元字符）由 `src/property_tests.rs` 的属性测试守住，改这几个函数先跑 `cargo nextest run --all-features property_tests`；形式化验证（Lean 4 / Kani）的取舍依据见 [docs/FORMAL_VERIFICATION_ZH.md](docs/FORMAL_VERIFICATION_ZH.md)，`verification/lean/` 只是决策记录、**不接 CI**，不得据此宣称「已形式化验证」。
新增微信 API 端点必须同时加一条打 `MockWechat` 的测试，浏览器自动化那部分不要用单测假装覆盖。
`./scripts/mutants.sh` 跑**变异测试**：覆盖率只说明「这行执行过」，变异测试才说明「这行改错了有人发现」。默认只测相对 `origin/main` 改动的行（实测约 100 秒/个：全量 4200 个变异体 = 100 小时以上，单模块几十个 = 一两小时，`--lib` 可把测试阶段从 30-60 秒降到 4 秒）；退出码 1 = 有存活变异体，必须补测试或把等价变异写进 `.cargo/mutants.toml` 的 `exclude_re` 并写明理由，**不要用 `continue-on-error` 换绿灯**。并行度别超过 4：8 路并行会把慢测试从 6 秒拖到 22 秒，让「已经抓住的变异体」被 SIGTERM 误判成超时（`scripts/mutants.sh` 的 `MAX_JOBS = 4` 对显式 `-j > 4` 会打印警告并封顶）。`tests/module_boundaries.rs` 是架构依赖边界检查（谁能看见谁），它自带走扫描器自检，别把那条自检删掉——删了整组规则会变成恒真。
`mutants.sh` 的差量档按 **merge-base** 取基点，不取两点差：`origin/main` 被并行会话推进后，`git diff origin/main HEAD` 会把别人改动的反向算成我的改动（实测 180 个改动块、src `+168/-3702`、`--list` 列出 32 个不属于那条分支的变异体**并以 0 退出**——静默错范围比报错坏，报错有人会看，0 退出码没人复核）。「相对基线的差量」是一份快照，squash 合并后必然归零：要补跑上一次的范围，`git checkout <那次的 squash 提交>` 再 `--base <它的父提交>` 连基线一起重现；想问「这个模块现在有没有人守」用 `--module <name>`，别依赖差量档。仍有一类本脚本不解决：差量来自提交而 cargo-mutants 匹配的是工作树文件，所以「树上有未提交的 src 改动且差量非空」会报 `Diff content doesn't match source file`（rc=5，会红）。详见 `docs/TEST_COVERAGE_ZH.md` 与 `docs/ENGINEERING_LESSONS_ZH.md` 的 2026-12-14 条。
`./scripts/mutants.sh --selftest` 用合成 `mutants.out/` 残留证明「被打断的一轮会被判红」而不是被报成「全部被抓住」，已进 `just fast` / `just check`（登记在 `gates.toml` 的 `mutants-selftest`）和 CI test job。进链的只是判读逻辑（秒级）；变异轮本身实测每个变异体约 100 秒，绝不要挂进 check。
`./scripts/mutants.sh --audit-exclusions` 把「每条 `exclude_re` 至少命中 1」做成常驻预检（成本是「条目数 + 1」轮 `cargo mutants --list --no-config` 清单生成，不编译不跑测试；墙钟随机器负载与条目数漂，别拿它当依据，真实跑之前会自动先做一遍）：cargo-mutants 对「谁都没匹配上」的排除**一个字都不说**，钉死坐标漂移后只会静默地多挂回十几个 Timeout。口径是同一条 regex 加与不加 `cargo mutants --list --no-config -E` 的条数差（用工具自己的正则引擎，不带配置，否则重叠正则会被误报成失效）。声明「这条排除指向的代码还没进本树」用条目上方注释里的 `@mutants-pending`：它 0 命中时只提示不红，一旦开始命中反过来要求删掉标记——否则豁免名单只会越积越厚。解析器必须同时覆盖单/双引号两种写法（本表两种混用，条数与分布以那份表为准），只 `grep "^  '"` 会得到一张没数完的全绿表。**它现在也在 CI**：`build.yml` 的 test job 有一步 `./scripts/mutants.sh --install --audit-exclusions`，每个 PR 与每次 push main 都跑（不进 `just check`：本地快速档养不起装工具 + 几十轮清单）；「那一步还在不在」由 `tests/gates_selftest_contract.rs::the_exclusion_audit_is_wired_into_ci` 对账（登记在 `invariants.toml` id=80），它只有一个调用点、不像 `--selftest` 那样另有 Justfile 半边，所以不给它一条自己的断言就回到 2026-12-16 那个「登记了但没人跑」的形状。
`scripts/*.sh` 与 `.githooks/*` 里，变量紧贴全角标点必须写成 `${var}`：macOS 自带的 `/bin/bash` 是 3.2.57（shebang 是 `#!/usr/bin/env bash`，没装 Homebrew bash 的机器正好命中它），它会把多字节首字节算进变量名，让门禁在**要报错的那一行**先崩成 127、把设计好的退出码吞掉。由 `tests/shell_portability.rs` 字节级扫描守住（invariants id=60），它不追踪引号状态、宁可过近似误报；`/bin/bash -n` 在 Linux runner 上跑的是 5.x，只证明语法能过，证明不了 3.2 兼容——那半只能靠 macOS 本地。
`invariants.toml` + `./scripts/check-invariants.sh` 把可机器守的红线逐条对齐到「守卫文件::符号 → `just check` 依赖链」：删守卫、改守卫函数名、或把门禁从 check 摘出去都会红，`--selftest` 用合成仓库证明检查器本身会红（11 个破坏场景，个数以 `./scripts/check-invariants.sh --selftest` 自己输出的那行为准，别在这里手抄）。新增一条机器可守的红线时同步登记，`kind=manual` 的条目必须写 `why`/`review` 且受 `max_manual` 上限约束——没有门禁可以是事实，但不能是默认。**边界**：它只证明凭据存在、符号在、门禁挂在 check 上，证明不了守卫充分（守卫被改成恒真空壳它抓不到，那靠守卫自带的可视自测和变异测试）；不要把「登记表通过」当成「红线已被证明」。

`gates.toml` + `./scripts/check-gates.sh` 做门禁**负向覆盖对账**：`just check` 每道依赖都必须在 `gates.toml` 登记覆盖方式（`selftest`/`tool`/`runner`/`manual`），表与 Justfile 双向一一对应——少登记一道、登记一个 check 里没有的、coverage 非法、声明 selftest 却没 `--selftest` 标志、标志在但没有任何 runner 真的调用它、why 太短都会红，`--selftest` 用合成仓库证明每种破坏形态都会红（场景数以 `./scripts/check-gates.sh --selftest` 自己输出的那行为准，别在这里手抄）。**登记不等于被跑**：2026-12-16 实测 clean / invariants / ci-actions 三道门禁在 `gates.toml` 里写着 `coverage = "selftest"`、脚本也确实支持该标志，但 Justfile 与 CI 里跑的都是不带标志的那一条，于是「把判定函数换成恒绿」没有任何门禁会红；现在这三道的 `--selftest` 已接进 recipe 与 workflow，而「调用点还在不在」由这条门禁本身对账。**`check-gates.sh` 自身不进 check 链**：它是 check 的审计者，挂进去就得给自己登记「怎么证明会红」，陷入无限递归；它单独跑并进 CI test job。**审计者自己也有人看着**：它不进 `gates.toml`（挂进去就得给自己登记「怎么证明会红」，无限递归），但 CI 里它那两条调用点（带 `--selftest` 与不带标志的量仓库那条）由 `tests/gates_selftest_contract.rs` 的 `the_auditor_itself_is_wired_in_ci` / `the_auditor_also_runs_the_real_reconciliation_in_ci` 对账，登记在 `invariants.toml` id=76。那边的判据是 `mentions_selftest` 的**副本而不是复用**：让被审计者调用自己的函数来出具自己的清白证明，那个函数一旦退化，两个洞会一起静默变绿。边界同 invariants：只证明「每道门禁声明了覆盖方式」，不证明覆盖充分。**门禁定义语义指纹冻结**（借鉴 factseal 的 `gates.lock`）：`gates.toml` 解析后的每道门禁五字段（name/coverage/script/tier/why，条目顺序与注释/空白不计）算出 SHA-256 存根目录 `gates.lock`；改动语义但没重新冻结、缺锁、锁损坏或 schema 不符都会让 `check-gates` 报红（fail-closed），审查后运行 `./scripts/check-gates.sh --freeze` 重新冻结。守卫 `tests/gates_selftest_contract.rs::editing_a_gate_without_refreezing_is_red_through_the_binary`（`invariants.toml` id=86）；边界：只证明相对上次显式冻结没有静默改动，不证明改动本身正确，重新冻结是审查动作不是自动放行。`tests/readme_commands.rs` 从真实 README 抽 `moonpub ...` 命令喂给 `Options::parse`，堵住「命令名还在但 flag 改了导致用户照抄失败」的方向；改 README 命令示例或 CLI 参数规则后它会自动跟。

`clean.toml` + `./scripts/check-clean.sh` 把**代码形态**记成可降账的预算：函数行数、控制流嵌套、参数个数三条阈值逐函数实测生产代码（豁免 `#[cfg(test)]`），账面值必须等于实测值——写胖不登记会红，拆短了不同步降账也会红，所以这张表只会随重构下降。存量超标记成 `[[debt]]`（每笔必须写 why），`--bless` 按实测重写账面，`--selftest` 用合成仓库证明坏账会红、好账会放行（场景数以 `./scripts/check-clean.sh --selftest` 的输出为准，不要抄进文档——抄了就得在每次加场景时同步，否则变成会说谎的自述）。表头那句 `# 历史债清单（N 笔）` 也一样入账：带了就必须等于在册 `[[debt]]` 行数，因为两份各自 `--bless` 的账本合并时 `[[debt]]` 行一起减、注释只留一份，表头会静默过期而 `reconcile` 看不见它（2026-12-16 #449 落到 main 后就是 37 行 / 表头 38）。计数是行级花括号配平的启发式，不等于 clippy 口径：`unsafe` 块、`match` 分支的 `=> {}`、结构体字面量和闭包体不算认知嵌套层。**边界**：它只证明「没有变脏」，证明不了代码已经整洁——后者靠 reviewer 和拆函数本身。

`./scripts/lint-docs.sh --changed` 会 lint 相对 `origin/main...HEAD` 的 Markdown 改动、当前未提交工作区中的 Markdown 改动，以及**未跟踪的新 Markdown**（隐藏目录除外，`.qoder/` 这类工具缓存天然出局）；本地改完文档后可以直接用它复查。不带参数的全量模式只 lint「已跟踪 + 未跟踪且未被 `.gitignore` 忽略」的 Markdown —— markdownlint 自带的 `**/*.md` glob 不认 `.gitignore`，会把 `output/` / `ready/` / `.workbuddy/memory/` 这些生成物与本机缓存一起扫进来（2026-12-13 实测 964 个错误里没有一个来自仓库文档）。

修改 `obsidian-plugin/` 或 CI 工作流时，额外运行：

```bash
cd obsidian-plugin && npm ci && npm test && npm run build
```

## 架构边界

**按模块分节的完整红线段落已移到 [`docs/ARCHITECTURE_BOUNDARIES_ZH.md`](docs/ARCHITECTURE_BOUNDARIES_ZH.md)，改规则改那份，别在这里加副本。**

共 218 条、175260 字节（`wc -c`），按下面的标题定位：

- 入口、路由与 HTTP 铁律（4 条）
- 字符串、编码与字符口径（6 条）
- 模块职责与分层（11 条）
- 素材摄入链路：飞书与照片（8 条）
- 外部参考与 CLI 入口（13 条）
- 产品定位与首次使用文档（7 条）
- Obsidian 插件（17 条）
- 渲染、封面与发布模块（22 条）
- 结构化输出与错误契约（21 条）
- 排版审计与草稿链路（6 条）
- 导出、发布与浏览器自动化（20 条）
- B 站对接（bili）（21 条）
- 小红书账号诊断（xhs-analyze）（6 条）
- 小红书搜索下拉词（xhs-keywords）（12 条）
- 小红书 Skill 上传（xhs-skill-upload）（8 条）
- 外链可达性探测（linkcheck）（8 条）
- YouTube 发布（youtube）（13 条）
- 画框重编码底座（image_frame）（2 条）
- 统一发布台账（publish-ledger）（4 条）
- 微信 IP 白名单（wechat_whitelist）（6 条）
- 微信 IP 白名单半自动辅助（whitelist_assist）（3 条）

## 微信发布约束

- 微信编辑器是 live web app，DOM 和文案会变；自动化步骤应优先软失败，不能影响 API 草稿推送主流程。
- 本地 `preview` / `--preview` 只表示本地 HTML 预览；`configure` / `test-yulan` / `ship` 里的 preview-send 才是微信公众号后台预览发送，不要混为一谈。
- 定位微信编辑器元素时优先用 DOM 结构、class、input value；不要依赖不稳定的 `textContent`。
- 创作来源当前稳定路径是 `.js_claim_source_desc` 打开 picker，`input[type="radio"][value="4"]` 选择，`.js_claim_source_selected` 验证。
- 微信编辑器设置行同时含"未声明"和"已声明"两个块，未选中块 `display:none` 但仍在 DOM：读状态必须检查可见性（`offsetParent`），`#js_original_open` 可见才是已声明，禁止用 `textContent` 包含匹配当状态。确认按钮必须限定在具体弹窗容器内（原创弹窗是 `.claim__original-dialog`，协议勾选在 `.original_agreement`，确定在 `.weui-desktop-dialog__ft`，都不在正文 `#js_original_edit_box` 内），禁止全局文本盲点"确定"。
- 原创弹窗的作者信息异步加载进可见 `input.js_author`：未就绪就确认会被"作者不能为空且不超过8个字"拦截且弹窗不关闭，必须等待就绪并支持校验失败重试。赞赏的正确入口是声明原创后点设置行 `.js_reward_open` 开关再在赞赏弹窗内确定；原创弹窗内的赞赏区域默认 `display:none`，点那个隐藏开关无效。留言真实状态是 `input.js_interaction_setting` 的 `checked`。
- 微信编辑器的 Vue 模型会忽略 JS 合成点击（`isTrusted=false`）：picker 类弹窗的"确认"按钮用 JS `.click()`/`dispatchEvent` 点了没反应（弹窗不关、设置不生效），脚本必须先取元素坐标（`getBoundingClientRect` + `scrollIntoView`），再由 Rust 侧 `page.click(Point)` 发 CDP 可信鼠标事件；`position:fixed` 弹窗 `offsetParent` 为 null，可见性判断要用 `getClientRects().length`。保存前必须先关闭残留弹窗（picker 未关会挡住保存按钮，导致整轮设置不落库）。
- 后台配置完成后必须显式点"保存为草稿"（`step_baocun`），设置只存在页面内存里，不保存不落库；保存后必须 `location.reload()` 复核（`step_fucha`）：原创 / 赞赏 / 留言 / 创作来源逐项按可见性读真实落库状态，重载后的页面状态是唯一成功标准。
- API push 的 HTML 优先使用微信更稳定的 `<section>` / `<p>` / `<table>` 和 inline CSS；避免依赖会被编辑器剥离的标签样式。
- 微信公众号后台预览发送 (`configure` / `ship` / `test-yulan`) 走同域 `fetch` 直调后端接口，必须显式提供接收微信号（`--to <wxid>` / `WECHAT_PREVIEW_TO` / `.moonpub/preview_to` 持久化文件）。首次成功后自动保存到 `.moonpub/preview_to`，后续运行不再需要输入；未配置接收人时 preview-send 步骤应提示一次并软跳过，不能阻断整个 configure 流程；`ship` 通过 push 步骤继承 configure/preview-send，实现一键到手机预览。
- `MOONPUB_DEBUG_PROXY=1` 打印请求实际选中的代理：微信 API、封面 CDN、AI、YouTube 上传共用 `http_client` 的同一份代理策略，所以这四类请求都会打出 `proxy=<addr>` 或 `proxy=<none>`。控制台 cookie 通道走 `http_client::agent_direct`（恒定直连，见该函数注释）因此没有这行日志。日志必须使用脱敏 URL，不能打印 `access_token` query。
- 微信 API 返回 `40164 invalid ip` 时，以本次错误中的 `current IP` 为准；若多次执行出现不同 IP，先判断系统代理、移动网络或 ISP 公网出口是否漂移，固定稳定出口后再加白名单，不要建议用户无限累积历史 IP。
- 配置里的资产路径（如 qrcode、cover）按 articles root 解析；文章内相对封面路径按文章所在目录解析。
- `Context/assets/qrcode.png` 只能作为不可扫码占位图保留，不能提交真实群二维码或个人二维码；真实二维码应放在本地未跟踪路径后再由 `qrcode` 配置引用，或留空隐藏二维码图片。
- `[footer].variant = "minimal"` 用于闲月隐林/随笔类结尾，只渲染 `follow_image` / `follow_text`；`community` 保留社群结尾。`[footer].qrcode` 为空或本地文件不可读时仍显示社群标题、介绍、规则和入群提示，但跳过二维码 `<img>`（空 `src` 在微信里是破图）。本地二维码路径会被 base64 内嵌为 data URI；cookie 推送模式会再把 data URI 解码上传 CDN 替换，避免被微信编辑器剥离。
- 社群二维码上方的“先关注公众号，再扫码入群”提醒应通过 `[footer].qrcode_note` 配置、文章 frontmatter `footer_qrcode_note` 或示例默认值维护，不要硬编码进 `render_footer`；这样个人账号话术可覆盖，通用渲染器也不会污染其它使用者。
- 文章可用 frontmatter `footer_variant` / `footer_qrcode` / `footer_qrcode_note` 覆盖当前渲染的 footer 副本：项目介绍、活动或社群文章可显式使用 `community`、真实二维码和单篇入群提示；生活随笔继续沿用全局 `minimal`。`footer_qrcode` 按 Articles 根目录解析，不能引用仓库占位图或提交真实二维码。
- frontmatter 标量解析仍是轻量手写解析，只支持本项目已知 key；双引号标量里的 `\n` / `\t` / `\"` / `\\` 会被还原，适合 `footer_qrcode_note` 这类单篇多行文案。不要把它误当完整 YAML parser，也不要把复杂 YAML 结构塞进 frontmatter。
- Cookie 模式草稿封面：`create_draft_cookie` 优先使用 `push_article_cookie` 显式上传 `<slug>.cover.{png,jpg,jpeg}` 得到的 CDN URL（`cdn_url0`）和数字 fileid（`fileid0`），为空才回退正文首个 https 图；不要把封面逻辑退回隐式正文扫描。`ship` 下载远程 `cover:` 时按 Content-Type / 魔数存真实扩展名，MIME 与字节不符会被微信拒绝（ret=200002）。`filetransfer?action=upload_material&type=image` 必须带 `writetype=doublewrite&groupid=1` 才返回真实 `cdn_url`，否则只有数字 fileid；不要用 fileid 拼造 CDN URL（operate_appmsg 会报 ret=-1）。

## 配置与环境

- `src/cli.rs` 的 `resolve_config` **不得假设「第一个非 flag token 就是文章路径」**：#168/#171 允许 flag 前置后，那个 token 可能是 flag 的值（`--author Alice`）、子命令名（`intake photos`）或自由文本（`new 我的 文章`），从它向上找会静默用错 author / theme，甚至加载无关项目的 `moonpub.toml`。必须走 `config_anchor_candidates` 收集全部候选（真实存在的路径优先、其余保持 argv 稳定顺序）再逐个向上查找，命中第一个即返回；不要靠维护「全局带值 flag 清单」来排除，那样会随新命令漂移。改 CLI 解析形状时必须用真实二进制做「同一批参数换顺序、产物是否一致」的对照。
- 配置优先级：环境变量 > `.env` / `~/.moonpub.env` > `moonpub.toml`。
- `WECHAT_SECRET` 不进配置文件，必须来自环境变量或本地 env 文件。
- AI provider 当前支持 `deepseek` / `openai`；默认仍是 `deepseek`。
- `DEEPSEEK_API_KEY` / `OPENAI_API_KEY` 只用于 `write` / `expand` / `polish` / `ship --ai`；`AI_API_KEY` 仅作本地实验 fallback。
- `[template].name` 用于 `configure` / `ship` 的 `moban` 模板插入步骤；未配置时该步骤必须软跳过。
- 非交互 `moonpub init` 必须生成可直接使用的当前目录配置；不要把示例占位路径写入真实初始化文件。
- `Config::from_toml` 是手写解析器，只支持本项目已知 key；扩展配置时补测试。

## 文档同步点

- 架构红线（模块职责、字符串与渲染契约、输出/错误契约、浏览器自动化）的唯一 真源是 `docs/ARCHITECTURE_BOUNDARIES_ZH.md`，共 218 条、按模块分节。在这里只留索引，**不要抄副本**：两份迟早分叉，分叉之后没人知道哪份是真的。新增或修改红线改那份。该文件保留逐条长句原文（未重排、未断行），是为了让「这条规则原来写的是什么」永远可追溯。
- 封面风格当前为 23 种：`dark` / `geek-black` / `blueprint` / `ai-lab` / `clean` / `minimal` / `warm` / `serif` / `gradient` / `literary` / `ink` / `sunset` / `forest` / `workflow` / `editorial` / `ai-art` / `swiss` / `swiss-dark` / `aurora` / `riso` / `noir` / `bauhaus` / `paper-red`（以 `moonpub layout-recipes` 与 `src/cover/mod.rs` 的 `STYLE_NAMES` 为准）。`geek-black` / `blueprint` / `ai-lab` 分别用于极客黑终端感、系统设计图纸感和 AI 实验室工程笔记；`paper-red`（纸本·朱砂）是暖纸底、墨色宋体大标题、朱砂强调与右下角「证毕」方块的编辑海报，日期取自 frontmatter `date`；`workflow` 用于产品介绍和自动化流程文章，固定表达 Markdown / 飞书秒记 / 照片素材进入 MoonPub 后到达手机预览，不要退化成只有标题和背景的文字海报。`editorial` / `swiss` / `swiss-dark` / `aurora` / `riso` / `noir` / `bauhaus` 是内容驱动、少文字的封面（分类小标 + 大标题 + 小作者，配色构图由标题与摘要确定性推导）。修改封面时不能只看 900×500 原图，还要检查中央 900×383 横版裁切、500×500 方形裁切和约 360px 缩略图；标题、产品核心和主要结果必须留在裁切安全区内。跑 `moonpub cover-safe-zone <article.md>` 可自动把三种裁切框叠到现有封面上、写出 `<slug>.cover-safe-zone.png` 并逐个视图报越界比例（`--json` 给结构化结论）；判定是像素启发式、不是文字识别，`preflight` 只把它当 warn 不硬拦发布，渐变背景封面必须肉眼核对预览图。
- 渲染主题当前为 32 种：`default` / `warm` / `dark` / `geek` / `geek-black` / `blueprint` / `ai-lab` / `paper` / `magazine` / `notebook` / `classic` / `forest` / `sunset` / `ocean` / `mono` / `editorial` / `zen` / `newsletter` / `academic` / `cyber` / `letter` / `mist` / `gallery` / `moonlit` / `porcelain` / `fieldnote` / `monokai` / `dracula` / `nord` / `one-dark` / `gruvbox` / `paper-red`。
- **配色红线（禁用黄色系）只有一份判据**：正文在 `src/theme.rs::YELLOWISH_THEMES`，封面在 `src/cover/mod.rs::YELLOWISH_STYLES`（`warm` / `serif` / `editorial` 是米黄·暖褐底；`literary` 是近黑底 + 金色细线，不在内）。四个消费者都从它取：安装向导的「偏黄」标注、`moonpub layout-recipes` 的推荐位（含单独的「⚠ 偏黄（不推荐）」行）、`cover` / `ship` 的隐式回退提示，以及 AI 草稿提示的守卫（`feishu_hint_never_guides_a_yellowish_theme` / `brief_never_names_a_yellowish_theme`，扫提示里引导的主题名）。改清单时对应的闸门是 `no_recipe_recommends_a_disabled_yellow_theme`（配方数据）、`layout_recipes_doc_never_suggests_a_disabled_theme`（文档可抄示例）、`yellow_hint_only_fires_when_the_user_did_not_pick_a_style`（提示边界），以及上面那两条 AI 提示守卫。别在文档或 SKILL 里另抄一份新清单。

- Block 模板当前为 20 种：`book-info` / `intro` / `callout` / `steps` / `summary` / `figure` / `checklist` / `key-points` / `pull-quote` / `cover` / `letter-card` / `scene-card` / `closing-card` / `compact-links` / `photo-grid` / `meta-strip` / `quote-card` / `divider` / `concept-card` / `emotion-card`。`compact-links` 用于渲染资料索引小字号链接行，适合 QunMind 日报的“参考来源 / 完整素材链接”区，也可用于“日更贴图”这类轻量图文贴片的原始素材 / 下一步索引；标题不再额外做链接，唯一链接入口应保留在完整原文 URL。
- `PROGRESS.md` 记录真实完成度；不要把本地单元测试通过写成真实微信端验证通过。
- 对外文章、项目复盘和"这个功能是怎么做出来的"类内容统一放 `writing/`，不要散落到聊天记录或新建零碎文档：阶段总览进 `writing/chronicle/INDEX.md`，单次操作进 `writing/operations/`（用 `./scripts/journal.sh \"标题\"` 起骨架），成稿进 `writing/articles/`，截图进 `writing/assets/`。记录必须带可复算的证据（提交号 / CI run / 命令 / 截图），没有证据的结论不写进文章。通用工程教训仍记 `docs/ENGINEERING_LESSONS_ZH.md`，两者分工是"以后不重犯"与"以后写文章"。
- 对外主推 release 前必须下载 release 资产跑 smoke test；源码构建二进制通过不能替代 release 二进制验证。
- `.cargo/config.toml` 的 `target-cpu=native` 只适合本地开发；CI/release 构建必须覆盖为可移植 flags，避免 macOS ARM64 上 `ring` 编译失败。所有会编译 Rust 的 CI job（当前 `test` / `coverage` / `windows-smoke`）都必须显式写 `env: RUSTFLAGS: ""`；新增 job 时照抄，不要依赖其它 job 的写法，否则会在 runner CPU 型号不同的批次上以 `SIGILL` 随机崩溃。
- release smoke 里 `new <title>` 生成的文件名保留标题大小写；Linux/macOS 的后续 `render` / `check` 路径必须与其完全一致。工作流统一使用小写连字符标题（如 `archive-smoke` / `windows-smoke`），不要依赖 Windows 的大小写不敏感行为。
- 当前入口文档（`README*`、`docs/GETTING_STARTED.md`、`docs/USER_GUIDE.md`、`docs/index.html`、`docs/slides.html`、`PROGRESS.md`）要跟最新源码能力和当前主推安装版本同步。
- 发布归档/快照文档（如 `docs/RELEASE_NOTES_v0.4.1.md`、`docs/LAUNCH_*`、`docs/WECHAT_REGRESSION_CHECKLIST_ZH.md`）保留当时的版本事实；不要为了“统一口径”随手改成新版本。
- `docs/moonpub.rb` 是带真实 `sha256` 的 Homebrew 维护模板；没有对应 release 资产的真实校验和时，不要只改版本号和下载链接。
