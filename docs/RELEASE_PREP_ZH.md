# MoonPub 下一版发版准备（0.4.78 之后）

> 核实时间：2026-12-29。核实方式：GitHub PR 列表与合并状态、`main`
> 提交顺序、`.release-please-manifest.json`（当前 `0.4.78`）、
> `Cargo.toml` 版本（`0.4.78`）、release-please 开出的发版 PR #697。
> 本文是**本批次**的准备清单；通用发版机制（分支保护、release-please
> 陷阱、资产终检、0 资产处置）以
> [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md) 为准，本文不复制第二份，
> 只引用它。两者冲突时以 RELEASE_CHECKLIST 的实测记录为准并回头修本文。

## 一、先纠偏：当前真实状态

- `0.4.78` 的发版 PR #606 已合并，`main` 上的 manifest 与 `Cargo.toml`
  均为 `0.4.78`。
- #690（逐平台 AI 标识闸门）、#691（Skill 部署）、#692（发布经验规范）、
  #693（feedback lesson）、#694（失败轨迹）、#695（AI 法合规映射）、
  #684（定位决策）在提交顺序上位于 0.4.78 发版提交**之前**，已随
  0.4.78 进入 `CHANGELOG.md`（如 #693 已列在 0.4.78 段），**不在下一版
  范围内**，不要在下一版说明里重复宣称。
- release-please 已自动开出发版 PR #697（`chore(main): release 0.4.79`），
  当前 open。它只是待发批次：**没有用户明确说发版，就不合并它**，
  也不发布 draft、不推 tag（RELEASE_CHECKLIST「发版流程」触发条件）。
- #697 当前**不可直接合并**：其 `CHANGELOG.md` 新增约 272 行，重列了
  #645、#682、#686 等已在 0.4.78 段发布的条目。这是
  RELEASE_CHECKLIST 记录过的「锚点丢失、重列历史」形态，常见原因是
  上一版 tag 尚未建好。处置顺序：先按 RELEASE_CHECKLIST「发版完成的
  三条判据」核 v0.4.78 的 tag 是否存在、release 是否 draft、资产是否
  11 个；缺 tag 先补 tag 在发版提交上，等 release-please 在下一次
  `main` 推送后自行重算收敛。**不要手改 #697 的 CHANGELOG，不要关掉
  它了事**（关掉后重算仍会生成同样的重列）。本文合并（docs 提交）本身
  不会让它重算——`docs` 是 hidden 类型，这一点 RELEASE_CHECKLIST
  已实测记录。

## 二、下一版范围（0.4.78 之后已合并）

以下 7 个 PR 均已核实为 merged，提交位于 0.4.78 发版提交之后、
`main` 当前 HEAD（#699）为止：

| PR | 类型 | 内容 | 进 CHANGELOG |
|---|---|---|---|
| #696 | docs | README 首屏定位 Agent 时代控制平面 | 否（hidden） |
| #698 | docs | SDD 规范驱动开发模板（docs/sdd/） | 否（hidden） |
| #700 | feat | 公众号发布路径接 AI 标识硬拦截 | 是 |
| #701 | docs | 平台适配统一接口与自测审核规范（南向接口） | 否（hidden） |
| #702 | feat | 存量平台适配器描述符与 L0-L3 暂定定级 | 是 |
| #703 | docs | SB-PROBE 真机分类报告规范（X/YouTube 升 L1 判据） | 否（hidden） |
| #699 | docs | 小红书运营 skill 与选题复盘涨粉策略 | 否（hidden） |

说明：

- `docs` 在 `.release-please-config.json` 里是 hidden，5 个 docs PR
  不会出现在自动生成的 CHANGELOG 段里。对外发版说明若要提它们，
  在 GitHub Release 说明或发布文章里另行补充，**不要手改发版 PR 的
  CHANGELOG** 去塞 docs 条目。
- 本批次真正改变运行时行为的只有 #700（公众号 AI 标识硬拦截）与
  #702（描述符与定级数据 + 离线契约测试）。发版说明的头条应是这两项，
  其余是规范与文档沉淀，不要包装成新功能上线。
- 版本号以 release-please 重算后的结果为准（当前 PR 写的是 0.4.79，
  重算后若变化以新 PR 标题为准），本文不预先锁定版本号对外宣称。

## 三、发版前检查清单

合并发版 PR 之前逐项过，任一不满足就停：

