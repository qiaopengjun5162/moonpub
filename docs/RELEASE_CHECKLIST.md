# MoonPub 首版发布检查清单

这份清单用于决定一个版本能否对外发布。目标不是证明 MoonPub 已经生产稳定，而是保证技术用户能安全试用、知道边界、遇到问题能排查。

v0.4.1 最终可发布状态见 [LAUNCH_READY_ZH.md](LAUNCH_READY_ZH.md)，GitHub Release 发布说明见 [RELEASE_NOTES_v0.4.1.md](RELEASE_NOTES_v0.4.1.md)。

## 发布定位

- [x] README 第一屏说明：MoonPub 是本地公众号发布副驾驶，不是无人值守发布机器人。
- [x] README / README_zh 明确 Beta 状态、适用人群和限制。
- [x] 浏览器自动化说明清楚：不绕过扫码、验证码、平台审核、账号权限或最终人工确认。
- [x] `push` / `ship` 文档说明草稿成功后进入 `Articles/ready/`，不是 `published/`。
- [x] Homebrew 未发布时，不出现可直接 `brew install` 的用户路径。

## 安装与版本

- [x] `Cargo.toml` 版本号已确认：以 `Cargo.toml` / `moonpub --version` 为准（发版当时是 `0.4.32`）。
- [x] `CHANGELOG.md` 已包含本版本对用户有意义的变更。
- [x] GitHub release workflow 存在，tag 推送后应产出 macOS / Linux / Windows 资产。
- [x] README release 下载链接指向真实存在的版本和资产。
- [x] Windows 用户有 zip 下载说明。
- [x] release workflow 已补 macOS ARM64 资产目标。
- [x] release build 覆盖 `RUSTFLAGS`，避免继承本地 `target-cpu=native`。
- [x] PR CI 已覆盖 Windows 源码构建二进制的无凭证 smoke。
- [x] release workflow 已覆盖打包后的 Windows zip 资产 smoke。

## 本地无凭证体验

2026-06-23 已用源码构建二进制在 `/tmp/moonpub-local-check` 验证 `init` → `new` → `render` → `cover` → `check`；暂未自动打开 `preview`，避免发布检查时弹出 UI。

用一个空目录验证：

```bash
moonpub init
moonpub new "我的第一篇 MoonPub 文章"
moonpub render Articles/drafts/我的第一篇-MoonPub-文章.md
moonpub preview Articles/drafts/我的第一篇-MoonPub-文章.md
moonpub cover Articles/drafts/我的第一篇-MoonPub-文章.md --style literary
moonpub check Articles/drafts/我的第一篇-MoonPub-文章.md
```

期望结果：

- [x] 不需要微信凭证。
- [x] 生成 `.html` 和 `.draft.json`。
- [ ] `preview` 能打开本地 HTML。
- [x] `cover` 能生成 HTML；有 Chrome 时可截图。
- [x] `check` 能说明文章包是否完整。

## 微信凭证体验

详细步骤见 [WECHAT_REGRESSION_CHECKLIST_ZH.md](WECHAT_REGRESSION_CHECKLIST_ZH.md)。

真实触达微信前确认：

- [ ] `WECHAT_APPID` 已设置。
- [ ] `WECHAT_SECRET` 来自环境变量或本地 env 文件，未写进仓库。
- [ ] 本机 IP 已加入微信公众平台 IP 白名单。
- [ ] 已理解 `push` / `ship` 会调用微信 API。

建议验证顺序：

```bash
moonpub login
moonpub push Articles/drafts/文章名.md --render
moonpub configure --headed
```

期望结果：

- [ ] `login` 由用户自己扫码完成。
- [ ] `push` 创建微信草稿，写入 `.media_id`，本地文章包进入 `Articles/ready/`。
- [ ] `configure` 可见模式下能辅助配置已支持步骤。
- [ ] 微信后台仍由用户人工检查和点击发表。

## 自动化边界

- [ ] 自动化失败时不影响已经创建的微信草稿。
- [ ] 文档说明微信 UI 变化会导致步骤软失败。
- [ ] 最终发表动作默认不由 MoonPub 自动点击。
- [ ] 合集、封面图后台设置、发表按钮仍列为未完成或需人工确认。

## 分支保护（main）

`main` 自 2026-12-12 起受保护。配置不是 GitHub 的默认推荐值，是照这个仓库实际踩过的坑定的：

| 项 | 值 | 为什么这么定 |
|---|---|---|
| 必绿检查 | `test` `coverage` `msrv` `secret-scan` `windows-smoke` | 这 5 个是 `build.yml` 在 `pull_request` 上真正跑的 job 名（取自 main 提交的 check-runs，不是手写的） |
| strict（合并前要求分支跟上 main） | false | squash 流程下开它等于每次合并前强制 rebase，对单人仓库只是噪音 |
| admin 是否受限 | **true** | 不开的话仓库 owner 的 token 就能绕过，保护形同虚设 |
| 允许强推 / 允许删除 main | false / false | 回溯空 PR 那一轮差点用 `push --force` 收场 |
| 强制人工审批 | 无 | 单人仓库不能自审自批，开了会把自己永久卡死 |

由此带来三个操作变化：

1. **「没红」与「没跑」不再是一件事。** 以前 `gh pr checks` 报 `no checks reported` 也能直接合并（v0.4.15–v0.4.23 九个发版 PR 全是这么合掉的）；现在缺任一必绿检查，Merge 按钮不可用，`gh pr merge` 直接报 base branch policy 失败。
2. **合 release PR 的顺序固定了**：`./scripts/release-pr-check.sh --approve` → 等 5 个 job 全绿 → `gh pr merge <num> --squash`。原因见下一节第 3 步的「CI 真的跑过」。
3. **自己被卡住时不要找后门。** `enforce_admins=true` 意味着 CI 因基础设施故障（runner 排队、上游 429）挂住时，任何 token 都合不进去。唯一合规出路是临时改保护设置——去掉 `enforce_admins` 或那一项必绿检查，合完立刻改回来，并在 PR 描述里写清原因和恢复时间。**不要**换 PAT、不要把自己加进 bypass 列表：那和当初「合并不看 CI」是同一种病，只是换了个入口。

## 质量门禁

