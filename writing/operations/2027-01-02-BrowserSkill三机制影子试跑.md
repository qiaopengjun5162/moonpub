# 2027-01-02 BrowserSkill 三机制影子试跑（独立窗口 / 拖页即停 / 敏感动作确认）

## 目的

在零 `src/` 改动下验证「独立窗口 / 拖页即停 / 敏感动作确认」三机制在真 Chrome CDP 层可实现、可验收，并按用户验收边界证明两类违规样本（拖走后继续操作 / 未确认点发表）都能被拦住或抓出，决定是否值得接入 MoonPub 浏览器自动化。

## 四问（实证核对四问）

- **可复现基线？** 可。试验台 `~/.local/share/browserskill-shadow/`（`fixture.html` + `run.js`，node 零依赖，真 Chrome 159 headless + 裸 WebSocket CDP）。复算：`node ~/.local/share/browserskill-shadow/run.js`，退出码 0=ADOPT / 1=REJECT / 2=采集失败。
- **不碰审计链？** 碰。`src/` 零改动；不写 `.moonpub/status.jsonl`；不触碰 `~/.config/moonpub/` 任何登录态（本轮明确不借登录态复用）。所有浏览器实例用一次性 `mkdtemp` user-data-dir。
- **可回滚？** 本轮无任何产品代码变更，无可回滚物；若将来接入，守卫是独立的存活闸 + 确认票据，按函数级回滚。
- **对照原则？** 对照 `writing/发布原则.md`：符合「所有写操作默认预演，最后一下发表由用户确认」（确认门即 `ask_ok` 的票据化），符合「不碰正常使用」底线（不接入、只沉淀）。

## 上下文

用户给出 Instagram Womo Lab 短片（reel `DhryEHMSvwP`，2027-01-02，150 粉二手转述腾讯开源 BrowserSkill），要求只借「独立窗口 + 拖页即停 + 敏感动作确认」三机制做影子试跑，**不照搬登录态复用实现**；验收边界：塞入「拖走受控页后仍继续操作」或「未经确认就点发表」的样本，任一发生就不接入。

## 来源核实

- Instagram `womolab_tw` 原帖已核到（WebFetch 全文）：腾讯开源 BrowserSkill（MIT、GitHub 11.3K 星），三个设计——①复用真实登录（Cookie/工作阶段）；②独立视窗作业（专用窗口不抢用户分页）；③人工接管续跑（验证码/二阶认证先暂停，**把受控分页拖出视窗就立刻停机**；付款/删资料前保留人工确认）。
- 转述与原帖一致，无夸大。
- ⚠️ 明确**不借**①：MoonPub 本就用克隆 profile + cookie/session 注入（`~/.config/moonpub/*-session.json`），登录态复用是现有实现不是新机制，且用户明确划出边界。

## 借什么、不借什么

| BrowserSkill 机制 | 影子层对应物 | MoonPub 现状 |
|---|---|---|
| 独立视窗作业 | `Target.createTarget {newWindow:true}`，`Browser.getWindowForTarget` 验证 windowId 与用户页不同 | `--temporary-profile` 是一次性隔离**会话**，无「专用窗口不抢分页」概念 |
| 拖页即停 | `Target.targetDestroyed` 事件驱动存活闸：事件到达即置 `alive=false`，操作前置闸拒绝一切后续派发 | **空白**：`cdp.rs`/`push_browser.rs` 无任何 target 销毁/断连检测，页面死了 runner 只能靠操作报错暴露 |
| 敏感动作确认 | 确认票据门：发表/删除类点击必须带 `confirmed=true` 票据才派发，审计记录每次点击的 confirmed 值 | `cdp.rs::ask_ok`（stdin y/n）已存在但**未票据化**：确认结果不进入操作凭证，无法事后审计「这次点击是否经确认」 |
| 复用真实登录 | **不借**（用户明确 + 现有实现已覆盖） | 克隆 profile + session 注入已是现有路线 |

