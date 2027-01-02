# 2027-01-02 吸收 TaskReady：开工前「工具 / 文件 / 权限」就绪预检影子试跑

- 来源：Threads `luxuan569`（lv xuan，2026-12-25）发布首个开源项目 TaskReady（MIT，Python 3.9+ 零第三方依赖，31 单测），GitHub `xuan885699-cmyk/taskready`。原帖与 README 均已核实。
- 用户口径：**只借开工前工具、文件与权限预检，不照搬其任务系统**；验收「塞入缺文件或缺权限的任务，仍被派出去开工、或说不清缺哪一项，就不接入」。

## 输入（核实后的事实）

TaskReady 的核心主张：AI Agent 常在没确认所需工具、文件与权限是否齐备时就直接开工，导致无效执行和返工；解法是「开工前要求证据，而不是听口头承诺」。可借的三个机制（README 核实）：

1. **证据而非口头承诺**：文件可读要真读（采样 ≤64 字节不外泄内容）、目录可写要原子探针（`O_CREAT|O_EXCL|O_NOFOLLOW` 建唯一临时文件用完即删）、工具只认 PATH 发现（`shutil.which` 等价物）。「目录存在 ≠ 可写」「文件路径存在 ≠ 可读」。
2. **三态判定**：`BLOCKED` > `NEEDS_ACTION` > `READY`（退出码 1 > 2 > 0）；可选（optional）检查失败只进 `warnings`，不掩盖必选失败。
3. **只检不代工**：绝不创建缺失文件/目录、不自动装依赖、不代为执行任务；预检通过只是时间点证据，不保证任务最终成功。另有路径安全边界：拒绝绝对路径、`~`、`..` 穿越、反斜杠、控制字符、命令名 shell 元字符。

## 基线（改动前实测）

MoonPub 的「派单」（把发布任务交给执行）此前缺一道统一的开工前就绪门：`xhs-publish` 有 `overall_passed=true` 前置、`publish_status` 有对账，但「文章 md / 封面 png / session 登录态 / 输出目录可写 / chrome 二进制」这类组合缺项只能在执行中途才暴露（如跑到一半发现封面缺失、session 过期），返工成本高。现有 `health.rs`/`doctor` 不针对单次派单的输入清单。

## 输出（影子试跑，不接入 `src/`）

试验台固化在 `~/.local/share/taskready-shadow/taskready-shadow.mjs`（node 零依赖，约 220 行），双模式：

- `--self <manifest.json>`：预检器原型。manifest 声明必选/可选检查项（4 类：`command_discoverable` / `file_readable` / `credential_present` / `directory_write_probe`），输出确定性 JSON `{verdict, missing[], warnings[]}`，退出码 0=READY / 1=BLOCKED / 2=ERROR。`credential_present` 只证明「存在且非空」不读内容（防泄密）；`directory_write_probe` 用 `wx`（O_CREAT|O_EXCL）原子探针、绝不建目录；`BLOCKED` 时 `missing` 逐项给 `id + kind + reason`（明示缺什么、为什么）。
- 默认验收模式：在临时目录造真实形状夹具（文章 md / 封面 png / 非空 session / 空 session / 555 只读目录 / PATH 外假命令），8 相位注入。

## 验收（用户规定的注入，实测 4/4 拦截）

| 注入 | 实测 |
| --- | --- |
| 缺文件（封面 `cover-MISSING.png`） | `BLOCKED` 退出 1，`missing` 明示 `file-cover`（kind=file_readable + 原因） |
| 缺权限 A（session 登录态不存在） | `BLOCKED` 退出 1，`missing` 明示 `perm-xhs-session` |
| 缺权限 B（目录 555 不可写，属主也一样） | `BLOCKED` 退出 1，`missing` 明示 `perm-out-writable`；凭据为空同样判缺（`empty-session.json`） |
| 缺工具（PATH 外假命令） | `BLOCKED` 退出 1，`missing` 明示 `tool-chrome` |
| 对照：全齐基线 | `READY` 退出 0（才允许派单） |
| 「说不清缺哪一项」反判 | 所有 BLOCKED 相位 `missing` 均非空且含对应 id；`dispatched=false / unclear=false` |

补充借来的两个机制也验收：可选检查失败只进 `warnings` 不改判 `READY`；`../outside.md` 路径越界被拒并明示。8 相位独立复跑 3/3 全绿（`ADOPT_AS_CANDIDATE`，退出 0），夹具用后即清。

## 解释

- 「仍被派出去开工」在影子层等价于「BLOCKED 场景仍返回 READY/退出 0」——预检器只判不放行，`missing` 明示是给派单方看的停单理由，两个不接入条件都过不了关。
- 只借预检不照搬任务系统：manifest 是单次派单的检查清单，不是 TaskReady 的任务编排；预检器不读文件内容、不碰真实 `~/.config/moonpub` 凭据（夹具为合成形状，schema 与真实派单输入一致）。
- MoonPub 现有 `xhs-publish` 前置 `overall_passed` 已覆盖合规单点；影子预检的价值是把「工具/文件/权限」组合缺项在开工前一次说清，避免执行中途返工。

## 实证核对四问（对照 `writing/实证核对.md`）

1. **可复现基线**：基线=现无统一派单前就绪清单；验收表 8 相位输出与退出码，命令可复算（`node ~/.local/share/taskready-shadow/taskready-shadow.mjs`）。
2. **不碰审计链**：零 `src/` 改动、不新增命令、不改发布台账/feedback/evidence。
3. **可回滚**：删除 `~/.local/share/taskready-shadow/` 即回滚；夹具在临时目录用完即删。
4. **对照原则**：符合 `writing/发布原则.md` 第 1 条（不影响正常使用）、第 6 条（新做法影子试跑，未进流程）。

**结论：影子试跑 PASS（8 相位 3/3 确定性全绿），沉淀为候选；不接入 `src/`**——是否把预检清单接进派单流程（如 `push`/`xhs-publish` 前置）由用户决定，接入时按此契约转 Rust + 单测。

## 证据

- 复算：`node ~/.local/share/taskready-shadow/taskready-shadow.mjs`（验收）或 `--self <manifest>`（单次预检）
- 来源：Threads `DhXlQSkG-iQ`；GitHub `xuan885699-cmyk/taskready` README
- 独立复跑：3 次，`phases_pass=8/8`，`dispatched=false`，`unclear=false`

## 还有没解决的

- 预检器为影子原型（node），未按仓库铁律转 Rust bin；接入前需补：manifest schema 定稿、与 `doctor`/`health` 的边界划分、真实派单（push/xhs-publish/视频号等）的必选项清单。
- 凭据检查只证明「存在且非空」，不验证登录态是否有效（有效性要打平台接口，超出静态预检范围）。
- TaskReady 的 `NEEDS_ACTION`（需 host 会话验证/批准的项）影子层未实现；MoonPub 派单如需「扫码确认」类检查，接入时再议。