每次发版前至少跑：

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --tests --benches -- -D warnings
cargo nextest run --all-features
pre-commit run --all-files
```

发布相关或依赖变更时加跑：

```bash
cargo audit
cargo deny check
```

## 发版流程（实际生效机制）

**触发条件：只由用户明确要求。** 合并常规代码/文档 PR 不等于发版——release-please 自动开的「`chore(main): release X.Y.Z`」PR 在用户没开口时保持 open 当作待发批次：不要合并它，不要把 draft release 改成发布态（`gh release edit ... --draft=false`），不要手推 `v*` tag，也不要触发 `release.yml`。2026-12-23 实测：把每个小切片合并都接上发版链，一天内连出多个 patch 版本，用户明确要求改成「可以合并，但不要发布」。只有用户明确说「发版 / 发布 / 上线」时才从下面第 1 步走起。

release-please 自动开「`chore(main): release X.Y.Z`」PR，但合并后**不会自动构建资产**——根因是 release-please 用默认 `GITHUB_TOKEN` 创建 release/tag，而 GitHub 规定 GITHUB_TOKEN 产生的事件不会触发其它 workflow。所以 `release: published` 和 `push: tags` 都点不着火（v0.4.8/v0.4.9 都曾因此 0 资产）。

每一步：

1. 往 `main` 推 conventional 提交（`feat:`/`fix:` 会进 changelog，`style:`/`docs:` 默认不进）。
2. release-please 自动开/更新发版 PR。
3. **合并前过闸**，用脚本一次做完（只读，不批准任何东西；`--pr <num>` 可查指定 PR）：

   ```bash
   ./scripts/release-pr-check.sh            # 只检查
   ./scripts/release-pr-check.sh --approve  # 批准被扣住的 run，并等到全绿
   ./scripts/release-pr-check.sh --selftest # 只依赖 git：证明内容判据真的会变红
   ```

   - **只改版本元数据**：允许清单内置在脚本的 `ALLOWED_FILES` 里（`.release-please-manifest.json` / `CHANGELOG.md` / `Cargo.toml` / `Cargo.lock` / `ROADMAP.md`），本文不再抄第二份，免得两处漂移。出现 `src/` 说明它不是纯 release PR，脚本 exit 2，停下。
   - **这个版本真的有内容**（2026-12-13 补，同日收窄过一次，又加了一条）：四条只看 git 的判据——上一个 tag 之后 main 上没有会进 changelog 的提交（幻影发版）、PR head 落后 main **且差集里漏了会进 changelog 的提交**、新版本段里引用了上一个版本已发布的 commit（changelog 重列历史）、新版本段里同一条工作被列了两遍（merge 合并让 PR 标题那条 bullet 与分支提交重复）。任一命中 exit 4；引用的 sha、PR head 在本地取不到，或 head 的 CHANGELOG 里根本没有 manifest 宣称的那一段，都 exit 3，不猜。前三条共用脚本里的一份 `RELEASE_VISIBLE_TYPES`（= `.release-please-config.json` 里非 `hidden` 的 type：`feat` / `fix` / `perf` / `refactor` / `revert`，外加 `git revert` 写的 `Revert "…"`），并由 `--selftest` 拿 config 反向对账——白名单与 config 漂移本身就是红。
   - **为什么「落后」不能一律判红**（2026-12-13 实测的死锁）：release-please 只在有 user-facing 提交时才移动发版 PR 的 head，`docs` / `chore` 会让它锚点找对却打印 `No user facing commits found … - skipping`。所以「head 必须包含最新 main」这条判据一旦不看差集类型，就会被 main 上任何一条 docs 提交永久卡住，而唯一能清掉其它闸门的提交（`chore(evidence)` 重录）恰好是 hidden 型、只会让 head 更落后。#353 在 `ffea9c7` 上就是这么 exit 4 的。差集全是 hidden 时判据只打一行说明不阻塞：那种落后不丢任何会进 changelog 的工作，而且发版 PR 只改版本元数据（上面第一道闸已核过文件清单），合进更新的 main 不会覆盖别人的文件。
   - 反向的代价也要守住：只看类型不看内容，就会放过「tag 后只多了 docs」的空版本——旧幻影口径把这类提交算成新工作，段里一条 bullet 都没有也能全绿。所以幻影判据同样改成只数 user-facing，`--selftest` 场景 7 专门隔离它（那条场景里落后判据已收窄、重列判据因段空而抓不到，只有幻影判据会红）。`./scripts/release-pr-check.sh --selftest` 现有 10 个场景（`4/4/4/0/3/0/4/4/3/0`）。
   - **重复 bullet 这条判据为什么留放行口子**（2026-12-13）：`0.4.49` / `0.4.50` / `0.4.52` 三个版本的 Features 段里，同一条 `feat` 都被列了两遍（取证：`8aad46a` / `340c9e3` / `3de37c7` 都是两父的 merge commit，各自还带着分支里那条同 subject 的提交）。成因是 release-please 会拿 **PR 标题**给 merge 提交也写一条 bullet，标题等于分支某条提交的 subject 时两行文字一模一样。它和「重列历史」不同：两个 sha 都比上一个 tag 新，所以前三条判据全绿。处置口径是**单提交 PR 用 squash 合并**（重复必然消失），**多提交 PR 保留 merge**——`#324` 实测 11 条分支提交在 `0.4.46` 段里产出 7 条 bullet，squash 会压成一行，粒度是真实代价。已经躺在 main 上的 merge 提交改不掉，release-please 每次重算都会把同样的重复再生成一遍，所以判红之外必须留一条**显式、会打印出来**的放行：`RELEASE_ALLOW_DUP_BULLETS=1` 复跑，并把理由写进 PR。不许改判据，也不许手改发版 PR 的 CHANGELOG。
   - 判据不读 PR 的 diff，也不要求新版本段非空——`docs` / `chore` / `test` / `ci` 是 `hidden`，一个只含这类提交的版本段本来就没有 bullet，拿「段里有没有条目」当判据会误伤。真撞到幻影发版时的正确处置仍是**往 main 合一个 user-facing 提交让 release-please 重算**（#342 这样变成干净的 0.4.49，#349 同理）：`docs` / `chore` 推上去 PR 原样不动（run `49078338749` 实测，当时我按「推个提交就会自愈」等过一轮，没等到）。不要手改发版 PR 的 CHANGELOG。
   - **证据对应 PR head 自己的 tree（2026-12-13 把这句从「文档提醒」升级成机械判定）**：这一行跑的是 `$ROOT/scripts/evidence.sh check --at "$head_sha"`——源码哈希取自 `git ls-tree -r <ref> -- src` 的 blob 行，`evidence.json` 也从**同一个 ref** 读（`git show <ref>:evidence.json`）。于是它是提交的纯函数：同一个提交在任何机器、任何工作区状态下都复算出同一个值。旧写法有两处当天实测失真：① `source_hash()` 是 `find src -name '*.rs'` 扫工作区，一棵干净且 FRESH 的树只加一个未跟踪 `.rs` 就翻成 STALE，证据自称绑定 `commit` 却把没落库的文件算了进去；② 不带 `--at` 时读本地 HEAD，回答的是「我这个 checkout 有没有证据」，本地落后 main 时会对源码毫无证据的 PR head 打 FRESH（站在 `de9c35c` 跑 `--pr 353` 得 `FRESH: 1747 测试 / 82.12%`，同一分支 rebase 到 `3de37c7` 后变 STALE，差的是 #351 的 `src/radar/**`）。两处现在都由 `tests/evidence_contract.rs` 钉住，其中 `check_at_judges_that_commit_not_the_local_tree` 就是本节原先点名要求的那条「本地树新鲜而 PR head 过期」红场景。保守方向没丢：不带 `--at` 时，工作区里有未提交的**被跟踪** src 改动仍判 STALE（未跟踪文件不再计入）。失败关闭：不在 git 仓库、ref 解不开、`src` 树里一个 `.rs` 都没有，`evidence.sh` 一律 exit 3——旧实现在最后那种情况下两侧都哈希空输入（`e3b0c442…`）仍然相等，照样打 FRESH。PR head 在本地取不到时脚本直接 exit 3 并让你先 `git fetch origin`，**不许退回看本地工作区**；`evidence.sh` 自己的退出码和原话会先打出来，脚本再统一收敛成 exit 1。
   - **CI 真的跑过**：这是最容易漏的一条。release-please 用 `GITHUB_TOKEN` 开 PR，GitHub 在人工批准之前**根本不启动**它的 workflow run——run 记录存在，但 **job 数是 0**。v0.4.15 到 v0.4.23 九个发版 PR 全是这样合掉的：`gh pr checks` 只给一行 `no checks reported`（退出码 1），而当时合并这条路根本不看 CI，绿「Merge」按钮不校验（当时仓库没设 required checks）、`gh pr merge` 也不校验。所以那时「没红」和「没跑」在操作上没有区别。被扣住时先 `--approve`。

   2026-12-12 起 `main` 已设必绿检查（见上节「分支保护」），「job 数 0 也能合」这条路已经堵死。但脚本仍不可省：它额外负责识别「run 被扣住」和「这不是纯版本 PR」两件事，前者会让 PR 永远 blocked，后者合进去就是事故。

   退出码：`0` 可合并 / `1` 检查失败 / `2` 不是纯版本 PR / `3` 需要人工（run 被扣住、还在跑、一个检查都没有、内容判据缺本地数据、或 head 里没有 manifest 宣称的版本段、或本地解不开 PR head 因而判不了证据）/ `4` 这个版本没有新东西、在重列历史、或把同一条工作列了两遍。

   合并（`gh pr merge <num> --squash`）。release-please 通过 API 建 release + tag，配置里 `"draft": true`，所以此刻它是**草稿**——草稿不计入 `latest`，`releases/latest/download/...` 仍指向上一版，安装链接不会因为正在构建而 404。

   发版 PR 会抬 `Cargo.toml` 的版本，`ROADMAP.md` 的「当前源码版本」由 release-please 的 `extra-files` generic 更新器自动改写（行尾带 `x-release-please-version` 标记）。若 CI 在发版 PR 上报 `roadmap_reports_the_crate_version` 失败，说明标记或 `extra-files` 配置丢了——**先修这个再合并**，否则 tag 指向的提交本身过不了 CI。
