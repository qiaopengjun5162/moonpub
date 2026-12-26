# 测试覆盖率与验证边界（2026-10-29 首测，2026-11-29 复测）

这份文档回答一个问题：**这个项目到底有多少东西是被真正验证过的？**
数字全部来自本机实测，命令见文末，可随时复现。

## 最新复测（2026-11-29）

`cargo llvm-cov report` 一次给三列百分比，**它们不是一回事**：门禁卡的是 `Lines` 那一列，而 PR 里最常被引用的却是排在最左边的 `Regions`。下表三列分开写，避免再混读（这条教训见 `docs/ENGINEERING_LESSONS_ZH.md` 的 2026-11-23 记录）。

| 指标 | 本机 macOS | CI（Ubuntu） |
| --- | --- | --- |
| **行覆盖（Lines，门禁卡这列）** | **85.33%**（30377 行，未覆盖 4457） | 同左（CI 跑同一个 `coverage.sh`） |
| 区域覆盖（Regions） | 83.10% | 同左 |
| 函数覆盖（Functions） | 82.86% | 同左 |
| 测试数 | **1194 passed** | 1194 passed |
| 门禁下限 | 78%（`COVERAGE_FLOOR`，可用环境变量覆盖） | 同左 |

> 两列都是 `init.rs` 抽出 `WizardIo` 之后的实测值，行覆盖完全相同、未覆盖行差 2 行（`cfg(target_os)` 覆盖差异）。

行覆盖低于平均线的仍集中在浏览器编排层：`publish.rs` 33.17%（未覆盖 405 行）、`cdp.rs` 25.11%、`push_browser.rs` 25.54%、`ship.rs` 57.09%。其中 `cdp.rs` / `push_browser.rs` 按 `docs/BROWSER_AUTOMATION.md` 的规则不追求单测覆盖（要真 Chrome）；`publish.rs` 剩下的缺口几乎全在 `step_test`（人工 E2E 诊断，逐步骤 `wait_enter` + 截图 + `ask_ok`，结构性不可单测）与 `login` / `health` / `test_*`（要真 Chrome）。"纯逻辑被 I/O 缝死"这个判断已经连着验证四次：`publish_steps.rs` 抽出 `StepIo` 后 **13.58% → 87.18%**；`ship.rs` 把凭据 / 封面 / 落盘剪出单函数后 **24.05% → 57.09%**；`publish.rs` 把步骤序列变成 `configure_plan` 数据后 **12.68% → 33.17%**；`init.rs` 把 stdin 抽成 `WizardIo` 后 **26.46% → 95.36%**（剩下 23 行是真 stdin、写盘失败映射和两处 `panic!`）。四次都是同一个动作：不是补测试，是先把缝剪开。

> 下面「一句话结论」与「修复前后对比」两节是 **2026-10-29 那一轮**的快照，保留作历史记录（它记录的是从 72.0% 修到 74.2% 那次改造），不要拿其中的数字当今天的实测值。

## 一句话结论（2026-10-29 快照）

- 可自动验证的部分：**74.2% 行覆盖**，`cargo nextest` 共 **593 个测试**全绿。
- 真正发布到公众号的浏览器自动化部分：**7%–27%**，这不是遗漏，而是**无法用单元测试验证**，只能人工过闸。
- 本次修复前，发布链路的核心网络层 `wechat.rs` 只有 **40.1%**，`push.rs` 只有 **43.6%** —— 测试看着不少，实际没碰真正的代码路径。

## 修复前后对比（2026-10-29 快照）

| 文件 | 作用 | 修复前 | 修复后 |
| --- | --- | --- | --- |
| `src/wechat.rs` | 微信 API 客户端（取 token / 建草稿 / 传图 / 发布） | 40.1% | **93.6%** |
| `src/push.rs` | 推送草稿管线（渲染→传图→建草稿→归档） | 43.6% | **70.9%** |
| `src/publish.rs` | 浏览器步骤编排 | 1.6% | 6.9% |
| `src/publish_steps.rs` | 编辑器内单步操作（原创/赞赏/留言…） | 12.0% | 12.0% |
| `src/push_browser.rs` | Cookie 会话推送 | 22.2% | 22.2% |
| `src/cdp.rs` | CDP 原语 | 24.1% | 24.1% |
| **合计（行覆盖）** | | **72.0%** | **74.2%** |

## 之前为什么测不到发布链路

`WechatClient` 把 `https://api.weixin.qq.com` 硬编码在每个方法里：

```rust
const DRAFT_ADD_URL: &str = "https://api.weixin.qq.com/cgi-bin/draft/add";
```

没有注入点，测试只能写"把一段 JSON 字符串解析一下"这种**看起来像测试、实际没执行被测代码**的用例。
`wechat.rs` 原有 15 个测试，**没有一个调用过 `create_draft` / `upload_image`**。

## 修法：把出口变成数据

1. base URL 从常量变成字段，`WechatClient::with_base_url(appid, secret, base)` 可注入；
   `new()` 默认读 `WECHAT_API_BASE`，所以 staging 也能指向回放代理。
2. 新增 `src/mock_wechat.rs`：基于 `std::net::TcpListener` 的本地假微信服务，零依赖、按序应答、记录请求。
3. 顺手修了一个真实缺陷：`proxy_url_for` 之前把 `127.0.0.1` 也塞进 `HTTPS_PROXY`，
   本地请求会被代理打成 502。现在 loopback 一律绕过代理。

## 现在真的验证了什么

### 客户端方法级（18 个测试，直接打 mock 服务）

- `access_token`：凭据拼接、响应解析、`errcode 40164` → 带 IP 的 `PushFailed`
- `create_draft`：POST 到 `/cgi-bin/draft/add`、body 含标题与正文、返回 `media_id`、缺字段报错
- `update_draft`：只发第一篇、`index: 0`、带上 `media_id`
- `list_drafts`：标题/总数/更新时间解析
- `delete_draft`、`free_publish`：成功与 `errcode` 失败两条路
- `upload_image`：`/material/add_material?type=image`，multipart 含 filename、mime 和字节
- `upload_image_url`：`.gif` 和 >1 MB **在发请求之前**就被拒（断言 mock 收到 0 个请求）

### 管线端到端（5 个测试）

`push_wechat_draft_with_client` 从磁盘上的文章一路走到归档：

- 渲染产物 → 取 token → 上传正文图并改写 `src` → 建草稿 → 写 `.media_id` → 移到 `Articles/ready`
- 自动发布：`verified` 账号走 `freepublish/submit`，成功后移到 `Articles/published`
- 覆盖旧草稿：先读旧 `.media_id`，建新草稿后删除旧的
- 凭据被拒（40164）：立即中止，不建草稿、不写 `media_id`、不动目录
- 自动发布失败（48001）：**只降级为提示**，草稿仍然归档到 `ready`

### 浏览器层里能纯函数化的部分（5 个测试）

`publish.rs` 的 `xpath_literal` 决定"按昵称找账号卡片"能不能选中人，
XPath 又没有转义字符，名字里带 `'` 或 `"` 必须拼成 `concat` 形式。已覆盖：

- 纯中文名 → 单引号字面量
- 只有一个单引号 → 换双引号
- 同时有两种引号 → `'a', "'", 'b"c'` 拼接
- 单独一个引号 / 空字符串

### AI 通道里能纯函数化的部分

`src/ai.rs` 共 35 条测试（2026-12-14 实测，可复算：`cargo nextest list --all-features | grep -c 'moonpub ai::tests::'`），本轮新增 16 条；`src/ai_workflow.rs` 共 10 条（同一命令换过滤词 `moonpub ai_workflow::tests::`），本轮新增 3 条。判据都抽成了不需要网络就能跑的纯函数：

