# MoonPub 真实微信草稿回归清单

这份清单用于验证 v0.4.1 在真实微信公众号环境中的草稿推送和浏览器辅助配置。它不是自动发布流程，也不要求 MoonPub 点击最终发表。

> 2026-07-03 更新：当前 source build 已在本机真实登录态下跑通 `test-yulan --headed` 与 `configure --headed`。这说明后台预览发送和辅助配置主链路已有真实命令证据；本清单仍保留给 release 二进制、截图/录屏和后续微信 UI 变更回归使用。

## 前置条件

- [ ] 已准备一个可测试的微信公众号账号。
- [ ] 本机 IP 已加入微信公众平台 IP 白名单。
- [ ] `WECHAT_APPID` 已通过环境变量或本地 env 文件提供。
- [ ] `WECHAT_SECRET` 已通过环境变量或本地 env 文件提供，未写入仓库。
- [ ] 本机已安装 Chrome 或 Chromium。
- [ ] 已准备 v0.4.1 release 二进制。
- [ ] 已理解 `push` / `ship` 会调用真实微信 API 并创建草稿。

## 安全边界

- 不读取、打印或提交 `.env`、`moonpub.toml` 中的真实凭据。
- 不记录 AppSecret、access token、cookie、二维码内容或登录态文件。
- 不绕过扫码、验证码、平台审核、账号权限或最终人工确认。
- 不默认点击“发表”。
- 若微信 UI 变化导致 `configure` 失败，记录失败步骤；不要把失败包装成成功。

## 推荐验证顺序

先使用已经生成的演示文章，或复制一篇低风险测试文章到草稿目录。

```bash
moonpub --version
moonpub login
moonpub push "Articles/drafts/文章名.md" --render
moonpub configure --headed
moonpub status
moonpub check "Articles/ready/文章名.md"
```

## 期望结果

- [ ] `moonpub --version` 输出 `moonpub 0.4.1`。
- [ ] `moonpub login` 由用户自己扫码完成。
- [ ] `moonpub push --render` 创建微信草稿。
- [ ] 草稿创建后本地文章包进入 `Articles/ready/`，不是 `Articles/published/`。
- [ ] `.media_id` 文件存在，但不对外公开具体值。
- [ ] `moonpub configure --headed` 可见模式能尝试配置原创、赞赏、留言、创作来源和预览。
- [ ] 自动化失败时不影响已创建的微信草稿。
- [ ] 用户在微信后台人工检查草稿。
- [ ] 最终发表仍由用户自己决定。

## 回归记录模板

```text
日期：
MoonPub 版本：
平台：
微信账号类型：
IP 白名单：已配置 / 未配置
login：通过 / 未通过
push --render：通过 / 未通过
configure --headed：通过 / 部分通过 / 未通过
进入 Articles/ready：是 / 否
是否点击最终发表：否
问题记录：
```

## 已记录回归

```text
日期：2026-07-03
MoonPub 版本：v0.4.2 source build
平台：macOS / 本机 Chrome 持久 profile
微信账号类型：个人公众号
IP 白名单：已配置
login：通过，持久 session 已恢复，无需扫码
push --render：本轮未重复推新草稿，使用已有 ready 草稿继续后台回归
test-yulan --headed：通过，进入编辑器、原创声明、预览发送成功
configure --headed：通过，原创声明、赞赏、留言、创作来源、预览发送成功
进入 Articles/ready：是，真实文章池中 ready 文章 bundle 完整
是否点击最终发表：否
问题记录：`[template].name` 未配置，因此模板插入按设计软跳过；仍需补截图 / 录屏归档。
```

```text
日期：2026-07-10
MoonPub 版本：v0.4.2 source build
平台：macOS / 本机 Chrome 持久 profile
微信账号类型：未记录，避免提交账号隐私
IP 白名单：未重新验证
wechat-health：通过，status=ready、profile_mode=persistent、session_file_exists=true
脱敏 current_url：https://mp.weixin.qq.com/cgi-bin/home
login：未重复扫码，复用已有持久 session
push --render：本轮未执行
configure --headed：本轮未执行
进入 Articles/ready：本轮未验证
是否点击最终发表：否
问题记录：本轮只证明浏览器自动化登录态当前可复用，不能替代真实微信草稿创建、后台配置和预览发送截图。
```