4. **把草稿发布出去，用它生成 tag**（关键，否则 0 资产）：
   2026-12-31 起这一步由 `release-please.yml` 的 `publish-draft` job 自动完成：合并发版 PR 的那次 push 里，release-please 建出 draft 后立刻 `gh release edit vX.Y.Z --draft=false` 并用 `gh workflow run release.yml --ref vX.Y.Z` 显式点火（GITHUB_TOKEN 建的 tag 不会触发 `push: tags` / `release: published`，显式 dispatch 只产生一个 run，不再有需要取消的重复 run）。所以**正常情况下合并完只需等发布完成**；v0.4.78 那种「PR 合了 draft 没发布、两天 0 资产、锚点丢失把 CHANGELOG 撑爆」的链条由这一步兜住。

   自动 job 失败或要补发旧版本时才手动执行：

   ```bash
   gh release list --limit 3                 # 等到 vX.Y.Z 以 Draft 出现
   gh release edit vX.Y.Z --draft=false      # gh 用你的 token 建 tag，于是会点火
   git ls-remote --tags origin | grep vX.Y.Z # 确认 tag 已建、指向 main 上的合并提交
   gh workflow run release.yml --ref vX.Y.Z  # 显式点火（自动 job 失败时的兜底）
   ```

   手动发布（人用自己 token `gh release edit`）会同时触发**两个** `release.yml` run：`event=release`（publish 事件）和 `event=push`（gh 建 tag 的 push 事件）。两者都会完整构建 5 个平台，必须取消重复的那个：

   ```bash
   gh run list --workflow release.yml --limit 6 \
     --json databaseId,status,event,headBranch --jq '.[] | "\(.databaseId) \(.status) \(.event)"'
   gh run cancel <event=push 的那个 id>
   gh run watch <event=release 的那个 id> --exit-status
   ```

   保留 `event=release` 的那个即可；重复跑不会让资产变多，只会让 Actions 里多一条 cancelled 记录。

5. 终检（**必须是 11 个资产**）：

   ```bash
   gh release view vX.Y.Z \
     --json tagName,isDraft,isPrerelease,assets \
     --jq '{tag:.tagName,draft:.isDraft,pre:.isPrerelease,n:(.assets|length)}'
   ```

   预期 `draft=false`、`pre=false`、`n=11`（5 平台 × 二进制 + `.sha256`，外加 Obsidian 插件 zip）。`macos-15-intel` 是 x86 runner，排队经常比其他平台晚 5–10 分钟才起步，期间 `gh api .../actions/jobs/<id>/logs` 返回 404 是正常的（job 还没落盘），不要误判卡死。

   归档内容自 2026-12-22 起包含三个二进制：`moonpub`、`moonpub-guard`、`moonpub-mcp`（Windows 归档为对应的 `.exe`）；资产条目数仍是 11（文件名不变），`release.yml` 的打包 smoke 会解包并分别冒烟三个二进制。

   release run 里若某个 build job 长时间 queued 后被 `cancelled`（2026-12-22 v0.4.67 实测：`build (aarch64-apple-darwin, ...)` 自 07:37:35Z 排队约 15 分钟后 07:52:37Z 被取消、`runnerName` 空，run 判 `failure` 且 `release` job 被跳过），**不要重新发布 tag 或删 release**：`gh run rerun <run-id> --failed` 只重跑失败的 job（其余 success 保留，走 attempt 2），该 job 成功后 `release` job 会自动继续。同理，`release: published` 瞬间触发的那条 `release-asset-smoke` 在资产上传完之前必然 failure（0 资产中间态），资产齐全后手动 `gh workflow run release-asset-smoke.yml -f tag=vX.Y.Z` 再核一次即可。

6. **下载资产跑一次真实 smoke，不要只信 CI success**：见下面「发布后回归」。从 2026-12-17 起这一步有机检兜底——`.github/workflows/release-asset-smoke.yml` 在 `release: published` 后自己下载已发布资产，跑 `./scripts/release-smoke.sh --tag vX.Y.Z --assets-dir DIR --version-file FILE` 对账（名单 / `.sha256` / `--version` 三件事）。它跑的是**发布后取回的文件**，不是 `release.yml` 那次构建的 `$RUNNER_TEMP` 打包件，两者不是同一个对象。2027-01-01 起（v0.4.80 实测修）同一条对账由 `release.yml` 的 `release` job 在资产上传完后显式 `gh workflow run release-asset-smoke.yml -f tag=vX.Y.Z` 自动接上——**不能挂 `workflow_run`**：release.yml 由 publish-draft 用 `--ref vX.Y.Z` 派发，run 落在 tag ref 上，而 GitHub 的 `workflow_run` 只对分支 ref 的 run 生效（v0.4.80 那次 release 成功 4 分钟 smoke 仍一条 run 都没起，只能手点）。手动兜底仍是 `gh workflow run release-asset-smoke.yml -f tag=vX.Y.Z`。