- `provider_failure_reason(status, body)`：平台自己写的那句话怎么带出来。五态各自钉住——JSON 取 `error.message` 并附 `(code: …)`、非 JSON 的 HTML 体只给预览且过脱敏、传输层失败（`status = None`）保留原文但不编 `HTTP` 数字、空体要说「没说原因」、URL 里的凭据必须被抹掉。
- `parse_chat_response(cap, status, json)`：`finish_reason ∈ {length, content_filter}` 必须硬失败、报错文案里要同时出现上限与产出数、未知值和缺失值一律放行、HTTP 200 带内联 `error` 体时不能只报「no content」；**空正文（含只有空白字符）同样必须失败**——部分网关返 HTTP 200 + `content: ""` + `finish_reason: "stop"`，结束原因说「完整」而一个字都没给，放行就是清空用户文章。同一判据还挂在通道出口 `finish_model_output`（下两段）。
- `receipt_line(&AiReply)`：只印平台真说过的字段（四态：全有 / 只有 total / 什么都没有 → `None` / 空串 → `None`）。
- `api_key(provider)` 与 `AiProvider::from_str`：缺 key 报的必须是 `MissingEnvVar`（而不是 `missing_value`），provider 名不认识要在发请求之前拒。

**`send_ai_request` 本体一行没跑过，但不是因为没有接缝**：本仓的 AI 接缝 `crate::ai::set_test_ai_response` 从上一轮就在，但它挂在 `call_ai` / `call_ai_with_images` 的**入口**（`src/ai.rs:263-266`、`295-298`，`#[cfg(test)]` 直接走 `finish_model_output`），**绕过** `send_ai_request`——所以本轮新增的三条判据（平台原因、截断、回执）在端到端层面全都没被跨过。不要把「没测到那一段」写成「这条通道没有接缝」，那是两个不同的说法，后者一次 `grep -rn set_test_ai_response src/` 就能推翻（我就写了四份，已改）。

工作流那一层是有真端到端的，而且覆盖了两条不同的落盘路径：`src/ai_workflow.rs::a_blank_ai_reply_never_blanks_the_article_file` 走 `polish_article`（经 `write_article_content`），`a_blank_ai_reply_never_blanks_an_existing_draft` 走 `draft_from_inbox`（经 `src/draft.rs::write_or_update_article_file`，草稿已存在时动作是 `Updated`，等于能把用户写了一半的草稿直接清空）。第二条是本轮补测试时才撞出来的漏网：那道闸最初写在 `write_article_content`，而 `write` / `draft` 两条命令根本不走它，`expand` 还会先把正文包进 frontmatter（`expanded_article_output`），空串到它的落盘参数里已经不为空。所以主保证上移到通道出口 `ai::finish_model_output`（六个调用点共用一个出口），落盘闸退为第二道，并单独加 `the_write_gate_refuses_blank_content_without_touching_the_file` 直连测它——端到端已经被主保证接管，不直连的话这道闸删掉也没人红。三层各自做了注入验证：关掉通道出口 → `the_ai_channel_never_hands_back_a_blank_reply` 与那条 draft 端到端红（落盘闸那条仍绿）；关掉落盘闸 → 只有直连那条红。

**第二批存活不是缺测试，是断言自己引用自己**：把 `ErrorCode::summary` / `first_check` 整个换成常量、删掉 `lesson()` 里 `Self::AiRequestFailed` 那一支、把 `src/app.rs` 的 `ai_status` 换成常量返回、把 `doctor_report` 的 `config_status == "found"` 取反——四组注入原本都不红。成因见红线「平台状态字段必须有消费者：截断不是成品」那段的后半，这里只记可复算的部分：

- `src/protocol/error.rs::the_ai_codes_keep_their_own_diagnosis_direction`：逐码锚住三个 AI 码的 `summary` / `first_check` 关键短语，并把 `AiRequestFailed` 的 lesson 整条标题锚平。注入回验：`summary` 与 `first_check` 同时换成 `"xyzzy"` → 45 条相关测试里**只有这一条**红（`registered_codes_are_unique_well_formed_and_documented`、`src/help.rs` 那条对账、`tests/json_error_contract.rs` 全绿——它们比的是同一个函数）；单独删 `lesson()` 那个分支 → 46 条里同样只有这条红，`every_lesson_reference_points_at_a_real_heading` 仍绿（它先按 `lesson().is_some()` 过滤，删了就等于把那个码从自己的射程里摘出去）。
- `src/app.rs::doctor_ai_status_reads_the_key_variables_from_the_environment`：直测 `ai_status` 那层读环境的薄壳（三个 key 变量先清空再设、一把互斥锁串行化、`Drop` 里逐个还原，照 `http_client` 的 proxy 测试同一套做法）。注入回验：函数体开头塞 `return "xyzzy".to_owned();` → 这条红。
- `src/app.rs::doctor_ai_status_follows_the_loaded_config`：写了 `[ai] provider = "openai"` 的 toml 必须真的喂给 doctor 的 AI 那一行。注入回验：只把 `==` 改成 `!=` → 只有这条红，而它输出的正是那句谎报「deepseek + deepseek-chat (missing DEEPSEEK_API_KEY)」；同批 `doctor_json` / `doctor_text` 那几条全绿，证明它们只看字段在不在。

模块计数同步（复算命令同上，换过滤词）：`moonpub app::tests::` 现 **42** 条（本轮新增 2）、`moonpub protocol::error::tests::` 现 **17** 条（本轮新增 1）。`send_ai_request` 名下那 2 条整函数替换已按「单测不可达」登记进 `.cargo/mutants.toml`（**不是等价变异**——`Ok(String::new())` 那个形状真实存在过，只是修的位置在通道出口）；生效性用计数差核：`cargo mutants --list --no-config --file src/ai.rs` 全文件 160 个、`send_ai_request` 名下只有这 2 个，只加这 2 条时 `--list` 从 160 变 158、该函数名 0 条残留；本轮后来又按坐标登记了 10 条「变异后永不返回」的第三类排除（见下面 Timeout 那段），全文件现在是 160 → 148。

**第三轮（树定型后重跑）补的是「注释与测试的缝隙」**：变异体从 57 涨到 138（diff base 换成提交 `2e3f6f4`——第一轮那份 diff 截在并行提交 `94de9f9` 之前，被那笔提交扫进 HEAD 的行旧 diff 选不到），新抓到 4 条 MISSED 全在 `src/ai.rs::next_reasoning_tag`：两处越界读（`<`→`<=` 在标签名或空白撞到字符串末尾时 panic）、两处「不跳空白」（`<`→`>` 或 `==` 时 `<think >` 不再被识别）。既有 10 条 `model_output_*` 测试全是紧贴 `>` 的写法，而函数注释明写「后面只跟空白或 `>`」——**注释承诺的宽松匹配当时只在没测试的地方成立**。补 `model_output_survives_a_tag_name_that_runs_off_the_end` 与 `model_output_strips_tags_with_spaces_before_the_bracket`（`grep -c "fn model_output_" src/ai.rs` 10 → 12），四个注入各自回验且每轮确认有 `Compiling moonpub`。模块计数同步：`moonpub ai::tests::` 现 **37** 条（此前 35）。第三轮改用脚本的 `--lib` 快档跑（`cargo mutants ... -- --lib`）：同一时刻机器上有多个并发 cargo-mutants，全量档跑到 65 个用了 8 小时以上，`--lib` 只省测试阶段那几十秒，但长尾正来自那里；**代价是只有集成测试能抓的变异体会在这一档显示为存活**，所以任何 MISSED 都要回到全量档单条复核，不能直接当结论。同一轮另有 **10 条 Timeout** 也在这两个函数上：`+=`→`*=`（下标原地不动）、`+=`→`-=`（在 0 与 1 之间来回跳）、`next_reasoning_close_tag` 整体换成 `Some((0, 0))` / `Some((1, 0))`（调用方 `strip_reasoning_tags` 的 `pos` 永不前进）。这一类**既不是等价变异，也不是单测不可达**，而是变异后永不返回——循环不结束，进程在 `(1754/1756)` 处被 `SIGTERM [116.9s]`，没有任何可断言的中间状态。判读入口只有 `mutants.out/outcomes.json` 的 `log_path`（同一行列有多个变异体，第二个起带 `_001` / `_003` 后缀，按行列自己拼名会读到别人的日志）；10 份日志都含 `Compiling moonpub`，所以结论成立。处置是逐条按 `文件:行:列:替换值` 登记进 `.cargo/mutants.toml`，**没有按函数名放宽**：同族的 `658:20: replace += with -=` 与 `666:19: replace += with -=`（这两个行号绑被测树 `2e3f6f4`，进 main 后整体 `+1`，当前值以那份表为准）下标退到 0 后循环正常退出、是真被测试抓住的，宽匹配会连它们一起盖掉；`Some((0, 1))` / `Some((1, 1))` 也留着（调用方只取元组第二位，`close_end = 1` 仍在前进，属可断言的错位输出）。生效性用计数差核：`--list --no-config --in-diff` **140** → 加排除 **128**（`send_ai_request` 2 条 + 这 10 条），`next_reasoning` 名下 **45 → 35**；全文件 `--list` 则是 160 → 148。要记住 138 与 128 的差别只是排除表长了 10 条，被测的行集完全相同（no-config 恒为 140）。