```text
日期：2026-07-10
MoonPub 版本：v0.4.2 source build
平台：macOS / 本机 Chrome 持久 profile
微信账号类型：未记录，避免提交账号隐私
IP 白名单：可用，push --render 已成功创建草稿
wechat-health：通过，status=ready
login：未重复扫码，复用已有持久 session
测试文章：/private/tmp/moonpub-wechat-regression/Articles/drafts/moonpub-v042-wechat-regression.md
push --render：通过，微信草稿创建成功，media_id 已脱敏不记录
configure / 后台自动化：通过，原创声明、赞赏、留言、创作来源、预览发送成功
进入 Articles/ready：是，测试文章包已移动到 /private/tmp/moonpub-wechat-regression/Articles/ready
是否点击最终发表：否
问题记录：本轮完成命令级真实微信回归；仍需补 wechat-draft-created.png / configure-headed.png / preview-sent.png 三张脱敏截图，才能满足 release 证据 gate。
```

## 微信 IP 白名单与通道诊断人工验收（2026-12-21）

> 当前状态：Phase 1（`40164` 专属错误与本地状态/只读诊断/`wechat-image` cookie 前置拒绝）已实现，本地模拟端点与二进制契约测试通过。**Phase 1 的真实账号人工验收：未执行（待用户环境验证）**。Phase 2（半自动辅助）**适配层已落地（8.1–8.4；显式命令入口按 D11/7.2 后置，9.3 登录后真机实测未执行，未实测前不猜 DOM）**；Phase 3（cookie 贴图建草稿）**尚未支持/未实施**，替代路径见下文。
>
> 本清单只列人工步骤和脱敏证据要求，自动化测试不替代真实账号验收，也不在 CI 中运行真实微信后台操作。

### 前置条件

- [ ] 已准备可测试的公众号账号，并取得授权在本机做一次真实 40164 复核。
- [ ] 已知当前公网出口（可临时把一个未加白的出口用于复现 40164；若不方便改动白名单，则跳过真实 40164，只记录“未执行（待用户环境验证）”）。
- [ ] `WECHAT_APPID` / `WECHAT_SECRET` 仅通过本机环境变量或本地 env 文件提供，未写入仓库。
- [ ] 准备一篇低风险测试文章，且不点击最终发表。
- [ ] 记录时**不得**贴出 AppSecret、access token、cookie、二维码、登录态文件或带账号信息的后台原文截图；真实出口 IP 在证据里做掩码或只记字段是否出现。

### Phase 1 人工步骤（可选，真实账号）

1. 在未加白的出口上跑一次 `--json` 命令（非 TTY 即可）：

   ```bash
   moonpub --json delete-draft <测试草稿 media_id>
   # 或 moonpub --json push "Articles/drafts/<测试文章>.md" --render
   ```

   - [ ] 进程退出码 `78`，stdout 为 `error/v1`：`error.code = "wechat_ip_whitelist_blocked"`、`error.exit_code = 78`、`error.errcode = 40164`、`error.channel = "appsecret"`、`error.configured_auth_method = "appsecret"`、`error.retryable = false`。
   - [ ] `error.current_ip` 等于本次微信错误文本里的 IP（不是配置文件里的 `expected_egress_ip`，也不是上一次历史 IP）。
   - [ ] `error.drift_detected` 为布尔值；若之前已有不同 IP 的本地状态则为 `true`，否则 `false`。
   - [ ] `error.suggested_actions[].kind` 按固定顺序出现：`stabilize_egress`（仅漂移时）→ `add_to_whitelist` → `rerun_command` → `switch_channel`；每条 `description` 非空，带 `command` 的都是以 `moonpub` 加空格开头，且不只指向 `moonpub wechat-health`。
   - [ ] `next_step` 是安全重建的原命令，或（无法重建时）`moonpub doctor`，不以 `moonpub wechat-health` 为唯一指向。
   - [ ] 无交互提示、无自动重试：本次只发一次 `/cgi-bin/token`（可看本地 mock 或抓包日志，不记录 token 值）。
   - [ ] stdout/stderr 不含 `WECHAT_SECRET`、`access_token`、cookie、带凭据 URL。

2. 本地诊断与状态一致：

   ```bash
   moonpub doctor --json
   moonpub wechat-health --json
   ```

   - [ ] `doctor` 的 `wechat_channels[]` 覆盖 8 个命令，`cookie_supported` 仅在 `push` / `ship` / `delete-draft` 为 `true`（与 `COOKIE_AUTH_COMMANDS` 一致）。
   - [ ] 两者输出 `whitelist` 为同一份视图：`state_readable = true`、`whitelist_blocked = true`、`current_ip` 与本次错误一致、`last_errcode = 40164`、`last_command` 为刚才的命令。
   - [ ] 默认 `doctor` 与默认 `wechat-health` 不联网、不开浏览器、不发 CDP（用断网或观察进程即可；`wechat-health` 输出 `session_source` 为 `file` / `none`，不会是 `browser`）。
   - [ ] `moonpub wechat-health --headed` 仅在显式加 `--headed` 时才探测浏览器，输出 `session_source = "browser"`。
   - [ ] 两者输出均不出现凭据、token、cookie。