### 发版完成的三条判据（缺一条就是没发完）

只合并了 release PR 不等于发布：release-please 建的是 draft，**tag 必须由人推**才会点火构建。任何时候怀疑「这版到底发了没有」，只看三条实测，不看 `CHANGELOG.md`（2026-12-16 v0.4.54 就曾止在「PR 合了、draft 在、tag 无、0 资产」，`latest` 停在上一版两天多）：

```bash
# 1) tag 必须存在
git ls-remote --tags origin "refs/tags/vX.Y.Z"
# 2)+3) draft=false 且资产数 = 11
gh release view vX.Y.Z --json isDraft,assets \
  --jq '{draft:.isDraft,n:(.assets|length)}'
```

- 缺 tag（常见形态：`gh release list` 有一行 `vX.Y.Z Draft`、资产 0 个、`latest` 还指着上一版）→ 把 tag 补在**发版提交**上（`git log -1 --format=%H origin/main -- .release-please-manifest.json`），`git tag -a vX.Y.Z <sha>` → `git push origin vX.Y.Z`；人推的 tag 会自动触发 `push: tags`，**不要再 `gh workflow run --ref`**。
- 顺带症状：缺 tag 时下一个 release PR 的 CHANGELOG diff 会膨胀到上百行（锚点丢失重列，v0.4.54 那次是 224 条 vs 真实 4 条）。补上 tag 后 release-please 几分钟内自行重算收敛，别关、别手改那个 PR。

### 构建失败：release 已发布但 0 资产

（v0.4.14 就栽在打包 smoke 的 `init` → `render` 上）此时该 release 往往 **0 资产**，而 `latest` 已经指向它，所有 `releases/latest/download/...` 安装链接立刻 404。

先分清是哪一种 0 资产，**处置完全相反**：

**场景 A：构建失败**（`gh run view <run> --json jobs` 里有 build job 是 `failure`）。资产本身是坏的，不存在可救的东西。处置顺序：先用 `gh release delete vX.Y.Z --yes --cleanup-tag` 撤掉空壳（`latest` 会自动回退到上一个有资产的版本），修好根因后以**新版本号**重发——不要给同一个 tag 重新上传资产，那会让 tag 与代码版本对不上。

**场景 B：上传失败**（所有 build job 都是 `success`，只有末尾 `release` job 失败，日志是 `softprops/action-gh-release` 报 `Resource not accessible by integration`）。资产是好的，只是 workflow 的 `GITHUB_TOKEN` 无权更新由 `github-actions[bot]` 建的那个 release——**重跑没用**（v0.4.23 两个 run 都是同一错误），**也不要删 release 重发**。直接从这次 run 的 artifact 手动补资产：

1. 取 artifact ID：`gh api repos/<owner>/<repo>/actions/runs/<run_id>/artifacts --jq '.artifacts[] | "\(.id) \(.name)"'`（6 个：`moonpub-{linux-amd64,linux-arm64,macos-arm64,macos-amd64,windows-amd64,obsidian-plugin}`）。
2. 逐个下载（**带认证头**，裸 `curl` API 会 401；每个单独一条命令，连着下容易被 SIGTERM）：
   `TOKEN=$(gh auth token); curl -sSL -H "Authorization: Bearer $TOKEN" -o <name>.zip "https://api.github.com/repos/<owner>/<repo>/actions/artifacts/<id>/zip"`
3. `unzip -t` 逐个验完整（v0.4.23 有一次下到一半只有 1.1M，ID 对得上大小对不上），再 `unzip -q -o '*.zip' -d dist`，应得到 11 个文件。
4. 用 `shasum -a 256` 对 `.sha256` 自检。旧资产（≤ v0.4.66）的 Windows `.sha256` 是 `Out-File -Encoding ASCII` 写的，内容是**大写 hex + CRLF**，末尾那个 `\r` 会被算进文件名（2026-12-17 对 v0.4.56 实测，报错是 `: No such file or directory64.zip`）。2026-12-22 起 `release.yml` 的 Windows 打包改为 `ToLowerInvariant()` + `WriteAllText`（小写 hex + 单行 LF，与 Unix `sha256sum` 同形），新资产可直接 `shasum -a 256 -c`；手工比对旧资产时必须自己取字段（`awk '{print tolower($1)}'`），或者直接把整个目录交给 `./scripts/release-smoke.sh`——它认这两种形状。
5. 在仓库目录上传（用 `-R` 和绝对路径，否则 gh 报 not a git repository）：
   `gh release upload vX.Y.Z -R <owner>/<repo> dist/* --clobber`
6. 再按下面第 6 步做发布后 smoke——手动补的资产同样要验 sha256、用发布二进制跑真实渲染。

> 想让发版全自动：给 `release-please.yml` 的 `token:` 换成 PAT（仓库 secret，非 `GITHUB_TOKEN`），这样 `release: published` 才会自动点火。当前仓库无可用 PAT，故走手动 publish 草稿。**同一个 PAT 还会顺带消掉第 3 步那个 `action_required`**——bot 用 PAT 开的 PR 不会被扣住，CI 会自己跑起来。在 PAT 到位之前，那一步靠 `./scripts/release-pr-check.sh --approve` 兜住。另一条等效路径是 `gh workflow run release.yml --ref vX.Y.Z`，但它绕过了 tag 与 draft 的对应关系，且不会留下 `event=release` 的记录，排查时更难判断「这次构建属于哪次发布」，因此不作为默认做法。

**2026-11-23 v0.4.24 实测：还有第三条路。** 合并发版 PR 后**直接在本地推 tag**（`git tag -a vX.Y.Z <release-commit> && git push origin vX.Y.Z`），由 `push: tags` 触发本流程。它同样不产生 `event=release` 记录，但**不会**丢掉 tag 与 draft 的对应关系：release-please 建的 draft 本来就把 `tag_name` 设成这次发布的版本号、`target_commitish` 设成 release commit，本地推一个同名 tag 之后，`action-gh-release` 按 tag 名就能找回那个 draft 并原地更新。

相比默认流程，它少了「先 publish 一个 0 资产空壳、`latest` 短暂 404」的窗口，也不需要事后取消重复的 run。代价是 tag 一旦推出去，构建失败只能重跑而不能换 tag。

这次末尾 `release` job **没有复现** `Resource not accessible by integration`（v0.4.23 曾两次撞上），但**根因未确证**——不要据此认为该问题已消失，撞上时仍按上面「场景 B」手工补资产。

验证过四次（v0.4.24、v0.4.47、v0.4.48、v0.4.49），但**默认流程仍按上面 3–6 步走**，推 tag 作为备选。选路时多一条实测判据：`release.yml` 的 `release` job 现在写死 `draft: false`（见 workflow 里的注释），所以 tag 路线是「资产上传完才发布」，`latest` 不会经历「先发布一个 0 资产空壳」的窗口；而默认第 4 步会把空壳先推成 `latest`，且同时点火 `release` + `push` 两个 run（v0.4.46 两个都跑完了，没按第 4 步取消）。反面代价没变：tag 一旦推出去，构建失败只能重跑而不能换 tag，所以推 tag 之前必须已经看到 `--approve` 把 5 个检查跑绿。