**钉死坐标在这份表里已经漂过五次，而 cargo-mutants 对「谁都没匹配上」一个字都不说**：上面那批排除进 main（`baff1b4` / #427）后，5 条 `ai.rs:<行>:<列>: replace += with …` 全部 0 命中——#427 squash 落地时 main 的 `next_reasoning_tag` 已在 642 行（分支上是 641），坐标整体差 1。于是带配置的 `cargo mutants --list --file src/ai.rs` 实测 **160 → 156**，而不是本节先前写的 148：那五个变异体并没被排掉，只是下一次 scoped 跑会多挂死 8×2 分钟而不是变绿（失效方向安全，但没人会被提醒）。已按 `--list` 的真实输出重钉（+1），复算口径从「跑一遍看条数」改成可机检的差值：`cargo mutants --list --file src/ai.rs` 与同一命令加 `--no-config` 的差值必须是 **12**（= `send_ai_request` 2 + `+=` 8 + `next_reasoning_close_tag` 2），重钉后实测 160 → 148，`next_reasoning` 名下 45 → 35。全表 36 条逐条探测（同一条 regex 加与不加 `--list -E` 的差值，用工具自己的正则引擎而不是 `grep -E`，避免语义漂移）只剩一条 0 命中：`xhs_package\.rs:674:12: delete ! in build_package`。它故意不动——`body_ok` 在 main 上根本不存在（`git log -S'"body_ok"' origin/main -- src/xhs_package.rs` 空），那条代码还在另一棵树里没落地；main 当前 `build_package` 里 8 个 `delete !` 候选中列号 12 对应的是 `if !bad_dates.is_empty()` 那道硬闸，平移过去等于误排真闸。探测脚本要避开一个坑：只 `grep "^  '"` 会漏掉双引号写法的那批（本文件 36 条里有 14 条是双引号），那样得到的「全绿」表根本没数完。

**第六次漂移是这道门禁上线后第一次真的拦下东西**：2026-12-17 的 #471 在 `mask_non_prose` 里抽出 `push_masked_link_target`，把 `mask_html_comment` 整体往下推 1 行，`copy_risk.rs:455:47` 变成 0 命中，`./scripts/mutants.sh` 在起跑前就拒绝（打印「死条目 hits=0」、rc=1）。重钉按 `cargo mutants --list --no-config --file src/copy_risk.rs` 的真实输出取 `456:47`，同函数那两条前进量随之 456:38 → 457:38、466:40 → 467:40（它们是被测试抓住的，不许一起排掉），复跑审计 **44 条 / 命中 43 / 死条目 0 / 在途 1** 转绿。条数从 36 涨到 44 是后续 PR 新增排除，不是漂移。**当时还着的缺口已在 2026-12-18 闭合**：那道审计只在人主动起 `./scripts/mutants.sh` 时才跑，不在 `just check`、不在 CI，所以「排除表在 main 上坏掉」当时仍只有下一次有人真跑变异才会发现 —— 也就是说 #440 把「零命中会不会有人发现」从「没人」变成了「下一次跑的人」，而没变成「每个 PR」。现在 `build.yml` 的 test job 多了一步 `./scripts/mutants.sh --install --audit-exclusions`，每个 PR 与每次 push main 都跑；「那一步还在不在」由 `tests/gates_selftest_contract.rs::the_exclusion_audit_is_wired_into_ci` 对账（登记在 `invariants.toml` id=80）。它不进 `just check`：本地快速档不该为一棵树上的表装一次 cargo-mutants。接进 CI 前先量的是平台问题（Linux 上基线清单若与 macOS 不同，一条排除可能被误报成死条目），结论是 `cargo mutants --list` 不评估 `#[cfg]`：一个四函数的 scratch crate 里 `#[cfg(windows)] pub fn only_windows` 在 darwin 上照样列出 5 条；再看「带排除条目的文件」∩「带平台 cfg 的文件」三个交集逐条核对，硬钉坐标均不落在门控块内（详见 id=80 的 `why`）。

**第七次漂移也是被 CI 拦下来的**：2026-12-24 的视频号 `copy_risk` 切片（PR #632）在 `copy_risk.rs` 的 `scan_markdown` 之后插入共享 `json_block`（+20 行），`mask_html_comment` 从 456 整体下推到 476，`test` job 的 `--audit-exclusions` 一步报 `死条目 hits=0 copy_risk.rs:456:47: replace [+] with [*] in mask_html_comment`。已按 `cargo mutants --list --no-config --file src/copy_risk.rs` 的真实输出重钉为 `476:47`（同函数 `477:38` / `487:40` 是被测试抓住的真变异体，不排）；复跑审计 **47 条 / 命中 46 / 死条目 0 / 在途 1 / 过期 0**、`rc=0`。教训与第六次相同：改带硬钉坐标的文件前先拿 `--list --no-config` 重钉，不要等 CI 告诉你。

**第八次漂移同样由 CI 拦下**：2026-12-26 抖音小站参考切片在 `copy_risk.rs` 的 `NUMERIC_RULES` 新增诱导分享数字规则，`mask_html_comment` 从 476 下移到 524（`replace + with *` 在 532:47），PR #666 的 `--audit-exclusions` 报 `47 条——命中 45 / 死条目 1`；按 `--list --no-config` 重钉 `476:47 → 532:47`（邻行注释同步改 `533:38` / `543:40`）后本地复跑 **命中 46 / 死条目 0 / 在途 1 / 过期 0**。

