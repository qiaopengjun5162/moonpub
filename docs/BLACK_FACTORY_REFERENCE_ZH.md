# 黑灯软件工厂参考笔记（张汉东《Rust 与黑灯软件工厂》）

这份文档记录 MoonPub 对 2026-12 B 站演讲《Rust 与黑灯软件工厂》的吸收结论。
它回答三件事：视频主张什么、MoonPub 哪些已经具备、哪些是真差距且本轮已移植。

- 视频：<https://www.bilibili.com/video/BV1tSk6zJE2t>（Rust 语言中文社区，37:48，中文字幕 91 段）
- 抓取方式：`moonpub bili subtitle BV1tSk6zJE2t`（字幕，不是口述转写）
- 调研日期：2026-12-18

> 注意：这是 Rust / AI 工程范式演讲，视频里的 autos / octos 是多模型 Agent 编排平台，
> 不是 MoonPub 的职责边界。本轮只吸收与「发布工具怎么给 Agent 可验证反馈」有关的部分。

## 视频主张

1. **生成不再稀缺，验收才稀缺。** 软件工厂进入「黑灯」状态后，人退到生产线的两头：
   写清意图、验收产出；中间的生成与自测由 Agent 在闭环里跑。
2. **反馈必须机器可判、指向真实下一步。** Agent 要能自己拿到反馈、知道错在哪、
   下一步该做什么；环境不给可验证反馈时，它会迎合你（删代码、绕过测试、说「已通过」）。
3. **错误信息不能丢位置与约束。** 张汉东举的例子是 serde：错误信息只给一句笼统的话，
   Agent 拿不到字段与原因，于是「为 Agent 重新设计库」。
4. **类型系统与编译器是廉价而全局的验证。** Rust 的所有权、枚举、穷尽匹配把约束
   放在编译期；AI 常见的坏习惯是写运行时 `if` 分支而不是用类型表达有限状态。
5. **改生产线，不改产物。** 出 bug 时先问流水线哪一环没拦住，改生成指令/验证环节，
   再重新生成；而不是逐个手修产物再记在本子上。
6. **人看的是可视化监控。** 视频点名：多个 worktree 并行编译 Rust，磁盘占用涨得飞快；
   人要看的是占用、热点、哪个需求哪个环节出问题，而不是逐行读代码。
7. **PR 验收者稀缺。** 5000 个 PR 只有 1000 个能被验收；验收必须前置、自动化、机器可读。

## 对照结论

| 视频的做法 | MoonPub 现状 | 判断 |
|---|---|---|
| 验收证据绑定产生它的源码 | `scripts/evidence.sh` 三道闸（源码哈希、测试数单调、覆盖下限） | **已具备**，本轮不改 |
| 结构化错误 + 可执行下一步 | `error/v1`（`first_check` / `next_step` / `lesson` / 退出码） | **已具备** |
| 错误不能指错方向 | 12-14 拆了 `build_failed`；但 `automation_failed` 仍压在 6 个非微信平台上 | **真差距，本轮已移植** |
| 确定性归程序，模型只在语义节点介入 | `src/protocol/*`、`scripts/check-*.sh`、CI 五门禁 | 已具备 |
| Agent 不能靠删测试过关 | `#[ignore]` / 条件 `#[cfg]` 被 `check-invariants.sh` 拒绝；mutants 抓恒真测试 | 已具备 |
| 为 Agent 重设计库：错误不丢上下文 | `error/v1` 带 `cause_chain`、`lesson`；AI 通道已按同一条原则拆码（ai_* 三码） | 已具备，本轮沿用到跨平台 |
| PR 验收前置 | `preflight` / `release-check` / `evidence.sh` / `check-gates` | 已具备；合并后仍会多一次 evidence PR（见下） |
| 多个 worktree 磁盘占用可视化 | MoonPub `doctor` 没有磁盘体检；本机 `target/` 实测 98 GB（debug 50 GB、多个 `wt-*` 各 3–8 GB） | **真差距，未移植**（`du` 扫 200 万文件要 20 秒，不适合放进 `doctor`） |
| 改生产线而非改产物 | `ENGINEERING_LESSONS_ZH.md` 记根因与守卫；但流程上仍习惯合并后再补 evidence PR | 流程可借鉴（见下） |
| 多模型 Agent 编排（autos / octos） | 不适用：MoonPub 是发布 CLI，不是 Agent 平台 | 不移植 |