- [ ] 用户已明确说发版（合并常规 PR、本文合并，都不等于发版授权）。
- [ ] #697 已重算收敛：CHANGELOG 新段只含 0.4.78 之后的工作，
      抽查两三个 commit 短 SHA 不在旧版本段里（判据见
      RELEASE_CHECKLIST 第 3 步；优先跑
      `./scripts/release-pr-check.sh --pr 697`，退出码 0 才继续）。
- [ ] CI 五项必绿检查全绿且**真的跑过**：`test`、`coverage`、
      `windows-smoke`、`msrv`、`secret-scan`。release-please 用
      `GITHUB_TOKEN` 开的 PR，workflow run 可能被扣住、job 数为 0；
      「没红」不等于「跑过」，被扣住时用
      `./scripts/release-pr-check.sh --approve` 批准并等全绿。
- [ ] markdownlint 过：新增文档标题与列表前后留空行（MD022/MD032，
      #699 曾因此 test 红）；本地可用仓库的
      `.markdownlint-cli2.yaml` 配置自查，CHANGELOG 是忽略项、
      不手改。
- [ ] 版本同步：发版 PR 内 manifest、`Cargo.toml`、`Cargo.lock`、
      `ROADMAP.md`（extra-files 自动改写）四处版本一致；CI 若报
      `roadmap_reports_the_crate_version` 先修标记再合并。
- [ ] README 双语首屏与本批次一致：`README.md` / `README_zh.md`
      的定位表述（#696）、文档入口（南向规范、注册表、probe 规范、
      本文档）链接可达；不出现未发布功能的宣称（见第五节）。
- [ ] Skill 清单更新：`.workbuddy/skills/` 现有
      `moonpub-wechat-publish`、`moonpub-pr-merge`、`moonpub-xhs-ops`
      三个，与 [SKILL_DEPLOYMENT_ZH.md](SKILL_DEPLOYMENT_ZH.md) 清单
      对账；本批次新增的 xhs-ops 已在清单内，发版前再核一次部署目标
      与回滚说明没过期。
- [ ] 本地环境提示（只提示、不代操作）：用户本地
      `~/Code/Rust/moonpub` 落后 GitHub `main`，发版后需本地
      `git pull` 并重新 `cargo install`（或下载 release 资产），
      否则本地二进制仍是旧版；Obsidian 库内 `moonpub.toml` 可能过时，
      发布前核对。

## 四、真机复测清单（发版说明必须诚实标注）

以下均**尚未真机复测**。它们不阻塞发版（本批次以规范与离线契约测试
为主），但发版说明必须按右列口径标注，暂定级不得对外宣称：

| 项 | 现状 | 发版说明口径 |
|---|---|---|
| 公众号 AI 硬拦截拒绝路径（#700） | 离线测试覆盖三态与拒绝顺序；未真机跑未声明 `ai_declared: wechat` 的真实推送拒绝 | 写「离线测试覆盖，真机拒绝路径待复测」，不写「已实测拦截」 |
| 公众号 `update-draft` | 沿用警告、不硬拒（只更新已有草稿） | 明说 update-draft 仍是警告口径，发表前人工勾选平台 AI 声明 |
| 贴图车道门禁 | 维持原门禁，未随 #700 改动 | 不宣称贴图车道已接同一硬拦截 |
| 抖音 / 快手审核终态回读 | 图文包可提交，审核终态待核实，未记 Published；暂定 L2 | 写「提交后审核终态需人工确认」，不写「已发布闭环」 |
| X / YouTube probe 升 L1（#703） | 只有规范、schema、示例与离线契约测试；无真机分类报告，两者维持 L0；YouTube 只读 probe 入口未实现 | 写「维持 L0，升 L1 判据已定、真机报告未产生」；示例不是证据 |
| 存量适配器 L0-L3 定级（#702） | 暂定级，依既有真发证据映射；统一 runner 与逐平台真机复测未落地 | 只写「暂定定级（内部台账）」，不对外宣称级别；超一个发版周期未复测降一档 |

真机复测的执行顺序建议（有真机窗口时）：先公众号拒绝路径（成本最低、
只建草稿不发表），再抖音/快手终态回读，最后 X probe 真机分类报告；
YouTube 要等只读 probe 入口实现后才能跑。每次复测按
[PLATFORM_PROBE_REPORT_ZH.md](PLATFORM_PROBE_REPORT_ZH.md) 的报告形状
留脱敏证据，原始截图/DOM 只留本机记哈希。

## 五、发版步骤与回滚

步骤细节以 RELEASE_CHECKLIST「发版流程」1–6 步为准，本批次只强调
顺序与判据：