**于是把「每条排除至少命中 1」做成常驻门禁**（`./scripts/mutants.sh --audit-exclusions`，真实跑之前会自动先做这一遍）：口径是同一条 regex 加与不加 `cargo mutants --list --no-config -E` 的条数差——用工具自己的正则引擎，不用 `grep -E`，也不带配置文件（带配置时两条重叠正则会互相吃掉变异体，把「重叠」误报成「失效」）。被测树 `7b65397` 实测：解析出 **36** 条、基线 **10232** 个变异体、命中 **35** / 死条目 **0** / 在途 **1**，成本是 **37 轮 `cargo mutants --list --no-config`**（基线一轮 + 每条排除一轮，即「条目数 + 1」），每轮只生成清单、不编译不跑测试，所以这道门禁养得起。**上面的数字绑那棵树**：2026-12-18 在 `e6496de` 上复跑是 **46** 条 / 基线 **11977** / 命中 **45** / 死条目 **0** / 在途 **1** / 过期 **0**（即 47 轮），单轮 `--list` 1.06–1.99 秒。同日并入 #498–#500 后在 `c6d28b3` + 本笔上重跑：条目数 / 命中 / 死条目 / 在途 / 过期与 `rc` 全不变，但基线涨到 **11995**（上游把 `src/xhs_skill.rs` 撑大）——所以引用基线数字前先确认它属于手上这棵树。**墙钟不作依据**：本轮实测 73.9 秒、单轮 1.5 秒，取自一台 12 核、load average 15 分钟 25.03 的机器（同时有三个 rustc 满载，是并行会话的变异跑）；上一轮写下的 29.7 秒 / 0.82 秒同属被污染读数。两个数都作废，只留结构量——写进门禁理由的数字必须能被任何人复算，而墙钟量的是 CPU 争用不是代码。上面那条 `xhs_package\.rs:674:12` 不再「故意不动」，改成在该条目上方写 `# @mutants-pending`：判据是「这条排除指向的代码还没进本树」（`body_ok` 只在未合并的 `94de9f9` 上，main 上 `git log -S body_ok origin/main -- src/xhs_package.rs` 空），而坐标平移是错的（main 那 8 个 `delete !` 候选里列 12 是 `if !bad_dates.is_empty()` 硬闸）。这个出口是双向的：0 命中且没标 → 红；标了在途却开始命中 → 也红（`过期声明`），否则豁免名单只会越积越厚。

**这道门禁自己第一版是假绿的，被它自己的 `--selftest` 当场抓出来**：counts 文件用制表符分隔，而 tab 属于 IFS 空白——`IFS=$'\t' read -r hits pending re` 会把**前导空字段折叠掉**，一行 `\t0\tx.rs:1:1: a`（探测失败、hits 为空）读出来变成 hits=0 / pending=正则 / re=空，旧代码那句 `[ -n "$re" ] || continue` 于是静默跳过它，最后打印「0 条 / 每一条都还在匹配东西」并返回 **0**。审计什么都没数到却报绿，和 2026-12-14 那次「四个 0 字节 .txt = 全部被抓住」是同一形状。修法是换非空白分隔符（0x1f，让空字段活得下来）并补三道互不覆盖的守卫：命中数非数字 → 5、counts 整表为空 → 5、行残缺不许 `continue` → 5。注意「基线为 0」必须与「所有排除都失效」分开（前者是工具/构建坏了 → 5，后者才是表的问题 → 1），否则一次 `cargo` 报错会被读成排除表全坏了。

验证分两层，缺一不可。合成层：`--selftest` 现 **18** 个场景（9 个 verdict_from + 9 个 audit 判读与解析；场景数由跑出的条数得到，不再写死「9 个」）。注入回验 6 条逐个把守卫改坏，`--selftest` 每次都红且红在预期的那条场景上：删空表守卫、恢复 tab 分隔符（要把「tab + 静默跳过 + 无空表守卫」三处一起改才重现修复前的假绿——单独换回 tab 仍会被残缺行守卫兜住，那是有意的重叠）、放宽 `dead`/`stale` 判红、去掉残缺行的 `rc=5`、去掉基线为 0 的分诊、把「过期声明」降级为命中。真实表层（自测喂不到解析器与探测本身）：直接改 `.cargo/mutants.toml` 三处——把一条活坐标漂到 `947:15` → 审计 rc=1 且报死条目；给一条命中的条目加 `@mutants-pending` → rc=1 且报过期声明（实测 hits=2）；还原 → rc=0。注入用的工具是字面匹配 + 命中数断言，不用 `sed` / `perl` 正则：本文件里有两条 `if [ "$total" -eq 0 ]; then` 完全同形（一条在 `_audit_probe_to`、一条在 `audit_verdict_from`），正则式注入会静默只改第一处而让「已验证」变成空话。

**base_url 不留覆盖不是安全设计**：`base_url()` 是 `src/ai.rs:5-6` 两条硬编码常量，没有环境变量覆盖。不要把「没开覆盖」当成「挡住了泄漏」——泄漏面取决于凭据会不会跟着 base 走，而 `WECHAT_API_BASE` 就是现成的反例。它确实存在（`src/wechat.rs:618-619` 写明是给 tests / staging 指 mock 或回放服务器用的），而换 token 那一步的 query 里带的是 `appid` + `secret` 明文——`src/wechat.rs:980-982` 的断言就是这么写的。所以把 `WECHAT_API_BASE` 指向远端主机，等于把 AppSecret 送过去。微信侧真正挡住的是**另一层**：出错时不许把这串凭据回显到 stderr / `--json`（`src/wechat.rs::a_failed_token_request_never_prints_the_app_secret`），不是「这条通道不带长期凭据」。

结论因此是保守的：AI 侧同样带长期凭据（`Authorization: Bearer <key>`），一旦开覆盖就多一个和 `WECHAT_API_BASE` 同级的泄漏面。所以：

- 想给这段补端到端测试，前提是把覆盖设计成**只允许 loopback**（并把这条写进红线），不是随手加一个 `AI_API_BASE`。仓内同边界的既有做法是把「本机 mock 地址」当成受保护的例外：`http_client::is_loopback_url` 的注释写明环境里导出的代理会把本机请求变成 502（`src/http_client.rs:292-296`），`proxy_url_for` 就靠它提前返回 `None`；而 `src/ai.rs:379-381` 的注释已经定了另一个口径——「别让任何一条通道自己决定这条 URL 应该没事」，全部过 `error_status_and_body`；
- 这段的失败形状不是裸奔：`ureq` 错误统一走 `http_client::error_status_and_body()`，而「错误串里不许出现未脱敏的 URL」由 `tests/http_policy.rs::ureq_errors_never_reach_a_message_unscrubbed` 扫全仓守住——守卫在下一层，不在本层。

**因此不得宣称的部分**：成功调用的 stderr 回执（`ai: model=… finish=stop tokens a+b=c`）没有在真实 key 上取过证，本机三个 key 变量全 unset；能说的只有「纯函数层钉住了它印什么、不印什么」。

### 真实二进制冒烟（不是测试代码）

```bash
moonpub new "端到端验证"
moonpub render "Articles/drafts/端到端验证.md"
WECHAT_APPID=… WECHAT_SECRET=… WECHAT_API_BASE=http://127.0.0.1:18878 \
  moonpub push "Articles/drafts/端到端验证.md"
```

实测结果：mock 依次收到 `GET /cgi-bin/token`、`POST /cgi-bin/draft/add`，
输出 `media_id: MEDIA_E2E`，`Articles/ready/端到端验证.media_id` 落盘，`status.jsonl` 记为 `ready`。

### 已发布 release 资产对账（`src/bin/release-smoke.rs`）

对账器只读目录、自己不下载：给它一个资产目录（+ 可选的 `--version` 输出文件）和一个 tag，它逐条报「缺哪个资产 / 多出哪个长得像发布件的文件 / 哪个 `.sha256` 对不上（两侧 hash 都打出来）/ `--version` 与 tag 不符」，退出码 `0` 全对上 / `1` 有不符 / `2` 输入错。

三层可证伪守卫：