## 本轮已移植

### 1. 跨平台浏览器失败不再借 `automation_failed` 的微信体检套装

视频第 2/3 条主张的落点：**错误给 Agent 的下一步必须是真能排这个故障的命令**。

之前 `automation_failed` 的 `first_check` 与 `next_step` 都是 `moonpub wechat-health`
（微信通道的健康检查），但带上这张标签的还有：`xhs-publish` 浏览器阶段、`xhs-probe`、
`xhs-analyze`、`xhs-keywords`、`xhs-skill-upload` 浏览器阶段、`publish-all` 任一平台失败、
抖音/快手/视频号 `*-publish`、`bili login`、`youtube` 上传。照着下一步做只会打开微信后台
排查小红书/抖音，跨了平台。

- 新增 `ErrorCode::PlatformAutomationFailed`（`platform_automation_failed`，退出码 1）与
  `AppError::PlatformAutomationFailed { message }`，`summary` 写清「non-WeChat」，
  `first_check` 说破「这不是微信通道」。
- `next_step` 按调用命令分派：`xhs-publish` → `moonpub xhs-publish <package> --all`
  （纯本地预检可复跑）、`xhs-skill-upload` → 同名命令、`publish-all` → `moonpub publish-status`
  （看台账）、`bili` → `moonpub bili login`、`youtube` → `moonpub youtube status`，
  其余退回 `moonpub help <command>`。
- 只有 `push_browser` 的微信路径保留 `AutomationFailed` → `moonpub wechat-health`。
- 四条本地打包链（`douyin-package` / `channels-package` / `channels-image-post` /
  `kuaishou-package`）此前仍把构建失败报成 `browser automation failed`，本轮改走既有的
  `build_failed`（退出码 65），`build_failed_next_step` 补上对应的 `moonpub help <command>`。
- 守卫：`platform_automation_failure_never_borrows_the_wechat_playbook`（逐码锚点 + 逐命令
  `next_step` 不含 `wechat-health` + lesson 指针）、`a_local_build_failure_never_borrows_the_browser_playbook`
  增补四条 step。

### 2. 流程：evidence 随代码 PR 一起重录（改生产线，不改产物）

`evidence.json` 的 freshness 只算 `src/**/*.rs` 的内容哈希，与提交号无关。在隔离 worktree
里完成 src 改动、跑完 `./scripts/evidence.sh record`，把 `evidence.json` **放进同一个 PR**
（而不是等合并后再开一个 `chore(evidence)` PR）：squash 合并后文件内容不变，`evidence.sh check`
直接 FRESH，少一个 PR、少一段 `main` 上的 STALE 窗口。本轮起这条写进 `docs/AI_COLLABORATION_PROTOCOL_ZH.md`。

若 `record` 在 PR 分支上跑时记录的 `commit` 是会被 squash 丢弃的分支提交号，那是元信息，
`check` 不校验它；不需要为此重录。

## 边界与未移植

- **磁盘占用可视化**没有做进 `doctor`：本机 `du -sk target/debug` 实测约 21 秒（200 万文件），
  每次 `doctor` 都扫会让首次体检从毫秒级变成几十秒；要做只能另开显式命令并异步/限量扫描。
- **证据数字防伪**：`evidence.json` 由脚本跑 nextest / coverage 生成，但 `evidence.sh check`
  只校验哈希、单调性与下限，不验证「录的测试数是否真是这次跑出来的」；这仍靠
  CI 五项门禁与人工复核。视频说的「环境不提供验证时 Agent 会钻空子」，在本项目里由
  `check-invariants` / `mutants` / 发版 PR 门禁共同兜着，不是单独一把锁。
- **多 worktree 清理**：`git worktree list` 仍要人手工维护，本轮未加自动清理命令。

## 可直接复用的判断

1. 新增错误码时先看 `first_check` / `next_step` 属于哪个通道；拿不准就拆码，别套兜底。
2. 写「和其他平台共用」的错误标签之前，先写一句话说明它的下一步是哪条命令；
   写不出或写出的是别平台的命令，就是拆码信号。
3. 改完代码先在 PR 里录 evidence，再让 CI 跑五项门禁；合并后只需 `evidence.sh check` 复核。