**tag 落点是 release commit，不是当时的 `origin/main` HEAD。** 2026-12-13 v0.4.48：过闸到合并之间并行会话把 main 推到了 `008725c`（PR #340），而发版提交是 `b64f11b`。tag 若打在 HEAD，发出去的二进制就含有一条不在 0.4.48 changelog 里的 feat。取法：`git log --format=%H -1 --grep="release X.Y.Z" origin/main`。

**tag 路线下「draft + 0 资产」是中间态，不是事故。** 2026-12-13 v0.4.49：merge 完 `gh release list` 立刻多出一行 `v0.4.49 Draft`（release-please 建的那个），`isDraft=true`、资产 0 个，而 `latest` 仍指 v0.4.48——`draft: false` 的 `release` job 要等五个平台的资产全传上去才把它翻成已发布。所以中途查到 0 资产不要慌着按「场景 B」手工补，先看 `gh run view` 里 `release` job 是不是还没跑；终检标准始终是 `isDraft=false` **且** 11 个资产。

### 陷阱：合并发版 PR 后立刻冒出一个「下一版」PR

症状：合并 `0.4.18` 的 release PR 后，release-please 又开了 `chore(main): release 0.4.19`，且它的 `CHANGELOG.md` diff 有上百行，把 `#150`、`#164`、`#207` 这些旧 PR 全部重新列了一遍（正常应该只有本次合并的那几条，例如 0.4.18 段只有 7 行）。

根因：那一跑发生在 `vX.Y.Z` tag **建好之前**，release-please 找不到「上次发布锚点」，于是回溯到一个很早的提交；发版 PR 用 squash-merge，release PR 的 head SHA 与合并后 main 上的提交 SHA 不同，也无法用作锚点（功能 PR 由并行会话合并，squash 与 merge 都有，见本节末那条重复条目）。

处置：**先重测，再决定关不关**。那个分支上只比 main 多一个 release commit，没有代码；一旦合并就会发布一份大量重复的 changelog。tag 已经存在且是 main 的祖先，下一次 push 到 main 时 release-please 会以它为起点重算。

2026-12-13 实测这个「重算」会真的发生，而且**会把假 PR 变成真 PR**：v0.4.48 合并后开出的 #342 diff 是 **262 行**（含 `3d73291`→已在 0.4.13/0.4.15、`2b8086f`→0.4.46、`64090c9`→0.4.33 这些历史重列），随后一次 push 到 main 让它重算，同一 PR 的 diff 掉到 **68 行**（head `8d34a858` → `880353b9`），只剩本次该发的三条。所以「关掉不要合」这条处置只在**你打算在那之前不再往 main 推东西**时无条件正确；如果本轮还要往 main 推（例如先合一个 evidence 重录 PR），推完之后必须重新量一次再判。

反过来，把 tag 压在合并之后**数秒内**推出去可以直接消掉这个窗口：v0.4.49 那次 `gh pr merge 342 --squash` 与 `git push origin v0.4.49` 在同一条命令里完成（04:36 前后），之后 `gh pr list --state open` 为空，假 PR 一次都没出现。默认流程第 4 步那种「等 draft 出现再人工 publish」的分钟级间隔，才是这个陷阱的来源。

**这是人工发 draft 的固有产物，无法在 workflow 里跳过**：`.github/workflows/release-please.yml` 曾经加过 `if:` 想跳过「合并发版 PR、tag 还没建」那次 push，结果 release-please 在同一次 run 里既建 draft 又算下一个 PR，整个 job 被跳过后 **draft 根本不生成，发版卡死**（v0.4.23 实际踩到，已 revert）。别再加这类 `if:`。同样的现象已连续复现五次（`#226` / `#232` / `#234` / `#236` / `#238`）。每轮按下面的判据关掉即可——宁可手动关一个空 PR，也不能让发版卡死。

判据：看到 release PR 的版本号跳变、但 main 上并没有新的 `feat`/`fix` 时，第一件事是看 CHANGELOG diff 有多长——几行是正常增量，上百行就是锚点丢了。别只靠行数：从新段落里抽两三个 commit 短 SHA，`git show origin/main:CHANGELOG.md | awk -v c=<sha> '/^## \[/ {ver=$2} $0 ~ c {print ver}'`，打出来的是早已发布的版本号才算钉死（2026-12-13 就是这样确认 #342 当时是假的）。参照系必须写 `origin/main`：发版提交只存在于远端，本地 `main` 落后一个提交时查本版新加的条目会直接得空结果（2026-12-13 拿本地 `main` 跑这条，`1629505` 就查不出来，差点误判成「这提交不在 changelog 里」）。

**另一种噪声，别误判成锚点丢失：功能 PR 用 merge（非 squash）合并时，同一条变更会在 CHANGELOG 里出现两次。** 2026-12-13 v0.4.49 实测：`**ai:** 草稿提示先判断再动笔，未决问题落 frontmatter` 有两行，分别指向 `8aad46a`（merge commit，两个父）与 `1629505`（分支内那条真实提交）；同段的 `**xhs:**` 只出现一次，说明去重不可依赖。它只多一行，撼不动「上百行 = 锚点丢了」这个阈值，但抽 SHA 做交叉验证时要避开这种重复对，否则会得出「同一个 commit 发过两次」的错误结论。

当时把它定性成「抽 SHA 时的噪声」，没当缺陷——于是 `0.4.50`（`340c9e3` / `1f749b6`）和 `0.4.52`（`3de37c7` / `fc670ea`）又各中一次，2026-12-13 统共三个版本段。**记成噪声而不配门禁，等价于没人知道**：后来的人（本轮的我）会重新推导一遍当成新发现。现已升级成 `release-pr-check.sh` 的第四条判据（C4，exit 4），口径、放行开关与取舍全部写在上面第 3 步，不在这里复述。

## 对外材料

- [x] README / README_zh 可直接作为项目首页说明。
- [x] `docs/GETTING_STARTED.md` 能引导新用户先跑本地体验。
- [x] `docs/USER_GUIDE.md` 有完整工作流。
- [x] `docs/LAUNCH_ARTICLE_ZH.md` 有中文发布文章发布稿，并已补 v0.4.1 release 与首跑 smoke test 口径。
- [x] `docs/LAUNCH_PLAN_ZH.md` 有面向队友和早期用户的目标、进度条、下一步计划。
- [x] `docs/LAUNCH_DEMO_ASSETS_ZH.md` 记录 v0.4.1 release 二进制生成的本地预览 HTML、封面 HTML、`check` 和 `status` 输出。
- [x] `docs/LAUNCH_SCREENSHOT_CHECKLIST_ZH.md` 有截图交付物清单。
- [x] `docs/WECHAT_REGRESSION_CHECKLIST_ZH.md` 有真实微信草稿回归清单。
- [x] 截图/录屏清单已准备：本地预览、封面和 `status` 已完成；真实微信草稿、`configure --headed` 等待真实回归。