- `--selftest` 的 13 个合成场景（8 红 / 5 绿，条数由 `cases.len()` 打印、不写进文档），含五条**绿**场景专门防误报：Windows 的真实形状（大写 hex + CRLF）必须仍判一致、目录里放 `release-notes.md` 这类非资产文件不算「多出资产」、版本输出带噪声行、tag 不带 `v`。每条场景的 `setup: fn(&Path) -> Result<(), String>` **只造现场**，期望片段写在 `expect` 里、判定写在 harness 里 —— 这样把 `setup` 换成空操作会让红场景凑不出原因、绿场景拿不到 11 个资产，两侧同时变红。`version.txt` 是版本探针的保留名（`run_case` 看见它就自动带 `--version-file`），场景不得再用它造别的现场。
- bin 内 14 条单测（名单、两种 `.sha256` 形状、版本串判据、输入错分家、矩阵完备性、临时目录不共用），加上把判定抽成可喂错答案的纯函数后的四把反向尺：`case_matches_rejects_each_way_of_being_wrong`（五种「不算过」的形状）、`run_matrix_notices_a_flipped_expectation`、`a_gutted_setup_is_reported_as_wrong`、`a_failing_setup_is_counted_and_named`，另有 `selftest_code_maps_any_failure_to_one` / `usage_names_every_flag_and_the_exit_codes` / `case_scrape_name_keeps_only_ascii_alnum`。
- `tests/release_smoke_contract.rs` 8 条**进程**测试（真跑二进制验退出码三码分家，含 `--help` 必须退 0 且把每个 flag 与三个退出码都打出来），其中 `expected_asset_names_track_the_release_matrix` 把 `--list-assets` 的名单与 `.github/workflows/release.yml` 的 `suffix:` 行对账 —— 期望值与真值不同源，否则内部数组怎么写错都不会红。

真实数据取证（v0.4.56 的 11 个资产）：绿；假 tag / 篡改 / 删插件包 / 空目录 / 版本不符五类坏形态逐条精准红。可证伪性另有 10 条注入（`target/relsmoke/inject-rs3.rs`，跑完按字节还原并复核一致）：删语句（`setup` 丢掉 `synth_release`、版本场景不写探针）、删整条链（`version.is_file().then_some(…)` 换成 `None`）、改数组元素（`PLATFORMS` 的平台名）、改常量字面量（`PLUGIN_PREFIX`、`strip_prefix('v')`），每条都点名一条必须红的测试。**分层口径 2026-12-17 更新**：改二进制侧名单现在两层同红（场景的 `expect` 片段写死了资产名），只有真值侧漂移（`release.yml` 的 matrix 删掉一行）仍是「合成矩阵绿、`expected_asset_names_track_the_release_matrix` 红」—— 那才是「期望值与真值不同源」至今成立的形状；首轮（2026-12-17）那句「平台名写错只有第三层抓得到」在本树已不成立，别照抄。

上面两层不是肉眼写的，是 2026-12-17 的 scoped 变异轮**逼**出来的（`./scripts/mutants.sh --module bin/release-smoke --jobs 2 --timeout-multiplier 20`）：首轮 138 = 101 caught / **30 missed** / 2 timeout / 5 unviable，30 条存活里 20 条是同一个形状 —— `case_*` 既造现场又算原因列表，`run_case` 只判返回的列表空不空，所以把整个函数换成 `Ok(vec![])` 或 `Ok(vec!["xyzzy".into()])` 也能让那条场景打印 OK。改造（判定上移到 harness + 抽 `case_matches` / `run_matrix` / `selftest_code` + `usage` 与 `case_scrape_name` 补内容断言）后第二轮 123 = 116 caught / **2 missed** / **0 timeout** / 5 unviable（47 分钟，`target/mutants.out.rs2/`）。剩下的 2 条在 `run_matrix` 的 `Err` 分支计数器上（矩阵全绿时那条臂一次都不走），补 `a_failing_setup_is_counted_and_named` 后按同一算子手工注入复验为红。首轮那 2 条 Timeout 逐条开日志是两种东西：`269:15` 的 `+=` 改成 `-=` 让 `parse_args` 死循环，但它**本该记 Caught** —— `--selftest` 那条 0.022s 就红了（usize 下溢 panic → 退 101），另外 6 条契约测试挂在没有超时的 `Command::output()` 上各 215 秒被 SIGTERM（`127/2677 tests were not run due to signal`）；另一条 `463:5` 是**假超时**，日志里没有任何 FAIL、`release-smoke` 的测试全 PASS，是同轮无关慢测试（`package_all` 138.8s、`xhs_package::transcode_*` 93–96s）撞上限，诚实读法是它其实还活着（首轮真实存活应读 31）—— 判据只能看每条自己的 `log_path`，不能按 `行:列` 自己拼文件名。修法是把超时放进契约测试自己手里（`WAIT_LIMIT` + `try_wait` 轮询 + 到点 `kill` 并 `panic!`），注入同一处后契约层 8/8 在 10.4s 内全红（对比首轮挂 215s）。**绑树**：两轮都跑在同一棵工作树上（仅 `src/bin/release-smoke.rs` 与 `tests/release_smoke_contract.rs` 有改，其余同 `origin/main`）；补测试不改变异体清单，因为 cargo-mutants 不注 `#[cfg(test)]`，改前后 `--list` 都是 123 条、`634:24` 与 `638:24` 四条都还在。

### workflow 文件自己也要被机检（`src/bin/check-actions.rs`）

`check-actions` 现在一条命令跑两判：`uses:` 是否登记为 Node 24，以及 workflow 里的 <code>$&#123;&#123; … &#125;&#125;</code> 插值 GitHub 解析得了吗。后者是 2026-12-17 补的 —— 一个新增的 workflow 在 `run:` 块的 shell 注释里写了空的插值，GitHub 判**整个文件**无效，现场是「0 个 job 的失败 run + PR 上 `no checks reported`」，本地门禁一个都没红。判据是行级的：block scalar 内不剥 `#`（那里的 `#` 是脚本正文，会被求值），YAML 层剥到第一个 `#`（那里不会被求值，误伤会让门禁恒红）；空插值与未闭合插值分别上报，退码 `0/1/2` 三码分家不变。

可证伪性：`--selftest` 10 个合成场景（`uses:` 半边 4 条：1 绿 / 2 红 / 1 输入错；插值半边 6 条：2 红 / 4 绿 —— YAML 注释、块结束后的注释、**与块键同缩进的注释**、正常插值都必须放行）+ bin 内 21 条单测 + `tests/actions_selftest_contract.rs` 9 条**进程**测试（真跑二进制验三码分家、`--root` 盖住位置参数、缺值说「--root 缺参数」、报告指到 `文件:行`）。后一层是 2026-12-17 补的：`main` 里有 5 个变异体（`replace main with ()`、`--selftest` / `--root` 两条 `==` 反向、`args.get(idx + 1)` 的 `+→-` / `+→*`）存活过一轮 —— 纯函数测试只证明 `check()` 会红，证明不了 flag 真接到了那条路。其中两条单测专管“尺本身”：`the_real_repository_scans_many_expressions_and_reports_nothing` 断言真实仓库至少数到 20 处插值（「一条都没报」可能是判据空壳，条数本身才是扫描器还活着的证据），`the_scenario_matrix_carries_every_group` 断言场景表的条数 / 退码分布 / 每条插值场景的 body 确实含 <code>$&#123;&#123;</code>（绿场景一旦失去被测对象就会恒真空过）；另有 `scenario_passes_rejects_each_way_of_being_wrong` 与 `run_matrix_counts_exactly_the_failing_scenarios` 递进错答案，自测里那 8 条存活（放宽合取、`failed += 1` 换成减法、退码换算恒 0）全靠它们接住。另有 7 条注入（`target/relsmoke/inject-ca.rs`）：退回真实缺陷 → 二进制红并指到那一行；把同样写法塞进 `build.yml` 的 YAML 注释 → 两层仍绿；判据恒空 / 恒红 / 不剥注释 / 认不出块标量 / 不报未闭合 → 五条全部被抓。因果另靠一个三行对照隔离（`target/relsmoke/isolate.rs`）：同一个 HEAD 版坏文件在 `actionlint` 与本判据下都是「原文 1 / 只拆那一个 token 0 / 同样写法挪到 YAML 层注释 0」。