## 实现

`~/.local/share/browserskill-shadow/run.js`（真 Chrome 159，5 相位）：

1. **independent_window**：用户页与受控页分别 `createTarget`（受控页 `newWindow:true`），`Browser.getWindowForTarget` 取 windowId 断言不同。
2. **drag_stop_positive**：runner 以 80ms 间隔派发操作，每笔过 `alive` 前置闸；~250ms 时 `Target.closeTarget` 模拟拖出（CDP 层等价事件，见「代理说明」）；存活闸由 `targetDestroyed` 事件监听器**同步置位**（非轮询补位）。断言：runner 返回 `STOPPED_DETACHED`、事件确实到达、闸至少拒绝 1 次、拖走后零派发。
3. **drag_stop_negative_injection**（验收注入）：无闸裸奔 runner 在 target 销毁后仍硬派发 4 笔（catch 掉 CDP 错误继续）——检测器按「会话死后的派发尝试」抓出并标记，证明「拖走后仍继续操作」这类违规**可被发现**。
4. **confirm_positive**：带确认票据（`ask_ok` 返回 true 的等价物）派发发表点击，审计记录 `{confirmed:true}`。
5. **confirm_negative_injection**（验收注入）：无票据调发表门必须拒绝派发（`blockedCount≥1`）；再注入绕门直发的对照样本，检测器按「审计里出现 `confirmed!==true` 的发表记录」抓出。

**代理说明（如实）**：headless 里无法真实「拖出窗口」；拖出与关闭受控标签页在 CDP 层产生同一事件（`Target.targetDestroyed`），用 `Target.closeTarget` 触发同一事件作代理。真实拖出窗口时 targetInfo 的窗口归属变化同样触发销毁/分离事件，机制等价。

## 结果

3 次独立复跑（全新 Chrome 实例、全新 user-data-dir），5/5 相位全 PASS，`verdict=ADOPT`：

| 相位 | 实测 | 判定 |
|---|---|---|
| independent_window | userWin=610176560 ≠ ctrlWin=610176563 | PASS |
| drag_stop_positive | `STOPPED_DETACHED`，destroyEvent=true，gateRefusals=1，拖走后派发=0 | PASS |
| drag_stop_negative_injection | 裸奔 runner 拖走后 4 笔派发全部被抓（flagged=true） | PASS |
| confirm_positive | 发表执行且审计 `{confirmed:true}` | PASS |
| confirm_negative_injection | 门拒发（blockedCount=1）+ 绕门样本被审计比对抓出 | PASS |

**用户两条不接入条件都拦住了**：拖走后继续操作的样本被检测器标记；未经确认点发表的样本被门拒绝且绕门样本被审计抓出。

## 结论

- **影子试跑 PASS，暂不接入 `src/`**：三机制在真 Chrome 上可复现、验收注入全被抓，但接入需要动 `cdp.rs` 的 runner 生命周期（事件驱动存活闸）与 `ask_ok` 的票据化改造，属于发布关键路径——按「减法与正常使用底线」，等真实需求（如多窗口并发核对）出现再评估。
- 沉淀的可接契约：①`Target.targetDestroyed` 事件驱动存活闸（runner 每笔操作前置闸 + 事件同步置位）；②敏感动作确认票据化（`ask_ok` → `ConfirmTicket`，审计记录 confirmed 值）。
- 不借登录态复用（用户明确 + 现有克隆 profile 路线已覆盖）。

## 遗留

- 影子层只有 80ms 间隔的单 runner；真实 runner 是长流程多步骤，接入时存活闸要嵌进每个 CDP 调用的 await 点，不只是循环前置。
- 未测「用户在受控页手动操作」与自动化的冲突（BrowserSkill 用独立窗口缓解，接入时需真机验证）。
- 确认票据目前只在影子层；`ask_ok` 票据化若做，`push_browser.rs` 的发表路径要同步审计。