## 发布后回归

**每次发版都要做（不要只信 CI success）**：

**机检不会自己跑，发版后要手动点一次**：`gh workflow run release-asset-smoke.yml -f tag=vX.Y.Z`（不填 tag = 用 `latest`）。`on: release: [published]` 只是聊胜于无的兜底——release-please 用默认 `GITHUB_TOKEN` 建 release，GitHub 规定该 token 产生的事件不触发其它 workflow，所以别指望发布自动带出这条 run（2026-12-17 v0.4.58 实测：发布后 2 分钟那条绿 run 是人工点的，`event=workflow_dispatch`）。点完必须核到三层输出：`SELFTEST OK：13 个场景全过` / 解包后 `moonpub X.Y.Z` + `rendered` / `[release-smoke] OK：11 个资产齐全且 sha256 一致、--version 输出与 tag vX.Y.Z 一致`。**判绿要绑 run id / job id，别绑 job 名**：2026-12-17 连跑四条 dispatch，job 全叫 `reconcile`，同时挂在 main HEAD `0617008` 的 check 列表上，两条 success 加两条 failure（failure 那两条是刻意的负向对照，不是回归）。按名字数一眼看去就是「main 有红叉」。

先看机检有没有报绿：`gh run list --workflow release-asset-smoke.yml --limit 3`，**并且核它真的产出过 job**（`gh run view <id> --json jobs` 非空）。一条 0 个 job 的失败 run 说明的是 workflow 文件本身被判无效（2026-12-17 撞过：`run:` 块的注释里写了空插值），跟资产好坏无关 —— 「没有红叉」和「跑过了」是两件事，`gh pr checks` 出现那五个 job 才算 CI 真的在跑。`gh pr checks` 报 `no checks reported` 时有两条**都完全静默**的成因，按核对成本从低到高查：先 `gh pr view <n> --json mergeable,mergeStateStatus`——PR 处于 `CONFLICTING` 时 GitHub 根本不跑 `pull_request` 工作流（run 要落在它临时造的 merge ref 上，官方行为），这与 workflow 文件好坏无关；再才怀疑文件被判无效。2026-12-17 两条同时撞中，起初把前者误记成了后者。它也不覆盖你本机平台的实际运行，所以下面两步仍然要做。**想知道这把尺还灵不灵，做一次负向对照**（2026-12-17 就这么干过，run `50093719244`）：`gh release create v9.9.9 --draft` 造一条无资产草稿 → `-f tag=v9.9.9` 点火 → 预期第 7 步把 `release not found` 软成 `::warning::`、第 8 步打印「linux-amd64 资产不在」后 exit 0、第 9 步打印 `[release-smoke] 发现 11 处不符` 并逐条 `缺资产`（含 `moonpub-obsidian-plugin-v9.9.9.zip`，插件包名跟着 tag 走）以 rc=1 收口 → `gh release delete v9.9.9 --yes` 删净，再核 `/git/ref/tags/v9.9.9` 是 404、`gh release list` 的 draft 数回到原值。**更好的靶子是仓库里现成的历史发布**：`-f tag=v0.4.8` 完全只读就能验红（它 `draft=false` 且 0 资产，第 7 步打印 `no assets to download`）。两条路径的 `gh` 报错不同名（draft 无 tag object 是 `release not found`，已发布无资产是 `no assets to download`）但后果相同：空目录 → 逐条 `缺资产` → rc=1，2026-12-17 两条都在 GitHub 上实测过（run `50093719244` 与 `50095651193`）。真正没在 CI 上验过的是「资产已上传但内容截断」——那只有 `sha256` 会红。也别顺手清 `/releases` 里那些 `Draft` 行：实测它们是 release-please 建的空壳，每条都有同名已发布对象带满资产，不进 `latest`、不影响安装链接。顺手核了一个一直写在本文档里但从没量过的前提：`gh api repos/…/releases?per_page=100` 全量 **73 条 = 63 已发布 + 10 draft**，其中「已发布且 0 资产」的还有 **4 条**（v0.4.8 / v0.3.1 / v0.3.0 / v0.1.0，都是自动化之前的早期发布）。所以「已发布但 0 资产」这个形状根本不用造，仓库里就有现成的历史靶子，`-f tag=v0.4.8` 一条只读 dispatch 就能验红。

```bash
# 1. 下载本机平台的资产，与 .sha256 逐字节比对
TAG=<本版 tag>            # 只有这一步需要填具体版本；安装链接本身仍写 releases/latest
BASE="https://github.com/qiaopengjun5162/moonpub/releases/download/$TAG"
curl -fsSL "$BASE/moonpub-macos-arm64.tar.gz.sha256" -o sha
curl -fsSL "$BASE/moonpub-macos-arm64.tar.gz" -o bin.tar.gz
[ "$(awk '{print $1}' sha)" = "$(shasum -a 256 bin.tar.gz | awk '{print $1}')" ] && echo CHECKSUM_OK
# 想用 `shasum -a 256 -c sha` 一步完成，就必须按 .sha256 里写的文件名保存（
# -o moonpub-macos-arm64.tar.gz）；存成 bin.tar.gz 会报 FAILED open or read。

# 2. 用这个二进制（不是 cargo install 的那个）跑一次真实渲染
./moonpub --version
./moonpub --articles <ws> render <article.md>
```

**隔离工作区必须带 `--articles` / `--config`。** 在仓库内部（如 `target/smoke-XXXX/`）跑 `init .` 会被
祖先目录的 `moonpub.toml` 命中，`new` 于是写进仓库自己的 `Articles/drafts/`（2026-12-13 踩过，报
`config already exists: .`）。正确写法：`./moonpub init ./moonpub.toml --yes` 后，每条命令都带
`--articles . --config ./moonpub.toml`。

「每条」包括看起来只读的那类：同日另一轮 smoke 给 `radar scrape` 省了这两个 flag，它照旧向上找到仓库
根的配置，把样本写进 `.moonpub/trends.jsonl`（已在 `.gitignore` 补了规则兜底，但 smoke 本身应当落在
隔离目录里，别靠 ignore 遮掉）。

CI 绿只说明源码能编译、测试能过；它不证明**发出去的那个二进制**可用（v0.4.14 的 0 资产、旧版仍带 `white-space:pre-wrap` 都属于这一类）。本轮安全修复的验证方式可作为模板：用 release 二进制跑 `export`，再把生成的 frontmatter 交给 TOML 解析器，断言注入载荷没有变成独立字段。

历史记录：