上面两层不是肉眼写的，是 2026-12-17 的 scoped 变异轮**逼**出来的（`./scripts/mutants.sh --module bin/check-actions --jobs 2 --timeout-multiplier 10`）：首轮 108 个 = 81 caught / **21 missed / 1 timeout** / 5 unviable，48 分钟；逐条处置后第二轮 118 个 = 113 caught / **0** / **0** / 5 unviable（`target/mutants.out.ca2/`）。22 条存活的分布本身就是结论——判据本体只占 7 条（`workflow_files` 的扩展名比较、`rel_path` 两个常量返回、`scan` 的行号 `+1`、块结束条件的 `>`→`>=`，以及下面那两条游标前进量），其余 15 条全在「量尺的那几层」：`selftest` 内部 8 条、`main` 的 flag 路由 5 条、报告段落开关 2 条。前两类是靠把判据抽成能喂错答案的纯函数才接住的（`scenario_passes` / `run_matrix` / `selftest_code` / `failure_report`）；`main` 那 5 条纯函数测不到，只能真起进程。另 2 条按坐标登记进 `.cargo/mutants.toml`（`195:39` 是等价变异：回退落点那 2 字节正是 `}}`；`195:31` **不是**等价变异而是永不返回：深缩进短正文下 `inner_from - width` 回到同一个 <code>$&#123;&#123;</code>），两条的前提由 `excluded_cursor_advances_keep_their_premises` 钉住——排除失去依据时它会红，不会永久静默。**绑树**：第二轮跑在追加前提测试之前，但 cargo-mutants 不测 `#[cfg(test)]`，且改前后 `cargo mutants --list` 都是 118 条、`195:*` 的两条 `with -` 都已消失、两条 `with *` 都还在（首轮实测 caught，不许顺手排掉），故变异体集合与结论不变。

**边界**：它不解析 YAML，单引号标量里含 `#` 会被截断（只漏报不误报），跨行插值不判；`actionlint` 没进 CI（本机可跑，它能额外查出 shell 层问题）。最要紧的一条：这里判绿**推不出** GitHub 一定接受该文件，最终确认仍是 push 后 `gh pr checks` 真出现那五个 job。

## 无法自动验证的部分（明确边界）

`publish.rs`、`publish_steps.rs`、`cdp.rs`、`push_browser.rs` 靠 CDP 操作真实编辑器，
并且代码里就有 `wait_enter()` / `ask_ok("选中…了？")` 这种人机确认点。**它们不可能在 CI 里跑。**

上面的真实冒烟同时印证了这一点：CLI 走到浏览器那一步时真的连上了线上后台，列出了 10 篇历史草稿，
然后因为 mock 草稿在真实后台里不存在而输出 `⚠ automation: draft list edit button not found`。
这类行为只有在有登录态的机器上、由人看着才能判定对错。

人工验证入口：

```bash
moonpub step-test          # 逐步走编辑器，每步截图 + 人工确认
moonpub test-zanshang      # 赞赏
moonpub test-chuangzuo     # 创作声明
moonpub test-yulan --to <wxid>  # 预览发送
```

判定标准见 `docs/BROWSER_AUTOMATION.md` 与 `docs/RELEASE_GATE_v*.md`。
**发版前这些必须人工过一遍，覆盖率数字不能替代它。**

另一类人工边界是「只有装了外部二进制才会走到的分支」：`radar scrape` 优先用 `playwright-cli` 取页，没装就回退 curl（`src/radar/scrape.rs::try_playwright_cli_with`）。本机与 CI 都没装真二进制。注：注入 `CommandRunner` 的单测已经覆盖了这个分支的**接线**（open 失败就不 close、snapshot 失败仍要 close、「没装」与「真失败」报不同话、成功时取 snapshot 内容），`.cargo/mutants.toml` 里原来那两条「环境门控」排除已于 2026-12-14 随该重构删除；但注入测的是假 runner 的返回值，证不了真 `playwright-cli` 的命令行形状（`open <url> --headless` / `snapshot` / `close`）与 snapshot 行格式是否和假设一致——同文件里「载荷不是 HTML 的平台必须强制走 curl」那两条判断也是按 snapshot 形状推出来的，同样未实测。要核它，在 PATH 里放一份真 `playwright-cli` 再跑 `moonpub radar scrape --platform wechat --keyword <词>`，看输出的样本是否来自 snapshot。

第三类是「要等真实时间尺度」的边界：`radar velocity` 的增速数值**只在分钟级间隔上实测过**（2026-12-13，两次抓取间隔约 5 分钟，16 行里 6 条按 URL 配对成功、Δ 全为 `+0.0 views/h`）。推文承诺的「隔 2 小时复扫」那个尺度至今没有人验过——单测只能证明两点比较的算术对，证明不了跳小时后的数值可信；CI 也跑不了（要真实网络加两小时墙钟）。要核它，在同一台机器上按固定间隔抓两次再比：

```bash
moonpub radar scrape --platform youtube --keyword "rust cli tutorial" --count 8
# 隔 2 小时（或任何跳小时间隔）再跑一次同一条命令
moonpub radar velocity --platform youtube --keyword "rust cli tutorial"
```

判据是 `span` 列接近 `2.0h`、且 `Δviews/h` 不再全为 `+0.0`；间隔越短，单次抖动越容易把每小时增量放大。

第四类是「要等一次真实发版」的边界：`release-asset-smoke.yml` 由 `on: release: [published]` 点火，验的是发布后从 `releases/download` 取回的那批资产。本地已用 v0.4.56 的真实资产把它跑绿跑红过，但那不等于**这个 workflow 在 GitHub 上跑通过** —— 它的 `gh release download`、解包、`init/new/render/check` 那几步要等下一次真实发版的 run 记录才能确证。同样，它只证明资产与「名单 / 校验和 / 版本号」三件事自洽，不证明构建本身正确（产物内容错但上传完整时 sha 照样一致），也不证明非 runner 平台的二进制能运行 —— 后两条仍靠 `docs/RELEASE_CHECKLIST.md`「发布后回归」里人工的那两步。

## 门槛策略

`scripts/coverage.sh` 设了行覆盖下限（当前 **78%**，实测行覆盖 macOS 85.33%，留出 macOS / Linux 平台分支的漂移余量），CI 的 `coverage` job 跑同一个脚本。门禁输出会显式打印 `[gate column: Lines]`；解析不再依赖列位置，而是从表头识别 `Lines` 分组后的 `Cover` 列，即使 `Regions` / `Functions` / `Lines` 列顺序变化也仍取行覆盖。

- 只升不降：覆盖率涨了就抬高 `COVERAGE_FLOOR`。
- 不许为了让红灯变绿而下调门槛；真要下调必须在 PR 里说明原因。
- 新增微信 API 端点必须同时加一条打 mock 的测试，否则这个端点等于没验证。

### 新增端点的测试配方

```rust
let mock = MockWechat::start([r#"{"errcode":0,"some_id":"X"}"#]);
let client = WechatClient::with_base_url("app", "secret", mock.base_url());

let id = client.some_new_endpoint("TOKEN", arg)?;

assert_eq!(id, "X");
let request = &mock.wait_for(1)[0];          // 断言真实发出的请求
assert_eq!(request.path(), "/cgi-bin/some/endpoint");
assert!(request.body_text().contains("expected"));
```

## 变异测试：覆盖率买不到的那部分

覆盖率回答「这行执行过吗」，**变异测试**回答「这行改错了会有人发现吗」。两者差得远：

```rust
// 行覆盖率 100%，变异测试 0% —— 这段代码没有任何测试在管
fn floor_percent(n: usize) -> usize { n }   // 测试只断言「不 panic」
```