3. TTY 一次性确认（需在真实终端里手工执行，不能管道）：

   ```bash
   moonpub delete-draft <测试草稿 media_id>
   ```

   - [ ] 仅在登录态/取 token 阶段（无副作用）且 stdin/stdout 都是 TTY、未加 `--json` 时，提示一次：`已加入白名单后重试一次？[y/N]（m：仅记录“我已加白”，不重试）`。
   - [ ] 输入 `n` / 回车 / EOF / 其它：不重试，退出码仍为 78。
   - [ ] 输入 `m`：只写 `user_marked_added_at`，`whitelist_blocked` 仍为 `true`，不重试。
   - [ ] 输入 `y`：同一操作最多重试一次；第二次仍 40164 不再提示。
   - [ ] 已有副作用之后的 40164（例如草稿创建之后的步骤）不提示、不重试。

4. 非法配置与 cookie 贴图前置拒绝：

   ```bash
   WECHAT_WHITELIST_POLICY=manual moonpub --json doctor
   WECHAT_EXPECTED_EGRESS_IP=not-an-ip moonpub --json doctor
   WECHAT_AUTH_METHOD=cookie moonpub --json wechat-image <图片> --title <标题>
   ```

   - [ ] 两条非法配置均为退出码 `78`、`error.code = "invalid_config"`、不带 40164 专属字段，`next_step` 以 `moonpub` 加空格开头。
   - [ ] cookie 模式下 `wechat-image` 为退出码 `78`、`error.code = "cookie_auth_unsupported"`，在 `/cgi-bin/token` 之前失败（零 HTTP），不创建 `.moonpub/wechat-image/`，不回落 appsecret；消息里给出 `moonpub test-yulan --tupian --title <title>` 与 `moonpub publish-tupian --title <title>` 替代。
   - [ ] 默认 appsecret 下 `wechat-image` 的请求序列与 `json_report` 字段集不变。

5. 清空本地状态（只影响本地诊断，不影响远端账号）：

   ```bash
   rm .moonpub/wechat-whitelist-state.json
   moonpub doctor --json
   ```

   - [ ] 删除后 `.moonpub/wechat-whitelist-receipts.jsonl`（若存在）仍保留。
   - [ ] `doctor --json` 的 `whitelist` 回到 `state_readable = true`、`whitelist_blocked = false`、不再有 `current_ip`。
   - [ ] 微信后台的白名单/账号配置未被 MoonPub 自动修改。

### Phase 2（半自动辅助）验收：适配层已落地，页面实测待执行

**状态：适配层已落地（`src/whitelist_assist.rs` + `tests/whitelist_assist_contract.rs`）；显式 CLI 入口按 D11/7.2 后置，未塞进 `doctor` / `wechat-health`；9.3 登录后真机实测：未执行（待用户环境验证）。**

已落地并可由自动化测试验证的部分：

- 默认 `[wechat].whitelist_policy = "guide"` 永不启动浏览器、不写回执；`"browser_assist"` 仅表示“允许提供辅助”，绝不自动启动，写入前必须由用户就唯一目标 IP 当场二次确认。
- 只处理本次 40164 观测到的最新 `current_ip`，不批量增删历史 IP；取消或未确认时零写入，回执保持 `save_result = not_attempted`、`user_confirmed_write = false`。
- 保存后必须刷新页面重读复核：看到目标 IP 记 `readback_verified`、未看到记 `readback_mismatch`、读不到记 `saved_unverified`，不得仅凭点击宣称成功；可选 API 验证由命令层用既有 AppSecret 客户端至多请求一次，仍返回 40164 时 `api_verified = false` 且不自动重试。
- 每次辅助开始先写一行初始 `not_attempted` 回执，结束时按 timestamp 用 `WhitelistReceiptStore::replace_receipt_at` upsert 成最终结果，一次流程在 `.moonpub/wechat-whitelist-receipts.jsonl` 有且仅有一条回执（最近 50 条滚动上限）；回执序列化字段只有 `schema_version` / `command` / `target_ip` / `page_verified` / `user_confirmed_write` / `save_result` / `api_verified` / `timestamp`，不含 cookie / token / 密码 / 带凭据 URL。
- 所有浏览器单步等待显式 ≤15 秒（`MAX_BROWSER_STEP_WAIT_SECS`）且可取消，超时即软失败并回退官方入口与手动步骤。