- [x] 下载 v0.4.0 macOS amd64 release 资产，确认 sha256 通过。
- [x] v0.4.0 macOS amd64 release 资产可在 Apple Silicon / Rosetta 环境运行 `moonpub --help`。
- [x] 下载 v0.4.1 macOS ARM64 release 资产，确认 sha256 通过。
- [x] v0.4.1 macOS ARM64 release 资产可运行 `moonpub --help`。
- [x] v0.4.1 macOS ARM64 release 资产可运行 `moonpub --version`，输出 `moonpub 0.4.1`。
- [x] 用 v0.4.1 macOS ARM64 release 二进制跑通本地无凭证体验：`init` → `new` → `render` → `cover` → `check`。
- [x] release workflow 在 `windows-latest` 上解压 `moonpub-windows-amd64.zip` 并跑通 `--version` → `--help` → `init` → `new` → `render` → `check`。
- [x] 2026-12-17：`release-asset-smoke` 首次在 GitHub 上真跑，`50091294694` 对 v0.4.58（latest fallback）与 `50093023764` 对 v0.4.44（显式非 latest tag）两条 success。
- [x] 2026-12-17：同 workflow 的负向对照 `50093719244` 对一次性空草稿 v9.9.9 真的红（`release not found` → 11 条 `缺资产`、rc=1），草稿已删净、无 tag 残留。
- [x] 2026-12-17：同 workflow 对现成的历史 0 资产发布 v0.4.8（`draft=false`、0 资产）也真的红（`50095651193`，`no assets to download` → 11 条 `缺资产`、rc=1），全程只读。
- [x] v0.4.1 tag 初次触发 release workflow，但 macOS ARM64 build 因 `ring` + `target-cpu=native` 失败，未产出 release 资产。
- [x] 如果更新了 README 中的版本号，确认链接可下载。
- [x] 记录真实验证结果到 `PROGRESS.md`，不要把本地测试说成真实微信验证。
- [x] 2026-12-13 v0.4.47 走第 196 行的 tag 路线：`git tag -a v0.4.47 c528dcb && git push origin v0.4.47`，只点火一个 `event=push` run（`49059452287`），终检 11 个资产、`draft=false`、`prerelease=false`，tag 对象 peel 到发版合并提交；`latest` 全程没指向过 0 资产版本。
- [x] 2026-12-13 下载 v0.4.47 的 `moonpub-macos-arm64.tar.gz`，`shasum -a 256 -c` 通过；用这个 release 二进制（不是本地 `cargo build --release` 那个）跑通 `--version` → `--help` → `init` → `new` → `render` → `check`（走到 `publishable: yes`），每步 `</dev/null` 断开 stdin 以复现 CI 的非交互条件。
- [x] 2026-12-13 v0.4.48 / v0.4.49 连续两轮走 tag 路线：v0.4.48 打在发版提交 `b64f11b`（不是当时已前进到 `008725c` 的 main HEAD），run `49063502938` 含 `release` 共 8 个 job 全 `success`，终检 11 个资产、`draft=false`；v0.4.49 的 merge 与 tag push 在同一条命令里完成，**之后 `gh pr list --state open` 为空**（上一轮同位置产生过 262 行的假 #342）。
- [x] 2026-12-13 下载 v0.4.48 的 `moonpub-macos-arm64.tar.gz`，`shasum -a 256 -c` 通过（先按资产原名保存）；`moonpub --version` → `moonpub 0.4.48`，它的 `xhs-keywords --help` 里 `intent` 出现 0 次（分桶说明是 0.4.49 才加的），与 0.4.48 的 changelog 一致；隔离目录里 `init --yes` → `new` → `render` → `check --json` 得 `publishable: true`。
- [x] 2026-12-13 v0.4.49 终检：run `49067459956` 含 `release` 共 8 个 job 全 `success`（`macos-15-intel` 那个最慢，单独多等了约 3 分钟），`isDraft=false` / `isPrerelease=false` / 11 个资产，`v0.4.49^{commit}` peel 到 `39384c1`，`releases/latest` 已指向 v0.4.49。中途（构建未结束时）查到的确实是 `isDraft=true` + 0 资产、`latest` 仍指 v0.4.48，即上面那条「中间态」说明的来源。
- [x] 2026-12-13 v0.4.49 发布后 smoke：下载 `moonpub-macos-arm64.tar.gz` 按原名保存后 `shasum -a 256 -c` 得 `OK`；`moonpub --version` → `moonpub 0.4.49`；隔离目录 `init ./moonpub.toml --yes` → `new` → `render` → `check --json` 得 `publishable: true`（`effective_theme: default`），产物全部落在 `target/smoke-0449/Articles/drafts/` 而非仓库自己的 `Articles/`。**两条本版 feat 都做了正向比对**（而不是只看「命令能跑」）：`xhs-keywords --help` 在 0.4.48 只有 `--json returns every node with its suggestions.`，在 0.4.49 多了分桶说明与 `intent` 块描述（`grep -ci intent` 从 0 变 1）；`open_questions` / `not_recommended` 两个提示串用 `strings` 在 0.4.48 二进制里各 0 次、在 0.4.49 里各 1 次。**边界**：顶层 `--help` 与 `write --help` 在两版逐字节相同（只差版本号），所以上面两条只证明代码进了发布产物，不证明行为——提示的实际效果仍未用真实模型验证（见 `PROGRESS.md` 对应条目）。
- [x] 2026-12-13 v0.4.51 走默认流程（release-please 先建 draft，人工翻发布）：#349 合并成 `de9c35c`，run `49087790101` 建 `v0.4.51` draft（当时 tag 还不存在，`gh api .../git/ref/tags/v0.4.51` 返回 404），`gh release edit v0.4.51 --draft=false` 才让 GitHub 建 tag，两个 `event=release` run（`49088166399` / `49088166213`）均 rc=0，终检 `isDraft=false` / 11 个资产 / `releases/latest` → v0.4.51。**tag 形状与 v0.4.50 不同**：v0.4.50 是 release-please 自建的带注释 tag 对象（`3f2c7b41` peel 到 `2d0f068`），v0.4.51 是 GitHub 在 publish 时建的轻量 tag（`git for-each-ref --format='%(objecttype)'` 直接给 `commit`）；两者都 peel 到发版提交，但「tag 是不是带注释」可以反推这个 tag 是谁建的。
- [x] 2026-12-13 用 v0.4.51 的 release 资产做 smoke：`gh release download v0.4.51 -p 'moonpub-macos-arm64.tar.gz*' --clobber` 按资产原名保存后 `shasum -a 256 -c` 得 `OK`，`moonpub --version` → `moonpub 0.4.51`，隔离目录里 `init ./moonpub.toml --yes` → `new` → `render` → `cover` → `check --json` 全部退出码 0 且 `publishable: true`。`cover` 打了「封面配色偏黄：没有指定风格，用的是默认 `editorial`」——这是用户未选风格时的预期提示，不是错误。
- [x] 2026-12-13 发版后 release-please 立刻重开 #353（`chore(main): release 0.4.52`，08:36:03Z）：GitHub 侧 `mergeable=MERGEABLE`、`gh pr checks` 只给 `no checks reported`（run `49087947163` 被扣在 `action_required`），而 `./scripts/release-pr-check.sh --pr 353` 在「只改版本元数据 ✓」和「FRESH: 1747 测试 / 82.12%」之后 exit 4：`refs/tags/v0.4.51 之后 main 上只有 release-please 自己的提交——这个版本没有新东西`。这是内容闸第一次在真实 PR 上拦住「形式上可合、净新增 0」的发版。同一轮里它自己转绿了：09:02 `feat(radar)` velocity（#351）经 `3de37c7` 落进 main，release-please 把 head 从 `db4d47e` 换成 `652923a`，重跑同一条命令得 `content: 3 个新提交，段内无重列 ✓`——没动一行 CHANGELOG。这两次输出就是「自愈只能靠 user-facing 提交」的正/反两个样本。
- [x] 2026-12-13 隔离 smoke 同时验证了两条纪律：带 `--articles . --config ./moonpub.toml` 的 `radar scrape` 把样本写进隔离目录的 `.moonpub/trends.jsonl`、不碰仓库根（主工作区文件 mtime 逐个复查未变）；但任何追 status 的命令都会在仓库根留下 `.moonpub/status.jsonl.lock`（0 字节 flock 文件），它当时既没被跟踪也没被忽略，`git status` 因此变脏，本轮补进 `.gitignore`；`status.jsonl` 本体仍是跟踪着的运行日志，删除跟踪需要和并行会话协调，另开一次操作。
- [x] 2026-12-17 拿已发布的 v0.4.56 资产当数据跑通新建的对账器（此时 `release-asset-smoke.yml` 还不可能跑过，所以只能本地取证）：`gh release download v0.4.56` 拿到 11 个资产后，`./scripts/release-smoke.sh --tag v0.4.56 --assets-dir DIR` 退出码 0（11 个资产齐全且 sha256 一致）；`--list-assets` 的输出与 `gh release view v0.4.56 --json assets` 的资产名逐行 `diff` 干净。五类坏形态逐条精准变红：假 tag（2 条，都是插件包名）、篡改资产（1 条，带两侧 hash）、删插件包（2 条）、空目录（11 条「缺资产」，即 v0.4.14 的形状）、`--version` 输出与 tag 不符（1 条，带实际输出）。同一个发布二进制在本地隔离目录跑完 `--version` → `--help` → `init` → `new` → `render` → `check` 均 rc 0，证明 workflow 里那步不是凭空写的。**边界**：以上是本地对历史资产的取证，不证明新 workflow 本身能在 GitHub 上跑起来（首次 `release: published` 点火尚未发生）；不得据此宣称「已发布资产检已在 CI 验证」，那要等下一次真实发版的 run 记录。
- [x] 2026-12-22 v0.4.67 发版：归档首次含三二进制、Windows `.sha256` 首次真实小写 LF。#547（归档打包 guard/mcp）落 `8f7ceec`（07:06:49Z）；#548（evidence 重录，3062 passed / 行覆盖 81.74%，`source_hash=ceafb9c4…`）落 `c1ed6f9`（07:23:26Z）；PR #546 head 经 `chore(merge)` 合入 main 的 `c1ed6f9` 得 `f1fcc2c`，`release-pr-check.sh --approve --pr 546` 判 FRESH + 内容闸通过后合并为 `37f0bfa`（07:31:26Z）；draft 发布（07:32:19Z）生成轻量 tag `v0.4.67`（`ls-remote` = `37f0bfa`），重复的 `event=push` run `51001128894` 已 cancel。run `51001129830` attempt 1 中除 `build (aarch64-apple-darwin…)` 外全 success（Windows runner 跑通三 exe 打包与 guard/mcp 断言），该 job 自 07:37:35Z queued 约 15 分钟后 07:52:37Z 被 cancelled（`runnerName` 空），run failure 致 `release` job skipped；`gh run rerun 51001129830 --failed` → attempt 2 只重跑失败 job，macos-arm64 数分钟后 success、`release` 跟着 success。`release: published` 瞬间 `release-asset-smoke`（`51001129763`）在 0 资产时 failure（预期中间态），资产齐全后手动 `gh workflow run release-asset-smoke.yml -f tag=v0.4.67` 得 `51008458715` success，三层输出齐全：`SELFTEST OK：13 个场景全过` / `moonpub 0.4.67` + `rendered` / `[release-smoke] OK：11 个资产齐全且 sha256 一致、--version 输出与 tag v0.4.67 一致`。合并后 release-please 立刻开了 `#549 chore(main): release 0.4.68`（5 文件 `+256/-4`，CHANGELOG 重列历史 252 行、锚点丢失），`release-pr-check.sh --pr 549` exit 4「这个版本没有新东西」→ 关闭（closedAt 08:13:25Z）并删远端 release-please 分支，`gh pr list --state open` 为空。**Windows `.sha256` 修复实证**：下载 `moonpub-windows-amd64.zip.sha256` 为 92 字节、小写 hex + 两空格 + 文件名 + 单 LF（`od -c` 里没有回车符），本机 BSD `shasum -a 256 -c *.sha256` 五个全部 `OK`。`moonpub-macos-arm64.tar.gz`（9.75MB）解包含 `moonpub` / `moonpub-guard` / `moonpub-mcp` 三二进制：`--version`→`moonpub 0.4.67`、`moonpub-guard command "ls -la"`→`ALLOW`、`redact "13800138000"`→`138****8000`、`command "rm -rf /"`→`BLOCK`（rc=1）、`moonpub-mcp` initialize 响应含 `"serverInfo":{"name":"moonpub","version":"0.4.67"}`；隔离目录 `init ./moonpub.toml --yes` → `new` → `render` → `check --json` 得 `publishable: true` / `effective_theme: default`；本机 `./scripts/release-smoke.sh --tag v0.4.67 --assets-dir /tmp/moonpub-v0.4.67-assets --version-file …` rc=0。**边界**：本机是 macOS arm64，只实跑 macos-arm64 归档，Windows / Linux 归档只核 sha256 与 CI 打包 smoke。