`assert!(true)`、只测 happy path、断言写成 `is_some()` 而不看值——都会让覆盖率漂亮地绿着。变异测试把这类假覆盖暴露出来：它把 `==` 改 `!=`、`+` 改 `-`、返回值换成 `String::new()`，再跑一遍测试。红 = 抓住，绿 = 存活，存活即「这段逻辑没有任何断言在管」。

### 怎么跑

```bash
./scripts/mutants.sh                     # 只测相对 origin/main 改动的行（默认，差量按 merge-base 取）
./scripts/mutants.sh --module cover      # 只测一个模块
./scripts/mutants.sh --lib --module cover    # 快速档：只跑单元测试（测试阶段快 7 倍）
./scripts/mutants.sh --list --module theme   # 只列变异体，不跑
./scripts/mutants.sh --all               # 全量（约 4200 个变异体，100 小时以上）
./scripts/mutants.sh --selftest          # 只验判读逻辑本身会红（不跑 cargo-mutants，秒级）
```

退出码：`0` 全被抓住 / `1` 有存活（要看） / `2` 用法错 / `3` 工具版本不符 / `4` 没有可测改动 / `5` 工具自身失败 / `6` 跑不完整（结论数 < 计划数，或 `outcomes.json` 缺失）。

### 差量档的范围是「两个提交之间」，所以它有时效

`--in-diff` 测的不是「我关心的行」，而是**基点与 HEAD 之间的差量**。两件事由此推出：

- **基点取 merge-base，不取两点差。** `origin/main` 会被并行会话推进，而 `git diff origin/main HEAD` 在分支落后时会把**别人改动的反向**算成我的改动（实测：180 个改动块、src `+168/-3702`、`--list` 列出 32 个不属于本分支的变异体并以 0 退出）。脚本现在先 `git merge-base "$BASE" HEAD` 再算差量，并在 `$BASE` 不是祖先时打一行提示；祖先成立时两者相等，行为不变。
- **合并之后旧范围归零。** squash 合并把改动送进 main、把提交留在图外，于是「相对 main 的差量」为空，脚本诚实报 exit 4。要补跑上一次的范围，得**连基线一起重现**：`git checkout <那次的 squash 提交> && ./scripts/mutants.sh --base <它的父提交>`。

所以挂「以后补跑 diff 档」这件事时，必须同时记下当时的 `--list` 输出或两个 SHA，否则范围无法复原。契约类代码想问的是「这个模块现在有没有人守」，那用 `--module <name>`，不要依赖差量档。另有一条已知错位本脚本不解决：差量来自提交、cargo-mutants 匹配的却是**工作树**文件，所以「树上有未提交的 src 改动且差量非空」仍会报 `Diff content doesn't match source file`（rc=5，会红，不是静默）。

### 为什么不做成全量门禁（实测成本）

一个变异体 = 一次重编译 + 一次全量测试，本机实测**约 100 秒/个**（构建占大头：链接 8 个测试二进制，测试本身只占 30-60 秒）。于是：

| 范围 | 变异体数 | 实测耗时 |
|---|---|---|
| 单模块（`--module human_path`） | 6 | 18 分钟 |
| 单模块（`--module timefmt`） | 74 | 2 小时量级 |
| 全项目（`--all`） | 约 4200 | **100 小时以上** |

而且**加 `-j` 不会变快**：4-6 路并行会把这台机器打满，每个变异体的构建和测试都同比变慢，wall time 约等于串行。这决定了它只能是「定向抽查」的工具，不是每个提交都跑的覆盖率式门禁。

- **日常**：`./scripts/mutants.sh`（改动行），改完核心逻辑跑一次；
- **每周**：`.github/workflows/mutants.yml` 测「最近 7 天的改动」，`--lib`，单片上限 40 个（超了按周号切一片），存活就红；
- **季度**：`--all` 做大盘点——那是天级投入，别随手按。

单片上限是刻意的取舍：一周改动超过 40 个变异体时，那一周只覆盖其中一片，其余几片不会补跑。要让任务时长可预测，只能这样；不设上限的定时任务迟早超时。

### 进 `just check` 的是判读逻辑，不是变异轮

`./scripts/mutants.sh --selftest` 已进 `just fast` / `just check` / CI test job（登记在 `gates.toml` 的 `mutants-selftest`）。它用合成 `mutants.out/` 残留证明「被打断的一轮会被判红（exit 6）」而不是被报成「全部被抓住」——这是 2026-12-14 修过的一个真实假绿，当时只在一份真残留加几份手工目录上验过，结论只存在于终端输出里，之后没人能重放。

两道不要混为一谈的边界：

- 自测证明的是**判读**，不是「这一轮真跑了变异」。cargo-mutants 自身、`--in-diff` 选行对不对、`exclude_re` 是否与代码同步，都不在这 9 个场景里。
- 「9/9 全绿」不说明自测在测东西。它的充分性靠 7 个受控变异逐个改坏 `verdict_from` 的单条核对，看**哪个场景红**（分布而非红本身）；完整表与取舍见 [ENGINEERING_LESSONS_ZH.md](ENGINEERING_LESSONS_ZH.md) 的「自测『9/9 全绿』不说明它在测东西」。

### 存活了怎么办

先判断这个变异体**值得不值得测**：

- 值得 → 补测试，断言改成看具体值/边界，而不是看 `is_some()`；
- 不值得（等价变异：改法不改变行为，比如日志文案）→ 在 `.cargo/mutants.toml` 的 `exclude_re` 里加正则 + 写理由。三条纪律：① `exclude_re` **是正则**，`|` `+` `*` 都要写成字符类（`[+]`）或转义，写完用 `cargo mutants --list` 数一下条数，确认它真的少了一条；② 「等价」的理由靠的是别的代码事实（两个分支同值、上层函数会把空值拒掉），这些事实要有一条测试钉住，不然代码演化到后来，排除就从「合理」变成「静默漏洞」（现例：`radar::scrape::tests::excluded_equivalent_mutants_keep_their_premises`）。 ③ 坐标会随上方插行静默失配，且 `delete match arm` 记的是 pattern 行而不是 arm body 行——靠读源码行号判定「这条没漂」不可靠（2026-12-13 就是这样把 9 条失配报成 7 条）。任何改 `src/**` 的 PR 合并后都要重跑 `cargo mutants --list --file <f>` 重钉，并用重钉前后两份列表的 `diff` 条数收口（本轮 232 → 223，恰好 9 条）。
- 报成 `Timeout` 的也要先判原因，不能一律当「测试太慢」：并行把慢测试拖过阈值是误报（调 `--jobs` / `minimum_test_timeout`），但串行重跑仍超时、日志里是 `has been running for over 60 seconds` + SIGTERM，那是变异造出了死循环——应该给扫描循环加一条「保证前进」的守卫（例：`from = (block_end + close.len()).max(from + 1).min(raw.len())`），让变异退化成可断言的错误结果。守卫自己会带出一条等价变异（真实输入下永不被选中），那条才写 `exclude_re`。
- 但守卫不是万能，**优先消灭「手算前进量」这个形状本身**。同一个形状的扫描循环（`extract_from_html` 的 `while let Some(start) = text[pos..].find(tag)`）加守卫会把变异体变成「只是慢一点、结果仍正确」的等价变异（前进量错了，但后面的内容切片恰好没错、重复标题又被 dedup 吞掉），反而把已经能抓到的信号弄没。更好的写法是把前进保证交给标准库（`for (at, _) in text.match_indices(tag)`）或把循环写成有界（往回退字符边界最多 3 步，就写 `for _ in 0..3`）：死循环这个形状直接不存在。判据：只有当「前进量算错」会**同时污染结果**时，加守卫才是净收益。
- **`Timeout` 不等于「没抓住」**：同一条变异的日志里可能已经写着 `test result: FAILED`（多条 `FAIL [` 开头），只因为还有一条测试挂死被 SIGTERM，cargo-mutants 就把整条记成 Timeout（2026-12-13 实测：`replace + with - in extract_from_html` 一条的日志里同时有 6 条 FAILED 和 1 条 SIGTERM）。看 `mutants.out/log/<那条>.log` 再决定要不要动代码，别照着 `timeout.txt` 的数量盲补测试。