**未实测前不得写成已验证**：真实适配器 `CdpWhitelistPage` 只做只读会话检查（会话缺失/过期直接 `LoginRequired` 且不启动浏览器）与通用登录态探测，已登录也返回 `PageMismatch` 软失败；不猜 DOM/选择器、不点击、不保存。

#### 9.3 登录后真机实测清单（待用户环境验证）

- [ ] 已用 `moonpub login` 完成本机持久会话扫码；`.moonpub/cdp/session.json`（或实际会话文件）不提交、不粘贴进证据。
- [ ] 登录后打开 `https://developers.weixin.qq.com/platform`，记录实际可达路径、白名单入口文案与结构、权限要求、页面状态（登录页 / 无权限 / 入口可见），截图脱敏（不得含 cookie、token、账号标识）。
- [ ] 登录后打开 `https://developers.weixin.qq.com/console/product/mp/wxa110db6ca17c95a6?tab1=basicInfo&tab2=dev`，按上一条同样记录；确认白名单管理是否仍在旧后台 `https://mp.weixin.qq.com/` 的「设置与开发 → 基本配置 → IP 白名单」，或已迁移到新后台。
- [ ] 只记录实测结果，不在代码中猜测选择器/action/字段；若新旧后台不一致，先补实测记录再评估真实适配器实现。
- [ ] 识别页面结构匹配所需的稳定特征（DOM 结构、class、input value，不用纯 `textContent`）与保存后刷新复核的读取方式，作为后续替换 `CdpWhitelistPage` 实测分支的依据。
- [ ] 未实测前：已登录也返回 `PageMismatch` 软失败，回执保持 `save_result = not_attempted`、`user_confirmed_write = false`，不得写成“辅助写入成功”。
- [ ] 确认流程没有自动启动浏览器、没有自动重试（同一流程只尝试一次）、单步等待 ≤15 秒、取消时零写入。
- [ ] 检查 `.moonpub/wechat-whitelist-receipts.jsonl`：字段集合恰为 8 个、无敏感值/带凭据 URL、同一 timestamp 仅一行、超过 50 条滚动裁剪。
- [ ] 微信后台的白名单/账号配置未被 MoonPub 在未确认时自动修改。

### Phase 3（cookie 贴图建草稿）人工验收占位

**状态：尚未支持 / 未实施。** 当前 cookie 模式下 `wechat-image` 明确报 `cookie_auth_unsupported`（退出码 78）并给出替代 `moonpub test-yulan --tupian --title <title>` / `moonpub publish-tupian --title <title>`；`COOKIE_AUTH_COMMANDS` 不含 `wechat-image`，`doctor` 通道矩阵如实标 `cookie_supported = false`。cookie 贴图的真实账号验收（零 `/cgi-bin/token`、零 appsecret 回落、预览/发布不支持时的替代）在 10.x 实施后补入本节，当前不得写成已验证。

### 回归记录模板（白名单 / 通道诊断追加字段）

```text
日期：
MoonPub 版本（Cargo.toml）：
阶段：Phase 1（真实 40164）/ Phase 2 适配层 / 非法配置 / cookie 贴图拒绝 / 其他
执行状态：已执行 / 未执行（待用户环境验证）
是否非 TTY --json：是 / 否
退出码：
40164 字段核对（errcode/current_ip/channel/configured_auth_method/retryable/drift_detected/suggested_actions 顺序）：通过 / 不通过 / 未执行
next_step：
是否提示 / 是否重试（次数）：
Phase 2 回执检查（8 字段 / 无敏感值 / 同 timestamp 单行 upsert / ≤50 条）：通过 / 不通过 / 未执行
Phase 2 真机实测（9.3 后台入口/DOM）：已执行 / 未执行（待用户环境验证）
是否自动启动浏览器 / 是否自动重试：否
doctor whitelist 与 wechat-health 一致：是 / 否 / 未执行
是否自动修改微信后台配置：否
删除状态文件后回滚到无观测：是 / 否 / 未执行
脱敏证据路径（writing/operations/ 或产物路径）：
问题记录：
```

## 可接受的首版结论

首版对外发布可以写：

> v0.4.1 已通过本地无凭证 release smoke test；真实微信草稿回归仍在持续补充。MoonPub 当前适合技术用户试用，不承诺无人值守自动发布。

只有在完整跑过本清单后，才可以把文案升级为“已完成真实微信草稿回归”。

当前 source build 的更准确结论可以写：

> MoonPub 当前源码构建已在本机真实公众号后台跑通预览发送与辅助配置主链路；release 二进制真实微信回归、截图/录屏和跨环境验证仍需继续补齐。