备注：当前开发机是 Apple Silicon。v0.4.0 macOS 资产只有 `macos-amd64`，已验证可下载、sha256 通过、`--help` 可运行，但 `--version` 不存在，且非交互 `init` 写入 `/path/to/ObsidianMain` 导致本地首跑失败；v0.4.1 已重新触发 release workflow 并成功产出 macOS ARM64/AMD64、Linux ARM64/AMD64、Windows AMD64 资产。macOS ARM64 资产已完成本地 smoke test，Windows 侧同时有源码构建 PR smoke 和打包 zip release smoke——这组证据是 **v0.4.1 当时**的对外主推依据，当前版本以 GitHub `releases/latest` 为准。

## v0.4.1 首发剩余工作

- [x] 用 release 二进制生成本地预览 HTML。
- [x] 用 release 二进制生成封面 HTML。
- [x] 记录 `moonpub status` / `moonpub check` 的安全输出。
- [x] 用普通系统浏览器或专门截图流程导出本地预览截图。
- [x] 用普通系统浏览器或专门截图流程导出封面截图或 PNG。
- [ ] 在有真实凭证且不泄露 secret 的环境中完成微信草稿回归。
- [x] 发布文章配图后再对外发布。

备注：2026-06-24 尝试用 Codex 内置浏览器打开本地 `file://` HTML 导出截图时，被 Browser Use URL policy 阻止；这属于当前工具安全边界，不代表 MoonPub 生成的 HTML 失败。