**不要**用 `continue-on-error` 或整体 exclude 换绿灯——那等于把这条门禁也变成「假装覆盖」。

### 一个实测坑：并行度会把「抓住」误报成「超时」

第一版配置 `timeout_multiplier = 2.0` + 8 路并行，结果 74 个变异体里 7 个记成 `Timeout`——实际是属性测试当场抓住了它们，但整套测试在跑完前被 SIGTERM 打断（`image_prep::tests::huge_photo_is_shrunk_under_the_limit` 一条在 8 路并行下从 6 秒涨到 22 秒）。现在 `jobs ≤ 4`（`MAX_JOBS = 4`，显式传 `-j > 4` 时打印警告并封顶），且 `timeout_multiplier = 3.0` **配合** `minimum_test_timeout = 120`：倍数管「比基线慢多少」，下限管「基线本身很短时别把阈值定得太紧」。

**同族但不同成因：测试夹具自己会挂。** 2026-12-13 实测 `src/bili/subtitle.rs` 的 73 个变异体里有 7 个记成 `Timeout`，而它们其实都会被断言抓住——只是本地 mock server 的 `listener.accept()` 没有超时，被测代码**少发一个请求**时 mock 线程永久阻塞，测试挂到 120 秒上限。修法不是放宽阈值，而是给等待外部事件的那一侧加超时（`accept_within()`，5 秒后 panic 说明少发了哪个请求）。判读纪律：**读到 `Timeout` 先打开那条自己的日志**，看里面有没有 `FAILED`——有就是「抓住」被误记，不是缺口。另一条边界：变异测试管不到模式 arm（`Err(_) =>` 不生成变异体），全绿不等于每个分支都有人管。

**第二类存活：判据藏在副作用后面。** 同日实测 `src/bili/cli.rs` 的 105 个变异体里有 30 个存活，其中 8 个是**执行层的判据**：`run_submit` / `run_post_images` 的 `--execute` 护栏（`Risk::Mutating.mutates() && !plan.execute`）与 `run_whoami` 的 `!from_env && !from_session`。这两条命令都有测试、名字里还带着 dry run，但断言的是**解析出来的** `plan.execute` 值——「开关有没有被解析到」，不是「护栏自己怎么判」。判据写在要真凭据才能跑到的函数里，就等于没有测试：实测 `&&`→`||` 之后 `--execute` **静默失效**（永远预演，人以为发出去了其实没有），`delete !` 之后不带开关也真上传。修法不是给执行函数写一条打网络的测试，而是**把判据抽成不需要凭据的纯函数**（`is_dry_run` / `env_cookie_is_usable` / `has_no_credentials`），两条命令共用，再用一个四组合的表驱动测试钉住。判读纪律：**看到「整个函数体被替换成常量返回」的存活（`with Ok(String::new())`）先别急着 exclude**——那通常只说明「这个函数要网络 / 凭据 / 浏览器」，函数**里面**的判据往往可以抽出来测；先抽判据，剩下真正不可达的再排除，并且注释里要写明它是「单测不可达」而不是「等价变异」，还要写明复核办法（本轮那两条按函数名而非行号匹配，代价是将来某个 `run_*` 变成纯函数时会被静默盖住）。

**同一个夹具缺陷会在隔壁文件里再长一遍。** 同日实测 `src/bili/client.rs` 的 79 个变异体里有 13 个记成 `Timeout`，成因与 `subtitle.rs` 完全一样——三个 mock helper（`mock` / `mock_recording` / `mock_counting`）的 `listener.accept()` 都没有超时。上一轮只修了 `subtitle.rs` 那一个文件，于是同一个缺陷在隔壁原样长着。修法同样是给等待外部事件的那一侧加超时（三个 helper 一起改），而不是放宽阈值。判读纪律加一条：**读 `Timeout` 的日志要按 `mutants.out/outcomes.json` 里那条的 `log_path` 打开，不要自己按「行:列」拼文件名**——同一位置有多个变异体时，第二个日志带 `_001` 后缀，拼错就会读到另一个变异体的日志（本轮就是这么把「13 份日志全都有 FAIL」误判成「无 FAILED、真挂住」）。另有一条：**已经有间接覆盖的纯函数仍可能整条没测**——`http_failure_never_echoes_credentials_from_the_error_body` 拦不住 `redact` 的两个常量返回，因为它的 `body` 位里恰好也带着同一个路径，断言靠 body 也能成立。

### 另一个实测坑：外部 `CARGO_TARGET_DIR` 会把「没重编译」报成「存活」

并行不是唯一的假结论来源。copy 模式给每个变异体 reflink 一份源码树，但若外部设了 `CARGO_TARGET_DIR`，所有 job 的产物写进同一个目录：job A 刚编出的二进制比 job B 刚改写的源文件更新，cargo 按 mtime 判 fresh 就跳过重编译——变异根本没进二进制，测试跑的是旧产物，结论却被记成「存活」。2026-12-13 实测那一轮 54 份日志只有 15 份真的重编译，12 条「存活」里 8 条是假的。单条 MISSED 可不可信，看它自己的日志里有没有 `Compiling <crate>`；`scripts/mutants.sh` 现在检测到外部 `CARGO_TARGET_DIR` 就把 `JOBS` 强制降到 1 并打印原因。完整现场与机械动作见 [ENGINEERING_LESSONS_ZH.md](ENGINEERING_LESSONS_ZH.md) 的「变异测试报的『存活』可能是门禁自己的假阴性」。

## 复现命令

```bash
./scripts/coverage.sh              # 跑测试 + 逐文件报告 + 卡门槛
./scripts/coverage.sh --report     # 复用上次结果，不重跑
./scripts/coverage.sh --html       # 额外产出 target/llvm-cov/html/index.html
./scripts/mutants.sh --selftest    # 变异判读逻辑自测（不需要 cargo-mutants，不跑变异）
/bin/bash ./scripts/mutants.sh --selftest    # 同一件事在 macOS 系统 bash 3.2 上再跑一遍
cargo nextest run --all-features --test shell_portability   # 脚本可移植性守卫（字节扫描 + bash -n）
```

**CI 实测（Ubuntu，run `45099112559`，2026-11-23）**：行覆盖 `84.95%`（26639 行，未覆盖 4010），`Coverage floor OK (lines >= 78%)`；本机 macOS 清掉旧插桩产物后行覆盖同为 `84.95%`（未覆盖 4008）。未覆盖行差 2 行，来自 `cfg(target_os)` 覆盖差异；门禁的 78% 因此有约 7 点余量。

**读数前先清产物。** 2026-11-22 本机测出过 `80.52%`，那是一次**误读**：`src/cover.rs` 被拆成 `src/cover/{mod,styles,ai,capture}.rs` 之后，旧文件在 `target/` 下的插桩产物仍在，llvm-cov 把它们和新文件一起合并进报告——同一份代码的总行数从 25616 虚增到 41791，覆盖率也随之上浮。`scripts/coverage.sh` 现在默认先跑 `cargo llvm-cov clean --workspace`；需要快速迭代时可用 `--keep-artifacts` 跳过，但那个数字只适合看趋势，不适合当结论。

本地想拿到 CI 等价结果，先清掉本机的真实凭据：

```bash
env -u WECHAT_APPID -u WECHAT_SECRET cargo nextest run
```

要求 `cargo-llvm-cov` 与 `cargo-nextest`：

```bash
cargo install cargo-llvm-cov --locked
cargo install cargo-nextest --locked
```