1. 过第三节清单，`release-pr-check.sh` 退出码 0、CI 五项全绿后，
   squash 合并重算收敛后的发版 PR。
2. 合并后 release-please 建的是 **draft** release，不会自动构建资产
   （`GITHUB_TOKEN` 事件不触发其它 workflow）。按 RELEASE_CHECKLIST
   第 4 步人工发布 draft 生成 tag，或走 tag 路线；tag 必须落在
   **发版提交**上，不是当时的 `main` HEAD。重复的 `event=push` run
   要取消，只留一个构建 run。
3. 终检三条判据缺一不可：tag 存在、release `draft=false`、资产
   **11 个**（5 平台二进制 + `.sha256` + Obsidian 插件 zip）。
4. 产物校验：下载本机平台资产，`shasum -a 256 -c` 与 `.sha256`
   对账，用**发布二进制**（不是本地构建）在隔离目录跑
   `--version` 与一次真实渲染；再手动点一次
   `release-asset-smoke` workflow 并核三层输出。CI success 不等于
   发出去的二进制可用。
5. 本地更新提示：发版完成后提醒用户本地 `git pull` +
   `cargo install` 更新，或换用 release 资产；本地旧二进制与新版
   行为差异（尤其 #700 硬拦截）要提前说明，避免发布时被新闸门打个
   措手不及。

回滚：

- 发版 PR 合并前：直接不合并即可，无回滚成本；#697 保持 open
  当待发批次。
- 已发布但资产坏（0 资产）：先分清构建失败还是上传失败，处置完全
  相反，照 RELEASE_CHECKLIST「构建失败：release 已发布但 0 资产」
  场景 A/B 执行。构建失败撤空壳后以**新版本号**重发，不给同一 tag
  换资产；上传失败从 run artifact 手动补资产，不删 release。
- 已发布且资产齐全但行为有问题（如硬拦截误伤）：不删 tag、不改
  资产；修根因后发下一个 patch 版，并在发版说明里写清受影响范围与
  临时绕法（例如补 `ai_declared` 声明）。用户本地可临时装回上一版
  release 资产，`releases/latest` 指向问题版本期间要在说明里给出
  上一版的直达链接。

## 六、发版后沉淀

- 每次用 MoonPub 真实发布（含发版公告本身）后 2 分钟内记一条
  feedback lesson，四要素缺一不可（见
  [PUBLISH_EXPERIENCE_ZH.md](PUBLISH_EXPERIENCE_ZH.md)）：改了什么、
  为什么（标明规则/数据/判断来源）、结果（无数据写「待观察」）、
  下次怎么做（一条可进 brief 的规范）。`feedback lesson` 落
  `<articles>/.moonpub/publish-lessons.jsonl`，brief 按平台回流。
- 发布失败或返工时另记失败轨迹（见
  [FAILURE_TRAJECTORY_ZH.md](FAILURE_TRAJECTORY_ZH.md)）：尝试序列、
  失败点与证据、处置与重试结果、净增益验证（无数据标未验证）；
  append-only，纠正用新条目引用旧条目。
- 发布规范不变：以后发布使用 MoonPub 本身验证测试积累经验；图文
  配符合内容氛围的热门音乐；发布前停下等人工确认，合规闸门顺序
  （AI 标识在文案高危词之前）与人工最后确认点不因发版赶工而跳过；
  凭证不进规格、日志与回执，本地优先。
- 发版本身若踩坑（锚点丢失、0 资产、CI 被扣），把实测记录补进
  RELEASE_CHECKLIST 的历史记录，并回头更新本文的核实时间与状态，
  或在下一批次新建准备文档并注明本文已过期。

## 七、诚实边界（未实现登记）

以下未实现，发版说明与对外材料不得据此宣称已具备：

- 统一适配器 runner、报告生成命令、漂移自动降级：只有规范与离线
  契约测试（#701/#702/#703），北向运行时尚未消费描述符。
- X / YouTube 真机 probe 报告与 L1 定级：未产生，维持 L0；
  YouTube 只读 probe 入口、X 结构化分类输出未实现。
- 公众号 `update-draft` 硬拦截：仍是警告口径；贴图车道未接 #700
  的同一硬拦截。
- 抖音 / 快手审核终态自动回读：未落地，终态靠人工确认。
- 旧分支清理：仓库仍有约 33 个旧分支待用户在 GitHub 网页批量删除，
  本文档与自动化不代删分支。
- 本地 checkout 与 Obsidian 配置同步：属用户本地环境，本文只提示，
  不代操作。
